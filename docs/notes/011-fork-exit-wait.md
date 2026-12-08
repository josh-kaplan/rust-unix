# 011: fork, exit and wait — processes that come and go

**Step:** a process can make a copy of itself, end, and collect the status of a child that ended. Until now there
were exactly two processes, both made at boot and both immortal. The shell now runs every command in a child
process, as V6's does.

**Files:** `kernel/src/sys1.rs` (new), `kernel/src/slp.rs` (`newproc`), `kernel/src/mmu.rs` (`copyvm`, `freevm`),
`kernel/src/user.rs` (`fresh`), `kernel/src/vectors.s` (`forkret`), `kernel/src/trap.rs`, `kernel/src/main.rs`,
`kernel/src/sysent.rs`, `kernel/src/sys4.rs` (`getpid`), `user/src/main.rs`.

## The idea

UNIX has one way to make a process: **fork**. It takes no arguments and makes a copy of the caller: same memory
contents, same registers, same place in the program. Both copies return from the same call, and the only difference
is the value returned. Starting a *different* program is a separate call, `exec`, which replaces the memory of the
process that calls it. Splitting "new process" from "new program" is what lets a shell set things up for a command
(redirect its output, say) in the child, between the two calls, with ordinary code.

A process ends with **exit**, but it cannot completely clean up after itself: it is still running on its own
kernel stack while it does so, and its parent may want to know how it ended. So it frees what it can and becomes a
**zombie**: a proc table entry holding an exit status and nothing else. The parent's **wait** collects the status
and frees the entry. If the parent has already gone, the child is handed to process 1, `init`, which is why init
must wait in a loop for as long as the system runs.

## How V6 did it

**`sys/ken/slp.c:newproc`** (Lions 1826) does the copying:

1. Pick a process id: bump `mpid` and scan the table to make sure nobody has it.
2. Find a free `proc` slot and copy the parent's entry into it.
3. `savu(u.u_rsav)`: save the parent's stack pointer in the u area.
4. Allocate memory the size of the parent and copy the whole image with `copyseg`, 64 bytes at a time. (If there is
   no memory, swap the parent out to disk instead; the copy on disk becomes the child.)
5. Return 0.

The image includes the u area, and the u area includes the kernel stack and the `u_rsav` saved a moment ago. So
the child has a copy of the parent's kernel stack, frozen in the middle of `newproc`. When `swtch` first picks the
child, it does `retu` on that copy and returns **1**, and because the stack is the parent's, that return goes to
`newproc`'s caller. Hence the comment that the child "appears to have started executing in the same call to newproc
as the parent", and the idiom `if(newproc()) { /* child */ }`. One call, two returns.

This only works because every process's u area is mapped at the *same* kernel address. The saved stack pointer and
every frame pointer on the copied stack are addresses, and they are still right in the copy.

**`sys1.c:fork`** (Lions 3322) checks there is a free slot, calls `newproc`, and sets up return values. V6 tells
the two processes apart with the program counter: the child returns to the instruction after the trap, with the
*parent's* pid in `r0`; the parent has `u.u_ar0[R7] =+ 2`, so it skips one instruction, and gets the child's pid.
The C library stub puts a branch in that one-instruction gap.

**`sys1.c:exit`** (Lions 3219) ignores signals, closes files, saves the u area in a block on the swap device (the
u area is about to be freed with the rest of the process's memory, and the parent will want the status and times
from it), frees the memory, sets `SZOMB`, wakes the parent and init, gives its own children to init, and calls
`swtch`, never to return.

**`sys1.c:wait`** (Lions 3270) scans for children. A zombie child: read its u area back from swap, pass the pid
and status back, add its CPU times to the parent's, clear the slot. Children but none dead: `sleep(u.u_procp,
PWAIT)` and scan again. No children: `ECHILD`.

Note the sleep channel: a process waits on *its own proc entry's address*, and `exit` does `wakeup(p)` on the
parent's entry. Channels are just agreed addresses (note 005).

## How we do it

### The child's kernel stack is built by hand

This is the cost of the decision in note 005 to keep each u area at its own address. A copy of the parent's kernel
stack would be full of pointers into the parent's stack, so the "one call, two returns" trick is out.

Instead, `newproc` takes an argument: the trap frame the child should leave the kernel with.

- `user.rs:fresh` writes that frame at the top of the child's empty kernel stack, and fills in a saved context
  (`u_rsav`) whose stack pointer points at the frame and whose return address is `forkret`.
- When `swtch` first picks the child, `savu_retu` "returns" to `vectors.s:forkret`. That is two instructions:
  call `sureg` to load the child's page table, then branch to `trapret`, the tail of the normal exception path,
  which restores the frame and does `eret`.

So a new process starts life looking exactly like a process halfway out of a system call. xv6 does the same thing
with the same name. `newproc` returns only in the parent, with the child's slot number.

`fork` copies its own trap frame, changes `x0` in the copy to the parent's pid, and passes it to `newproc`: the
child resumes right after the `svc` with all the parent's registers. V6's skip-one-instruction convention is kept,
so the parent's `elr` is advanced by 4.

**Process 1 is made the same way.** V6's `main` does `if(newproc()) { expand; estabur; copyout(icode); return; }`,
and the child runs that body. Ours calls `newproc(&Frame::user(0, USTACK))`, a frame with every register zero,
pc 0 and the user stack pointer set, and then the *parent* (process 0) builds the child's memory with `estabur`.
This removed the temporary `kproc`, the kernel function `init` and the assembly routine `to_user`: there is now
one way to create a process and one way to enter user mode.

### Copying and freeing memory

A V6 process is one contiguous piece of memory, so copying is one loop and freeing is one `mfree`. Ours is a tree
(note 008): a level-1 table, level-2 and level-3 tables, and the pages. `mmu.rs:copyvm` walks the parent's tree
and, for each mapped page, allocates a page, maps it at the same address with the same permission bits, and copies
4 KiB. `freevm` walks a tree and frees every page and then the tables.

| | V6 | Ours |
|---|---|---|
| Copy | `copyseg` loop over one contiguous image | `copyvm`: walk the page table, page by page |
| Not enough memory | Swap the parent out; cannot fail | `copyvm` frees what it built; fork fails with `ENOMEM` |
| Program text | Shared between processes (`text.h`) | Copied. Sharing needs reference counts; later |
| Free | `mfree(coremap, p_size, p_addr)` | `freevm`: every page, then the tables |
| Exit status for the parent | u area written to swap, read back by `wait` | Stays in the static `U[]` slot; `wait` reads it there |

Two orderings matter:

- `exit` clears `u_pgtbl` and calls `sureg` **before** `freevm`. The CPU must stop using a page table (and forget
  its cached translations, which `sureg` does with a TLB flush) before its pages go back to the allocator.
- `newproc` calls `copyvm` **before** touching the proc slot, so a failed copy leaves nothing to undo.

The zombie keeps running on its own kernel stack until its final `swtch`. That is safe because the stack is part of
the static `U[]` array, not of the freed memory, and the slot cannot be reused until the parent's `wait` clears it,
which can only happen after the zombie has switched away for good.

### A fault no longer stops the system

A fault in a user program used to panic the kernel. V6 sends the process a signal, which by default kills it.
There are no signals yet, so `trap` prints one line and calls `exit` with status 9 in the low byte, where V6 puts
the number of the fatal signal. Marked `TEMPORARY`. This is the first real payoff of separate address spaces: a
broken program is the program's problem.

### The shell

`user/src/main.rs` gains `fork`, `exit`, `wait` and `getpid` stubs. The `fork` stub is the only odd one: the
instruction after `svc #2` is a branch that only the child executes.

The main loop is now V6's (`source/s2/sh.c:execute`): read a line, `fork`; the child runs the command and calls
`exit`; the parent calls `wait` until that child's pid comes back. The commands are still functions inside the
shell binary, because there is nowhere to `exec` a program from. New commands: `pid` (it prints the *child's* pid,
so it goes up each time) and `crash` (writes to a kernel address).

## What was left out

- **Swapping**, everywhere (settled, `CLAUDE.md`).
- **Open files, current directory, shared text:** `newproc` and `exit` have a comment where V6 handles each.
- **Signals and tracing** (`SSTOP`), and **CPU times** passed from child to parent.
- **`exec`** and `sbreak` from `sys1.c`: they need the filesystem.

## Measured

Lines of C (function bodies, with comments) against Rust (code lines only, so the comparison flatters Rust a
little): `rexit`, `exit`, `wait`, `fork` are 125 lines in `sys1.c` and 80 in `sys1.rs`, imports included.
`newproc` is 94 lines in `slp.c` and 38 in `slp.rs`. Most of the difference is what was dropped (swapping, files,
times), not Rust. Against that, `copyvm`, `freevm`, `fresh` and `forkret` are about 110 lines with no V6
counterpart.

## What was tested

All in QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in both crates.

- The shell with scripted input: `help`, `echo`, `time`, `pid` (3, then 5: each command is a new process), an
  unknown command (exit code 1, no message from the parent).
- `crash`: the kernel printed `pid 6: fault, ...`, the shell printed `terminated` and carried on.

With temporary shell commands that were not committed:

- **The process limit:** fork until failure. 47 children, then error 11 (`EAGAIN`): `NPROC` is 50, less process
  0, init and the command itself. All 47 were reaped with the right statuses, then `ECHILD`.
- **No leaks:** 5,000 fork/exit/wait cycles, twice, every pid and status checked. At about 11 pages a process a
  leak would have used up the 128 MiB after roughly 3,000 cycles. The 47-children test gave the same answer
  before and after.
- **Out of memory:** with `PHYSTOP` temporarily 4 MiB, fork failed with error 12 (`ENOMEM`) at 27 children, three
  times running with the same count, so a failed copy gives back everything.
- **Orphans:** a grandchild whose parent exited first was adopted by init and reaped by the shell's wait loop;
  the process limit test still gave 47 afterwards.

**Not tested:** real hardware. Pid wrap-around at 32,767. Init exiting (it would become a zombie nobody collects,
as in V6; `panic("no init proc")` covers the related case where init is gone when an orphan needs it).

## Decisions and open questions

- **Followed, not new:** static u areas (note 005), so the hand-built child stack. No swapping.
- **Agent's choice, developer to confirm: keep V6's fork return convention** (the parent skips an instruction). It is
  traceable and is hidden inside one user stub. The modern convention (same pc, child gets 0) is simpler to
  explain; changing later touches `fork` in `sys1.rs` and the stub.
- **Agent's choice: `fork` can fail with `ENOMEM`.** V6's cannot, because it swaps. `ENOMEM` is V6's error number
  12, which V6 uses for the same condition in `sbreak` and `exec`.
- **Security: user memory is now freed and reused.** `palloc` clears every page when it is allocated, so one
  process never sees another's old data.
- **Security, open: `mfree` can overflow its map** (`SECURITY(V6)` in `malloc.rs`, note 007). `coremap` has room
  for 100 separate free pieces. Now that user programs cause allocation and freeing, enough fragmentation would
  panic the kernel. The tests above did not come near it, and with page-sized pieces and no way yet for a process
  to grow it is hard to provoke, but it is a user-reachable kernel panic in principle. Recommended as its own
  `security:` commit before processes can grow (`sbreak`).
- **Security, open:** kernel stacks have no guard page (unchanged from note 005).
- **Next (roadmap 10):** the buffer cache and filesystem on a RAM disk, then `exec`.
