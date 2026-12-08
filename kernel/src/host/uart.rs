//! The console, for the tests that run on the build machine: a stand-in
//! for uart.rs.
//!
//! No V6 original. What the kernel transmits is kept for the test to read,
//! and what a test "types" is handed to the kernel as the receive
//! interrupt would hand it. See docs/notes/027-host-tests.md.
//!
//! uart.rs also holds the console's driver routines (klopen, klclose,
//! klread, klwrite, klrint), because that is where they touch the PL011's
//! registers. A module is replaced whole, so those are here too, copied
//! without the register writes. The tests therefore test these copies and
//! not the originals. They are a few lines each; keep them the same.

use std::collections::VecDeque;
use std::sync::Mutex;

use core::sync::atomic::Ordering::Relaxed;

use crate::conf::minor;
use crate::proc::proc;
use crate::tty::{tp, ttread, ttwrite, ttyinput};
use crate::user::{ENXIO, u};

/// Everything transmitted since `clear`.
static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// The receiver: characters that have arrived and that klrint has not
/// taken yet.
static RX: Mutex<VecDeque<u8>> = Mutex::new(VecDeque::new());

/// Keys that will be pressed later, one each time the kernel finds it has
/// nothing to do (machine.rs:idle).
static LATER: Mutex<VecDeque<u8>> = Mutex::new(VecDeque::new());

/// A test that failed while it held one of these has not damaged it.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Is the transmitter ready to take another byte? Always. Stands in for
/// uart.rs:ready.
pub fn ready() -> bool {
    true
}

/// Hand one byte to the transmitter. Stands in for uart.rs:xmit.
pub fn xmit(c: u8) {
    lock(&OUT).push(c);
}

/// Open the console. A copy of uart.rs:klopen, less the two register
/// writes that turn on the receive interrupt.
pub fn klopen(dev: i32, _flag: usize) {
    if minor(dev) >= 1 {
        u().u_error.store(ENXIO, Relaxed);
        return;
    }
    let p = &proc[u().u_procp.load(Relaxed)];
    if p.p_ttyp.load(Relaxed) == 0 {
        p.p_ttyp.store(tp(), Relaxed);
    }
}

/// A copy of uart.rs:klclose.
pub fn klclose(_dev: i32, _flag: usize) {}

/// A copy of uart.rs:klread.
pub fn klread(_dev: i32) {
    ttread();
}

/// A copy of uart.rs:klwrite.
pub fn klwrite(_dev: i32) {
    ttwrite();
}

/// Is the UART the device that is interrupting? It is while a character is
/// waiting in the receiver. Stands in for uart.rs:pending.
pub fn pending() -> bool {
    !lock(&RX).is_empty()
}

/// The receive interrupt: take every character that has arrived and hand
/// it to the terminal code. A copy of uart.rs:klrint, reading the queue in
/// place of the PL011's data register.
pub fn klrint() {
    loop {
        // (The lock is not held while ttyinput runs: it echoes, through
        // xmit.)
        let Some(c) = lock(&RX).pop_front() else {
            break;
        };
        ttyinput(c);
    }
}

/// For the tests: a character arrives. Whoever calls this then calls trap,
/// as the processor would.
pub fn key(c: u8) {
    lock(&RX).push_back(c);
}

/// For the tests: these keys will be pressed, one each time the kernel
/// finds it has nothing to do.
pub fn later(keys: &[u8]) {
    lock(&LATER).extend(keys);
}

/// Called by idle: press the next key a test has arranged with `later`, if
/// there is one. Returns whether there was.
pub fn strike() -> bool {
    let Some(c) = lock(&LATER).pop_front() else {
        return false;
    };
    key(c);
    true
}

/// For the tests: what the kernel has transmitted since `clear`.
pub fn output() -> Vec<u8> {
    lock(&OUT).clone()
}

/// For the tests: forget what has been transmitted.
pub fn clear() {
    lock(&OUT).clear();
}

/// For the tests: forget everything typed and not yet delivered.
pub fn reset() {
    lock(&RX).clear();
    lock(&LATER).clear();
}
