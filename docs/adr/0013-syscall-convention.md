# ADR-0013: The system call convention is V6's, moved to AArch64

- **Status:** Provisional
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Agent's choice, developer to confirm

## Context

A user program asks the kernel for something with a trap instruction, and the two must agree on where the call's
number, its arguments, its result and its error go. In V6 a call is `sys write; buf; count`: the number is in the
instruction, the first argument in `r0`, the rest follow the instruction, the result comes back in `r0`, and the
carry bit is set on error.

## Decision

Keep V6's convention as far as the machine allows:

- `svc #n`, with V6's call numbers.
- What V6 passes in `r0` goes in `x0`; the other arguments in `x1` onwards.
- The result comes back in `x0`. On error the carry flag is set and `x0` holds the error number.

So a file descriptor goes in `x0` (`read`, `write`, `close`, `seek`) and a path in `x1` (`open`, `creat`,
`unlink`, `exec`).

## Consequences

- `trap` and the system call handlers stay close to V6's.
- Only the user library (`user/src/lib.rs`) knows the convention, so changing it later touches one file on each
  side.
- The alternative is the Linux convention: the number in `x8`, and a negative result for an error. It would
  matter only if we wanted to run programs built for Linux, and their call numbers differ from V6's anyway.

## See also

- `docs/notes/008-user-mode.md`
- `kernel/src/sysent.rs`
