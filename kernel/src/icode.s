// icode: the first user program.
//
// V6: sys/ken/main.c:icode, "the octal bootstrap program executed in user
// mode to bring up the system": eleven words of hand-assembled PDP-11 code
// that main copies to address 0 of process 1.
//
//      sys exec; init; initp
//      br .
// initp: init; 0
// init:  </etc/init\0>
//
// This is the same program for AArch64. It is the only user code in the
// kernel image; everything else a process runs comes from a file, through
// exec. The kernel does not run this code itself. It is here as data, in
// the read-only section, for main to copy (main.rs:icode).
//
// The program runs at user address 0, not at the address the kernel is
// linked at, so it must not contain addresses the linker worked out. "adr"
// is safe: it computes an address relative to the instruction itself.

        .section .rodata
        .balign 8
        .global icode, eicode
icode:
        adr     x1, init            // first argument: the name of the file
        adr     x2, initp           // second: the list of argument strings
        svc     #11                 // sys exec
        b       .                   // exec returns only if it failed: stop
initp:
        .quad   init - icode        // the address of the name, once loaded at 0
        .quad   0                   // end of the list
init:
        .asciz  "/etc/init"
eicode:
