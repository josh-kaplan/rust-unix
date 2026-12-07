// Kernel entry point for the Raspberry Pi 3 (AArch64).
//
// V6: sys/conf/m40.s:start. The V6 stub does four things: set up the
// memory-management registers, get a stack, clear BSS, call main. This file
// does the same four things.
//
// The firmware loads kernel8.img at physical address 0x80000 and jumps here
// with the MMU off. But the kernel is linked to run at KERNBASE + 0x80000,
// in the high half of the address space (docs/notes/006-mmu.md). So until
// the MMU is on, this code is running at addresses it was not linked for.
// That works only as long as every address it uses is PC-relative ("adr",
// "adrp", branches), which is the same distance away wherever the code
// happens to be. "ldr x1, =symbol" is NOT PC-relative: it loads the linked,
// high address. It is used below only once the MMU is on, and once
// deliberately to get there.

// Must match KERNBASE in mmu.rs and link.ld.
.equ KERNBASE, 0xffffff8000000000

// MAIR_EL1: the memory types that page-table entries choose between.
//   index 0 = 0xff: normal memory, cached
//   index 1 = 0x04: device memory (no caching, no reordering of accesses)
.equ MAIR, 0x04ff

// TCR_EL1: the shape of the two address-space halves.
//   T0SZ = T1SZ = 25: each half is 2^(64-25) = 2^39 bytes (512 GB), which
//     with 4 KiB pages makes a three-level table.
//   TG0, TG1: 4 KiB pages. IRGN/ORGN/SH: table walks use cached memory.
//   IPS = 0: physical addresses are 32 bits (4 GB), enough for the Pi 3.
.equ TCR, (25 << 0) | (1 << 8) | (1 << 10) | (3 << 12) | (25 << 16) | (1 << 24) | (1 << 26) | (3 << 28) | (2 << 30)
// TCR_EL1.EPD0: do not use TTBR0 at all; every low address faults.
.equ TCR_EPD0, (1 << 7)

// SCTLR_EL1: 0x30d00800 is the bits that must be 1. To that we add
//   M   (bit 0):  MMU on
//   C   (bit 2):  data cache on
//   I   (bit 12): instruction cache on
//   WXN (bit 19): any writable page is automatically not executable. This
//                 is W^X enforced by the hardware, whatever the tables say.
.equ SCTLR, 0x30d00800 | (1 << 0) | (1 << 2) | (1 << 12) | (1 << 19)

.section .text.boot
.global _start

_start:
    // --- 1. Only core 0 continues ------------------------------------------
    // MPIDR_EL1 identifies the core we are running on. Its low two bits are
    // the core number (0 to 3) on this SoC. Current firmware and QEMU hold
    // cores 1 to 3 themselves, but older firmware started all four here.
    mrs     x1, mpidr_el1           // x1 = this core's ID register
    and     x1, x1, #3              // keep the core number
    cbnz    x1, park                // cores 1 to 3 sleep forever

    // --- 2. Drop from EL2 (hypervisor) to EL1 (kernel) ---------------------
    // CurrentEL holds the exception level in bits [3:2]. The Pi firmware
    // starts us at EL2. If we are already at EL1, skip the drop.
    mrs     x1, CurrentEL           // x1 = current exception level << 2
    cmp     x1, #(2 << 2)           // are we at EL2?
    b.ne    at_el1                  // no: assume EL1 and carry on

    mov     x1, #(1 << 31)          // HCR_EL2.RW = 1: EL1 runs AArch64,
    msr     hcr_el2, x1             //   and nothing is trapped to EL2
    msr     cntvoff_el2, xzr        // virtual timer = physical timer + 0
    mov     x1, #0x33ff             // CPTR_EL2: reserved-1 bits only, so
    msr     cptr_el2, x1            //   nothing at EL1 or EL0 traps to EL2

    // There is no "lower my privilege" instruction. Instead we fake an
    // exception return: say what state to "return" to (SPSR_EL2) and where
    // (ELR_EL2), then execute eret.
    mov     x1, #0x3c5              // D, A, I, F masked (0x3c0); mode EL1h
    msr     spsr_el2, x1            //   (0x5): EL1 using its own stack ptr
    adr     x1, at_el1              // "return" address
    msr     elr_el2, x1
    eret                            // now at EL1, interrupts masked

at_el1:
    // --- 3. Set up memory management and turn it on ------------------------
    // V6: "initialize systems segments ... inc SSR0". V6 loads its eight
    // kernel segmentation registers and sets the enable bit. We point the
    // MMU at a ready-made page table (kl1, below) and set the enable bit.
    ldr     x1, =MAIR
    msr     mair_el1, x1
    ldr     x1, =TCR
    msr     tcr_el1, x1

    // The same table serves both halves for a moment. TTBR1 (high half) is
    // the kernel's permanent mapping. TTBR0 (low half) maps the same memory
    // at its physical addresses: when the MMU comes on, the pc is still a
    // low, physical address, and the next instruction must still be there.
    adrp    x1, kl1                 // PC-relative, so this is the table's
    add     x1, x1, :lo12:kl1       //   physical address, which is wanted
    msr     ttbr0_el1, x1
    msr     ttbr1_el1, x1
    tlbi    vmalle1                 // discard any stale cached translations
    dsb     nsh                     //   and wait for that to finish
    isb

    ldr     x1, =SCTLR
    msr     sctlr_el1, x1           // MMU on
    isb                             // (this instruction is fetched through it)

    // Jump from the low copy of the kernel to the high one. Same code, same
    // physical memory, different address.
    ldr     x1, =high               // the linked (high) address of "high"
    br      x1

high:
    // From here on, absolute addresses work. Drop the low mapping: the low
    // half now belongs to user processes, and there are none yet. A null
    // pointer in the kernel faults from here on.
    mrs     x1, tcr_el1
    orr     x1, x1, #TCR_EPD0
    msr     tcr_el1, x1
    isb
    tlbi    vmalle1
    dsb     nsh
    isb

    // --- 4. Get a stack ----------------------------------------------------
    // V6: "mov $_u+[usize*64.],sp". The linker script reserves the stack.
    ldr     x1, =__stack_top
    mov     sp, x1                  // the stack grows downwards from here

    // --- 5. Install the exception vectors ----------------------------------
    // From here on, a fault lands in vectors.s instead of at a random
    // address. V6's vectors are at fixed low addresses, so it has no such
    // step; AArch64 lets the kernel put the table anywhere.
    ldr     x1, =vectors
    msr     vbar_el1, x1

    // --- 6. Clear BSS ------------------------------------------------------
    // V6: "clear bss". Rust, like C, assumes zero-initialised statics really
    // are zero, and nobody else has zeroed this memory for us.
    ldr     x1, =__bss_start        // x1 = cursor
    ldr     x2, =__bss_end          // x2 = end (both 16-byte aligned)
1:  cmp     x1, x2
    b.hs    2f                      // cursor >= end: done
    str     xzr, [x1], #8           // store 8 zero bytes, advance cursor
    b       1b
2:
    // --- 7. Call main ------------------------------------------------------
    // V6: "jsr pc,_main". In V6, main returning means "enter user mode".
    // We have no user mode yet, and main does not return.
    //
    // V6 sets the processor priority to 0 just before this ("mov $30000,PS"),
    // so main runs with interrupts allowed. We do the same: clear the I bit
    // in the interrupt mask. Nothing can interrupt yet, because no device has
    // been told to; main starts the clock when it is ready.
    msr     daifclr, #2             // unmask IRQs
    bl      main

park:
    wfe                             // sleep until an event, then
    b       park                    //   go back to sleep

// The kernel's top-level (level 1) page table: 512 entries, each covering
// 1 GB. Only two are used. It lives here, in assembly, because its first
// entry holds the address of another table, and only the linker can work
// that out ahead of time.
//
// V6: the values loaded into KISA0-KISA7 and KISD0-KISD7 in m40.s:start.
.section .rodata
.balign 4096
.global kl1
kl1:
    // Entry 0, physical 0 to 1 GB: RAM and the main peripherals. Points to
    // the level-2 table KL2 (mmu.rs), which divides it into 2 MiB blocks.
    // A table entry is the table's physical address with the low bits 0b11.
    .quad   KL2 - KERNBASE + 3
    // Entry 1, physical 1 to 2 GB: the BCM2836 local peripherals (timer
    // routing) at 0x4000_0000. One 1 GB block of device memory, read/write,
    // never executable. Same bits as DEVICE in mmu.rs.
    .quad   0x40000000 | (1 << 54) | (1 << 53) | (1 << 10) | (1 << 2) | 1
    .fill   510, 8, 0               // everything else: not mapped
