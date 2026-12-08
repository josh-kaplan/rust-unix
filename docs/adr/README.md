# Architecture decision records

An architecture decision record (ADR) is a short document that captures one decision: what the question was, what
was decided, and what follows from it. Together they answer "why is the system like this?" without anyone having to
remember.

Read [ADR-0001](0001-record-decisions.md) for why this project keeps them.

## The decisions

| ADR | Decision | Status | Date |
|---|---|---|---|
| [0001](0001-record-decisions.md) | Record decisions as ADRs | Accepted | 2026-12-07 |
| [0002](0002-port-by-translation.md) | Port V6 by translation: literal Rust first, idiomatic Rust second | Accepted | — |
| [0003](0003-drop-pdp11-specifics.md) | Drop what is specific to the PDP-11 | Accepted | — |
| [0004](0004-no-swapping.md) | No swapping | Accepted | — |
| [0005](0005-pl011-console.md) | The console is the PL011 UART | Accepted | — |
| [0006](0006-one-interrupt-level.md) | Interrupt priority is one bit | Accepted | — |
| [0007](0007-no-fp-simd-in-kernel.md) | The kernel does not use floating point or SIMD registers | Accepted | — |
| [0008](0008-static-u-areas.md) | One `u` area per process slot, not one at a fixed address | Accepted | — |
| [0009](0009-kernel-tables-atomics-and-indexes.md) | Kernel tables are statics of atomics, named by index | Provisional | — |
| [0010](0010-buffers-by-index.md) | Buffers are named by index, with the list heads in the same table | Accepted | 2026-12-06 |
| [0011](0011-kernel-high-half.md) | The kernel lives in the high half of the address space, user processes in the low half | Accepted | — |
| [0012](0012-temporary-shortcuts.md) | Temporary shortcuts are allowed, if the code says so | Accepted | — |
| [0013](0013-syscall-convention.md) | The system call convention is V6's, moved to AArch64 | Provisional | — |
| [0014](0014-hand-built-child-stack.md) | A new process's kernel stack is built by hand | Accepted | — |
| [0015](0015-kernel-single-binary-crate.md) | The kernel stays a single binary crate for now | Accepted | 2026-12-06 |
| [0016](0016-ram-disk-root.md) | The root filesystem is a V6-format image, built on the host and embedded as a RAM disk | Accepted | 2026-12-06 |
| [0017](0017-kernel-io-only-to-u-dent.md) | Kernel-space file I/O is limited to the directory entry | Provisional | — |
| [0018](0018-dev-console.md) | The console's device file is `/dev/console` | Provisional | — |
| [0019](0019-elf-executables.md) | Executable files are ELF | Accepted | 2026-12-06 |
| [0020](0020-user-programs-at-0x1000.md) | User programs are linked at `0x1000`, and page 0 is unmapped | Accepted | 2026-12-06 |
| [0021](0021-exec-builds-before-freeing.md) | `exec` builds the new image before freeing the old one | Accepted | 2026-12-06 |
| [0022](0022-v6-boot-chain.md) | The boot chain is V6's: the kernel holds no program but `icode` | Accepted | 2026-12-06 |
| [0023](0023-userspace-crate.md) | User programs are a separate `no_std` crate, one program to a file | Accepted | 2026-12-06 |
| [0024](0024-simplicity-over-literal-translation.md) | Simplicity of understanding usually beats literal translation | Accepted | — |
| [0025](0025-keep-v6-flaws-marked.md) | Literal translations keep V6's flaws, marked; memory safety is the exception | Accepted | — |
| [0026](0026-new-ed-in-rust.md) | The editor is a small new `ed`, written in Rust | Accepted | 2026-12-06 |
| [0027](0027-bourne-style-scripting.md) | Shell scripting is Bourne-style | Accepted | 2026-12-06 |
| [0028](0028-interrupted-sleep-returns.md) | A signal that interrupts a sleeping system call makes `sleep` return `true` | Accepted | 2026-12-06 |
| [0029](0029-signals-end-or-ignore.md) | A signal either ends the process or is ignored | Accepted | 2026-12-06 |
| [0030](0030-man-pages-from-doc-comments.md) | Manual pages are the comments at the top of the user programs | Accepted | 2026-12-07 |
| [0031](0031-weak-passwords-for-now.md) | Passwords need not be secure yet | Accepted | 2026-12-07 |

A dash for the date means it was not written down at the time. ADRs 0002 to 0031 were written on 2026-12-07 from
the decisions then recorded in `CLAUDE.md`.

**Status** is one of:

- **Accepted:** decided by the developer, or chosen by an agent and confirmed by the developer.
- **Provisional:** chosen by an agent and in force, but the developer has not confirmed it. Four are waiting:
  0009, 0013, 0017 and 0018, and the fork return convention in 0014.
- **Superseded by ADR-NNNN:** replaced. The file stays, so that the history can be read.

## When to write one

Write an ADR when a decision:

- settles a conflict between the [tenets](../../TENETS.md);
- chooses between real alternatives, in a way later work has to follow (a format, a layout, a convention, a
  mechanism left out);
- deliberately accepts a weakness.

A choice that affects only the step it was made in stays in that step's note, under "Decisions and open
questions". If later work turns out to depend on it, it becomes an ADR then.

**Design decisions belong to the developer.** An agent that reaches one lays out the options, recommends one and asks.
If it had to choose in order to finish a step, the ADR is *Provisional* and the agent says so when it hands the
step over.

## How to write one

1. Take the next number. Name the file `NNNN-a-few-words.md`.
2. Copy the template below. Keep it to a page.
3. Add a row to the table above.
4. If it replaces an earlier ADR, change that one's status to "Superseded by ADR-NNNN" and change nothing else in
   it.
5. If it changes what the system is, update [architecture.md](../architecture.md) in the same step. If it changes
   a rule the code follows, update the standard in [standards/](../standards/).

## Template

```markdown
# ADR-NNNN: The decision, as a statement

- **Status:** Accepted | Provisional | Superseded by ADR-NNNN
- **Date:** YYYY-MM-DD
- **Decided by:** Developer | Agent's choice, developer to confirm

## Context

The question, and why it came up. What V6 does. What makes the choice hard: which tenets pull which way.

## Decision

What we do, stated plainly enough to follow.

## Consequences

What this makes easier, what it costs, what it rules out, and what would make us revisit it.

## See also

- The note for the step, the code, related ADRs.
```
