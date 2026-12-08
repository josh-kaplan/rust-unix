# Standard: security

The third [tenet](../../TENETS.md) in practice.

## The baseline

These hold for all kernel code, and have since the first commit:

- **Validate every user pointer and length that crosses the kernel boundary.** These checks are the descendants of
  V6's `fubyte` and `subyte`.
- **Map memory W^X:** never both writable and executable. This applies to the kernel and to user programs.
- **Keep kernel and user address spaces separate.**
- **No secrets, keys or credentials in the repository.**

## V6's flaws

V6 trusted its users. A literal translation carries some of that trust over
([ADR-0025](../adr/0025-keep-v6-flaws-marked.md)):

- **Do not fix a V6 flaw silently** in a translation. That breaks traceability. Mark it where it is,
  `// SECURITY(V6): <issue>`, and describe it in the step's note.
- **Fix it in its own `security:` commit,** which removes the marker.
- **The one exception is memory safety.** Where a literal translation would be memory-unsafe in Rust (out-of-bounds
  indexing, an unchecked user pointer, aliasing), make it safe in the `translate:` commit and say so in the
  commit message. Rust's safety guarantees are not up for negotiation.

`grep -rn 'SECURITY(V6)' kernel/src` lists the flaws that are still open.

## Deliberate weaknesses

Sometimes something is left weak for now, so that the mechanism can be understood before it is
hardened. That is allowed only when it is loud:

- A decision record says so. The first is [ADR-0031](../adr/0031-weak-passwords-for-now.md), on passwords.
- The code is marked `// SECURITY(TEMPORARY): <what is weak, and what replaces it>`.
- The step's note has a section on what is weak and what would replace it.
- The weakness is listed under *Waivers* in [requirements.md](../requirements.md).

## Write it down

When a design choice trades security away for simplicity, record the trade-off and the reason in the step's note
under "Decisions and open questions". If it constrains later work, it is a decision record.
