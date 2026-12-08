# ADR-0028: A signal that interrupts a sleeping system call makes `sleep` return `true`

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

A process waiting inside a system call (for a key to be typed, say) must be able to be interrupted by a signal.
V6 does it with a jump: `sleep` calls `aretu(u.u_qsav)`, which abandons everything on the kernel stack and
resumes in `trap` as though the system call had just returned with an error. It is short, and it is the hardest
control flow in the kernel to follow. In Rust a jump like that would skip the clean-up of everything in between.

## Decision

`sleep` returns `true` when a signal interrupted it. Each caller gives up and returns, and so on up the stack,
until `trap` makes the error `EINTR`.

## Consequences

- The control flow is ordinary function return, and can be read.
- **Any new `sleep` at a priority of 0 or more must check the result.** Nothing but care enforces this. Marking
  the result `#[must_use]` would, at the price of a `let _ =` at the nine sleeps that cannot be interrupted.

## See also

- `docs/notes/025-signals.md`
