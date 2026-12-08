# System requirements

**Status: draft.** Written on 2026-12-07 from what had already been said about what the system is for: the README,
the [tenets](../TENETS.md), the decisions in [adr/](adr/README.md), and the milestones in [roadmap.md](roadmap.md).
It has not yet been reviewed as a whole. Nothing here is new; it is what was already agreed, stated so that it can
be checked.

This document says **what the system must do and how we will know it does**. How it does it is in
[architecture.md](architecture.md). The order of the work is in [roadmap.md](roadmap.md).

## 1. Goals

The reasons the project exists. Every requirement below serves at least one of them.

| ID | Goal |
|---|---|
| G-1 | **Understanding.** The developer learns how an operating system kernel works by building one, and understands every part of the result. A change the developer does not understand is a failed change, even if it works. |
| G-2 | **A real system.** A small UNIX-like operating system, written in Rust, runs on real hardware: a Raspberry Pi 3 B+. |
| G-3 | **From V6.** The system is derived from UNIX Sixth Edition by translation, and the project finds out whether Rust makes the kernel smaller than the C it came from. |
| G-4 | **Working with agents.** The project explores how to divide the work between a person and AI agents: the agents write most of the code, and the person keeps a system-level understanding. |
| G-5 | **POSIX, eventually.** The kernel becomes POSIX-compatible in time. V6 is POSIX's ancestor, not POSIX, so this is a later goal and no requirement below depends on it yet. |

## 2. Who it is for

- **The developer:** the person building the system with the agents. Learner, reviewer, and operator: runs it in
  QEMU and on the Pi.
- **AI agents:** write the code and the notes, under the working agreement in `CLAUDE.md`.
- **Readers of the repository:** people who want to see how a V6-derived kernel in Rust is put together. The code
  and these documents are written to be read by them.

## 3. Requirements

Each requirement has an identifier, a statement of what the system shall do, where it came from, how it is
verified, and whether it is met.

**Verification** is by one of four methods:

- **Test:** a scripted run with a known expected result, in QEMU or on the host.
- **Demonstration:** operating the system and watching it do the thing, in QEMU or on the Pi.
- **Inspection:** reading the code or the documents.
- **Analysis:** reasoning or measurement from the code.

**Status** is as of 2026-12-07. "Met in QEMU" means it has been seen working in the emulator and not yet on the Pi.

### 3.1 Platform

| ID | The system shall | From | Verified by | Status |
|---|---|---|---|---|
| PLT-1 | run on a Raspberry Pi 3 B+, in AArch64 mode, loaded by the Pi's firmware as `kernel8.img` | G-2 | Demonstration on the Pi | **Not met.** Never run on hardware |
| PLT-2 | run under `qemu-system-aarch64 -M raspi3b` from the same image, so that it can be developed without the hardware | G-2 | Test: `make run` | Met |
| PLT-3 | use the serial port (the PL011 UART) as its terminal | [ADR-0005](adr/0005-pl011-console.md) | Demonstration | Met in QEMU |
| PLT-4 | use one processor core and park the others | Simplicity | Inspection of `boot.s` | Met |
| PLT-5 | be built and started with one command each, using only Rust, QEMU, make and sed | G-1 | Demonstration: `make`, `make run` | Met |

### 3.2 Kernel

| ID | The system shall | From | Verified by | Status |
|---|---|---|---|---|
| KRN-1 | run several processes, each created by `fork`, turned into a program by `exec`, ended by `exit` and collected by `wait` | G-2, roadmap 9 and 10 | Test | Met in QEMU (notes 011, 018) |
| KRN-2 | give each process its own address space, so that a program's fault ends that program and nothing else | Security | Test: the `crash` program | Met in QEMU |
| KRN-3 | offer V6's system calls, with V6's numbers and meanings | G-3 | Inspection of `sysent.rs` | **Partly met.** 23 calls. Missing include `chmod`, `chown`, `setuid`, `getuid`, `break`, `mount`, `stty` |
| KRN-4 | let the interrupt key end the running program and return to the shell | Roadmap 11 | Demonstration | Met in QEMU (note 025) |
| KRN-5 | let a program handle a signal with a function of its own | V6 | Test | **Not met.** Deferred by [ADR-0029](adr/0029-signals-end-or-ignore.md) |
| KRN-6 | connect programs with pipes | Roadmap 11 | Test | Met in QEMU (note 023) |

### 3.3 Files and storage

| ID | The system shall | From | Verified by | Status |
|---|---|---|---|---|
| FS-1 | keep files in V6's on-disk filesystem format | G-3, [ADR-0016](adr/0016-ram-disk-root.md) | Test: `cargo test` in `mkfs/`; the kernel reads what `mkfs` writes | Met |
| FS-2 | let files and directories be created, read, written, renamed, linked and removed | Roadmap 10 and 11 | Test | Met in QEMU (notes 017, 020, 021) |
| FS-3 | present devices as files | V6 | Inspection: `/dev/console` | Met |
| FS-4 | **keep what is written across a restart** | Requested 2026-12-07 | Demonstration: write a file, restart, read it | **Not met.** The disk is in memory. Needs the SD card driver |
| FS-5 | leave the filesystem consistent, or repairable, after a crash or loss of power | Follows from FS-4 | Analysis, then test | **Not met.** Does not arise until FS-4 |

### 3.4 Using the system

| ID | The system shall | From | Verified by | Status |
|---|---|---|---|---|
| USR-1 | provide a shell from which files and directories can be added, edited and deleted, and simple scripts run | Roadmap 11 | Demonstration | Met in QEMU (notes 019 to 025) |
| USR-2 | have a manual page for every user program, readable from the shell | Requested 2026-12-07 | Test: `man NAME` for each program in `/bin` | Met in QEMU (note 026) |
| USR-3 | support more than one user: each logs in by name, and is the owner of what they create | Requested 2026-12-07 | Demonstration | **Not met.** Every process runs as the super-user and there is no `login` |
| USR-4 | give each user a home directory | Requested 2026-12-07 | Demonstration | **Not met** |
| USR-5 | provide a way to add a user from within the system | Requested 2026-12-07 | Demonstration | **Not met** |
| USR-6 | enforce file permissions between users, and let an owner change them | V6 | Test | **Partly met.** The checks are translated (`fio.rs:access`) but nothing has run as anyone but the super-user. No `chmod` or `chown` |

### 3.5 Security

| ID | The system shall | From | Verified by | Status |
|---|---|---|---|---|
| SEC-1 | check every pointer and length a user program passes to the kernel before using it | [security.md](standards/security.md) | Test, for each call as it is added | In force. Tested call by call (see the notes) |
| SEC-2 | never map memory both writable and executable, in the kernel or in a user program | [security.md](standards/security.md) | Inspection of `mmu.rs`; test: `exec` refuses such a file | Met in QEMU (notes 006, 018) |
| SEC-3 | keep the kernel's memory out of reach of user programs | [security.md](standards/security.md) | Inspection; test | Met in QEMU |
| SEC-4 | fault on use of a null pointer in a user program | [ADR-0020](adr/0020-user-programs-at-0x1000.md) | Inspection of `user/link.ld` | Met (note 018) |
| SEC-5 | carry no known V6 security flaw that is not marked in the code (`SECURITY(V6)`) and described in a note | [ADR-0025](adr/0025-keep-v6-flaws-marked.md) | Inspection | In force. Eight markers are open |
| SEC-6 | hold no secrets, keys or credentials in the repository | [security.md](standards/security.md) | Inspection | Met |

### 3.6 Traceability and learning

| ID | The project shall | From | Verified by | Status |
|---|---|---|---|---|
| TRC-1 | name, on every translated item, the V6 file and function it came from | [traceability.md](standards/traceability.md) | Inspection | In force |
| TRC-2 | commit a literal translation before any idiomatic rewrite of it, and never both in one commit | Tenet 2 | Inspection of the history | In force. No idiomatic rewrite has been made yet |
| TRC-3 | explain each step in a note: the concept, what V6 did, what we do and why, what was tested | G-1 | Inspection of `docs/notes/` | Met: 26 notes |
| TRC-4 | measure, for each subsystem, lines of C against literal Rust against idiomatic Rust | G-3 | Analysis | **Partly met.** C against literal Rust is in the notes. There is no idiomatic Rust to measure yet, and no summary |
| TRC-5 | record every decision that shapes the system, with its reason | [ADR-0001](adr/0001-record-decisions.md) | Inspection of `docs/adr/` | Met |

### 3.7 Implementation constraints

| ID | The system shall | From | Verified by | Status |
|---|---|---|---|---|
| IMP-1 | be written in Rust, with assembly only where Rust cannot do the job | G-3, [rust.md](standards/rust.md) | Inspection | Met |
| IMP-2 | depend on no third-party code without the developer's agreement | [rust.md](standards/rust.md) | Inspection of the `Cargo.lock` files | Met: no dependencies |
| IMP-3 | confine `unsafe` to hardware access, assembly glue and the MMU, with a reason given at each use | [rust.md](standards/rust.md) | Inspection | In force |
| IMP-4 | use no floating point or SIMD registers in the kernel | [ADR-0007](adr/0007-no-fp-simd-in-kernel.md) | Inspection: the build target | Met |

## 4. Waivers

Places where the project has chosen, for now, not to meet a tenet or a requirement. Each has a decision record and a
condition for ending it.

| Waiver | Against | Why | Ends when | Record |
|---|---|---|---|---|
| Passwords may be stored and checked weakly | Tenet 3, security | The whole mechanism is to be understood before it is hardened | Authentication is hardened | [ADR-0031](adr/0031-weak-passwords-for-now.md) |
| Known V6 flaws stay in translated code until fixed one at a time | Tenet 3, security | A translation that silently differs from its source cannot be read against it | Each is fixed in its own change | [ADR-0025](adr/0025-keep-v6-flaws-marked.md) |
| The kernel has no automated tests | [rust.md](standards/rust.md), "Checks" | The kernel is one binary crate; splitting it is deferred | Testing in QEMU becomes the bottleneck | [ADR-0015](adr/0015-kernel-single-binary-crate.md) |

## 5. Explicitly not required

So that nobody builds them by accident:

- **Swapping.** [ADR-0004](adr/0004-no-swapping.md).
- **V6's PDP-11 device drivers** (RK05, TU10, DH11 and the rest), and anything else that exists only because of the
  PDP-11. [ADR-0003](adr/0003-drop-pdp11-specifics.md).
- **Running V6 binaries.** Executables are ELF. [ADR-0019](adr/0019-elf-executables.md).
- **More than one core,** networking, graphics, USB. None has been asked for.

## 6. Keeping this current

- When something is asked for that the system does not do, it becomes a requirement here before it is built.
- When a step meets a requirement, change its status here and name the note.
- When a requirement is dropped or deliberately not met, say so here and record the decision as an ADR.
