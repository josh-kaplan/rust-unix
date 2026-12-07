//! The super block, and the table of mounted filesystems.
//!
//! V6: sys/filsys.h, and struct mount in sys/systm.h.

use core::sync::atomic::{
    AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicUsize, Ordering::Relaxed,
};

use crate::bio::{setword, word};
use crate::param::{NMOUNT, NULL};

/// Definition of the unix super block: the kernel's working copy of block 1
/// of a mounted filesystem. See alloc.rs for general alloc/free routines
/// for free list and I list.
///
/// V6: sys/filsys.h:struct filsys. In V6 this struct *is* the layout of
/// the block on the disk, and the working copy is a buffer: "a disk block
/// is ripped off for storage", from the buffer cache, for as long as the
/// filesystem is mounted, and the kernel reads and writes the fields
/// through a pointer into it. Here the working copy is an ordinary struct
/// in the mount table, with every field at its natural size, and `read`
/// and `write` below convert from and to the disk's layout.
pub struct Filsys {
    /// size in blocks of I list
    pub s_isize: AtomicUsize,
    /// size in blocks of entire volume
    pub s_fsize: AtomicUsize,
    /// number of in core free blocks (0-100)
    pub s_nfree: AtomicUsize,
    /// in core free blocks
    pub s_free: [AtomicUsize; 100],
    /// number of in core I nodes (0-100)
    pub s_ninode: AtomicUsize,
    /// in core free I nodes
    pub s_inode: [AtomicUsize; 100],
    /// lock during free list manipulation
    pub s_flock: AtomicU8,
    /// lock during I list manipulation
    pub s_ilock: AtomicU8,
    /// super block modified flag
    pub s_fmod: AtomicU8,
    /// mounted read-only flag
    pub s_ronly: AtomicU8,
    /// current date of last update
    pub s_time: AtomicU32,
}

impl Filsys {
    const fn new() -> Filsys {
        Filsys {
            s_isize: AtomicUsize::new(0),
            s_fsize: AtomicUsize::new(0),
            s_nfree: AtomicUsize::new(0),
            s_free: [const { AtomicUsize::new(0) }; 100],
            s_ninode: AtomicUsize::new(0),
            s_inode: [const { AtomicUsize::new(0) }; 100],
            s_flock: AtomicU8::new(0),
            s_ilock: AtomicU8::new(0),
            s_fmod: AtomicU8::new(0),
            s_ronly: AtomicU8::new(0),
            s_time: AtomicU32::new(0),
        }
    }

    /// Fill this super block in from buffer bp, which holds block 1 of a
    /// disk. The layout, in 16-bit words: s_isize, s_fsize, s_nfree,
    /// s_free[100], s_ninode, s_inode[100], four one-byte flags, and the
    /// two halves of s_time, high half first.
    ///
    /// V6: bcopy(bp->b_addr, cp->b_addr, 256) in iinit.
    pub fn read(&self, bp: usize) {
        self.s_isize.store(word(bp, 0) as usize, Relaxed);
        self.s_fsize.store(word(bp, 1) as usize, Relaxed);
        self.s_nfree.store(word(bp, 2) as usize, Relaxed);
        for (i, f) in self.s_free.iter().enumerate() {
            f.store(word(bp, 3 + i) as usize, Relaxed);
        }
        self.s_ninode.store(word(bp, 103) as usize, Relaxed);
        for (i, f) in self.s_inode.iter().enumerate() {
            f.store(word(bp, 104 + i) as usize, Relaxed);
        }
        let [flock, ilock] = word(bp, 204).to_le_bytes();
        let [fmod, ronly] = word(bp, 205).to_le_bytes();
        self.s_flock.store(flock, Relaxed);
        self.s_ilock.store(ilock, Relaxed);
        self.s_fmod.store(fmod, Relaxed);
        self.s_ronly.store(ronly, Relaxed);
        let time = (word(bp, 206) as u32) << 16 | word(bp, 207) as u32;
        self.s_time.store(time, Relaxed);
    }

    /// Lay this super block out in buffer bp, as it goes on the disk.
    ///
    /// V6: bcopy(ip, bp->b_addr, 256) in update.
    pub fn write(&self, bp: usize) {
        setword(bp, 0, self.s_isize.load(Relaxed) as u16);
        setword(bp, 1, self.s_fsize.load(Relaxed) as u16);
        setword(bp, 2, self.s_nfree.load(Relaxed) as u16);
        for (i, f) in self.s_free.iter().enumerate() {
            setword(bp, 3 + i, f.load(Relaxed) as u16);
        }
        setword(bp, 103, self.s_ninode.load(Relaxed) as u16);
        for (i, f) in self.s_inode.iter().enumerate() {
            setword(bp, 104 + i, f.load(Relaxed) as u16);
        }
        let flags =
            [&self.s_flock, &self.s_ilock, &self.s_fmod, &self.s_ronly].map(|f| f.load(Relaxed));
        setword(bp, 204, u16::from_le_bytes([flags[0], flags[1]]));
        setword(bp, 205, u16::from_le_bytes([flags[2], flags[3]]));
        let time = self.s_time.load(Relaxed);
        setword(bp, 206, (time >> 16) as u16);
        setword(bp, 207, time as u16);
        // V6: int pad[50].
        for i in 208..256 {
            setword(bp, i, 0);
        }
    }
}

/// Mount structure. One allocated on every mount. Used to find the super
/// block.
///
/// V6: sys/systm.h:struct mount.
pub struct Mount {
    /// device mounted
    pub m_dev: AtomicI32,
    /// Is this entry in use? V6: m_bufp != NULL.
    pub m_inuse: AtomicBool,
    /// The super block. V6: m_bufp, "pointer to superblock": the buffer
    /// that holds it.
    pub m_filsys: Filsys,
    /// pointer to mounted on inode (an index into inode)
    pub m_inodp: AtomicUsize,
}

/// V6: sys/systm.h:mount.
pub static mount: [Mount; NMOUNT] = [const {
    Mount {
        m_dev: AtomicI32::new(0),
        m_inuse: AtomicBool::new(false),
        m_filsys: Filsys::new(),
        m_inodp: AtomicUsize::new(NULL),
    }
}; NMOUNT];
