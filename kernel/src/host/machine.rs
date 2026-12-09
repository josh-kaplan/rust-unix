//! The machine, for the tests that run on the build machine: a stand-in
//! for machine.rs, with the same functions and no assembly.
//!
//! No V6 original. `cargo test` builds the kernel as an ordinary program,
//! which cannot mask interrupts, load the MMU or change stacks, and need
//! not even be running on an AArch64 processor. Each function here does
//! the nearest thing an ordinary program can do, and says what that is.
//! See docs/notes/027-host-tests.md.
//!
//! What the stand-in cannot do decides what the tests cannot test. There
//! is one stack, so a process that is switched away from can never be
//! switched back to: the switch ends whatever the test was running (see
//! `savu_retu` and `Stop`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::mmu::{PGSIZE, PHYSTOP};
use crate::prf::panicstr;
use crate::trap::{Frame, trap};
use crate::user::Rsav;
use crate::{timer, uart};

// ---------------------------------------------------------------------------
// Physical memory.

/// Where the stand-in for physical memory is in the test program's own
/// memory: PHYSTOP bytes, all zero, asked for once and never given back.
/// The operating system underneath provides only the pages that are
/// written to, which is a few hundred.
fn core() -> usize {
    static CORE: OnceLock<usize> = OnceLock::new();
    *CORE.get_or_init(|| {
        let layout = std::alloc::Layout::from_size_align(PHYSTOP, PGSIZE).unwrap();
        // SAFETY: the layout has a size that is not zero.
        let p = unsafe { std::alloc::alloc_zeroed(layout) };
        assert!(
            !p.is_null(),
            "no memory for the stand-in for physical memory"
        );
        p as usize
    })
}

/// The address, in the test program, of the byte that stands for physical
/// address pa. Everything the kernel does to physical memory (page tables,
/// the pages of user programs) it does through this function, so all of it
/// runs here unchanged.
///
/// Stands in for mmu.rs:p2v, which adds KERNBASE. An address that is not
/// RAM stops the test at once, where the Pi would read or write whatever
/// was there.
pub fn p2v(pa: usize) -> usize {
    assert!(pa < PHYSTOP, "physical address {pa:#x} is not RAM");
    core() + pa
}

/// The physical address of the end of the kernel: memory from here to
/// PHYSTOP is free when main starts.
///
/// Stands in for mmu.rs:end, which has the true figure from link.ld. The
/// test program is not in the pretended memory at all, so any address
/// would do; this is about where the real kernel ends.
pub fn end() -> usize {
    4 * 1024 * 1024
}

// ---------------------------------------------------------------------------
// The interrupt mask.

/// The I bit of the DAIF register: IRQs are masked.
const DAIF_I: u64 = 1 << 7;

/// The pretended DAIF register. Nothing arrives uninvited in a test, so
/// the mask holds nothing off. It is kept so that tests can check that
/// code which masks interrupts unmasks them again (`masked`).
static PS: AtomicU64 = AtomicU64::new(0);

/// Allow all interrupts. Stands in for machine.rs:spl0.
pub fn spl0() {
    PS.store(0, Relaxed);
}

/// Hold off interrupts. Stands in for machine.rs:spl6.
pub fn spl6() {
    spl7();
}

/// Hold off all interrupts. Stands in for machine.rs:spl7.
pub fn spl7() {
    PS.store(DAIF_I, Relaxed);
}

/// Read the interrupt mask. Stands in for machine.rs:getps.
pub fn getps() -> u64 {
    PS.load(Relaxed)
}

/// Put back an interrupt mask. Stands in for machine.rs:setps.
pub fn setps(s: u64) {
    PS.store(s, Relaxed);
}

/// For the tests: are interrupts masked?
pub fn masked() -> bool {
    getps() & DAIF_I != 0
}

// ---------------------------------------------------------------------------
// Ways for a test to stop running kernel code.

/// Why the kernel code a test was running came to an end without
/// returning. `stop` unwinds the stack with one of these, as a Rust panic
/// does, and tests/mod.rs:run catches it and reports it.
#[derive(Debug)]
pub enum Stop {
    /// The kernel switched to another process. `u()` is already that
    /// process's.
    Switch,
    /// No process can run and no interrupt is on its way: the kernel
    /// would wait for ever.
    Idle,
    /// The kernel panicked (prf.rs:panic).
    Panic,
}

/// How many calls of tests/mod.rs:run are in progress. Outside one,
/// nothing would catch a Stop.
pub static CATCHING: AtomicUsize = AtomicUsize::new(0);

/// Abandon the kernel code that is running.
fn stop(why: Stop) -> ! {
    if CATCHING.load(Relaxed) == 0 {
        // An ordinary panic, with a message, which fails the test.
        panic!("the kernel stopped ({why:?}) in code that was not called through tests::run");
    }
    // resume_unwind is panic_any without the message on the terminal.
    std::panic::resume_unwind(Box::new(why));
}

// ---------------------------------------------------------------------------
// The context switch.

/// Save the running context into `*save` and resume the one in `*load`.
///
/// Stands in for machine.s:savu_retu, and cannot do what it does: a test is
/// one thread with one stack. Switching to the process that is already
/// running is nothing, and returns. Switching to any other abandons the
/// code that was running, as a panic would. By then user.rs:retu has made
/// the other process the current one, and every other piece of kernel
/// state is in the tables, where it is exactly what the other process
/// would find. So the test can carry on as that process. What is lost is
/// the first process's place in the kernel: it stays asleep or runnable in
/// the process table, but nothing can resume it where it stopped.
///
/// # Safety
/// None needed: the pointers are compared and never used. Unsafe to match
/// machine.rs.
pub unsafe fn savu_retu(save: *mut Rsav, load: *const Rsav) {
    if core::ptr::eq(save, load) {
        return;
    }
    stop(Stop::Switch);
}

/// Where a new process first runs. Stands in for vectors.s:forkret, of
/// which user.rs:fresh takes the address. Nothing here ever goes to that
/// address.
pub fn forkret() {
    unreachable!("forkret is only an address in the tests");
}

/// Wait for an interrupt.
///
/// Stands in for machine.rs:idle. In a test an interrupt arrives only if
/// the test arranged for one beforehand: keys to be typed (uart::later),
/// or a number of clock ticks (timer::later). Each call delivers the next
/// of those, by calling trap as the vector for an interrupt from kernel
/// mode does, and returns. With none left, the kernel would wait for
/// ever, and the code that was running is abandoned.
///
/// A kernel panic ends in a loop of idle, so this is also where a panic is
/// noticed.
pub fn idle() {
    let s = getps();
    spl0();
    if !panicstr.load(Relaxed).is_null() {
        stop(Stop::Panic);
    }
    if !uart::strike() && !timer::elapse() {
        stop(Stop::Idle);
    }
    // Vector 5: an IRQ taken while in the kernel (vectors.s). trap does
    // not look at the frame for one of those.
    trap(5, &mut Frame::user(0, 0), 0, 0);
    setps(s);
}

// ---------------------------------------------------------------------------
// The MMU.

/// The pretended TTBR0_EL1: the user page table the MMU was last told to
/// use, or 0 for none.
static TTBR0: AtomicUsize = AtomicUsize::new(0);

/// Make the user address space whose level-1 table is at l1 the one the
/// MMU uses. Stands in for machine.rs:loadvm. There is no MMU: this only
/// remembers l1, for `loaded`.
///
/// # Safety
/// None needed. Unsafe to match machine.rs.
pub unsafe fn loadvm(l1: usize) {
    TTBR0.store(l1, Relaxed);
}

/// For the tests: the table the MMU would be using.
pub fn loaded() -> usize {
    TTBR0.load(Relaxed)
}

// ---------------------------------------------------------------------------
// icode.

/// The bytes of the first user program. Stands in for main.rs:icode_bytes.
///
/// These are the bytes icode.s assembles to, copied from a kernel built
/// for the Pi: the build machine may have no AArch64 assembler. Nothing
/// executes them here. A test can still do what the program does, with
/// the name and the argument list that are in it.
pub fn icode_bytes() -> &'static [u8] {
    &[
        0x01, 0x01, 0x00, 0x10, // adr x1, init
        0x62, 0x00, 0x00, 0x10, // adr x2, initp
        0x61, 0x01, 0x00, 0xd4, // svc #11
        0x00, 0x00, 0x00, 0x14, // b .
        32, 0, 0, 0, 0, 0, 0, 0, // initp: .quad init - icode
        0, 0, 0, 0, 0, 0, 0, 0, //         .quad 0
        b'/', b'e', b't', b'c', b'/', b'i', b'n', b'i', b't', 0, // init:
    ]
}
