//! The user structure: per-process data, and the per-process kernel stack.
//!
//! V6: sys/user.h. Only the fields that some code uses exist so far.
//!
//! In V6 there is one `u`, at a fixed kernel address, and switching process
//! means remapping that address onto a different piece of memory. Here
//! there is one User per process slot, and switching process means changing
//! which one `u()` returns. See docs/notes/005-processes.md.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::machine::{forkret, getps, savu_retu, setps, spl7};
use crate::param::{DIRSIZ, NOFILE, NPROC, NSIG, NULL};
use crate::trap::Frame;

/// Size of each process's kernel stack. (V6's whole u area, stack included,
/// is 1024 bytes.)
const KSTACK: usize = 16 * 1024;

/// A saved kernel context, as machine.s:savu_retu stores it.
///
/// V6: the two words of u.u_rsav, sp and r5.
#[repr(C)]
pub struct Rsav {
    /// x19 to x28: the registers a function must preserve for its caller.
    x19_x28: [u64; 10],
    /// x29, the frame pointer.
    fp: u64,
    /// x30, the return address: where this context resumes.
    lr: u64,
    sp: u64,
}

/// V6: sys/user.h:struct user.
#[repr(C, align(16))]
pub struct User {
    /// save r5,r6 when exchanging stacks
    u_rsav: UnsafeCell<Rsav>,
    /// flag for IO; user or kernel space
    pub u_segflg: AtomicU8,
    /// return error code
    pub u_error: AtomicU8,
    /// effective user id
    pub u_uid: AtomicU8,
    /// effective group id
    pub u_gid: AtomicU8,
    /// pointer to proc structure (here: its index in proc[])
    pub u_procp: AtomicUsize,
    /// The process's page table: the physical address of its level-1 table,
    /// or 0 if it has no user memory.
    ///
    /// V6: u_uisa[16] and u_uisd[16], "prototype of segmentation addresses"
    /// and "descriptors": the values sureg loads into the user segmentation
    /// registers.
    pub u_pgtbl: AtomicUsize,
    /// base address for IO
    pub u_base: AtomicUsize,
    /// bytes remaining for IO
    pub u_count: AtomicUsize,
    /// offset in file for IO
    pub u_offset: AtomicUsize,
    /// pointer to inode of current directory (an index into inode)
    pub u_cdir: AtomicUsize,
    /// current pathname component
    pub u_dbuf: [AtomicU8; DIRSIZ],
    /// current pointer to inode: the address, in the user program, of the
    /// next character of the path that namei is looking up
    pub u_dirp: AtomicUsize,
    /// current directory entry, as it is on the disk: an inode number in
    /// two bytes, then the name. See u_ino and u_name.
    ///
    /// V6: struct { int u_ino; char u_name[DIRSIZ]; } u_dent.
    pub u_dent: [AtomicU8; 2 + DIRSIZ],
    /// inode of parent directory of dirp
    pub u_pdir: AtomicUsize,
    /// pointers to file structures of open files (indexes into file)
    pub u_ofile: [AtomicUsize; NOFILE],
    /// arguments to current system call
    pub u_arg: [AtomicUsize; 5],
    /// disposition of signals: 0 to end the process, 1 to ignore the
    /// signal
    pub u_signal: [AtomicUsize; NSIG],
    /// catch intr from sys: set when a signal cut the system call short
    pub u_intflg: AtomicU8,
    /// kernel stack per user
    stack: UnsafeCell<[u8; KSTACK]>,
}

// SAFETY: u_rsav and stack are only ever touched through raw pointers, by
// savu_retu (with interrupts masked, on the one core we run on) and by
// `fresh` for a process that is not running. No references to their
// contents are ever created, so sharing a &User cannot alias them.
unsafe impl Sync for User {}

/// One user structure per process slot: U[i] belongs to proc[i].
static U: [User; NPROC] = [const {
    User {
        u_rsav: UnsafeCell::new(Rsav {
            x19_x28: [0; 10],
            fp: 0,
            lr: 0,
            sp: 0,
        }),
        u_segflg: AtomicU8::new(0),
        u_error: AtomicU8::new(0),
        u_uid: AtomicU8::new(0),
        u_gid: AtomicU8::new(0),
        u_procp: AtomicUsize::new(0),
        u_pgtbl: AtomicUsize::new(0),
        u_base: AtomicUsize::new(0),
        u_count: AtomicUsize::new(0),
        u_offset: AtomicUsize::new(0),
        u_cdir: AtomicUsize::new(NULL),
        u_dbuf: [const { AtomicU8::new(0) }; DIRSIZ],
        u_dirp: AtomicUsize::new(0),
        u_dent: [const { AtomicU8::new(0) }; 2 + DIRSIZ],
        u_pdir: AtomicUsize::new(NULL),
        u_ofile: [const { AtomicUsize::new(NULL) }; NOFILE],
        u_arg: [const { AtomicUsize::new(0) }; 5],
        u_signal: [const { AtomicUsize::new(0) }; NSIG],
        u_intflg: AtomicU8::new(0),
        stack: UnsafeCell::new([0; KSTACK]),
    }
}; NPROC];

/// Which entry of U is the running process's. V6's counterpart is the
/// segmentation register KISA6, which decides what memory `u` refers to.
static curu: AtomicUsize = AtomicUsize::new(0);

/// The user structure of the running process.
///
/// V6: the global `u`.
pub fn u() -> &'static User {
    &U[curu.load(Relaxed)]
}

/// The user structure of process i, running or not.
///
/// V6 has no direct equivalent: only the running process's u area is
/// mapped. To look at another's, V6 reads it from the swap device (wait)
/// or maps it temporarily.
pub fn up(i: usize) -> &'static User {
    &U[i]
}

impl User {
    /// The inode number in the current directory entry. 0 means the entry
    /// is unused.
    ///
    /// V6: u.u_dent.u_ino.
    pub fn u_ino(&self) -> usize {
        u16::from_le_bytes([self.u_dent[0].load(Relaxed), self.u_dent[1].load(Relaxed)]) as usize
    }

    /// The name in the current directory entry: DIRSIZ bytes, padded with
    /// zeros.
    ///
    /// V6: u.u_dent.u_name.
    pub fn u_name(&self) -> &[AtomicU8] {
        &self.u_dent[2..]
    }

    /// The top of this process's kernel stack: where the stack pointer is
    /// when the stack is empty. AArch64 requires it 16-byte aligned.
    fn kstack(&self) -> usize {
        (self.stack.get() as usize + KSTACK) & !15
    }
}

/// Switch to process i: save the running context in the current u area,
/// make U[i] the current u area, and resume the context saved in it. This
/// returns when some later retu switches back to the caller.
///
/// V6: sys/conf/m40.s:_savu and _retu, as swtch uses them:
/// `savu(u.u_rsav); ... retu(rp->p_addr);`.
pub fn retu(i: usize) {
    let old = u();
    let new = &U[i];
    let s = getps();
    spl7(); // V6: "bis $340,PS" at the top of _savu and _retu
    curu.store(i, Relaxed); // V6: "mov (sp),KISA6"
    // SAFETY: new.u_rsav was filled either by an earlier savu_retu, when
    // process i switched away, or by `fresh`; in both cases the stack it
    // points into has not been touched since, because only the process
    // itself runs on its stack. Interrupts are masked.
    unsafe { savu_retu(old.u_rsav.get(), new.u_rsav.get()) }
    setps(s);
}

/// Prepare U[i] for a process that has never run. Its kernel stack is
/// made to look as if the process had trapped into the kernel with the
/// registers in `frame` and is about to return: when it is first switched
/// to, it runs vectors.s:forkret, which leaves the kernel through that
/// frame.
///
/// V6 has no equivalent. Its only way to make a process is to copy the
/// parent's u area, kernel stack included (newproc), which works because
/// the copy will be mapped at the same address. Ours would not be. See
/// docs/notes/011-fork-exit-wait.md.
///
/// # Safety
/// Process i must not be running, and nothing must be able to switch to it
/// until this returns: U[i]'s saved context and stack are overwritten.
pub unsafe fn fresh(i: usize, frame: &Frame) {
    let new = &U[i];
    new.u_procp.store(i, Relaxed);
    new.u_error.store(0, Relaxed);
    let sp = new.kstack() - size_of::<Frame>();
    // SAFETY: the caller guarantees nothing else is using U[i]. sp is
    // inside U[i]'s stack and aligned for a Frame.
    unsafe {
        *(sp as *mut Frame) = *frame;
        *new.u_rsav.get() = Rsav {
            x19_x28: [0; 10],
            fp: 0,
            lr: forkret as *const () as u64,
            sp: sp as u64,
        };
    }
}

/// For the tests that run on the build machine: the registers process i
/// will leave the kernel with the first time it runs, which `fresh` put at
/// the top of its kernel stack. On the Pi only vectors.s:forkret reads
/// them. Nothing does in a test, where no process ever returns to user
/// mode, so a test asks for them here.
///
/// # Safety
/// Process i must have been made by `fresh`, and nothing may have used its
/// kernel stack since. (In a test nothing ever does.)
#[cfg(test)]
pub unsafe fn frame(i: usize) -> Frame {
    let sp = U[i].kstack() - size_of::<Frame>();
    // SAFETY: the caller guarantees that the frame `fresh` wrote at sp is
    // still there, and that nothing else is using U[i]'s stack.
    unsafe { *(sp as *const Frame) }
}

// u_error codes
// V6: sys/user.h. Added as the code that uses them arrives.
pub const EFAULT: u8 = 106;
pub const EIO: u8 = 5;
pub const EPERM: u8 = 1;
pub const ENOENT: u8 = 2;
pub const ESRCH: u8 = 3;
pub const EINTR: u8 = 4;
pub const ENXIO: u8 = 6;
pub const E2BIG: u8 = 7;
pub const ENOEXEC: u8 = 8;
pub const EBADF: u8 = 9;
pub const ECHILD: u8 = 10;
pub const EAGAIN: u8 = 11;
pub const ENOMEM: u8 = 12;
pub const EACCES: u8 = 13;
pub const EEXIST: u8 = 17;
pub const EXDEV: u8 = 18;
pub const ENOTDIR: u8 = 20;
pub const EISDIR: u8 = 21;
pub const EINVAL: u8 = 22;
pub const ENFILE: u8 = 23;
pub const EMFILE: u8 = 24;
pub const ETXTBSY: u8 = 26;
pub const EFBIG: u8 = 27;
pub const ENOSPC: u8 = 28;
pub const ESPIPE: u8 = 29;
pub const EROFS: u8 = 30;
pub const EMLINK: u8 = 31;
pub const EPIPE: u8 = 32;
