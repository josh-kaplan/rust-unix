# Glossary

The words a reader needs to follow this project: those of UNIX V6 and its kernel, of the PDP-11 it was written for,
of AArch64 and the Raspberry Pi it now runs on, and of the way the project is run. It is for an engineer who
programs well and has never read a kernel, so general programming and Rust terms are left out.

Each entry defines its term in a few lines. A line in italics then says where the thing comes from and where it
lives: the V6 file and function ("V6:"), the file in this system ("Here:", where a bare name such as `slp.rs` is in
`kernel/src/`), and the note or decision record that explains it. An entry for a V6 mechanism describes V6. What
this kernel has built of it so far is in [architecture.md](architecture.md) and [roadmap.md](roadmap.md).

[A](#a) · [B](#b) · [C](#c) · [D](#d) · [E](#e) · [F](#f) · [G](#g) · [H](#h) ·
[I](#i) · [K](#k) · [L](#l) · [M](#m) · [N](#n) · [P](#p) · [Q](#q) · [R](#r) ·
[S](#s) · [T](#t) · [U](#u) · [V](#v) · [W](#w) · [X](#x) · [Z](#z)

## A

### a.out

V6's format for an executable file: a header of eight 16-bit words, then the program's text and its initialised
data. The first word is a magic number saying how the text is to be treated (`0410` is read-only [shared
text](#shared-text)); the next three are the sizes of the [text, data and bss](#text-data-bss-and-stack).\
*V6: `sys/ken/sys1.c:exec`. This system loads [ELF](#elf) instead: [ADR-0019](adr/0019-elf-executables.md).*

### AArch64

The 64-bit instruction set and processor model of ARMv8-A, which the Pi's processor implements. It defines all that
this kernel does with the processor itself: [exception levels](#exception-level), the [vector
table](#exception-vector), [page tables](#page-table), the [generic timer](#generic-timer).\
*See [target-hardware.md](target-hardware.md#2-aarch64-the-ideas-the-kernel-depends-on).*

## B

### block

The unit in which a disk is read and written, and in which a filesystem counts its space: 512 bytes in V6 and here.
A file's contents are a list of blocks, found through its [inode](#inode). (V6 also measures memory in "blocks", of
64 bytes. This system measures memory in pages of 4 KiB.)\
*V6: `sys/dmr/bio.c`. Here: `bio.rs:buffers`. See [note 013](notes/013-filesystem-format.md).*

### block device and character device

V6's two kinds of device. A block device holds numbered [blocks](#block) that can be read and written in any order,
as a disk does, and the kernel reaches it through the [buffer cache](#buffer-cache). A character device passes a
stream of bytes, as a terminal or a printer does, and its driver is called directly. Either appears in the
filesystem as a [device file](#device-file).\
*V6: `sys/conf.h:bdevsw`, `cdevsw`. Here: `conf.rs`. See [note 017](notes/017-files.md).*

### bmap

The function that defines how a file is laid out on the disk. Given an inode and the number of a block within the
file, it returns the number of that block on the device, allocating one if the file is being extended. It is where
[indirect blocks](#indirect-block) are followed.\
*V6: `sys/ken/subr.c:bmap`. Here: `subr.rs:bmap`. See [note 017](notes/017-files.md).*

### break

The system call, number 17, by which a program sets the end of its data area, to get more memory or to give some
back. A storage allocator in a program's library is built on it. In the kernel the function is `sbreak`, because
`break` is a keyword of C. Later systems call it `brk`.\
*V6: `sys/ken/sys1.c:sbreak`, which changes the size of the process with `sys/ken/slp.c:expand`.*

### buffer cache

The kernel's in-memory copies of recently used disk blocks. Every read and write of a block device goes through it.
`bread` returns a buffer holding a block, reading the disk only if the block is not already there; `bwrite` writes
one out; `bdwrite` marks one to be written later (a "delayed write"); `brelse` gives one back. The `sync` system
call writes out everything delayed. There are 15 buffers (`NBUF`).\
*V6: `sys/dmr/bio.c`, `sys/buf.h`. Here: `bio.rs`, `buf.rs`. See [note 012](notes/012-buffer-cache.md).*

## C

### callout

A request that the kernel call a given function a given number of [clock ticks](#clock-tick-and-hz) from now. The
requests are kept in a table in order of time, at most 20 of them (`NCALL`), and the clock interrupt handler calls
each as it falls due. V6 uses them to time the pauses a mechanical terminal needs after a tab or a new line.\
*V6: `sys/systm.h:callout`, `sys/ken/clock.c:timeout`, `clock`.*

### canonical input

Terminal input as programs normally receive it: a line at a time, after the [erase and kill
characters](#erase-and-kill-characters) typed in it have been applied. The driver collects what is typed in a "raw"
queue. When a whole line is there, `canon` copies it, edited, to the "canonical" queue, from which `read` is
satisfied. [Raw mode](#raw-mode) turns this off.\
*V6: `sys/dmr/tty.c:canon`, `ttyinput`, `ttread`.*

### channel

What a sleeping process is waiting for. It is only a number, by convention the address of the kernel data
concerned: a buffer, an inode, the process's own table entry. `sleep` records it, and `wakeup` wakes every process
sleeping on that number. See [sleep and wakeup](#sleep-and-wakeup).\
*V6: `sys/proc.h:p_wchan`. Here: `slp.rs:chan`, `proc.rs:p_wchan`. See [note 005](notes/005-processes.md).*

### clist

V6's queue of characters, used for terminal input and output. A `clist` is the head of a linked list of small
blocks, each holding six characters and a link. All the blocks come from one shared pool (`NCLIST`, 100 of them),
so a terminal that is idle ties up no memory. `putc` adds a character to a queue and `getc` takes one off.\
*V6: `sys/tty.h:clist`, `sys/conf/m40.s:getc`, `putc`, `sys/dmr/tty.c:cinit`.*

### clock tick and HZ

The kernel's sense of time comes from a device that interrupts at a steady rate. Each interrupt is a tick, and `HZ`
is the number of ticks in a second: 60, which on the PDP-11 was the frequency of the mains. On each tick V6's
`clock` runs: it advances the time of day, runs the [callouts](#callout) that are due, and charges the tick to the
running process. Here the ticks come from the [generic timer](#generic-timer).\
*V6: `sys/ken/clock.c:clock`. Here: `param.rs:HZ`, `clock.rs:clock`. See [note 004](notes/004-clock-interrupt.md).*

### console

The terminal on which the kernel prints its own messages and the first [shell](#shell) runs. Here it is the serial
port, which programs reach as the [device file](#device-file) `/dev/console`. The kernel's `printf` and
[panic](#panic) write to the device directly, without the terminal driver, so that they work at any moment.\
*V6: `sys/ken/prf.c:putchar`. Here: `prf.rs:putchar`, `uart.rs`. See [ADR-0018](adr/0018-dev-console.md).*

### context switch

Stopping one process and resuming another. The kernel saves the stack pointer of the process that is stopping and
the registers a function call must preserve, picks the runnable process with the best [priority](#priority), and
loads what that one saved earlier. So a function called by one process returns in another. `swtch` does the
choosing: it is called when a process sleeps, or on the way back to user mode when the flag `runrun` asks.\
*V6: `sys/ken/slp.c:swtch`. Here: `slp.rs:swtch`, `machine.s:savu_retu`. See [note 005](notes/005-processes.md).*

### controlling terminal

The terminal a process belongs to: the first one it or an ancestor opened, inherited through [fork](#fork). The
interrupt and quit keys typed at a terminal send a [signal](#signal) to every process that has it as controlling
terminal, which is how one key stops a whole pipeline. The file `/dev/tty` always means the caller's own.\
*V6: `sys/proc.h:p_ttyp`, `sys/dmr/kl.c:klopen`, `sys/ken/sig.c:signal`. Here: `proc.rs:p_ttyp`, `sig.rs:signal`.*

### core

V6's word for main memory, after the magnetic cores of earlier machines. "In core" means in memory and not on disk,
`coremap` is the map of free memory, and an [in-core inode](#in-core-inode) is the copy of an inode in memory.\
*V6: `sys/systm.h:coremap`. Here: `malloc.rs:coremap`. See [note 007](notes/007-memory-allocation.md).*

### core file

A file called `core` that the kernel writes in a process's current directory when one of certain [signals](#signal)
ends it, an illegal instruction or a bad address among them. It is a copy of the process's [u area](#u-area), data
and stack as they were at that moment, for a debugger to examine.\
*V6: `sys/ken/sig.c:core`, called from `psig`.*

## D

### decision record (ADR)

A short document recording one decision: the question, what was chosen, and what follows. ADR is short for
architecture decision record. One is not rewritten once accepted: a later record supersedes it.\
*From [ADR-0001](adr/0001-record-decisions.md). The index is [adr/README.md](adr/README.md).*

### developer and agent

The two roles in this project. The *developer* is the person whose project it is, who sets the order of the work,
makes the design decisions and reviews what is built. An *agent* is an AI system that writes most of the code and
the notes, under the working agreement in `CLAUDE.md`. The documents name nobody.\
*From [requirements.md](requirements.md) and `CLAUDE.md`.*

### device file

A file that stands for a device, also called a special file. Its [inode](#inode) has no data blocks. It holds a
type, block or character, and a [device number](#major-and-minor-device-number), and `open`, `read` and `write` on
it are passed to the driver. This is how UNIX makes devices look like files. The terminal here is `/dev/console`.\
*V6: `sys/ken/fio.c:openi`. Here: `fio.rs:openi`. See [note 017](notes/017-files.md).*

### device switch (bdevsw, cdevsw)

Two tables of functions that are the kernel's only connection to its drivers: `bdevsw` for [block
devices](#block-device-and-character-device) and `cdevsw` for character devices. Each row belongs to one driver and
holds its entry points: open, close and [strategy](#strategy-routine) for a block device; open, close, read, write
and a routine for [stty and gtty](#stty-and-gtty) for a character device. The [major device
number](#major-and-minor-device-number) picks the row.\
*V6: `sys/conf.h`. The tables themselves are generated by `sys/conf/mkconf.c`. Here: `conf.rs:bdevsw`, `cdevsw`.*

### directory entry

A directory is a file whose contents are entries of 16 bytes: an [i-number](#i-number) in two bytes, then a name of
up to 14 characters (`DIRSIZ`), padded with zeros. An i-number of zero marks an entry not in use. Programs may read
a directory like any file, but only the kernel writes one.\
*V6: `sys/user.h:u_dent`, `sys/ken/nami.c:namei`. Here: `user.rs:u_dent`. See [note 016](notes/016-namei.md).*

## E

### ELF

The Executable and Linkable Format: the kind of executable file that current toolchains produce, Rust's among them,
and the one this system's [exec](#exec) loads in place of V6's [a.out](#aout). The kernel reads the file header and
the [program headers](#program-header), and ignores the rest.\
*No V6 original. Here: `elf.rs`, `sys1.rs:exec`. See [ADR-0019](adr/0019-elf-executables.md).*

### erase and kill characters

The two editing keys of a V6 terminal. Erase removes the last character typed, and kill discards the line so far.
V6's defaults are `#` and `@`, from the days of printing terminals that could rub nothing out;
[stty](#stty-and-gtty) changes them. They are applied by [canonical input](#canonical-input).\
*V6: `sys/tty.h:CERASE`, `CKILL`; `sys/dmr/tty.c:canon`.*

### error number

How a system call reports that it failed. Kernel code sets `u.u_error` to a small number (`ENOENT`, 2, is "no such
file") and returns. The trap handler then gives the program that number in place of a result, with the processor's
carry flag set to say that it is an error.\
*V6: `sys/user.h`, `sys/ken/trap.c:trap`. Here: `user.rs:u_error`. See [ADR-0013](adr/0013-syscall-convention.md).*

### exception

AArch64's one word for anything that makes the processor stop what it is doing and enter the kernel: a [system
call](#system-call), a fault in the instruction being executed, or an [interrupt](#interrupt) from a device. The
processor records what it interrupted and why, and jumps through the [exception vector](#exception-vector) table.
V6's word for the first two is [trap](#trap).\
*Here: `trap.rs:trap`. See [target-hardware.md](target-hardware.md#23-exceptions-and-the-vector-table).*

### exception level

AArch64's levels of privilege, EL0 to EL3. A higher number may do more. User programs run at EL0 and the kernel at
EL1: these are this system's [user mode and kernel mode](#kernel-mode-and-user-mode). The Pi's firmware starts the
kernel at EL2, and the kernel's first instructions drop to EL1.\
*Here: `boot.s`. See [note 001](notes/001-boot.md), [target-hardware.md](target-hardware.md#22-exception-levels).*

### exception vector

Where the processor jumps when it takes an [exception](#exception). AArch64 has a table of 16 slots, chosen by the
kind of exception and where the processor was, whose address the kernel puts in the register `VBAR_EL1`. The PDP-11
has two words at a fixed low address for each cause, a table V6 generates and the notes call `low.s`.\
*V6: written by `sys/conf/mkconf.c`. Here: `vectors.s:vectors`. See [note 003](notes/003-exception-vectors.md).*

### exec

The system call that replaces the program a process is running with one read from a file. The process stays the
same process, with the same open files and current directory. With [fork](#fork) it is how every program is
started: the [shell](#shell) forks, and the child execs the command.\
*V6: `sys/ken/sys1.c:exec`. Here: `sys1.rs:exec`. See [note 018](notes/018-exec.md).*

### exit

The system call by which a process ends itself. The kernel calls the same function to end a process that a
[signal](#signal) has killed. It closes the process's files, frees its memory, and leaves a [zombie](#zombie) that
holds the exit status until the parent calls [wait](#wait).\
*V6: `sys/ken/sys1.c:exit`, `rexit`. Here: `sys1.rs:exit`. See [note 011](notes/011-fork-exit-wait.md).*

## F

### file descriptor

The small number by which a program names one of its open files. `open`, `creat`, `dup` and `pipe` return one, and
`read`, `write` and `close` take one. It is an index into an array of 15 (`NOFILE`) in the process's
[u area](#u-area), each element pointing at an entry of the [file table](#file-table). By convention 0 is standard
input, 1 standard output and 2 the output for error messages.\
*V6: `sys/user.h:u_ofile`, `sys/ken/fio.c:getf`. Here: `fio.rs:getf`. See [note 017](notes/017-files.md).*

### file table

The kernel's table of open files: 100 entries (`NFILE`), one made by each `open` or `creat` call and two by each
`pipe`. An entry holds the position of the next read or write and a pointer to the [in-core inode](#in-core-inode).
A [file descriptor](#file-descriptor) refers to an entry. After `fork` or `dup` several descriptors share one,
which is why a parent and its child share a position in a file.\
*V6: `sys/file.h`, `sys/ken/fio.c:falloc`. Here: `file.rs`, `fio.rs:falloc`. See [note 017](notes/017-files.md).*

### firmware

The software that starts the Raspberry Pi before any kernel runs. It belongs to the board's graphics processor and
is read from the SD card (`bootcode.bin`, `start.elf`, and the settings file `config.txt`). Its last act is to load
[kernel8.img](#kernel8img) into memory and start the Arm processor there.\
*See [target-hardware.md](target-hardware.md#3-how-the-pi-starts), [note 001](notes/001-boot.md).*

### fork

The system call that creates a process: a copy of the caller, with the same program, the same contents of memory
and the same open files. Both return from the call, with different results so that the program can tell which it
is. Inside the kernel the copy is made by `newproc`.\
*V6: `sys/ken/sys1.c:fork`, `sys/ken/slp.c:newproc`. Here: `sys1.rs:fork`, `slp.rs:newproc`. See
[note 011](notes/011-fork-exit-wait.md), [ADR-0014](adr/0014-hand-built-child-stack.md).*

### free list

How a V6 filesystem records which disk blocks are not in use. The [super block](#super-block) holds up to 100 free
block numbers; the last of them names a block that holds 100 more, and so on in a chain. `alloc` takes a block from
the list and `free` puts one back. Free inodes are found differently: the super block keeps up to 100 free
[i-numbers](#i-number), and `ialloc` refills that by searching the inodes on disk.\
*V6: `sys/ken/alloc.c:alloc`, `free`, `ialloc`. Here: `alloc.rs:alloc`. See [note 014](notes/014-superblock.md).*

### fubyte, subyte, copyin and copyout

The routines through which the kernel reads and writes the memory of a user program: fetch or set one byte
(`fubyte`, `subyte`) or one word (`fuword`, `suword`), or copy a range in or out. Each checks that the address is
one the program itself may use, and reports failure if not. No other kernel code touches user memory, which is what
makes the rule "validate every user pointer" possible to check.\
*V6: `sys/conf/m40.s`. Here: `mmu.rs:fubyte`, `copyin`. See [note 008](notes/008-user-mode.md).*

## G

### generic timer

The timer in each AArch64 core: a counter that only counts up, and a compare value. It interrupts when the counter
reaches that value, and the kernel sets a new one each time to get a steady [clock tick](#clock-tick-and-hz).\
*Here: `timer.rs:restart`. See [target-hardware.md](target-hardware.md#26-the-generic-timer).*

## H

### host test

A test that runs as an ordinary program on the build machine (the "host"), with no emulator. For the kernel, the
same sources are built a second way, with the three files that touch hardware replaced by stand-ins, so its logic
can be tested but its assembly, the real devices and the MMU cannot. `mkfs` has host tests of its own.\
*Here: `kernel/src/tests/`, `kernel/src/host/`. See [ADR-0032](adr/0032-kernel-host-tests.md).*

## I

### i-number

The number of an [inode](#inode) within its filesystem, counting from 1: its place in the list of inodes at the
front of the disk. A [directory entry](#directory-entry) pairs a name with one. The root directory of every
filesystem is number 1 (`ROOTINO`).\
*V6: `sys/param.h:ROOTINO`, `sys/ken/iget.c:iget`. Here: `iget.rs:iaddr`. See [note 015](notes/015-inodes.md).*

### icode

The first user program: a few instructions held inside the kernel, which the kernel copies into process 1 as it
starts up. All they do is `exec` the file `/etc/init`. It is the only user program in the kernel image.\
*V6: `sys/ken/main.c:icode`. Here: `icode.s`. See [ADR-0022](adr/0022-v6-boot-chain.md).*

### idiomatic rewrite

The second pass over translated code: a change that turns a [literal translation](#literal-translation) into the
Rust one would write from scratch, without changing what it does. It is always its own commit, tagged `idiomatic:`,
so that it can be read against the translation it started from.\
*From [ADR-0002](adr/0002-port-by-translation.md). The rules are in [traceability.md](standards/traceability.md).*

### in-core inode

The kernel's working copy of an [inode](#inode) in memory ("in [core](#core)"), made by `iget` when a file is first
used and given up by `iput`. Besides the fields from the disk it holds a count of its users, a lock, and the device
and [i-number](#i-number) it came from. There are 100 (`NINODE`), the limit on files in use at once.\
*V6: `sys/inode.h`, `sys/ken/iget.c:iget`. Here: `inode.rs`, `iget.rs`. See [note 015](notes/015-inodes.md).*

### indirect block

A disk block that holds block numbers, 256 of them, and no file data. An inode has room for eight block numbers. A
file of more than eight blocks is marked "large", and the numbers in its inode then name indirect blocks. The
eighth is doubly indirect: a block of the numbers of indirect blocks.\
*V6: `sys/ken/subr.c:bmap`. Here: `subr.rs:bmap`. See [note 013](notes/013-filesystem-format.md).*

### init

The first program run from a file: process 1, the ancestor of every later process. Its job is to start what a user
first meets on a terminal, and to start it again when it ends: a login in V6, a [shell](#shell) here. The kernel
also gives it every process whose parent has exited, so that someone always collects a [zombie](#zombie).\
*V6: `source/s1/init.c`. Here: `user/src/bin/init.rs`. See [note 019](notes/019-programs.md).*

### inode

The record that describes one file: its type and permission bits (together its *mode*), owner, size, times, count
of [links](#link), and the numbers of its blocks. The file's name is not in it but in a [directory
entry](#directory-entry). On disk an inode is 32 bytes, 16 to a block, in a list after the [super
block](#super-block).\
*V6: `sys/ino.h`. Here: `iget.rs:iread`, `iwrite`. See [note 013](notes/013-filesystem-format.md).*

### interrupt

A device asking for the processor's attention: the clock has ticked, a character has arrived. The processor stops
what it is doing, runs the kernel's handler, and goes back. On the PDP-11 each device has a vector and a priority
of its own. On the Pi every device arrives as the same [exception](#exception), and the kernel asks the [interrupt
controller](#interrupt-controller) which device it was.\
*V6: `sys/conf/m40.s:call`. Here: `vectors.s:call`, `trap.rs:trap`. See [note 004](notes/004-clock-interrupt.md).*

### interrupt controller

The hardware that gathers the interrupt requests of many devices into the processor's one interrupt input, and can
be asked which device is requesting. The Pi 3 has two of Broadcom's, chained, and not the GIC of most Arm boards.\
*Here: `timer.rs:pending`, `uart.rs:pending`. See [target-hardware.md](target-hardware.md#6-interrupts).*

## K

### KERNBASE

The constant `0xffff_ff80_0000_0000`: the difference between a physical address and the virtual address at which
the kernel sees it. The kernel maps physical memory from `KERNBASE` upwards, in the high half of the address space,
and leaves the low half to user programs.\
*No V6 original. Here: `mmu.rs:KERNBASE`, `p2v`. See [ADR-0011](adr/0011-kernel-high-half.md).*

### kernel mode and user mode

The two levels of privilege a UNIX system needs from its processor. In kernel mode, code can execute any
instruction and reach all of memory and every device. In user mode a program can reach only its own memory, and
enters the kernel only by a [trap](#trap) or an [interrupt](#interrupt). On the PDP-11 the mode is a field of the
[processor status word](#processor-status-word). On AArch64 it is the [exception level](#exception-level).\
*V6: the mode bits of `sys/param.h:PS`. Here: EL1 and EL0. See [note 008](notes/008-user-mode.md).*

### kernel stack

The stack the kernel runs on while it works for a process: in a system call, or in an interrupt taken while that
process runs. Each process has one of its own, so that a process can sleep part-way through a system call and carry
on later. In V6 it shares the 1,024 bytes of the [u area](#u-area). Here each process slot has 16 KiB.\
*V6: `sys/param.h:USIZE`. Here: `user.rs:KSTACK`. See [ADR-0008](adr/0008-static-u-areas.md).*

### kernel tables

V6 allocates nothing dynamically. Each kind of object lives in a fixed array whose size is a constant, such as 50
processes (`NPROC`) or 100 open files (`NFILE`), and V6 code holds pointers into these arrays. The Rust code names
an entry by its index, and the constant `NULL`, the largest `usize`, is the index that names nothing.\
*V6: `sys/param.h`. Here: `param.rs`. See [ADR-0009](adr/0009-kernel-tables-atomics-and-indexes.md).*

### kernel8.img

The file the Pi's [firmware](#firmware) loads: the kernel as a raw image, its bytes exactly as they must lie in
memory from physical address `0x80000`, first instruction first. The name is the one the firmware looks for when it
is told the kernel is 64-bit. The image also carries the root filesystem, as a [RAM disk](#ram-disk).\
*Here: built by the `Makefile` as `kernel/kernel8.img`. See [build.md](build.md), [note 001](notes/001-boot.md).*

## L

### lbolt

A V6 kernel variable, the "lightning bolt", that counts [clock ticks](#clock-tick-and-hz) within the current
second. Its address also serves as a [channel](#channel): the clock wakes whoever sleeps on it every four seconds,
so a driver that must try again a little later sleeps there.\
*V6: `sys/systm.h:lbolt`, `sys/ken/clock.c:clock`. Here: `clock.rs:lbolt`.*

### link

A name for a file: a [directory entry](#directory-entry) that refers to its [inode](#inode). A file may have
several, in one directory or in many, all equal. The inode counts them, and the file's blocks are freed when the
last is removed and no process has the file open. The system calls `link` and `unlink` add and remove one.\
*V6: `sys/ken/sys2.c:link`. Here: `sys2.rs:link`, `sys4.rs:unlink`. See [note 021](notes/021-link-mknod.md).*

### Lions' Commentary

John Lions' *Commentary on UNIX 6th Edition, with Source Code*, written at the University of New South Wales in
1976 and 1977: the source of the V6 kernel printed with line numbers, and an explanation of every part of it. The
notes cite it as "Lions" with a line number.\
*See [v6-source.md](v6-source.md#references).*

### literal translation

Rust written to match a V6 C file as closely as the language and the machine allow: the same structure, names and
control flow, so that the two can be read side by side. Each file is translated this way first, in a commit tagged
`translate:` that lists every difference, before any [idiomatic rewrite](#idiomatic-rewrite).\
*From [ADR-0002](adr/0002-port-by-translation.md). The rules are in [traceability.md](standards/traceability.md).*

## M

### major and minor device number

A device is named by one 16-bit number in two halves. The major number, the high byte, says which driver: it is the
row of the [device switch](#device-switch-bdevsw-cdevsw). The minor number, the low byte, is passed to the driver,
which uses it to tell its devices apart: which drive, which terminal line.\
*V6: `sys/conf.h:d_major`, `d_minor`. Here: `conf.rs:major`, `minor`. See [note 017](notes/017-files.md).*

### mkfs

"Make filesystem": the program that writes a new V6 filesystem onto a disk, empty or filled from a [proto
file](#proto-file). Here it runs on the build machine and makes the image of the [RAM disk](#ram-disk).\
*V6: `source/s2/mkfs.c`. Here: `mkfs/src/main.rs`. See [note 013](notes/013-filesystem-format.md).*

### MMU

The memory management unit: the part of the processor that translates every address a program uses (a *virtual*
address) into a place in real memory (a *physical* address), and refuses any access the kernel has not allowed. It
is what gives each process an address space of its own and keeps user programs out of the kernel. The PDP-11's
works by [segmentation registers](#segmentation-register), AArch64's by [page tables](#page-table).\
*Here: `mmu.rs`, `boot.s`. See [note 006](notes/006-mmu.md).*

### mount

To attach the filesystem on another device to a directory of the tree, so that its files appear beneath that
directory. The kernel keeps a table of mounted filesystems (5, `NMOUNT`), and a path lookup that reaches the
mounted-on directory crosses to the root of the mounted filesystem. The filesystem the tree starts from is the
*root filesystem*, on the device `rootdev`.\
*V6: `sys/ken/sys3.c:smount`, `sumount`; `sys/systm.h:mount`; `sys/ken/iget.c:iget`. Here: `conf.rs:rootdev`.*

## N

### namei

The function that turns a path name into an [inode](#inode). It starts at the root directory, or at the current
directory if the path does not begin with `/`, and for each part of the path searches the directory it has reached
and moves to the inode that entry names. An argument says whether the name is to be looked up, created or deleted.\
*V6: `sys/ken/nami.c:namei`. Here: `nami.rs:namei`. See [note 016](notes/016-namei.md).*

### note

One chapter of the project's engineering notebook. The work is done in small *steps*, each teaching one idea, and
each step has a note: the concept, what V6 did, what this system does and why, what was tested, and what was
decided. Notes are numbered in order. They record a step as it was and are not brought up to date afterwards.\
*In [notes/](notes/). How they fit with the other documents is in [README.md](README.md).*

## P

### page table

The structure through which AArch64's [MMU](#mmu) translates addresses. Memory is mapped in *pages* of 4 KiB. A
table is one page of 512 entries, and the tables form a tree, here three levels deep. A final entry gives a page's
physical address and what is allowed: reading, writing, executing, and any use at all by user programs.\
*Here: `mmu.rs:walk`. See [target-hardware.md](target-hardware.md#25-the-mmu-page-tables-and-the-tlb).*

### panic

What the kernel does when it finds its own state impossible, such as a fault in kernel code: it prints a message
and stops the machine. It is for errors in the kernel, never for anything a user program can cause.\
*V6: `sys/ken/prf.c:panic`. Here: `prf.rs:panic`. See [note 002](notes/002-console-printf.md).*

### PDP-11

The 16-bit minicomputer from Digital Equipment Corporation that V6 was written for, in the models 11/40, 11/45 and
11/70. Its 16-bit words, its memory management by [segmentation registers](#segmentation-register), its interrupt
priorities and its devices are assumed all through the V6 source, and none of them carries over to the Pi.\
*See [v6-source.md](v6-source.md#the-pdp-11-enough-to-read-the-kernel),
[ADR-0003](adr/0003-drop-pdp11-specifics.md).*

### pipe

A one-way channel of bytes between processes: what one writes, another reads, in order. The `pipe` system call
returns two [file descriptors](#file-descriptor), one for each end, to be shared out by `fork`. In V6 a pipe is an
inode with no name that holds at most 4,096 bytes. A writer that fills it sleeps until a reader makes room.\
*V6: `sys/ken/pipe.c:pipe`, `readp`, `writep`. Here: `pipe.rs:pipe`. See [note 023](notes/023-pipes.md).*

### PL011

Arm's standard [UART](#uart) design. It is one of the two serial ports in the Pi's chip, and the one this system
uses as its console. Its registers are at physical address `0x3F20_1000`.\
*Here: `uart.rs:UART0`. See [ADR-0005](adr/0005-pl011-console.md).*

### POSIX

The standard, first issued in 1988, for what a UNIX-like system offers its programs. V6 is about 13 years older:
its system calls are POSIX's ancestors, and a program written for one will not run on the other unchanged. POSIX
compatibility is a later goal of this project.\
*See [v6-source.md](v6-source.md#v6-and-posix), [requirements.md](requirements.md).*

### priority

The number that decides which runnable process runs next. In V6 a *lower* number is better. A process running its
own program has a priority of 100 (`PUSER`) or worse, growing worse as it uses the processor. One that slept in the
kernel wakes with the priority it gave `sleep`, which is better than 100, and a sleep at a negative priority cannot
be cut short by a [signal](#signal). The word also means the PDP-11's interrupt level: see [spl](#spl).\
*V6: `sys/param.h`, `sys/ken/slp.c:setpri`. Here: `slp.rs:setpri`. See [note 005](notes/005-processes.md).*

### process

A program in execution: an address space holding the program and its data, the saved registers that say how far it
has got, and the kernel's records of its open files, its owner and its parent. A process is created by
[fork](#fork), changes program with [exec](#exec) and ends with [exit](#exit). Each has a number, its process id.\
*V6: `sys/proc.h`, `sys/user.h`. Here: `proc.rs`, `user.rs`. See [note 005](notes/005-processes.md).*

### process 0

The process the kernel makes by hand as it starts up, which never runs a user program. In V6 it is the swapper: its
loop, `sched`, moves other processes between memory and disk (see [swapping](#swapping)). Its first child is
process 1, which becomes [init](#init).\
*V6: `sys/ken/main.c:main`, `sys/ken/slp.c:sched`. Here: `slp.rs:sched`. See [note 005](notes/005-processes.md).*

### process table (proc)

The array `proc`, with one entry for each of at most 50 processes (`NPROC`). An entry holds what the kernel must
know about a process even when it is not running: its state (runnable, asleep, [zombie](#zombie)), its
[priority](#priority), its process id and its parent's, any [signal](#signal) sent to it, and the
[channel](#channel) it sleeps on. The rest is in its [u area](#u-area).\
*V6: `sys/proc.h`. Here: `proc.rs:Proc`. See [note 005](notes/005-processes.md).*

### processor status word

The PDP-11 register, `PS`, that holds the state of the processor itself: the current and previous mode (kernel or
user), the interrupt priority from 0 to 7, and the condition codes. V6 reads and writes it as memory at `0177776`.\
*V6: `sys/param.h:PS`. See [v6-source.md](v6-source.md#the-processor-status-word-modes-and-priority).*

### program header

An entry in a table near the start of an [ELF](#elf) file that describes one segment of the program: where its
bytes are in the file, the address in memory they belong at, how much memory the segment needs, and whether it may
be written or executed. `exec` loads each one of type `PT_LOAD`.\
*No V6 original. Here: `elf.rs:Phdr`, `phdr`. See [note 018](notes/018-exec.md).*

### proto file

The "prototype" that tells [mkfs](#mkfs) what to put in a new filesystem: its size, then a line for each file and
directory giving its name, type, permissions, owner, and the source of its contents. This system's is `fs/proto`.\
*V6: `source/s2/mkfs.c`. Here: `fs/proto`. See [note 013](notes/013-filesystem-format.md).*

### provisional decision

A [decision record](#decision-record-adr) whose choice an agent made in order to finish a step. It is in force, but
the developer has not yet confirmed it. Design decisions belong to the developer, so such a record is marked
*Provisional* until it is confirmed or changed.\
*From [adr/README.md](adr/README.md), which lists the records and the status of each.*

### ptrace

The system call by which one process controls another, for a debugger. A traced child stops when a signal is sent
to it; its parent can then read and write the child's memory and registers, and let it run on.\
*V6: `sys/ken/sig.c:ptrace`, `procxmt`, `stop`.*

## Q

### QEMU

An emulator: a program that behaves like the hardware, so the kernel can run on the build machine. `make run`
starts its model of the Pi 3 B. It forgives more than the real board: when they disagree, the board is right.\
*See [build.md](build.md), [target-hardware.md](target-hardware.md#9-qemu-and-where-it-differs-from-the-board).*

## R

### RAM disk

A [block device](#block-device-and-character-device) whose blocks are an array in memory and not a real disk. This
system's root filesystem is on one: an image that [mkfs](#mkfs) builds and the kernel carries inside itself.
Whatever is written to it is lost when the machine stops.\
*No V6 original. Here: `rd.rs:rdstrategy`. See [ADR-0016](adr/0016-ram-disk-root.md).*

### Raspberry Pi 3 B+

The machine the system is built for: a computer on one small board, with a Broadcom BCM2837B0 chip holding four Arm
Cortex-A53 processor cores, and 1 GB of memory. The kernel uses one core, one serial port and one timer.\
*See [target-hardware.md](target-hardware.md).*

### raw device

A disk seen as a [character device](#block-device-and-character-device). A read or write on it moves whole blocks
straight between the disk and the program's memory, without passing through the [buffer cache](#buffer-cache). V6
provides it for programs that copy or check a whole disk.\
*V6: `sys/dmr/bio.c:physio`, called from a driver's read and write routines, such as `sys/dmr/rk.c:rkread`.*

### raw mode

A terminal mode in which each character typed is passed to the program at once and unchanged: no waiting for the
end of a line, no erase or kill, no interrupt key. A screen editor needs it. It is the `RAW` bit of the terminal's
flags, set with [stty](#stty-and-gtty), and the opposite of [canonical input](#canonical-input).\
*V6: `sys/tty.h:RAW`, `sys/dmr/tty.c:ttyinput`, `canon`.*

### requirement

A statement of one thing the system shall do. Each has an identifier, the source it came from, a [verification
method](#verification-method), and a status that says whether it is met yet.\
*From [requirements.md](requirements.md).*

## S

### savu, retu and aretu

The three PDP-11 assembly routines V6 builds its [context switch](#context-switch) from. `savu` saves the stack and
frame pointers. `retu` brings in another process's [u area](#u-area) and loads the pair saved there. `aretu` loads
a saved pair without changing process, abandoning the calls made since; it is behind the comment "You are not
expected to understand this". Here one routine, `savu_retu`, saves one context and loads another.\
*V6: `sys/conf/m40.s`. Here: `machine.s:savu_retu`, `user.rs:retu`. See [note 005](notes/005-processes.md),
[ADR-0028](adr/0028-interrupted-sleep-returns.md).*

### SECURITY(V6) and TEMPORARY

Markers in the code's comments. `SECURITY(V6)` marks a flaw that V6 had and a literal translation has kept, to be
fixed in a change of its own. `TEMPORARY` marks a stand-in for something that will be built properly later, and
`SECURITY(TEMPORARY)` a weakness left on purpose for now. Searching for a marker lists what is still open.\
*From [ADR-0025](adr/0025-keep-v6-flaws-marked.md) and [ADR-0012](adr/0012-temporary-shortcuts.md).*

### segmentation register

The PDP-11's means of memory management. An address space is eight segments of up to 8 KB each, and for each
segment a pair of registers says where it starts in physical memory, how long it is, and whether it may be written.
V6's `estabur` works out the values for a process and `sureg` loads them. This system keeps those two names for the
functions that build and load a process's [page table](#page-table).\
*V6: `sys/seg.h`, `sys/ken/main.c:estabur`, `sureg`. Here: `mmu.rs:estabur`. See [note 006](notes/006-mmu.md).*

### set-user-id

A permission bit on an executable file. When the file is run, the process takes the [user
id](#user-id-and-group-id) of the file's owner in place of the caller's, so that a program can do for anyone what
only its owner may do: changing a password, say. Set-group-id does the same for the group.\
*V6: `sys/inode.h:ISUID`, `sys/ken/sys1.c:exec`. Here: `inode.rs:ISUID`, `sys1.rs:exec`.*

### shared text

Processes that run the same program share one read-only copy of its instructions (its "text"), while each has its
own data and stack. V6 keeps a table of the texts in use, 40 at most (`NTEXT`), with a count of the processes
attached to each. `exec` attaches a process to a text and `exit` detaches it.\
*V6: `sys/text.h`, `sys/ken/text.c:xalloc`, `xfree`.*

### shell

The program that reads commands and runs them. For each command it [forks](#fork) a child that [execs](#exec) the
program named, and [waits](#wait) for it to end. It is an ordinary user program and no part of the kernel. This
system's is new, and its language is a small part of the Bourne shell's.\
*V6: `source/s2/sh.c`. Here: `user/src/bin/sh.rs`. See [ADR-0027](adr/0027-bourne-style-scripting.md).*

### signal

The kernel's way of interrupting a process: a small number sent to it, by the kernel after a fault, by the terminal
driver for the interrupt key, or by another process with `kill`. The process acts on it when it next returns to
user mode, or when the signal cuts short its [sleep](#sleep-and-wakeup). By default the process ends. In V6 it may
instead ask for the signal to be ignored, or for a function of its own to be called.\
*V6: `sys/ken/sig.c:psignal`, `issig`, `psig`. Here: `sig.rs:psignal`. See [note 025](notes/025-signals.md).*

### sleep and wakeup

How a process waits inside the kernel. `sleep(chan, pri)` marks the caller as asleep on a [channel](#channel) and
switches to another process. `wakeup(chan)` makes every process asleep on that channel runnable. A woken process
must check that what it waited for is really there, because others may have been woken with it. In this system a
`sleep` that a signal cuts short returns `true`, and its caller must give up.\
*V6: `sys/ken/slp.c:sleep`, `wakeup`. Here: `slp.rs:sleep`. See [ADR-0028](adr/0028-interrupted-sleep-returns.md).*

### spl

"Set priority level": six V6 functions (`spl0`, `spl1`, `spl4` to `spl7`) that set the PDP-11's interrupt priority,
so that devices at or below that level cannot interrupt. The kernel raises it round the few lines that touch data
an interrupt handler also touches, and lowers it afterwards. AArch64 can only mask interrupts or not, so here
`spl0` lets them all in and every other level keeps them all out.\
*V6: `sys/conf/m40.s`. Here: `machine.rs:spl0`, `spl6`, `spl7`. See [ADR-0006](adr/0006-one-interrupt-level.md).*

### sticky bit

A permission bit on an executable file (`ISVTX`) that asks V6 to keep the program's [shared text](#shared-text) in
the swap area when the last process using it has gone, so that the next run of the program starts faster.\
*V6: `sys/inode.h:ISVTX`, `sys/ken/text.c:xfree`.*

### strategy routine

The one function through which the kernel asks the driver of a [block device](#block-device-and-character-device)
to read or write. It is given a buffer that says which block and which direction, starts the transfer or queues it,
and returns at once. When the transfer is complete, usually in its interrupt handler, the driver calls `iodone`.\
*V6: `sys/dmr/rk.c:rkstrategy`, for one. Here: `rd.rs:rdstrategy`. See [note 012](notes/012-buffer-cache.md).*

### stty and gtty

The V6 system calls that set and get a terminal's modes: its speeds, its [erase and kill
characters](#erase-and-kill-characters), and flags such as echo and [raw mode](#raw-mode). Later systems use
`ioctl`.\
*V6: `sys/dmr/tty.c:stty`, `gtty`, `ttystty`.*

### super block

Block 1 of a filesystem: the record that describes the whole. It holds the filesystem's size, the number of blocks
given to inodes, the head of the [free list](#free-list) of blocks, and a store of free [i-numbers](#i-number). The
kernel keeps the super block of each mounted filesystem in memory, and `sync` writes it back.\
*V6: `sys/filsys.h`, `sys/ken/alloc.c:iinit`. Here: `filsys.rs:Filsys`. See [note 014](notes/014-superblock.md).*

### super-user

The user whose [user id](#user-id-and-group-id) is 0, also called root. File permissions do not stop the
super-user, and some system calls are allowed to nobody else. Kernel code asks with `suser()`.\
*V6: `sys/ken/fio.c:suser`, `access`. Here: `fio.rs:suser`, `access`.*

### svc

The AArch64 instruction ("supervisor call") with which a user program makes a [system call](#system-call). It
causes an [exception](#exception) into the kernel, which is told the number written in the instruction; here that
is V6's number for the call. The PDP-11's equivalent is the `trap` instruction, which V6's assembler spells `sys`.\
*Here: `trap.rs:trap`, `user/src/lib.rs:sys`. See [ADR-0013](adr/0013-syscall-convention.md).*

### swapping

V6's answer to having more processes than memory: a whole process is written out to a reserved area of disk and
read back when its turn comes. This system has the memory not to, and leaves out the V6 code for it.\
*V6: `sys/ken/slp.c:sched`, `sys/dmr/bio.c:swap`. Left out here: [ADR-0004](adr/0004-no-swapping.md).*

### system call

A request from a user program to the kernel: open a file, create a process. The program executes a trapping
instruction ([svc](#svc) here). The kernel looks the call's number up in the table `sysent`, which gives the
function to call and how many arguments it takes, runs it, and returns a result or an [error
number](#error-number). The table has 64 rows, of which V6 uses 43.\
*V6: `sys/ken/sysent.c`, `sys/ken/trap.c:trap`. Here: `sysent.rs:sysent`. See [note 008](notes/008-user-mode.md).*

## T

### tenet

One of the project's three principles: simplicity, traceability to V6, and security. They are not ranked. When two
conflict, the question goes to the developer and the answer becomes a [decision record](#decision-record-adr).\
*From [TENETS.md](../TENETS.md).*

### text, data, bss and stack

The four parts of a running program's memory. *Text* is its instructions, which are read-only. *Data* is its
variables that start with a value. *Bss* is its variables that start as zero, so the executable file records only
how much there is. The *stack* holds the local variables and return addresses of the function calls in progress,
and grows downwards from the top of the address space.\
*V6: `sys/ken/sys1.c:exec`, `sys/ken/main.c:estabur`. Here: `sys1.rs:exec`. See [note 018](notes/018-exec.md).*

### TLB

The translation lookaside buffer: the processor's cache of recent address translations, which saves it from walking
the [page tables](#page-table) on every access. The processor does not notice when the kernel changes a table, so
the kernel must tell it to forget, with a `tlbi` instruction.\
*Here: `machine.rs:loadvm`, `boot.s`. See [note 006](notes/006-mmu.md).*

### traceability

The project's second [tenet](#tenet): every piece of Rust can be traced to the V6 code it came from. A kernel file
keeps its V6 file's name, each translated item names its origin in a comment (`V6: sys/ken/slp.c:sleep`), and a
[literal translation](#literal-translation) is committed before any rewrite.\
*From [TENETS.md](../TENETS.md). The rules are in [traceability.md](standards/traceability.md).*

### trap

V6's word for an entry to the kernel caused by the running program itself: a [system call](#system-call), or a
fault such as a bad address. It is also the kernel function they all arrive at, which carries out the call or turns
the fault into a [signal](#signal). AArch64 calls these synchronous [exceptions](#exception).\
*V6: `sys/ken/trap.c:trap`. Here: `trap.rs:trap`. See [note 003](notes/003-exception-vectors.md).*

### trap frame

The registers of the interrupted program, saved on the [kernel stack](#kernel-stack) on the way into the kernel and
restored on the way out. A system call finds its arguments there and leaves its result there: changing a saved
register is how the kernel changes what the program sees when it resumes.\
*V6: `sys/reg.h`, `sys/user.h:u_ar0`. Here: `trap.rs:Frame`. See [note 003](notes/003-exception-vectors.md).*

### TTBR0 and TTBR1

The two AArch64 registers, `TTBR0_EL1` and `TTBR1_EL1`, that hold the address of the root [page table](#page-table)
for the low half and for the high half of the address space. The kernel is in the high half, which is the same in
every process. Each process has a low half of its own, so a process switch changes only `TTBR0_EL1`.\
*Here: `machine.rs:loadvm`, `boot.s`. See [ADR-0011](adr/0011-kernel-high-half.md), [note 006](notes/006-mmu.md).*

### tty

A terminal, from "teletype". It is also V6's name for the code and the structure that all terminal drivers share:
queues of characters in and out ([clists](#clist)), echo, [canonical input](#canonical-input), and the modes that
`stty` sets. A device driver such as `kl.c` moves characters to and from the hardware, and `tty.c` does the rest.\
*V6: `sys/dmr/tty.c`, `sys/dmr/kl.c`. Here: `tty.rs`, `uart.rs`. See [note 009](notes/009-console-input.md).*

## U

### u area

The data about a process that the kernel needs only while that process is running: its open files, current
directory and user ids, the arguments and error of the system call in progress, and its saved registers. V6 code
calls it `u`, and maps the running process's copy at one fixed address. This system has one for each slot of the
process table, and a function `u()` that returns the current one.\
*V6: `sys/user.h`. Here: `user.rs:User`, `u`. See [ADR-0008](adr/0008-static-u-areas.md).*

### UART

A universal asynchronous receiver/transmitter: the device at each end of a serial line, turning bytes into bits on
a wire and back. The system's terminal is a serial line, and the Pi's end of it is the [PL011](#pl011).\
*Here: `uart.rs`. See [note 002](notes/002-console-printf.md), [note 009](notes/009-console-input.md).*

### UNIX V6

The Sixth Edition of UNIX, released by Bell Laboratories in 1975 for the [PDP-11](#pdp-11): the system this one is
translated from. Its kernel is under 10,000 lines of C, small enough for one person to read all of. The source is
in the repository unchanged: `sys/` is the kernel and `source/` the programs.\
*See [v6-source.md](v6-source.md), [ADR-0002](adr/0002-port-by-translation.md).*

### user id and group id

Small numbers, a byte each in V6, that say whom a process is acting for and who owns a file. The kernel compares
them with a file's owner and permission bits to decide whether an access is allowed. A process has a *real* id (who
started it) and an *effective* id (whose permissions it has), which differ under [set-user-id](#set-user-id). User
id 0 is the [super-user](#super-user).\
*V6: `sys/user.h:u_uid`, `u_ruid`; `sys/ken/fio.c:access`. Here: `user.rs:u_uid`, `fio.rs:access`.*

## V

### verification method

How a requirement is shown to be met. The requirements name one of four for each: *test* (a scripted run with a
known result), *demonstration* (operating the system and watching it), *inspection* (reading the code or the
documents), or *analysis* (reasoning or measurement).\
*From [requirements.md](requirements.md).*

## W

### W^X

"Write xor execute": no memory is ever both writable and executable, so that data a program has been tricked into
writing cannot then be run as code. It holds for the kernel's own memory and for every user program.\
*No V6 original. Here: `mmu.rs:protect`, `sys1.rs:exec`. See [security.md](standards/security.md).*

### wait

The system call by which a parent collects a child that has ended. It sleeps until one of the caller's children is
a [zombie](#zombie), then returns its process id and exit status and frees its process table entry.\
*V6: `sys/ken/sys1.c:wait`. Here: `sys1.rs:wait`. See [note 011](notes/011-fork-exit-wait.md).*

### waiver

A recorded choice not to meet a tenet or a requirement for the time being. Each has a decision record that gives
the reason and the condition that ends it, and is listed with the requirements.\
*From [requirements.md](requirements.md) and [security.md](standards/security.md).*

## X

### xv6

A teaching kernel from MIT: V6's design written again in modern C for a current processor. Some decision records
cite it as a model, since it has already answered many of the questions of moving V6 to a modern machine.\
*See [v6-source.md](v6-source.md#references).*

## Z

### zombie

A process that has [exited](#exit) and whose parent has not yet called [wait](#wait). Its memory and open files are
gone. Its entry in the process table and its exit status remain until the parent collects them. A process whose
parent has already gone is given to [init](#init), which collects it.\
*V6: `sys/proc.h:SZOMB`, `sys/ken/sys1.c:exit`. Here: `sys1.rs:exit`. See [note 011](notes/011-fork-exit-wait.md).*
