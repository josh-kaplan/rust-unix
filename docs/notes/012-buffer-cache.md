# 012: The buffer cache and a RAM disk

**Step:** the kernel can read and write numbered 512-byte blocks on a disk, through a cache. This is the bottom
layer of the filesystem and the first storage code. Nothing uses it yet: the filesystem, which comes next, is its
only customer.

**Files:** `kernel/src/bio.rs`, `kernel/src/buf.rs`, `kernel/src/conf.rs` (translated), `kernel/src/rd.rs` (new
driver), `kernel/src/param.rs`, `kernel/src/main.rs`.

## The idea

**A block device.** A disk, to the kernel, is an array of fixed-size blocks, numbered from 0, that can be read and
written a whole block at a time, in any order. V6's block is 512 bytes. Everything above this layer (files,
directories, free space) is a way of organising those numbered blocks. A *character* device, such as the console,
is the other kind: a stream of bytes with no addresses.

**Why a cache.** A 1975 disk took tens of milliseconds to fetch a block, which was tens of thousands of
instructions. The filesystem reads the same few blocks constantly (the root directory, the table of files), so the
kernel keeps recently used blocks in memory. An SD card is faster than an RK05, but the argument still holds.

The cache does a second job that matters just as much: it is the **lock**. There is at most one buffer for a given
block, and at most one process may hold that buffer at a time. Two processes updating the same directory block
therefore take turns, and neither can see the other's half-finished change. V6 has almost no other locking for
disk data.

**The contract.** Code above the cache follows one pattern:

```
bp = bread(dev, blkno);     get the block, locked, with its contents
... look at or change the 512 bytes ...
brelse(bp);                 or bwrite / bdwrite / bawrite if it was changed
```

Every `bread` or `getblk` must be paired with exactly one release. Forgetting the release leaks the buffer, and with
15 buffers the system stops soon after.

## How V6 did it

**The data (`sys/buf.h`).** `NBUF` = 15 buffers. Each has a header, `struct buf`, and 512 bytes of memory. The
header says which block of which device the memory holds (`b_dev`, `b_blkno`) and has flags:

| Flag | Meaning |
|---|---|
| `B_BUSY` | Some process holds this buffer. Hands off. |
| `B_WANTED` | Someone is asleep waiting for it; wake them on release. |
| `B_DONE` | The memory holds the block's real contents (it was read, or written). |
| `B_READ` | The transfer in progress is a read. Absent means write. |
| `B_DELWRI` | Changed in memory, not yet on disk: write it before reusing the buffer. |
| `B_ASYNC` | Nobody is waiting for this transfer; release the buffer when it finishes. |
| `B_ERROR` | The transfer failed. |

**Two lists at once.** Every buffer is always on the list of the device it belongs to (linked by `b_forw` and
`b_back`), which is what `getblk` searches to ask "is this block cached?". A buffer that nobody holds is *also* on
the free list (`av_forw`, `av_back`), headed by `bfreelist`. The free list is kept in order of last use: `brelse`
puts a buffer at the back, and `getblk` takes a victim from the front. That is least-recently-used replacement, and
it falls out of using a queue.

Note what "free" means here. A buffer on the free list still holds a valid block and can still be found by a
search. It is free to be *taken*, not empty. A cache hit takes it off the free list; so does choosing it as a
victim.

**`getblk(dev, blkno)`** (Lions 4921) is the heart. In a loop:

1. Search the device's list. Found and not busy: take it off the free list, mark it `B_BUSY`, return it. Found but
   busy: set `B_WANTED`, `sleep` on the buffer's address, and when woken *start again from the top*, because
   anything may have changed while asleep.
2. Not found. If the free list is empty, sleep on `bfreelist` and start again.
3. Take the buffer at the front of the free list. If it is `B_DELWRI`, its contents are newer than the disk's:
   start an asynchronous write of it and start again.
4. Otherwise it is ours: move it to this device's list, give it the new `b_dev` and `b_blkno`, clear the flags
   (so `B_DONE` is off: the memory does not hold the new block yet), return it.

**`bread`** is `getblk`, then, if `B_DONE` is not set, ask the driver to read the block and wait.

**Three ways to write.** `bwrite` starts the write and waits for it. `bawrite` starts it and does not wait.
`bdwrite`, the **delayed write**, does not write at all: it sets `B_DELWRI` and releases the buffer. The block
reaches the disk when the buffer comes to the front of the free list, or when `bflush` runs (the `sync` system
call, which a daemon calls every 30 seconds). A program writing a file a few bytes at a time changes the same
block many times and pays for one disk write. The price is that a crash loses up to 30 seconds of work, and V6 was
unapologetic about it.

**Talking to the driver (`sys/conf.h`).** `bdevsw` is a table with one row per driver, indexed by the *major*
device number, the high byte of `dev`. The low byte, the *minor* number, is the driver's business (which drive).
The row's `d_strategy` function takes a buffer and carries out the transfer its header describes. This table is
the only connection between the kernel and a disk driver.

**Asynchronous I/O.** For a real disk, `rkstrategy` (`sys/dmr/rk.c`) only puts the buffer on the driver's queue
and, if the disk is idle, writes the request to its registers. It returns at once. The caller then calls `iowait`,
which sleeps until `B_DONE`. Milliseconds later the disk interrupts; `rkintr` calls `iodone`, which sets `B_DONE`
and wakes the sleeper (or, for `B_ASYNC`, releases the buffer itself, from the interrupt handler). This is why the
list manipulation in `brelse` and `notavail` is done at `spl6`: an interrupt may call `brelse` in the middle of it.

## How we do it

`bio.rs` is a literal translation, function for function. The differences:

**Buffers are named by index, not pointer.** A `bp` is a `usize` index into the static array `buf`, and the four
links are indexes too. This follows the convention already used for processes (`u_procp`), and needs no `unsafe`.

**The list heads live in the same array.** V6's lists are circular with a head that is not a buffer: `bfreelist`,
and each driver's `devtab`. V6 makes a `devtab` *look* like a `struct buf` by giving it the same first fields, so
that a pointer to either can sit in a `b_forw`. With indexes the equivalent is to put the heads in the array:
`buf[0..NBUF]` are the buffers, `buf[NBUF]` is `bfreelist`, and `buf[NBUF + 1 + m]` is the list head for major
device `m`. An index can then name a buffer or a head, exactly as a V6 pointer can, and the list code translates
line for line.

**Buffer memory is an array of atomic bytes** (`buffers[i]`, reached by `b_addr(bp)`), under the provisional
"kernel globals are atomics" convention. It keeps the code free of `unsafe`. The rule that makes it *correct* is
V6's and the compiler cannot see it: only the holder of a `B_BUSY` buffer touches its bytes.

**Dropped:** `devstart`, `rhstart`, `mapalloc`, `mapfree` (DEC controller and PDP-11/70 bus hardware); `swap`
and `swbuf` (swapping); the fields `b_wcount`, `b_xmem`, `b_resid` and flags `B_PHYS`, `B_MAP`, `B_RELOC`; the
magnetic tape case in `bdwrite`. **Not yet:** `physio`, raw I/O that bypasses the cache.

### The RAM disk

`rd.rs` is a new driver with no V6 original: 2,048 blocks (1 MiB) of kernel memory. `rdstrategy` checks the block
number, copies 512 bytes one way or the other, and calls `iodone` before it returns.

| | V6 `rk.c` | Our `rd.rs` |
|---|---|---|
| Where the blocks are | A spinning disk | A static array in the kernel |
| `strategy` | Queues the request, starts the disk, returns | Does the whole transfer |
| Completion | Interrupt, later: `rkintr` calls `iodone` | `iodone` called before `strategy` returns |
| `iowait` | Sleeps until the interrupt | Finds `B_DONE` already set; never sleeps |
| Contents after power-off | Kept | Lost |

So the RAM disk is the degenerate case of the same interface. An SD card driver will have the real shape (queue,
interrupt, `iodone`) and will slot into `bdevsw` as another row. Nothing in `bio.rs` or above it changes.

The disk starts as zeros. The next step builds a filesystem image and puts it there.

## Measured

The fifteen translated functions are 289 lines of `bio.c` (with comments) and 246 lines of code in `bio.rs`.
`buf.h` and `conf.h`, 132 lines, became 64 lines of code in `buf.rs` and `conf.rs`. This subsystem did not get
smaller in any meaningful way: it is all pointer-chasing over shared mutable lists, and with atomics every `->`
became a `.load(Relaxed)`. It is the best case so far for the idiomatic pass, and the worst advertisement for the
atomics convention.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean, and the shell still boots and runs.

Nothing in the committed kernel calls the cache yet (the compiler even leaves the RAM disk out of the image), so
all of the following used temporary code that was not committed: 26 checks run at boot from `main`, and two test
system calls.

- **Write and read back:** a block written with `bwrite`, pushed out of the cache by reading 15 others, read back
  intact from the RAM disk.
- **Cache hit:** a second `bread` of a block returns the same buffer without going to the disk (shown by a change
  made in memory and deliberately not written still being there). After eviction that unwritten change is gone.
- **Least recently used:** with the cache full, the victim was the oldest block, and a block that had been used
  again in the meantime survived.
- **Delayed write:** a `bdwrite` block stays `B_DELWRI` while 14 others are reused; on reaching the front of the
  free list it is written, stays in the cache, and goes to the back. `bflush` writes it at once. Both reached the
  disk.
- **`breada`, `clrbuf`, `getblk(NODEV)`.**
- **Errors:** a block past the end of the disk, or minor device 1, gives `B_ERROR` and `EIO`, and the buffer is
  not left associated with the block.
- **Bookkeeping:** all 15 buffers back on the free list afterwards, and every buffer on exactly one device list
  with consistent links.
- **Sleeping for a busy buffer:** three processes each took the same block and slept holding it. They got it one
  after another, four seconds apart. This is the `B_WANTED` path.
- **Sleeping for any buffer:** three processes each took all 15 buffers and slept. Each waited for the one before
  to release them. This is the `bfreelist` path.

**Not tested:** real hardware. `iowait` actually sleeping, and `brelse` called from an interrupt handler: neither
can happen until a driver completes I/O from an interrupt. No host unit tests (see below).

## Decisions and open questions

- **Followed:** RAM disk first, SD card later (`CLAUDE.md`, *Storage*). Nothing persists across a boot until the
  SD driver exists. In QEMU that will mean `-drive file=fs.img,if=sd,format=raw`, and the same image file will
  write to a real card.
- **Agent's choices, developer to confirm:**
  - *Buffers as indexes with the list heads in the `buf` array*, described above. The alternative that stays
    closest to the C is raw pointers, which would put `unsafe` on every line of `bio.rs`.
  - *The RAM disk is 1 MiB.* A placeholder. The filesystem image in the next step sets the real size.
  - *`nblkdev` is a constant*, the length of `bdevsw`, where V6 counts the rows at boot.
- **Open: host unit tests.** `CLAUDE.md` asks for buffer cache bookkeeping to be testable with `cargo test`. The
  checks above are exactly that kind of test, and they were thrown away because the kernel is a single `no_std`
  binary. Splitting it into a library plus a thin binary would let them be kept. It is a structural change, so it
  is the developer's call; the filesystem will want it even more. Recommended before the inode code.
- **Security: a bad device number panics** (`SECURITY(V6)` at `getblk`). `getblk` treats a major number with no
  driver as a kernel bug. Device numbers will later come from user-controlled places (`mount`, device files on
  disk), and each such place must validate first.
- **Security: holding buffers is a denial of service.** A process that sleeps holding buffers stalls everyone who
  needs them, and two processes that each hold some and want more can deadlock. V6 relies on kernel code never
  doing that. Worth remembering when translating the filesystem: it is the reason for V6's rule that code holds at
  most a couple of buffers at a time.
- **Next:** a host tool that builds a V6-format filesystem image (V6's `mkfs`), loaded into the RAM disk at boot;
  then the superblock and inodes (`alloc.c`, `iget.c`).
