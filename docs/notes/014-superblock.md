# 014: The super block in the kernel, and allocating blocks

**Step:** at boot the kernel reads the root filesystem's super block, and it can hand out and take back disk
blocks. This is the first kernel code that understands what is on the disk.

**Files:** `kernel/src/alloc.rs`, `kernel/src/filsys.rs` (new); `kernel/src/bio.rs` (`word`, `setword`),
`kernel/src/conf.rs` (`rootdev`), `kernel/src/prf.rs` (`prdev`), `kernel/src/main.rs`.

Read note 013 first: it describes the super block and the free list as they are on the disk. This note is about the
code that uses them.

## The idea

**Mounting.** To use a filesystem the kernel needs its super block to hand, because every allocation changes it.
So it keeps a working copy in memory for as long as the filesystem is in use, and writes it back to block 1 from
time to time. "Mounted" means exactly this: the kernel holds a working copy of this disk's super block. The
**mount table** lists the copies, one per mounted disk, and `getfs(dev)` finds the one for a device. The root
filesystem is entry 0, set up by `iinit` at boot and never removed.

The copy in memory is newer than the one on the disk until the next `sync`. Pull the power in between and the disk
is left with a free list that does not match its files. V6's answer was the programs `icheck` and `dcheck`, run by
hand after a crash. Modern filesystems spend most of their complexity on this one problem.

**A lock made from `sleep` and `wakeup`.** `alloc` sometimes has to read a block from the disk to refill the list,
and a disk read can put the process to sleep (note 012). While it sleeps another process may run, call `alloc`, and
find the list half-updated. So the super block has a lock, `s_flock`, and it is the pattern V6 uses for every lock
in the kernel:

```
while (fp->s_flock)                   to take it: wait until it is free
        sleep(&fp->s_flock, PINOD);
...
fp->s_flock++;                        hold it across the part that may sleep
bp = bread(dev, bno);
...
fp->s_flock = 0;                      to release it
wakeup(&fp->s_flock);
```

There is no atomic test-and-set, and none is needed: the kernel is not preemptive (note 005), so nothing can run
between the `while` that sees the lock free and the `s_flock++` that takes it. The lock only has to cover the
places where *this code itself* gives up the processor. That assumption is everywhere in V6, and it is what would
break first on more than one core.

Note also that it is only taken when `alloc` is about to do I/O. The common path, taking a number from the list in
memory, cannot sleep, so it needs no lock at all.

## How V6 did it, and how we do

`alloc.rs` is a line-for-line translation of five functions from `sys/ken/alloc.c`:

| Function | What it does |
|---|---|
| `iinit` | Called once from `main`. Opens the root device, reads block 1 into the mount table, and sets the clock from `s_time`. |
| `getfs(dev)` | Finds the super block for a device. Also a sanity check: counts over 100 are zeroed, with `bad count`. |
| `alloc(dev)` | Takes a block from the free list, refilling the list from the chain when it empties. Returns the block's buffer, zeroed. On failure prints `no space`, sets `ENOSPC`. |
| `free(dev, bno)` | Puts a block back. When the list is full, writes it into the freed block first. |
| `badblock` | Rejects block numbers outside the data area, with `bad block`. |

`alloc` returns a *buffer*, not a number: the caller is about to fill the block in, and getting it through the cache
with `getblk` (not `bread`) avoids reading from the disk a block whose old contents do not matter.

**The clock.** `iinit` copies `s_time` into the kernel's `time`. The Pi has no battery-backed clock, so this is
where the kernel gets its idea of the date: the time `mkfs` built the image. `time` now counts from there, and the
shell's `time` command prints seconds since 1970, not since boot.

### One real departure: where the working copy lives

In V6 `struct filsys` *is* the disk layout. The working copy is a second buffer taken from the cache for the life
of the mount ("a disk block is ripped off for storage"), and the kernel casts the buffer's address to a `struct
filsys *`. It does that because a buffer was the only way V6 had to get 512 bytes of memory.

Ours is an ordinary Rust struct, `Filsys`, inside the mount table, with fields of natural size. Two functions,
`Filsys::read` and `Filsys::write`, convert from and to the 512-byte layout, and are the one place that layout
is written down in the kernel. Reasons: Rust will not cast a byte buffer to a struct without `unsafe`; it leaves
all 15 buffers for the cache; and it puts a single, visible conversion between untrusted bytes from a disk and the
values the kernel computes with.

`word(bp, i)` and `setword` in `bio.rs` read and write the buffer as 16-bit little-endian words, which is how
most filesystem metadata is laid out. They stand in for V6's habit of using `bp->b_addr` as an `int *`.

## Measured

The five functions are 116 lines of `alloc.c`, not counting their header comments, and 117 lines of code in
`alloc.rs`. `filsys.rs` is 90 lines for
V6's 29-line header, the price of converting explicitly.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean; the shell boots and runs.

With temporary code in `main`, not committed:

- `iinit` read `isize 16 fsize 2048 nfree 28` and a time equal to the image's build time.
- `alloc` until it failed: 2,027 blocks (2,048 less 18 of boot block, super block and inodes, less the 3 that
  `mkfs` used), numbers 21 to 2,047 in increasing order, none twice, every buffer zeroed. Then `no space on dev
  0/0` and `ENOSPC`.
- `free` of all of them, highest first, left the list as it started (`nfree 28`), and the whole cycle gave the same
  result three times. This walks the chain in both directions twenty times over.
- `free` of block 5 (an inode block) and of block 2,048 (past the end) each printed `bad block` and did nothing.

**Not tested:** the `s_flock` sleep, which needs a driver that really sleeps. A corrupt super block. Real hardware.

## Decisions and open questions

- **Agent's choice, developer to confirm: the working super block is a struct, not a buffer** (above). It is the
  first place the translation changes a V6 data structure for clarity, as opposed to for the hardware.
- **Agent's choice: the root device is a constant**, `rootdev`, in `conf.rs`. In V6 it is a variable in the
  generated `c.c`.
- **Security: the super block is the first untrusted input the kernel parses**, and V6 is fairly careful here:
  `getfs` bounds the counts and `badblock` checks every block number taken from or put on the list, so a corrupt
  free list produces messages and `ENOSPC`, not a wild block number. What it does not check is that `s_isize` and
  `s_fsize` make sense for the device, or that a block on the free list is not also part of a file. The first is
  cheap to add at mount time; the second is `icheck`'s job.
- **Nothing writes the super block back yet.** `update`, which does, needs inodes: next step.
- **Next:** in-memory inodes: `iget`, `iput`, `bmap`, and the rest of `alloc.c`.
