//! The clock hardware: the ARM generic timer and its interrupt routing.
//!
//! V6's counterpart is the KW11-L line clock, a single register at `lks`
//! that interrupts 60 times a second off the mains frequency. See
//! docs/notes/004-clock-interrupt.md.
//!
//! Two pieces of hardware are involved here:
//!
//! - The **generic timer** is part of each CPU core and is reached through
//!   system registers, not memory. It has a counter (CNTVCT_EL0) that runs
//!   at CNTFRQ_EL0 ticks per second, and a compare value (CNTV_CVAL_EL0).
//!   It interrupts for as long as counter >= compare value. We use the
//!   "virtual" timer (CNTV), which is the one meant for a kernel at EL1.
//! - The **BCM2836 local interrupt controller**, memory-mapped at
//!   0x4000_0000, decides which core each timer interrupt goes to and
//!   reports which interrupts are pending.

use core::arch::asm;
use core::ptr::{read_volatile, write_volatile};

use crate::mmu::p2v;
use crate::param::HZ;

/// BCM2836 local peripherals, at physical 0x4000_0000.
const LOCAL: usize = p2v(0x4000_0000);
/// Core 0 timers interrupt control: which timer interrupts reach core 0.
const TIMER_INT_CTRL0: *mut u32 = (LOCAL + 0x40) as *mut u32;
/// Core 0 IRQ source: which interrupts are pending for core 0.
const IRQ_SOURCE0: *const u32 = (LOCAL + 0x60) as *const u32;
/// Bit 3 in both registers: the virtual timer interrupt (CNTVIRQ).
const CNTVIRQ: u32 = 1 << 3;

/// Ask for the next clock interrupt, 1/HZ seconds after the previous one.
///
/// V6: the statement `*lks = 0115`, which both starts the clock
/// (sys/ken/main.c:main) and acknowledges each tick (sys/ken/clock.c:clock).
/// This does both jobs too: setting a new deadline is what makes the timer
/// stop asserting the current interrupt.
///
/// The new deadline is measured from the old deadline, not from now.
/// Interrupts are always delivered a little late, and measuring from now
/// would add that delay to every tick and make the clock run slow.
pub fn restart() {
    // SAFETY: the system registers are the EL1 virtual timer's, accessible
    // at EL1; writing them only schedules an interrupt. TIMER_INT_CTRL0 is a
    // memory-mapped register of the BCM2836 local interrupt controller,
    // mapped as device memory by boot.s:kl1 and valid for volatile writes.
    unsafe {
        let (frq, now, last): (u64, u64, u64);
        asm!("mrs {}, cntfrq_el0", out(reg) frq, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, cntvct_el0", out(reg) now, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, cntv_cval_el0", out(reg) last, options(nomem, nostack, preserves_flags));
        // Counter ticks per clock tick.
        let tick = frq / HZ as u64;
        let mut next = last.wrapping_add(tick);
        // First call, or we fell more than a whole tick behind: start afresh
        // from now. The second test also catches a garbage compare value
        // left in the register at power-on.
        if next <= now || next > now + tick {
            next = now + tick;
        }
        asm!("msr cntv_cval_el0, {}", in(reg) next, options(nomem, nostack, preserves_flags));
        // CNTV_CTL_EL0 bit 0 = enable, bit 1 (interrupt mask) = 0.
        asm!("msr cntv_ctl_el0, {}", in(reg) 1u64, options(nomem, nostack, preserves_flags));
        // Route the virtual timer interrupt to core 0's IRQ line.
        write_volatile(TIMER_INT_CTRL0, CNTVIRQ);
    }
}

/// Is the clock the device that is interrupting?
///
/// V6 has no equivalent: each PDP-11 device interrupts through its own
/// vector, so the clock's handler is entered directly. AArch64 has one IRQ
/// vector for every device, and the kernel has to ask.
pub fn pending() -> bool {
    // SAFETY: IRQ_SOURCE0 is a read-only memory-mapped register of the
    // BCM2836 local interrupt controller, mapped as device memory by
    // boot.s:kl1 and valid for volatile reads. Reading it has no side effects.
    unsafe { read_volatile(IRQ_SOURCE0) & CNTVIRQ != 0 }
}
