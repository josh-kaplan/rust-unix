# ADR-0002: Port V6 by translation: literal Rust first, idiomatic Rust second

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

The project has two goals: a small kernel in Rust on the Raspberry Pi 3 B+, and an understanding of how it
works, gained by building it. V6 offers something a new design would not: a complete, small, real UNIX whose
source has been studied line by line for fifty years, with Lions' *Commentary* as the guide.

## Decision

Start from the UNIX Sixth Edition kernel and translate it.

1. Write the boot and platform layer new, in Rust and AArch64 assembly. It replaces V6's PDP-11 assembly.
2. Translate each V6 C file to Rust literally: same structure, same names, same control flow.
3. Only afterwards rewrite the literal Rust as idiomatic Rust, in separate changes.

A bridge is allowed for step 2: copy a V6 C file into `kernel/c/`, change it only enough to compile for AArch64,
and link it into the Rust kernel until its translation is ready. The system stays bootable at every step.

## Consequences

- Every piece of Rust can be read against the C it came from. This is the traceability tenet.
- The literal Rust is not good Rust, on purpose. The idiomatic pass has not begun.
- We expect Rust to make the kernel smaller than the C, and each step measures it.
- **The C bridge has never been needed.** Every file so far was translated straight to Rust, and `kernel/c/` does
  not exist. The bridge remains available.

## See also

- [traceability.md](../standards/traceability.md)
- [v6-source.md](../v6-source.md)
