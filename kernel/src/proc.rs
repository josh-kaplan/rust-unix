//! The process table.
//!
//! V6: sys/proc.h.

// Several fields, states and flags have no user yet.
#![allow(dead_code)]

use core::sync::atomic::{AtomicI8, AtomicU8, AtomicUsize};

use crate::param::NPROC;

/// One structure allocated per active process. It contains all data needed
/// about the process while the process may be swapped out. Other per
/// process data (user.rs) is swapped with the process.
///
/// (We do not swap, so the division into proc and user is no longer forced.
/// It is kept because the V6 code is written around it.)
///
/// Every field is an atomic so that the table can be a plain shared static:
/// interrupt handlers (wakeup, from clock) change it under the running code.
///
/// V6: sys/proc.h:struct proc. Left out: p_addr and p_size (where the
/// process image is in core or on the swap device; they return in some form
/// with memory management) and p_textp (shared text; with exec).
pub struct Proc {
    pub p_stat: AtomicU8,
    pub p_flag: AtomicU8,
    /// priority, negative is high
    pub p_pri: AtomicI8,
    /// signal number sent to this process
    pub p_sig: AtomicU8,
    /// user id, used to direct tty signals
    pub p_uid: AtomicU8,
    /// resident time for scheduling
    pub p_time: AtomicI8,
    /// cpu usage for scheduling
    pub p_cpu: AtomicI8,
    /// nice for scheduling
    pub p_nice: AtomicI8,
    /// controlling tty
    pub p_ttyp: AtomicUsize,
    /// unique process id
    pub p_pid: AtomicUsize,
    /// process id of parent
    pub p_ppid: AtomicUsize,
    /// event process is awaiting
    pub p_wchan: AtomicUsize,
}

impl Proc {
    const fn new() -> Proc {
        Proc {
            p_stat: AtomicU8::new(0),
            p_flag: AtomicU8::new(0),
            p_pri: AtomicI8::new(0),
            p_sig: AtomicU8::new(0),
            p_uid: AtomicU8::new(0),
            p_time: AtomicI8::new(0),
            p_cpu: AtomicI8::new(0),
            p_nice: AtomicI8::new(0),
            p_ttyp: AtomicUsize::new(0),
            p_pid: AtomicUsize::new(0),
            p_ppid: AtomicUsize::new(0),
            p_wchan: AtomicUsize::new(0),
        }
    }
}

/// V6: sys/proc.h:proc.
pub static proc: [Proc; NPROC] = [const { Proc::new() }; NPROC];

// stat codes
/// sleeping on high priority
pub const SSLEEP: u8 = 1;
/// sleeping on low priority
pub const SWAIT: u8 = 2;
/// running
pub const SRUN: u8 = 3;
/// intermediate state in process creation
pub const SIDL: u8 = 4;
/// intermediate state in process termination
pub const SZOMB: u8 = 5;
/// process being traced
pub const SSTOP: u8 = 6;

// flag codes. Left out: SLOAD, SLOCK and SSWAP, which are about swapping.
/// scheduling process
pub const SSYS: u8 = 0o2;
/// process is being traced
pub const STRC: u8 = 0o20;
/// another tracing flag
pub const SWTED: u8 = 0o40;
