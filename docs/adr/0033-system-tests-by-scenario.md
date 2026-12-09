# ADR-0033: The whole system is tested by scenarios a person can follow, and a test program inside it

- **Status:** Provisional
- **Date:** 2026-12-09
- **Decided by:** Agent's choice, developer to confirm

## Context

[ADR-0032](0032-kernel-host-tests.md) gave the kernel tests that run on the build machine, and listed what they
cannot reach: the assembly, the real entry to and exit from the kernel, the MMU enforcing the page tables,
interrupts arriving when nobody chose, and every user program. Those can only be tested on the running system.
Until now that was done by hand: each step booted the system in QEMU (an emulator of the Raspberry Pi), typed at
the shell, and wrote down what was seen. Nothing could be run again.

V6 has nothing to translate here. Its authors tested it by using it.

Two things shape the choice. The tests will first be run by someone who did not write them, on another machine:
milestone 13 is built on a machine with no QEMU. So a failure must be understandable by a person who can see
only the test and the console. And the same checks should serve on a real Pi, where there may be nothing to
drive them but a person at a terminal. The system's only interface is its serial console, so every option is a
way of typing at it and reading what comes back. The options were:

1. **A shell script with `expect`,** the usual tool for driving a terminal. It adds Tcl and `expect` to what the
   project needs (today: Rust, make, sed, a POSIX shell and QEMU), and a test written in Tcl is a program to be
   read, not a procedure to be followed.
2. **A Python script** (with `pexpect`, or plain pipes), a common choice. It adds an interpreter, and usually
   a package, that the project otherwise has no use for, and its tests are code too.
3. **A Rust test framework,** a crate that runs QEMU from `cargo test`. The project has no dependencies, and
   every one needs the developer's agreement ([the Rust standard](../standards/rust.md)). A framework would
   also still need something to run: the scenarios, or test code inside the kernel, which is the next option.
4. **QEMU's own facilities:** semihosting or a debug-exit device, so that test code built into the kernel
   reports to the emulator. This puts test code in the kernel, tests an interface that a real Pi does not have,
   and cannot test the console, which is the part a person uses.
5. **Scenario files followed by a small program of our own.** Each test is a text file that says what to type
   and what to expect. A host program in Rust with no dependencies, like `mkfs`, follows the files against QEMU.
6. **A test program inside the system,** as `usertests` is in xv6 (the teaching system modelled on V6). It makes
   system calls directly and prints a line for each check. It can test what cannot be typed at a shell (error
   numbers, limits, two processes racing), but something still has to start it and read the result.

## Decision

Options 5 and 6 together.

- A **scenario** is a text file in `tests/scenarios/`: a title, the requirements it verifies, and steps that
  read as instructions (`type:`, `expect:`, `absent:`, `key:`). A person can follow one at a real terminal.
  [tests/README.md](../../tests/README.md) defines the format. It has no patterns, no variables and no
  branching: a test that needs logic belongs inside the system.
- The **runner** is a cargo package in `tests/`, in standard Rust with no dependencies. For each scenario it
  starts the system (QEMU by default, any command by option), waits for the shell's prompt, follows the steps,
  and ends the system. `make test-qemu` runs every scenario; `make test` runs the host tests first.
- The runner depends on as little of the terminal as it can: text is matched as it would look on the screen,
  and the echo of a typed line is recognised only by the typed text coming back and the line ending.
- The **test program inside the system** is added by a later step. A scenario will run it and expect its
  summary line.
- The runner has tests of its own, which need no QEMU: they run it against a stand-in for the system. They are
  part of `make test-host`.

## Consequences

- A check made once can be made again, by anyone with QEMU, with one command, and a failure shows what the
  system printed.
- The scenarios double as the procedure for testing on a real Pi by hand.
- The project owns about 2,200 lines of Rust that an existing tool would have made unnecessary: half is the
  runner, and half its own tests and the stand-in. It is the price of adding nothing to what must be installed.
- **What this cannot test.** Only what reaches the console is seen: a fault that prints nothing and breaks
  nothing visible passes. Timing is not controlled: a scenario cannot place an interrupt or order two processes.
  Text is matched exactly, so a harmless change of wording fails a scenario, and an expectation that is too
  short can be met by accident. QEMU is not the Pi: it emulates the 3 B, with its own UART and timer.
- **Not yet run.** The runner and its two example scenarios were written on a machine without QEMU. The
  runner's own tests pass there. The command that starts QEMU, the options added to it, and the scenarios have
  never been run against the system: [tests/README.md](../../tests/README.md) lists what is untried.
- Revisit if scenarios start to need patterns or logic, which would mean the format is doing a programming
  language's job, or if the developer would sooner accept a dependency than own the runner.

## See also

- [tests/README.md](../../tests/README.md): the format, how to run it, what the output means
- `tests/src/`, `tests/scenarios/`
- [ADR-0032](0032-kernel-host-tests.md), the tests that need no emulator
