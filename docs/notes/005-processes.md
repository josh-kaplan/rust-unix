# 005: Processes, part 1 — the context switch, sleep and wakeup

**Step:** the kernel can run several processes, switch between them, put one to sleep until an event, and wake it.
The processes are kernel-only for now: there is no user mode and no memory management.

**Files:** `kernel/src/slp.rs` (from `sys/ken/slp.c`), `kernel/src/proc.rs` (`sys/proc.h`), `kernel/src/user.rs`
(`sys/user.h`), `kernel/src/machine.s` and `machine.rs` (`sys/conf/m40.s`), `kernel/src/main.rs`, `kernel/src/clock.rs`.

## The idea

A **process** is a program in the middle of running. To stop one and continue it later, the kernel must keep
everything that "in the middle of running" means. Most of that is memory, which just stays where it is. The part
that does not stay is the CPU's registers, and above all the **stack pointer**, because the stack records the chain
of function calls the process is in the middle of.

So each process gets its own kernel stack, and a **context switch** is, at heart, one operation: save this stack
pointer, load that one. After it, the CPU is in the middle of a different chain of function calls. When it returns,
it returns into the other process's code. Nothing else is needed to make one CPU look like many.

Two more ideas complete the picture:

- **`sleep(chan, pri)`**: "I cannot continue until something happens. Run someone else." `chan` is any number that
  the sleeper and the waker agree on. By convention it is the address of the thing being waited for.
- **`wakeup(chan)`**: "that thing happened". Every process sleeping on `chan` becomes runnable. There is no queue
  and no record of who is waiting for what: `wakeup` scans the whole process table. This is the core of V6's
  simplicity. It is also why every sleeper must re-check its condition on waking: it may have been woken along with
  others, and one of them may have got there first.

## How V6 did it

### Two structures per process

- **`struct proc`** (`sys/proc.h`), in the array `proc[NPROC]`. Small, always in memory: state (`p_stat`), priority
  (`p_pri`), the channel it sleeps on (`p_wchan`), its id, and where its image is.
- **`struct user`** (`sys/user.h`), the "u area": everything else, *plus the process's kernel stack*, in one 1024-byte
  block. It is split from `proc` so that it can be swapped out to disk with the process.

### The `u` trick

There is one variable `u`, and the kernel uses it everywhere: `u.u_error`, `u.u_procp`. It always means "the
running process's u area". V6 does this with the memory-management hardware. `u` sits at a fixed kernel virtual
address (`0140000`), and segmentation register `KISA6` decides which physical memory that address reaches. Changing
process means writing one register: `u`, and the stack inside it, are now a different process's.

### `savu` and `retu` (`sys/conf/m40.s`)

- `savu(u.u_rsav)` stores `sp` and `r5` (the frame pointer) into the u area. Two words: that is the entire saved
  context. The PDP-11 C compiler saves the other registers on the stack at the start of every function, so they are
  already safe.
- `retu(addr)` writes `addr` to `KISA6`, which swaps in another u area, and loads `sp` and `r5` from *its*
  `u.u_rsav`.

### `swtch` (`sys/ken/slp.c`)

```
savu(u.u_rsav);              remember where the caller is
retu(proc[0].p_addr);        move to process 0's stack
loop: search proc[] for the runnable (SRUN) process with the best priority,
      starting after the one chosen last time; if none, idle() and search again
retu(rp->p_addr);            become that process
return(1);                   ...and this return happens on ITS stack
```

That last line is the heart of it. `swtch` is entered by one process and returns in another. The `return` pops a
return address from whichever stack `sp` now points into, so it goes back to wherever the *new* process called
`swtch` from, long ago. From each process's point of view, it called `swtch()` and, some time later, `swtch()`
returned.

The search runs on process 0's stack because the caller's own u area may be about to vanish (swapped out, or the
process is exiting).

### "You are not expected to understand this"

The famous comment sits on these lines in `swtch`:

```c
if(rp->p_flag&SSWAP) {
    rp->p_flag =& ~SSWAP;
    aretu(u.u_ssav);
}
```

It handles a process that was swapped out part-way through growing or forking. Such a process saved a *second*
context (`u_ssav`) earlier, and must resume from that one, not from `u_rsav`. `aretu` loads `sp` and `r5` from it,
so the `return(1)` that follows returns not from `swtch` but from the function that did `savu(u.u_ssav)`. It works
only because of exactly how the PDP-11 compiler lays out stack frames. Ritchie later wrote that the comment was
meant in the spirit of "this won't be on the exam", and also that the code was, in fact, a bug waiting to happen on
other machines. **We do not have this code: it exists only for swapping.**

## How we do it

### `u` is a function, and there is one u area per slot

Decision (developer, recorded in `CLAUDE.md`): no fixed-address remapping. `user.rs` has a static array `U[NPROC]`, where
`U[i]` belongs to `proc[i]` and contains that process's 16 KiB kernel stack. A variable `curu` says which one is
current, and `u()` returns it. So V6's `u.u_procp` reads as `u().u_procp`.

`curu` is our `KISA6`. `retu` changes it at the same point where V6 writes the register.

*What this costs.* V6 can copy a u area to make a new process, stack and all, because the copy will appear at the
same address and every pointer into the stack stays valid. That is how `newproc` (fork) works: the child is a copy
of the parent, frozen inside the same call to `newproc`, and "returns" from it with a different value. Our stacks
live at different addresses, so a copied stack would be full of pointers into the parent's. `newproc` will instead
have to *build* the child's kernel stack so that it looks as if the child had just entered the kernel, which is what
xv6 does. This is the main thing given up by choosing the simpler layout.

### One routine instead of `savu` and `retu`

`machine.s:savu_retu(save, load)` saves the current context and loads another in a single call.

They cannot stay separate in Rust. V6's `swtch` calls `savu`, keeps running, and changes `sp` underneath itself in
the middle of a C function. That depends on knowing exactly what the compiler keeps in registers and on the stack. A
modern optimising compiler gives no such promise, and code like that is undefined behaviour in Rust.

Combined, it is sound, because from the compiler's side it is an ordinary function call that takes a while to
return. The calling convention already says what a function call may destroy (`x0` to `x18`) and what it must
preserve (`x19` to `x28`, the frame pointer `x29`). So the saved context is those, plus the return address `x30`
and `sp`: 13 words where V6 has 2.

### `swtch` without the hop to process 0

Since the save and the switch are one call, `swtch` runs its search on the *caller's* stack and switches once at the
end. V6's reason for searching on process 0's stack was that the caller's u area might disappear. Ours cannot: it is
a static array.

If the chosen process is the caller itself, `savu_retu` saves and reloads the same context and returns at once.

Idling works the same way as V6: if nothing is runnable, `swtch` calls `idle()` and searches again. It is not a
separate "idle process". Whoever went to sleep last is the one sitting in that loop, on its own stack, until an
interrupt makes somebody runnable.

### What a brand-new process looks like

With no `newproc` yet, `slp.rs:kproc` (marked TEMPORARY) makes a kernel process the only way available: it fills in a
saved context by hand (`user.rs:fresh`) with `sp` at the top of the new stack and the return address set to the
function to run. The first `savu_retu` into it "returns" into that function. It starts with interrupts masked,
because `retu` masks them around the switch and the new process has no earlier `retu` call to return to and unmask.
Hence the `spl0()` at the top of `demo`.

### Priority levels

`spl0()` unmasks IRQs; `spl6()` and `spl7()` mask them (developer decision: one level). V6 code saves and restores the
level with `s = PS->integ; ... PS->integ = s;`, which is `getps()` and `setps(s)` here. `idle()` now does what V6's
does: allow interrupts for the wait, then restore.

### The kernel is not preemptive

Worth noticing: nothing forces a process off the CPU. The clock interrupt sets `runrun` when someone more deserving
is ready, but V6 only *acts* on `runrun` when returning to **user** mode (`m40.s:call`). Code running in the kernel
keeps the CPU until it calls `sleep`. This is what lets V6 get away with almost no locking: kernel code only has to
protect itself against interrupt handlers (with `spl`), never against other processes. Our demo processes give up
the CPU only by sleeping.

## What changed in translation

| V6 | Rust | Why |
|---|---|---|
| `u.x` | `u().x` | Developer decision: static u areas. |
| `savu(...)`, `retu(...)` separately | `retu(i)`, which calls `savu_retu` | Language: soundness (above). |
| Search on process 0's stack | Search on the caller's stack | Follows from the line above. |
| `aretu(u.u_ssav)`, `SSWAP` | Dropped | Swapping. |
| `SLOAD` tests in `swtch` and `setrun` | Dropped | Swapping: every process is always in core. |
| `runin`, and `runout` wakeup in `setrun` | Dropped | Swapping. |
| `sched()`: 75 lines | 4 lines: sleep on `runout` forever | Swapping. Process 0 has no work left. |
| `issig()` checks and `psig:` in `sleep` | Comments | Signals are not translated yet. |
| `sureg()` after `retu` | Dropped for now | No user memory to map yet. Returns with the MMU. |
| `swtch` returns 1 | Returns nothing | The value exists for `newproc`'s trick, which we cannot use. |
| `struct proc *` | Index into `proc[]` | Language: avoids raw pointers into a static. |
| `p_addr`, `p_size`, `p_textp` | Left out of `Proc` | Memory image and shared text; they return with memory. |
| `chan` is an `int` holding an address | `usize`, made with `chan(&x)` | Width; pointers are 64 bits. |
| Plain globals and struct fields | Atomics | Language: shared with interrupt handlers without `unsafe`. |
| `char`/`int` fields | `p_pri`, `p_time`, `p_cpu`, `p_nice` stay 8-bit (their arithmetic depends on it); ids and `p_wchan` widen to `usize` | Width rule. |

No `SECURITY(V6)` markers in this step.

## Measurements

Code lines only.

| | V6 C | Rust |
|---|---|---|
| `sleep`, `wakeup`, `setrun` | 60 | } |
| `sched` | 75 | } 99 (`slp.rs` without `kproc`) |
| `swtch` | 41 | } |
| `proc.h` | 30 | 45 (`proc.rs`) |
| `savu`, `retu` in assembly | 21 | 20 (`machine.s`) |

176 lines of C became 99 of Rust, but almost all of that is the 71 lines of swapping removed from `sched`. Like for
like, the Rust is slightly longer, mostly from `.load(Relaxed)` and `.store(.., Relaxed)`. `user.rs` (57 lines) has
no fair comparison yet: it holds 2 of `user.h`'s 40 fields plus the machinery V6 gets from the MMU.

## What was tested

In QEMU:

- The committed kernel: process 0 sleeps in `sched`, and processes 1 and 2 each print `proc N: time = T` every four
  seconds when `clock` does `wakeup(&lbolt)`. Ran for 60 seconds, still correct at `time = 60`. That covers a first
  switch into a fresh process, switches between sleeping processes, wakeup from an interrupt handler, one wakeup
  waking two sleepers, and idling inside `swtch`.
- With temporary code (not committed): process 2 sleeping at priority −50 and process 1 at 90. Process 2 printed
  first each time, so the priority search works.
- **Not tested:** real hardware; kernel stack overflow (see below); more than three processes.

## Decisions and open questions

- **Developer decisions used here:** static u areas, no swapping, one interrupt level, processes before memory. All in
  `CLAUDE.md`.
- **Provisional, developer to confirm: atomics for kernel globals.** `proc[i].p_stat.store(SRUN, Relaxed)` is noisier
  than `p->p_stat = SRUN`, but needs no `unsafe` and is sound when an interrupt handler changes the table under
  running code. The alternative is a wrapper that hands out plain mutable access on the argument "one core, and we
  mask interrupts where it matters", which reads better and puts the soundness burden on us.
- **Process 0 runs on the boot stack** from `link.ld`, so `U[0]`'s stack is unused. Harmless, slightly wasteful.
- **Security: no guard below kernel stacks.** A process that overflows its 16 KiB stack silently overwrites the u
  area before it in the array. V6 has the same exposure with a 1 KiB u area. With the MMU on, an unmapped guard page
  under each stack turns this into a clean fault. Fix in the memory step.
- **Next (memory):** the MMU, then `newproc`, `sureg`'s replacement and user mode.
