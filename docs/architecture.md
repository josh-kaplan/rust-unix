# System architecture

**What the system is today** (2026-12-07, after step 026): its parts, how they fit together, and where each lives
in the source. This document describes the present. Why it is this way is in the [decision records](adr/README.md);
how each part came to be, and how it works in detail, is in the [notes](notes/); what it must become is in
[requirements.md](requirements.md).

**Keep it current.** A step that changes anything described here changes this document in the same step.

## 1. The system in one picture

```
            build machine                                     Raspberry Pi 3 B+  (or QEMU -M raspi3b)
 ┌──────────────────────────────────┐              ┌────────────────────────────────────────────────────┐
 │ user/   programs ──┐             │              │  user mode (EL0): one address space per process     │
 │ fs/     proto ─────┼─> mkfs ──┐  │              │   init ── sh ── cat, ls, ed, man, ...               │
 │ mkfs/   host tool ─┘          │  │              │  ───────────── system calls (svc) ───────────────   │
 │                          fs.img  │              │  kernel mode (EL1): one kernel, mapped in every     │
 │ kernel/ ────────────────────┴──> │ kernel8.img  │   process                                           │
 │                        kernel8.img ─────────────>│   processes · files · buffer cache · drivers        │
 └──────────────────────────────────┘  loaded by   │  ───────────────────────────────────────────────   │
                                       firmware    │  hardware: 1 core in use · 128 MiB of RAM in use ·  │
                                       or QEMU     │   PL011 serial port · generic timer                 │
                                                   └────────────────────────────────────────────────────┘
```

One file, `kernel8.img`, holds the kernel and, inside it, the whole root filesystem. The terminal is the serial
port. There is no disk yet: files live in memory and are lost when the machine stops.

## 2. The parts

| Part | Where | What it is | Size |
|---|---|---|---|
| Kernel | `kernel/` | One Rust binary crate, `no_std`, no dependencies. Mostly a file-by-file translation of V6's `sys/ken` and `sys/dmr` | 6,730 lines, comments included |
| User programs | `user/` | One Rust crate: a small library (`src/lib.rs`, the system's libc) and 19 programs (`src/bin/`) | 3,112 lines |
| `mkfs` | `mkfs/` | A program for the build machine that writes the filesystem image. A translation of V6's `mkfs.c` | 542 lines |
| Root filesystem contents | `fs/` | `proto`, the list of what goes on the disk, and a few text files | |
| V6 itself | `sys/`, `source/` | The original, for reference. About 9,200 lines of C and 1,700 of PDP-11 assembly in the kernel | Read-only |

How they are built into one image is in [build.md](build.md).

## 3. Starting up

| Stage | Where | What happens |
|---|---|---|
| 1 | Firmware, or QEMU | Loads `kernel8.img` at physical address `0x80000` and starts all four cores there |
| 2 | `boot.s` | Parks cores 1 to 3. Drops from EL2 to EL1. Builds the first page tables, turns the MMU on, and jumps to the kernel's high address. Sets a stack, clears the BSS, calls `main` |
| 3 | `main.rs:main` | Frees all memory above the kernel. Makes process 0. Starts the clock. Initialises the buffer cache and reads the super block. Makes process 1 with `icode` as its program. Calls `sched`, and never returns |
| 4 | `icode.s`, in process 1 | Four instructions, in user mode: `exec("/etc/init")` |
| 5 | `/etc/init` | Opens `/dev/console` as file descriptors 0, 1 and 2 and starts `/bin/sh`. Starts another whenever the shell exits |
| 6 | `/bin/sh` | Prints `%` and reads commands |

V6 does the same in the same order (`m40.s:start`, `main.c:main`, `icode`, `init`). The kernel contains no program
but `icode` ([ADR-0022](adr/0022-v6-boot-chain.md)).

## 4. Memory

### Physical

| Address | What is there |
|---|---|
| `0x0008_0000` | The kernel image: code and constants, then from `0x0020_0000` its data, the RAM disk among it |
| end of kernel to `0x0800_0000` | Free memory, handed out a page at a time. The kernel manages 128 MiB of the Pi's 1 GB |
| `0x3F00_0000` | The Pi's peripherals. The PL011 UART is here |
| `0x4000_0000` | The per-core interrupt controller, where the timer's interrupt is routed |

### Virtual

Addresses are 39 bits, translated through three levels of page table. The address space has two halves, each with
its own root table ([ADR-0011](adr/0011-kernel-high-half.md)):

```
 0xffff_ffff_ffff_ffff ┐
                       │  kernel: virtual = physical + KERNBASE.  Same in every process (TTBR1_EL1).
 0xffff_ff80_0000_0000 ┘  Mapped in 2 MiB blocks: code read-only, everything else never executable.
        ...               (nothing: any address here faults)
 0x0000_0000_4000_0000 ┐  top of the user stack (USTACK). Four pages to start with.
                       │
                       │  one user process (TTBR0_EL1, changed on every process switch).
                       │  Mapped in 4 KiB pages: text read-only, data and stack never executable.
 0x0000_0000_0000_1000 ┘  a program's first byte
 0x0000_0000_0000_0000    page 0: not mapped, so a null pointer faults
```

- **Physical pages** are handed out by `malloc.rs`, a literal translation of V6's first-fit allocator
  (`malloc.c`), from the map `coremap`. A page is cleared when it is allocated, so a process never sees another's
  old data.
- **A process's address space** is built by `mmu.rs:estabur` (V6's name; V6's sets segmentation registers) and
  copied for `fork`. Nothing is shared between processes, and nothing is swapped
  ([ADR-0004](adr/0004-no-swapping.md)).
- **The kernel reaches user memory** only through `mmu.rs:fubyte`, `subyte`, `fuword`, `copyin` and `copyout`,
  which check the address first. A bad one is the error `EFAULT`.
- **A process cannot grow.** `sbreak` is not translated and the stack is a fixed size.

## 5. The kernel

The kernel's files keep V6's names, so `slp.rs` is the translation of `sys/ken/slp.c`. The comment at the top of
each says which functions are translated, which are not yet, and which were dropped.

```
                    user programs
   ─────────────────────┬──────────────────────────────────────────
      vectors.s  trap.rs│ sysent.rs            exceptions; the system call table
   ┌────────────────────┴───────────────────┬─────────────────────┐
   │ files                                  │ processes           │
   │  sys2.rs sys3.rs sys4.rs   the calls   │  sys1.rs  the calls │
   │  fio.rs  rdwri.rs pipe.rs  open files  │  slp.rs   sleep,    │
   │  nami.rs                   path names  │           wakeup,   │
   │  iget.rs alloc.rs subr.rs  inodes,     │           switch    │
   │                            blocks      │  sig.rs   signals   │
   │  bio.rs                    buffer cache│  mmu.rs   address   │
   │  conf.rs                   device      │           spaces    │
   │                            switch      │  malloc.rs pages    │
   ├──────────────────┬─────────────────────┼─────────────────────┤
   │ rd.rs  RAM disk  │ tty.rs  terminal    │ clock.rs  timer.rs  │
   │                  │ uart.rs PL011       │ machine.s  switch   │
   └──────────────────┴─────────────────────┴─────────────────────┘
                         hardware
```

### 5.1 Processes

| | |
|---|---|
| Process table | `proc.rs`: 50 slots (`NPROC`). A process is named by its slot number |
| Per-process data | `user.rs`: one `u` area and one 16 KiB kernel stack for each slot, in a static array ([ADR-0008](adr/0008-static-u-areas.md)) |
| Switching | `slp.rs:swtch` chooses the runnable process with the best priority; `machine.s:savu_retu` saves one kernel context and resumes another |
| Waiting | `slp.rs:sleep` and `wakeup`, on a "channel": any address both sides agree on. A sleep that a signal interrupts returns `true` ([ADR-0028](adr/0028-interrupted-sleep-returns.md)) |
| Creating | `slp.rs:newproc` copies the parent's memory and builds the child's kernel stack by hand ([ADR-0014](adr/0014-hand-built-child-stack.md)) |
| Scheduling | A process runs until it sleeps. Once every four seconds the clock asks for a reschedule (`runrun`), which happens on the way back to user mode. V6's once-a-second recalculation of priorities is not translated yet |
| Signals | `sig.rs`. A signal ends the process or is ignored ([ADR-0029](adr/0029-signals-end-or-ignore.md)). Control-C sends `SIGINT` to the processes of the terminal |

### 5.2 Traps and system calls

Everything that enters the kernel (a system call, a fault, an interrupt) arrives through the table in `vectors.s`,
which saves the general registers and calls `trap.rs`.

- **A system call** is `svc #n` with V6's number `n` ([ADR-0013](adr/0013-syscall-convention.md)).
  `sysent.rs` has the table. 23 of V6's calls exist:

  | | |
  |---|---|
  | Processes | `fork` `exec` `exit` `wait` `getpid` `kill` `signal` |
  | Files | `open` `creat` `read` `write` `close` `seek` `dup` `pipe` `stat` `fstat` |
  | Names | `link` `unlink` `mknod` `chdir` |
  | Other | `time` `sync` |

  Not yet: `chmod` `chown` `setuid` `getuid` `setgid` `getgid` `break` `mount` `umount` `stime` `stty` `gtty`
  `nice` `sleep` `times` `prof` `ptrace` `indir`.
- **A fault in a user program** becomes a signal to it, which ends it. The kernel prints a line saying so.
- **A fault in the kernel** is a bug: `panic`.
- **Interrupts** come from two devices: the timer, 60 times a second, and the UART when a character arrives.
  Interrupt priority is one bit: masked or not ([ADR-0006](adr/0006-one-interrupt-level.md)).

### 5.3 Files

The filesystem is V6's, layer for layer, and so is the format on the disk
([ADR-0016](adr/0016-ram-disk-root.md)).

| Layer | Files | What it does | Table |
|---|---|---|---|
| System calls | `sys2.rs` `sys3.rs` `sys4.rs` | Check arguments, find the file, call down | |
| Open files | `file.rs` `fio.rs` `rdwri.rs` | A file descriptor is an index into the process's 15 (`NOFILE`), each naming an entry in the system's table of open files, which holds the position | 100 open files (`NFILE`) |
| Pipes | `pipe.rs` | A pipe is an inode with no name and up to 4,096 bytes waiting | |
| Path names | `nami.rs` | Walks a path one directory at a time to an inode. A directory is a file of 16-byte entries: an inode number and a 14-byte name | |
| Inodes | `inode.rs` `iget.rs` | The kernel's working copies of the inodes in use | 100 inodes (`NINODE`) |
| Blocks | `alloc.rs` `subr.rs` `filsys.rs` | The free list of blocks and inodes in the super block; `bmap`, from a position in a file to a block on the disk | |
| Buffer cache | `buf.rs` `bio.rs` | Every block read or written passes through here. Blocks are 512 bytes | 15 buffers (`NBUF`) |
| Device switch | `conf.rs` | The tables that connect a device number to a driver | 1 block device, 1 character device |
| Drivers | `rd.rs`, `tty.rs` | The RAM disk, and the terminal | |

Not present: `mount` (there is one filesystem), and any check of the filesystem's consistency.

### 5.4 Storage

**There is one disk, and it is memory** (`rd.rs`). Its contents begin as the image `mkfs` built, which is embedded
in the kernel. It is 1 MiB: 2,048 blocks, 256 inodes. Writes work and are lost when the machine stops.

### 5.5 The terminal

- `uart.rs` drives the PL011: it writes a character, and takes an interrupt when one arrives.
- `tty.rs` collects characters into lines, echoes them, and handles erase, kill, end-of-file (control-D) and the
  interrupt key (control-C). **It is a stand-in,** not a translation of V6's `tty.c`, and is marked `TEMPORARY`
  ([ADR-0012](adr/0012-temporary-shortcuts.md)). It delivers whole lines only, so a program cannot read one key
  at a time.
- A program reaches it as the file `/dev/console` ([ADR-0018](adr/0018-dev-console.md)).
- The kernel's own messages (`prf.rs:printf`, `panic`) go straight to the UART.

## 6. User space

| | |
|---|---|
| A program | An ELF file ([ADR-0019](adr/0019-elf-executables.md)), linked at `0x1000`, built for the same target as the kernel |
| The library | `user/src/lib.rs`: the entry point, the arguments, a stub for each system call, and printing. It is the only code that knows the system call convention |
| The programs | `init` `sh` `cat` `cp` `echo` `ed` `expr` `ln` `ls` `man` `mkdir` `mv` `pwd` `rm` `rmdir` `sync` `test` `wc`, and `crash`, which faults on purpose. All are new and small; none is ported ([ADR-0023](adr/0023-userspace-crate.md)) |
| The shell | Runs programs as V6's does (`fork`, `exec`, `wait`), with `<` `>` `>>` `|`. Its language is a small part of the Bourne shell's: variables, `if`, `while`, quoting, `` `command` `` ([ADR-0027](adr/0027-bourne-style-scripting.md)). `man sh` has the whole of it |
| The manual | `man NAME` prints `/usr/man/man1/NAME.1`, which is the comment at the top of the program's source ([ADR-0030](adr/0030-man-pages-from-doc-comments.md)) |

What is on the disk at boot (`fs/proto`):

```
/bin/            the programs
/dev/console     the terminal
/etc/init        the first program
/etc/motd  /etc/demo     a greeting, and an example script
/tmp/            writable by everyone
/usr/man/man1/   the manual pages
```

## 7. Security as it stands

What is enforced:

- User programs cannot read or write kernel memory, or each other's.
- No memory is both writable and executable, in the kernel or in a program.
- Every address a program passes to the kernel is checked before use.
- A null pointer in a user program faults.
- File permissions are checked on every open (`fio.rs:access`), and `exec` honours set-user-id.

What is not:

- **Every process runs as the super-user,** so the permission checks never refuse anything. There are no users, no
  `login` and no passwords.
- **Known V6 flaws remain,** each marked `SECURITY(V6)` in the code: eight at present.
- Other open items are recorded in the notes, under "Decisions and open questions", at the step where each was
  found.

## 8. What V6 has that this does not

Left out for good: swapping, and the PDP-11's devices. Not yet built: a real terminal driver; `mount`; growing a
process (`sbreak`); functions for signals; `core` files; tracing (`ptrace`); process accounting and priorities in
the clock; users and `login`; a disk that persists.
