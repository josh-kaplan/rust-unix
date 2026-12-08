# ADR-0025: Literal translations keep V6's flaws, marked; memory safety is the exception

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

V6 trusted its users and its hardware. Some of its code is wrong by today's standards: an unchecked table, a
resource that leaks, a check left to a user program. Security says fix it. Traceability says a translation that
silently differs from its source cannot be read against it. This was the first conflict between tenets to be
settled.

## Decision

A literal translation keeps V6's behaviour, flaws included.

- Each flaw is marked where it is: `// SECURITY(V6): <issue>`.
- Each is fixed in its own `security:` commit, so that the fix can be read as a change to V6's design.

**The one exception:** where a literal translation would be memory-unsafe in Rust (out-of-bounds indexing, an
unchecked user pointer, aliasing), it is made safe in the translation, and the commit message says so. Rust's
safety guarantees are not up for negotiation.

## Consequences

- The system carries known flaws, and they can be listed: `grep -rn 'SECURITY(V6)' kernel/src`.
- A flaw that a user can reach has to be fixed before the system has users who are not trusted.
- The baseline in the [security standard](../standards/security.md) is not affected: user pointers are always
  checked and memory is always W^X.

## See also

- [security.md](../standards/security.md)
