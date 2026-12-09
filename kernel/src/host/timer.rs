//! The clock hardware, for the tests that run on the build machine: a
//! stand-in for timer.rs.
//!
//! No V6 original. The real timer interrupts by itself, 60 times a second.
//! This one interrupts when a test says so. See
//! docs/notes/027-host-tests.md.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// Is the timer asking for an interrupt? Like the real one, it goes on
/// asking until `restart` gives it a new deadline.
static PENDING: AtomicBool = AtomicBool::new(false);

/// How many times `restart` has been called.
static RESTARTS: AtomicUsize = AtomicUsize::new(0);

/// How many more ticks there will be while the kernel is idle.
static LATER: AtomicUsize = AtomicUsize::new(0);

/// Ask for the next clock interrupt. Stands in for timer.rs:restart.
pub fn restart() {
    PENDING.store(false, Relaxed);
    RESTARTS.fetch_add(1, Relaxed);
}

/// Is the clock the device that is interrupting? Stands in for
/// timer.rs:pending.
pub fn pending() -> bool {
    PENDING.load(Relaxed)
}

/// For the tests: the timer reaches its deadline. Whoever calls this then
/// calls trap, as the processor would.
pub fn tick() {
    PENDING.store(true, Relaxed);
}

/// For the tests: how many times the kernel has restarted the clock.
pub fn restarts() -> usize {
    RESTARTS.load(Relaxed)
}

/// For the tests: let the clock tick n more times, one each time the
/// kernel finds it has nothing to do (machine.rs:idle).
pub fn later(n: usize) {
    LATER.store(n, Relaxed);
}

/// Called by idle: tick now, if a test has allowed for another tick.
/// Returns whether it did.
pub fn elapse() -> bool {
    let n = LATER.load(Relaxed);
    if n == 0 {
        return false;
    }
    LATER.store(n - 1, Relaxed);
    tick();
    true
}
