# ADR-0004: No swapping

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

V6 runs more processes than fit in memory by copying whole processes out to disk and back: swapping. A PDP-11/40
had at most 248 KB of memory, so this was essential. The code for it runs through `sched()`, `newproc()`,
`expand()` and `xswap()`, and through the process flags `SLOAD`, `SSWAP` and `SLOCK`.

The Raspberry Pi 3 B+ has 1 GB.

## Decision

There is no swapping. A process is always in memory. The functions above lose their swapping logic, and each place
says so.

## Consequences

- `sched()` loses most of its body: 71 lines of it were swapping.
- Running out of memory is an error where V6 would swap: `fork` and `exec` can fail with `ENOMEM`.
- Nothing limits how much memory one program takes. V6 had a natural limit of 64 KB.
- No swap device is needed, which keeps storage simple.

## See also

- `docs/notes/005-processes.md`
- `docs/notes/011-fork-exit-wait.md`
