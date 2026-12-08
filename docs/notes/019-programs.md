# 019: Programs — `init`, `sh`, and the first commands in `/bin`

**Step:** the commands are separate programs. `init` and the shell are two programs where there was one, and
`echo`, `cat`, `ls`, `rm`, `cp`, `sync` and `crash` are files in `/bin` that the shell finds and runs. Nothing in
the kernel changed: this step is what `exec` (note 018) was for.

**Files:** `user/src/bin/*.rs`, `user/src/lib.rs`, `fs/proto`.

## The idea

Until now a "command" was a branch of a `match` inside the shell. Now the shell knows no commands at all. It
splits a line into words, and the first word names a file. Adding a command to the system means putting a file
in `/bin`: no change to the shell, no change to the kernel. That is the whole of the UNIX idea of a command.

The chain from power-on to a prompt is three programs, each started by the one before:

```
kernel: icode        four instructions:  exec("/etc/init")
/etc/init            opens the console as descriptors 0, 1, 2
                     loop:  fork; child: exec("/bin/sh");  parent: wait
/bin/sh              loop:  read a line;  fork; child: exec(command);  parent: wait
```

Descriptors 0, 1 and 2 are opened once, by `init`, and reach every program by inheritance: `fork` copies them and
`exec` keeps them (note 017). No program after `init` opens the terminal.

## How V6 did it

- **`source/s1/init.c`** reads `/etc/ttys`, and for each terminal forks a child that opens it, and execs
  `/etc/getty`, which leads to `login` and then the user's shell. When a child ends, `init` starts another on
  that terminal. Because orphaned processes are handed to process 1, `init`'s `wait` also collects those.
- **`source/s2/sh.c`** parses the line into a tree (pipes, `;`, `&`, parentheses, redirection), and for a
  simple command calls `texec`, which tries `exec` on the name as given, then with `/bin/` in front, then
  `/usr/bin/`. Very few things are built into the shell: `chdir`, because a child changing its own directory
  would be no use to the shell, and a handful like it.
- **The commands** are small C or assembly programs in `source/s1` and `source/s2`. `echo.c` is ten lines.

## How we do it

Each program is one file in `user/src/bin/`, with a `main` that takes its arguments and returns its exit code.
`cargo` builds each into an ELF file, and a line in `fs/proto` puts it on the disk.

| Program | Lines | Notes |
|---|---|---|
| `init` | 56 | One terminal, no login: opens `/dev/console`, runs `/bin/sh`, and runs it again when it ends |
| `sh` | 119 | Words, `> file`, and V6's search: the name as given, then in `/bin`. Control-D ends it |
| `echo` | 21 | |
| `cat` | 53 | Several files, or the standard input |
| `ls` | 50 | Several directories, or `.`. Names only: there is no `stat` |
| `rm` | 22 | Several files |
| `cp` | 52 | The copy does not get the original's permissions (no `stat`), so a copied program cannot be run |
| `sync` | 14 | |
| `crash` | 15 | Not V6. Writes to kernel memory, to show the kernel ends the program and nothing else |

These are new programs that do what the V6 ones do, not translations of them: V6's `ls` is 461 lines, most of it
formatting `stat` results, and its shell is 898. `help`, `time` and `pid`, which were demonstrations for earlier
steps, are gone; `ls /bin` lists the commands.

The files are small: `echo` is 816 bytes on the disk, `sh` 8,808, and all nine together about 39 KiB of the
1 MiB disk.

**The library** (`user/src/lib.rs`) gains `error`, which prints `prog: name: error N`, and loses `trim`.

Things to try: `ls /bin`; `cat > /tmp/note` (type, then control-D); `cp /tmp/note /tmp/copy`;
`ls /tmp > /tmp/list`; `sh`, which starts a shell inside the shell, and control-D to leave it; control-D again,
which ends the outer shell, and `init` starts a new one.

## What was tested

In QEMU, with scripted keyboard input, on the committed build. `cargo fmt --check` and `cargo clippy --release`
are clean in `user/`.

- Every program: `ls /bin`; `echo` with several words and runs of spaces; `cat` of two files; `echo > file`;
  `cp`; `ls > file`; `rm` of several files, one missing (the others are removed, the missing one reported);
  `sync`; `crash` (the kernel reports the fault, the shell prints `terminated` and carries on); a command by
  full path, `/bin/echo`.
- `cat > /tmp/c` with typed lines and control-D, then `cat /tmp/c`.
- A shell inside the shell, ended with control-D; then the outer shell ended with control-D, and `init` started
  a new one that works.
- Errors: an unknown command (`not found`); a file that is not executable (`error 13`); a directory
  (`error 8`); `cp` with no arguments and with a missing source; `cat` and `ls` with a missing name among good
  ones; redirection into a directory that does not exist; 31 arguments accepted and 32 refused; empty lines.
- **With `/bin/sh` left off the image:** `init` prints `init: cannot run /bin/sh: error 2` and tries again, for
  ever, as fast as it can. The kernel stays up.
- **With `/etc/init` left off the image:** the kernel prints its two boot lines and nothing more. Process 1 is
  in `icode`'s loop.

**Not tested:** real hardware. A very long session: the 500-`exec` loop of note 018 is the evidence that
commands do not leak memory.

## Decisions and open questions

- **Agent's choice: the set of programs.** You asked for `echo`, `cat`, `ls`, `rm` "and anything else that makes
  sense". Added `sh` and `init` as separate programs (V6's arrangement), `cp` and `sync` (each a few lines over
  system calls that exist), and `crash`. Left out anything needing a system call that does not exist yet.
- **Agent's choice: `init` retries without pausing when the shell cannot be started.** A flood of the same
  message is ugly, but there is no `sleep` call yet, and stopping would leave a system with no way in. V6's
  `init` behaves the same way.
- **What the programs are waiting for.** Each gap here is a system call:
  - `stat` and `fstat`: `ls -l`, `rm` refusing directories, `cp` keeping permissions.
  - `chdir`: the first command that has to be built into the shell, and the reason why is worth a note.
  - `dup` and `pipe`: `init` opening the console once, and `cat file | ...`. Pipes are where the shell gets
    interesting.
  - `mknod` and `link`: `mkdir` and `ln`, which in V6 are programs built on those two calls.
  - `sbreak`: programs that need more memory than they started with.
  - `kill` and signals: control-C.
- **Next:** your call. The list above is roughly in the order I would take it. The other direction is downward:
  a real terminal driver in place of `tty.rs`, or the SD card driver, which is what makes files outlast a
  reboot.
