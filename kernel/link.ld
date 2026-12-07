/*
 * Memory layout of the kernel image.
 *
 * The Pi firmware loads kernel8.img at physical address 0x80000 and jumps
 * to its first byte, so .text.boot (src/boot.s) must come first.
 *
 * The kernel runs in the high half of the address space: every address here
 * is the physical address plus KERNBASE. See docs/notes/006-mmu.md.
 *
 * The kernel is mapped in 2 MiB blocks, and a block is either executable or
 * writable, never both. So code and constants go in the first block, and
 * everything writable starts at the next 2 MiB boundary. Once the kernel has
 * initialised data (.data), the gap before it is padding in kernel8.img.
 */

ENTRY(_start)

KERNBASE = 0xffffff8000000000;      /* must match boot.s and mmu.rs */

SECTIONS
{
    . = KERNBASE + 0x80000;

    .text : {
        KEEP(*(.text.boot))
        *(.text .text.*)
    }

    .rodata : {
        *(.rodata .rodata.*)
    }

    __etext = .;
    ASSERT(__etext <= KERNBASE + 0x200000, "kernel code and constants do not fit in the first 2 MiB block")

    . = KERNBASE + 0x200000;

    .data : {
        *(.data .data.*)
    }

    /* Zero-initialised statics. Not stored in the image; boot.s clears it. */
    .bss (NOLOAD) : {
        . = ALIGN(16);
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }

    /* 64 KiB boot stack, after BSS. AArch64 needs sp 16-byte aligned. */
    . = ALIGN(16);
    . += 0x10000;
    __stack_top = .;

    /* End of the kernel. Memory from here up is free (main.rs). */
    . = ALIGN(4096);
    __end = .;

    /DISCARD/ : {
        *(.comment)
        *(.eh_frame*)
    }
}
