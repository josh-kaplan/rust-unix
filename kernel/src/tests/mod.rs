//! Tests of the kernel's logic that run on the build machine: `cargo test`,
//! with stand-ins for the hardware (src/host).
//!
//! No V6 original. Run them with `make test-host`. How they work, and what
//! they cannot test, is in docs/notes/027-host-tests.md.
//!
//! This file is what every test is written with. The tests themselves are
//! in one file for each kernel file they test: tests/bio.rs tests bio.rs.
//!
//! **One kernel, booted once.** The kernel's state is its static tables,
//! and there is one set of them in the test program. The first test to
//! call `kernel()` boots it, by running the kernel's own `main`. Every
//! test starts with
//!
//!     let _k = kernel();
//!
//! which waits for the test before it to finish (so tests run one at a
//! time, whatever `--test-threads` says), and when `_k` goes out of scope
//! at the end of the test it checks that the kernel is as the test found
//! it: nothing left allocated, open, locked or running. So a test is
//! written like a program on a live system: it removes the files it makes
//! and waits for the children it forks.
//!
//! **A test is process 1.** `main` ends by switching to process 1, the
//! process that on the Pi goes on to become `init`, and that is who a test
//! is: a process with a little user memory, about to return to user mode.
//! It makes system calls with `syscall`, which calls `trap` as the
//! exception vector would. Its arguments that are pointers are user
//! addresses: `ustr` and `ubuf` put things in its memory, and `peek`
//! reads them back.
//!
//! **Kernel code that does not return.** A system call may sleep, switch
//! to another process, or panic the kernel. Here none of those can carry
//! on as it would on the Pi (host/machine.rs says why), so `run` reports
//! which it was, as an `Outcome`.

mod alloc;
mod bio;
mod fio;
mod host;
mod iget;
mod main;
mod malloc;
mod mmu;
mod nami;
mod pipe;
mod prf;
mod rdwri;
mod subr;
mod sys2;
mod sys3;
mod sys4;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, MutexGuard, Once};

use crate::alloc::{alloc, free, ialloc};
use crate::bio::{b_addr, bread, brelse, getblk, word};
use crate::buf::{B_BUSY, B_ERROR, B_READ, buf};
use crate::conf::{NODEV, bdevsw, major, rootdev};
use crate::file::file;
use crate::filsys::mount;
use crate::inode::{IACC, IALLOC, ILOCK, IUPD, inode};
use crate::machine::{CATCHING, Stop, p2v, spl0};
use crate::malloc::{coremap, malloc, mfree};
use crate::mmu::{PGSIZE, USTACK, sureg};
use crate::nami::{namei, uchar};
use crate::param::{NBUF, NULL, SSIZE};
use crate::prf::panicstr;
use crate::proc::proc;
use crate::rdwri::{readi, writei};
use crate::trap::{Frame, trap};
use crate::uart;
use crate::user::{retu, u};

// ---------------------------------------------------------------------------
// The kernel, and leaving it as it was found.

/// Held by the test that is using the kernel.
static LOCK: Mutex<()> = Mutex::new(());

/// What `main` printed when the kernel was booted.
static BANNER: Mutex<String> = Mutex::new(String::new());

/// What a test holds while it uses the kernel. See the top of this file.
pub struct Kernel {
    before: Census,
    _lock: MutexGuard<'static, ()>,
}

/// Wait for the kernel, boot it if this is the first test, and note what
/// it has in use.
pub fn kernel() -> Kernel {
    static BOOT: Once = Once::new();
    // A test that failed while it held the lock has "poisoned" it. The
    // kernel may be in a poor state after that, but the tests that follow
    // are better run than not.
    let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    BOOT.call_once(boot);
    assert_eq!(
        me(),
        1,
        "an earlier test left the kernel running as another process"
    );
    // Nothing typed, nothing printed, interrupts on, no error, and all of
    // the test's user memory free for it to use. The test is the
    // super-user, as process 1 is, whatever an earlier test that failed
    // inside `as_user` left behind.
    uart::reset();
    uart::clear();
    crate::timer::later(0);
    spl0();
    u().u_error.store(0, Relaxed);
    u().u_uid.store(0, Relaxed);
    u().u_gid.store(0, Relaxed);
    BRK.store(USTACK - SSIZE * PGSIZE, Relaxed);
    Kernel {
        before: census(),
        _lock: lock,
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // A test that has already failed has said what is wrong.
        if !std::thread::panicking() {
            assert_eq!(
                census(),
                self.before,
                "the test did not leave the kernel as it found it"
            );
        }
    }
}

/// Start the kernel: run `main`, which sets up process 0, the buffer
/// cache and the root filesystem, makes process 1, and switches to it.
fn boot() {
    let end = run::<()>(|| crate::main());
    assert_eq!(
        end,
        Outcome::Switched(1),
        "main should end by switching to process 1"
    );
    *BANNER.lock().unwrap() = console();
}

/// What `main` printed on the console when the kernel was booted.
pub fn banner() -> String {
    BANNER.lock().unwrap().clone()
}

/// What the kernel has in use. Two of these, taken before and after a
/// test, are equal if the test cleaned up after itself.
#[derive(Debug, PartialEq)]
pub struct Census {
    /// The process that is running: its index in proc.
    pub running: usize,
    /// Entries of the process table in use.
    pub procs: usize,
    /// Free pages of memory.
    pub pages: usize,
    /// Free blocks on the root disk.
    pub blocks: usize,
    /// Inodes in use on the root disk.
    pub inodes: usize,
    /// Inodes in core, and the references to them added up.
    pub incore: (usize, usize),
    /// Inodes in core that are locked.
    pub locked: usize,
    /// Entries of the table of open files in use.
    pub files: usize,
    /// Files the running process has open.
    pub open: usize,
    /// Buffers of the cache that are busy.
    pub busy: usize,
}

/// Count what the kernel has in use.
pub fn census() -> Census {
    Census {
        running: me(),
        procs: proc.iter().filter(|p| p.p_stat.load(Relaxed) != 0).count(),
        pages: free_pages(),
        blocks: free_blocks(),
        inodes: disk_inodes(),
        incore: (
            inode
                .iter()
                .filter(|i| i.i_count.load(Relaxed) != 0)
                .count(),
            inode.iter().map(|i| i.i_count.load(Relaxed)).sum(),
        ),
        locked: inode
            .iter()
            .filter(|i| i.i_flag.load(Relaxed) & ILOCK != 0)
            .count(),
        files: file.iter().filter(|f| f.f_count.load(Relaxed) != 0).count(),
        open: u()
            .u_ofile
            .iter()
            .filter(|f| f.load(Relaxed) != NULL)
            .count(),
        busy: buf[..NBUF]
            .iter()
            .filter(|b| b.b_flags.load(Relaxed) & B_BUSY != 0)
            .count(),
    }
}

/// How many pages of memory are free. The map's entries are private to
/// malloc.rs, so this finds out as other kernel code would have to: it
/// takes pages until there are none, and gives them back.
pub fn free_pages() -> usize {
    let mut got = Vec::new();
    loop {
        let a = malloc(&coremap, 1);
        if a == 0 {
            break;
        }
        got.push(a);
    }
    for &a in got.iter().rev() {
        mfree(&coremap, 1, a);
    }
    got.len()
}

/// How many blocks of the root disk are free: the length of the free
/// list. The list is a chain. The super block holds up to 100 block
/// numbers; the first of them is a free block that holds the next 100,
/// and so on until a first number of 0 (alloc.rs:alloc).
pub fn free_blocks() -> usize {
    let fp = &mount[0].m_filsys;
    let mut n = fp.s_nfree.load(Relaxed);
    let mut next = fp.s_free[0].load(Relaxed);
    let mut count = 0;
    while n != 0 {
        // The numbers after the first are free blocks.
        count += n - 1;
        if next == 0 {
            break;
        }
        // So is the first, and it holds the rest of the list.
        count += 1;
        let bp = bread(rootdev, next);
        n = word(bp, 0) as usize;
        next = word(bp, 1) as usize;
        brelse(bp);
    }
    count
}

/// How many inodes of the root disk are in use: those whose first word,
/// the mode, is not 0. Read through the buffer cache, so this sees what
/// the kernel has written whether or not it has reached the disk.
fn disk_inodes() -> usize {
    let mut count = 0;
    for i in 0..mount[0].m_filsys.s_isize.load(Relaxed) {
        let bp = bread(rootdev, i + 2);
        count += (0..16).filter(|j| word(bp, 16 * j) != 0).count();
        brelse(bp);
    }
    count
}

// ---------------------------------------------------------------------------
// Running kernel code that may not return.

/// How a piece of kernel code came to an end.
#[derive(Debug, PartialEq)]
pub enum Outcome<T> {
    /// It returned this.
    Returned(T),
    /// The kernel switched to the process with this index in proc, which
    /// is now the current process. On the Pi the code would carry on when
    /// the first process was next switched to. Here it has been
    /// abandoned: the first process is still in the process table, asleep
    /// or runnable, but its place in the kernel is lost.
    Switched(usize),
    /// Every process is asleep and no interrupt is on its way. On the Pi
    /// the kernel would wait for ever. The code has been abandoned, and
    /// the process that was running it is asleep.
    WaitsForEver,
    /// The kernel panicked, with this message. A panic raised by Rust
    /// itself (an index out of range, an overflow) counts: on the Pi it
    /// goes to the kernel's panic too (main.rs:rust_panic).
    Panicked(String),
}

impl<T> Outcome<T> {
    /// The same outcome, with f applied to what was returned.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Outcome<U> {
        match self {
            Outcome::Returned(x) => Outcome::Returned(f(x)),
            Outcome::Switched(i) => Outcome::Switched(i),
            Outcome::WaitsForEver => Outcome::WaitsForEver,
            Outcome::Panicked(s) => Outcome::Panicked(s),
        }
    }
}

/// Run f, which calls kernel code that may sleep, switch process or
/// panic, and report how it ended.
pub fn run<T>(f: impl FnOnce() -> T) -> Outcome<T> {
    CATCHING.fetch_add(1, Relaxed);
    let end = catch_unwind(AssertUnwindSafe(f));
    CATCHING.fetch_sub(1, Relaxed);
    let payload = match end {
        Ok(x) => return Outcome::Returned(x),
        Err(payload) => payload,
    };
    // Wherever the code was abandoned, it may have had interrupts masked.
    // Whatever runs next starts with them on, as a process does when it
    // is switched to (user.rs:retu puts its own mask back).
    spl0();
    match payload.downcast::<Stop>() {
        Ok(stop) => match *stop {
            Stop::Switch => {
                // On the Pi the process switched to carries on from its
                // own call of retu, and the first thing it does is load
                // its user memory (swtch, or forkret for a new process).
                // Nothing carries on here, so that is done for it.
                sureg();
                Outcome::Switched(me())
            }
            Stop::Idle => Outcome::WaitsForEver,
            Stop::Panic => {
                // panic printed "panic: " and its message, and a new line.
                panicstr.store(core::ptr::null_mut(), Relaxed);
                let out = String::from_utf8_lossy(&uart::output()).into_owned();
                let msg = out.rsplit("panic: ").next().unwrap_or("");
                Outcome::Panicked(msg.lines().next().unwrap_or("").to_string())
            }
        },
        // Not one of ours: a Rust panic.
        Err(payload) => Outcome::Panicked(match payload.downcast::<String>() {
            Ok(s) => *s,
            Err(payload) => match payload.downcast::<&str>() {
                Ok(s) => s.to_string(),
                Err(_) => "a Rust panic".to_string(),
            },
        }),
    }
}

// ---------------------------------------------------------------------------
// Processes.

/// The index in proc of the process that is running.
pub fn me() -> usize {
    u().u_procp.load(Relaxed)
}

/// Make process i the running process, as if the kernel had switched to
/// it, so that the test can carry on as that process. This is how one test
/// plays two processes by hand. The scheduler is not asked: its own
/// choices are tested through `run`.
pub fn resume(i: usize) {
    if me() != i {
        assert_eq!(run(|| retu(i)), Outcome::Switched(i));
    }
}

// ---------------------------------------------------------------------------
// User memory.

/// One page of a user address space, as the processor's MMU would find it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    /// The physical address of the page.
    pub pa: usize,
    /// A user program may read it.
    pub user: bool,
    /// It may be written.
    pub write: bool,
    /// A user program may execute it.
    pub exec: bool,
    /// The kernel may execute it. This should never be so.
    pub kexec: bool,
}

/// Entry i of the page table page at physical address table.
fn entry(table: usize, i: usize) -> u64 {
    // SAFETY: p2v checks that the address is inside the stand-in for
    // physical memory, which is never freed. i is below 512, so the eight
    // bytes are inside the same page.
    unsafe { *((p2v(table) + 8 * i) as *const u64) }
}

/// Bits 47:12 of a page table entry: the physical address it points to.
const ADDR: u64 = 0x0000_ffff_ffff_f000;

/// What a level-3 entry says about its page. The bits are AArch64's: 6
/// lets user mode in, 7 forbids writing, 53 forbids the kernel to execute
/// the page and 54 forbids user mode to.
fn page(e: u64) -> Page {
    Page {
        pa: (e & ADDR) as usize,
        user: e & 1 << 6 != 0,
        write: e & 1 << 7 == 0,
        exec: e & 1 << 54 == 0,
        kexec: e & 1 << 53 == 0,
    }
}

/// Look up user address va in the address space whose level-1 table is at
/// physical address l1, as the MMU does on every access: three tables of
/// 512 entries, indexed by bits 38:30, 29:21 and 20:12 of the address.
/// Returns None if nothing is mapped there.
///
/// This shares no code with mmu.rs. It is the tests' own reading of the
/// tables mmu.rs builds, in place of the hardware that would read them.
pub fn translate(l1: usize, va: usize) -> Option<Page> {
    if l1 == 0 || va >= 1 << 39 {
        return None;
    }
    let mut table = l1;
    for shift in [30, 21] {
        let e = entry(table, (va >> shift) & 511);
        if e & 1 == 0 {
            return None;
        }
        assert_eq!(e & 3, 3, "an entry at level 1 or 2 points to a table");
        table = (e & ADDR) as usize;
    }
    let e = entry(table, (va >> 12) & 511);
    if e & 1 == 0 {
        return None;
    }
    assert_eq!(e & 3, 3, "an entry at level 3 maps a page");
    Some(page(e))
}

/// Every page mapped in the address space at l1, with its address, lowest
/// first; and how many pages the tables themselves take.
pub fn pages(l1: usize) -> (Vec<(usize, Page)>, usize) {
    let mut found = Vec::new();
    if l1 == 0 {
        return (found, 0);
    }
    let mut tables = 1;
    for i in 0..512 {
        let e1 = entry(l1, i);
        if e1 & 1 == 0 {
            continue;
        }
        tables += 1;
        for j in 0..512 {
            let e2 = entry((e1 & ADDR) as usize, j);
            if e2 & 1 == 0 {
                continue;
            }
            tables += 1;
            for k in 0..512 {
                let e3 = entry((e2 & ADDR) as usize, k);
                if e3 & 1 != 0 {
                    found.push((i << 30 | j << 21 | k << 12, page(e3)));
                }
            }
        }
    }
    (found, tables)
}

/// Check that no page of the address space at l1 can be both written and
/// executed, that every page is the user program's to reach, and that
/// none can be executed by the kernel.
pub fn assert_wx(l1: usize) {
    for (va, p) in pages(l1).0 {
        assert!(!(p.write && p.exec), "{va:#x} is writable and executable");
        assert!(p.user && !p.kexec, "{va:#x}: {p:?}");
    }
}

/// The kernel's address for the byte at user address va of the running
/// process, whatever the page's permissions: a debugger's view.
fn byte(va: usize) -> *mut u8 {
    let l1 = u().u_pgtbl.load(Relaxed);
    let Some(p) = translate(l1, va) else {
        panic!("the test process has no memory at {va:#x}");
    };
    (p2v(p.pa) + va % PGSIZE) as *mut u8
}

/// Put bytes in the running process's memory at user address va.
pub fn poke(va: usize, bytes: &[u8]) {
    for (i, &b) in bytes.iter().enumerate() {
        // SAFETY: `byte` returns an address inside a page of the stand-in
        // for physical memory that the kernel gave to this process.
        unsafe { *byte(va + i) = b };
    }
}

/// Read n bytes of the running process's memory at user address va.
pub fn peek(va: usize, n: usize) -> Vec<u8> {
    // SAFETY: as for poke.
    (0..n).map(|i| unsafe { *byte(va + i) }).collect()
}

/// The next free address in the test process's memory. Process 1 has
/// SSIZE pages it can write, its stack, and since no user code ever runs
/// here the tests use them for their strings and buffers, from the bottom
/// up. `kernel()` starts each test with all of it free.
static BRK: AtomicUsize = AtomicUsize::new(0);

/// n bytes of writable user memory, cleared. Returns the user address.
pub fn ubuf(n: usize) -> usize {
    let a = BRK.fetch_add(n, Relaxed);
    assert!(
        a + n <= USTACK,
        "the test wants more user memory than process 1 has"
    );
    poke(a, &vec![0; n]);
    a
}

/// Put a string in user memory, with a NUL after it, as a path given to a
/// system call is. Returns the user address.
pub fn ustr(s: &str) -> usize {
    let a = ubuf(s.len() + 1);
    poke(a, s.as_bytes());
    a
}

// ---------------------------------------------------------------------------
// System calls and interrupts.

/// The registers a user program would find when a trap returned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regs {
    /// x0: the result of a system call. V6: r0.
    pub x0: usize,
    /// x1: the second result, for the calls that have one. V6: r1.
    pub x1: usize,
    /// Where the program carries on.
    pub pc: usize,
    /// Its stack pointer.
    pub sp: usize,
    /// The error number, if the call failed: the carry flag is set and
    /// the number is in x0.
    pub error: Option<u8>,
}

impl Regs {
    fn of(frame: &Frame) -> Regs {
        let x0 = frame.x[0] as usize;
        Regs {
            x0,
            x1: frame.x[1] as usize,
            pc: frame.elr as usize,
            sp: frame.sp as usize,
            // Bit 29 of the saved state is the carry flag (trap.rs:EBIT).
            error: (frame.spsr & 1 << 29 != 0).then_some(x0 as u8),
        }
    }

    /// The result as a user program's library would give it.
    pub fn result(&self) -> Result<usize, u8> {
        match self.error {
            Some(e) => Err(e),
            None => Ok(self.x0),
        }
    }
}

/// Where the test process pretends its `svc` instruction was. The kernel
/// does nothing with the address but hand it back.
pub const PC: usize = 0x1000;

// The numbers of the system calls the tests make. They are V6's
// (sysent.rs).
pub const FORK: usize = 2;
pub const READ: usize = 3;
pub const WRITE: usize = 4;
pub const OPEN: usize = 5;
pub const CLOSE: usize = 6;
pub const WAIT: usize = 7;
pub const CREAT: usize = 8;
pub const LINK: usize = 9;
pub const UNLINK: usize = 10;
pub const CHDIR: usize = 12;
pub const TIME: usize = 13;
pub const MKNOD: usize = 14;
pub const STAT: usize = 18;
pub const SEEK: usize = 19;
pub const GETPID: usize = 20;
pub const FSTAT: usize = 28;
pub const SYNC: usize = 36;
pub const KILL: usize = 37;
pub const DUP: usize = 41;
pub const PIPE: usize = 42;
pub const SIG: usize = 48;

/// Make system call n as the running process, with x[0] to x[3] in
/// registers x0 to x3. x0 is where V6 has r0 (a file descriptor, for the
/// calls that take one that way), and x1 onwards are the arguments.
///
/// This builds the registers a user program would have, and calls `trap`
/// the way the exception vector does for the instruction `svc #n` (vector
/// 8, and a syndrome register saying so). Everything `trap` does around a
/// system call therefore happens: the error number and the carry flag,
/// the signal for a bad call, and on the way out the look for signals and
/// for a process more deserving of the processor.
pub fn syscall(n: usize, x: [usize; 4]) -> Outcome<Regs> {
    let mut frame = Frame::user(PC as u64, USTACK as u64);
    for (r, v) in frame.x.iter_mut().zip(x) {
        *r = v as u64;
    }
    // Exception class 0x15 in bits 31:26 means svc, and the low bits are
    // the number in the instruction.
    let end = run(|| trap(8, &mut frame, 0x15 << 26 | n, 0));
    // trap returns with interrupts masked, for vectors.s to restore the
    // registers. Going back to user mode turns them on.
    spl0();
    end.map(|()| Regs::of(&frame))
}

/// Make a system call that is expected to return, and give its result:
/// x0, or the error number.
pub fn sys(n: usize, x: [usize; 4]) -> Result<usize, u8> {
    match syscall(n, x) {
        Outcome::Returned(r) => r.result(),
        end => panic!("system call {n} did not return: {end:?}"),
    }
}

/// The read system call: read up to n bytes from descriptor fd into user
/// memory. Returns the bytes that were read, or the error number.
pub fn read_fd(fd: usize, n: usize) -> Result<Vec<u8>, u8> {
    let mark = BRK.load(Relaxed);
    let a = ubuf(n);
    let got = sys(READ, [fd, a, n, 0]).map(|count| peek(a, count));
    BRK.store(mark, Relaxed);
    got
}

/// The write system call: write these bytes, from user memory, to
/// descriptor fd. Returns how many were written, or the error number.
pub fn write_fd(fd: usize, bytes: &[u8]) -> Result<usize, u8> {
    let mark = BRK.load(Relaxed);
    let a = ubuf(bytes.len());
    poke(a, bytes);
    let put = sys(WRITE, [fd, a, bytes.len(), 0]);
    BRK.store(mark, Relaxed);
    put
}

/// The pipe system call. Returns its two descriptors: the one to read
/// from, which comes back in x0, and the one to write to, in x1.
pub fn pipe() -> Result<(usize, usize), u8> {
    match syscall(PIPE, [0; 4]) {
        Outcome::Returned(r) => r.result().map(|x0| (x0, r.x1)),
        end => panic!("pipe did not return: {end:?}"),
    }
}

/// Run f with signal `sig` ignored, as a program does that has called
/// signal(sig, 1), and put back what the program had asked for before.
/// Returns what f returned, and whether the signal was sent meanwhile.
///
/// A signal that is not ignored ends the process on its way out of the
/// system call (trap.rs calls issig and psig), and the process here is
/// the test. One that is ignored stays in p_sig, where this finds it, and
/// the signal system call that puts the old arrangement back makes the
/// kernel forget it (sys4.rs:ssig).
pub fn ignoring<T>(sig: usize, f: impl FnOnce() -> T) -> (T, bool) {
    let was = sys(SIG, [0, sig, 1, 0]).expect("the signal can be ignored");
    let x = f();
    let sent = proc[me()].p_sig.load(Relaxed) as usize == sig;
    assert_eq!(sys(SIG, [0, sig, was, 0]), Ok(1));
    assert_eq!(proc[me()].p_sig.load(Relaxed), 0);
    (x, sent)
}

/// An interrupt arrives while the kernel is running with interrupts on:
/// call `trap` as vector 5 does. Which device it is, the kernel finds out
/// by asking them, so the test has first made one of the stand-ins ask
/// for it (uart::key, timer::tick).
pub fn interrupt() {
    let end = run(|| trap(5, &mut Frame::user(0, 0), 0, 0));
    assert_eq!(end, Outcome::Returned(()));
}

/// Type on the console: each character arrives at the UART, and
/// interrupts.
pub fn keys(s: &[u8]) {
    for &c in s {
        uart::key(c);
        interrupt();
    }
}

/// What the kernel has printed on the console since the test last asked,
/// or since it began.
pub fn console() -> String {
    let out = uart::output();
    uart::clear();
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// The filesystem, for the tests of the layers below the system calls.

/// The error number the kernel code just called has left in u_error, which
/// is then cleared, as trap clears it before each system call. 0 means no
/// error.
pub fn error() -> u8 {
    u().u_error.swap(0, Relaxed)
}

/// Run f as an ordinary user: with these effective user and group ids in
/// place of the super-user's. There is no setuid system call yet, so the
/// ids are set where it would set them.
pub fn as_user<T>(uid: u8, gid: u8, f: impl FnOnce() -> T) -> T {
    let up = u();
    let was = (up.u_uid.swap(uid, Relaxed), up.u_gid.swap(gid, Relaxed));
    let x = f();
    up.u_uid.store(was.0, Relaxed);
    up.u_gid.store(was.1, Relaxed);
    x
}

/// Look a path up with namei, as a system call does: the path is put in
/// user memory, u_dirp points at it, and namei fetches it a character at
/// a time with uchar. What namei returns for each flag is said at
/// nami.rs:namei. An inode it returns is locked and counted, and is the
/// test's to iput.
pub fn lookup(path: &str, flag: usize) -> Option<usize> {
    u().u_dirp.store(ustr(path), Relaxed);
    namei(&mut uchar, flag)
}

/// A new file with no name in any directory: an inode from ialloc, set up
/// as iget.rs:maknode sets one up, but for the name and the link. It is in
/// core, locked, with one reference and a link count of 0. `mode` is its
/// type and permissions. The iput that gives up the reference removes the
/// file and everything it has on the disk (iget.rs:iput), which is how a
/// test that uses one leaves nothing behind.
pub fn nameless(mode: u16) -> usize {
    let ip = ialloc(rootdev).expect("the disk has a free inode");
    inode[ip].i_flag.fetch_or(IACC | IUPD, Relaxed);
    inode[ip].i_mode.store(IALLOC | mode, Relaxed);
    ip
}

/// Write bytes to the file with inode ip at this offset, as the write
/// system call does: from user memory, with writei. Returns how many
/// bytes were written. The error, if any, is left in u_error. The bytes
/// must fit in what is left of the test's user memory (16 KiB in all).
pub fn write_at(ip: usize, offset: usize, bytes: &[u8]) -> usize {
    let mark = BRK.load(Relaxed);
    let a = ubuf(bytes.len());
    poke(a, bytes);
    let up = u();
    up.u_base.store(a, Relaxed);
    up.u_count.store(bytes.len(), Relaxed);
    up.u_offset.store(offset, Relaxed);
    up.u_segflg.store(0, Relaxed);
    writei(ip);
    BRK.store(mark, Relaxed);
    bytes.len() - up.u_count.load(Relaxed)
}

/// Read up to n bytes of the file with inode ip from this offset, as the
/// read system call does: into user memory, with readi. Returns the bytes
/// that were read. The error, if any, is left in u_error.
pub fn read_at(ip: usize, offset: usize, n: usize) -> Vec<u8> {
    let mark = BRK.load(Relaxed);
    let a = ubuf(n);
    let up = u();
    up.u_base.store(a, Relaxed);
    up.u_count.store(n, Relaxed);
    up.u_offset.store(offset, Relaxed);
    up.u_segflg.store(0, Relaxed);
    readi(ip);
    BRK.store(mark, Relaxed);
    peek(a, n - up.u_count.load(Relaxed))
}

/// Block blkno of the root disk as it is on the disk itself, whatever the
/// buffer cache holds for it: a block a test has written with bdwrite is
/// not here until the cache writes it.
///
/// The disk's bytes are private to rd.rs, so this asks the driver, as
/// bread does, but with a buffer that belongs to no device, which the
/// cache will not find when it is asked for the block.
pub fn on_disk(blkno: usize) -> Vec<u8> {
    let bp = getblk(NODEV, 0);
    let rbp = &buf[bp];
    rbp.b_dev.store(rootdev, Relaxed);
    rbp.b_blkno.store(blkno, Relaxed);
    rbp.b_flags.fetch_or(B_READ, Relaxed);
    (bdevsw[major(rootdev)].d_strategy)(bp);
    assert_eq!(rbp.b_flags.load(Relaxed) & B_ERROR, 0, "no block {blkno}");
    let bytes = b_addr(bp).iter().map(|b| b.load(Relaxed)).collect();
    rbp.b_dev.store(NODEV, Relaxed);
    brelse(bp);
    bytes
}

/// Word i of a block that `on_disk` returned: the block seen as 256
/// 16-bit numbers, low byte first (bio.rs:word).
pub fn word_of(block: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([block[2 * i], block[2 * i + 1]])
}

/// Fill the root disk: take every free block but `leave` of them, as a
/// program that wrote a very large file would. Returns the blocks taken,
/// for `give_blocks`. The next `leave` calls of alloc succeed, and the
/// one after finds no space.
pub fn take_blocks(leave: usize) -> Vec<usize> {
    let n = free_blocks() - leave;
    (0..n)
        .map(|_| {
            let bp = alloc(rootdev).expect("a free block");
            brelse(bp);
            buf[bp].b_blkno.load(Relaxed)
        })
        .collect()
}

/// Free the blocks `take_blocks` took, last taken first, which leaves the
/// free list in the order it had.
pub fn give_blocks(held: Vec<usize>) {
    for &bn in held.iter().rev() {
        free(rootdev, bn);
    }
}
