# ADR-0007: The kernel does not use floating point or SIMD registers

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

AArch64 has 32 large floating point and SIMD registers besides the general ones, and the Rust compiler will use
them for ordinary code (copying memory, for instance) unless told not to. If the kernel uses them, every entry to
the kernel has to save all of them, because the interrupted program may have been using them too.

## Decision

Build the kernel for the target `aarch64-unknown-none-softfloat`, which stops the compiler from touching those
registers. Exception entry saves the general registers only.

## Consequences

- Entering and leaving the kernel is short enough to read in one sitting.
- User programs are built the same way for now, and the kernel traps their use of those registers. If user
  programs are allowed to use them later, the kernel will have to save them on a process switch.
- The kernel cannot do floating point arithmetic. V6's kernel does none.

## See also

- [rust.md](../standards/rust.md)
- `docs/notes/001-boot.md`
- `docs/notes/008-user-mode.md`
