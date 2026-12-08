# 010: A minimal shell — the first interactive system

**Step:** the machine boots to a prompt, and a user-mode program reads commands and answers them.

**Files:** `user/src/main.rs`, `kernel/src/sys4.rs` (new), `sysent.rs`, `main.rs`.

## The idea

A shell is an ordinary user program. It has no special powers: it reads a line from its standard input, decides
what the line means, and uses system calls to make it happen. That it is "the interface to the operating system" is
only a matter of being the first program started on a terminal.

What a real shell mostly does is run *other* programs, and in UNIX that takes exactly three system calls:

```
pid = fork();            make a copy of myself
if (pid == 0)
    exec("ls", args);    in the copy: become the program "ls"
else
    wait();              in the original: sleep until the copy finishes
```

Everything else in a shell (pipes, redirection, background jobs) is done by rearranging file descriptors between
the `fork` and the `exec`. That is the design V6 introduced, and it is unchanged today.

## How V6 did it

- **`/etc/init`** (`source/s1/init.c`) is process 1. It opens the terminals and, for each, forks a child that execs
  `getty` → `login` → the shell. It then loops in `wait`, restarting a terminal's chain whenever its shell exits.
- **`sh`** (`source/s2/sh.c`), the Thompson shell, about 800 lines. Its main loop prints `% `, reads and parses a
  line, and for each command does `fork`, `exec`, `wait` as above. It has only a handful of built-ins (`chdir`,
  `shift`, `login`, `newgrp`, `wait`, `:`), for things that have to happen in the shell's own process. Even `echo`
  and `if` are separate programs.

## What we have

None of `fork`, `exec`, `wait`, `exit`, or a filesystem. So the one user program is init and shell together, and
every command is built in. That is the reverse of V6's design, and it is temporary by nature: each built-in exists
only until the system calls arrive that let it be a program of its own.

`user/src/main.rs`:

- `sys::<N>(a0, a1, a2)` is the one place that traps to the kernel: `svc #N`, then turn the carry flag into a
  `Result`. `read`, `write` and `time` are one line each on top of it. This is the whole "C library" so far.
- `main` loops: print `% `, `read` a line from descriptor 0, split off the first word, and act on it.

| Command | Does | System calls |
|---|---|---|
| `help` | lists the commands | `write` |
| `echo <text>` | prints its argument | `write` |
| `time` | prints seconds since boot | `time`, `write` |
| anything else | `name: not found` | `write` |

Control-D on an empty line would make V6's shell exit; ours prints a newline and carries on, because there is no
`exit` and nothing to return to.

The program still has no writable globals (note 008), which costs nothing here: the line buffer is on the stack.

### One new system call: `time`

`sys4.rs:gtime` is a translation of `sys/ken/sys4.c:gtime`, system call 13. V6 returns the 32-bit time in two
registers, `r0` and `r1`; ours fits in `x0`. Nothing sets the date yet, so it counts seconds since boot.

### Also in this step

The kernel-only demonstration process is gone from `main.rs`, along with its code. It had shown that sleeping,
waking and preemption work; a prompt that gets written over every four seconds is not worth keeping it for.
`slp.rs:kproc` remains, because process 1 is still made with it.

## What you can see happening

Typing `time` and pressing Enter exercises nearly everything built so far:

1. Each keypress raises the UART interrupt (note 009). The CPU is in the `wfi` inside `swtch`'s idle loop, on
   the shell's kernel stack, because the shell is asleep in `read` and no other process is runnable.
2. `ttyinput` queues and echoes each character. On Enter it calls `wakeup`, which marks the shell runnable.
3. The idle loop in `swtch` finds it, and `swtch` returns into `sleep`, into `ttread`, which copies the line to the
   shell's buffer with `subyte`.
4. The trap frame is restored and `eret` returns to user mode (note 008). The shell parses the line.
5. `svc #13` traps back in; `trap` looks up entry 13 of `sysent`, calls `gtime`, and returns the value in `x0`.
6. Several `svc #4` calls print the answer, each byte fetched from the shell's memory with `fubyte`.
7. The shell calls `read` again and goes back to sleep.

## What was tested

In QEMU with scripted keystrokes: `help`, `echo` with extra spaces, an empty line, `time` (twice; the value
advanced), an unknown command, a line corrected with backspace, a line abandoned with control-U, two lines typed
ahead, and control-D on an empty and a non-empty line. All gave the expected output.

`make run` gives an interactive prompt on the terminal; quit QEMU with Ctrl-C. **Not tested:** real hardware. The
developer has not yet typed at it by hand; the tests fed input through a pipe.

## Decisions and open questions

- **Developer decisions used here:** a minimal Rust shell in `user/`; temporary shortcuts allowed.
- **New commit tag:** `user:` for work in `user/`, added to the table in `CLAUDE.md`.
- **Next (roadmap 9):** `newproc`, `exit` and `wait`. With those, and before any filesystem, the shell could fork
  and run a built-in in a child process, which is most of the way to V6's real structure. `exec` has to wait for
  somewhere to load programs from.
