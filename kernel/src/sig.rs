//! Signals: how a process is told, from outside, to stop what it is doing.
//!
//! V6: sys/ken/sig.c. Translated: signal, psignal, issig, psig. Not yet:
//! the part of psig that calls a function in the program (see ssig in
//! sys4.rs), core (the file "core", a copy of a process's memory when it
//! is ended by a fault), grow (growing the stack; ours is a fixed size),
//! and stop, ptrace and procxmt (tracing, for a debugger).
//!
//! "A signal does not do anything directly to a process; it sets a flag
//! that asks the process to do something to itself." Sending one (psignal)
//! only stores its number in the process's p_sig. The process finds it
//! there the next time it is about to return to user mode (trap.rs calls
//! issig and psig), and then, usually, calls exit on itself. So a process
//! is only ever ended by its own code, at a point where it holds no locks
//! and is in the middle of nothing.
//!
//! There is room for one number. A second signal that arrives before the
//! first is dealt with replaces it.
//!
//! See docs/notes/025-signals.md.

use core::sync::atomic::Ordering::Relaxed;

use crate::param::{
    NSIG, PUSER, SIGBUS, SIGEMT, SIGFPT, SIGINS, SIGIOT, SIGKIL, SIGQIT, SIGSEG, SIGSYS, SIGTRC,
};
use crate::proc::{SWAIT, proc};
use crate::slp::setrun;
use crate::sys1::exit;
use crate::trap::Frame;
use crate::user::u;

/// Send the specified signal to all processes with 'tp' as its controlling
/// teletype. Called by tty.c for quits and interrupts.
///
/// V6: sys/ken/sig.c:signal.
pub fn signal(tp: usize, sig: usize) {
    for (p, rp) in proc.iter().enumerate() {
        if rp.p_ttyp.load(Relaxed) == tp {
            psignal(p, sig);
        }
    }
}

/// Send the specified signal to the specified process.
///
/// V6: sys/ken/sig.c:psignal.
pub fn psignal(p: usize, sig: usize) {
    if sig >= NSIG {
        return;
    }
    let rp = &proc[p];
    if rp.p_sig.load(Relaxed) != SIGKIL as u8 {
        rp.p_sig.store(sig as u8, Relaxed);
    }
    // This is V6's line, and it does nothing: p_stat is a state, at most
    // 6, and PUSER is 100. p_pri was surely meant, to give a process that
    // has used a lot of processor time a normal priority, so that it runs
    // soon and sees the signal.
    if rp.p_stat.load(Relaxed) > PUSER as u8 {
        rp.p_stat.store(PUSER as u8, Relaxed);
    }
    // A process asleep at a priority that allows it is woken, to find the
    // signal. (One asleep at a negative priority, SSLEEP, is waiting for
    // something that will happen soon, a disk block for example, and is
    // left to finish.)
    if rp.p_stat.load(Relaxed) == SWAIT {
        setrun(p);
    }
}

/// Returns true if the current process has a signal to process. This is
/// asked at least once each time a process enters the system. A signal
/// does not do anything directly to a process; it sets a flag that asks
/// the process to do something to itself.
///
/// V6: sys/ken/sig.c:issig. Returns the number of the signal, or 0. A
/// signal the process has asked to ignore (an odd value in u_signal) does
/// not count, and stays in p_sig. Left out: stopping, if the process is
/// being traced.
pub fn issig() -> usize {
    let p = &proc[u().u_procp.load(Relaxed)];
    let n = p.p_sig.load(Relaxed) as usize;
    if n != 0 && u().u_signal[n].load(Relaxed) & 1 == 0 {
        return n;
    }
    0
}

/// Perform the action specified by the current signal. The usual sequence
/// is:
///     if(issig())
///         psig();
///
/// V6: sys/ken/sig.c:psig. Does not return: with no functions to call,
/// the action is always to exit.
pub fn psig(frame: &Frame) -> ! {
    let up = u();
    let rp = &proc[up.u_procp.load(Relaxed)];
    let n = rp.p_sig.load(Relaxed) as usize;
    rp.p_sig.store(0, Relaxed);
    // V6: if((p=u.u_signal[n]) != 0) { ... }
    // which arranges for the program to continue in its function p, by
    // pushing the pc and ps on the user stack and setting the pc to p.
    // TEMPORARY: not translated. ssig stores only 0 and 1, and issig does
    // not report a signal whose value is 1, so the value here is 0.
    match n {
        SIGQIT | SIGINS | SIGTRC | SIGIOT | SIGEMT | SIGFPT | SIGBUS | SIGSEG | SIGSYS => {
            // V6: u.u_arg[0] = n; if(core()) n =+ 0200;
            // These write the file "core". Not yet.
        }
        _ => {}
    }
    // The status for the parent's wait: the signal's number in the low
    // byte. The high byte, where an exit code would be, is whatever was in
    // r0, as in V6.
    up.u_arg[0].store((frame.x[0] as usize & 0o377) << 8 | n, Relaxed);
    exit();
}
