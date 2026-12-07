//! Tunable constants.
//!
//! V6: sys/param.h. Constants are added here as the code that uses them
//! arrives.

// Some of these have no user yet.
#![allow(dead_code)]

/// number of simultaneous exec's
pub const NEXEC: usize = 3;
/// number of in core file structures
pub const NFILE: usize = 100;
/// max open files per process
pub const NOFILE: usize = 15;
/// number of in core inodes
pub const NINODE: usize = 100;
/// number of mountable file systems
pub const NMOUNT: usize = 5;
/// size of buffer cache
pub const NBUF: usize = 15;
/// size of core allocation area
pub const CMAPSIZ: usize = 100;
/// initial stack size, in pages. (V6: 20 units of 64 bytes.)
pub const SSIZE: usize = 4;
/// Max number of processes.
pub const NPROC: usize = 50;
/// Ticks/second of the clock.
pub const HZ: usize = 60;

// Priorities. Probably should not be altered too much. Negative is high.
pub const PSWP: i8 = -100;
pub const PINOD: i8 = -90;
pub const PRIBIO: i8 = -50;
pub const EXPRI: i8 = -1;
pub const PPIPE: i8 = 1;
pub const PWAIT: i8 = 40;
pub const PSLEP: i8 = 90;
pub const PUSER: i8 = 100;

// signals. dont change
pub const NSIG: usize = 20;
/// hangup
pub const SIGHUP: usize = 1;
/// interrupt (rubout). Ours is control-C.
pub const SIGINT: usize = 2;
/// quit (FS)
pub const SIGQIT: usize = 3;
/// illegal instruction
pub const SIGINS: usize = 4;
/// trace or breakpoint
pub const SIGTRC: usize = 5;
/// iot
pub const SIGIOT: usize = 6;
/// emt
pub const SIGEMT: usize = 7;
/// floating exception
pub const SIGFPT: usize = 8;
/// kill
pub const SIGKIL: usize = 9;
/// bus error
pub const SIGBUS: usize = 10;
/// segmentation violation
pub const SIGSEG: usize = 11;
/// sys
pub const SIGSYS: usize = 12;
/// end of pipe
pub const SIGPIPE: usize = 13;

// Fundamental constants. Cannot be changed.
/// i number of all roots
pub const ROOTINO: usize = 1;

/// max characters per directory
pub const DIRSIZ: usize = 14;

/// A pointer to nothing: the value of an index that names no entry of any
/// table. Indexing with it panics.
///
/// V6: sys/param.h:NULL, which is 0. Our "pointers" are indexes, and 0 is a
/// perfectly good index.
pub const NULL: usize = usize::MAX;
