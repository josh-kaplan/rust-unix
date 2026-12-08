# Roadmap and status

What has been built, in the order it was built, and what comes next. **The developer sets the order** and may change it.
Each item is one or more small steps, and each step has a note in `docs/notes/` that explains it.

**Where we are (2026-12-08):** milestones 1 to 11 are complete: an interactive system in QEMU with a shell, an
editor, pipes, scripts and signals, on a RAM disk. Milestone 12 has begun. Milestone 13, finishing the
translation of the V6 kernel and giving the system a test suite, is in progress. Nothing has run on a real Pi yet.

What the system must eventually do is in [requirements.md](requirements.md). What it is today is in
[architecture.md](architecture.md).

## Milestones

1. **Boot:** `kernel8.img` boots in QEMU, prints over the serial console and parks the extra cores. *(Done: note 001.)*
2. **Console output:** `sys/ken/prf.c`. *(Done: note 002.)*
3. **Exceptions and timer:** exception vectors, the generic timer and interrupt controller, and a working clock
   interrupt. *(Done: notes 003 and 004.)*
4. **Processes, part 1:** the proc table, the context switch, and `sleep`/`wakeup`/`swtch` from `sys/ken/slp.c`, shown
   with kernel-only processes. *(Done: note 005.)*
5. **Memory:** MMU on, kernel in the high half of the address space and mapped W^X. *(Done: note 006.)* The
   physical memory allocator, `sys/ken/malloc.c`. *(Done: note 007.)*
6. **First user process:** a user address space, entry to user mode, the system-call trap, and `write`. The program
   is embedded in the kernel image, as V6's `icode` is. *(Done: note 008.)*
7. **Console input:** the UART receive interrupt, an input queue, and `read`. *(Done: note 009.)*
8. **A minimal shell** in user mode, with built-in commands only. This is the first interactive system. *(Done:
   note 010.)*
9. **Processes, part 2:** `newproc`, `fork`, `exit`, `wait`. The shell runs each command in a child process.
   *(Done: note 011.)*
10. **Buffer cache and filesystem:** translated from V6, using a RAM disk. Then `exec`.
    - The buffer cache (`sys/dmr/bio.c`) and a RAM disk driver. *(Done: note 012.)*
    - `mkfs`, a host tool that builds a V6-format filesystem image, embedded as the RAM disk's contents.
      *(Done: note 013.)*
    - The super block (`alloc.c`, note 014), inodes (`iget.c`, note 015) and path lookup (`nami.c`, note 016).
      *(Done.)*
    - The file layer (`rdwri.c`, `fio.c`, `sys2.c`): `open`, `creat`, `read`, `write`, `close`, `seek`, `unlink`,
      with the console as the device file `/dev/console`. *(Done: note 017.)*
    - `exec`, loading ELF files, and `icode`: the kernel's first process execs `/etc/init`. *(Done: note 018.)*
    - `init`, `sh` and the first commands as separate programs in `/bin`. *(Done: note 019.)*
11. **A usable system** (set as a milestone on 2026-12-06): a shell from which files and directories can be added,
    edited and deleted, and simple scripts run. In this order unless the developer says otherwise:
    - `stat`, `fstat`, `dup`, `chdir` (`sys3.c`, `sys4.c`): `ls -l`, `pwd`, `cd`. *(Done: note 020.)*
    - `link`, `mknod` (`sys2.c`): `mkdir`, `rmdir`, `mv`, `ln`. *(Done: note 021.)*
    - An editor: a small new `ed`, written in Rust (chosen over porting V6's `ed.c` or a screen
      editor). *(Done: note 022.)*
    - Pipes (`pipe.c`), and `|`, `<`, `>>` in the shell. *(Done: note 023.)*
    - Scripting, Bourne-style (chosen over V6's `if`/`goto` programs): variables, `if`, `while`, `test`,
      `sh file`. The Bourne shell is V7, so none of this traces to V6. *(Done: note 024.)*
    - Signals (`sig.c`): control-C. *(Done: note 025.)*
    - Not in this milestone: `chmod`, `chown`.
12. **Living in it** (order set on 2026-12-07): the pains of using the system, then a disk that keeps what is
    written, then the real Pi.
    - Manual pages and `man`. *(Done: note 026.)*
    - Users: `getuid`, `setuid`, `getgid`, `setgid`, `chmod`, `chown` (`sys4.c`, and `fio.c:owner`); then
      `/etc/passwd`, `login`, and `init` running `login`; then home directories and `su`.
    - An SD card driver, in steps: read blocks, write blocks, find the V6 filesystem in a second partition (the
      firmware needs a FAT partition first), then make the card the root device.
    - First boot on the real Pi. This depends on none of the above and can be done at any time.
    - Still open, in no order: `&` and `kill`; functions for signals; scripts run by name; the
      `idiomatic:` pass and the measurement of Rust against C.
13. **Finish the translation, with tests** (set as a milestone on 2026-12-08). Three goals, worked on together:
    every part of the V6 kernel is either translated into Rust or deliberately left out with a recorded reason;
    the system has a test suite and a written test plan, so that someone who was not there can check that it
    works; and the systems engineering documents are rewritten for people to read.

    This milestone is being built where there is no QEMU. Everything in it is compiled, linted, and tested on
    the build machine as far as that goes. **None of it has been run in QEMU or on a Pi until its entry below
    says so.** The test suite and the test plan (`docs/test-plan.md`, which the first step adds) exist so that
    the first such run can be made by someone else.

    The order below is the order of the work. It was chosen by the agent doing the work, so that each step
    builds on the one before, and the developer may change it. Each step is one idea and has its own note.

    - **A way to test.** Tests of the kernel's logic that run on the build machine with `cargo test`; a test
      program and test scripts that run inside the system; and a runner that boots the system in QEMU, types at
      its console, and checks what comes back (`make test`).
    - **The clock in full** (`clock.c`): callouts and `timeout`, the time each process has used, priorities
      that fall as a process uses the processor, and the system calls that depend on them (`sleep`, `times`,
      `nice`, `stime`, `profil`).
    - **Users and permissions** (`sys4.c`, `fio.c:owner`): `getuid`, `setuid`, `getgid`, `setgid`, `chmod`,
      `chown`. This is the kernel's part of the "Users" item in milestone 12. The programs `login` and `su`,
      and `/etc/passwd`, stay there.
    - **The terminal driver** (`tty.c`, `kl.c`, `partab.c`, and the character lists of `m40.s`), in place of the
      stand-in, with `stty` and `gtty`, and the device `/dev/tty` (`sys.c`).
    - **Processes that grow** (`sys1.c:sbreak`, `sig.c:grow`, `slp.c:expand`): the `break` system call, and a
      stack that grows when the program reaches below it.
    - **Shared text** (`text.c`): processes running the same program share one copy of its code.
    - **Signals in full** (`sig.c`): a function in the program for a signal, the file `core`, and tracing
      (`ptrace`).
    - **Mounting a second filesystem** (`sys3.c`: `smount`, `sumount`, `getmdev`), with a second RAM disk to
      mount.
    - **The remaining pieces:** raw input and output (`bio.c:physio`), the memory devices and `/dev/null`
      (`mem.c`), `prf.c:deverror`, `nami.c:schar`, and whatever the function-by-function check against V6
      still finds.
    - **The documents.** A matrix that accounts for every function of the V6 kernel; the test plan; the
      architecture, requirements, interfaces and reference documents rewritten with their background.

    Several of these steps need a design decision that belongs to the developer: how a signal function
    returns, how text is shared under page tables, how a process grows, what the terminal does with the keys
    of a modern keyboard, how the kernel is tested without hardware. Each is recorded as a *Provisional*
    decision record, to be confirmed or changed.

    Not in this milestone: swapping and the PDP-11's device drivers, which stay left out
    ([ADR-0003](adr/0003-drop-pdp11-specifics.md), [ADR-0004](adr/0004-no-swapping.md)); the SD card; the
    real Pi; `login` and the other programs of milestone 12; the `idiomatic:` pass.

## Not yet scheduled

Things that are wanted but have no place in the order:

- **POSIX compatibility.** A goal of the project, and a long way off: V6 is POSIX's ancestor, not POSIX.
- **Real user programs,** beyond the small set in `user/`. Whether those are ported V6 programs or new ones is
  undecided ([ADR-0023](adr/0023-userspace-crate.md)).
- **More than one core.** Cores 1 to 3 are parked at boot.
- **A real terminal driver** in place of the stand-in `kernel/src/tty.rs`.

## Keeping this current

When a step is finished, mark it done here with its note number. When the developer changes the order or adds a
milestone, change it here and give the date.
