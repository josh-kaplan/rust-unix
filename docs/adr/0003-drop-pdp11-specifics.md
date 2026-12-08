# ADR-0003: Drop what is specific to the PDP-11

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

Much of V6 exists because of the machine it ran on: drivers for DEC peripherals, a 64 KB address space,
segmentation registers, a front-panel display. A fully literal translation would carry all of it to a machine
where it means nothing. That is traceable but not simple, so two tenets pull in opposite directions.

## Decision

The goals are simplicity and a port to the Raspberry Pi, not an exact replica of V6. When V6 code exists only
because of the PDP-11 and has no purpose on the Pi, leave it out.

Say so each time, in the commit message, in the comment at the top of the file, and in the step's note, so that
the reader of the C can see what went and why.

## Consequences

- This settles most conflicts between simplicity and traceability without a discussion.
- It is still a judgement. When it is unclear whether something is specific to the PDP-11, ask the developer.
- Examples so far: the disk controller start routines and the UNIBUS map in `bio.c`; the probe for which clock is
  fitted in `main.c`; swapping ([ADR-0004](0004-no-swapping.md)).

## See also

- [ADR-0024](0024-simplicity-over-literal-translation.md), for conflicts this does not cover
