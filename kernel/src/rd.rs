//! rd: a RAM disk. A block device whose blocks are kernel memory.
//!
//! V6 has no such driver. The nearest thing is sys/dmr/rk.c, the driver for
//! the RK05 disk, and the functions here are named after its.
//!
//! The contents start as the filesystem image that mkfs builds (../fs),
//! which is embedded in the kernel. Changes are lost when the machine stops.

use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::bio::{b_addr, iodone};
use crate::buf::{B_ERROR, B_READ, buf};
use crate::conf::minor;

/// The root filesystem image, built by the Makefile.
const IMAGE: &[u8; NRDBLK * 512] = include_bytes!("../../fs/fs.img");

/// The size of the disk, in 512-byte blocks. The image decides: the size is
/// the first number in fs/proto. (An RK05 has 4872.)
///
/// V6: sys/dmr/rk.c:NRKBLK.
const NRDBLK: usize = include_bytes!("../../fs/fs.img").len() / 512;

/// The disk. It starts as a copy of the image: the linker puts these bytes
/// in the kernel's writable data, so there is nothing to do at boot.
// SAFETY: AtomicU8 is documented to have the same size, alignment and bit
// validity as u8, so an array of one is a valid array of the other. The
// transmute is by value, of a copy of the image.
static rd: [AtomicU8; NRDBLK * 512] =
    unsafe { core::mem::transmute::<[u8; NRDBLK * 512], [AtomicU8; NRDBLK * 512]>(*IMAGE) };

/// Carry out the transfer a buffer describes: read block b_blkno of the
/// disk into the buffer's memory if B_READ is set, write it from there if
/// not. Then report it finished.
///
/// V6: sys/dmr/rk.c:rkstrategy, rkstart and rkintr. A real disk takes
/// milliseconds, so rkstrategy only puts the buffer on the driver's queue
/// and starts the disk if it is idle; much later the disk interrupts, and
/// rkintr calls iodone and starts the next transfer. Memory can be copied
/// on the spot, so this has no queue and no interrupt, and the transfer is
/// already done when this returns.
pub fn rdstrategy(bp: usize) {
    let blkno = buf[bp].b_blkno.load(Relaxed);
    // V6: if (bp->b_blkno >= NRKBLK*d) -- off the end of the disk.
    // There is one RAM disk, minor device 0.
    if minor(buf[bp].b_dev.load(Relaxed)) != 0 || blkno >= NRDBLK {
        buf[bp].b_flags.fetch_or(B_ERROR, Relaxed);
        iodone(bp);
        return;
    }
    let core = b_addr(bp);
    let disk = &rd[blkno * 512..][..512];
    if buf[bp].b_flags.load(Relaxed) & B_READ != 0 {
        for (c, d) in core.iter().zip(disk) {
            c.store(d.load(Relaxed), Relaxed);
        }
    } else {
        for (c, d) in core.iter().zip(disk) {
            d.store(c.load(Relaxed), Relaxed);
        }
    }
    iodone(bp);
}
