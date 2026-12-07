//! System calls about files, continued: stat, fstat, dup.
//!
//! V6: sys/ken/sys3.c. Translated: fstat, stat, stat1, dup. Not yet: smount,
//! sumount, getmdev (mounting a second filesystem).

use core::sync::atomic::Ordering::Relaxed;

use crate::bio::{bread, brelse, word};
use crate::clock::time;
use crate::file::file;
use crate::fio::{getf, ufalloc};
use crate::iget::{iaddr, iput, iupdat};
use crate::inode::inode;
use crate::mmu::subyte;
use crate::nami::{namei, uchar};
use crate::trap::Frame;
use crate::user::{EFAULT, u};

/// the fstat system call.
///
/// V6: sys/ken/sys3.c:fstat. The file descriptor is in r0 and the argument
/// is the address of a buffer for the result.
pub fn fstat(frame: &mut Frame) {
    let Some(fp) = getf(frame.x[0] as usize) else {
        return;
    };
    stat1(file[fp].f_inode.load(Relaxed), u().u_arg[0].load(Relaxed));
}

/// the stat system call.
///
/// V6: sys/ken/sys3.c:stat. The arguments are a file name and the address
/// of a buffer for the result.
pub fn stat(_frame: &mut Frame) {
    let Some(ip) = namei(&mut uchar, 0) else {
        return;
    };
    stat1(ip, u().u_arg[1].load(Relaxed));
    iput(ip);
}

/// The basic routine for fstat and stat: get the inode and pass appropriate
/// parts back.
///
/// V6: sys/ken/sys3.c:stat1. What the user gets is 36 bytes, in V6's layout
/// exactly: eighteen 16-bit words.
///
///     0       the device the file is on
///     1       its inode number
///     2       i_mode: type and permissions
///     3       the number of links, and the owner, a byte each
///     4       the group, and the top byte of the size
///     5       the rest of the size
///     6-13    i_addr: the block numbers
///     14-15   the time the file was last read, high word first
///     16-17   the time it was last changed
///
/// In V6 the first fourteen are simply the words of the in-core inode from
/// i_dev on, which is laid out that way on purpose. Ours is not, so they
/// are put together here. The times are only on the disk.
fn stat1(ip: usize, ub: usize) {
    // Bring the copy on the disk up to date first: the times are read from
    // there.
    iupdat(ip, time.load(Relaxed));
    let rp = &inode[ip];
    let (bn, o) = iaddr(rp.i_number.load(Relaxed));
    let bp = bread(rp.i_dev.load(Relaxed), bn);
    let size = rp.i_size.load(Relaxed);
    let mut w = [0u16; 18];
    w[0] = rp.i_dev.load(Relaxed) as u16;
    w[1] = rp.i_number.load(Relaxed) as u16;
    w[2] = rp.i_mode.load(Relaxed);
    w[3] = rp.i_nlink.load(Relaxed) as u8 as u16 | (rp.i_uid.load(Relaxed) as u16) << 8;
    w[4] = rp.i_gid.load(Relaxed) as u16 | ((size >> 16) as u16) << 8;
    w[5] = size as u16;
    for (i, a) in rp.i_addr.iter().enumerate() {
        w[6 + i] = a.load(Relaxed) as u16;
    }
    for i in 0..4 {
        w[14 + i] = word(bp, o + 12 + i);
    }
    brelse(bp);
    // V6: suword(ub, ...) for each word, with the result ignored: a bad
    // buffer address is silently not written. Ours is an error.
    for (i, w) in w.iter().enumerate() {
        let [lo, hi] = w.to_le_bytes();
        if subyte(ub.wrapping_add(2 * i), lo) < 0 || subyte(ub.wrapping_add(2 * i + 1), hi) < 0 {
            u().u_error.store(EFAULT, Relaxed);
            return;
        }
    }
}

/// the dup system call: a second file descriptor for an open file. Both
/// point at the same file structure, so they share one offset.
///
/// V6: sys/ken/sys3.c:dup. The descriptor to copy is in r0, and the new one
/// comes back there (ufalloc leaves it).
pub fn dup(frame: &mut Frame) {
    let Some(fp) = getf(frame.x[0] as usize) else {
        return;
    };
    let Some(i) = ufalloc(frame) else {
        return;
    };
    u().u_ofile[i].store(fp, Relaxed);
    file[fp].f_count.fetch_add(1, Relaxed);
}
