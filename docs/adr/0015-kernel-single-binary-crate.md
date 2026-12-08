# ADR-0015: The kernel stays a single binary crate for now

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

The [Rust standard](../standards/rust.md) asks for pure logic to be testable on the host with `cargo test`. The
kernel is one `no_std` binary, which cannot be tested that way. Splitting it into a library and a thin binary
would allow host tests of the buffer cache and the filesystem. The agent proposed the split when the buffer cache
was written.

## Decision

Deferred. The kernel stays a single binary crate.

## Consequences

- Kernel logic is tested by booting in QEMU. Checks written for a step are run and then thrown away.
- Only `mkfs`, a host program, has tests that are kept.
- Raise it again if testing in QEMU becomes the bottleneck.

## See also

- `docs/notes/012-buffer-cache.md`
- `docs/notes/013-filesystem-format.md`
