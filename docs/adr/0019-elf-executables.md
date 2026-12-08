# ADR-0019: Executable files are ELF

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

`exec` loads a program from a file, so the kernel and the tools that build programs must agree on the file's
format. V6's is a.out: eight 16-bit words giving the sizes of the text, data and bss, then the text and the data.
The Rust toolchain produces ELF, the format every current system uses.

Keeping a.out would mean converting every program after it is built, and keeping 16-bit sizes.

## Decision

Executables are ELF: `ET_EXEC` files for AArch64, loaded by `sys1.rs:exec` using `elf.rs`.

`exec` treats the file as untrusted, and refuses a segment that is both writable and executable.

## Consequences

- Programs go on the disk exactly as cargo builds them.
- The file says where each segment is loaded, so the kernel no longer decides where a program starts
  ([ADR-0020](0020-user-programs-at-0x1000.md)).
- `elf.rs` has no V6 original.

## See also

- `docs/notes/018-exec.md`
