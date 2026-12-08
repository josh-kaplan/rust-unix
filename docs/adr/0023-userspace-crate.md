# ADR-0023: User programs are a separate `no_std` crate, one program to a file

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

User programs need a home, a way to be built, and a shared library for the entry point and the system calls. V6's
are C and assembly in `source/`, linked with `libc.a`. They cannot be compiled as they are, and translating all of
them is not the project.

## Decision

- Userspace is `user/`, a crate separate from the kernel, `no_std`, with no dependencies.
- `src/lib.rs` is what every program shares: the project's libc.
- Each file in `src/bin/` is one program.
- The programs are new, small, and do what their V6 namesakes do. They are written for the reader, not ported.
- **Open:** real user programs are wanted eventually. Whether those are ported V6 programs or new ones is
  undecided, and **kernel decisions must not rule out either**.

## Consequences

- A new program is one file and two lines in `fs/proto`.
- The user library has to stay small enough to read.
- Where a program is not V6's, its comment says whose it is. `test`, `expr` and the shell's language are the
  Seventh Edition's.

## See also

- `docs/notes/019-programs.md`
- [directory-layout.md](../standards/directory-layout.md)
