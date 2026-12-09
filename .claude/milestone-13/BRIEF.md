# Common brief for every agent working on milestone 13

You are one of several agents working on this repository (a UNIX V6 kernel translated to Rust for the Raspberry
Pi 3 B+). An orchestrator coordinates you. Read this whole brief first. The files in this directory
(`.claude/milestone-13/`) are working papers for the milestone and are removed when it is finished.

## What the developer asked for

1. Finish the translation of the original V6 kernel into Rust.
2. Define tests. This machine does not and will not have QEMU: the developer or another agent will run the tests
   elsewhere, so the test suite and a written, human-understandable test plan matter a great deal.
3. Update the documentation, particularly the systems engineering documents. They read as if written for agents:
   short, terse, without background or context. They are for humans first; agents are a secondary reader.

## Rules that override CLAUDE.md for this milestone

- The developer HAS asked for commits, pushes and a pull request on branch `claude/unix-rust-clone-7fcxml`
  (PR #1), but **only the orchestrator commits and pushes.** The permission system refuses `git commit` and
  `git push` to every other agent: do not try them, and do not look for another way. Hand your work over like
  this instead, when it is complete and the gates are clean:
  1. `git status --short`, and look at every path.
  2. Stage exactly the files of the commit, by name (`git add <path> ...`). Never `git add -A` or `git add .`.
     Never stage anything under `target/`, an image file, or a scratch file.
  3. Write the commit message to the file your task prompt names: the tag and subject line; a blank line; the
     body `docs/standards/commit-messages.md` requires (for a `translate:` commit, what differs from the C and
     why: what the language or machine forced, each integer widened, anything made memory-safe, anything left
     out as PDP-11-specific or swapping; always what was tested and where, and what was not: QEMU, the Pi).
     No trailer lines: the orchestrator adds them.
  4. Stop, and say so in your final message. Do not touch the index or the staged files again.
  Never reset, stash, checkout, rebase, amend or otherwise change git state beyond `git add`.
- **Work in pieces that finish in about half an hour.** The machine is reset without warning and a reset loses
  everything not yet pushed. If you are running long, hand over what is complete and clean, and say what is
  left.
- "Stop and ask at decision points": nobody is available to ask. Where a design decision belongs to the
  developer, follow the design you were given (`PLAN.md` here, and any design your prompt names). If you must
  choose something it does not cover, choose the simplest option, record it as **Provisional**, and report it.
- "Don't run ahead": do exactly the step you were given.

## This machine

- **No QEMU, and you must not install one or any other emulator.** Never write that something "works in QEMU"
  or "passes" a QEMU test. You may say what a test is *expected* to show.
- **The machine is small and it is reset without warning: 3 processors, 2.5 GiB of memory, shared by every
  agent.** A reset loses everything that is not pushed. So: run one cargo or make command at a time, never in
  the background; set `export CARGO_BUILD_JOBS=2` in every shell command that builds; never copy the source
  tree; delete scratch files you make.
- What you can run: `make` (from the top: user programs, filesystem image, kernel), `cargo fmt --check` and
  `cargo clippy --release -- -D warnings` inside each package, host tests (`make test-host` once it exists;
  `cargo test` in `mkfs/` always). `cargo` in `kernel/` needs `fs/fs.img`: run `make` first.
- The host here is `aarch64-unknown-linux-gnu`. The developer's machine may be macOS or x86. Nothing you write
  may depend on the host being Linux or AArch64, or need a tool beyond stable Rust (`rust-toolchain.toml`),
  make, sed, a POSIX shell, and QEMU.
- **No new dependencies.** Every crate has zero dependencies and stays that way. No `alloc` in kernel or user.

## Quality bar for code

Read `docs/standards/rust.md`, `traceability.md` and `security.md`. In short:

- Match the surrounding code exactly: its comment density and voice (plain words for a reader learning how an
  operating system works), naming, atomics and indexes (ADR-0009, ADR-0010), `Relaxed` ordering, `NULL` =
  `usize::MAX` for an index that names nothing.
- A translation is **literal**: same structure, names and control flow as the C; change only what the language
  or the machine forces. Each translated item has a doc comment naming its origin (`/// V6: sys/ken/sig.c:core`).
  Code with no V6 original says "No V6 original." The comment at the top of each file lists which functions of
  the V6 file are translated, which are not, and which were dropped and why. Keep it true.
- PDP-11-only code is left out and each place says so (ADR-0003). Swapping is left out (ADR-0004).
- V6 flaws are kept and marked `// SECURITY(V6): ...` (ADR-0025), EXCEPT memory safety: anything memory-unsafe
  in Rust, or that lets a user program crash the kernel (an out-of-range index, an arithmetic overflow, an
  unchecked pointer or length), is made safe in the translation and recorded.
- `sleep` at a priority >= 0 returns `true` when a signal cuts it short (ADR-0028). The caller must give up and
  return; one that sleeps again spins for ever.
- `unsafe` minimal and at the edges, each block with a true `// SAFETY:` comment.
- Integer widths: exact V6 widths for anything with a fixed layout that crosses a boundary (the disk, structures
  system calls copy in and out); native widths for values that only live in memory. Record each widening.
- Never edit `sys/` or `source/` (read-only V6), `TENETS.md`, `README.md` or `CLAUDE.md`.

## Documents

- Written for people: read `DOCSTYLE.md` in this directory before writing any note, decision record or document.
- State only what you checked in the code or ran yourself. Today's date is 2026-12-08 (or later: use `date`).
- Old notes in `docs/notes/` are records and are not updated. Accepted decision records are not changed in
  substance.
- A kernel step edits code, adds its own note and decision record(s), marks its entry in `docs/roadmap.md`, and
  adds its test cases to `docs/test-plan.md` if that exists. It does NOT edit `docs/architecture.md`,
  `docs/requirements.md`, `docs/README.md`, `docs/adr/README.md` or the standards: it lists what they will need
  ("doc deltas") in its final message, and a final documentation pass applies them.
- Note numbers and ADR numbers come from your task prompt. Use exactly those.

## Your final message

It is read by the orchestrator, not a person. Make it a precise report: what is staged and where the commit
message is; what you ran and the result (quote failures verbatim); every deviation from the design; every
provisional choice; anything unfinished; the doc deltas. No padding.
