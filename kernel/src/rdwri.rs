//! Reading and writing files, given an inode.
//!
//! V6: sys/ken/rdwri.c. Translated: readi, writei, iomove. V6's min and max
//! are Rust's.

use core::sync::atomic::Ordering::Relaxed;

use crate::bio::{b_addr, bawrite, bdwrite, bread, breada, brelse, getblk};
use crate::buf::{B_READ, B_WRITE};
use crate::conf::{cdevsw, major};
use crate::inode::{IACC, IFBLK, IFCHR, IFMT, IUPD, inode};
use crate::mmu::{copyin, copyout};
use crate::subr::{bmap, cpass, passc, rablock};
use crate::user::{EFAULT, u};

/// Read the file corresponding to the inode pointed at by the argument.
/// The actual read arguments are found in the variables:
///     u_base      core address for destination
///     u_offset    byte offset in file
///     u_count     number of bytes to read
///     u_segflg    read to kernel/user
///
/// V6: sys/ken/rdwri.c:readi.
pub fn readi(aip: usize) {
    let ip = &inode[aip];
    let up = u();
    if up.u_count.load(Relaxed) == 0 {
        return;
    }
    ip.i_flag.fetch_or(IACC, Relaxed);
    if ip.i_mode.load(Relaxed) & IFMT == IFCHR {
        let dev = ip.i_addr[0].load(Relaxed) as i32;
        (cdevsw[major(dev)].d_read)(dev);
        return;
    }

    loop {
        // lbn is the block of the file the offset is in, on is the offset
        // within that block, and n is how much of the block is wanted.
        let lbn = up.u_offset.load(Relaxed) >> 9;
        let mut bn = lbn;
        let on = up.u_offset.load(Relaxed) & 0o777;
        let mut n = (512 - on).min(up.u_count.load(Relaxed));
        let dn;
        if ip.i_mode.load(Relaxed) & IFMT != IFBLK {
            // Not past the end of the file.
            // V6: dn = dpcmp(size, offset); if(dn <= 0) return;
            let size = ip.i_size.load(Relaxed);
            let offset = up.u_offset.load(Relaxed);
            if size <= offset {
                return;
            }
            n = n.min(size - offset);
            bn = bmap(aip, lbn);
            if bn == 0 {
                return;
            }
            dn = ip.i_dev.load(Relaxed);
        } else {
            // A block device read as a file: block n of the file is block
            // n of the device.
            dn = ip.i_addr[0].load(Relaxed) as i32;
            rablock.store(bn + 1, Relaxed);
        }
        // Reading the file in order? Then start on the next block too.
        let bp = if ip.i_lastr.load(Relaxed).wrapping_add(1) == lbn {
            breada(dn, bn, rablock.load(Relaxed))
        } else {
            bread(dn, bn)
        };
        ip.i_lastr.store(lbn, Relaxed);
        iomove(bp, on, n, B_READ);
        brelse(bp);
        if !(up.u_error.load(Relaxed) == 0 && up.u_count.load(Relaxed) != 0) {
            break;
        }
    }
}

/// Write the file corresponding to the inode pointed at by the argument.
/// The actual write arguments are found in the variables:
///     u_base      core address for source
///     u_offset    byte offset in file
///     u_count     number of bytes to write
///     u_segflg    write to kernel/user
///
/// V6: sys/ken/rdwri.c:writei.
pub fn writei(aip: usize) {
    let ip = &inode[aip];
    let up = u();
    ip.i_flag.fetch_or(IACC | IUPD, Relaxed);
    if ip.i_mode.load(Relaxed) & IFMT == IFCHR {
        let dev = ip.i_addr[0].load(Relaxed) as i32;
        (cdevsw[major(dev)].d_write)(dev);
        return;
    }
    if up.u_count.load(Relaxed) == 0 {
        return;
    }

    loop {
        let mut bn = up.u_offset.load(Relaxed) >> 9;
        let on = up.u_offset.load(Relaxed) & 0o777;
        let n = (512 - on).min(up.u_count.load(Relaxed));
        let dn = if ip.i_mode.load(Relaxed) & IFMT != IFBLK {
            // bmap allocates the block if the file does not have it yet.
            bn = bmap(aip, bn);
            if bn == 0 {
                return;
            }
            ip.i_dev.load(Relaxed)
        } else {
            ip.i_addr[0].load(Relaxed) as i32
        };
        // A whole block is about to be overwritten, so there is no need to
        // read what is there now.
        let bp = if n == 512 {
            getblk(dn, bn)
        } else {
            bread(dn, bn)
        };
        iomove(bp, on, n, B_WRITE);
        if up.u_error.load(Relaxed) != 0 {
            brelse(bp);
        } else if up.u_offset.load(Relaxed) & 0o777 == 0 {
            // Finished this block: write it now, without waiting.
            bawrite(bp);
        } else {
            // More will probably follow in the same block: write it later.
            bdwrite(bp);
        }
        // V6: if(dpcmp(size, offset) < 0 && (ip->i_mode&(IFBLK&IFCHR)) == 0)
        if ip.i_size.load(Relaxed) < up.u_offset.load(Relaxed)
            && ip.i_mode.load(Relaxed) & (IFBLK & IFCHR) == 0
        {
            ip.i_size.store(up.u_offset.load(Relaxed), Relaxed);
        }
        ip.i_flag.fetch_or(IUPD, Relaxed);
        if !(up.u_error.load(Relaxed) == 0 && up.u_count.load(Relaxed) != 0) {
            break;
        }
    }
}

/// Move 'an' bytes at byte location &bp->b_addr[o] to/from (flag) the
/// user/kernel (u.segflg) area starting at u.base. Update all the arguments
/// by the number of bytes moved.
///
/// V6: sys/ken/rdwri.c:iomove. V6 has two algorithms for a user copy: the
/// assembly routines copyin and copyout, which move 16-bit words, when
/// everything is at an even address, and byte by byte otherwise. Ours has
/// no need of even addresses.
fn iomove(bp: usize, o: usize, an: usize, flag: usize) {
    let up = u();
    let n = an;
    let cp = &b_addr(bp)[o..o + n];
    if up.u_segflg.load(Relaxed) == 0 {
        let bad = if flag == B_WRITE {
            copyin(up.u_base.load(Relaxed), cp)
        } else {
            copyout(cp, up.u_base.load(Relaxed))
        };
        if bad {
            up.u_error.store(EFAULT, Relaxed);
            return;
        }
        up.u_base.fetch_add(n, Relaxed);
        up.u_offset.fetch_add(n, Relaxed);
        up.u_count.fetch_sub(n, Relaxed);
        return;
    }
    if flag == B_WRITE {
        for c in cp {
            let t = cpass();
            if t < 0 {
                return;
            }
            c.store(t as u8, Relaxed);
        }
    } else {
        for c in cp {
            if passc(c.load(Relaxed)) < 0 {
                return;
            }
        }
    }
}
