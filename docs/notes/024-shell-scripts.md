# 024: Shell scripts

**Step:** the shell becomes a small programming language: variables, quoting, `;`, `if`, `while`, and
`` `command` ``; and it can take its commands from a file, `sh file`. Two programs that scripts need, `test` and
`expr`. All of it is user code: the kernel did not change.

**Files:** `user/src/bin/sh.rs` (rewritten), `user/src/bin/test.rs`, `user/src/bin/expr.rs` (new), `fs/demo`
(new: the file `/etc/demo`), `fs/proto`.

## The idea

**A script is a file of the lines you would have typed.** The shell reads commands from file descriptor 0.
`sh file` opens the file and reads commands from that instead, and nothing else differs. That is the whole
mechanism, and it worked the moment the shell could read a line from a descriptor (`sh < file`, note 023).

**The shell's language has one data type and one idea of truth, and both come from the kernel.**

- *Text.* A command is a list of words, which `exec` hands to a program as its arguments. A variable holds a
  piece of text and `$name` pastes it into a word. The shell cannot add. It does not know what a number is.
- *Exit status.* Every program ends with `exit(status)`, and the parent gets the status from `wait` (note 011).
  By convention 0 means "it worked". `if` and `while` run a command and look at its status, and that is all
  they do. There are no comparisons in the language.

So the comparisons are programs. `test 3 -lt 5` is a program, `/bin/test`, that exits with 0 if 3 is less than
5. `if test $i -lt 5` is not special syntax: the shell runs a command and looks at how it ended. Any command
will do after `if`.

Arithmetic is a program too, `expr`, and this is where the last piece comes in. `` `command` `` runs the command
with its output going into a pipe, reads the pipe, and pastes what came out into the word. So counting is

```
i=`expr $i + 1`
```

which forks a process and runs a program to add 1. It is slow, and it shows how far "everything is a program"
can be taken with only `fork`, `exec`, `wait`, `pipe` and a little text substitution.

`/etc/demo` is a script that uses all of this. Run it with `sh /etc/demo 3`.

## How V6 did it

V6's shell (`source/s2/sh.c`, by Ken Thompson) has **none of this except `$1`**. It runs commands, pipes and
redirections, and can read them from a file with arguments. Control flow was done with programs, in a way worth
knowing because it is so strange:

- **`if`** (`source/s1/if.c`) is a program: `if -r file command...` tests the condition and, if true, `exec`s
  the rest of its arguments as a command.
- **`goto`** (`source/s1/goto.c`) is also a program. `goto label` reads *the shell's own input file*, which it
  has inherited as descriptor 0, looking for the line `: label`, and leaves the file positioned just after it.
  The file position is shared between parent and child (note 017), so when `goto` exits, the shell's next read
  continues from there. A loop is a `goto` backwards. This is the reason V6's shell reads its input one byte
  at a time, and ours does too (note 022).
- **`:`** is a command that does nothing, so that labels are harmless, and **`exit`** (`source/s1/exit.c`)
  seeks the input to its end.

The Bourne shell of the Seventh Edition (1979) replaced this with what every shell since has had: variables,
`if`/`then`/`fi`, `while`/`do`/`done`, `` `command` ``, and the programs `test` and `expr`. The developer chose
that language for this system, so this step traces to V7, not V6.

## How we do it

**The shell reads text and runs it as it goes. It never builds a tree.** The usual way to write an interpreter
is in two stages: parse the text into a data structure, then walk the structure. That needs memory allocation,
which our programs do not have. Instead:

- The shell reads lines into a buffer, `text`, until they make one whole command. That is one line, unless the
  line starts an `if` or a `while`, when it is everything up to the matching `fi` or `done`.
- Three functions read the text, each calling the next: `list` (commands up to a closing word such as `then`),
  `command` (an `if`, a `while` or a pipeline) and `pipeline`. Each takes a flag, `run`.
- With `run` true they do what they read. With `run` false they read over it and do nothing.

Everything follows from that flag:

| What | How |
|---|---|
| `if` | Run the condition. Read the `then` part with `run` true if the status was 0, false if not. The `else` part the other way round. |
| `while` | Remember the position in the text. Run the condition; read the body with `run` accordingly; if it ran, *move back to the remembered position* and do it again. |
| "Is this a whole command yet?" | Read all of the text with `run` false. If the text runs out in the middle of something, ask for another line (the prompt becomes `> `) and try again. |

A loop body is therefore read again from the text every time round. That is slow, and invisible next to the
cost of the `fork` and `exec` for each command in it.

**Words.** `token` finds where a word ends, taking quotes into account. `expand` then produces what the program
will get: quotes removed, `$name` replaced. The results go into one 512-byte array per pipeline.

**`` `command` ``** forks. The child is a copy of the shell, variables and all, already holding the text. It
points its output at a pipe, runs that piece of the text with the same `list` function, and exits. The parent
reads the pipe to the end. A "subshell" costs nothing to implement because `fork` copies everything.

**Variables** are a table of 24 names and values inside the shell. Nothing passes them to the programs it runs:
the kernel's `exec` takes arguments and nothing else. (The *environment*, a second list of strings that `exec`
passes along and every program inherits, was added in V7 for this purpose.) A script gets its inputs as `$1` to
`$9`.

**`test` and `expr`** are small: one pattern match over the arguments each.

**Limits:** a command of 2,048 bytes (so a whole `while` loop must fit in that); 32 words and 512 bytes in a
pipeline; 24 variables with names of 16 bytes and values of 64; `if` and `while` nested 16 deep, because each
level is a function calling itself and the stack is 16 KiB. Going over any of them is an error message, not a
crash.

**Left out of the Bourne shell:** `for`, `case`, functions, `&`, `&&` and `||`, file name patterns (`*`),
redirecting a whole `if` or `while`, `read`, `export`. One real difference in what is there: `$x` is always
one word, where Bourne's shell splits the value at spaces. Ours is the simpler rule and avoids a famous class
of bugs.

Measured: `sh.rs` is 853 lines, about 600 of code. V6's `sh.c` is 898 lines for a shell with no language.

## What was tested

In QEMU, with scripted keyboard input, on the committed build. `cargo fmt --check` and `cargo clippy --release`
are clean in `user/` and `kernel/`.

- **`/etc/demo`** with and without an argument; and a script written with `ed`: comments, `$#` and `$1` to
  `$9` (an argument with a space in it stays one word), a `while` inside a `while` with an `if`/`else`
  inside that, `>>` in the loop, `wc < file`, a pipeline, a `cat` that reads the terminal while the script is
  the shell's input, and `exit 3` giving status 3 to the shell that ran it.
- **Variables and quoting:** `$x`, `"$x  there"`, `'$x'`, `\$x`, an unset variable, `$` alone, `a$x-b`, `$0`,
  `$#`, `$?`; `"a;b|c>d"` as one word; a quoted string continued on the next line; `\` at the end of a line.
- **`;`**, comments, empty lines, `;` alone.
- **`if`:** true and false, with and without `else`, on one line and over four, nested eight deep; a command
  that does not exist as the condition; the status afterwards.
- **`while`:** counting to 3; a condition false at the start; 200 times round with `` `expr` `` (400 processes
  and 200 pipes, so nothing is being left open or unwaited).
- **`` `command` ``:** in an argument, in an assignment, inside `"..."`, not inside `'...'`, with a pipeline
  inside, with a command that does not exist, with output of several lines.
- **Status:** `test` true and false, a missing command, a program killed by a fault (137, and `terminated`),
  the last command of a pipeline, `cd` to nowhere.
- **Errors, each a message and a shell still working:** `fi` or `then` alone; `echo a | | wc`, `| wc`,
  `ls |`, `echo a >`, `echo a > > b`; 17 nested `if`s; a 2,107-byte `if`; 32 words; words adding up to more
  than 512 bytes; a 25th variable; a 70-byte value; a script with a syntax error (stops, status 2); a script
  that does not exist; control-D in the middle of an `if` or a quoted string.
- **Everything from note 023 again:** pipes and redirections with and without spaces, `> file` alone to
  empty a file, `sh < file`, `echo echo piped | sh`.

**Not tested:** real hardware. There are no host tests, though the reading functions of this shell are pure
logic of the kind `CLAUDE.md` wants tested with `cargo test`. `user/` is built only for the Pi. Worth raising
with the kernel's same question.

**Seen:**

- *A typed line of more than 256 characters jams the terminal.* `tty.rs` drops characters when its queue is
  full, including the newline that would end the line. Backspace or control-U gets out of it. V6 empties the
  queue instead. It is the `TEMPORARY` terminal driver, not the shell. Fixed in the commit after this
  one (`fix:`), by doing what V6 does.
- *A loop that never ends cannot be stopped.* `while test a = a; do echo; done` runs until the power goes.
  That is the next step: signals.

## Decisions and open questions

- **Developer's decision (2026-12-06):** Bourne-style scripting (variables, `if`, `while`, `test`, `sh file`) over
  V6's `if` and `goto` programs.
- **Agent's additions to that list, to confirm:** `` `command` `` and `expr`. Without them a `while` loop has
  nothing to count with, and they are how the Bourne shell did it. `;`, quoting, comments, `$?`, `$#` and
  `exit`. And `/etc/demo`, an example on the disk.
- **Agent's choices:** a variable is always one word; the limits above; `test`'s operators (`=`, `!=`, the six
  number comparisons, `-f`, `-d`, `-e`, `-n`, `-z`, `!`); `expr` does one operation.
- **Not possible yet: running a script by its name.** V6's shell does it: when `exec` fails with `ENOEXEC`
  because the file is not a program, it runs `/bin/sh file` instead (`sh.c:texec`). That needs the file to be
  executable, which needs `chmod`, which was left out of this milestone. It is five lines when `chmod`
  arrives.
- **Next:** signals (`sys/ken/sig.c`), so that control-C stops a program.
