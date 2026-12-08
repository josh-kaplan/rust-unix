# T1: tests of the kernel's logic that run on the build machine

The design for step T1: a starting position written by the orchestrator after reading the kernel. The
implementer proves it while building it: where the code will not allow it, do the nearest thing that works and
report the difference.

## Why this step exists

The second goal of the milestone is a test suite. This machine has no QEMU, so until now nothing written here
could be run at all. The kernel is a single `no_std` binary crate (ADR-0015 kept it so, and said "raise it again
if testing in QEMU becomes the bottleneck"). It now is. This step makes most of the kernel's logic runnable under
`cargo test` on the build machine, without splitting the crate, and writes the first tests: of code that already
exists and has been seen working in QEMU (the notes say so). Tests that pass against known-good code are what
proves the harness. Every later step then adds host tests for what it translates.

## Design

1. **One crate still.** `cargo test --target <host triple>` in `kernel/` builds the same sources as a host test
   binary. `main.rs` gets `#![cfg_attr(not(test), no_std)]` and `#![cfg_attr(not(test), no_main)]`.
   `kernel/.cargo/config.toml` makes the Pi the default target; `--target` overrides it, and the linker flag
   there is scoped to the Pi target. The host triple comes from `rustc -vV` (the Makefile already computes
   `HOST`).
2. **The hardware edge is swapped by whole module,** one line each in `main.rs`:
   `#[cfg_attr(test, path = "host/machine.rs")] mod machine;`, and likewise `uart` and `timer`. The stand-ins
   live in `kernel/src/host/` with the same public functions. Elsewhere `cfg(test)` appears in the fewest
   possible places, each with a comment saying why: in `main.rs` the `global_asm!` includes, `main` itself (its
   name clashes with the test harness) and the `#[panic_handler]`; `prf.rs:panic` (on the host a Rust `panic!`,
   so a test can expect a kernel panic); `mmu.rs` (`p2v`, `end()`, the MSR instructions in `sureg`); `user.rs`
   (`retu`, `fresh`). If moving a few lines of assembly into `machine.rs`, so that the swap of `machine` covers
   them, is smaller and clearer than a `cfg`, prefer that. **The Pi build keeps exactly its present behaviour.**
3. **Fake physical memory.** On the host `p2v(pa)` returns an address inside one large zeroed region owned by
   the stand-in (a smaller PHYSTOP under test is fine). Then all the page table code runs unchanged: `walk`,
   `mappage`, `newvm`, `mapvm`, `copyvm`, `freevm`, `uaddr`, `fubyte`, `subyte`, `copyin`, `copyout`. A "user
   pointer" in a test is a user virtual address in an address space built with those functions.
4. **No stack switching on the host.** `retu(i)` to the running process returns. `retu` to another process makes
   it current and unwinds with a marker payload (`std::panic::panic_any`); a helper catches it (`catch_unwind`)
   and reports "the kernel switched to process i". Kernel state is all atomics, so after the unwind it is
   exactly what other processes would see while the first is switched out. `idle()` calls a test-supplied hook
   ("an interrupt arrives": a typed character, a clock tick); with no hook it panics with a recognisable payload
   reported as "would wait for ever". `fresh` must not need the `forkret` symbol on the host.
5. **Fake console.** `uart::xmit` appends to a capture buffer that tests read and clear. Typing is done by
   calling the driver's own receive path; keep that helper thin, because the terminal driver is replaced later.
6. **One kernel, booted once.** A `std::sync::Once` fixture does what `main` does up to making process 1: free
   memory into `coremap`, process 0, `binit`, `iinit`, the root directory, then a process with a user address
   space to make system calls as. Tests take one global lock (so they run one at a time whatever
   `--test-threads` is; recover from a poisoned lock) and each leaves the kernel as it found it, like tests on a
   live system. The RAM disk is the real `fs/fs.img`, so tests can open `/etc/motd` and exec `/bin/echo`.
7. **Where tests live.** `kernel/src/tests/` (`#[cfg(test)] mod tests;`): `mod.rs` with the fixture and
   helpers, and one file per V6 file under test (`tests/alloc.rs`, `tests/bio.rs` ...).
8. **Helpers for later steps** (documented; later steps write most of their tests with them): build and install
   a user address space; put bytes or a NUL-terminated string at a user address and read them back; make a
   system call by its V6 number through the real table (`sysent`) with arguments, doing what `trap` does around
   the call, and return x0, x1 and the error; run a closure and report whether it returned, switched process,
   would wait for ever, or panicked the kernel (with the message); type on the console; read what was printed;
   run `clock` n times; make another process current to play two processes by hand.
9. **Makefile.** `make test-host`: `cargo test` in `mkfs/`, and the kernel's host tests (it builds `fs/fs.img`
   first). `make lint`: `cargo fmt --check` and `cargo clippy` over every package, test code included (clippy
   needs `--target $(HOST) --tests` to see the kernel's). Put these targets directly after the `run:` target and
   give them their own `.PHONY:` line there (another step adds targets at the end of the file).
10. **What cannot be tested this way,** said plainly in the note and the decision record: the assembly
    (`boot.s`, `vectors.s`, `machine.s`), the real UART and timer, the MMU actually translating, interrupt
    timing, two processes genuinely interleaving. Those are what the QEMU tests of step T2 are for.

## The first tests

Cover what exists now. Read the "What was tested" sections of `docs/notes/007` and `012` to `025` (checks once
made by hand or with throw-away programs) and turn those that fit into host tests. At least:

- `malloc.rs`: allocate, free, coalescing in all four neighbour cases, exhaustion.
- `mmu.rs`: an address space; `fubyte`/`subyte`/`fuword`/`suword`/`copyin`/`copyout` at good, unmapped,
  read-only and kernel addresses; `protect`; `copyvm` copies contents and permissions; `freevm` returns every
  page (count free pages before and after); nothing is ever both writable and executable.
- `prf.rs`: `printf` formats through the fake console; `panic` is a kernel panic.
- `bio.rs`: `bread` twice returns the cached block; `bwrite`/`bdwrite` reach the disk.
- `alloc.rs`: `alloc`/`free` round trip keeps the free count; `ialloc`/`ifree`; a block out of range.
- `iget.rs`: reference counts; `iput` of an unlinked file frees its blocks; `itrunc`.
- `nami.rs`: absolute, relative, `.` and `..`, a missing component, a file used as a directory, the
  14-character limit, the three modes (find, create, delete).
- `fio.rs`: `access` as the super-user and as an ordinary user (set `u_uid` directly) against owner, group and
  other bits; `ufalloc`/`falloc` limits (EMFILE, ENFILE).
- `rdwri.rs`/`subr.rs`: write then read back across block boundaries and into the indirect block (`bmap`);
  a read at and past the end.
- `sys2.rs`/`sys3.rs`/`sys4.rs` through the system call helper: open, creat, read, write, close, seek, dup,
  link, unlink, mknod, chdir, stat, fstat, with their error numbers, and EFAULT for a bad pointer.
- `pipe.rs`: write then read in one process; end of file when the writer is closed; EPIPE and SIGPIPE when the
  reader is closed; a read of an empty pipe with a writer still open "would wait for ever".
- `sys1.rs`: `exec` of a real program from the image (the entry point; the stack: argc, argv, strings; W^X of
  the loaded segments); `exec` of a non-executable, of a missing file, of a non-ELF file; `fork` makes a child
  slot with a copied address space; `exit` then `wait`.
- `sig.rs`/`slp.rs`: `psignal`, `issig` with default and ignore; `sleep` at a priority >= 0 returns true when a
  signal is pending (ADR-0028); `wakeup` makes sleepers runnable; `setpri`.
- `tty.rs` (the stand-in): a few behavioural tests only (a typed line is read back; erase; kill; control-D at an
  empty line is end of file; control-C signals). It is replaced by a later step.

Where a test reveals a real bug in existing code, do NOT fix the kernel in this step: write the test so that it
documents the present behaviour, mark it (`// BUG:`; `#[ignore = "reason"]` if it must fail), and report it.
`PLAN.md` lists suspected bugs; confirm or refute by test those a host test can reach, and report which.

Commit early and often (see your task prompt): first the harness with one trivial passing test, then the tests in
groups. A machine reset loses whatever is not pushed.

## Documents for this step

- Note `docs/notes/027-host-tests.md`.
- Decision record `docs/adr/0032-kernel-host-tests.md`, Provisional: "The kernel's logic is tested on the build
  machine, with stand-ins for the hardware". It builds on ADR-0015 (the crate is still one binary; that record
  is not superseded, but its consequence "checks written for a step are run and then thrown away" ends) and says
  what the scheme cannot test.
- `docs/roadmap.md`: the "A way to test" entry gets its first half.
- Do not write `docs/test-plan.md` (step T2 does); report what it must say about host tests.
