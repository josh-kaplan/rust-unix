# ADR-0017: Kernel-space file I/O is limited to the directory entry

- **Status:** Provisional
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Agent's choice, developer to confirm

## Context

V6's `readi` and `writei` copy between a file and the address in `u.u_base`. Normally that is an address in the
user's program. When the flag `u.u_segflg` is set it is an address in the kernel, and V6 will copy to or from
anywhere. The kernel uses this to read and write directory entries through its own buffer, `u.u_dent`.

Translated literally, that is a raw kernel pointer and an `unsafe` copy that trusts whatever is in `u_base`.

## Decision

With `u_segflg` set, `u_base` is an offset into `u_dent`, and nothing else in the kernel can be the source or
the destination.

## Consequences

- No raw pointer, and a wrong value cannot reach arbitrary kernel memory.
- Code that needs kernel-space I/O to somewhere else (V6's `exec` reads the file header this way) has to do it
  another way.

## See also

- `docs/notes/017-files.md`
