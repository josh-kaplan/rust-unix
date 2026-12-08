# Standard: traceability to V6

The second [tenet](../../TENETS.md) in practice. A reader should be able to put a V6 source file and its Rust
translation side by side and follow one in the other.

## The rules

- **A literal translation** keeps the same structure, names and control flow. Change only what the language or the
  hardware forces you to, and list those changes in the commit message.
- **Translate first, tidy later.** The literal translation is its own commit (`translate:`). Rewriting it as
  idiomatic Rust is a later commit (`idiomatic:`). See [commit-messages.md](commit-messages.md).
- **Name the source.** Every translated item gets a doc comment naming its origin, for example
  `/// V6: sys/ken/alloc.c:balloc`. Keep the V6 names (`iget`, `bread`, `swtch`) in translated code; they can be
  renamed in an `idiomatic:` commit. Code with no V6 original says so: "No V6 original."
- **Say what was left out.** The comment at the top of each file lists which functions of the V6 file are
  translated, which are not yet, and which were dropped and why.
- **Integer widths.** Keep exact V6 widths (`u16`, `i16`, `u8`) for data with a fixed layout: on-disk structures, the
  filesystem format, and anything else that crosses a device or format boundary. Widen values that only live in
  memory (counters, indices, pointers) to native sizes (`usize`, `u32`, `u64`). Note each widening in the commit
  message.
- **Measure.** After each subsystem, record lines of C against lines of literal Rust against lines of idiomatic Rust,
  in the step's note. Whether Rust makes the kernel smaller is one of the questions this project is trying to answer.

## Where the rules bend

Decisions that limit literal translation, so that the question is not reopened each time:

- What exists in V6 only because of the PDP-11 is left out ([ADR-0003](../adr/0003-drop-pdp11-specifics.md)).
- Where the literal form is harder to understand, the simpler form usually wins, but the case is raised with the
  developer first ([ADR-0024](../adr/0024-simplicity-over-literal-translation.md)).
- A translation that would be memory-unsafe in Rust is made safe in the same commit
  ([ADR-0025](../adr/0025-keep-v6-flaws-marked.md)).
- V6 pointers into kernel tables become indexes
  ([ADR-0009](../adr/0009-kernel-tables-atomics-and-indexes.md)).
