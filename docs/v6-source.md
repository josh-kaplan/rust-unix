# The source material: UNIX Sixth Edition

This system is a translation of the kernel of UNIX Sixth Edition ("V6"), released in 1975 for the PDP-11
minicomputer. This document is the project's reference on that original: what it is, how its source is laid out
in this repository, the machine it was written for, the old dialect of C it is written in, and the places where
it assumes a PDP-11 so deeply that the port to the Raspberry Pi had to find another answer.

Read it before reading the V6 source in `sys/`, or any translated file in `kernel/` beside its original. It
assumes you can program, and does not assume you have read a kernel or seen a PDP-11.

It describes V6, not the Rust kernel. How the Rust kernel works is in [architecture.md](architecture.md), what
has been built is in [roadmap.md](roadmap.md), and the machine it runs on is in
[target-hardware.md](target-hardware.md). Where V6 and the Pi part ways, this document explains V6's side and
links to the decision record or note that holds the port's answer.

## In brief

- V6 (1975) was written at Bell Laboratories by Ken Thompson and Dennis Ritchie. Its source is in this
  repository, unchanged and **read-only**: `sys/` is the kernel, `source/` the programs and libraries.
- **The kernel is small:** 9,180 lines of C in `sys/ken/` (the core) and `sys/dmr/` (the buffer cache, the
  terminal code and the device drivers), 676 lines of headers, and about 1,700 lines of PDP-11 assembly in
  `sys/conf/`. Most of the drivers are for DEC peripherals the Pi does not have: the RK05 disk, the TU10 tape
  drive, the DH11 terminal multiplexer and so on.
- **It is written in pre-ANSI C,** older than Kernighan and Ritchie's book: `=+` for `+=`, initialisers without
  `=`, no `unsigned`, implicit `int`, and integers used freely as pointers. A modern compiler will not accept it.
- **It assumes a PDP-11 throughout.** `int` and pointers are 16 bits. Memory is managed with segmentation
  registers, not page tables, and processes are swapped out whole. The data of the running process, the `u`
  area, sits at one fixed kernel address that is remapped on every process switch. Interrupts are held off by
  priority level with the `spl` functions. Processes are switched by the assembly routines `savu`, `retu` and
  `aretu`, beside the famous comment "You are not expected to understand this". Device registers sit at fixed
  octal addresses in the top 8 KB of the address space. None of this carries over to AArch64.
- **It is not POSIX.** V6 is about 13 years older. Its system calls are POSIX's ancestors.
- The guide to it is John Lions' *Commentary on UNIX 6th Edition*. See [References](#references).

## Contents

1. [What UNIX Sixth Edition is](#what-unix-sixth-edition-is)
2. [How the source is laid out](#how-the-source-is-laid-out)
3. [A map of the kernel](#a-map-of-the-kernel)
4. [The PDP-11, enough to read the kernel](#the-pdp-11-enough-to-read-the-kernel)
5. [The dialect of C](#the-dialect-of-c)
6. [What does not carry over to AArch64](#what-does-not-carry-over-to-aarch64)
7. [V6 and POSIX](#v6-and-posix)
8. [References](#references)

## What UNIX Sixth Edition is

UNIX began at Bell Laboratories in 1969, the work of Ken Thompson and Dennis Ritchie. It moved to the PDP-11,
a 16-bit minicomputer made by Digital Equipment Corporation (DEC), and in 1973 its kernel was rewritten from
assembly into C, the language Ritchie had designed. The early versions are named after the editions of the
*UNIX Programmer's Manual* that described them. The Sixth Edition, of May 1975, was the first to spread
widely outside Bell Laboratories, mostly to universities. It is still studied, for three reasons.

**It is a complete, real system.** It ran many users at once on one machine, each at a terminal. It has
processes that are created with `fork` and replace their program with `exec`, a tree of directories, devices
that appear as files, pipes, and a shell that is an ordinary program. Every UNIX-like system since, Linux and
macOS included, is built from these ideas.

**It is small enough to read all of.** The whole kernel is under 10,000 lines of C, and one person can read
every line. No current kernel allows that.

**It has a guide.** In 1976 and 1977 John Lions, at the University of New South Wales, printed the kernel
source with line numbers and wrote a commentary on it for his students. The licence for the next edition of UNIX
did not allow its source to be taught from, and for twenty years the commentary was passed around as
photocopies. It was published as a book in 1996. The notes in [notes/](notes/) cite it as "Lions" with a line
number.

The source became free to use in 2002, when Caldera International, which then held the rights, released the
early editions under the licence in [LICENSE-CALDERA.md](../LICENSE-CALDERA.md). Why this project starts from
V6, and not from a new design, is [ADR-0002](adr/0002-port-by-translation.md).

## How the source is laid out

The V6 distribution is in two directories at the top of the repository, imported unchanged from
[lsahn-gh/unix-v6](https://github.com/lsahn-gh/unix-v6). Nothing in them is ever edited
([directory layout](standards/directory-layout.md)).

### `sys/`: the kernel

| Path | What it holds |
|---|---|
| `sys/ken/` | The core of the kernel: processes, system calls, the filesystem, signals. The directory is named after its author, Ken Thompson |
| `sys/dmr/` | The buffer cache (the kernel's in-memory copies of disk blocks), the terminal code and the device drivers. Named after Dennis M. Ritchie |
| `sys/conf/` | What ties the kernel to one machine: the PDP-11 assembly, and the program that generates the tables for the devices fitted |
| `sys/*.h` | The headers: the kernel's data structures and constants, shared by both directories |
| `sys/run` | The shell script that builds the kernel. It is the nearest thing V6 has to a makefile |
| `sys/lib1`, `sys/lib2` | Archives of compiled PDP-11 object files for `ken/` and `dmr/`, as shipped. Binary, and of no use here |

`sys/run` shows how the pieces fit. It compiles everything in `ken/` into the library `lib1` and everything in
`dmr/` into `lib2`, assembles `conf/m40.s`, and runs `mkconf` with a list of the devices on the machine.
`mkconf` writes two small files: `l.s`, the table of trap and interrupt vectors for low memory, and `c.c`, the
tables of driver functions. Those are linked with the two libraries to make the kernel. So `l.s` and `c.c` are
not in the source tree. The headers call the second one `conf.c`, and the notes and Lions' book call the first
`low.s`.

### `source/`: the programs and libraries

Everything that runs outside the kernel. Each directory has its own `run` script that rebuilds and installs it.

| Path | What it holds |
|---|---|
| `source/s1/` | Commands from `ac` to `ls`, among them `cc` (the compiler driver), `ed`, `init`, `getty`, `login`, `ld` and `ls` |
| `source/s2/` | Commands from `mail` to `write`, among them `sh`, `mkfs`, `mount`, `passwd` and `ps` |
| `source/s3/` | Library routines in assembly, built into `liba.a`: mathematics (`sin`, `exp`, `sqrt`), floating point, `crypt` |
| `source/s4/`, `source/s5/` | The C library, `libc.a`: the stub for each system call (`fork.s`, `open.s`, `write.s`), the program start-up code `crt0.s`, and routines such as `printf`, `atoi`, `ctime` and `qsort`. `s4` holds `abort` to `ltod`, `s5` holds `makdir` to `write` |
| `source/s7/` | The text formatters `roff` and `nroff`, and `neqn` for mathematics |
| `source/as/`, `source/c/` | The assembler and the C compiler |
| `source/mdec/` | Boot blocks and stand-alone programs for the DEC disks and tapes, in assembly |
| `source/iolib/` | The portable C input and output library, `libp.a` |
| `source/salloc/` | Storage allocation routines in assembly, `libs.a` |
| `source/fort/`, `rat/`, `sno/`, `m6/`, `tmg/`, `yacc/`, `cref/` | Other languages and tools: Fortran, Ratfor, Snobol, the `m6` macro processor, the compiler-writing tools `tmg` and `yacc`, and a cross-referencer |

There is no `s6` in this copy. The file this project has used most from here is `source/s2/mkfs.c`, the
program that makes a filesystem: the host tool in `mkfs/` is a translation of it.

## A map of the kernel

The line counts are from `wc -l` on the files in this repository. Which of these files have been translated to
Rust, and where each translation lives, is in [architecture.md](architecture.md).

One thing to know before reading any of it: **the kernel allocates nothing dynamically.** Every kind of object
lives in a fixed array whose size is a constant in `sys/param.h`: 50 processes (`NPROC`), 100 inodes in memory
(`NINODE`), 100 open files (`NFILE`), 15 disk buffers (`NBUF`). Running out is usually an error returned to the
calling program, or a wait.

### `sys/ken/`: the core (4,764 lines)

| File | Lines | What it is for |
|---|---|---|
| `main.c` | 266 | `main`, the first C code to run: measures memory, finds the clock, builds process 0 by hand, and creates process 1, which runs the tiny program `icode` to start `/etc/init`. Also `estabur` and `sureg`, which work out and load the memory-mapping registers for a user process |
| `slp.c` | 490 | The heart of process management. `sleep` and `wakeup` make a process wait for an event; `swtch` picks the next process and switches to it; `newproc` creates a process; `expand` changes its size; `sched` is the loop of process 0, which swaps processes out to disk and back in |
| `trap.c` | 212 | `trap`, the C function that every trap arrives at: a fault in the running program, or its request for a system call. It turns faults into signals, and for a system call finds the handler in the table and calls it |
| `sysent.c` | 77 | The system call table: 64 rows, each an argument count and a function. 21 rows are unused |
| `sys1.c` | 407 | System calls on processes: `exec`, `exit`, `wait`, `fork`, and `sbreak` (grow or shrink the data area) |
| `sys2.c` | 289 | System calls on files: `read`, `write`, `open`, `creat`, `close`, `seek`, `link`, `mknod`, and `sslep` (sleep for some seconds) |
| `sys3.c` | 194 | `stat`, `fstat`, `dup`, and `smount` and `sumount` (attach and detach a filesystem) |
| `sys4.c` | 259 | The small system calls: user and group ids, the time, `sync`, `nice`, `unlink`, `chdir`, `chmod`, `chown`, `ssig` (set what a signal does), `kill`, `times`, `profil` |
| `sig.c` | 374 | Signals, the kernel's way of interrupting or ending a process: `psignal` posts one to a process, `issig` asks whether one is waiting, `psig` acts on it. Also `core` (write the memory of a dying process to a file), `grow` (extend the user stack) and `ptrace` (one process controlling another, for debuggers) |
| `clock.c` | 173 | `clock`, run 60 times a second by the clock interrupt: timed callbacks, the time of day, charging processor time to the running process, and once a second recomputing priorities |
| `text.c` | 156 | Shared program text. Processes running the same program share one read-only copy of its instructions: `xalloc` attaches a process to it and `xfree` detaches. `xswap` writes a process out to the swap area |
| `malloc.c` | 87 | A first-fit allocator over a list of free ranges. It hands out physical memory (`coremap`) and swap space (`swapmap`). It is not the C library's `malloc` |
| `iget.c` | 234 | Inodes in memory. An inode is the record that describes one file: its type, owner, size and where its blocks are. `iget` finds or reads one and locks it, `iput` releases it, `itrunc` frees a file's blocks, `maknode` makes a new file |
| `alloc.c` | 314 | Disk space. `alloc` and `free` take and return disk blocks; `ialloc` and `ifree` do the same for inodes. `iinit` reads the root filesystem's super block at boot (the record that holds a filesystem's size and free lists), and `update` writes everything that has changed back to disk |
| `nami.c` | 200 | `namei`: turns a path name into an inode, one directory at a time |
| `fio.c` | 258 | Open files: `getf` turns a file descriptor into its table entry, `falloc` and `ufalloc` allocate one, `closef` closes one, `access` checks permission, `suser` asks whether the caller is the super-user |
| `rdwri.c` | 195 | `readi` and `writei`: read or write part of a file, a disk block at a time, through the buffer cache |
| `subr.c` | 207 | `bmap`, which turns a block number within a file into a block number on the disk, and small helpers: `passc`, `cpass`, `bcopy`, `nodev`, `nulldev` |
| `pipe.c` | 222 | Pipes. A V6 pipe is a file with no name, on the root device: `pipe` makes one, `readp` and `writep` read and write it |
| `prf.c` | 150 | The kernel's own `printf`, which writes straight to the console, and `panic`, which prints a message and stops the system |

### `sys/dmr/`: the buffer cache, terminals and drivers (4,416 lines)

Five files here are general. The rest each drive one device, and the device names are the ones their own header
comments give.

| File | Lines | What it is for |
|---|---|---|
| `bio.c` | 636 | The buffer cache: every read and write of a disk block goes through `bread`, `bwrite`, `getblk` and `brelse`, which keep recently used blocks in memory. Also `swap` (transfers for swapping), `physio` (transfers straight to a process's memory, without the cache) and helpers for DEC disk controllers |
| `tty.c` | 537 | What all terminals share: queues of characters, input editing with erase and kill characters (`canon`, `ttyinput`), output with tab expansion and delays (`ttyoutput`), and the `gtty` and `stty` system calls |
| `partab.c` | 21 | A table of 128 bytes used by `tty.c`: the parity and the kind of each character |
| `mem.c` | 70 | The memory device files: physical memory, kernel memory, and the one that discards everything written to it (`/dev/mem`, `/dev/kmem`, `/dev/null`) |
| `sys.c` | 54 | `/dev/tty`: passes each call on to whichever terminal the calling process is attached to |
| `kl.c` | 117 | KL/DL-11 serial line: the console terminal |
| `dc.c`, `dh.c` | 231, 300 | DC-11 and DH-11 serial lines, for more terminals |
| `dhdm.c`, `dhfdm.c` | 88, 23 | DM-BB modem control for the DH-11, and a stand-in for machines without one |
| `dn.c`, `dp.c` | 89, 255 | DN-11 automatic telephone dialler; DP-11 synchronous line |
| `rk.c`, `rp.c`, `rf.c` | 132, 174, 103 | RK, RP and RF disks |
| `hp.c`, `hs.c` | 218, 116 | RP04 and RS03/04 disks |
| `tm.c`, `ht.c`, `tc.c` | 221, 248, 171 | TM tape, TJU16 tape, TC-11 DECtape |
| `lp.c`, `pc.c` | 184, 166 | LP-11 line printer; PC-11 paper tape reader and punch |
| `cat.c`, `vs.c`, `vt.c` | 70, 122, 70 | In their headers' words: the "driver used for C/A/T" (a phototypesetter), the "Screw Works interface" and the "VT01 driver" |

The kernel reaches a driver only through two tables, `bdevsw` for devices that hold blocks (disks, tapes) and
`cdevsw` for devices that pass characters (`sys/conf.h`). Each row is the set of functions of one driver, and a
device file's *major number* picks the row. The comment in `conf.h` says a row "is the only link between the
main unix code and the driver". That is why the drivers can be left out without touching the core.

### `sys/conf/`: the machine (1,732 lines of assembly)

| File | Lines | What it is for |
|---|---|---|
| `m40.s` | 839 | "Machine language assist" for the PDP-11/40: everything C cannot do. The start-up code, the entry and exit paths for traps and interrupts (`trap`, `call`), the process switch (`savu`, `retu`, `aretu`), the `spl` functions that set the interrupt priority, copying to and from user memory (`fubyte`, `subyte`, `copyin`, `copyout`), and 32-bit arithmetic |
| `m45.s` | 890 | The same for the PDP-11/45 and 11/70 |
| `data.s` | 3 | Three lines used only when building for the 11/45 |
| `mkconf.c` | 540 | A program run at build time. Given the list of devices, it writes `l.s` (the vectors) and `c.c` (the driver tables, and which device holds the root filesystem and the swap area) |
| `sysfix.c` | 146 | A program that rearranges the linked kernel for the 11/45 and 11/70. `sysfix` beside it is its PDP-11 binary |

### `sys/*.h`: the data structures (676 lines)

| File | Lines | What it defines |
|---|---|---|
| `param.h` | 91 | The sizes of the tables, the sleep priorities, the signal numbers, and a few constants such as `USIZE` and `ROOTINO` |
| `systm.h` | 54 | Global variables used by more than one file: the memory maps, the time, `runrun`, the mount table |
| `proc.h` | 42 | `struct proc` and the process table: what the kernel must know about a process even when it is swapped out |
| `user.h` | 93 | `struct user`, the `u` area: everything else about a process. Also the error numbers |
| `inode.h`, `ino.h` | 47, 31 | The inode as it is held in memory, and as it is stored on disk |
| `filsys.h` | 26 | The super block |
| `file.h` | 19 | The table of open files |
| `buf.h` | 77 | The header that describes one buffer in the cache, and the per-device queue |
| `conf.h` | 55 | The driver tables `bdevsw` and `cdevsw` |
| `tty.h` | 84 | The state of one terminal, and the character queue |
| `text.h` | 15 | The table of shared program texts |
| `seg.h` | 26 | The addresses of the memory-mapping registers, and their bits |
| `reg.h` | 16 | Where each of a user program's saved registers lies on the kernel stack |

## The PDP-11, enough to read the kernel

V6 runs on three models: the PDP-11/40, the 11/45 and the 11/70 (`sys/systm.h:cputype`). The larger two can
keep a program's instructions and its data in separate address spaces, which is why there are two assembly
files. This document, like Lions' book, follows the 11/40.

### Sixteen-bit words

The PDP-11's word is 16 bits, and addresses count 8-bit bytes. In V6's C an `int` is one word and so is a
pointer. A great deal follows from that.

- **An address space is 64 KB.** A 16-bit pointer can name 65,536 bytes and no more. The kernel has one such
  space and each process has another.
- **Numbers are written in octal.** The machine's instruction fields are three bits wide, so its programmers
  thought in base 8. In C a leading zero means octal: `0177546` is an address, `0340` a bit mask, `0377` is 255.
  In the assembly files a number is octal unless it ends in a full stop: `16.` is sixteen.
- **The kernel has no 32-bit integer type.** A quantity that needs 32 bits is an array of two words with the
  high word first, such as `int time[2]` (the time in seconds) and the file offset `u_offset[2]`, and is added and
  compared by assembly routines (`dpadd`, `dpcmp`). The clock adds one second with
  `if(++time[1] == 0) ++time[0];`.
- **Limits are small.** A file's size is 24 bits, a byte and a word in the inode (`i_size0`, `i_size1`), so
  no file exceeds 16 MB. A disk block number is one word. A user id is one byte. A device is named by one
  word, a byte each for the *major* number (which driver) and the *minor* number (which unit).
- **Sizes of memory are counted in blocks of 64 bytes.** Physical memory can be larger than 64 KB, so the
  kernel cannot hold a physical address in a word. It holds the address divided by 64 instead. `p_addr` and
  `p_size` in `proc.h` are in these units, and `USIZE`, 16, means 1,024 bytes.

### Registers

There are eight registers of 16 bits, `r0` to `r7`. Two have fixed jobs: `r6` is the stack pointer, written
`sp`, and `r7` is the program counter, `pc`. The stack grows downwards, towards lower addresses.

The C compiler gives others a role. A function's result comes back in `r0`. `r5` is the frame pointer, the
fixed point from which a function finds its arguments and local variables. `r2`, `r3` and `r4` hold variables
declared `register`, and every function saves them on the stack as it starts (`sys/conf/m40.s:csv`). Arguments
are passed on the stack. This convention is the reason the process switch needs to save so little: see
[the context switch](#the-context-switch-savu-retu-and-aretu) below.

### The processor status word, modes and priority

One more word, the processor status word (`PS`, or "ps"), holds the state of the processor itself:

```
  15  14   13  12    11 ... 8    7   6   5     4     3   2   1   0
+--------+---------+----------+-------------+-----+---------------+
| current| previous|          |  priority   |  T  |  N   Z   V   C |
|  mode  |  mode   |          |   0 to 7    |     |               |
+--------+---------+----------+-------------+-----+---------------+
```

- **Mode.** `00` is kernel mode and `11` is user mode. The mode decides which set of memory-mapping registers
  is in force and which stack pointer `sp` means: each mode has its own. A user program cannot change the mode
  bits. The only way from user mode into kernel mode is a trap or an interrupt. "Previous mode" records where
  the processor came from, and lets the kernel reach the memory of the program that trapped: the routines
  `fubyte`, `subyte`, `fuword` and `suword` ("fetch" and "set" a user byte or word) are built on it.
- **Priority.** A number from 0 to 7. A device asks for an interrupt at a level fixed by its wiring, and the
  processor takes the interrupt only if that level is higher than the priority in the `PS`. At priority 0
  everything gets in, and at 7 nothing does. In V6's configuration the console terminal interrupts at level 4,
  the disks at 5 and the clock at 6 (`sys/conf/mkconf.c`).
- **T** is the trace bit, used by debuggers. **N, Z, V and C** are the condition codes, set by arithmetic:
  negative, zero, overflow, carry. V6 gives C a second job: a failed system call sets it (`trap.c`, `EBIT`).

The `PS` is itself reachable as memory, at address `0177776`, so C code can read and write it. The kernel masks
it with `0340` to get the priority and with `0170000` to ask whether a trap came from user mode.

### Memory: the segmentation registers

A program's 16-bit addresses are *virtual*: the hardware translates each one to a *physical* address in the
machine's real memory. On the PDP-11 the translation is by **segments** (DEC called them pages). The top three
bits of a virtual address choose one of eight segments, each up to 8 KB long, and the other thirteen bits are
the offset within it. For each segment there are two registers:

- an **address register**: where the segment starts in physical memory, in units of 64 bytes;
- a **descriptor register**: how long it is, whether it may be read or written, and whether it grows downwards
  (for a stack).

Physical address = address register × 64 + offset. An access beyond the length, or a write to a read-only
segment, traps.

There are two sets of eight pairs, one for each mode, and V6 names them by a four-letter code (`sys/seg.h`,
`sys/conf/m40.s`): **K** or **U** for kernel or user; **IS** or **DS** for instruction space or data space (the
11/40 has only the first); **A** or **D** for the address or the descriptor register. So `UISD` is a user
descriptor register, and **`KISA6` is the kernel-mode address register for segment 6**: the register that says
where kernel virtual addresses `0140000` to `0157777` are in physical memory. It matters more than any other,
for a reason given [below](#the-u-area-at-a-fixed-address).

The kernel's own address space is set up once, in `m40.s:start`, and looks like this:

```
kernel virtual address    segment    what is there
0000000 to 0137777        0 to 5     the kernel's code and data: the first 48 KB of physical memory
0140000 to 0157777        6          the u area of the running process (1,024 bytes of it are mapped)
0160000 to 0177777        7          the I/O page: device registers
```

A user process gets its eight segments from `sys/ken/main.c:estabur`, which lays out the program's text (its
instructions, read-only) from address 0, its data after that, and its stack at the top of the address space
growing down. `estabur` stores the values in the `u` area, and `sureg` copies them to the real registers each
time the process is switched in.

### The I/O page: device registers

A PDP-11 device is controlled by reading and writing a few words of memory: its *registers*. They have fixed
addresses in the top 8 KB of the address space, the **I/O page**, which the kernel reaches through segment 7.
Nothing is discovered at run time. Each driver has the address of its device written into it as an octal
constant: `CLOCK1` is `0177546` (the clock, in `sys/ken/main.c`), `KLADDR` is `0177560` (the console, in
`sys/dmr/kl.c`) and `RKADDR` is `0177400` (a disk, in `sys/dmr/rk.c`).

A driver declares a structure with one member for each register and uses the constant as a pointer to it:
`RKADDR->rkcs` is the RK disk's control and status register. Reading an address where no device is fitted
causes a trap. `main` uses that to find out which of two clocks the machine has: it tries `CLOCK1`, then
`CLOCK2`, and if neither answers it stops with `panic("no clock")`.

### How a trap or an interrupt enters the kernel

A **trap** is caused by the running program: an illegal instruction, a bad address, or the `trap` instruction
that makes a system call. An **interrupt** is caused by a device. The processor treats them the same way, and
all of it hangs on a table at the very bottom of memory.

1. **The vector.** Each cause has a fixed low address holding two words, a new `pc` and a new `PS`. This pair
   is a *vector*. A bus error (a bad address) uses the vector at address 4, the `trap` instruction the one at
   34, and the clock the one at 100, all in octal. A device supplies its own vector address when it interrupts.
2. **The hardware's part.** The processor loads the new `pc` and `PS` from the vector, and pushes the old `PS`
   and `pc` on the stack of the new mode. Every vector's new `PS` says kernel mode, so the processor is now in
   the kernel, on the kernel stack, at an address the kernel chose. The instruction `rtt` undoes it: it pops
   the two words and goes back.
3. **The table.** V6's vectors are the file `l.s` that `mkconf` generates. Two of its lines:

   ```
   trap; br7+6.		/ system entry
   kwlp; br6
   ```

   The first is the `trap` instruction's vector and the second the clock's. The first word is where to go. The
   second is the new `PS`: `br7` and `br6` are priorities 7 and 6. All traps go to one label, `trap`, and the
   small number added to the `PS` (`+6.`) lands in the condition code bits, where it tells the kernel which
   trap this was.
4. **The assembly.** `m40.s:trap` (for traps) and `m40.s:call` (for interrupts) save what the hardware did
   not, and call a C function: `trap` in `sys/ken/trap.c`, or the device's handler, such as `clock`. On the way
   back to user mode they test the flag `runrun`, and if it is set they call `swtch` to give the processor to a
   more deserving process. That test is how V6 takes the processor away from a running program.
5. **The C.** `trap(dev, sp, r1, nps, r0, pc, ps)` has an odd signature: its arguments are the saved registers
   themselves, lying on the stack where the assembly pushed them. Assigning to `r0` changes what the user
   program will find in its `r0` when it resumes. `dev` is the number from step 3.

A system call is trap number 6 from user mode (`case 6+USER`). The user program executes
`sys write; buf; count`, where `sys` is the assembler's name for the `trap` instruction. The low six bits of
the instruction are the number of the call, and its arguments are the words that follow it in the program.
`trap` fetches them into `u.u_arg`, calls the function from `sysent`, and on an error puts the error number in
the user's `r0` and sets the C bit.

The port's version of this is in [note 003](notes/003-exception-vectors.md) (the vectors) and
[ADR-0013](adr/0013-syscall-convention.md) (the system call convention).

## The dialect of C

V6 is written in the C of 1975, three years before Kernighan and Ritchie's book fixed the language and fourteen
before the ANSI standard. It looks like C and a modern compiler rejects almost every file. These are the
differences that matter when reading it.

- **Assignment operators are backwards.** `=+`, `=-`, `=|`, `=&` where C now has `+=`, `-=`, `|=`, `&=`. So
  `x =- 1` subtracts one from `x`.
- **Initialisers have no `=`.** `int icode[] { 0104413, ... };` (shortened from `main.c`) declares and fills
  an array.
- **`int` is implied.** A declaration with no type is an `int`: `register i, n;`. So is a function with no
  return type, and so is an argument that is never declared. There is no `void`.
- **Arguments are declared after the parentheses,** if at all: `psignal(p, sig) int *p; { ... }`. Nothing
  checks that a call passes the number or the types of arguments the function expects.
- **There is no `unsigned`.** Where the kernel needs a 16-bit number that is never negative, it declares a
  `char *` and does arithmetic on the pointer: `char *u_count` in `user.h` is a count of bytes.
- **Integers and pointers are interchangeable.** Both are one word, and one may be assigned to the other
  without comment. Many fields that hold pointers are declared `int` (`int u_procp`, the pointer to the current
  process), and `int *` is used for "a pointer to something".
- **A structure member can be used on any pointer.** Member names are not private to their structure: `p->x`
  means "the word at the offset of `x`", whatever `p` points to. This is why every member carries a prefix
  (`p_` for `proc`, `u_` for `user`, `i_` for `inode`): the names had to be unique across the whole kernel.
  The kernel uses the freedom everywhere. `PS->integ` reads the processor status word, by treating the constant
  `0177776` as a pointer to a nameless structure with one `int` member (`sys/param.h`).
- **A lone `#` on the first line** of a file tells the compiler to run the preprocessor. It means nothing more.

### One example

`sys/ken/slp.c:setpri` recomputes the priority of a process. It is thirteen lines and uses most of the above:

```c
setpri(up)
{
	register *pp, p;

	pp = up;
	p = (pp->p_cpu & 0377)/16;
	p =+ PUSER + pp->p_nice;
	if(p > 127)
		p = 127;
	if(p > curpri)
		runrun++;
	pp->p_pri = p;
}
```

- `setpri(up)`: no return type and no type for `up`, so both are `int`. The callers pass a pointer to a process
  table entry: `clock.c` passes a `struct proc *`, and `trap.c` passes `u.u_procp`, which is declared `int`.
- `register *pp, p;`: two local variables to be kept in machine registers. With no type given, `pp` is a
  pointer to `int` and `p` is an `int`.
- `pp = up;`: an integer assigned to a pointer. Copying an argument into a `register` variable first is an idiom
  found all over the kernel, because code that works on a register is smaller and faster.
- `pp->p_cpu`: `pp` is a pointer to `int`, but `p_cpu` is a member of `struct proc`. The compiler takes the
  offset and type of `p_cpu` and asks no questions. `p_cpu` is a `char` counting recent processor use, and a
  `char` on the PDP-11 is signed, so `& 0377` (octal for 255) makes it a number from 0 to 255.
- `p =+ PUSER + pp->p_nice;`: today's `p += ...`. `PUSER` is 100 (`sys/param.h`).
- `curpri` and `runrun` are globals from `sys/systm.h`. In V6 a larger number is a *worse* priority, so the
  last test reads: if the new priority is worse than `curpri`, the priority the running process was chosen at,
  set `runrun` to ask for a reschedule.

A translation has to make every one of these silent choices explicit: a type and a width for each value, and
something other than a bare integer to stand for "a process". The rules for that are in
[the traceability standard](standards/traceability.md).

## What does not carry over to AArch64

The Raspberry Pi's processor is a 64-bit Arm ([target-hardware.md](target-hardware.md)). Six assumptions run
through the V6 source and break there. Each is given here with its background, what it means for the port, and
where the port's answer is recorded.

### `int` and pointers are 16 bits

**In V6.** The C never says how wide anything is, because nearly everything is a word. The consequences are spread
through the source: pointers stored in `int` fields; arithmetic that silently wraps at 65,536; pairs of words
for 32-bit values; and structures whose layout in memory *is* the format on disk. The super block
(`sys/filsys.h`) is a disk block used in place, `iget` copies an inode from the disk into `struct inode` word
for word, and a directory entry is exactly 16 bytes because it is an `int` and fourteen characters.

**For the port.** A pointer is 64 bits and Rust will neither guess a width nor treat an integer as a pointer.
Every value gets a deliberate width. Data with a fixed layout, above all the filesystem on disk, keeps V6's
exact widths, so that the disk format is unchanged. Values that live only in memory are widened to the native
size, and each widening is recorded. V6's pointers into its tables become indexes.
**Recorded in** [the traceability standard](standards/traceability.md) (integer widths),
[ADR-0009](adr/0009-kernel-tables-atomics-and-indexes.md) (indexes for pointers) and
[note 013](notes/013-filesystem-format.md) (the disk format, byte by byte).

### Segmentation, and swapping

**In V6.** A process in memory is one unbroken piece of physical memory: its `u` area, then its data, then its
stack, found through `p_addr` and `p_size`. (Shared program text is a second piece.) Eight segment registers
are enough to map that. When a process grows, `expand` finds a larger piece and copies the whole process into
it. When memory runs out, a process is written out whole to a reserved area of disk, the swap area, and read
back later: **swapping**. Process 0 does nothing else (`slp.c:sched`), and the logic reaches into `newproc`,
`expand`, `xswap` and the process flags `SLOAD`, `SSWAP` and `SLOCK`. A PDP-11/40 had at most 248 KB of memory
for all its users, so this was essential. There is no paging: a process is all in memory or all out.

**For the port.** AArch64 has no segment registers. It translates addresses through *page tables*, which map
fixed-size pages one by one, so a process's memory need not be in one piece and can grow without being copied.
The Pi has 1 GB, about four thousand times the 11/40, and the decision is that there is no swapping at all.
What V6 does with `estabur`, `sureg` and the segment registers is done with page tables.
**Recorded in** [note 006](notes/006-mmu.md) (segments against page tables),
[ADR-0011](adr/0011-kernel-high-half.md) (where the kernel and user programs sit in the address space) and
[ADR-0004](adr/0004-no-swapping.md) (no swapping, and what is lost with it).

### The `u` area at a fixed address

**In V6.** The kernel keeps two records for each process. `struct proc` is small and always in memory. `struct
user`, **the `u` area**, holds everything the kernel needs only while the process is running: its open files,
its current directory, the arguments and error code of the system call in progress, and its saved registers.
The same 1,024 bytes also hold the process's **kernel stack**, which grows down from the top towards the
structure.

There is exactly one variable `u`, at kernel address `0140000`, and the code uses it everywhere: `u.u_error`,
`u.u_procp`. It always means the running process, and the kernel never has to ask which process that is. The
trick is segment 6. Every process's `u` area is at a different physical address, and `KISA6` says which one
appears at `0140000`. Switching process is, at bottom, one write to that register: `u` and the kernel stack
then belong to someone else. `fork` leans on this too: `newproc` copies the parent's memory, `u` area and
kernel stack included, and the copy is valid as it stands because the child will see it at the same address.

**For the port.** The decision is not to remap an address at all, which is simpler: there is a fixed array with
one `u` area and one kernel stack for each slot in the process table, and a function that returns the current
one. The cost is that a kernel stack can no longer be copied to make a child, since the copy would be at a
different address and the addresses saved on it would be wrong.
**Recorded in** [ADR-0008](adr/0008-static-u-areas.md) (one `u` area per slot),
[ADR-0014](adr/0014-hand-built-child-stack.md) (how a child's stack is made instead) and
[note 005](notes/005-processes.md).

### Interrupt priority: `spl`

**In V6.** An interrupt can arrive between any two instructions, and its handler may change a list that the
interrupted code was half-way through changing. V6 protects such code by raising the processor's priority for
a few lines, so that the devices in question cannot interrupt. In `slp.c:sleep`, the three assignments that mark
a process as asleep sit between `spl6();` and `spl0();`: nothing up to and including the clock can interrupt
while they are made, and then everything is let in again.

The functions are in `m40.s` and each sets the priority field of the `PS`. V6 defines six of them, `spl0`,
`spl1`, `spl4`, `spl5`, `spl6` and `spl7`, and its C calls them nearly ninety times. The level is chosen to keep
out every device whose handler touches the same data: the disk drivers and the terminal code use 5, the buffer
cache and `sleep` use 6, and a few places use 7 to shut out everything. Where the old level must be put back,
the code saves and restores the `PS` itself: `s = PS->integ; ... PS->integ = s;`.

**For the port.** AArch64 has exception levels, which answer to the PDP-11's modes and not to its priorities,
and a mask bit: interrupts are masked or they are not. The decision is one level. The calls stay in the
translated code where V6 has them, so that the two can be read side by side, and every level above 0 masks all
interrupts.
**Recorded in** [ADR-0006](adr/0006-one-interrupt-level.md).

### The context switch: `savu`, `retu` and `aretu`

**In V6.** To stop one process and continue another, the kernel must save where the first one was. Because the
compiler's calling convention already keeps `r2` to `r4` on the stack, "where it was" comes down to two
registers: the stack pointer and the frame pointer `r5`. Three assembly routines in `m40.s` handle them.

- `savu(a)` stores `sp` and `r5` in the two words at `a`.
- `retu(addr)` writes `addr` to `KISA6`, which brings in another process's `u` area and stack, then loads `sp`
  and `r5` from the start of that `u` area.
- `aretu(a)` loads `sp` and `r5` from the two words at `a`, without changing `KISA6`.

`slp.c:swtch` is built from the first two: save the caller's context in `u.u_rsav`, pick the best runnable
process, `retu` to it, and `return`. That `return` happens on the new process's stack, so it returns to
wherever *that* process called `swtch` from, some time ago. A function is entered by one process and returns in
another.

`aretu` is what makes the code hard. After it, the next `return` does not go back to the caller: it goes back
from whichever function did the matching `savu`, however far down the stack that was. V6 uses it twice. With
`u.u_ssav` it resumes a process that was swapped out part-way through `newproc` or `expand`, and that is the
code beneath the comment "You are not expected to understand this" in `swtch`. With `u.u_qsav` it abandons a
system call that a signal has interrupted: `sleep` returns not to its caller but to the caller of `trap1` in
`trap.c`, discarding every function call in between.

**For the port.** The idea of switching stacks carries over; the three routines do not. There is no `KISA6` to
write. The use of `aretu` for swapping goes with swapping. The jump out of an interrupted system call has no
safe equivalent in Rust, where leaving a function without returning from it skips its clean-up, so `sleep`
reports the interruption with its return value and each caller returns in turn. And `newproc` cannot copy a
stack, as described above.
**Recorded in** [note 005](notes/005-processes.md), which works through `swtch` and the famous comment,
[ADR-0014](adr/0014-hand-built-child-stack.md) and
[ADR-0028](adr/0028-interrupted-sleep-returns.md) (the interrupted system call).

### Device registers at fixed addresses

**In V6.** As described [above](#the-io-page-device-registers), every driver is written against one piece of
PDP-11 hardware at a fixed octal address. Twenty of the twenty-five files in `sys/dmr/` are such drivers.

**For the port.** The Pi's devices are also reached as memory, but they are different devices at different
addresses, and nothing in a V6 driver applies. The drivers are left out and new ones are written for the Pi's
serial port, timer and interrupt controller. What can carry over is everything above the drivers: the device
tables in `conf.h`, the buffer cache, and the terminal code in `tty.c`, none of which knows what hardware is
underneath.
**Recorded in** [ADR-0003](adr/0003-drop-pdp11-specifics.md) (what is specific to the PDP-11 is left out, and
each omission is stated), [ADR-0005](adr/0005-pl011-console.md) (the console),
[note 004](notes/004-clock-interrupt.md) (the clock) and [target-hardware.md](target-hardware.md).

## V6 and POSIX

POSIX is the standard that defines what a UNIX-like system offers its programs. Its first edition is from 1988,
about 13 years after V6. V6's system calls are its ancestors, not an early version of it, and a program written
for POSIX will not run on V6 unchanged.

Much is already recognisable. `sys/ken/sysent.c` lists `fork`, `exec`, `exit`, `wait`, `open`, `creat`, `read`,
`write`, `close`, `pipe`, `dup`, `link`, `unlink`, `chdir`, `chmod`, `chown`, `stat`, `kill`, `getpid` and
`setuid`, and each does roughly what it does today.

The differences are of three kinds.

- **Calls that have since changed.** `seek` takes a 16-bit offset and became `lseek`. `open` only opens: making
  a file is the separate call `creat`. The call that sets what a signal does (`ssig`) is far simpler than
  POSIX's. Terminals are configured with `gtty` and `stty`, where POSIX has `termios`.
- **Calls that do not exist yet.** There is no `mkdir` in the kernel: the `mkdir` command builds a directory
  from the `mknod` and `link` calls (`source/s2/mkdir.s`). There is no `ioctl`, `rename`, `access`, `umask` or
  `alarm`.
- **Conventions.** The carry bit and the arguments after the `sys` instruction are V6's own. The C library
  hides the first, returning −1 and setting `errno` (`source/s4/cerror.s`). Several error numbers in
  `sys/user.h` have kept their names and values to this day (`ENOENT` is 2, `EINTR` is 4).

For this project POSIX is a later goal, to be reached from V6 and not something V6 provides. The requirements
that say so are in [requirements.md](requirements.md).

## References

- **John Lions, *Lions' Commentary on UNIX 6th Edition, with Source Code*** (written 1976 to 1977, published
  1996). The kernel source for the PDP-11/40 with line numbers, leaving out most of the drivers, and an
  explanation of each part. It is the best companion to `sys/`. The notes cite it by line number, as in "Lions
  3020" for `exec`.
- **[xv6](https://github.com/mit-pdos/xv6-riscv),** from MIT. A reimplementation of V6's design in modern ANSI C
  for a current processor, written for teaching. It is a good model for porting decisions, because it has
  already answered many of the questions in the section above. Some decision records cite it:
  [ADR-0008](adr/0008-static-u-areas.md) is one.
- **[The Unix Tree](https://www.tuhs.org/cgi-bin/utree.pl),** kept by The Unix Heritage Society. The source of
  V6 and of the editions before and after it, to browse and compare.
- **In this repository:** each note in [notes/](notes/) explains one part of V6 before describing how it was
  ported. Start with [note 005](notes/005-processes.md) for processes, [note 006](notes/006-mmu.md) for memory
  and [note 012](notes/012-buffer-cache.md) for the buffer cache. The decisions the port has made are indexed
  in [adr/README.md](adr/README.md).
