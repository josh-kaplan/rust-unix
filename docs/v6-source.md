# The source material: UNIX Sixth Edition

The system is a translation of UNIX V6 (1975), written for the PDP-11. The original source is in the repository,
unchanged and read-only: `sys/` is the kernel, `source/` the programs and libraries. These are the facts about it
that matter for the port.

- **Kernel size.** About 9,200 lines of C in `sys/ken/` (core kernel) and `sys/dmr/` (device drivers and buffer
  cache), plus about 1,700 lines of PDP-11 assembly in `sys/conf/m40.s`, `m45.s` and `data.s`. Most drivers are for
  PDP-11 peripherals we will never have: RK05, TU10, DH11 and so on.
- **Pre-ANSI C.** V6 C is older than K&R C. It has `=+` instead of `+=`, initialisers without `=` (`int icode[] {...}`),
  no `unsigned` in most places, implicit `int`, and integers used freely as pointers. It will not compile with a modern
  compiler unchanged.
- **The PDP-11 is not AArch64.** These assumptions are everywhere in V6 and all of them break on the Pi:
  - `int` and pointers are 16 bits. Structure layouts, on-disk formats and arithmetic overflow all depend on it.
  - Memory management uses segmentation registers (`seg.h`, the KISA/UISA registers), not page tables. Processes are
    swapped out whole; there is no paging.
  - Each process has a per-process `u` area (`user.h`) at a fixed kernel virtual address, remapped on every context
    switch.
  - Interrupt priority comes from `spl0()` to `spl7()`. AArch64 has exception levels and interrupt masks instead.
  - Context switching uses `savu`, `retu` and `aretu` in assembly, which is the famous "You are not expected to
    understand this" in `slp.c`. `docs/notes/005-processes.md` explains it.
  - Device registers sit at fixed octal addresses in the top 8 KB of the address space (for example `CLOCK1 0177546`).
- **POSIX.** V6 is older than POSIX by about 13 years. Its system calls are POSIX's ancestors, not POSIX. Treat POSIX
  as a later goal, not something V6 gives us for free.
- **Useful references:** Lions' *Commentary on UNIX 6th Edition*; MIT's
  [xv6](https://github.com/mit-pdos/xv6-riscv), a modern ANSI C reimplementation of V6 that is a good model for
  porting decisions; [The Unix Tree](https://www.tuhs.org/cgi-bin/utree.pl).
