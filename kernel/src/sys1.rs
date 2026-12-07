//! System calls on processes: exec, fork, exit, wait.
//!
//! V6: sys/ken/sys1.c. Translated: exec, rexit, exit, wait, fork. Not yet:
//! sbreak.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::bio::{b_addr, brelse, getblk};
use crate::conf::NODEV;
use crate::elf::{PF_W, PF_X, PHENTSIZE, PT_LOAD, ehdr, phdr};
use crate::fio::{access, closef};
use crate::iget::iput;
use crate::inode::{IEXEC, IFMT, ISGID, ISUID, inode};
use crate::mmu::{
    PGSIZE, USTACK, freevm, fubyte, fuword, mapvm, newvm, protect, subyte, sureg, suword,
};
use crate::nami::{namei, uchar};
use crate::param::{EXPRI, NEXEC, NULL, PWAIT, SSIZE};
use crate::prf::panic;
use crate::proc::{STRC, SZOMB, proc};
use crate::rdwri::readi;
use crate::slp::{chan, newproc, sleep, swtch, wakeup};
use crate::trap::Frame;
use crate::user::{E2BIG, EAGAIN, ECHILD, EFAULT, ENOEXEC, ENOMEM, u, up};

/// The number of processes in the middle of an exec.
///
/// V6: sys/systm.h:execnt.
static execnt: AtomicUsize = AtomicUsize::new(0);

/// exec system call: replace the program this process is running with the
/// one in a file. The arguments are the file's name and a list of pointers
/// to strings, ended by a null pointer, which the new program is given.
///
/// On success the call does not return to the program that made it, which
/// no longer exists.
///
/// V6: sys/ken/sys1.c:exec (Lions 3020).
pub fn exec(frame: &mut Frame) {
    let up = u();

    // pick up file names
    // and check various modes
    // for execute permission

    let Some(ip) = namei(&mut uchar, 0) else {
        return;
    };
    // Each exec holds a buffer for the arguments. No more than NEXEC at
    // once, or they could take every buffer there is.
    while execnt.load(Relaxed) >= NEXEC {
        sleep(chan(&execnt), EXPRI);
    }
    execnt.fetch_add(1, Relaxed);
    let bp = getblk(NODEV, 0);
    'bad: {
        if access(ip, IEXEC) {
            break 'bad;
        }
        if inode[ip].i_mode.load(Relaxed) & IFMT != 0 {
            // Not an ordinary file. V6 sets no error here, or for a bad
            // argument pointer below, so the call returns as if nothing
            // were wrong.
            up.u_error.store(ENOEXEC, Relaxed);
            break 'bad;
        }

        // pack up arguments into
        // allocated disk buffer
        //
        // The strings are in the memory that is about to be replaced, so
        // they have to wait somewhere else meanwhile.

        let cp = b_addr(bp);
        let mut na = 0;
        let mut nc = 0;
        loop {
            let Some(mut ap) = fuword(up.u_arg[1].load(Relaxed)) else {
                up.u_error.store(EFAULT, Relaxed);
                break 'bad;
            };
            if ap == 0 {
                break;
            }
            na += 1;
            up.u_arg[1].fetch_add(8, Relaxed);
            loop {
                let c = fubyte(ap);
                ap = ap.wrapping_add(1);
                if c < 0 {
                    up.u_error.store(EFAULT, Relaxed);
                    break 'bad;
                }
                cp[nc].store(c as u8, Relaxed);
                nc += 1;
                if nc > 510 {
                    up.u_error.store(E2BIG, Relaxed);
                    break 'bad;
                }
                if c == 0 {
                    break;
                }
            }
        }

        // read in first 8 bytes
        // of file for segment
        // sizes
        //
        // V6 reads the a.out header: the sizes of the text, the data and
        // the bss. Ours is the ELF file header, and after it one program
        // header for each segment (elf.rs).

        let Some(eh) = ehdr(ip) else {
            if up.u_error.load(Relaxed) == 0 {
                up.u_error.store(ENOEXEC, Relaxed);
            }
            break 'bad;
        };
        // The highest address a segment may reach: the bottom of the stack.
        let top = USTACK - SSIZE * PGSIZE;

        // allocate and clear core
        //
        // V6 frees the old image here and is "at this point, committed to
        // the new image": a failure after this leaves the process with no
        // program. We build the new image beside the old one, and switch
        // only when it is complete.

        let Some(new) = newvm(SSIZE) else {
            up.u_error.store(ENOMEM, Relaxed);
            break 'bad;
        };
        // From here until the end, user addresses mean the new image:
        // readi, subyte and suword look them up in u_pgtbl. The MMU is
        // still using the old one, which nothing touches.
        let old = up.u_pgtbl.swap(new, Relaxed);

        // read in data segment
        //
        // V6 has two segments, text and data. An ELF file says how many it
        // has. Each is given memory, filled from the file by an ordinary
        // read into user space, and only then given its real protection:
        // the program's code could not be read into pages that are already
        // read-only.

        // end of the segments so far
        let mut end = 0;
        for i in 0..eh.e_phnum {
            let Some(ph) = phdr(ip, eh.e_phoff + i * PHENTSIZE) else {
                break;
            };
            if ph.p_type != PT_LOAD {
                continue;
            }
            let write = ph.p_flags & PF_W != 0;
            let exec = ph.p_flags & PF_X != 0;
            // SECURITY: the file is not trusted. A segment must start on a
            // page boundary, come after the one before, end below the
            // stack, have no more bytes in the file than in memory, and
            // not be both writable and executable.
            if !ph.p_vaddr.is_multiple_of(PGSIZE)
                || ph.p_vaddr < end
                || ph.p_memsz > top
                || ph.p_vaddr > top - ph.p_memsz
                || ph.p_filesz > ph.p_memsz
                || (write && exec)
            {
                up.u_error.store(ENOEXEC, Relaxed);
                break;
            }
            end = ph.p_vaddr + ph.p_memsz;
            if !mapvm(new, ph.p_vaddr, ph.p_memsz) {
                up.u_error.store(ENOMEM, Relaxed);
                break;
            }
            up.u_base.store(ph.p_vaddr, Relaxed);
            up.u_offset.store(ph.p_offset, Relaxed);
            up.u_count.store(ph.p_filesz, Relaxed);
            up.u_segflg.store(0, Relaxed);
            readi(ip);
            if up.u_error.load(Relaxed) != 0 {
                break;
            }
            if up.u_count.load(Relaxed) != 0 {
                // The file ends before the segment does.
                up.u_error.store(ENOEXEC, Relaxed);
                break;
            }
            protect(new, ph.p_vaddr, ph.p_memsz, write, exec);
        }
        if up.u_error.load(Relaxed) != 0 || eh.e_entry >= top {
            if up.u_error.load(Relaxed) == 0 {
                up.u_error.store(ENOEXEC, Relaxed);
            }
            // Back to the old image, which is as it was.
            up.u_pgtbl.store(old, Relaxed);
            freevm(new);
            break 'bad;
        }

        // initialize stack segment
        //
        // At the top of the stack, the strings. Below them, what the new
        // program finds at its stack pointer: the number of arguments, a
        // pointer to each string, and a null pointer. (V6 ends the list
        // with -1; every later UNIX with 0.) AArch64 wants the stack
        // pointer to be a multiple of 16.

        let mut c = USTACK - nc;
        let mut ap = (c - (na + 2) * 8) & !15;
        let sp = ap;
        suword(ap, na);
        let mut cp = cp.iter();
        for _ in 0..na {
            ap += 8;
            suword(ap, c);
            for b in cp.by_ref() {
                let b = b.load(Relaxed);
                subyte(c, b);
                c += 1;
                if b == 0 {
                    break;
                }
            }
        }
        suword(ap + 8, 0);

        // The new image is ready. Point the MMU at it and free the old
        // one, in that order.
        sureg();
        freevm(old);

        // set SUID/SGID protections, if no tracing

        let p = &proc[up.u_procp.load(Relaxed)];
        if p.p_flag.load(Relaxed) & STRC == 0 {
            if inode[ip].i_mode.load(Relaxed) & ISUID != 0 && up.u_uid.load(Relaxed) != 0 {
                up.u_uid.store(inode[ip].i_uid.load(Relaxed), Relaxed);
                p.p_uid.store(inode[ip].i_uid.load(Relaxed), Relaxed);
            }
            if inode[ip].i_mode.load(Relaxed) & ISGID != 0 {
                up.u_gid.store(inode[ip].i_gid.load(Relaxed), Relaxed);
            }
        }

        // clear sigs, regs and return
        //
        // A signal that the old program had a function for goes back to
        // ending the process: the function has gone with the program. One
        // it ignored stays ignored. (An even value is a function's
        // address, or 0; an odd one means ignore.)
        for ip in up.u_signal.iter() {
            if ip.load(Relaxed) & 1 == 0 {
                ip.store(0, Relaxed);
            }
        }
        // V6 zeroes r0 to r5 and sets the pc to 0, where every a.out
        // starts. Ours starts where the ELF header says. (No floating
        // point registers to clear, yet.)

        *frame = Frame::user(eh.e_entry as u64, sp as u64);
    }

    // bad:
    iput(ip);
    brelse(bp);
    if execnt.load(Relaxed) >= NEXEC {
        wakeup(chan(&execnt));
    }
    execnt.fetch_sub(1, Relaxed);
}

/// exit system call: pass back caller's r0
///
/// V6: sys/ken/sys1.c:rexit. The status a parent gets from wait has the
/// exit code in its high byte; the low byte is for the number of the signal
/// that killed the process, if one did.
pub fn rexit(frame: &mut Frame) {
    u().u_arg[0].store((frame.x[0] as usize & 0o377) << 8, Relaxed);
    exit();
}

/// Release resources. Save u. area for parent to look at. Enter zombie
/// state. Wake up parent and init processes, and dispose of children.
///
/// V6: sys/ken/sys1.c:exit. The status to pass to the parent is in
/// u.u_arg[0].
pub fn exit() -> ! {
    // Ignore every signal from here on. Closing files can sleep, and
    // nothing must cut that short.
    for q in u().u_signal.iter() {
        q.store(1, Relaxed);
    }
    for a in u().u_ofile.iter() {
        let f = a.swap(NULL, Relaxed);
        if f != NULL {
            closef(f);
        }
    }
    iput(u().u_cdir.load(Relaxed));
    // V6: xfree(); -- the shared text.

    // V6 copies the u area to a block on the swap device, where the parent
    // will read the exit status and times from it (wait), and then frees
    // the process's memory, which includes the u area itself. Our u areas
    // are a static array, so this one simply stays where it is.
    let l1 = u().u_pgtbl.swap(0, Relaxed);
    sureg(); // stop using the page table before freeing it
    freevm(l1);
    let q = &proc[u().u_procp.load(Relaxed)];
    q.p_stat.store(SZOMB, Relaxed);

    loop {
        for p in proc.iter() {
            if q.p_ppid.load(Relaxed) == p.p_pid.load(Relaxed) {
                wakeup(chan(&proc[1]));
                wakeup(chan(p));
                for p in proc.iter() {
                    if q.p_pid.load(Relaxed) == p.p_ppid.load(Relaxed) {
                        p.p_ppid.store(1, Relaxed);
                        // V6: if (p->p_stat == SSTOP) setrun(p); -- tracing.
                    }
                }
                loop {
                    swtch();
                    // no return
                }
            }
        }
        // The parent has gone without waiting: give this process to init.
        if q.p_ppid.load(Relaxed) == 1 {
            panic("no init proc");
        }
        q.p_ppid.store(1, Relaxed);
    }
}

/// Wait system call. Search for a terminated (zombie) child, finally lay it
/// to rest, and collect its status.
///
/// V6: sys/ken/sys1.c:wait. Returns the child's process id in r0 (x0) and
/// its status in r1 (x1). Left out: stopped (traced) children, and adding
/// the child's processor times to the parent's.
pub fn wait(frame: &mut Frame) {
    let me = &proc[u().u_procp.load(Relaxed)];
    loop {
        let mut f = 0;
        for (i, p) in proc.iter().enumerate() {
            if p.p_ppid.load(Relaxed) == me.p_pid.load(Relaxed) {
                f += 1;
                if p.p_stat.load(Relaxed) == SZOMB {
                    frame.x[0] = p.p_pid.load(Relaxed) as u64;
                    // V6 reads the child's u area back from the swap device.
                    frame.x[1] = up(i).u_arg[0].load(Relaxed) as u64;
                    p.p_stat.store(0, Relaxed);
                    p.p_pid.store(0, Relaxed);
                    p.p_ppid.store(0, Relaxed);
                    p.p_sig.store(0, Relaxed);
                    p.p_ttyp.store(0, Relaxed);
                    p.p_flag.store(0, Relaxed);
                    return;
                }
            }
        }
        if f == 0 {
            break;
        }
        if sleep(chan(me), PWAIT) {
            return;
        }
    }
    u().u_error.store(ECHILD, Relaxed);
}

/// fork system call.
///
/// V6: sys/ken/sys1.c:fork. Both processes return from the trap, and V6
/// tells them apart in a way only an assembly stub could love: the child
/// resumes at the instruction after the trap, with the parent's process id
/// in r0, and the parent resumes one instruction further on, with the
/// child's. (The stub in user/ puts a branch in that one instruction.)
pub fn fork(frame: &mut Frame) {
    let p1 = u().u_procp.load(Relaxed);
    // V6: a loop over proc[] that jumps to "found" at the first free slot.
    if !proc.iter().any(|p2| p2.p_stat.load(Relaxed) == 0) {
        u().u_error.store(EAGAIN, Relaxed);
    } else {
        // The child leaves the kernel with the parent's registers, except
        // r0. (V6: the lines after "if(newproc())", which the child runs.
        // V6 also zeroes the child's processor times there.)
        let mut child = *frame;
        child.x[0] = proc[p1].p_pid.load(Relaxed) as u64;
        match newproc(&child) {
            Some(p2) => frame.x[0] = proc[p2].p_pid.load(Relaxed) as u64,
            None => u().u_error.store(ENOMEM, Relaxed),
        }
    }
    // out:
    // V6: u.u_ar0[R7] =+ 2; -- the parent skips one instruction.
    frame.elr += 4;
}
