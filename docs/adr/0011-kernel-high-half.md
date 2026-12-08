# ADR-0011: The kernel lives in the high half of the address space, user processes in the low half

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

With the MMU on, every address the kernel or a program uses is translated through page tables. The kernel has to
be mapped while a user program runs, so that a system call or an interrupt can enter it, and it must not be
reachable by the program.

AArch64 has two page-table roots: `TTBR1_EL1` for high addresses and `TTBR0_EL1` for low ones.

## Decision

The kernel is mapped in the high half through `TTBR1_EL1`, once, for good. Kernel virtual address = physical
address + `KERNBASE`. Each user process gets the low half through `TTBR0_EL1`, and a process switch changes only
that register.

## Consequences

- A user address and a kernel address can be told apart by looking at them, which makes checking user pointers
  simple.
- The kernel image is linked to run at `KERNBASE + 0x80000` but loaded at `0x80000`, so `boot.s` runs with the MMU
  off until it has built the first tables.
- Chosen in the same step, by the agent: address spaces of 39 bits (three levels of table, one fewer to
  understand), and 2 MiB blocks for the kernel's own mappings (two static tables and no table-building code).
- All of physical memory is mapped read/write in the kernel, as in xv6 and Linux. That is what lets the kernel
  copy to and from any process.

## See also

- `docs/notes/006-mmu.md`
- `kernel/src/mmu.rs`
- [ADR-0020](0020-user-programs-at-0x1000.md)
