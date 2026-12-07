/*
 * Memory layout of a user program.
 *
 * The linker's output is an ELF file, and that file, unchanged, is what
 * goes on the disk and what the kernel's exec loads. For each of the three
 * pieces below the file has a program header saying where the piece is in
 * the file, what address it belongs at, and what the program may do with
 * it. exec gives each piece its own pages, so that it can protect each
 * differently, which is why each starts on a 4 KiB page boundary:
 *
 *   .text           the code                read and execute
 *   .rodata         constants               read only
 *   .data, .bss     variables               read and write
 *
 * .bss is variables that start as zero. They take no room in the file: the
 * program header gives a size in memory larger than the size in the file,
 * and exec supplies zeros.
 *
 * Nothing is at address 0, so a program that follows a null pointer faults
 * and is stopped. (A V6 program starts at address 0. An ELF file names its
 * own starting address, _start in src/lib.rs.)
 *
 * The -n option in .cargo/config.toml stops the linker padding the file so
 * that each piece starts on a page boundary there too. That matters to
 * systems that map files into memory; exec reads them, and disk space is
 * short.
 */

ENTRY(_start)

SECTIONS
{
    . = 0x1000;

    .text : { *(.text .text.*) }

    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) }

    . = ALIGN(4096);
    .data : { *(.data .data.*) }
    .bss : { *(.bss .bss.*) *(COMMON) }

    /DISCARD/ : {
        *(.comment)
        *(.eh_frame*)
    }
}
