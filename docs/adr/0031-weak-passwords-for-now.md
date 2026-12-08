# ADR-0031: Passwords need not be secure yet

- **Status:** Accepted
- **Date:** 2026-12-07
- **Decided by:** Developer

## Context

Users and `login` are the next milestone, and `login` has to check a password against something stored. Doing
that well (a slow salted hash, a password file ordinary users cannot read) is a subject of its own. The security
tenet says to design it in from the start.

This is a learning system. Its authentication is to be understood as a mechanism first and hardened afterwards:
real security is not taken on until the rest of the system is understood deeply.

## Decision

When `login` is built, V6's `crypt`, or something weaker still (even plain base64), is acceptable.

This is a deliberate exception to the security tenet, and it must be loud:

- a `// SECURITY(TEMPORARY):` comment where passwords are checked and where they are stored;
- a section in the step's note saying what is weak and what would replace it;
- an entry under *Waivers* in [requirements.md](../requirements.md).

## Consequences

- **Passwords on this system protect nothing.** Do not reuse a real password on it.
- The whole mechanism can be read and understood before any cryptography is involved.
- This ADR is to be superseded when authentication is hardened.

## See also

- [security.md](../standards/security.md)
- [roadmap.md](../roadmap.md), milestone 12
