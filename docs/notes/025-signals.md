# 025: Signals

**Step:** control-C ends the program that is running. Signals, with the two system calls `signal` and `kill`. A
program that faults, or writes to a pipe nobody reads, is ended by a signal too. A program can ignore a signal;
it cannot yet supply a function for one.

**Files:** `kernel/src/sig.rs` (new: translated), `slp.rs`, `trap.rs`, `sys4.rs`, `sys1.rs`, `pipe.rs`,
`tty.rs`, `uart.rs`, `param.rs`, `user.rs`, `sysent.rs`; `user/src/lib.rs`, `user/src/bin/sh.rs`, `init.rs`,
`ed.rs`.

## The idea

**A signal is a small number sent to a process to say that something has happened that it was not waiting
for.** The user pressed the interrupt key (signal 2). The program used an address it does not have (11). The
reader of its pipe has gone (13). Another process wants it to stop (9).

For each signal a process has one of three arrangements: the signal **ends it** (the default), it is
**ignored**, or it **calls a function** in the program. This step has the first two.

**A signal does nothing to a process directly.** This is the idea the rest follows from, and Lions quotes it
from the source. Sending a signal stores its number in the target's entry in the process table, and that is
all. The process finds the number itself, the next time it is about to return from the kernel to user mode, and
then calls `exit` on itself.

Why so indirect? Because a process inside the kernel may be half way through anything: holding a locked inode,
with a directory half written. Nothing can safely end it there from outside. At the moment it is about to
return to user mode it holds nothing and is in the middle of nothing. So that is the one place signals are acted
on, and a process is only ever ended by its own code.

Three things follow.

1. **A sleeping process has to be woken to find its signal.** But not every sleeper. The second argument of
   `sleep` has been there since note 005 and this is what it is for. A process waiting for a disk block sleeps
   at a negative priority: what it waits for will happen soon, and it is holding locks, so it is left alone
   (state `SSLEEP`). A process waiting for the terminal, a pipe or a child sleeps at a priority of 0 or more: it
   may wait for ever, and it holds nothing, so a signal wakes it (state `SWAIT`).
2. **The system call that was asleep has not done its job, and now never will.** It is abandoned, and if the
   process survives the signal, because it ignores it, the call returns the error `EINTR`.
3. **A process that is only computing** is in user mode, not in the kernel. It finds the signal at the next
   interrupt, since an interrupt is also a trip into the kernel and back. The clock ticks 60 times a second.

**Which processes does control-C go to?** Every process whose *controlling terminal* is that terminal: the
first terminal a process opened, which its children inherit. So it goes to the shell as well as to the
program. The shell arranges to ignore it, and each child the shell forks sets it back to the default before it
becomes the program. What a process does about each signal is inherited over `fork`, and "ignore" survives
`exec`.

**The parent finds out.** The status `wait` returns has the signal's number in its low byte (note 011). The
shell prints "Memory fault" from that, not the kernel.

## How V6 did it

`sys/ken/sig.c` (Lions 3900 on) and a few lines in each of seven other files.

- **`p_sig`**, one byte in the process table: the signal waiting, or 0. There is room for one. **`psignal`**
  (Lions 3963) stores the number, replacing any already there unless that is `SIGKIL`, and if the process is in
  state `SWAIT` makes it runnable.
- **`u_signal[20]`** in the `u` area: for each signal 0 (end the process), an odd number (ignore), or the
  address of a function. Set by the system call `signal` (`sys4.c:ssig`, 3614). `SIGKIL` cannot be changed.
- **`issig`** (3991): is there a signal waiting that is not ignored? **`psig`** (4043): act on it. `trap` ends
  with `if(issig()) psig();` after every system call and fault, and `clock` does the same once a second for a
  process that was in user mode.
- **`sleep`** (`slp.c`, 2066) calls `issig` before and after sleeping when the priority is 0 or more. If there
  is a signal it does not return. It executes `aretu(u.u_qsav)`, a jump straight back into `trap1`
  (`trap.c`, 2841), which had saved its stack position with `savu(u.u_qsav)` before calling the system call's
  function. Every function between `trap1` and `sleep` is discarded without returning. `trap` then sees
  `u_intflg` still set and makes the error `EINTR`.
- **The terminal:** `tty.c:ttyinput` (8333), on the interrupt character (DEL) or the quit character
  (control-\\), calls `signal(tp, SIGINT)` or `SIGQIT`, which is `psignal` for every process whose `p_ttyp` is
  that terminal, and `flushtty` to discard what was typed. `kl.c:klopen` sets `p_ttyp` on a process's first
  open of a terminal.
- **`kill`** (`sys4.c`, 3630): `psignal` for the process with a given id, or with id 0 for every process on the
  caller's terminal. Only the super-user may signal another user's processes.
- **Faults:** `trap` turns each kind of fault in user mode into a signal to the current process. So does a
  system call that does not exist or was given a bad address (`SIGSYS`), and `writep` (`SIGPIPE`).
- **`exit`** begins by ignoring every signal. **`exec`** sets every signal that had a function back to 0.
  `newproc` copies the `u` area, `u_signal` included.
- For nine of the signals `psig` first writes the process's memory to a file called `core`, for a debugger.
- **A function:** `psig` pushes the program's `pc` and `ps` on its own stack and sets the `pc` to the
  function, so the function runs when the process returns to user mode, and returns to where the program was.

In the shell (`source/s1/sh.c`), a shell at a terminal ignores `INTR` and `QUIT`, and the child it forks for
each command sets them back to 0 before `exec`. `init.c` opens the terminal in the child it forks for each
terminal, never in `init` itself.

## How we do it

`signal`, `psignal`, `issig`, `ssig` and `kill` are literal. `psig` is the part of V6's that ends the process.
Of `sig.c`'s 259 lines of code, those four functions are 74; ours are 52. Not translated: functions, `core`,
`grow` (growing the stack: ours is a fixed size), and `stop`, `ptrace` and `procxmt` (tracing, for a debugger).

What differs:

- **`sleep` returns `true` instead of jumping** (developer's decision, 2026-12-06). When a signal is waiting,
  `sleep` sets `u_intflg` and returns `true`, and each caller gives up and returns, up to `trap`, which makes
  the error `EINTR`. There are five such callers, and each had nothing to undo:

  | Caller | Waiting for | On `true` |
  |---|---|---|
  | `tty.rs:ttread` | a line from the terminal | returns |
  | `pipe.rs:readp` | data in the pipe | returns (the pipe is already unlocked) |
  | `pipe.rs:writep` | room in the pipe | returns |
  | `pipe.rs:plock` | the pipe's lock | returns `true` in its turn, and `readp` or `writep` returns |
  | `sys1.rs:wait` | a child to end | returns |

  V6's jump needs no cooperation from the callers, which is its attraction. It also means that when you read
  `readp` you cannot see that it may stop for ever at the call to `sleep`. Ours is visible where it happens. Its
  cost: a new caller of `sleep` at a priority of 0 or more that ignores the result and sleeps again will spin
  for ever, because `sleep` returns `true` again at once.
- **`signal` takes only 0 and 1** (developer's decision). Any other value is `EINVAL`, marked `TEMPORARY`: V6 would
  take it as a function's address.
- **Faults are matched by meaning.** The PDP-11's kinds of fault are not AArch64's:

  | Exception class (`ESR_EL1` bits 31:26) | Meaning | Signal |
  |---|---|---|
  | `0x20`, `0x24` | An address that is not mapped, or not for that use | `SIGSEG` (11) |
  | `0x22`, `0x26` | The `pc` or the stack pointer is not aligned | `SIGBUS` (10) |
  | `0x3c` | A `brk` instruction | `SIGTRC` (5) |
  | Anything else | An instruction the processor would not carry out | `SIGINS` (4) |

- **No `core` file.** The kernel still prints its one line (`pid 7: fault, esr ... pc ... addr ...`), which V6
  does not, because until there is a `core` it is the only record of where a program went wrong. `TEMPORARY`.
  It is not printed for a signal the program ignores.
- **`SIGSYS` and the error number both.** V6 sends `SIGSYS` for an error of 100 or more and does not also
  return the error, so a program that ignores `SIGSYS` cannot tell that the call failed. Ours returns it too.
- **Signals are looked for after every trap from user mode,** including every interrupt. V6 does it for
  system calls and faults, and once a second from the clock.
- **The interrupt character is control-C.** V6's is DEL, which here erases a character (note 009). Quit is
  control-\\, as in V6.
- **One terminal:** `p_ttyp` holds `tty.rs:tp()`, the address of the input queue, where V6 has a pointer to
  the terminal's `struct tty`. Only its being non-zero and always the same matters.
- **`psignal` keeps a line of V6's that does nothing:** `if(rp->p_stat > PUSER) rp->p_stat = PUSER;`. A state
  is at most 6 and `PUSER` is 100. `p_pri` was surely meant. Kept, with a comment, as a literal translation.

Two `TEMPORARY` shortcuts are retired: a faulting program no longer "exits with status 9" (note 011), and a
writer to a pipe with no reader now gets `SIGPIPE` (note 023).

**What happens when you press control-C** while `cat` is waiting for a line:

1. The UART interrupts. `ttyinput` sees the character and calls `signal(tp(), SIGINT)`.
2. `signal` goes down the process table. `init` has no terminal. The shell and `cat` do: each gets
   `p_sig = 2`, and each is in state `SWAIT` (the shell in `wait`, `cat` in `ttread`), so each is made runnable.
3. The shell runs. In `sleep`, `issig` says no, because the shell ignores signal 2. `sleep` returns `false`,
   `wait` finds no child has ended, and sleeps again.
4. `cat` runs. In `sleep`, `issig` says 2. `sleep` returns `true`, `ttread` returns, and so on up to `trap`.
5. `trap` sets the error `EINTR`, and then, about to return to user mode, asks `issig` again and calls `psig`,
   which calls `exit` with 2 as the status. `cat` never sees the `EINTR`.
6. `exit` wakes the parent. The shell's `wait` returns the status, the shell sees the 2, prints a new line and
   the prompt.

**User programs.**

- `user/src/lib.rs`: `signal(sig, ignore)`, which returns whether it was ignored before, and `kill(pid, sig)`.
- **`init`** is restructured as V6's is. It used to open the terminal once, for itself and all its children.
  That made the terminal `init`'s controlling terminal, and control-C would have ended `init`. Now `init` opens
  nothing and each child opens the terminal before it becomes the shell.
- **`sh`:** a shell at the terminal ignores `SIGINT` and `SIGQIT`; one running a file does not, so control-C
  ends the script. Each child sets them back before `exec`. When a child was ended by a signal the shell prints
  what V6's does ("Quit", "Memory fault", "Bad system call", ...; nothing for `SIGINT` and `SIGPIPE`), and `$?`
  is 128 plus the number. When a child was ended by `SIGINT` the shell abandons the rest of what it was
  running, a `while` loop for instance, and prompts.
- **`ed`** ignores `SIGINT` and `SIGQIT`, so that a slip of the finger does not lose the text.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in `kernel/` and `user/`.

TESTS-TO-FILL

## Decisions and open questions

- **Developer's decisions (2026-12-06):** `sleep` returns rather than jumps; default and ignore only, with
  functions a later step.
- **Agent's choices, to confirm:**
  - Control-C as the interrupt character, not DEL.
  - A failed system call with an error of 100 or more sends `SIGSYS` *and* returns the error.
  - The kernel's fault message stays until there are `core` files.
  - The shell abandons the whole command when a child is ended by `SIGINT`. `ed` ignores the interrupt key;
    V6's catches it and prints `?`, which needs functions.
  - `sleep`'s result is a plain `bool`. Marking it `#[must_use]` would make the compiler catch a caller that
    forgets it, at the price of a `let _ =` at each of the nine sleeps at a negative priority.
- **To raise: a bad address given to a system call now ends the program.** `EFAULT` is error 106, and V6 sends
  `SIGSYS` for every error of 100 or more, so `read(fd, bad_pointer, n)` ends the caller with "Bad system
  call" unless it ignores `SIGSYS`. Until this step it just got the error. This is V6's behaviour and the
  translation is literal. Later systems return `EFAULT` and send nothing. To settle when POSIX comes into scope.
- **Not in this step:**
  - *Functions for signals.* V6 pushes the `pc` and `ps` on the user stack and the function returns with an
    ordinary `rts`. On AArch64 a function clobbers the registers the interrupted code was using (`x0` to `x18`,
    `x30`), so they must be saved too and restored by a new system call, as every later UNIX does with
    `sigreturn`. A design decision for the developer when it comes up.
  - *`core`*, tracing, and a stack that grows.
  - *A `kill` program, and `&`* to run a command without waiting. The system call is there. Without `&` there
    is nothing at the terminal to kill.
- **Security.**
  - Marked `SECURITY(V6)` in `sys4.rs:kill`: with process id 0, a caller with no terminal matches every other
    process without one, unused slots of the process table included, and a signal left in an unused slot is
    found by the next process to get it. Only `init` has no terminal now, and it never calls `kill`.
  - Everything still runs as the super-user, so any process may signal any other. The check is translated and
    tested; it will matter when there are users.
  - `SIGKIL` cannot be ignored, and `exit` ignores everything, so a process cannot be stopped from ending
    half way through ending.
- **This completes the "usable system" milestone** (CLAUDE.md, roadmap item 11). Candidates for what
  is next, for the developer to order: `chmod` and `chown`, with scripts run by name; `&` and `kill`; functions for
  signals; an SD card driver, so that what is written survives a restart; the `idiomatic:` pass and the
  measurement of Rust against C.
