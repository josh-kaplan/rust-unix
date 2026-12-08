# 026: `man`, and where the manual comes from

**Step:** a manual page for every user program, and `man` to print one. The kernel did not change.

**Files:** `user/src/bin/man.rs` (new), `Makefile`, `fs/proto`, `user/src/bin/init.rs` (the greeting).

## The idea

**The manual is files.** UNIX has no help system. It has a directory of text files, one for each thing worth
describing, and a small command that finds the right file and prints it. Everything `man` knows is a naming
rule: the page for `ls` is `/usr/man/man1/ls.1`.

```
% man ls                   the same as: cat /usr/man/man1/ls.1
% ls /usr/man/man1         what there is to read about
% man sh > /tmp/sh.txt     a page is ordinary output
```

**The manual comes in numbered sections.** The `1` is the section. In V6, section 1 is the commands, 2 the
system calls, 3 the library, 4 the device files, 5 file formats, 6 games, 7 miscellany and 8 maintenance.
That is why UNIX writing says `ls(1)` and `fork(2)`: name and section. We have section 1 only.

**Our pages are the comments at the top of the programs** (the developer's idea). Every file in `user/src/bin/`
starts with a `//!` comment that says what the program does, how to use it, where it came from in V6 and
how it works. That is already a manual page, so the build copies it out:

```
user/src/bin/ls.rs      //! ls: list files, and for a directory ...
        |   sed, in the Makefile: keep the leading "//!" lines, drop the "//! "
        v
user/target/man/ls.1    ls: list files, and for a directory ...
        |   mkfs, from the line in fs/proto
        v
/usr/man/man1/ls.1      on the disk
```

The comment is the only copy. The page cannot fall behind the program's own description of itself, and
`cargo doc` shows the same text.

## How V6 did it

- **`man` is a shell command file,** so it is not in `source/`, which holds the C and assembly programs.
  Its own page (`/usr/man/man1/man.1` on a V6 system; readable at The Unix Tree) says it "locates and prints
  one or more sections of this manual", takes an optional section number that defaults to 1, and lists its
  files as `/usr/man/man?/*`.
- **The pages are `nroff` input,** not finished text: lines of prose mixed with formatting requests such as
  `.sh NAME`. `man` runs `nroff` on the page, which fills the lines, numbers the pages and adds the headings.
  The same files went through `troff` to typeset the printed manual.
- **Every page has the same headings:** NAME, SYNOPSIS, DESCRIPTION, FILES, SEE ALSO, DIAGNOSTICS, BUGS.

## How we do it

| | V6 | Ours |
|---|---|---|
| A page is | `nroff` input, written by hand | The program's `//!` comment, copied out by the build |
| Printing one | `nroff`, started by a shell script | A program that copies the file to its output |
| Sections | 1 to 8, `man 2 fork` | 1 only, `man ls` |
| Headings | NAME, SYNOPSIS, ... | None fixed: what the comment says, in the order it says it |
| Says how the program works | No | Yes |

`man.rs` is 98 lines, 64 of them code: build the file name, open it, copy it to file descriptor 1.
`man a b` prints both pages. A name with no page gets `man: no page for name` and an exit status of 1.

Two places besides the comment itself know about a page:

- **The `Makefile`** has one rule for all of them. It finds the programs by listing `user/src/bin/*.rs`,
  so a new program gets a page file without a change here.
- **`fs/proto`** lists each page by name, as it lists each program. **A new program is now two lines in
  `proto`**: one in `/bin`, one in `/usr/man/man1`. If the second is forgotten the program works and has no
  page.

The 19 pages take 13 KB of the 1 MiB disk. With their three directories they use 22 of its 256 inodes.

## What was tested

In QEMU, scripted, on the build in the working tree. `cargo fmt --check` and `cargo clippy --release` are
clean in `kernel/` and `user/`.

- `man` alone (usage, status 1); `man cat`; `man echo`; `man man nosuch wc` (two pages, one complaint, status 1).
- `ls /usr/man/man1` lists the 19 pages.
- `man sh | wc` and `man ed > /tmp/p; wc /tmp/p` give the line, word and byte counts of the files the build
  made (70, 593, 3516 and 52, 401, 2484), so a page that spans several disk blocks arrives whole.
- `man ls nosuch > /tmp/q`: the page goes to the file and the complaint to the terminal.
- A name longer than the 64-byte buffer, and `man ../../../etc/x`: "no page".

**Not tested:** real hardware.

## Decisions and open questions

The developer chose the source of the pages. The rest are the agent's choices, each the smallest thing that
worked, for the developer to confirm or change:

- **The page is the whole comment.** Nothing marks where "how to use it" ends and "how it works" begins, so
  `man sh` ends with a paragraph about the shell's functions and `man pwd` explains how `pwd` finds the name.
  For a system whose purpose is to be understood that seemed right. The cost is that the comment now has two
  readers: someone at the terminal and someone reading the source. **A convention follows: say what the
  program does and how to use it first, then where it came from, then how it works.** The existing comments
  already do, and none was changed. The alternative is a marker line in the comment where the page stops.
- **Plain text, no formatter.** No fixed headings and no SYNOPSIS line. Adding V6's headings to the comments
  is possible without any new code; `nroff` is a large program and not wanted.
- **`sed` in the Makefile does the copying.** One line, and no new program to understand. The alternatives
  were a small host program in Rust, or teaching `mkfs` to do it, which would take `mkfs` further from the
  V6 program it translates.
- **`man` is a Rust program, not a script.** V6's is a script, and ours could be one line of shell, but the
  shell cannot yet run a script by its name: that needs `chmod` and V6's rule that a file `exec` refuses is
  handed to `sh` (`sh.c:texec`). When that exists, `man` could become the script.
- **No section argument.** `man 1 ls` looks for a page called `1`. To add with section 2.
- **Nothing stops a long page scrolling off the screen.** `man sh` is 70 lines. The terminal program on the
  host scrolls back. A pager (`more` is from 1978, after V6) would need the terminal driver to hand over one
  key at a time, and `tty.rs` only does whole lines.
- **Security.** `man` has no privilege of its own: it opens a file as the user who ran it, so a name with
  `../` in it reads nothing that `cat` would not. Pages are mode 644, owned by root.
- **Possible later: section 2 from the kernel.** Each system call in `kernel/src/sys*.rs` has a `///`
  comment. `man 2 fork` could be built from those in the same way, though they are written for the reader of
  the kernel and say less about how to call the thing.
- **Next** (the order the developer agreed on 2026-12-07): users. First the calls `getuid`, `setuid`, `getgid`,
  `setgid`, `chmod` and `chown`; then `/etc/passwd`, `login`, and `init` running `login`; then home
  directories and `su`.
