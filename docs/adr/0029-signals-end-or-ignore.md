# ADR-0029: A signal either ends the process or is ignored

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

In V6 a program can ask for a function of its own to be called when a signal arrives. V6 pushes the program's
`pc` and `ps` on its stack and starts the function, which returns with an ordinary `rts`.

On AArch64 a function is free to overwrite the registers the interrupted code was using (`x0` to `x18`, `x30`).
They would have to be saved too, and restored by a new system call, as every later UNIX does with `sigreturn`.

## Decision

For now a signal has two possible effects: the default, which ends the process, or being ignored. The `signal`
system call refuses any value but 0 and 1. Functions for signals are a later step.

## Consequences

- Control-C works: it ends the running program and the shell carries on.
- A program cannot clean up when interrupted. `ed` ignores the interrupt key, where V6's catches it and prints
  `?`.
- When functions are added, the way back from one is a design decision for the developer.

## See also

- `docs/notes/025-signals.md`
