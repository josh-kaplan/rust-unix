//! Sleep, wakeup and the process switch.
//!
//! V6: sys/ken/slp.c. Translated: sleep, wakeup, setrun, setpri, sched,
//! swtch, newproc. Not yet: expand. Swapping is dropped
//! (docs/adr/0004-no-swapping.md), which removes most of sched and some
//! lines elsewhere; each place says so.

use core::sync::atomic::{AtomicI8, AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::file::file;
use crate::inode::inode;
use crate::machine::{getps, idle, setps, spl0, spl6};
use crate::mmu::{copyvm, sureg};
use crate::param::{NPROC, NULL, PSWP, PUSER};
use crate::prf::panic;
use crate::proc::{SRUN, SSLEEP, SWAIT, proc};
use crate::sig::issig;
use crate::trap::Frame;
use crate::user::{fresh, retu, u, up};

/// scheduling flag: a process is waiting to be swapped in. Nothing sets a
/// process swapped out, so the only sleeper on it is sched, forever.
///
/// V6: sys/systm.h:runout.
pub static runout: AtomicU8 = AtomicU8::new(0);

/// scheduling flag: a process with a better priority than the running one
/// is ready. It is tested when returning to user mode (V6: m40.s:call;
/// ours: the end of trap.rs:trap).
///
/// V6: sys/systm.h:runrun.
pub static runrun: AtomicU8 = AtomicU8::new(0);

/// more scheduling: the priority of the running process.
///
/// V6: sys/systm.h:curpri.
pub static curpri: AtomicI8 = AtomicI8::new(0);

/// generic for unique process id's
///
/// V6: sys/systm.h:mpid.
pub static mpid: AtomicUsize = AtomicUsize::new(0);

/// The value V6 code passes as a sleep channel: the address of some kernel
/// object, as in `sleep(&lbolt, PSLEP)`. The address is only a token that
/// sleep and wakeup agree on; nothing is read through it.
pub fn chan<T>(x: &T) -> usize {
    x as *const T as usize
}

/// Give up the processor till a wakeup occurs on chan, at which time the
/// process enters the scheduling queue at priority pri.
/// The most important effect of pri is that when pri<0 a signal cannot
/// disturb the sleep; if pri>=0 signals will be processed.
/// Callers of this routine must be prepared for premature return, and check
/// that the reason for sleeping has gone away.
///
/// V6: sys/ken/slp.c:sleep.
///
/// Returns true if pri>=0 and the process has a signal to deal with, in
/// which case the sleep is over, or never began, although what was being
/// waited for has not happened. The caller must then give up: undo
/// whatever it has half done, and return, and so must its callers, until
/// the system call returns (to trap, which makes the error EINTR). A
/// caller that went back to sleep instead would loop for ever, since this
/// would return true again at once.
///
/// This is our one large departure from V6 in this file (developer's decision,
/// docs/notes/025-signals.md). V6's sleep does not return in that case: it
/// jumps straight back into trap, "aretu(u.u_qsav)", discarding every
/// function call in between. The callers of a sleep with pri>=0 are
/// written so that nothing is half done at that moment, which is also what
/// makes giving up easy for ours.
pub fn sleep(chan: usize, pri: i8) -> bool {
    let s = getps();
    let rp = &proc[u().u_procp.load(Relaxed)];
    if pri >= 0 {
        'psig: {
            if issig() != 0 {
                break 'psig;
            }
            spl6();
            rp.p_wchan.store(chan, Relaxed);
            rp.p_stat.store(SWAIT, Relaxed);
            rp.p_pri.store(pri, Relaxed);
            spl0();
            // V6 wakes the swapper here if it is waiting (runin). No
            // swapping.
            swtch();
            if issig() != 0 {
                break 'psig;
            }
            setps(s);
            return false;
        }
        // psig:
        // If priority was low (>=0) and there has been a signal, execute
        // non-local goto to the qsav location. (see trap1/trap.c)
        // V6: aretu(u.u_qsav);
        u().u_intflg.store(1, Relaxed);
        setps(s);
        return true;
    }
    spl6();
    rp.p_wchan.store(chan, Relaxed);
    rp.p_stat.store(SSLEEP, Relaxed);
    rp.p_pri.store(pri, Relaxed);
    spl0();
    swtch();
    setps(s);
    false
}

/// Wake up all processes sleeping on chan.
///
/// V6: sys/ken/slp.c:wakeup.
pub fn wakeup(chan: usize) {
    let c = chan;
    let mut p = 0;
    let mut i = NPROC;
    loop {
        if proc[p].p_wchan.load(Relaxed) == c {
            setrun(p);
        }
        p += 1;
        i -= 1;
        if i == 0 {
            break;
        }
    }
}

/// Set the process running.
///
/// V6: sys/ken/slp.c:setrun. Left out: waking the swapper to bring the
/// process back into core.
pub fn setrun(p: usize) {
    let rp = &proc[p];
    rp.p_wchan.store(0, Relaxed);
    rp.p_stat.store(SRUN, Relaxed);
    if rp.p_pri.load(Relaxed) < curpri.load(Relaxed) {
        runrun.fetch_add(1, Relaxed);
    }
}

/// Set user priority.
/// The rescheduling flag (runrun) is set if the priority is higher than the
/// currently running process.
///
/// V6: sys/ken/slp.c:setpri. (The test is as V6 has it. It sets runrun when
/// the new priority is numerically higher, which is the worse priority.)
pub fn setpri(up: usize) {
    let pp = &proc[up];
    let mut p = (pp.p_cpu.load(Relaxed) as u8 as i32) / 16;
    p += PUSER as i32 + pp.p_nice.load(Relaxed) as i32;
    if p > 127 {
        p = 127;
    }
    if p > curpri.load(Relaxed) as i32 {
        runrun.fetch_add(1, Relaxed);
    }
    pp.p_pri.store(p as i8, Relaxed);
}

/// The main loop of the scheduling (swapping) process.
///
/// V6: sys/ken/slp.c:sched. In V6 this is process 0's whole life: once a
/// second it looks for a process on the swap device that wants to run, and
/// swaps others out to make room for it. With no swapping, what is left is
/// the branch V6 takes when nobody is waiting to come in (slp.c 170-174):
/// sleep on runout. Nothing ever wakes it.
pub fn sched() -> ! {
    loop {
        runout.fetch_add(1, Relaxed);
        sleep(chan(&runout), PSWP);
    }
}

/// This routine is called to reschedule the CPU.
/// if the calling process is not in RUN state, arrangements for it to
/// restart must have been made elsewhere, usually by calling via sleep.
///
/// V6: sys/ken/slp.c:swtch.
pub fn swtch() {
    // V6: static struct proc *p; here an index, and NULL is `None` below.
    static p: AtomicUsize = AtomicUsize::new(0);

    // V6 saves the caller's context here, savu(u.u_rsav), and then moves to
    // process 0's stack, retu(proc[0].p_addr), to run the search below. We
    // run the search on the caller's own stack and do the save and the
    // switch together in retu at the end. See docs/notes/005-processes.md.

    let (rp, n) = loop {
        runrun.store(0, Relaxed);
        let mut rp = p.load(Relaxed);
        let mut found = None;
        let mut n = 128;
        // Search for highest-priority runnable process
        let mut i = NPROC;
        loop {
            rp += 1;
            if rp >= NPROC {
                rp = 0;
            }
            // V6 also requires SLOAD: the process must be in core.
            if proc[rp].p_stat.load(Relaxed) == SRUN {
                let pri = proc[rp].p_pri.load(Relaxed) as i32;
                if pri < n {
                    found = Some(rp);
                    n = pri;
                }
            }
            i -= 1;
            if i == 0 {
                break;
            }
        }
        // If no process is runnable, idle.
        match found {
            None => {
                p.store(rp, Relaxed);
                idle();
            }
            Some(rp) => break (rp, n),
        }
    };
    p.store(rp, Relaxed);
    curpri.store(n as i8, Relaxed);
    // Switch to stack of the new process and set up his segmentation
    // registers. (V6 then deals with a process that was swapped out in
    // mid-switch: "You are not expected to understand this".)
    retu(rp);
    sureg();
    // V6 returns 1 here, the value the child sees returned from newproc.
    // Our newproc cannot work that way; see the note.
}

/// Create a new process-- the internal version of sys fork.
///
/// The new process is a copy of the caller, except that it starts by
/// leaving the kernel with the registers in `frame`. Returns its index in
/// proc[], or None if there is not enough memory for the copy.
///
/// V6: sys/ken/slp.c:newproc. V6's returns 0 in the parent and 1 in the
/// child, "in such a way that [the child] appears to have started executing
/// in the same call to newproc as the parent": the child is a copy of the
/// parent's kernel stack too. Ours cannot be (user.rs:fresh), so the caller
/// says where the child starts, and only the parent returns from here.
pub fn newproc(frame: &Frame) -> Option<usize> {
    let mut p = None;
    // First, just locate a slot for a process and copy the useful info
    // from this process into it. The panic "cannot happen" because fork
    // has already checked for the existence of a slot.
    'retry: loop {
        let mut id = mpid.load(Relaxed) + 1;
        // V6: if(mpid < 0), the 16-bit counter having wrapped.
        if id > 0o77777 {
            id = 0;
            mpid.store(id, Relaxed);
            continue 'retry;
        }
        mpid.store(id, Relaxed);
        for (i, rpp) in proc.iter().enumerate() {
            if rpp.p_stat.load(Relaxed) == 0 && p.is_none() {
                p = Some(i);
            }
            if rpp.p_pid.load(Relaxed) == id {
                continue 'retry;
            }
        }
        break;
    }
    let Some(p) = p else {
        panic("no procs");
    };

    // Copy the parent's user memory first, so that if there is not enough,
    // nothing else has been done. (V6 cannot fail here: with no core, it
    // swaps the parent out to make the copy.)
    let pgtbl = copyvm(u().u_pgtbl.load(Relaxed))?;

    // make proc entry for new proc
    let rip = &proc[u().u_procp.load(Relaxed)];
    let rpp = &proc[p];
    // SAFETY: slot p is free (p_stat is 0), so it is not running, and swtch
    // cannot pick it until p_stat becomes SRUN below.
    unsafe { fresh(p, frame) };
    up(p).u_pgtbl.store(pgtbl, Relaxed);
    rpp.p_stat.store(SRUN, Relaxed);
    rpp.p_flag.store(0, Relaxed); // V6: SLOAD
    rpp.p_uid.store(rip.p_uid.load(Relaxed), Relaxed);
    rpp.p_ttyp.store(rip.p_ttyp.load(Relaxed), Relaxed);
    rpp.p_nice.store(rip.p_nice.load(Relaxed), Relaxed);
    rpp.p_pid.store(mpid.load(Relaxed), Relaxed);
    rpp.p_ppid.store(rip.p_pid.load(Relaxed), Relaxed);
    rpp.p_time.store(0, Relaxed);

    // make duplicate entries where needed
    // V6 counts another user of each open file, of the shared text (which
    // we do not have) and of the current directory. The child's u area is
    // a copy of the parent's in V6, so it has u_ofile, u_cdir, the user ids
    // and what to do about each signal already; ours is a separate one, to
    // be filled in.
    for (i, f) in u().u_ofile.iter().enumerate() {
        let fp = f.load(Relaxed);
        up(p).u_ofile[i].store(fp, Relaxed);
        if fp != NULL {
            file[fp].f_count.fetch_add(1, Relaxed);
        }
    }
    up(p).u_uid.store(u().u_uid.load(Relaxed), Relaxed);
    up(p).u_gid.store(u().u_gid.load(Relaxed), Relaxed);
    for (child, parent) in up(p).u_signal.iter().zip(u().u_signal.iter()) {
        child.store(parent.load(Relaxed), Relaxed);
    }
    let cdir = u().u_cdir.load(Relaxed);
    up(p).u_cdir.store(cdir, Relaxed);
    inode[cdir].i_count.fetch_add(1, Relaxed);
    Some(p)
}
