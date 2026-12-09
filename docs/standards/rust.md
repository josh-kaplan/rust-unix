# Standard: Rust

This standard says how Rust and assembly are written in the project's three packages: the kernel (`kernel/`),
the user programs (`user/`), and `mkfs` (`mkfs/`), the program that builds the root filesystem image on the build
machine. Read it before writing or reviewing code in any of them. It gives each rule and the reason this project
has it. It does not teach Rust, and it does not describe how the kernel works: that is in
[architecture.md](../architecture.md).

Two companion standards apply to the same code: [traceability.md](traceability.md), for code translated from
UNIX V6, and [security.md](security.md). The project's terms are defined in the [glossary](../glossary.md).

## The rules in brief

1. The kernel and the user programs are `#![no_std]`, built for the target `aarch64-unknown-none-softfloat`.
   `mkfs` is ordinary `std` Rust.
2. The kernel does not use floating point or SIMD registers.
3. No `alloc` until a design decision says so.
4. No dependencies without the developer's agreement.
5. `unsafe` is kept as small as possible and at the edges: hardware access, assembly glue, the MMU. Every
   `unsafe` block has a `// SAFETY:` comment saying why it is sound.
6. Assembly only where Rust cannot do the job: the entry point, the exception vectors, the context switch. It is
   kept in `global_asm!` or `.s` files and commented line by line.
7. Kernel globals are statics whose fields are atomics, and a V6 pointer into a kernel table is an index.
8. Comments say what a thing is for and why it is done this way, in plain words, and name the V6 code it came
   from.
9. The `//!` comment at the top of a user program is also its manual page: what the program does and how to use
   it first, then where it came from, then how it works.
10. Run `cargo fmt` and `cargo clippy --release` in each package you changed. Both must be clean.
11. Put pure logic where it can be unit-tested on the host with `cargo test`.

## Language and target

**The kernel and the user programs are `#![no_std]`, built for the target `aarch64-unknown-none-softfloat`.
`mkfs` runs on the build machine and is ordinary `std` Rust.**

Rust's standard library is a layer over an operating system: it prints, opens files and gets memory by asking
the system underneath. The kernel is that system and has nothing underneath it, so it is limited to `core`, the
part of the library that needs no operating system. What `std` would have supplied, the project writes itself,
and each piece is small enough to read:

- **The entry point.** No runtime calls a Rust `main`. The firmware jumps to `_start` in `kernel/src/boot.s`,
  which sets up a stack and calls the kernel's `main`.
- **Printing.** `kernel/src/prf.rs` is a translation of V6's `sys/ken/prf.c`: a `printf` that knows `%s`, `%l`,
  `%d` and `%o`. V6's `printf` reads its arguments as untyped words from the stack, which Rust cannot do safely,
  so each argument says what it is: `printf("panic: %s\n", &[Arg::Str(s)])`.
- **Panics.** A panic raised by Rust itself, such as a failed bounds check, is handed to V6's `panic` by the
  handler at the end of `kernel/src/main.rs`.
- **The C library.** No standard library knows how to make this system's system calls, so the user programs
  are `no_std` too, and `user/src/lib.rs` is what V6's `libc.a` was: the entry point that `source/s4/crt0.s`
  provided, the functions that make the system calls, and a few functions for printing.

**The kernel does not use floating point or SIMD registers** ([ADR-0007](../adr/0007-no-fp-simd-in-kernel.md)).
**The softfloat target stops the compiler from touching them, so exception entry saves only the general
registers.**

AArch64 has 32 floating point and SIMD registers besides the general ones, and the compiler will use them for
ordinary work, such as copying memory, unless it is told not to. If kernel code could change them, every entry
to the kernel would have to save all of them first, because the interrupted program may have been using them.
With this target, the entry code in `kernel/src/vectors.s` saves one frame of general registers and is short
enough to read in one sitting. Nothing is lost: V6's kernel does no floating point arithmetic.

**User programs are built the same way for now; if they use those registers later, the kernel will have to save
them on a process switch.**

**No `alloc` until a design decision says so.** V6 uses fixed static tables, which suits this.

V6's kernel has no heap. Every kernel object lives in a table whose size is fixed when the kernel is built, and
running out of entries is an error the caller is given: when the inode table is full, `iget` prints "Inode table
overflow" and fails the system call with `ENFILE`. The translation keeps the tables: V6's
`struct proc { ... } proc[NPROC];` (`sys/proc.h`) is `pub static proc: [Proc; NPROC]` in `kernel/src/proc.rs`.
A heap would be an allocator to write and to trust, and a new way to fail, at any allocation, that V6's code has
no path for. (Two file names mislead: `kernel/src/alloc.rs` and `malloc.rs` are the translations of V6's
`alloc.c` and `malloc.c`, which allocate disk blocks and physical memory. Neither is a heap.)

## Dependencies

**None without the developer's agreement.** Every crate is code we have to trust and understand. All three
packages have no dependencies today.

The project exists to build a kernel and to understand all of it. A dependency is code that nobody here has
read and that has no V6 original to be read against, and inside the kernel it runs with the kernel's privileges.
Asking first makes each one a decision. The `[dependencies]` table in each package's `Cargo.toml` is empty.

## `unsafe`

**Keep it as small as possible, and keep it at the edges: hardware access, assembly glue, the MMU.**

A kernel has to do things the compiler cannot check: write a device register at a fixed address, load a page
table, change stacks. Those places are few, and they are where the kernel touches the machine. Most of V6 is
something else: the scheduler, the buffer cache, the filesystem and the system calls work on tables in memory,
and written as [Kernel globals](#kernel-globals) describes they need no `unsafe` at all. Keeping the two apart
means a memory fault can start only in a short list of places, which can be checked one by one.
`grep -n unsafe kernel/src/*.rs` prints it: today `mmu.rs` (page tables, and access to user memory),
`machine.rs`, `timer.rs` and `uart.rs` (system and device registers), `user.rs` (kernel stacks and saved
contexts), and a few uses in `main.rs`, `rd.rs`, `slp.rs` and `trap.rs`. The buffer cache and the filesystem
have none.

**Give every `unsafe` block a `// SAFETY:` comment saying why it is sound.**

The comment is the argument the compiler could not make. A good one states facts a reader can check elsewhere
in the code, so that whoever later changes one of those facts can find what depends on it: where the pointer
comes from, why the access is in bounds and mapped, and why nothing else is using the memory. From
`kernel/src/mmu.rs`:

```rust
/// Read entry i of the page-table page at physical address `table`.
fn pte(table: usize, i: usize) -> u64 {
    // SAFETY: every caller passes the physical address of a page-table page
    // that palloc returned, and an index below 512, so this reads inside
    // that page. The kernel maps all of RAM at p2v.
    unsafe { *((p2v(table) + i * 8) as *const u64) }
}
```

Its partner `setpte` adds what a write needs: "Nothing else is using the table: the kernel does not run two
things at once, and interrupt handlers do not touch page tables." A comment that says only "this is safe"
establishes nothing.

## Assembly

**Only where Rust cannot do the job: the entry point, the exception vectors, the context switch.**

Each of the three is something no compiled function can do. The entry point (`kernel/src/boot.s`) runs before
there is a stack, and before the MMU makes the addresses the kernel was linked for mean anything. The exception
vectors (`vectors.s`), where the processor enters the kernel on a system call, a fault or an interrupt, must
save every register before any compiled code runs, because compiled code would overwrite them. The context
switch (`machine.s`), which stops running one process and resumes another, changes the stack pointer underneath
a running function. V6 used assembly for the same three jobs (`start`, `trap` and `call`, `_savu` and `_retu` in
`sys/conf/m40.s`). It also used it for small routines, `_copyin` and `_fubyte` among them, that are Rust here.

**Keep it in `global_asm!` or `.s` files, and comment it line by line. It is learning material.**

Assembly is the part of the kernel a reader new to AArch64 is least able to follow unaided, and the part where
the compiler notices nothing: the wrong register assembles as happily as the right one. So the comments say
what each instruction, or each short run of instructions, is for. From `boot.s`:

```
    mrs     x1, mpidr_el1           // x1 = this core's ID register
    and     x1, x1, #3              // keep the core number
    cbnz    x1, park                // cores 1 to 3 sleep forever
```

As the code stands, there is assembly in three more places: `kernel/src/icode.s`, the first user program, which
the kernel holds as data and never runs itself; short `asm!` blocks in `machine.rs` and `timer.rs`, mostly to
read and write system registers; and the user programs' entry point and system call instruction in
`user/src/lib.rs`.

## Kernel globals

**Kernel globals are statics whose fields are atomics, and a V6 pointer into a kernel table is an index.** This
restates two decision records. [ADR-0009](../adr/0009-kernel-tables-atomics-and-indexes.md) is provisional;
[ADR-0010](../adr/0010-buffers-by-index.md) confirmed it for buffers.

V6 keeps its state in plain global variables (`proc[]`, `runrun`, `buf[]`) and passes pointers into those tables
around. Interrupt handlers change them underneath running code, and V6 relies on the programmer to hold
interrupts off at the right moments. Rust lets a mutable global be touched only inside `unsafe`, because it
cannot prove that nothing else is touching it. That would put `unsafe` on almost every line that uses a
table. Making every field an atomic lets a table be an ordinary shared static: no `unsafe`, and still sound
when an interrupt handler touches it. (`user.rs` is the exception: a kernel stack and a set of saved registers
cannot be atomics.) A process is then its number in `proc`, an inode its number in `inode`, a buffer its number
in `buf`. The cost is noise, as one line of `setrun` shows:

```
V6    sys/ken/slp.c:setrun       rp->p_stat = SRUN;                 rp is a struct proc *
Rust  kernel/src/slp.rs:setrun   rp.p_stat.store(SRUN, Relaxed);    rp is &proc[p], and p is an index
```

A pointer to nothing is the index `NULL`, which is `usize::MAX` and names no entry; V6's 0 would be a perfectly
good index. Every load and store in the kernel uses `Relaxed` ordering: the kernel runs on one core, so there
is no second processor whose view of memory could differ.

## Comments

**The code is read by someone learning how an operating system works. Comments say what a thing is for and why
it is done this way, in plain words, and name the V6 code it came from** (see
[traceability.md](traceability.md)).

Half of this project's purpose is that its reader comes to understand a kernel, and the source is the main text
for that. What the code does can be read from the code. Why V6 did it, and why this machine needs something
different, cannot.

**In `user/src/bin/`, the `//!` comment at the top of a program is also its manual page**
([ADR-0030](../adr/0030-man-pages-from-doc-comments.md)). **Say what the program does and how to use it first,
then where it came from, then how it works.**

The build copies the leading `//!` lines of each program to `/usr/man/man1/NAME.1` on the disk, and `man NAME`
prints the file. There is one copy of the text, so the page cannot disagree with the program's own description.
It has two readers, and the one at the terminal wants to know how to use the program before anything else,
which is why the order is fixed.

## Checks

**Run `cargo fmt` and `cargo clippy --release` in each package you changed. Both must be clean.**

One format means a change shows only what changed, which matters when every change is read to be learned from.
Warnings that are let stand hide the one that matters. Where to run the commands is in [build.md](../build.md).

**Put pure logic (path parsing, buffer cache bookkeeping, filesystem structures) where it can be unit-tested on
the host with `cargo test`.** Today only `mkfs` has host tests: the kernel is a single binary crate
([ADR-0015](../adr/0015-kernel-single-binary-crate.md)).

A test on the build machine needs no emulator and stays in the repository to be run again after the next
change. A check made by booting the system and typing at it is repeated only when somebody remembers to.
