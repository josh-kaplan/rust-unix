//! The device switch: the table that connects the kernel to its drivers.
//!
//! V6: sys/conf.h, and the file conf/c.c that sys/conf/mkconf.c generates
//! for one particular machine.

use crate::buf::devtab;
use crate::rd::rdstrategy;
use crate::uart::{klclose, klopen, klread, klwrite};

/// A device is named by one number: the major part chooses the driver (a
/// row of bdevsw) and the minor part is passed to the driver, which uses it
/// to choose, say, a drive.
///
/// V6: an int, taken apart with the d_major and d_minor members of an
/// unnamed struct in sys/conf.h.
pub fn major(dev: i32) -> usize {
    (dev >> 8) as usize & 0o377
}

/// See major.
pub fn minor(dev: i32) -> usize {
    dev as usize & 0o377
}

/// No device.
///
/// V6: sys/param.h:NODEV.
pub const NODEV: i32 = -1;

/// Declaration of block device switch. Each entry (row) is the only link
/// between the main unix code and the driver.
///
/// V6: sys/conf.h:struct bdevsw.
pub struct Bdevsw {
    pub d_open: fn(dev: i32, rw: usize),
    pub d_close: fn(dev: i32, rw: usize),
    /// Start reading or writing the block a buffer describes. bp is an
    /// index into buf.
    pub d_strategy: fn(bp: usize),
    /// The head of the list of this device's buffers, an index into buf.
    pub d_tab: usize,
}

/// The device the root filesystem is on: the RAM disk.
///
/// V6: conf/c.c:rootdev.
pub const rootdev: i32 = 0 << 8;

/// Nblkdev is the number of entries (rows) in the block switch. Used in
/// bounds checking on major device numbers.
///
/// V6: sys/conf.h:nblkdev, a variable that binit sets by counting the rows.
pub const nblkdev: usize = 1;

/// V6: conf/c.c:bdevsw. On a V6 machine with one RK disk this is
/// `&nulldev, &nulldev, &rkstrategy, &rktab,`.
pub static bdevsw: [Bdevsw; nblkdev] = [
    // 0 = rd, the RAM disk
    Bdevsw {
        d_open: nulldev,
        d_close: nulldev,
        d_strategy: rdstrategy,
        d_tab: devtab(0),
    },
];

/// Character device switch.
///
/// V6: sys/conf.h:struct cdevsw. Left out: d_sgtty, for the stty and gtty
/// system calls.
pub struct Cdevsw {
    pub d_open: fn(dev: i32, rw: usize),
    pub d_close: fn(dev: i32, rw: usize),
    /// Read from the device as the read system call asks: u_count bytes to
    /// u_base.
    pub d_read: fn(dev: i32),
    /// Write to the device, likewise.
    pub d_write: fn(dev: i32),
}

/// Number of character switch entries.
///
/// V6: sys/conf.h:nchrdev, which cinit sets by counting the rows.
pub const nchrdev: usize = 1;

/// V6: conf/c.c:cdevsw. Its first row is the same console:
/// `&klopen, &klclose, &klread, &klwrite, &klsgtty,`.
pub static cdevsw: [Cdevsw; nchrdev] = [
    // 0 = the console
    Cdevsw {
        d_open: klopen,
        d_close: klclose,
        d_read: klread,
        d_write: klwrite,
    },
];

/// For a driver with nothing to do on open or close.
///
/// V6: sys/ken/subr.c:nulldev.
fn nulldev(_dev: i32, _rw: usize) {}
