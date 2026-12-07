//! The terminal: turning characters typed on the console into lines that a
//! process can read.
//!
//! V6: sys/dmr/tty.c.
//!
//! TEMPORARY: this is a small stand-in for V6's terminal driver, not a
//! translation of it. It keeps V6's structure (ttyinput called from the
//! receive interrupt, a raw queue, a count of complete lines, ttread
//! sleeping until there is one) and leaves out the rest:
//!   - one terminal, not a `struct tty` per line;
//!   - a fixed array for the raw queue, not clists (V6's shared pool of
//!     6-character blocks);
//!   - erase and kill are applied as the characters arrive, so the screen
//!     can show them, where V6 applies them when the line is read (canon);
//!   - backspace/DEL and control-U, not V6's '#' and '@';
//!   - echo goes straight to the polled putchar, not to an output queue
//!     drained by transmit interrupts;
//!   - interrupt is control-C, not DEL; no modes (stty).
//!
//! See docs/notes/009-console-input.md.

use core::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::machine::{spl0, spl6};
use crate::param::{SIGINT, SIGQIT};
use crate::prf::putchar;
use crate::sig::signal;
use crate::slp::{chan, sleep, wakeup};
use crate::subr::{cpass, passc};
use crate::user::u;

/// V6: sys/tty.h:TTIPRI, the priority a process sleeps at waiting for input.
const TTIPRI: i8 = 10;
/// V6: sys/tty.h:TTYHOG, the most characters the raw queue will hold.
const TTYHOG: usize = 256;
/// V6: sys/tty.h:CEOT, control-D: end of input.
const CEOT: u8 = 0o4;
/// Kill the line: control-U. (V6: CKILL, '@'.)
const CKILL: u8 = 0o25;
/// V6: sys/tty.h:CQUIT, FS, which is control-\: send every process on this
/// terminal the signal SIGQIT.
const CQUIT: u8 = 0o34;
/// Interrupt: control-C. Send them SIGINT. (V6: CINTR, 0177, the DEL or
/// "rubout" key, which here erases a character.)
const CINTR: u8 = 0o3;

/// input chars right off device
///
/// V6: tty.t_rawq.
static rawq: [AtomicU8; TTYHOG] = [const { AtomicU8::new(0) }; TTYHOG];
/// The number of characters in rawq. V6: t_rawq.c_cc.
static rawc: AtomicUsize = AtomicUsize::new(0);
/// number of delimiters in raw q: how many complete lines are waiting.
///
/// V6: tty.t_delct.
static delct: AtomicUsize = AtomicUsize::new(0);

/// What a process's p_ttyp holds when this is its controlling terminal:
/// the one whose interrupt and quit characters send it signals.
///
/// V6: a pointer to the terminal's struct tty. There is one terminal and
/// no struct, so this is the address of its queue. Only its being the same
/// each time, and not 0, matters.
pub fn tp() -> usize {
    chan(&rawq)
}

/// Does this character end a line?
fn delim(c: u8) -> bool {
    c == b'\n' || c == CEOT
}

/// Remove the last character of the unfinished line, on screen as well.
/// Returns false if there is nothing to remove.
fn erase() -> bool {
    let n = rawc.load(Relaxed);
    if n == 0 || delim(rawq[n - 1].load(Relaxed)) {
        return false;
    }
    rawc.store(n - 1, Relaxed);
    // Back up, overwrite with a space, back up again.
    putchar(0o10);
    putchar(b' ');
    putchar(0o10);
    true
}

/// flush all TTY queues
///
/// V6: sys/dmr/tty.c:flushtty. Ours has one queue to empty, the raw input.
/// (V6 also empties the queue of lines already made up, and the output
/// queue.) Called from ttyinput, with interrupts off.
fn flushtty() {
    wakeup(chan(&rawq));
    rawc.store(0, Relaxed);
    delct.store(0, Relaxed);
}

/// Place a character on raw TTY input queue, putting in delimiters and
/// waking up top half as needed. Also echo if required.
/// Called from the receive interrupt (uart.rs:klrint).
///
/// V6: sys/dmr/tty.c:ttyinput.
pub fn ttyinput(mut c: u8) {
    c &= 0o177;
    if c == b'\r' {
        c = b'\n';
    }
    if c == CQUIT || c == CINTR {
        signal(tp(), if c == CINTR { SIGINT } else { SIGQIT });
        flushtty();
        return;
    }
    if c == 0o10 || c == 0o177 {
        erase();
        return;
    }
    if c == CKILL {
        while erase() {}
        return;
    }
    let n = rawc.load(Relaxed);
    if n >= TTYHOG {
        // Too much typed and nobody reading it: throw it all away.
        flushtty();
        return;
    }
    rawq[n].store(c, Relaxed);
    rawc.store(n + 1, Relaxed);
    if delim(c) {
        wakeup(chan(&rawq));
        delct.fetch_add(1, Relaxed);
    }
    if c != CEOT {
        putchar(c);
    }
}

/// Called from the device's read routine: wait for a complete line, then
/// pass up to u_count characters of it to the user. A line ended by
/// control-D is delivered without the control-D, so control-D on an empty
/// line reads as 0 characters: end of file.
///
/// V6: sys/dmr/tty.c:ttread and canon.
pub fn ttread() {
    let up = u();
    // No interrupts while we look at the queue: ttyinput changes it.
    // V6: spl5 in canon.
    spl6();
    while delct.load(Relaxed) == 0 {
        if sleep(chan(&rawq), TTIPRI) {
            // A signal. Give up (slp.rs:sleep).
            spl0();
            return;
        }
    }
    let mut i = 0;
    while up.u_count.load(Relaxed) != 0 {
        let c = rawq[i].load(Relaxed);
        if c == CEOT {
            i += 1;
            delct.fetch_sub(1, Relaxed);
            break;
        }
        // passc stores one character in user space. It returns -1 if it
        // could not (u_error is then set, and the character stays queued)
        // or if that was the last character the user asked for.
        let last = passc(c) < 0;
        if up.u_error.load(Relaxed) != 0 {
            break;
        }
        i += 1;
        if c == b'\n' {
            delct.fetch_sub(1, Relaxed);
            break;
        }
        if last {
            break;
        }
    }
    // Close up the queue over the i characters taken.
    let left = rawc.load(Relaxed) - i;
    for j in 0..left {
        rawq[j].store(rawq[j + i].load(Relaxed), Relaxed);
    }
    rawc.store(left, Relaxed);
    spl0();
}

/// Called from the device's write routine: print u_count characters from
/// the user.
///
/// V6: sys/dmr/tty.c:ttwrite, which puts the characters on the terminal's
/// output queue and sleeps when the queue is full. Ours go straight to the
/// polled putchar.
pub fn ttwrite() {
    loop {
        // cpass fetches one character from user space, refusing addresses
        // the user program itself may not read.
        let c = cpass();
        if c < 0 {
            break;
        }
        putchar(c as u8);
    }
}
