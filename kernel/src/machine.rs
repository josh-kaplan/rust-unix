//! Machine-language assists: the small routines V6 wrote in PDP-11 assembly
//! in sys/conf/m40.s, redone for AArch64.
//!
//! The tests that run on the build machine replace this module with
//! host/machine.rs, which has the same functions and no assembly
//! (docs/notes/027-host-tests.md).

use core::arch::{asm, global_asm};

use crate::user::Rsav;

// savu_retu, the context switch.
global_asm!(include_str!("machine.s"));

unsafe extern "C" {
    /// Save the running context into `*save` and resume the one in `*load`.
    ///
    /// V6: sys/conf/m40.s:_savu and _retu. Defined in machine.s.
    ///
    /// # Safety
    /// `load` must hold a context saved by an earlier savu_retu, or one
    /// built by `user::fresh`, whose stack is still intact. Interrupts must
    /// be masked.
    pub fn savu_retu(save: *mut Rsav, load: *const Rsav);

    /// Where a new process first runs. Defined in vectors.s; never called,
    /// only used as an address.
    pub fn forkret();
}

/// Wait for an interrupt.
///
/// V6: sys/conf/m40.s:_idle. Like V6's, it allows interrupts for the length
/// of the wait and then puts the old priority back.
pub fn idle() {
    let s = getps();
    spl0();
    // SAFETY: wfi only suspends the core until an interrupt is pending. It
    // touches no memory and no registers.
    unsafe { asm!("wfi", options(nomem, nostack, preserves_flags)) }
    setps(s);
}

/// Allow all interrupts.
///
/// V6: sys/conf/m40.s:_spl0.
pub fn spl0() {
    // SAFETY: clears the I bit of the interrupt mask. Unmasking IRQs is safe
    // because the exception vectors are installed before main runs.
    unsafe { asm!("msr daifclr, #2", options(nomem, nostack, preserves_flags)) }
}

/// Hold off interrupts.
///
/// V6: sys/conf/m40.s:_spl6, which holds off devices at priority 6 and
/// below. We have one level: every spl above 0 masks all IRQs
/// (docs/adr/0006-one-interrupt-level.md).
pub fn spl6() {
    spl7();
}

/// Hold off all interrupts.
///
/// V6: sys/conf/m40.s:_spl7.
pub fn spl7() {
    // SAFETY: sets the I bit of the interrupt mask. Masking IRQs cannot
    // violate memory safety.
    unsafe { asm!("msr daifset, #2", options(nomem, nostack, preserves_flags)) }
}

/// Read the interrupt mask, to put back later with `setps`.
///
/// V6: the expression `PS->integ`, as in `s = PS->integ;`.
pub fn getps() -> u64 {
    let s: u64;
    // SAFETY: reads the DAIF system register, which has no side effects.
    unsafe { asm!("mrs {}, daif", out(reg) s, options(nomem, nostack, preserves_flags)) }
    s
}

/// Put back an interrupt mask read by `getps`.
///
/// V6: the assignment `PS->integ = s;`.
pub fn setps(s: u64) {
    // SAFETY: writes the DAIF system register, which only masks or unmasks
    // interrupts.
    unsafe { asm!("msr daif, {}", in(reg) s, options(nomem, nostack, preserves_flags)) }
}

/// Make the user address space whose level-1 table is at physical address
/// l1 the one the MMU uses for low (user) addresses. If l1 is 0 there is
/// none, and every low address faults.
///
/// V6: the loop in sys/ken/main.c:sureg that stores the prototypes into the
/// segmentation registers, "*rp++ = *up++ + a;". That is C in V6, because a
/// PDP-11 device register is a memory address. Ours are system registers,
/// which only an instruction can reach.
///
/// # Safety
/// l1 must be 0 or the level-1 table of a user address space that mmu.rs
/// built and has not freed.
pub unsafe fn loadvm(l1: usize) {
    // SAFETY: changing TTBR0 and TCR_EL1.EPD0 changes only what low (user)
    // addresses mean; the kernel runs entirely in the high half. The caller
    // answers for l1.
    unsafe {
        let mut tcr: u64;
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
        if l1 == 0 {
            tcr |= 1 << 7; // EPD0: no user memory, every low address faults
        } else {
            tcr &= !(1 << 7);
            asm!("msr ttbr0_el1, {}", in(reg) l1, options(nomem, nostack, preserves_flags));
        }
        asm!("msr tcr_el1, {}", in(reg) tcr, options(nomem, nostack, preserves_flags));
        // Forget cached translations: they belong to the previous process.
        asm!(
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "isb",
            options(nomem, nostack, preserves_flags)
        );
    }
}
