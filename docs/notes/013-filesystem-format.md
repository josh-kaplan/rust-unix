# 013: The filesystem on disk, and `mkfs`

**Step:** the RAM disk now starts with a real V6 filesystem on it, built at compile time by a host program, `mkfs`,
translated from V6's own. The kernel does not understand the filesystem yet. This step is about the *format*: what
the bytes on the disk mean.

**Files:** `mkfs/` (new host crate), `fs/proto`, `fs/motd`, `kernel/src/rd.rs`, `kernel/Makefile`.

## The idea

The buffer cache (note 012) gives the kernel a disk that is an array of numbered 512-byte blocks. A filesystem is
a set of conventions for those blocks that answers three questions:

1. **Given a file, where are its bytes?** Each file has an **inode**: a small fixed-size record holding the file's
   type, owner, permissions, size, and the numbers of the blocks its contents are in. An inode has a number, and
   the number is all the kernel needs to find it, because inodes sit in a table at a known place.
2. **Given a name, which file is it?** A **directory** is a file whose contents are a list of (inode number, name)
   pairs. That is the only place names exist. An inode does not know its own name, and can have several: that is
   a hard link, and `i_nlink` counts them.
3. **Which blocks and inodes are unused?** Free lists, rooted in the **super block**.

Everything else in a UNIX filesystem is built from those three.

## The V6 format

```
block 0             boot block. A PDP-11 bootstrap program. We leave it empty.
block 1             super block (sys/filsys.h)
blocks 2 .. 2+isize inodes, 16 per block, 32 bytes each (sys/ino.h)
the rest            data blocks
```

Every number is a 16-bit little-endian word unless it says otherwise. The PDP-11 and the Pi agree on byte order
within a word, so no swapping is needed. They disagree on 32-bit numbers: the PDP-11 stores the **high word
first**. Times and file sizes are affected, and it is the classic V6 porting trap.

### The super block

| Words | Field | Meaning |
|---|---|---|
| 0 | `s_isize` | Number of blocks of inodes |
| 1 | `s_fsize` | Number of blocks in the whole filesystem |
| 2 | `s_nfree` | How many entries of `s_free` are in use |
| 3–102 | `s_free[100]` | A cache of free block numbers |
| 103 | `s_ninode` | How many entries of `s_inode` are in use |
| 104–203 | `s_inode[100]` | A cache of free inode numbers |
| 204–205 | four byte flags | Locks and "modified" flags, meaningful only in a running kernel |
| 206–207 | `s_time` | Time of last update, high word first |

**The free block list** is the clever part. The super block holds up to 100 free block numbers. `s_free[0]` is
special: that block is free, and it also *contains* the next batch: a count and 100 more numbers, in the same
layout as `s_nfree` and `s_free`. The first of those contains the batch after that. A block number of 0 ends the
chain.

So allocating a block is usually `return s_free[--s_nfree]`, with no disk access, and only every hundredth
allocation reads a block to refill the cache. Freeing is the reverse: when the cache is full, it is written *into
the block being freed*, which becomes the new head of the chain. The free list costs no space, because it is
stored in the free blocks themselves.

**Free inodes** are simpler. `s_inode` is only a cache. When it runs out, the kernel scans the inode blocks for
inodes whose "allocated" bit is clear. `mkfs` leaves `s_ninode` at 0, so the first allocation does that scan.

### An inode on disk

| Bytes | Field | Meaning |
|---|---|---|
| 0–1 | `i_mode` | Type and permissions, below |
| 2 | `i_nlink` | Number of directory entries naming this inode |
| 3, 4 | `i_uid`, `i_gid` | Owner and group, one byte each |
| 5 | `i_size0` | High 8 bits of the size |
| 6–7 | `i_size1` | Low 16 bits of the size |
| 8–23 | `i_addr[8]` | Block numbers |
| 24–27 | `i_atime` | Time last read, high word first |
| 28–31 | `i_mtime` | Time last changed |

Inode numbers start at 1 (0 means "no inode" in a directory entry). Inode `n` is at byte `(n - 1) * 32` of the
inode area, which the code writes as block `(n + 31) / 16`, offset `((n + 31) % 16) * 32`. Inode 1 is the root
directory, always.

`i_mode` bits, in octal: `100000` allocated; `060000` the type (`040000` directory, `020000` character device,
`060000` block device, 0 a regular file); `010000` large file; `004000` and `002000` set-user-id and
set-group-id; the low nine bits the familiar `rwxrwxrwx`.

**Where a file's blocks are.** A file size is 24 bits, so a file can be up to 16 MiB.

- A **small file** (the large bit clear) is at most 8 blocks, 4,096 bytes, and `i_addr` holds their numbers
  directly.
- A **large file** has **indirect blocks**: each `i_addr` entry names a block that holds 256 block numbers. The
  first seven work that way (7 × 256 blocks, about 900 KiB). The eighth is doubly indirect: it names a block of 256
  indirect blocks.

A file changes from small to large when it outgrows 8 blocks, and the kernel rewrites its `i_addr` when that
happens. `mkfs` only ever fills in the first indirect block, so it can make files of up to 255 blocks.

For a device file, `i_addr[0]` holds the device number instead: major in the high byte, minor in the low.

### A directory

A directory's contents are 16-byte entries: a 2-byte inode number and a 14-byte name, padded with zero bytes. A name
of exactly 14 characters has no terminator. An inode number of 0 marks an unused entry. Every directory begins
with entries for `.` (itself) and `..` (its parent); the root is its own parent. Those entries are real links,
which is why an empty directory has a link count of 2 and each subdirectory adds one to its parent's.

## `mkfs`

`mkfs/src/main.rs` is a translation of `source/s2/mkfs.c`, which is 504 lines and a good guide to the format
because it does only the simple cases. It runs on the build machine, not the Pi.

It reads a **prototype file**, `fs/proto`, which lists what goes on the disk:

```
2048 16                          size in blocks; blocks of inodes
d--755 0 0                       the root: a directory, mode 755, uid 0, gid 0
    etc   d--755 0 0             a directory called etc
        motd  ---644 0 0 motd    a regular file; its contents come from fs/motd
    $                            end of etc
$                                end of the root
```

and works in the order V6's does: `bflist` puts every data block on the free list, highest first, so that they
are later allocated lowest first; `cfile` recurses through the prototype creating each file, taking blocks with
`alloc` exactly as the kernel will; and last the super block is written.

Differences from V6, all listed at the top of the file. The image is built in memory and written once, which is
what lets the tests call it. The boot block, the "prototype is just a number" shorthand and the free-list
interleaving for spinning disks are dropped. One V6 bug is not reproduced: V6's `mkfs` adds to `i_size1` only, so a
file of 64 KiB or more gets the wrong size; ours sets `i_size0`.

### This step has real tests

`mkfs` is an ordinary host program, so `cargo test` works (run it in `mkfs/`). The tests build images and read
them back with a small independent reader, the way the kernel will: the super block fields and the word order of
the time; a tree with a subdirectory, a device file, an empty file, link counts, uid and gid; files of exactly 8
blocks (small), one byte more (large), and 70,000 bytes (needs `i_size0`); and a check that every data block is
either on the free list or in exactly one file.

## Getting the image into the kernel

The Makefile runs `mkfs` to produce `fs/fs.img`, 1 MiB, and `kernel/src/rd.rs` embeds it with `include_bytes!` as
the *initial value* of the RAM disk array. The linker puts the array in the kernel's writable data section, so
the firmware loads the filesystem into memory along with the kernel and there is no code at boot to copy it.
`kernel8.img` grows from about 37 KiB to 2.5 MiB (1.5 MiB of that is the gap up to where the data section starts).

The size of the disk now comes from the image: change the first number in `fs/proto` and the kernel follows.

That initial value needs the project's first `unsafe` outside hardware access: a `transmute` from an array of bytes
to an array of atomic bytes, which have the same representation. See *Decisions*.

## Measured

`mkfs.c` is 504 lines; `mkfs/src/main.rs` is 356 lines of code plus comments, with slightly fewer features. No
real difference. The tests are another 161.

## What was tested

- `cargo test` in `mkfs/`: 4 tests pass. `cargo fmt --check` and `cargo clippy` are clean in `mkfs/` and
  `kernel/`.
- In QEMU, with temporary code in `main` that was not committed, the kernel read through the buffer cache:
  the super block (`isize 16 fsize 2048`, and a time that matched the build time); inode 1, a directory of 48
  bytes; its entry `etc`, inode 2; that directory's entry `motd`, inode 3, mode `100644`, 23 bytes; and the
  contents, `Welcome to os-unix-v6.` It then changed a byte, wrote the block, pushed it out of the cache and read
  the change back, so the embedded disk is writable. Block 2048 gave `EIO`.
- The committed kernel boots and runs the shell as before. It does not touch the disk, so the compiler leaves the
  RAM disk out of that build entirely; the sizes above are from the test build.
- **Not tested:** real hardware, in particular that the firmware is happy with a 2.5 MiB `kernel8.img` (it should
  be: kernels are routinely far larger).

## Decisions and open questions

- **Developer decisions (2026-12-06):** a host `mkfs` crate, run by the Makefile, with the image embedded in the
  kernel. Buffers as indexes confirmed. The library/binary split for host tests is deferred. Recorded in
  `CLAUDE.md`.
- **Changed from what was proposed: the image is not copied at boot; it is the RAM disk's initial contents.**
  Copying would keep two copies in memory, and the read-only copy would have to fit, with all the kernel's code,
  in the 1.5 MiB the linker script allows before the data section. The cost is one `unsafe` `transmute`, with a
  `SAFETY` comment. The safe alternative is a copy loop in `main` and a smaller filesystem. Developer to confirm.
- **Agent's choice: translate V6's `mkfs` and its prototype file**, where a tool that copies a host directory
  tree would be more convenient to use. The prototype makes owners and modes explicit, which a host directory
  cannot, and the V6 source is the best documentation of the format.
- **Agent's choice: files get the build time.** V6's `iinit` sets the system clock from the super block's time,
  and the Pi has no battery-backed clock, so this will give the kernel a roughly right date. The Makefile only
  rebuilds the image when its inputs change.
- **Agent's choice: 2,048 blocks, 256 inodes.** Easy to change in `fs/proto`.
- **Security:** the kernel must treat everything on a disk as untrusted input: block numbers out of range, sizes
  that disagree with the blocks, directory entries naming inodes that do not exist. V6 trusts all of it. Each
  such place in the coming translation gets a `SECURITY(V6)` marker. A disk image is the first *file format* the
  kernel parses.
- **Next:** the super block in the kernel: `iinit`, and `alloc`, `free`, `ialloc`, `ifree` from
  `sys/ken/alloc.c`. Then in-memory inodes (`iget.c`).
