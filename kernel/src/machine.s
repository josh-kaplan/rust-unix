// The context switch.
//
// savu_retu(save, load): save the running kernel context into *save, then
// resume the context stored in *load. Both point at an Rsav (user.rs):
// x19 to x28, x29, x30, sp.
//
// V6: sys/conf/m40.s:_savu and _retu, in one routine. See
// docs/notes/005-processes.md for why they are combined.
//
// To its caller this is an ordinary function call. It "returns" when some
// other process later resumes the context saved here. The AArch64 calling
// convention says a function call may destroy x0 to x18, so the caller has
// already put anything it cares about in x19 to x28 or on its stack. That
// is why those registers, the frame pointer (x29), the return address (x30)
// and the stack pointer are the whole context. V6 saves less still: only
// sp and r5, because its C compiler saves the other registers on the stack
// at every function entry.

.section .text
.global savu_retu
savu_retu:
    // Save the caller's context. V6: "mov sp,(r0)+; mov r5,(r0)+".
    stp     x19, x20, [x0, #0]
    stp     x21, x22, [x0, #16]
    stp     x23, x24, [x0, #32]
    stp     x25, x26, [x0, #48]
    stp     x27, x28, [x0, #64]
    stp     x29, x30, [x0, #80]     // frame pointer; where to return to
    mov     x9, sp                  // sp cannot be stored directly
    str     x9, [x0, #96]

    // Load the other context. V6: "mov (r0)+,sp; mov (r0)+,r5".
    ldp     x19, x20, [x1, #0]
    ldp     x21, x22, [x1, #16]
    ldp     x23, x24, [x1, #32]
    ldp     x25, x26, [x1, #48]
    ldp     x27, x28, [x1, #64]
    ldp     x29, x30, [x1, #80]
    ldr     x9, [x1, #96]
    mov     sp, x9                  // from here we are on the other stack

    // Return to the address just loaded into x30: into whoever called
    // savu_retu to save that context, or into the entry function of a
    // process that has never run. V6: "jmp (r1)".
    ret
