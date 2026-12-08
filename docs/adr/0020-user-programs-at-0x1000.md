# ADR-0020: User programs are linked at `0x1000`, and page 0 is unmapped

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Agent's choice, confirmed by the developer

## Context

V6 programs start at address 0. So a null pointer points at the program's own code, and reading through one
quietly returns instructions instead of failing.

With ELF, the address is one line in the linker script.

## Decision

User programs are linked at `0x1000` (`user/link.ld`). Page 0 is not mapped, so using a null pointer is a fault,
and the kernel ends the program.

## Consequences

- A whole class of bug in user programs shows itself at once.
- `icode`, the few instructions the kernel starts process 1 with, still runs at address 0.

## See also

- `docs/notes/018-exec.md`
- `docs/notes/008-user-mode.md`
