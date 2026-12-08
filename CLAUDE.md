# os-unix-v6: CLAUDE.md

Guidance for agents working in this repository. Read it before you change anything here.

This file holds **instructions**: how to work here. Facts about the system (what it is, what it must do, why it is
built the way it is, what comes next) are in `docs/`, written for people, and this file tells you which to read.
Do not add status or decisions to this file.

## What this project is

A learning project with two goals, both equally important:

1. **Build a small kernel, eventually POSIX-compatible, in Rust, running on a Raspberry Pi 3 B+.**
2. **Help the user learn OS internals while it happens.** 

The route there: start from the UNIX Sixth Edition (V6, 1975) kernel, get it running on modern hardware, translate it to
Rust literally, then refactor that Rust into idiomatic Rust. We expect Rust's higher-level constructs to make the kernel
*smaller* than the C it came from, and we want to measure whether they do.

## Tenets

@TENETS.md

## The documentation, and when to read it

`docs/` is the project's systems engineering record. **Its first audience is people**, so write there for a reader
who has not seen the code or your conversation. `docs/README.md` is the map, and says which document to update
when.

| Before you | Read |
|---|---|
| Start any step | `docs/roadmap.md`: where the project is and what is next. The developer sets the order |
| Change a part of the system | Its section in `docs/architecture.md`, and the decision records that section links to |
| Make or propose a design choice | `docs/adr/README.md`: the index of decisions already made |
| Build something the developer asked for | `docs/requirements.md`: is it a requirement yet, and how will it be verified |
| Work on something an earlier step built | That step's note in `docs/notes/` |

Some documents load by themselves when you touch a matching file (`.claude/rules/`):

| When you work with | You are given |
|---|---|
| Rust or assembly in `kernel/`, `user/`, `mkfs/` | The Rust, traceability and security standards (`docs/standards/`) |
| Anything in `kernel/`, `mkfs/`, or the V6 source in `sys/` and `source/` | `docs/v6-source.md` and `docs/target-hardware.md` |
| Anything in `docs/` | The rules for writing documentation |

If you are about to write Rust and have not seen those standards, read them first.

## Working agreement: learning in steps

- **Roles.** Agents write the code. The developer (the person you are working with) reads, reviews, discusses and
  sometimes edits. Write for that reader: code and PRs should be easy to review and learn from.
- **Small, explainable steps.** Each change should teach one idea: one subsystem, one mechanism, or one hardware
  interface. Prefer a series of small PRs to one large one.
- **Explain the *why*.** In PR descriptions and in your replies, say what OS concept the change shows, how V6 did it on
  the PDP-11, and how and why we do it differently on AArch64. Cite V6 by file and function (for example
  `sys/ken/slp.c:swtch`), and by Lions line number when you know it. Take extra care explaining storage and device
  drivers.
- **Write a note for each step.** Add `docs/notes/NNN-topic.md` (numbered in order, for example
  `003-exception-vectors.md`) explaining the concept, pointing at the V6 code and Lions' commentary, saying what was
  tested, and recording any decisions made.
- **Stop and ask at decision points.** Design choices (memory layout, process model, filesystem format, what to drop
  from V6) belong to the developer. Lay out the options and give a recommendation; don't decide alone. Check
  `docs/adr/README.md` first: the question may already be settled. Do not reopen a settled decision without a
  reason.
- **Record decisions as ADRs.** A decision that later work must follow, or that settles a conflict between tenets,
  gets a record in `docs/adr/`. If you had to choose something yourself to finish a step, record it as
  *Provisional* and say so when you hand the step over.
- **Leave the documents true.** A step is not finished until the documents that describe what it changed are up to
  date. The table in `docs/README.md` says which.
- **Say what you tested.** State plainly what you built and ran, and what still needs a run in QEMU or on the Pi.
  Never claim a change works in QEMU or on the Pi unless you saw it run there. QEMU may be missing where you are
  running; the developer's machine has it. Only the developer can test on hardware.
- **Don't run ahead.** Finish the current step, and get it committed (see *Commits and pushing*: the developer says
  when), before you start the next one, even when the next one is
  obvious.

## Commits and pushing

**This repository is public.**

- **Never push,** not even to a branch, and never open a pull request.
- **Do not commit until the developer asks for that commit.** Leave a finished step as changes in the working tree and
  say so. Being asked for one commit is not permission for the next.
- Commits, when asked for, are local only.

Where this file says "PR", read "the description of the step you give the developer".

## Commit messages

@docs/standards/commit-messages.md

## Directory layout

@docs/standards/directory-layout.md

## Porting strategy: replace the C one file at a time

We keep a bootable kernel at every step:

1. Write the boot and platform layer (entry point, UART, exception vectors, timer, MMU) in Rust and AArch64 assembly.
   This replaces V6's PDP-11 assembly in `sys/conf/`.
2. Copy V6 C files into `kernel/c/`, change them only as much as needed to compile for AArch64 with a modern compiler,
   and link them into the Rust kernel through FFI.
3. Replace the C one file at a time: a `translate:` commit swaps a C file for its literal Rust translation, and a
   later `idiomatic:` commit cleans it up. (The tags are defined in the commit message standard, above.)

The old C should go quickly. Treat `kernel/c/` as a bridge, not a product: don't polish, restyle or extend
the C, and translate a file instead of making large changes to it. If a C file needs heavy surgery just to compile, ask
whether to translate it straight to Rust instead.

So far every V6 file has been translated straight to Rust, without passing through `kernel/c/`, which does not exist.
The bridge remains available for a file where it is easier. The decision is recorded in
`docs/adr/0002-port-by-translation.md`.

## Build and run

@docs/build.md
