# ADR-0022: The boot chain is V6's: the kernel holds no program but `icode`

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

Before there was a filesystem, the first user programs were built into the kernel image. Once `exec` could load a
file, the question was whether the kernel should keep any program inside it.

## Decision

As in V6. The kernel contains one user program, `icode.s`: a few instructions that `exec` the file `/etc/init`.
Everything else a process runs comes from a file. `init` starts the shell.

## Consequences

- The kernel knows nothing about any program, the shell included. Changing a program does not change the kernel.
- If `/etc/init` is missing or broken, the system does not come up.

## See also

- `docs/notes/018-exec.md`
- `docs/notes/019-programs.md`
