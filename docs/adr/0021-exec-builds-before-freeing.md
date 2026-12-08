# ADR-0021: `exec` builds the new image before freeing the old one

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Agent's choice, confirmed by the developer

## Context

`exec` replaces a process's memory with a new program. V6 releases the old program before it has finished
loading the new one: it has little memory and cannot hold both. A failure after that point leaves the process with
no program to go back to.

## Decision

Build the whole new address space first. Only when that has succeeded, free the old one and switch.

`exec` also reports `ENOEXEC` and `EFAULT` on paths where V6 returns without setting an error.

## Consequences

- An `exec` either works or leaves the caller exactly as it was, however late it fails.
- For a moment both images are in memory.

## See also

- `docs/notes/018-exec.md`
