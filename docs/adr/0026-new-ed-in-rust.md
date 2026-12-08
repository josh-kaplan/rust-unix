# ADR-0026: The editor is a small new `ed`, written in Rust

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

A usable system needs a way to create and change files from inside it. The choices were to port V6's `ed.c`, to
write a small new line editor, or to write a screen editor.

A screen editor needs the terminal to deliver one key at a time and to move the cursor, and the stand-in terminal
driver only delivers whole lines.

## Decision

A new `ed`, in Rust, that works the way V6's does for the commands it has.

## Consequences

- It needs nothing from the terminal but lines.
- It is not a translation. Left out: regular expressions, and the commands `g`, `v`, `j`, `k`, `m`, `t`, `l`,
  `u` and `!`.
- A regular expression matcher would be a step of its own. `grep` needs the same thing.

## See also

- `docs/notes/022-ed.md`
