//! Assorted system calls: time, ids, signals, ...
//!
//! V6: sys/ken/sys4.c. Translated: gtime, getpid, sync, unlink, chdir, ssig,
//! kill.

use core::sync::atomic::Ordering::Relaxed;

use crate::alloc::update;
use crate::clock::time;
use crate::fio::{access, suser};
use crate::iget::{iget, iput, prele};
use crate::inode::{IEXEC, IFDIR, IFMT, IUPD, inode};
use crate::nami::{namei, uchar};
use crate::param::{DIRSIZ, NSIG, SIGKIL};
use crate::prf::panic;
use crate::proc::proc;
use crate::rdwri::writei;
use crate::sig::psignal;
use crate::trap::Frame;
use crate::user::{EINVAL, ENOTDIR, ESRCH, u};

/// time system call: return the time, in seconds.
///
/// V6: sys/ken/sys4.c:gtime, which returns the two 16-bit halves of time
/// in r0 and r1. The whole value fits in x0. Nothing sets the date yet, so
/// this is seconds since boot.
pub fn gtime(frame: &mut Frame) {
    frame.x[0] = time.load(Relaxed) as u64;
}

/// getpid system call: return the caller's process id.
///
/// V6: sys/ken/sys4.c:getpid.
pub fn getpid(frame: &mut Frame) {
    frame.x[0] = proc[u().u_procp.load(Relaxed)].p_pid.load(Relaxed) as u64;
}

/// sync system call: write everything that is only in memory to the disk.
///
/// V6: sys/ken/sys4.c:sync.
pub fn sync(_frame: &mut Frame) {
    update();
}

/// unlink system call: remove a name from a directory. The file itself
/// goes when its last name has gone and nobody has it open (iget.rs:iput).
///
/// V6: sys/ken/sys4.c:unlink.
pub fn unlink(_frame: &mut Frame) {
    let up = u();
    // namei with flag 2 returns the *directory* holding the name, locked,
    // and leaves the entry it found in u_dent and the file position just
    // after that entry in u_offset.
    let Some(pp) = namei(&mut uchar, 2) else {
        return;
    };
    prele(pp);
    let Some(ip) = iget(inode[pp].i_dev.load(Relaxed), up.u_ino()) else {
        panic("unlink -- iget");
    };
    'out: {
        if inode[ip].i_mode.load(Relaxed) & IFMT == IFDIR && !suser() {
            break 'out;
        }
        // Write the entry back over itself with inode number 0, which
        // marks it unused.
        up.u_offset.fetch_sub(DIRSIZ + 2, Relaxed);
        // V6: u.u_base = &u.u_dent. Ours is an offset into u_dent, and the
        // u_segflg that namei left set says so (rdwri.rs:iomove).
        up.u_base.store(0, Relaxed);
        up.u_count.store(DIRSIZ + 2, Relaxed);
        up.u_dent[0].store(0, Relaxed);
        up.u_dent[1].store(0, Relaxed);
        writei(pp);
        inode[ip].i_nlink.fetch_sub(1, Relaxed);
        inode[ip].i_flag.fetch_or(IUPD, Relaxed);
    }
    iput(pp);
    iput(ip);
}

/// chdir system call: change the current directory, the one that a file
/// name not starting with / is looked up in.
///
/// V6: sys/ken/sys4.c:chdir. The process holds a reference to the inode of
/// its current directory in u_cdir; this exchanges it for another.
pub fn chdir(_frame: &mut Frame) {
    let up = u();
    let Some(ip) = namei(&mut uchar, 0) else {
        return;
    };
    if inode[ip].i_mode.load(Relaxed) & IFMT != IFDIR {
        up.u_error.store(ENOTDIR, Relaxed);
        // bad:
        iput(ip);
        return;
    }
    if access(ip, IEXEC) {
        iput(ip);
        return;
    }
    iput(up.u_cdir.load(Relaxed));
    up.u_cdir.store(ip, Relaxed);
    prele(ip);
}

/// signal system call: say what a signal is to do to this process. The
/// arguments are the signal's number and a value: 0 for it to end the
/// process, 1 for it to be ignored. Returns the value there was before.
///
/// V6: sys/ken/sys4.c:ssig.
pub fn ssig(frame: &mut Frame) {
    let up = u();
    let a = up.u_arg[0].load(Relaxed);
    // V6: if(a<=0 || a>=NSIG || a ==SIGKIL)
    // Nothing can be done about SIGKIL: there must be one signal that
    // always works.
    if a == 0 || a >= NSIG || a == SIGKIL {
        up.u_error.store(EINVAL, Relaxed);
        return;
    }
    // TEMPORARY: V6 accepts any value. An even one other than 0 is the
    // address of a function in the program for the kernel to call when the
    // signal arrives (sig.c:psig). That is not translated yet, and the
    // value would be taken as "end the process", so refuse it.
    if up.u_arg[1].load(Relaxed) > 1 {
        up.u_error.store(EINVAL, Relaxed);
        return;
    }
    frame.x[0] = up.u_signal[a].load(Relaxed) as u64;
    up.u_signal[a].store(up.u_arg[1].load(Relaxed), Relaxed);
    // A signal of this kind that arrived under the old arrangement is
    // forgotten.
    let p = &proc[up.u_procp.load(Relaxed)];
    if p.p_sig.load(Relaxed) as usize == a {
        p.p_sig.store(0, Relaxed);
    }
}

/// kill system call: send a signal to another process. The process id is
/// in r0 (x0) and the argument is the signal. Process id 0 means every
/// process with the same controlling terminal as this one. Only the
/// super-user may signal another user's processes.
///
/// V6: sys/ken/sys4.c:kill.
// SECURITY(V6): with process id 0, a caller that has no terminal matches
// every other process without one, and unused slots of the process table
// too, whose p_ttyp is 0. A signal left in an unused slot is found by the
// next process to be given the slot.
pub fn kill(frame: &mut Frame) {
    let up = u();
    let mut f = 0;
    let a = frame.x[0] as usize;
    let q = up.u_procp.load(Relaxed);
    for (i, p) in proc.iter().enumerate() {
        if i == q {
            continue;
        }
        if a != 0 && p.p_pid.load(Relaxed) != a {
            continue;
        }
        // (Not the scheduler or init: V6's "p <= &proc[1]".)
        if a == 0 && (p.p_ttyp.load(Relaxed) != proc[q].p_ttyp.load(Relaxed) || i <= 1) {
            continue;
        }
        if up.u_uid.load(Relaxed) != 0 && up.u_uid.load(Relaxed) != p.p_uid.load(Relaxed) {
            continue;
        }
        f += 1;
        psignal(i, up.u_arg[0].load(Relaxed));
    }
    if f == 0 {
        up.u_error.store(ESRCH, Relaxed);
    }
}
