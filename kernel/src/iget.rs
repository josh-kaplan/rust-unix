//! Getting hold of inodes, and letting go of them.
//!
//! V6: sys/ken/iget.c, all of it: iget, iput, iupdat, itrunc, maknode,
//! wdir. prele is from sys/ken/pipe.c.
//!
//! An inode is named by its index in inode.rs:inode, where V6 has a
//! pointer.

use core::sync::atomic::Ordering::Relaxed;

use crate::alloc::{free, getfs, ialloc, ifree};
use crate::bio::{bread, brelse, bwrite, setword, word};
use crate::buf::{B_ERROR, buf};
use crate::clock::time;
use crate::filsys::mount;
use crate::inode::{IACC, IALLOC, IFBLK, IFCHR, ILARG, ILOCK, IMOUNT, IUPD, IWANT, Inode, inode};
use crate::param::{DIRSIZ, PINOD, ROOTINO};
use crate::prf::{panic, printf};
use crate::rdwri::writei;
use crate::slp::{chan, sleep, wakeup};
use crate::user::{ENFILE, u};

/// Where inode number ino is on its disk: the block, and the offset within
/// it in 16-bit words. Inodes are 32 bytes, 16 to a block, and number 1 is
/// at the start of block 2.
///
/// V6: ldiv(ino+31, 16) and 32*lrem(ino+31, 16).
pub fn iaddr(ino: usize) -> (usize, usize) {
    ((ino + 31) / 16, 16 * ((ino + 31) % 16))
}

/// Fill inode p in from the copy on the disk, at word o of buffer bp. The
/// disk inode is: i_mode; i_nlink and i_uid, a byte each; i_gid and the top
/// byte of the size; the rest of the size; and eight block numbers. (Two
/// times follow, which the kernel never reads.)
///
/// V6: the loop "while(ip2 < &p->i_addr[8]) *ip2++ = *ip1++;" in iget,
/// which works because the two structs are laid out alike from i_mode on.
fn iread(p: &Inode, bp: usize, o: usize) {
    p.i_mode.store(word(bp, o), Relaxed);
    let [nlink, uid] = word(bp, o + 1).to_le_bytes();
    let [gid, size0] = word(bp, o + 2).to_le_bytes();
    p.i_nlink.store(nlink as i8, Relaxed);
    p.i_uid.store(uid, Relaxed);
    p.i_gid.store(gid, Relaxed);
    p.i_size
        .store((size0 as usize) << 16 | word(bp, o + 3) as usize, Relaxed);
    for (i, a) in p.i_addr.iter().enumerate() {
        a.store(word(bp, o + 4 + i) as usize, Relaxed);
    }
}

/// The reverse of iread.
///
/// V6: the same loop the other way round, in iupdat.
fn iwrite(p: &Inode, bp: usize, o: usize) {
    setword(bp, o, p.i_mode.load(Relaxed));
    let nlink = p.i_nlink.load(Relaxed) as u8;
    setword(
        bp,
        o + 1,
        u16::from_le_bytes([nlink, p.i_uid.load(Relaxed)]),
    );
    let size = p.i_size.load(Relaxed);
    setword(
        bp,
        o + 2,
        u16::from_le_bytes([p.i_gid.load(Relaxed), (size >> 16) as u8]),
    );
    setword(bp, o + 3, size as u16);
    for (i, a) in p.i_addr.iter().enumerate() {
        setword(bp, o + 4 + i, a.load(Relaxed) as u16);
    }
}

/// Look up an inode by device,inumber. If it is in core (in the inode
/// structure), honor the locking protocol. If it is not in core, read it in
/// from the specified device. If the inode is mounted on, perform the
/// indicated indirection. In all cases, a pointer to a locked inode
/// structure is returned.
///
/// printf warning: no inodes -- if the inode structure is full
/// panic: no imt -- if the mounted file system is not in the mount table.
///     "cannot happen"
///
/// V6: sys/ken/iget.c:iget.
// SECURITY(V6): nothing checks that ino is an inode this filesystem has.
// The number can come from a directory or from the super block's list of
// free inodes, both read from the disk. A number past the inode blocks
// makes this read file data as if it were an inode. The read stays inside
// the disk: the driver refuses a block past the end.
pub fn iget(mut dev: i32, mut ino: usize) -> Option<usize> {
    'lp: loop {
        let mut ip = None;
        for (i, p) in inode.iter().enumerate() {
            if dev == p.i_dev.load(Relaxed) && ino == p.i_number.load(Relaxed) {
                if p.i_flag.load(Relaxed) & ILOCK != 0 {
                    p.i_flag.fetch_or(IWANT, Relaxed);
                    sleep(chan(p), PINOD);
                    continue 'lp;
                }
                if p.i_flag.load(Relaxed) & IMOUNT != 0 {
                    for m in mount.iter() {
                        if m.m_inodp.load(Relaxed) == i {
                            dev = m.m_dev.load(Relaxed);
                            ino = ROOTINO;
                            continue 'lp;
                        }
                    }
                    panic("no imt");
                }
                p.i_count.fetch_add(1, Relaxed);
                p.i_flag.fetch_or(ILOCK, Relaxed);
                return Some(i);
            }
            if ip.is_none() && p.i_count.load(Relaxed) == 0 {
                ip = Some(i);
            }
        }
        let Some(i) = ip else {
            printf("Inode table overflow\n", &[]);
            u().u_error.store(ENFILE, Relaxed);
            return None;
        };
        let p = &inode[i];
        p.i_dev.store(dev, Relaxed);
        p.i_number.store(ino, Relaxed);
        p.i_flag.store(ILOCK, Relaxed);
        p.i_count.fetch_add(1, Relaxed);
        // V6: p->i_lastr = -1;
        p.i_lastr.store(usize::MAX, Relaxed);
        let (bn, o) = iaddr(ino);
        let bp = bread(dev, bn);
        // Check I/O errors
        if buf[bp].b_flags.load(Relaxed) & B_ERROR != 0 {
            brelse(bp);
            // SECURITY(V6): this iput acts on whatever the slot held
            // before. If that left i_nlink at 0, iput "deletes" a file
            // that was never read: it puts ino on the free inode list.
            iput(i);
            return None;
        }
        iread(p, bp, o);
        brelse(bp);
        return Some(i);
    }
}

/// Decrement reference count of an inode structure. On the last reference,
/// write the inode out and if necessary, truncate and deallocate the file.
///
/// V6: sys/ken/iget.c:iput.
// SECURITY(V6): this always ends by unlocking the inode, whoever locked it.
// A caller that holds a reference but not the lock (exit, giving up its
// current directory) can unlock an inode that another process has locked
// and is asleep in the middle of using.
pub fn iput(p: usize) {
    let rp = &inode[p];
    if rp.i_count.load(Relaxed) == 1 {
        rp.i_flag.fetch_or(ILOCK, Relaxed);
        if rp.i_nlink.load(Relaxed) <= 0 {
            itrunc(p);
            rp.i_mode.store(0, Relaxed);
            ifree(rp.i_dev.load(Relaxed), rp.i_number.load(Relaxed));
        }
        iupdat(p, time.load(Relaxed));
        prele(p);
        rp.i_flag.store(0, Relaxed);
        rp.i_number.store(0, Relaxed);
    }
    rp.i_count.fetch_sub(1, Relaxed);
    prele(p);
}

/// Check accessed and update flags on an inode structure. If either is on,
/// update the inode with the corresponding dates set to the argument tm.
///
/// V6: sys/ken/iget.c:iupdat.
pub fn iupdat(p: usize, tm: u32) {
    let rp = &inode[p];
    if rp.i_flag.load(Relaxed) & (IUPD | IACC) != 0 {
        if getfs(rp.i_dev.load(Relaxed)).s_ronly.load(Relaxed) != 0 {
            return;
        }
        let (bn, o) = iaddr(rp.i_number.load(Relaxed));
        let bp = bread(rp.i_dev.load(Relaxed), bn);
        iwrite(rp, bp, o);
        // The two times follow the block numbers, each as two words, high
        // word first: when the file was last read, then last changed.
        if rp.i_flag.load(Relaxed) & IACC != 0 {
            let now = time.load(Relaxed);
            setword(bp, o + 12, (now >> 16) as u16);
            setword(bp, o + 13, now as u16);
        }
        if rp.i_flag.load(Relaxed) & IUPD != 0 {
            setword(bp, o + 14, (tm >> 16) as u16);
            setword(bp, o + 15, tm as u16);
        }
        bwrite(bp);
    }
}

/// Free all the disk blocks associated with the specified inode structure.
/// The blocks of the file are removed in reverse order. This FILO algorithm
/// will tend to maintain a contiguous free list much longer than FIFO.
///
/// V6: sys/ken/iget.c:itrunc.
pub fn itrunc(ip: usize) {
    let rp = &inode[ip];
    let dev = rp.i_dev.load(Relaxed);
    // V6's test is exactly this. IFCHR&IFBLK is the one bit the two share,
    // so it is true of both kinds of device file, whose i_addr[0] is a
    // device number and not a block.
    if rp.i_mode.load(Relaxed) & (IFCHR & IFBLK) != 0 {
        return;
    }
    for i in (0..8).rev() {
        let a = rp.i_addr[i].load(Relaxed);
        if a != 0 {
            if rp.i_mode.load(Relaxed) & ILARG != 0 {
                // An indirect block: free the blocks it lists.
                //
                // V6 starts each of these scans at "bp->b_addr+512", one
                // word past the end of the block. That is why its buffers
                // are 514 bytes. Ours start at the last word.
                let bp = bread(dev, a);
                for c in (0..256).rev() {
                    let cp = word(bp, c) as usize;
                    if cp != 0 {
                        if i == 7 {
                            // The last entry is doubly indirect: cp is an
                            // indirect block too.
                            let dp = bread(dev, cp);
                            for e in (0..256).rev() {
                                let ep = word(dp, e) as usize;
                                if ep != 0 {
                                    free(dev, ep);
                                }
                            }
                            brelse(dp);
                        }
                        free(dev, cp);
                    }
                }
                brelse(bp);
            }
            free(dev, a);
            rp.i_addr[i].store(0, Relaxed);
        }
    }
    rp.i_mode.fetch_and(!ILARG, Relaxed);
    rp.i_size.store(0, Relaxed);
    rp.i_flag.fetch_or(IUPD, Relaxed);
}

/// Make a new file, in the directory and with the name that a call to
/// namei has just left in u_pdir and u_dbuf.
///
/// V6: sys/ken/iget.c:maknode.
pub fn maknode(mode: u16) -> Option<usize> {
    let up = u();
    // SECURITY(V6): if wdir cannot write the directory entry (the disk is
    // full and the directory needs another block), the new inode stays
    // allocated with a link count of 1 and no name, and is lost until the
    // filesystem is rebuilt. Any user who can fill the disk can use up the
    // inodes this way.
    let ip = ialloc(inode[up.u_pdir.load(Relaxed)].i_dev.load(Relaxed))?;
    let p = &inode[ip];
    p.i_flag.fetch_or(IACC | IUPD, Relaxed);
    p.i_mode.store(mode | IALLOC, Relaxed);
    p.i_nlink.store(1, Relaxed);
    p.i_uid.store(up.u_uid.load(Relaxed), Relaxed);
    p.i_gid.store(up.u_gid.load(Relaxed), Relaxed);
    wdir(ip);
    Some(ip)
}

/// Write a directory entry with parameters left as side effects to a call
/// to namei.
///
/// V6: sys/ken/iget.c:wdir. The entry is built in u_dent and written to
/// the directory u_pdir, at u_offset, as 16 bytes of an ordinary file.
pub fn wdir(ip: usize) {
    let up = u();
    let [lo, hi] = (inode[ip].i_number.load(Relaxed) as u16).to_le_bytes();
    up.u_dent[0].store(lo, Relaxed);
    up.u_dent[1].store(hi, Relaxed);
    for (cp1, cp2) in up.u_name().iter().zip(&up.u_dbuf) {
        cp1.store(cp2.load(Relaxed), Relaxed);
    }
    up.u_count.store(DIRSIZ + 2, Relaxed);
    up.u_segflg.store(1, Relaxed);
    // V6: u.u_base = &u.u_dent; -- see subr.rs:passc.
    up.u_base.store(0, Relaxed);
    writei(up.u_pdir.load(Relaxed));
    iput(up.u_pdir.load(Relaxed));
}

/// Unlock an inode. If WANT bit is on, wakeup.
///
/// V6: sys/ken/pipe.c:prele, "Unlock a pipe ... This routine is also used
/// to unlock inodes in general."
pub fn prele(ip: usize) {
    let rp = &inode[ip];
    rp.i_flag.fetch_and(!ILOCK, Relaxed);
    if rp.i_flag.load(Relaxed) & IWANT != 0 {
        rp.i_flag.fetch_and(!IWANT, Relaxed);
        wakeup(chan(rp));
    }
}
