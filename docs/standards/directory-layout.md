# Standard: directory layout

Where things live, and the rules for each place. Add a row when you add a directory.

| Path | What it is | Rules |
|---|---|---|
| `sys/`, `source/` | Upstream V6 source, imported unchanged from [lsahn-gh/unix-v6](https://github.com/lsahn-gh/unix-v6): `sys/` is the kernel, `source/` the programs and libraries | **Read-only reference.** Never edit it. It keeps the original C to hand. |
| `kernel/` | The Rust kernel crate | Holds all new kernel code. One file per V6 file where there is one (`slp.rs` for `slp.c`). |
| `kernel/c/` | Copies of V6 C files, changed only enough to build for AArch64. Does not exist: nothing has needed it | Temporary if it is ever created. Delete each file when its Rust translation lands. |
| `user/` | User programs: a separate `no_std` Rust crate. `src/lib.rs` is what every program shares (entry point, arguments, system call stubs, printing). Each file in `src/bin/` is one program, built as an ELF file that goes on the disk unchanged | A new program is a new file in `src/bin/` and two lines in `fs/proto`: the program, and its manual page. **The `//!` comment at the top of the file is the manual page** ([ADR-0030](../adr/0030-man-pages-from-doc-comments.md)): say what the program does and how to use it first, then where it came from, then how it works. Keep the library small: it is the project's libc. |
| `mkfs/` | A host program (ordinary `std` Rust) that builds the root filesystem image; a translation of V6's `source/s2/mkfs.c` | Has host tests: run `cargo test` there. |
| `tests/` | The tests of the whole system, made by typing at its console: the scenarios (`scenarios/*.txt`, each a short console session that a person can follow by hand), and the runner, a host program (ordinary `std` Rust) that follows them against the system in QEMU. `src/bin/fake.rs` and `selftest/` are the runner's tests of itself. [tests/README.md](../../tests/README.md) describes the format | A new test of the system's behaviour is a new file in `scenarios/`, with a title and the requirements it verifies. Has host tests, which need no QEMU: run `cargo test` there. No dependencies. |
| `fs/` | What goes on the root filesystem: `proto` lists the files, the rest are their contents. `mkfs` turns it into `fs/fs.img` | Add files by adding a line to `proto`. |
| `Makefile` | Builds everything and runs it in QEMU. See [build.md](../build.md) | |
| `rust-toolchain.toml` | The Rust toolchain for all the crates | |
| `README.md` | The project's front page | Agents change it only when asked. |
| `TENETS.md` | The three principles the system is built by | Agents propose changes; they do not make them unasked. |
| `CLAUDE.md`, `.claude/rules/` | Instructions for AI agents: how to work here, and which documents to read. The rules files load a standard when an agent touches a matching file | Instructions only. Facts about the system belong in `docs/`. |
| `docs/` | The system's documentation, written for people. [docs/README.md](../README.md) is the map | Keep it current: a step that changes the system changes the documents that describe it. |
| `docs/adr/` | Architecture decision records: one decision to a file | Never rewrite a decision that has been accepted. Supersede it with a new one. |
| `docs/standards/` | The rules the code and the history follow, this file among them | |
| `docs/notes/` | One learning note for each step of the build, numbered in order | A record of that step as it was. Not updated afterwards. |

If the Rust kernel outgrows V6, it may move to its own top-level directory later. That is the developer's call.
