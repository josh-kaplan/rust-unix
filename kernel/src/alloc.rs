//! Allocating disk blocks (and, soon, inodes) from a filesystem's free
//! lists.
//!
//! V6: sys/ken/alloc.c, all of it: iinit, alloc, free, badblock, ialloc,
//! ifree, getfs, update.

use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::bio::{bflush, bread, brelse, bwrite, clrbuf, getblk, setword, word};
use crate::clock::time;
use crate::conf::{NODEV, bdevsw, major, rootdev};
use crate::filsys::{Filsys, mount};
use crate::iget::{iget, iput, iupdat, prele};
use crate::inode::{ILOCK, inode};
use crate::param::PINOD;
use crate::prf::{panic, prdev};
use crate::slp::{chan, sleep, wakeup};
use crate::user::{ENOSPC, u};

/// iinit is called once (from main) very early in initialization. It reads
/// the root's super block and initializes the current date from the last
/// modified date.
///
/// panic: iinit -- cannot read the super block. Usually because of an IO
/// error.
///
/// V6: sys/ken/alloc.c:iinit.
pub fn iinit() {
    (bdevsw[major(rootdev)].d_open)(rootdev, 1);
    let bp = bread(rootdev, 1);
    if u().u_error.load(Relaxed) != 0 {
        panic("iinit");
    }
    // V6: cp = getblk(NODEV); bcopy(bp->b_addr, cp->b_addr, 256);
    //     mount[0].m_bufp = cp;
    // The working copy is a second buffer. Ours is in the mount table
    // (filsys.rs).
    let cp = &mount[0].m_filsys;
    cp.read(bp);
    brelse(bp);
    mount[0].m_inuse.store(true, Relaxed);
    mount[0].m_dev.store(rootdev, Relaxed);
    cp.s_flock.store(0, Relaxed);
    cp.s_ilock.store(0, Relaxed);
    cp.s_ronly.store(0, Relaxed);
    time.store(cp.s_time.load(Relaxed), Relaxed);
}

/// alloc will obtain the next available free disk block from the free list
/// of the specified device. The super block has up to 100 remembered free
/// blocks; the last of these is read to obtain 100 more . . .
///
/// no space on dev x/y -- when the free list is exhausted.
///
/// Returns the block's buffer, cleared to zeros, or None.
///
/// V6: sys/ken/alloc.c:alloc.
pub fn alloc(dev: i32) -> Option<usize> {
    let fp = getfs(dev);
    while fp.s_flock.load(Relaxed) != 0 {
        sleep(chan(&fp.s_flock), PINOD);
    }
    let nospace = || {
        fp.s_nfree.store(0, Relaxed);
        prdev("no space", dev);
        u().u_error.store(ENOSPC, Relaxed);
        None
    };
    let mut bno;
    loop {
        if fp.s_nfree.load(Relaxed) == 0 {
            return nospace();
        }
        bno = fp.s_free[fp.s_nfree.fetch_sub(1, Relaxed) - 1].load(Relaxed);
        if bno == 0 {
            return nospace();
        }
        if !badblock(fp, bno, dev) {
            break;
        }
    }
    if fp.s_nfree.load(Relaxed) == 0 {
        // That was the last one remembered, which makes it the block that
        // holds the next hundred: a count, then the numbers.
        fp.s_flock.fetch_add(1, Relaxed);
        let bp = bread(dev, bno);
        fp.s_nfree.store(word(bp, 0) as usize, Relaxed);
        for (i, f) in fp.s_free.iter().enumerate() {
            f.store(word(bp, 1 + i) as usize, Relaxed);
        }
        brelse(bp);
        fp.s_flock.store(0, Relaxed);
        wakeup(chan(&fp.s_flock));
    }
    let bp = getblk(dev, bno);
    clrbuf(bp);
    fp.s_fmod.store(1, Relaxed);
    Some(bp)
}

/// place the specified disk block back on the free list of the specified
/// device.
///
/// V6: sys/ken/alloc.c:free.
pub fn free(dev: i32, bno: usize) {
    let fp = getfs(dev);
    fp.s_fmod.store(1, Relaxed);
    while fp.s_flock.load(Relaxed) != 0 {
        sleep(chan(&fp.s_flock), PINOD);
    }
    if badblock(fp, bno, dev) {
        return;
    }
    if fp.s_nfree.load(Relaxed) == 0 {
        fp.s_nfree.store(1, Relaxed);
        fp.s_free[0].store(0, Relaxed);
    }
    if fp.s_nfree.load(Relaxed) >= 100 {
        // The remembered list is full. Write it into the block being
        // freed, which becomes the head of the chain.
        fp.s_flock.fetch_add(1, Relaxed);
        let bp = getblk(dev, bno);
        setword(bp, 0, fp.s_nfree.load(Relaxed) as u16);
        for (i, f) in fp.s_free.iter().enumerate() {
            setword(bp, 1 + i, f.load(Relaxed) as u16);
        }
        fp.s_nfree.store(0, Relaxed);
        bwrite(bp);
        fp.s_flock.store(0, Relaxed);
        wakeup(chan(&fp.s_flock));
    }
    fp.s_free[fp.s_nfree.fetch_add(1, Relaxed)].store(bno, Relaxed);
    fp.s_fmod.store(1, Relaxed);
}

/// Check that a block number is in the range between the I list and the
/// size of the device. This is used mainly to check that a garbage file
/// system has not been mounted.
///
/// bad block on dev x/y -- not in range
///
/// V6: sys/ken/alloc.c:badblock.
fn badblock(fp: &Filsys, bn: usize, dev: i32) -> bool {
    if bn < fp.s_isize.load(Relaxed) + 2 || bn >= fp.s_fsize.load(Relaxed) {
        prdev("bad block", dev);
        return true;
    }
    false
}

/// Allocate an unused I node on the specified device. Used with file
/// creation. The algorithm keeps up to 100 spare I nodes in the super
/// block. When this runs out, a linear search through the I list is
/// instituted to pick up 100 more.
///
/// V6: sys/ken/alloc.c:ialloc.
pub fn ialloc(dev: i32) -> Option<usize> {
    let fp = getfs(dev);
    while fp.s_ilock.load(Relaxed) != 0 {
        sleep(chan(&fp.s_ilock), PINOD);
    }
    loop {
        if fp.s_ninode.load(Relaxed) > 0 {
            let ino = fp.s_inode[fp.s_ninode.fetch_sub(1, Relaxed) - 1].load(Relaxed);
            let ip = iget(dev, ino)?;
            let p = &inode[ip];
            if p.i_mode.load(Relaxed) == 0 {
                // V6: for(bp = &ip->i_mode; bp < &ip->i_addr[8];) *bp++ = 0;
                p.i_nlink.store(0, Relaxed);
                p.i_uid.store(0, Relaxed);
                p.i_gid.store(0, Relaxed);
                p.i_size.store(0, Relaxed);
                for a in p.i_addr.iter() {
                    a.store(0, Relaxed);
                }
                fp.s_fmod.store(1, Relaxed);
                return Some(ip);
            }
            // Inode was allocated after all.
            // Look some more.
            iput(ip);
            continue;
        }
        // The list is empty: look through every inode on the disk for
        // ones that are not in use. The first word of an inode is its
        // mode, and a mode of 0 means free.
        fp.s_ilock.fetch_add(1, Relaxed);
        let mut ino = 0;
        for i in 0..fp.s_isize.load(Relaxed) {
            let bp = bread(dev, i + 2);
            for j in (0..256).step_by(16) {
                ino += 1;
                if word(bp, j) != 0 {
                    continue;
                }
                // Free on the disk, but a process may have it in core,
                // newly allocated and not yet written.
                if inode
                    .iter()
                    .any(|k| dev == k.i_dev.load(Relaxed) && ino == k.i_number.load(Relaxed))
                {
                    continue;
                }
                fp.s_inode[fp.s_ninode.fetch_add(1, Relaxed)].store(ino, Relaxed);
                if fp.s_ninode.load(Relaxed) >= 100 {
                    break;
                }
            }
            brelse(bp);
            if fp.s_ninode.load(Relaxed) >= 100 {
                break;
            }
        }
        fp.s_ilock.store(0, Relaxed);
        wakeup(chan(&fp.s_ilock));
        if fp.s_ninode.load(Relaxed) > 0 {
            continue;
        }
        prdev("Out of inodes", dev);
        u().u_error.store(ENOSPC, Relaxed);
        return None;
    }
}

/// Free the specified I node on the specified device. The algorithm stores
/// up to 100 I nodes in the super block and throws away any more.
///
/// (Thrown away is not lost: the inode's mode on the disk is 0, so the
/// next search in ialloc finds it.)
///
/// V6: sys/ken/alloc.c:ifree.
pub fn ifree(dev: i32, ino: usize) {
    let fp = getfs(dev);
    if fp.s_ilock.load(Relaxed) != 0 {
        return;
    }
    if fp.s_ninode.load(Relaxed) >= 100 {
        return;
    }
    fp.s_inode[fp.s_ninode.fetch_add(1, Relaxed)].store(ino, Relaxed);
    fp.s_fmod.store(1, Relaxed);
}

/// getfs maps a device number into a pointer to the incore super block.
/// The algorithm is a linear search through the mount table. A consistency
/// check of the in core free-block and i-node counts.
///
/// bad count on dev x/y -- the count check failed. At this point, all the
/// counts are zeroed which will almost certainly lead to "no space"
/// diagnostic
/// panic: no fs -- the device is not mounted. this "cannot happen"
///
/// V6: sys/ken/alloc.c:getfs.
pub fn getfs(dev: i32) -> &'static Filsys {
    for p in mount.iter() {
        if p.m_inuse.load(Relaxed) && p.m_dev.load(Relaxed) == dev {
            let p = &p.m_filsys;
            let n1 = p.s_nfree.load(Relaxed);
            let n2 = p.s_ninode.load(Relaxed);
            if n1 > 100 || n2 > 100 {
                prdev("bad count", dev);
                p.s_nfree.store(0, Relaxed);
                p.s_ninode.store(0, Relaxed);
            }
            return p;
        }
    }
    panic("no fs");
}

/// lock for sync
///
/// V6: sys/systm.h:updlock.
static updlock: AtomicU8 = AtomicU8::new(0);

/// update is the internal name of 'sync'. It goes through the disk queues
/// to initiate sandbagged IO; goes through the I nodes to write modified
/// nodes; and it goes through the mount table to initiate modified super
/// blocks.
///
/// V6: sys/ken/alloc.c:update.
pub fn update() {
    if updlock.load(Relaxed) != 0 {
        return;
    }
    updlock.fetch_add(1, Relaxed);
    for mp in mount.iter() {
        if mp.m_inuse.load(Relaxed) {
            let ip = &mp.m_filsys;
            if ip.s_fmod.load(Relaxed) == 0
                || ip.s_ilock.load(Relaxed) != 0
                || ip.s_flock.load(Relaxed) != 0
                || ip.s_ronly.load(Relaxed) != 0
            {
                continue;
            }
            let bp = getblk(mp.m_dev.load(Relaxed), 1);
            ip.s_fmod.store(0, Relaxed);
            ip.s_time.store(time.load(Relaxed), Relaxed);
            ip.write(bp);
            bwrite(bp);
        }
    }
    for (i, ip) in inode.iter().enumerate() {
        if ip.i_flag.load(Relaxed) & ILOCK == 0 {
            ip.i_flag.fetch_or(ILOCK, Relaxed);
            iupdat(i, time.load(Relaxed));
            prele(i);
        }
    }
    updlock.store(0, Relaxed);
    bflush(NODEV);
}
