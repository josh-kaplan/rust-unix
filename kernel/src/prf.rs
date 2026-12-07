//! Kernel console output: printf and panic.
//!
//! V6: sys/ken/prf.c. A literal translation; read the two side by side.
//! Not yet translated: deverror, which no driver calls.

use core::sync::atomic::{AtomicPtr, Ordering};

use crate::conf::{major, minor};
use crate::machine::idle;
use crate::uart;

/// One printf argument.
///
/// V6 has no such type: printf's arguments are untyped words on the stack,
/// and the format string says whether each one is a number or a pointer.
/// Rust cannot read "the next word, as a pointer" safely, so each argument
/// says what it is.
pub enum Arg<'a> {
    /// For %d, %l and %o.
    Int(usize),
    /// For %s.
    Str(&'a str),
}

/// In case console is off, panicstr contains argument to last call to panic.
///
/// V6: sys/ken/prf.c:panicstr.
pub static panicstr: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());

/// Scaled down version of C Library printf.
/// Only %s %l %d (==%l) %o are recognized.
/// Used to print diagnostic information directly on console tty.
/// Since it is not interrupt driven, all system activities are pretty much
/// suspended. Printf should not be used for chit-chat.
///
/// V6: sys/ken/prf.c:printf.
pub fn printf(fmt: &str, x: &[Arg]) {
    let mut fmt = fmt.bytes();
    let mut adx = x.iter();
    loop {
        let mut c;
        loop {
            c = match fmt.next() {
                Some(c) => c,
                None => return,
            };
            if c == b'%' {
                break;
            }
            putchar(c);
        }
        c = match fmt.next() {
            Some(c) => c,
            None => return,
        };
        let arg = adx.next();
        if (c == b'd' || c == b'l' || c == b'o')
            && let Some(Arg::Int(n)) = arg
        {
            printn(*n, if c == b'o' { 8 } else { 10 });
        }
        if c == b's'
            && let Some(Arg::Str(s)) = arg
        {
            for c in s.bytes() {
                putchar(c);
            }
        }
    }
}

/// Print an unsigned integer in base b.
///
/// V6: sys/ken/prf.c:printn.
pub fn printn(n: usize, b: usize) {
    let a = n / b;
    if a != 0 {
        printn(a, b);
    }
    putchar((n % b) as u8 + b'0');
}

/// Print a character on console.
///
/// V6: sys/ken/prf.c:putchar.
pub fn putchar(c: u8) {
    let rc = c;
    while !uart::ready() {}
    if rc == 0 {
        return;
    }
    uart::xmit(rc);
    if rc == b'\n' {
        putchar(b'\r');
    }
    putchar(0);
}

/// prdev prints a warning message of the form "mesg on dev x/y". x and y
/// are the major and minor parts of the device argument.
///
/// V6: sys/ken/prf.c:prdev.
pub fn prdev(str: &str, dev: i32) {
    printf(
        "%s on dev %l/%l\n",
        &[Arg::Str(str), Arg::Int(major(dev)), Arg::Int(minor(dev))],
    );
}

/// Panic is called on unresolvable fatal errors.
/// It syncs, prints "panic: mesg" and then loops.
///
/// V6: sys/ken/prf.c:panic.
pub fn panic(s: &'static str) -> ! {
    panicstr.store(s.as_ptr() as *mut u8, Ordering::Relaxed);
    // V6 calls update() here, to save what it can on the disk before
    // stopping. A RAM disk does not outlive the machine, so there is
    // nothing to save, and a panic inside the filesystem could hang in
    // update before the message below is printed. To be revisited with a
    // real disk.
    printf("panic: %s\n", &[Arg::Str(s)]);
    loop {
        idle();
    }
}
