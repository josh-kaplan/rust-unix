//! The table of open files.
//!
//! V6: sys/file.h.

use core::sync::atomic::{AtomicU8, AtomicUsize};

use crate::param::{NFILE, NULL};

/// One file structure is allocated for each open/creat/pipe call. Main use
/// is to hold the read/write pointer associated with each open file.
///
/// V6: sys/file.h:struct file.
pub struct File {
    pub f_flag: AtomicU8,
    /// reference count
    pub f_count: AtomicUsize,
    /// pointer to inode structure (an index into inode)
    pub f_inode: AtomicUsize,
    /// read/write character pointer
    pub f_offset: AtomicUsize,
}

/// V6: sys/file.h:file.
pub static file: [File; NFILE] = [const {
    File {
        f_flag: AtomicU8::new(0),
        f_count: AtomicUsize::new(0),
        f_inode: AtomicUsize::new(NULL),
        f_offset: AtomicUsize::new(0),
    }
}; NFILE];

// flags
pub const FREAD: u8 = 0o1;
pub const FWRITE: u8 = 0o2;
pub const FPIPE: u8 = 0o4;
