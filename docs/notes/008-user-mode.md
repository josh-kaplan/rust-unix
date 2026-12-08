# 008: The first user process — user mode, system calls and `write`

**Step:** a program runs in user mode, in its own address space, and asks the kernel to print a line.

**Files:** `user/` (new crate), `kernel/src/mmu.rs`, `trap.rs`, `sysent.rs`, `sys2.rs`, `machine.s`, `vectors.s`,
`slp.rs`, `user.rs`, `main.rs`, `kernel/Makefile`.

## The idea

Everything so far ran with full privilege. A **user process** runs with almost none: it can compute, and touch the
memory the kernel mapped for it, and nothing else. It cannot reach a device, another process, or the kernel. For
anything beyond computing it must ask, and the only way to ask is to trap into the kernel on purpose: a **system
call**. The kernel then acts on its behalf, after checking that the request is one this process is allowed to make.

This is the boundary the whole security model stands on. On one side, code we trust; on the other, code we assume is
hostile. Everything that crosses must be checked by the trusted side.

Three mechanisms make it up:

1. a way **down** into user mode,
2. a way **back up**, the system call trap,
3. a rule for **user pointers**, since a system call's arguments are addresses chosen by the untrusted side.

## How V6 did it

### The first process (`sys/ken/main.c`)

Every V6 process is a copy of another, made by `fork`. That needs a first one, built by hand:

```c
if(newproc()) {                        /* in the child, process 1: */
    expand(USIZE+1);                   /* get memory: u area + 1 block of 64 bytes */
    estabur(0, 1, 0, 0);               /* map: no text, 1 block of data, no stack */
    copyout(icode, 0, sizeof icode);   /* copy a tiny program to user address 0 */
    return;
}
sched();                               /* the parent, process 0, becomes the swapper */
```

`icode` is eleven words of machine code written out in octal. It does one thing: `exec("/etc/init")`. `main`'s
`return` goes back to the assembly that called it (`m40.s:start`), which pushes a user-mode status word and a pc of 0
onto the stack and executes `rtt`, return from trap. The CPU is now in user mode at address 0. Nothing ever trapped;
the kernel forged the "saved state" and returned to it.

### The system call (`sys/ken/trap.c`, case `6+USER`)

A user program executes `sys write; buf; count`. `sys` is the PDP-11's `trap` instruction, and its low 6 bits are the
call number. The arguments are *words in the program text after the instruction*, plus `r0` for the file descriptor.

`trap()`:

1. clears `u.u_error`, and the carry bit in the user's saved status (`EBIT`);
2. reads the instruction that trapped back out of user memory (`fuiword(pc-2)`) to get the number, and indexes
   `sysent[]`, a table of (argument count, handler) pairs;
3. copies that many argument words from user memory into `u.u_arg[]`, stepping the saved pc past them;
4. calls the handler, which finds its arguments in `u.u_arg[]` and the saved registers (`u.u_ar0[R0]`), and returns
   results by writing the saved `r0`;
5. if `u.u_error` is set, sets the carry bit in the saved status and puts the error number in the saved `r0`.

The C library's stub tests the carry bit after the trap. That is where `errno` comes from.

### User pointers (`sys/conf/m40.s:fubyte`, `subyte`, `fuword`, `suword`)

The PDP-11 has instructions to move a word between the *previous* mode's address space and the current one (`mfpi`,
`mtpi`). `fubyte(addr)`, "fetch user byte", uses one, so the access goes through the **user's** segmentation
registers: an address the user may not touch faults exactly as it would for the user. Before trying, the routine
puts a recovery address in `nofault`; the trap handler sees `nofault` set and resumes there instead of panicking, and
`fubyte` returns −1.

So V6's kernel never dereferences a user pointer directly. It always goes through these few routines. That
discipline is the important part, and we keep it.

### Preemption (`sys/conf/m40.s:call`)

On the way back to user mode from any trap or interrupt, the assembly checks `runrun` and calls `swtch()` if it is
set. This is the only place a V6 process loses the CPU involuntarily, and it only happens when returning to *user*
mode.

## How we do it

### The user program (`user/`)

A separate `no_std` Rust crate, linked at address 0 by `user/link.ld`. The Makefile builds it to a flat binary,
`user/init.bin`, and the kernel includes those bytes as `icode` (`main.rs`). Today it is 57 bytes: call `write`,
then spin, which is what V6's `icode` does if its `exec` fails (`br .`).

For now a program is one read-only, executable lump and can have **no writable globals**; its only writable memory
is its stack. `user/link.ld` enforces this at link time. The restriction goes when there is an executable file
format and `exec`.

### The address space (`mmu.rs:estabur`, `sureg`)

`estabur(text, ns)` builds a page table for the running process:

| User addresses | Contents | Permissions |
|---|---|---|
| 0 upwards | the program image | read-only, executable in user mode only |
| below `USTACK` (1 GiB), 4 pages | stack | read/write, never executable |
| everything else | nothing | faults |

It allocates pages from `coremap`, including the pages for the table itself. A user table has three levels and uses
4 KiB pages at the bottom, where the kernel's own map stops at 2 MiB blocks. `walk()` is the software version of
what the CPU does on every access: index level 1, follow the pointer, index level 2, follow, index level 3.

V6's `estabur` only *computes* segment register values; callers allocate with `expand` and fill with `copyout`.
Ours does all three, because it cannot use `copyout` to fill pages it is mapping read-only.

`sureg()` is V6's `sureg`: make the running process's user memory current. V6 copies sixteen values into
segmentation registers. We write one register, `TTBR0_EL1`, and flush the TLB. `swtch` calls it after every
process switch, where V6 does (that line had been left out of `swtch` until now).

The page table's address is kept in `u.u_pgtbl`, which takes the place of V6's `u_uisa[16]` and `u_uisd[16]`.

### Down: `machine.s:to_user`

`to_user(pc, usp, ksp)` sets the "return" address, the user stack pointer and a saved state of 0 (user mode,
interrupts on), **clears every general register** so no kernel value leaks, and executes `eret`. It also resets
the kernel stack pointer to the top of the process's kernel stack: from now on the kernel stack is empty whenever
the process is in user mode, and each trap starts at its top.

Process 1 is created by `kproc(init)` (TEMPORARY, for want of `newproc`) and starts in the kernel function
`main.rs:init`, which is V6's `if(newproc()) { ... }` body: `estabur`, then `to_user`.

### Up: the system call

The user side (`user/src/main.rs:write`):

```
svc #4           4 is V6's number for write
```

with the file descriptor in `x0` (V6: `r0`), the buffer address in `x1`, the count in `x2`. Result in `x0`, carry
flag set on error.

The kernel side is `trap()`, now a translation of V6's system call case. Two things are simpler than in V6:

- **The call number.** V6 must read the trapping instruction out of user memory. AArch64 puts the number from the
  `svc` instruction in the syndrome register, which `trap` already has.
- **The arguments.** V6 reads them from the program text. Ours arrive in registers, already saved in the trap
  frame, and `trap` copies them to `u.u_arg[]` from there.

The error convention is V6's exactly: the carry flag is bit 29 of the saved state where V6's is bit 0, and `EBIT`
is defined accordingly.

Handlers take a `&mut Frame` where V6's take nothing and use `u.u_ar0`. That avoids storing a raw pointer to the
frame in the `u` area.

`vectors.s` now saves and restores the user stack pointer (`SP_EL0`) in the frame, and masks interrupts before
restoring registers on the way out, because system calls run with interrupts enabled (as V6's do).

### User pointers: `mmu.rs:fubyte`, `subyte`

Same names, same contract (−1 on a bad address), different mechanism. V6 tries the access and catches the fault. We
**check first**: look the address up in the process's own page table, require that the entry exists, is marked
user-accessible, and (for `subyte`) is writable, then touch the byte through the *kernel's* mapping of that
physical page.

It is slower, a table walk per byte, and it is easy to see that it is right: there is no fault-recovery path, and a
kernel address can never pass, because kernel memory is not in a user page table at all.

### `write` (`sys2.rs`) — TEMPORARY

It prints to the console whatever the file descriptor is. In V6 the path is `write` → `rdwr` → `getf` (file table)
→ `writei` (inode) → `cdevsw` (device switch) → `klwrite` → `ttwrite` → `cpass` (one `fubyte` per character). None
of those layers exist. The interface is the real one, so user programs will not change when they arrive.

### Preemption

`trap()` ends with V6's `runrun` check (from `m40.s:call`), in Rust. `setpri` is now translated and called at the
end of every system call, as in V6. The kernel-only demo process still prints every four seconds while the user
program spins in an infinite loop, which shows the check working: the user program never offers to give up the CPU.

## What a user fault does — TEMPORARY

V6 turns a user fault into a signal, which by default kills the process and writes a core file. With no signals and
no `exit`, `trap` prints `pid N: fault, ...`, marks the process `SZOMB`, and never runs it again. The point that
matters is already true: **a user fault does not stop the kernel.**

## What was tested

In QEMU. The committed kernel prints `hello from user mode`; the monitor shows the CPU at EL0, pc 4 (the `b .`);
and `proc 2: time = N` keeps appearing.

With a temporary hostile user program (not committed):

| Test | Result |
|---|---|
| `write` of 0 bytes and of 2 bytes | returns 0 and 2 |
| `write` from a kernel address | error 106 (`EFAULT`), carry set |
| `write` from an unmapped user address | `EFAULT` |
| `write` with a count of 2^64−1 near the top of the stack | stops at the end of the mapping, `EFAULT` |
| system call 63 (does not exist) | error 100, carry set |
| `write` from a buffer on the stack | works |
| read kernel memory directly | process stopped, kernel continues |
| write to its own code | process stopped, kernel continues |
| a privileged instruction | process stopped, kernel continues |
| jump into its own stack | process stopped, kernel continues |

**Not tested:** real hardware; more than one user process (there is no way to make a second).

## Decisions and open questions

- **Provisional, developer to confirm: the system call convention** (`svc #n`, V6 numbers, `x0` as `r0`, carry on
  error). It keeps `trap` and the handlers close to V6. The alternative is the Linux convention (number in `x8`,
  negative return for errors), which would matter only if we ever wanted to run programs built for Linux, and their
  call numbers differ from V6's anyway.
- **Decided here: check-then-access for user pointers**, not try-and-catch.
- **Decided here: user programs are built softfloat too.** The kernel traps FP/SIMD use in user mode and has no code
  to save those registers on a process switch.
- **Open: running out of memory panics** (`mmu.rs:palloc`). Acceptable only while the single caller is the creation
  of the first process at boot. `exec` and `fork` need it to be an error.
- **Open: nothing frees a process's memory.** That comes with `exit`.
- **Security: address 0 is mapped in user programs**, as in V6, so a null pointer dereference in a user program
  reads its own code instead of faulting. Moving user programs up one page would catch them.
- **Security: no address-space identifiers.** Every process switch flushes the whole TLB. Correct and simple; slow.
