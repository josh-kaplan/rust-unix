//! PL011 UART: the serial console hardware.
//!
//! This is the Pi's counterpart of the KL11 console interface. Output is
//! the two register accesses that `sys/ken/prf.c:putchar` needs (`KL->xsr`,
//! `KL->xbr`); putchar itself is in prf.rs. Input is the receive interrupt,
//! from `sys/dmr/kl.c`.
//!
//! We do not initialise the UART. QEMU's PL011 works from reset, and on real
//! hardware the firmware sets it up (115200 baud, 8N1) when it is the primary
//! UART. See docs/notes/001-boot.md.

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::Ordering::Relaxed;

use crate::conf::minor;
use crate::mmu::p2v;
use crate::proc::proc;
use crate::tty::{tp, ttread, ttwrite, ttyinput};
use crate::user::{ENXIO, u};

/// PL011 registers, at the Pi 3's peripheral base 0x3F00_0000 + 0x20_1000
/// (physical).
const UART0: usize = p2v(0x3F20_1000);
/// Data register: write a byte here to transmit it.
const DR: *mut u32 = UART0 as *mut u32;
/// Flag register (read-only status).
const FR: *const u32 = (UART0 + 0x18) as *const u32;
/// FR bit 4: receive FIFO empty.
const FR_RXFE: u32 = 1 << 4;
/// FR bit 5: transmit FIFO full.
const FR_TXFF: u32 = 1 << 5;
/// Interrupt mask register: which conditions raise the UART's interrupt.
const IMSC: *mut u32 = (UART0 + 0x38) as *mut u32;
/// IMSC bit 4: a character has arrived. Bit 6: characters have been sitting
/// in the receive FIFO for a while. (Both, because with the FIFO enabled the
/// first only fires once several characters have collected.)
const IMSC_RX: u32 = (1 << 4) | (1 << 6);

/// The BCM2835 interrupt controller: the Pi's older, main one. The devices
/// in the peripheral block (UART, SD card, USB, ...) are each one numbered
/// line into it, and it passes the result on to the BCM2836 local
/// controller that timer.rs describes. The PL011 is line 57.
const INTC: usize = p2v(0x3F00_B000);
/// Which of lines 32 to 63 are asking for an interrupt.
const IRQ_PENDING_2: *const u32 = (INTC + 0x208) as *const u32;
/// Write a 1 bit to allow that line (32 to 63) to interrupt.
const ENABLE_IRQS_2: *mut u32 = (INTC + 0x214) as *mut u32;
/// The PL011's bit in the two registers above: line 57 - 32.
const IRQ_UART: u32 = 1 << (57 - 32);

/// Is the transmitter ready to take another byte?
///
/// V6: the test `KL->xsr&0200` in sys/ken/prf.c:putchar.
pub fn ready() -> bool {
    // SAFETY: FR is the PL011's memory-mapped flag register on the BCM2837,
    // mapped as device memory by mmu.rs and valid for volatile reads. Reading
    // it has no side effects.
    unsafe { read_volatile(FR) & FR_TXFF == 0 }
}

/// Hand one byte to the transmitter. Call only when `ready()`.
///
/// V6: the assignment `KL->xbr = rc` in sys/ken/prf.c:putchar.
pub fn xmit(c: u8) {
    // SAFETY: DR is the PL011's memory-mapped data register, mapped as
    // device memory by mmu.rs and valid for volatile writes. Writing it
    // queues one byte for transmission (the byte is dropped if the FIFO is
    // full, which is not a memory-safety issue).
    unsafe { write_volatile(DR, c as u32) }
}

/// Open the console: turn on receive interrupts.
///
/// V6: sys/dmr/kl.c:klopen. There is one console, minor device 0. V6 also
/// sets up the terminal's struct tty here, which we do not have.
pub fn klopen(dev: i32, _flag: usize) {
    if minor(dev) >= 1 {
        u().u_error.store(ENXIO, Relaxed);
        return;
    }
    // The first terminal a process opens becomes its controlling terminal:
    // the one whose interrupt character sends it a signal. Its children
    // inherit that (slp.rs:newproc).
    let p = &proc[u().u_procp.load(Relaxed)];
    if p.p_ttyp.load(Relaxed) == 0 {
        p.p_ttyp.store(tp(), Relaxed);
    }
    // V6: addr->klrcsr =| IENABLE|DSRDY|RDRENB;
    // SAFETY: IMSC is the PL011's interrupt mask register and ENABLE_IRQS_2
    // is a register of the BCM2835 interrupt controller; both are mapped as
    // device memory by mmu.rs. Writing them only allows the UART to raise
    // an interrupt, which trap.rs handles.
    unsafe {
        write_volatile(IMSC, IMSC_RX);
        write_volatile(ENABLE_IRQS_2, IRQ_UART);
    }
}

/// V6: sys/dmr/kl.c:klclose, which waits for queued output to drain and
/// marks the terminal closed. Our output is not queued.
pub fn klclose(_dev: i32, _flag: usize) {}

/// V6: sys/dmr/kl.c:klread.
pub fn klread(_dev: i32) {
    ttread();
}

/// V6: sys/dmr/kl.c:klwrite.
pub fn klwrite(_dev: i32) {
    ttwrite();
}

/// Is the UART the device that is interrupting?
pub fn pending() -> bool {
    // SAFETY: IRQ_PENDING_2 is a read-only register of the BCM2835 interrupt
    // controller, mapped as device memory by mmu.rs. Reading it has no side
    // effects.
    unsafe { read_volatile(IRQ_PENDING_2) & IRQ_UART != 0 }
}

/// The receive interrupt: take every character that has arrived and hand
/// it to the terminal code.
///
/// V6: sys/dmr/kl.c:klrint. The KL11 holds one character; the PL011 may
/// hold several, so this loops until it is empty. Reading the data register
/// is also what makes the UART drop its interrupt.
pub fn klrint() {
    // SAFETY: FR and DR are the PL011's memory-mapped registers, mapped as
    // device memory by mmu.rs. Reading DR removes one received character
    // from the UART, which is the intent.
    unsafe {
        while read_volatile(FR) & FR_RXFE == 0 {
            let c = read_volatile(DR) as u8;
            ttyinput(c);
        }
    }
}
