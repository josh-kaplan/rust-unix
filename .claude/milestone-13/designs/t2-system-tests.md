# T2: tests of the whole system, and the test plan

The design for step T2: a starting position written by the orchestrator. The implementer proves what can be
proved here (there is no QEMU on this machine) and reports where it departed from this.

## Why this step exists

The developer will run the tests on another machine, or another agent will. So the output of this step is
something a person picks up cold on a machine that has QEMU, runs with one command, and understands the result
of; and a document that tells them what is being verified, how, and what to do when something fails. Until now
each step of the project was tested by hand or with throw-away programs, and the checks were lost
(`docs/requirements.md` lists "the kernel has no automated tests" as a waiver).

## Three layers (all described in the test plan)

1. **Host tests** (`make test-host`, added by step T1): `cargo test` in `mkfs/` and the kernel's host tests. No
   emulator needed.
2. **Tests that run inside the system:** a test program on the root disk that makes system calls directly:
   error numbers, limits, two-process cases, things that cannot be done by typing shell commands.
3. **Scenarios driven from outside:** a runner on the build machine boots the system in QEMU, types at its
   console and checks what comes back. A scenario is a small text file that reads like a console session.

## Scenario transcripts

A plain text file per behaviour that a person can read and follow by hand at a real terminal, and that the
runner follows automatically. The format must be obvious on first reading. It needs:

- A title, the requirement IDs of `docs/requirements.md` it verifies, and free-text comment lines explaining
  what is being shown and why the expected output is what it is.
- Steps: type this line; expect this text (a literal substring by default; keep any pattern syntax minimal);
  expect this NOT to appear before the next prompt; send this control character (written readably: `^C`, `^D`,
  `^\`); a timeout per step with a generous default.
- The console echoes what is typed, lines end CR LF, and kernel and program output can interleave. Matching
  must be robust to that: match on the stream with CR removed; an "expect" consumes output up to the end of its
  match, so expectations are ordered; the echo of a typed command must not satisfy an expectation meant for the
  command's output (decide how, and say why). A later step replaces the terminal driver, so depend on as little
  of the echo and erase behaviour as possible.
- Every scenario starts from a fresh boot (the RAM disk makes every boot identical), waits for the shell's
  first prompt, runs, and ends. The runner then kills QEMU: there is no shutdown call.

## The runner

A host Rust program with zero dependencies (std only), like `mkfs`: its own cargo package at the top of the
repository (suggested directory `tests/`, with the scenarios in `tests/scenarios/`; add the row to
`docs/standards/directory-layout.md`).

- Starts the system as a child process with its console on pipes. Default command: the one in the Makefile's
  `run` target with stdin a pipe (consider `-monitor none`, `-no-reboot`; say in the README what behaviour of
  QEMU is relied on and that it could not be tried here). The command is overridable (`--system "cmd"` and/or an
  environment variable), which is also how the runner's own tests run it against a fake.
- A reader thread and a channel give reads with a timeout. No `timeout(1)`, nothing platform-specific: it must
  work on Linux and macOS, x86 and Arm.
- Sends input a line at a time and only after the previous expectation was met (a real serial line has no flow
  control, and the same scenarios must be usable against a real Pi later).
- Output: one line per scenario (`PASS name (1.2s)` / `FAIL name: step 4: expected "..." within 10s`), and for a
  failure the transcript of what was seen with control characters made visible. A summary line. Exit status 0
  only if everything passed. Options: one scenario or all; verbose (live console); a time multiplier for slow
  machines; `--list`.
- If QEMU is not installed, exits early, or prints nothing, say so plainly rather than reporting test failures.
- **Its own tests, which must pass here:** unit tests of the scenario parser and matcher, and end-to-end tests
  that run the runner against a fake system (a tiny program in the package that prints a banner and a `% `
  prompt, echoes input, answers a couple of commands, and can be told to hang or print garbage): a scenario that
  passes, one that fails on wrong output, one that times out, one where the system exits early.
- Makefile (add at the END of the file, with their own `.PHONY:` line; another step adds `test-host` and `lint`
  after `run:`): `make test-qemu` builds the image and runs every scenario; `make test` runs `test-host` then
  `test-qemu`. If `test-host` does not exist yet in your checkout, add a minimal one that runs `cargo test` in
  `mkfs/` and say so in your report. `make test` must fail clearly, not hang, when QEMU is missing.

## The on-target test program

One program in `user/src/bin/` (suggested name `utest`; a new file, two lines in `fs/proto`, the `//!` comment is
its manual page), in the spirit of xv6's `usertests`.

- Output: one line per check, `ok NAME` or `FAIL NAME: expected ..., got ...`, and a last line the runner looks
  for: `utest: N passed, M failed`. Exit status 0 only if none failed. With arguments, run only the named groups
  (so a person can re-run one, and each later step can add a group).
- Checks for the system as it is TODAY, grouped by subject, with expected error numbers taken from
  `kernel/src/user.rs`, not from memory. Read the "What was tested" sections of `docs/notes/008` to `026` for
  what was once checked by hand: files (open, creat, read, write, seek, close, dup; EBADF, ENOENT, EEXIST,
  EISDIR, ENOTDIR, EMFILE at the 15-descriptor limit); names (link, unlink, mknod, chdir, stat, fstat; link
  counts; a file removed while open stays readable); a file larger than the direct blocks, written and read back
  with every byte checked; pipes (data both ways across a fork with every byte checked, end of file when the
  writer closes, EPIPE, a full pipe, a waiting reader); processes (fork, exit status through wait, many
  children, ECHILD, exec of a missing file and of a non-ELF file, arguments through exec); signals (ignore, kill
  to a child, the status wait reports, SIGKILL cannot be ignored); bad pointers (EFAULT; V6 also sends SIGSYS
  for errors of 100 and above, so the check must ignore SIGSYS first: see note 025); W^X and the null page (in a
  child: a write to its own code faults, a call through a null pointer faults, and the parent sees the signal in
  the status); leaks, as far as user mode can observe them.
- It cleans up after itself and works when run twice in one boot.
- Add to `user/src/lib.rs` only what the checks need.

It cannot be run here. For each check, trace through the kernel code what the call returns, and where the
expectation is not obvious write the reasoning as a comment. The user crate must build and lint clean.

## The first scenarios

For today's system, each traced through the shell (`user/src/bin/sh.rs`; its manual-page comment says what the
shell can do) and the kernel so that the expected text is right: boot to a prompt (PLT-2, PLT-3); `utest` runs
to its summary with 0 failed (KRN-1, KRN-3, KRN-6, FS-2, SEC-1 ...); files and directories from the shell (FS-2,
USR-1); pipes and redirection (KRN-6); a shell script, `sh /etc/demo` and one typed in (USR-1); the editor
(USR-1); `man NAME` for every program in `/bin` (USR-2); a fault ends only the faulting program (KRN-2, SEC-4);
the interrupt key, and control-D (KRN-4); end of file at the shell's prompt; the device file (FS-3).

Some requirements cannot be tested this way (inspection, analysis, the real Pi): the test plan says which.

## The test plan: `docs/test-plan.md`

As important as the code. Read `DOCSTYLE.md` and write for the person it describes: someone who has never seen
the project and must verify the system. Contents:

1. What the plan is for, and the situation stated plainly: the suite was written on a machine without QEMU; the
   host tests have been run there; **the QEMU tests have never been run**, and their first run is also a test of
   the tests. Say what to do when a scenario fails: how to tell a wrong expectation from a real bug, and how to
   record either.
2. What you need (Rust; QEMU, and which package provides `qemu-system-aarch64` on macOS and Linux; make) and how
   to run everything: the one command, and each layer on its own. What success looks like, with example output.
3. The approach: the four verification methods of `docs/requirements.md`, the three layers and what each can
   and cannot show.
4. **The verification matrix:** every requirement by ID, how it is verified, and by which host tests, on-target
   check groups and scenarios; or, where it is not a test, the inspection or demonstration procedure written out
   step by step. Requirements with no verification yet are listed as gaps.
5. The test cases: each scenario and each on-target check group, with an ID, what it shows, the steps and the
   expected result in words. Later steps append theirs: make the form easy to extend.
6. Procedures a person does by hand: following the scenarios on a real Pi over the serial cable (the wiring is
   in `docs/notes/001-boot.md`); anything the runner cannot judge.
7. How to add a test: a scenario, an on-target check, a host test.
8. Recording a run: a short log format (date, machine, QEMU version, commit, result, failures and what was done)
   and a table of runs, holding for now only the host tests run on this machine.

## Other documents for this step

- Note `docs/notes/028-system-tests.md`.
- Decision record `docs/adr/0033-system-tests-by-scenario.md`, Provisional: the system is tested by scenario
  transcripts a person can follow, driven by a dependency-free runner, plus a test program that runs inside the
  system. Say what else was considered (shell scripts and `expect`, Python, a test crate) and why not.
- `docs/standards/directory-layout.md`: the new directory's row. `docs/build.md`: the new make targets.
  `docs/roadmap.md`: the "A way to test" entry.

## Commits (in this order; push after each)

1. `build: add a QEMU test runner and console scenarios` (the runner package and its tests, the scenarios, the
   Makefile targets, directory-layout, build.md, the decision record).
2. `user: add utest, a test program that runs inside the system` (the program, library additions, fs/proto, the
   scenario that runs it).
3. `docs: add the test plan` (docs/test-plan.md, note 028, the roadmap entry).
