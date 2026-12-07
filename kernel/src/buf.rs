//! The buffer header: what the kernel knows about one cached disk block.
//!
//! V6: sys/buf.h.

// Some flags have no user yet.
#![allow(dead_code)]

use core::sync::atomic::{AtomicI32, AtomicU8, AtomicUsize};

use crate::conf::nblkdev;
use crate::param::NBUF;

/// Each buffer in the pool is usually doubly linked into 2 lists: the
/// device with which it is currently associated (always) and also on a list
/// of blocks available for allocation for other use (usually). The latter
/// list is kept in last-used order, and the two lists are doubly linked to
/// make it easy to remove a buffer from one list when it was found by
/// looking through the other.
///
/// A buffer is on the available list, and is liable to be reassigned to
/// another disk block, if and only if it is not marked BUSY. A buffer
/// header contains all the information required to perform I/O. Most of
/// the routines which manipulate these things are in bio.rs.
///
/// The four links are indexes into `buf`, where V6 has pointers.
///
/// V6: sys/buf.h:struct buf. Left out: b_wcount (the size of the transfer,
/// as the negative word count a DEC disk controller wants; every transfer
/// here is one 512-byte block), b_xmem (the high bits of an 18-bit PDP-11
/// physical address) and b_resid. b_addr is not stored: the memory of
/// buffer i is bio.rs:buffers[i].
pub struct Buf {
    /// see the B_ flags below
    pub b_flags: AtomicUsize,
    /// headed by devtab of b_dev
    pub b_forw: AtomicUsize,
    pub b_back: AtomicUsize,
    /// position on free list, if not BUSY
    pub av_forw: AtomicUsize,
    pub av_back: AtomicUsize,
    /// major+minor device name
    pub b_dev: AtomicI32,
    /// block # on device
    pub b_blkno: AtomicUsize,
    /// returned after I/O
    pub b_error: AtomicU8,
}

/// The buffer headers, followed by the list heads.
///
/// buf[0] to buf[NBUF-1] are the buffers. V6: sys/buf.h:buf.
///
/// buf[bfreelist] is "the head of the queue of available buffers-- all
/// unused except for the 2 list heads". V6: sys/buf.h:bfreelist, a separate
/// struct buf.
///
/// buf[devtab(m)] is the head of the list of buffers associated with block
/// device m. V6: each driver's struct devtab (rktab for the RK disk), which
/// starts with the same fields as a struct buf so that bio.c can treat a
/// pointer to it as a pointer to a buf. Here it simply is one. V6's devtab
/// also holds the driver's queue of requests in progress (d_actf, d_actl,
/// d_active, d_errcnt); no driver has one yet.
///
/// Putting the heads in the same array lets a link be an index that can
/// name either a buffer or a list head, as a V6 pointer can.
pub static buf: [Buf; NBUF + 1 + nblkdev] = [const {
    Buf {
        b_flags: AtomicUsize::new(0),
        b_forw: AtomicUsize::new(0),
        b_back: AtomicUsize::new(0),
        av_forw: AtomicUsize::new(0),
        av_back: AtomicUsize::new(0),
        b_dev: AtomicI32::new(0),
        b_blkno: AtomicUsize::new(0),
        b_error: AtomicU8::new(0),
    }
}; NBUF + 1 + nblkdev];

/// V6: &bfreelist.
pub const bfreelist: usize = NBUF;

/// V6: the address of the devtab of the driver with this major number.
pub const fn devtab(major: usize) -> usize {
    NBUF + 1 + major
}

// These flags are kept in b_flags. Left out: B_PHYS and B_MAP (raw I/O and
// the PDP-11/70's UNIBUS map) and B_RELOC ("no longer used").
/// non-read pseudo-flag
pub const B_WRITE: usize = 0;
/// read when I/O occurs
pub const B_READ: usize = 0o1;
/// transaction finished
pub const B_DONE: usize = 0o2;
/// transaction aborted
pub const B_ERROR: usize = 0o4;
/// not on av_forw/back list
pub const B_BUSY: usize = 0o10;
/// issue wakeup when BUSY goes off
pub const B_WANTED: usize = 0o100;
/// don't wait for I/O completion
pub const B_ASYNC: usize = 0o400;
/// don't write till block leaves available list
pub const B_DELWRI: usize = 0o1000;
