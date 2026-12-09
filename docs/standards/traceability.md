# Standard: traceability to V6

This standard says how UNIX V6's C is translated into Rust. It is the second [tenet](../../TENETS.md) in
practice: a reader should be able to put a V6 source file and its Rust translation side by side and follow one
in the other. Read it before translating a V6 file, and before reading a translated file in `kernel/` or `mkfs/`
beside its original in `sys/` or `source/`.

It gives each rule and the reason for it. It does not describe V6 or its dialect of C
([v6-source.md](../v6-source.md) does), how Rust is written in general ([rust.md](rust.md)), or the commit tags
in full ([commit-messages.md](commit-messages.md)). The project's terms are in the [glossary](../glossary.md).

## The rules in brief

1. **A literal translation** keeps the same structure, names and control flow as the C. Change only what the
   language or the hardware forces, and list those changes in the commit message.
2. **Translate first, tidy later.** The literal translation is its own commit (`translate:`). Rewriting it as
   idiomatic Rust is a later commit (`idiomatic:`).
3. **Name the source.** Every translated item has a doc comment naming its origin. V6's names are kept. Code
   with no V6 original says so.
4. **Say what was left out.** The comment at the top of each file lists which functions of the V6 file are
   translated, which are not yet, and which were dropped and why.
5. **Integer widths.** Exact V6 widths for data with a fixed layout; native widths for values that only live in
   memory. Each widening is noted in the commit message.
6. **Measure.** After each subsystem, record lines of C against lines of literal Rust against lines of idiomatic
   Rust, in the step's note.

Four decisions limit rule 1. They are listed under [Where the rules bend](#where-the-rules-bend).

## Why the Rust must be readable against the C

Three things depend on being able to read the two side by side.

- **Learning.** The project exists as much to understand a kernel as to build one, and V6 is a kernel with a
  guide, Lions' *Commentary* ([v6-source.md](../v6-source.md#references)). A reader who can find V6's function
  in the Rust can use that explanation as it stands.
- **Review.** A literal translation is checked by reading it against the C, line for line. A rewrite can only be
  checked by working out again what the function is supposed to do.
- **Measurement.** The project wants to know whether Rust makes this kernel smaller than the C it came from.
  The comparison means something only if what is counted on each side is the same program.

Without the rule, a difference between the C and the Rust could be a decision, a mistake or a clean-up, and
nothing would say which. A fault could not be traced to V6 or to the translation.

## What "literal" means

**A literal translation keeps the same structure, names and control flow. Change only what the language or the
hardware forces you to, and list those changes in the commit message.**

Here is `wakeup`, which makes runnable every process that is asleep waiting for the event `chan`. V6, in
`sys/ken/slp.c`:

```c
wakeup(chan)
{
	register struct proc *p;
	register c, i;

	c = chan;
	p = &proc[0];
	i = NPROC;
	do {
		if(p->p_wchan == c) {
			setrun(p);
		}
		p++;
	} while(--i);
}
```

The translation, in `kernel/src/slp.rs`:

```rust
/// Wake up all processes sleeping on chan.
///
/// V6: sys/ken/slp.c:wakeup.
pub fn wakeup(chan: usize) {
    let c = chan;
    let mut p = 0;
    let mut i = NPROC;
    loop {
        if proc[p].p_wchan.load(Relaxed) == c {
            setrun(p);
        }
        p += 1;
        i -= 1;
        if i == 0 {
            break;
        }
    }
}
```

The name, the three variables, the copy of `chan` into `c` and the count down in `i` are all V6's. A shorter
loop over the table belongs to the later `idiomatic:` commit. Three things changed, each forced:

- **`p` is an index, not a pointer.** `p = &proc[0]` became `let mut p = 0`, and `p->p_wchan` became
  `proc[p].p_wchan.load(Relaxed)`. The kernel's tables are statics of atomics, named by index
  ([rust.md](rust.md#kernel-globals)).
- **The loop.** Rust has no `do ... while`. A `loop` with the test at the bottom keeps V6's order: the body
  runs, then the test.
- **The type of `chan`.** V6 leaves it as an implicit 16-bit `int`. A sleep channel is the address of some
  kernel object, used only as a token, and addresses here are 64 bits, so it is a `usize`.

These are the kind of change the rule asks the message of a `translate:` commit to list.

## Finding V6 code in the Rust

**Name the source. Every translated item gets a doc comment naming its origin, for example
`/// V6: sys/ken/slp.c:wakeup`. Keep the V6 names (`iget`, `bread`, `swtch`) in translated code; they can be
renamed in an `idiomatic:` commit. Code with no V6 original says so: "No V6 original."**

**Say what was left out. The comment at the top of each file lists which functions of the V6 file are
translated, which are not yet, and which were dropped and why.**

Someone reading Lions, or the C, arrives with a V6 name. Three things take them to the Rust. There is one Rust
file for each V6 file where there is one (`slp.rs` for `slp.c`; see
[directory-layout.md](directory-layout.md)). The names are the same, so `swtch` is `swtch`. And every item
names its origin, as `wakeup` does above, so `grep -rn 'slp.c:wakeup' kernel/src` finds it. The comment on
`setrun` also says what the function lost: "V6: sys/ken/slp.c:setrun. Left out: waking the swapper to bring the
process back into core."

The comment at the top of the file answers the other question, about what is not there. `kernel/src/slp.rs`
begins:

```rust
//! Sleep, wakeup and the process switch.
//!
//! V6: sys/ken/slp.c. Translated: sleep, wakeup, setrun, setpri, sched,
//! swtch, newproc. Not yet: expand. Swapping is dropped
//! (docs/adr/0004-no-swapping.md), which removes most of sched and some
//! lines elsewhere; each place says so.
```

Without that list, a reader of `slp.c` who cannot find `expand` has no way to tell whether it is still to come,
was dropped on purpose, or was forgotten. New code is marked for the same reason, so that nobody searches V6
for it: the comment at the top of `kernel/src/elf.rs` says "No V6 original."

## Integer widths

**Keep exact V6 widths (`u16`, `i16`, `u8`) for data with a fixed layout: on-disk structures, the filesystem
format, and anything else that crosses a device or format boundary. Widen values that only live in memory
(counters, indices, pointers) to native sizes (`usize`, `u32`, `u64`). Note each widening in the commit
message.**

On the PDP-11 an `int` and a pointer are both 16 bits, and V6 uses `int` for nearly everything
([v6-source.md](../v6-source.md)). Two different things follow from that. Where a value is stored on the disk,
its width is part of a format that `mkfs` and the kernel must agree on, and a wider field would shift everything
after it. Where a value only lives in memory, 16 bits was simply the size of the machine's word: keeping it
would limit a 64-bit kernel for no reason, and put a conversion at every index. Both kinds are in
`kernel/src/inode.rs`:

- **Kept:** `pub i_mode: AtomicU16`. V6's `int i_mode` is the first word of an inode on the disk, and it is
  copied whole in each direction (`p.i_mode.store(word(bp, o), Relaxed)` in `kernel/src/iget.rs`).
- **Widened:** `pub i_size: AtomicUsize`. V6 splits a file's 24-bit size into `i_size0` and `i_size1`, because
  the PDP-11's integers are 16 bits. In memory it is one number here. The split is still made at the disk,
  where `iget.rs` writes the low part with `setword(bp, o + 3, size as u16)`.

A widening goes in the commit message because it can change what the code does. V6's `newproc` notices that
its process id counter has wrapped with `if(mpid < 0)`. A `usize` never goes negative, so the translation has to
ask the question outright: `if id > 0o77777`.

## Translate first, tidy later

**The literal translation is its own commit (`translate:`). Rewriting it as idiomatic Rust is a later commit
(`idiomatic:`).** In the tenet's words, never combine a translation and a refactor in one commit. The tags are
defined in [commit-messages.md](commit-messages.md).

The rule keeps every commit readable against exactly one other text. A `translate:` commit is read against the
C, and the only question is whether the two say the same thing. An `idiomatic:` commit is read against the
translation, and the only question is whether behaviour was preserved. A commit that does both has to be
checked against the C through a restructuring, with nothing in between to compare, and a fault in it cannot be
put down to either step. The literal form is also what the next rule measures: if it is never committed, it is
never counted. No `idiomatic:` pass has been made yet; it is listed as open work in
[roadmap.md](../roadmap.md).

## Measure

**After each subsystem, record lines of C against lines of literal Rust against lines of idiomatic Rust, in the
step's note. Whether Rust makes the kernel smaller is one of the questions this project is trying to answer.**

The project expects Rust's higher-level constructs to make the kernel smaller than the C. That is only worth
claiming with numbers taken as the work is done, and three columns keep apart two effects that are easily
confused: what the language costs when the program is unchanged, and what its idioms save afterwards. So far
only the first can be seen. The note on processes ([005](../notes/005-processes.md)) found the literal Rust
slightly longer than the C like for like, "mostly from `.load(Relaxed)` and `.store(.., Relaxed)`".

## Where the rules bend

Four decisions limit literal translation. Each is recorded so that the question is not reopened every time.

- **What exists in V6 only because of the PDP-11 is left out**
  ([ADR-0003](../adr/0003-drop-pdp11-specifics.md)). The goal is a simple kernel on the Pi, not a replica, and
  code for DEC's peripherals or for segmentation registers means nothing there. Each omission is stated in the
  commit message, the file's opening comment and the step's note. The comment at the top of
  `kernel/src/bio.rs` has "Dropped as PDP-11 hardware: devstart, rhstart (start routines for DEC disk
  controllers)".
- **Where the literal form is harder to understand, the simpler form usually wins, but the case is raised with
  the developer first** ([ADR-0024](../adr/0024-simplicity-over-literal-translation.md)). Some V6 idioms fight
  Rust, and some mechanisms have since found a clearer form. The case is raised each time so that the developer
  sees every departure from V6 before it is made. One that was decided this way: V6's `sleep` leaves an
  interrupted system call by jumping straight back into `trap`, and ours returns `true` so that its callers
  give up ([ADR-0028](../adr/0028-interrupted-sleep-returns.md)).
- **A translation that would be memory-unsafe in Rust is made safe in the same commit**
  ([ADR-0025](../adr/0025-keep-v6-flaws-marked.md)). Rust's safety guarantees are not negotiable, so the
  translation cannot be literal there. [security.md](security.md#v6s-flaws) has the whole rule and an example.
- **V6 pointers into kernel tables become indexes**
  ([ADR-0009](../adr/0009-kernel-tables-atomics-and-indexes.md)). A pointer into a mutable global needs `unsafe`
  wherever it is used. An index into a static of atomics needs none.
