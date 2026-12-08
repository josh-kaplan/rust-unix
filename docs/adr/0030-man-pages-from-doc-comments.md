# ADR-0030: Manual pages are the comments at the top of the user programs

- **Status:** Accepted
- **Date:** 2026-12-07
- **Decided by:** Developer

## Context

The system had no manual, and its absence was felt when using it. V6's manual pages are files of `nroff`
input, written and kept up by hand, apart from the programs they describe.

Every program in `user/src/bin/` already began with a `//!` comment saying what it does, how to use it, where it
came from and how it works.

## Decision

The comment is the manual page. The build copies the leading `//!` lines of each program into
`/usr/man/man1/NAME.1` on the disk, and `man NAME` prints the file.

## Consequences

- There is one copy of the text, so the page cannot disagree with the program's own description.
- The comment has two readers now: someone at the terminal and someone reading the source. It should say what
  the program does and how to use it first.
- A page is plain text. There is no formatter, and only section 1 of the manual.
- Still to settle: whether pages follow V6's fixed headings (NAME, SYNOPSIS, DESCRIPTION). `cat`'s page is
  written that way as a trial.

## See also

- `docs/notes/026-man-pages.md`
