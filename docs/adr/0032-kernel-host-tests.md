# ADR-0032: The kernel's logic is tested on the build machine, with stand-ins for the hardware

- **Status:** Provisional
- **Date:** 2026-12-08
- **Decided by:** Agent's choice, developer to confirm

## Context

Until now the kernel could only be tested by booting it. Each step was checked in QEMU, an emulator of the Pi,
with temporary code that was run once and thrown away, and the note for the step recorded what had been seen.
Nothing was left that could be run again, so nothing would notice if a later change broke an earlier step.

[ADR-0015](0015-kernel-single-binary-crate.md) is the reason. The kernel is one `no_std` program for the Pi, and
Rust's test harness runs ordinary programs on the machine that builds them. That record deferred the question and
said to raise it again "if testing in QEMU becomes the bottleneck". It has: milestone 13 is being built on a
machine with no QEMU, where the kernel cannot be run at all.

Most of the kernel does not need the Pi. V6's kernel is about 9,200 lines of C that work on tables in memory
(processes, inodes, buffers, open files). The machine is reached through a few routines that were assembly in V6
(`sys/conf/m40.s`) and are three small modules here: `machine.rs`, `uart.rs` and `timer.rs`. The options were:

1. **Split the kernel into a library and a thin program,** and test the library. This is what ADR-0015 deferred.
   It moves every file and draws a boundary through code that V6 wrote without one.
2. **Keep one crate, and build the same sources a second way:** as a test program for the build machine, with
   the three hardware modules replaced by stand-ins.
3. **Test only in the emulator,** with a test program that runs inside the system. This tests the real thing,
   and needs QEMU for every run.
4. **Move the pure functions out** to where they can be tested. Few are pure: almost everything in V6 reads or
   writes a global table.

## Decision

Option 2, with option 3 beside it for what option 2 cannot reach.

- `make test-host` runs `cargo test --target <this machine>` in `kernel/`. The kernel is still one binary crate.
- In that build, `machine`, `uart` and `timer` are the files of the same names in `kernel/src/host/`: the same
  functions, doing the nearest thing an ordinary program can. Physical memory is a block of the test program's
  memory. The console keeps what is printed and is given what a test "types". An interrupt arrives when a test
  says so. Elsewhere `cfg(test)` appears only where a line cannot be built for both, with a comment saying why.
- **The kernel built for the Pi must not change.** The step that introduced this compared the two images: they
  differ in four bytes, which are line numbers the compiler records for index checks in files that gained lines.
- The tests are in `kernel/src/tests/`, one file for each kernel file. A step that translates or changes kernel
  code adds tests for it there.
- There is one kernel in the test program, booted once by its own `main`. A test acts as process 1 and makes
  system calls through `trap`. Every test must leave the kernel as it found it, and this is checked after each.
- A test that finds a fault in the kernel records the present behaviour, is named `bug_...`, and is reported.
  The fault is fixed in its own commit, which changes the test.

## Consequences

- Checks are kept and run again. That consequence of ADR-0015 ("run and then thrown away") ends; the rest of it
  stands.
- **What these tests cannot test,** and tests that boot the system in QEMU or on the Pi are still needed for:
  - the assembly: `boot.s`, `vectors.s`, `machine.s`, and so the real entry to and exit from the kernel;
  - the real UART and timer, and the MMU enforcing the page tables (a test reads the tables in its place);
  - an interrupt arriving at a moment nobody chose, and two processes truly taking turns. The test program has
    one stack, so a switch to another process ends the code that was running: the test can carry on as the other
    process, but the first can never be resumed where it stopped;
  - the driver routines in `uart.rs` (`klopen` and the rest), which the stand-in has copies of. When the
    terminal driver is translated, its logic should live apart from the register accesses so that it is tested
    itself.
- Tests are built unoptimised, with overflow checks, and the Pi's kernel optimised, without. Arithmetic that
  wraps round silently on the Pi stops a test. That finds faults, and it is a difference to remember.
- `trap` and `main` are declared `extern "C-unwind"` so that a test can leave them by unwinding. On the Pi,
  where nothing unwinds, it is the same as `"C"`.
- All tests share one kernel. When one fails it may leave the kernel in a state that fails those after it: read
  the first failure first.
- Revisit if the stand-ins grow logic of their own, or if keeping the Pi build untouched starts to bend the code.

## See also

- [`docs/notes/027-host-tests.md`](../notes/027-host-tests.md): how the tests work and how to write one
- `kernel/src/host/`, `kernel/src/tests/mod.rs`
- [ADR-0015](0015-kernel-single-binary-crate.md), [ADR-0009](0009-kernel-tables-atomics-and-indexes.md)
