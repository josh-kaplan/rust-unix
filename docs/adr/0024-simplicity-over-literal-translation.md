# ADR-0024: Simplicity of understanding usually beats literal translation

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

Two tenets conflict whenever the literal translation of some V6 code is harder to understand than a version
written for this machine and this language. [ADR-0003](0003-drop-pdp11-specifics.md) covers the cases caused by
the PDP-11. Others remain: V6 idioms that fight Rust, or mechanisms that later systems found a clearer form for.

## Decision

The simpler option is expected to win nine times out of ten. **Each case is still raised:** the agent
recommends the simpler option and asks. The agent does not choose alone.

## Consequences

- The developer sees every departure from V6 before it is made, which is itself part of the learning.
- Each departure is written down where the reader of the C will look for it: the commit message, the file's
  opening comment, and the note.

## See also

- [TENETS.md](../../TENETS.md)
