//! The inode table: the kernel's working copies of the inodes in use.
//!
//! V6: sys/inode.h.

// Several flags and modes have no user yet.
#![allow(dead_code)]

use core::sync::atomic::{AtomicI8, AtomicI32, AtomicU8, AtomicU16, AtomicUsize};

use crate::param::{NINODE, NULL};

/// The I node is the focus of all file activity in unix. There is a unique
/// inode allocated for each active file, each current directory, each
/// mounted-on file, text file, and the root. An inode is 'named' by its
/// dev/inumber pair. (iget/iget.rs) Data, from mode on, is read in from
/// permanent inode on volume.
///
/// V6: sys/inode.h:struct inode. The size is one number here; V6 splits its
/// 24 bits into i_size0 (the top 8) and i_size1, because the PDP-11's
/// integers are 16 bits, and that split is kept on the disk (iget.rs).
pub struct Inode {
    pub i_flag: AtomicU8,
    /// reference count
    pub i_count: AtomicUsize,
    /// device where inode resides
    pub i_dev: AtomicI32,
    /// i number, 1-to-1 with device address
    pub i_number: AtomicUsize,
    pub i_mode: AtomicU16,
    /// directory entries
    pub i_nlink: AtomicI8,
    /// owner
    pub i_uid: AtomicU8,
    /// group of owner
    pub i_gid: AtomicU8,
    /// size of the file in bytes
    pub i_size: AtomicUsize,
    /// device addresses constituting file
    pub i_addr: [AtomicUsize; 8],
    /// last logical block read (for read-ahead)
    pub i_lastr: AtomicUsize,
}

/// V6: sys/inode.h:inode.
pub static inode: [Inode; NINODE] = [const {
    Inode {
        i_flag: AtomicU8::new(0),
        i_count: AtomicUsize::new(0),
        i_dev: AtomicI32::new(0),
        i_number: AtomicUsize::new(0),
        i_mode: AtomicU16::new(0),
        i_nlink: AtomicI8::new(0),
        i_uid: AtomicU8::new(0),
        i_gid: AtomicU8::new(0),
        i_size: AtomicUsize::new(0),
        i_addr: [const { AtomicUsize::new(0) }; 8],
        i_lastr: AtomicUsize::new(0),
    }
}; NINODE];

/// pointer to inode of root directory (an index into inode)
///
/// V6: sys/systm.h:rootdir.
pub static rootdir: AtomicUsize = AtomicUsize::new(NULL);

// flags
/// inode is locked
pub const ILOCK: u8 = 0o1;
/// inode has been modified
pub const IUPD: u8 = 0o2;
/// inode access time to be updated
pub const IACC: u8 = 0o4;
/// inode is mounted on
pub const IMOUNT: u8 = 0o10;
/// some process waiting on lock
pub const IWANT: u8 = 0o20;
/// inode is pure text prototype
pub const ITEXT: u8 = 0o40;

// modes
/// file is used
pub const IALLOC: u16 = 0o100000;
/// type of file
pub const IFMT: u16 = 0o60000;
/// directory
pub const IFDIR: u16 = 0o40000;
/// character special
pub const IFCHR: u16 = 0o20000;
/// block special, 0 is regular
pub const IFBLK: u16 = 0o60000;
/// large addressing algorithm
pub const ILARG: u16 = 0o10000;
/// set user id on execution
pub const ISUID: u16 = 0o4000;
/// set group id on execution
pub const ISGID: u16 = 0o2000;
/// save swapped text even after use
pub const ISVTX: u16 = 0o1000;
/// read, write, execute permissions
pub const IREAD: u16 = 0o400;
pub const IWRITE: u16 = 0o200;
pub const IEXEC: u16 = 0o100;
