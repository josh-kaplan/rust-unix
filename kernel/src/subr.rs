//! Subroutines for the file code.
//!
//! V6: sys/ken/subr.c. Translated: bmap, passc, cpass. nulldev is in
//! conf.rs.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::alloc::alloc;
use crate::bio::{bdwrite, bread, brelse, setword, word};
use crate::buf::buf;
use crate::inode::{ILARG, IUPD, inode};
use crate::mmu::{fubyte, subyte};
use crate::user::{EFAULT, EFBIG, u};

/// block to be read ahead
///
/// V6: sys/systm.h:rablock.
pub static rablock: AtomicUsize = AtomicUsize::new(0);

/// Bmap defines the structure of file system storage by returning the
/// physical block number on a device given the inode and the logical block
/// number in a file. When convenient, it also leaves the physical block
/// number of the next block of the file in rablock for use in read-ahead.
///
/// A block the file does not have yet is allocated, so this is also how a
/// file grows. Returns 0 if there is no block and none could be allocated.
///
/// V6: sys/ken/subr.c:bmap.
pub fn bmap(ip: usize, bn: usize) -> usize {
    let ip = &inode[ip];
    let d = ip.i_dev.load(Relaxed);
    if bn & !0o77777 != 0 {
        u().u_error.store(EFBIG, Relaxed);
        return 0;
    }

    if ip.i_mode.load(Relaxed) & ILARG == 0 {
        // small file algorithm

        if bn & !7 == 0 {
            let mut nb = ip.i_addr[bn].load(Relaxed);
            if nb == 0
                && let Some(bp) = alloc(d)
            {
                bdwrite(bp);
                nb = buf[bp].b_blkno.load(Relaxed);
                ip.i_addr[bn].store(nb, Relaxed);
                ip.i_flag.fetch_or(IUPD, Relaxed);
            }
            rablock.store(0, Relaxed);
            if bn < 7 {
                rablock.store(ip.i_addr[bn + 1].load(Relaxed), Relaxed);
            }
            return nb;
        }

        // convert small to large
        //
        // The eight block numbers move out of the inode into a new block,
        // which becomes the file's first indirect block.

        let Some(bp) = alloc(d) else {
            return 0;
        };
        for (i, a) in ip.i_addr.iter().enumerate() {
            setword(bp, i, a.load(Relaxed) as u16);
            a.store(0, Relaxed);
        }
        ip.i_addr[0].store(buf[bp].b_blkno.load(Relaxed), Relaxed);
        bdwrite(bp);
        ip.i_mode.fetch_or(ILARG, Relaxed);
        // V6: goto large;
    }

    // large file algorithm

    let mut i = bn >> 8;
    if bn & 0o174000 != 0 {
        i = 7;
    }
    let mut nb = ip.i_addr[i].load(Relaxed);
    let mut bp;
    if nb == 0 {
        ip.i_flag.fetch_or(IUPD, Relaxed);
        let Some(b) = alloc(d) else {
            return 0;
        };
        bp = b;
        ip.i_addr[i].store(buf[bp].b_blkno.load(Relaxed), Relaxed);
    } else {
        bp = bread(d, nb);
    }

    // "huge" fetch of double indirect block

    if i == 7 {
        i = ((bn >> 8) & 0o377) - 7;
        nb = word(bp, i) as usize;
        let nbp;
        if nb == 0 {
            let Some(b) = alloc(d) else {
                brelse(bp);
                return 0;
            };
            nbp = b;
            setword(bp, i, buf[nbp].b_blkno.load(Relaxed) as u16);
            bdwrite(bp);
        } else {
            brelse(bp);
            nbp = bread(d, nb);
        }
        bp = nbp;
    }

    // normal indirect fetch

    i = bn & 0o377;
    nb = word(bp, i) as usize;
    // V6 reads the read-ahead block number after it has released the
    // buffer. We read it first.
    rablock.store(0, Relaxed);
    if i < 255 {
        rablock.store(word(bp, i + 1) as usize, Relaxed);
    }
    if nb == 0
        && let Some(nbp) = alloc(d)
    {
        nb = buf[nbp].b_blkno.load(Relaxed);
        setword(bp, i, nb as u16);
        bdwrite(nbp);
        bdwrite(bp);
    } else {
        brelse(bp);
    }
    nb
}

/// Pass back c to the user at his location u_base; update u_base, u_count,
/// and u_offset. Return -1 on the last character of the user's read.
/// u_base is in the user address space unless u_segflg is set.
///
/// V6: sys/ken/subr.c:passc. There, with u_segflg set, u_base is any
/// address in the kernel. The only thing the kernel reads or writes that
/// way so far is the directory entry u_dent, so here u_base is then an
/// offset into u_dent, and anything outside it is refused.
pub fn passc(c: u8) -> i32 {
    let up = u();
    let base = up.u_base.load(Relaxed);
    if up.u_segflg.load(Relaxed) != 0 {
        let Some(d) = up.u_dent.get(base) else {
            up.u_error.store(EFAULT, Relaxed);
            return -1;
        };
        d.store(c, Relaxed);
    } else if subyte(base, c) < 0 {
        up.u_error.store(EFAULT, Relaxed);
        return -1;
    }
    up.u_count.fetch_sub(1, Relaxed);
    up.u_offset.fetch_add(1, Relaxed);
    up.u_base.fetch_add(1, Relaxed);
    if up.u_count.load(Relaxed) == 0 { -1 } else { 0 }
}

/// Pick up and return the next character from the user's write call at
/// location u_base; update u_base, u_count, and u_offset. Return -1 when
/// u_count is exhausted. u_base is in the user's address space unless
/// u_segflg is set.
///
/// V6: sys/ken/subr.c:cpass. See passc for u_segflg.
pub fn cpass() -> i32 {
    let up = u();
    if up.u_count.load(Relaxed) == 0 {
        return -1;
    }
    let base = up.u_base.load(Relaxed);
    let c;
    if up.u_segflg.load(Relaxed) != 0 {
        let Some(d) = up.u_dent.get(base) else {
            up.u_error.store(EFAULT, Relaxed);
            return -1;
        };
        c = d.load(Relaxed) as i32;
    } else {
        c = fubyte(base);
        if c < 0 {
            up.u_error.store(EFAULT, Relaxed);
            return -1;
        }
    }
    up.u_count.fetch_sub(1, Relaxed);
    up.u_offset.fetch_add(1, Relaxed);
    up.u_base.fetch_add(1, Relaxed);
    c & 0o377
}
