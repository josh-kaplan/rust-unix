# ADR-0012: Temporary shortcuts are allowed, if the code says so

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

Building in small steps means the system is useful to try before every part is finished. Sometimes the shortest
way to the next working system is a stand-in for something that will be done properly later.

## Decision

A shortcut is allowed on the way to an interactive system, as long as the code says so: a comment marked
`TEMPORARY`, with what replaces it.

## Consequences

- `grep -rn TEMPORARY kernel/src user/src` lists the shortcuts that remain.
- Retired: `read` and `write` once talked straight to the console and ignored the file descriptor.
- Still standing: `kernel/src/tty.rs` is a small stand-in for V6's terminal driver.
- A security weakness left on purpose uses a different marker, `SECURITY(TEMPORARY)`
  ([security.md](../standards/security.md)).

## See also

- `kernel/src/tty.rs`
