# tests: testing the whole system at its console

This directory tests the system the way a person uses it: by typing at its console and reading what it prints.
It holds two things.

- **Scenarios** (`scenarios/*.txt`): short text files, each a small console session. "Type this line. Expect to
  see this text." A person can follow one by hand at a terminal.
- **The runner** (`src/`): a program for the build machine that follows the scenarios for you. For each one it
  starts the system in QEMU (an emulator of the Raspberry Pi), waits for the shell's prompt, types what the
  scenario says, checks what comes back, and ends QEMU.

This is one of three layers of tests. The others are the tests that run on the build machine with no emulator
(`make test-host`, [ADR-0032](../docs/adr/0032-kernel-host-tests.md)) and a test program that runs inside the
system, which a later step adds. Why the system is tested this way is in
[ADR-0033](../docs/adr/0033-system-tests-by-scenario.md).

**Status.** The runner was written on a machine that has no QEMU. Its own tests pass there, against a stand-in
for the system. **Nothing here has been run against QEMU or a Raspberry Pi yet.** The section
[What has not been tried](#what-has-not-been-tried) lists what that leaves open. The two scenarios present are
examples that depend on almost nothing; the scenarios that cover the system are still to be written.

## Running the scenarios

You need QEMU (`qemu-system-aarch64` on your `PATH`) and whatever [docs/build.md](../docs/build.md) lists for
building.

| To | Run | Where |
|---|---|---|
| Build the system and run every scenario | `make test-qemu` | top of the repository |
| Run every scenario (the system is already built) | `cargo run --release` | `tests/` |
| Run one or more scenarios | `cargo run --release -- boot echo` | `tests/` |
| Watch the console while they run | `cargo run --release -- --verbose boot` | `tests/` |
| List the scenarios and what each verifies | `cargo run --release -- --list` | `tests/` |
| Allow more time on a slow machine | `cargo run --release -- --time-scale 5` | `tests/` |
| Run the runner's own tests (no QEMU needed) | `cargo test` | `tests/` |

A scenario's name is its file name without `.txt`. `--time-scale N` multiplies every time limit by `N`; setting
the environment variable `TEST_TIME_SCALE` does the same, and also works with make:
`TEST_TIME_SCALE=5 make test-qemu`.

## What the output means

One line for each scenario, then a summary:

```
PASS boot (1.3s)
FAIL echo: step 5 (line 22): expected "hello" within 10s
  What the system printed, as far as the scenario had read:
  | Initializing kernel ...
  | mem = 1013400
  | 
  | os-unix-v6: the commands are in /bin, and "man ls" describes ls
  | % echo hello
  What it printed after that, where the scenario was looking:
  | hullo
  | % 
2 scenarios: 1 passed, 1 failed
```

(The output above is made up to show the form.) A failure names the step, the line of the scenario file it is on,
what was expected and how long the runner waited. Then it shows what the system printed, divided at the point
the scenario had read to: the answer to "what did it print instead?" is in the second part. Control characters
are shown as they are typed (`^C`, `^H` for backspace, `^[` for escape) and other bytes that are not text as
`\xff`. Only the last 40 lines of each part are shown; `--verbose` shows everything as it happens.

The runner's exit status is 0 if every scenario passed, 1 if any failed, and 2 if the tests could not be run at
all. The last case is reported as `ERROR`, not `FAIL`, because nothing was tested: QEMU is not installed, the
kernel image has not been built, the system exited or printed nothing before its first prompt, or a scenario
file has a mistake in it (all the files are checked before anything runs).

If the system prints something but never reaches its first prompt, that scenario fails and the rest are not
run. Every scenario starts the same way, so they would all fail the same way, a minute at a time.

## The scenario format

A scenario is a text file in `scenarios/`. Each line is a word, a colon and a value. Blank lines mean nothing,
and a line that starts with `#` is a comment. Here is a whole scenario:

```
# The shell runs a program and comes back.          <- comments say what is being shown, and why
                                                       the expected output is what it is
title: echo prints its arguments                    <- one line saying what the scenario shows
verifies: KRN-1                                     <- the requirements it verifies, by their IDs
                                                       in docs/requirements.md, separated by commas
expect: "% "                                        <- wait for the shell's prompt
type: echo hello                                    <- type the line and press Enter
absent: not found                                   <- this text must not appear before...
expect: hello                                       <- ...this text does
expect: "% "                                        <- and then the prompt again
```

(The arrows are not part of the file.) The words are:

| Line | What the runner does | What you do, following by hand |
|---|---|---|
| `title: text` | Nothing. It is printed by `--list`. Required, once, before the steps | |
| `verifies: ID, ID` | Nothing. It ties the scenario to `docs/requirements.md`. Required, once | |
| `type: text` | Types the text and Enter, and waits for the system to echo the line | Type the line and press Enter |
| `expect: text` | Waits until the text appears in the output, anywhere in a line | Check that it appears |
| `absent: text` | Fails if the text appears in the output that the next `expect` reads through | Check that it does not appear before the next expected text |
| `key: ^C` | Sends one control character | Hold Control and press the key |
| `timeout: 30` | Gives the next `expect` 30 seconds, in place of the usual 10 | Be patient |
| `type-no-echo: text` | Types the text and Enter, and does not wait for an echo | Type a line the system does not show, such as a password |

**Text is matched exactly,** as a run of characters anywhere in the output: `expect: hello` is met by
`hello, world`. There are no patterns or wildcards. To allow for a part that varies, expect the parts that do
not: `mem =`, not `mem = 1013400`. Take care that a short text cannot be met by accident: `0 failed` is also the
end of `10 failed`.

**Spaces at the ends of a value are dropped,** unless the value is in double quotes, which are removed:
`expect: "% "` expects a percent sign and a space, the shell's prompt. Nothing else is special inside a value.

**Expectations are met in order.** The runner reads through the output from the first thing the system printed.
An `expect` that is met moves it to the end of the text it found, so the next `expect` can only be met by
something printed after that. Output that arrives in between is skipped over; `absent` is how to say that some
of it must not be there.

**The echo of a typed line is not output.** The terminal shows what is typed, so after `type: echo hello` the
screen has `hello` on it before the program has printed anything, and a careless `expect: hello` would be met
by a system that never ran the program. So the runner treats the line a command was typed on as not being
output. After typing, it waits until it has seen the typed text come back, and then the end of that line; the
steps that follow look only at what is printed after it. It looks for the echo only in what arrived after it
typed, so the same words earlier on the screen do not confuse it. This asks two things of the system's terminal
driver, and no more: that it shows ordinary characters as they are typed, and starts a new line when Enter is
pressed. How it ends a line, and what it does for erase and other control characters, do not matter, which is
as well, because that driver is due to be replaced by a translation of V6's.

A consequence: everything printed before a `type` step is behind the runner once that step is done. Expect
what you need from a command before typing the next.

**Enter is sent as a carriage return,** the character the Enter key sends from every terminal. The system's
terminal code turns it into the line feed that ends a line (`kernel/src/tty.rs:ttyinput`). A line feed would be
accepted too, today, but no keyboard sends one, and the scenarios should exercise what a person's typing does.

**Carriage returns in the output are ignored.** The system ends each line with a line feed and then a carriage
return (`kernel/src/prf.rs:putchar`); the runner removes every carriage return before matching.

**Wait before you type.** The runner types a line as soon as the step before it is done. A serial line has no
way to say "not yet", so a scenario should expect the prompt (or whatever shows that the system is ready for
input) before each `type`, as a person would wait for it. `key` sends its character at once and waits for
nothing, so the same holds for the step after a `key`.

**Control keys** are written with a caret: `^C` is the interrupt key, `^D` ends the input, `^\` is the quit
key, `^U` erases the line and `^H` is backspace. `^?` is the DEL key.

**Time limits.** The system has 60 seconds to reach its first prompt, and each step has 10, unless a `timeout`
line gives the next `expect` its own. The limits are generous on purpose: a pass never waits for a limit, so
they cost time only when something fails. A typed line may be 200 characters at most, because the terminal
holds only 256 characters that nobody has read yet.

**Every scenario gets a newly started system,** and the root disk is in memory and built into the kernel, so
every start is the same: a scenario never sees what another left behind. Before the first step, the runner
waits until the shell's first prompt has been printed. It does not read past it, so a scenario can expect what
is printed during the start, as `scenarios/boot.txt` does.

## Testing something other than QEMU

`--system "command"`, or the environment variable `TEST_SYSTEM`, replaces the command that starts the system.
The command can be any program whose standard input is the console's keyboard and whose standard output is its
screen. It is split at its spaces, with no quoting; anything more elaborate belongs in a script that the command
names. The runner starts the command afresh for every scenario and kills it at the end.

The default is the command `make run` uses, with two options added so that it can be driven through pipes:

```
qemu-system-aarch64 -M raspi3b -kernel kernel/kernel8.img -display none -serial stdio -monitor none -no-reboot
```

`-monitor none` keeps QEMU's own command prompt away from the pipes. `-no-reboot` makes QEMU exit if the system
resets the machine, so that the runner reports it instead of carrying on against a restarted system.

**On a real Pi** there is nothing to start: follow the scenario by hand at a terminal program on the serial
cable (the wiring is in [docs/notes/001-boot.md](../docs/notes/001-boot.md)), resetting the Pi before each
scenario. The right-hand column of the table above says what to do for each line. The runner could drive a Pi
through a program that copies between its standard input and output and the serial port, but none is provided
and none has been tried.

## How the runner is tested

`cargo test` in this directory (also part of `make test-host`) needs no QEMU. It runs unit tests of the
scenario reader and of the matching rules above, and then runs the runner itself against `src/bin/fake.rs`, a
small program that prints a banner and a prompt and answers a few commands the way the system's console would.
The fake can also be told to print nothing, to exit, or to hang, so the tests cover what the runner reports
when things go wrong. Those tests use the scenarios in `selftest/scenarios/`, which are about the runner and
say nothing about the system.

| File | What it is |
|---|---|
| `src/scenario.rs` | Reads a scenario file |
| `src/console.rs` | Keeps what the system printed, and finds text in it: ordering, and the echo rule |
| `src/run.rs` | Follows a scenario a step at a time, with the time limits |
| `src/system.rs` | Runs the system as a child process, with a thread reading its output |
| `src/main.rs` | The options, and the report |
| `src/bin/fake.rs` | The stand-in for the system |
| `selftest/` | The tests that run the runner against the fake, and their scenarios |

## What has not been tried

The machine this was written on has no QEMU, so everything below is reasoned from QEMU's documentation and the
system's source, and the first run against QEMU is also a test of these tests.

- **The default command.** The options `-monitor none` and `-no-reboot` have not been tried with this machine
  type. The first is meant only to keep QEMU from wanting a terminal; if either is refused, `--system` can give
  the command without it.
- **QEMU's handling of the pipes.** The runner relies on QEMU passing every byte written to its standard input
  to the serial port unchanged, the control characters included (so that `key: ^C` reaches the system and does
  not end QEMU), on its writing serial output to its standard output without holding any back, and on its
  feeding a whole typed line to the emulated serial port no faster than the kernel takes it.
- **The two scenarios.** `boot` and `echo` were written by reading the code that prints each line. They have
  never been run against the system.
- **The time limits.** They were chosen, not measured.
- **macOS and x86.** The runner uses only Rust's standard library and has no code particular to one system, but
  it has been built and tested only on Linux on Arm.
- **A real Pi.**

When a scenario fails on its first run, look at the transcript before the kernel: the mistake may be in the
scenario, or in an assumption listed here.
