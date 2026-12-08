# Roadmap and status

What has been built, in the order it was built, and what comes next. **The developer sets the order** and may change it.
Each item is one or more small steps, and each step has a note in `docs/notes/` that explains it.

**Where we are (2026-12-07):** milestones 1 to 11 are complete: an interactive system in QEMU with a shell, an
editor, pipes, scripts and signals, on a RAM disk. Milestone 12 has begun. Nothing has run on a real Pi yet.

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
