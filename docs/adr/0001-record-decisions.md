# ADR-0001: Record decisions as ADRs

- **Status:** Accepted
- **Date:** 2026-12-07
- **Decided by:** Developer

## Context

Decisions about the design used to be kept in `CLAUDE.md`, the instructions file for AI agents. That file grew
until it was as much a record of the project's state as a set of instructions, and it was the wrong place for a
person to look for why the system is the way it is.

The project is documented in the style of NASA and DoD systems engineering: requirements, a
description of the architecture, and a record of each decision, all written for people first.

## Decision

Each decision that shapes the system, or that settles a conflict between the [tenets](../../TENETS.md), is recorded
as an architecture decision record (ADR): one short file in `docs/adr/`, numbered in order, saying what the
question was, what was decided, and what follows from it.

- An accepted ADR is not rewritten. If the decision changes, a new ADR supersedes it and the old one is marked.
- A choice an agent made that the developer has not yet confirmed is recorded as *Provisional*. It is in force until
  the developer says otherwise.
- Small choices that affect only one step stay in that step's note, under "Decisions and open questions". A choice
  becomes an ADR when later work has to follow it.

## Consequences

- ADRs 0002 to 0031 were written on 2026-12-07 from the decisions then in `CLAUDE.md`. They are numbered roughly in
  the order the subjects came up, not strictly by date. Where the date of a decision was not written down, the ADR
  says so.
- `CLAUDE.md` now points here and holds instructions only.
- The notes written before this date refer to decisions as being "in `CLAUDE.md`". They are left as they were.

## See also

- [README.md](README.md), the index and the template
