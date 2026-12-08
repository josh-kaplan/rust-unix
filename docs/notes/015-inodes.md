# 015: Inodes in memory

**Step:** the kernel can fetch an inode from the disk, keep a working copy while it is in use, find or create any
block of the file it describes, write it back, and delete it. With this the kernel can do everything to a file
except find it by name.

**Files:** `kernel/src/iget.rs`, `kernel/src/inode.rs`, `kernel/src/subr.rs` (new); `kernel/src/alloc.rs`
(`ialloc`, `ifree`, `update`), `kernel/src/main.rs`, `kernel/src/slp.rs`, `kernel/src/sys1.rs`.

Note 013 describes an inode on the disk.

## The idea

**The inode table is a cache with reference counts.** While a file is in use the kernel keeps its inode in a table
in memory, `inode[NINODE]`, 100 entries. Unlike the buffer cache, entries here are not recycled when idle. An entry
exists exactly as long as something refers to it: an open file, a process's current directory, a lookup in
progress. `i_count` counts those references. `iget` adds one, reading the inode from disk if it is not in the
table; `iput` removes one, and when the last goes, writes the inode back if it changed and frees the entry.

There is at most one entry per inode, however many processes have the file open. That is what makes the table the
place to keep a file's lock, and why two processes that open the same file see each other's writes at once.

**Deleting is a side effect of `iput`.** A file has two counts. `i_nlink`, on the disk, is the number of directory
entries that name it. `i_count`, in memory only, is the number of users right now. The file's blocks are freed when
*both* are zero, and the test is in `iput`: on the last reference, if there are no links, truncate and free the
inode. So removing a file that a process still has open only removes the name. The process keeps reading and
writing, and the space comes back when it closes the file. UNIX programs rely on this for temporary files.

**The lock.** `iget` returns the inode locked (`ILOCK`), and the caller must unlock it: `iput` does, or `prele` to
keep the reference but drop the lock. A second `iget` of a locked inode sleeps until it is released, with the same
flag-plus-sleep pattern as the super block lock (note 014), here with a "wanted" bit (`IWANT`) so that `prele`
only calls `wakeup` if someone is waiting.

**`bmap`: from position in a file to block on the disk.** `bmap(ip, bn)` takes a logical block number (block 0 is
the first 512 bytes of the file) and returns the disk block that holds it. It implements the two layouts from note
013:

```
small file:   i_addr[bn]                                              bn 0..7
large file:   i_addr[bn/256]  ->  indirect block [bn%256]             bn 0..1791
              i_addr[7] -> double indirect [bn/256 - 7] -> indirect [bn%256]   up to 32767
```

It does more than look up. **If the block does not exist, `bmap` allocates it.** That is how a file grows: `write`
asks for a block number past the end and gets a fresh one. It is also how the layouts change: asking a small file
for block 8 makes `bmap` allocate an indirect block, move the eight addresses into it, and set `ILARG`.

Two consequences worth knowing. A file can have **holes**: writing at block 2,100 of an empty file allocates that
one block and the three blocks of pointers that lead to it, and nothing for blocks 0 to 2,099. And reading a hole
*also* allocates, because V6's `bmap` cannot tell a read from a write. Later systems return zeros and allocate
nothing.

## How V6 did it, and how we do

Line-for-line translations:

| V6 | Ours | What |
|---|---|---|
| `iget.c:iget` | `iget.rs:iget` | Find or load an inode; returns it locked with one more reference |
| `iget.c:iput` | `iget.rs:iput` | Drop a reference; on the last, write back, and delete if unlinked |
| `iget.c:iupdat` | `iget.rs:iupdat` | Write the inode to its disk block if `IUPD` or `IACC` is set |
| `iget.c:itrunc` | `iget.rs:itrunc` | Free every block of a file, through all levels of indirection |
| `pipe.c:prele` | `iget.rs:prele` | Unlock |
| `subr.c:bmap` | `subr.rs:bmap` | Above |
| `alloc.c:ialloc` | `alloc.rs:ialloc` | Allocate an inode, from the super block's cache or by scanning the disk |
| `alloc.c:ifree` | `alloc.rs:ifree` | Remember a freed inode in the cache, if there is room |
| `alloc.c:update` | `alloc.rs:update` | `sync`: write the super block, every changed inode, every delayed block |

`main` now does what V6's does after `iinit`: `iget`s the root directory twice, once as `rootdir` and once as
process 0's current directory `u.u_cdir`, and unlocks both. `newproc` gives the child the parent's current
directory and counts the reference; `exit` drops it.

**What had to change:**

- **An inode is an index** into `inode[]`, as buffers and processes are. A table entry that names "no inode" holds
  `NULL`, which is `usize::MAX`, not V6's 0: index 0 is a real entry.
- **The size is one number.** V6 keeps a 24-bit size as `i_size0` (8 bits) and `i_size1` (16 bits), because a
  PDP-11 integer is 16 bits, and every comparison goes through helper routines in assembly (`dpcmp`, `dpadd`). In
  memory ours is one `usize`. The split survives only on the disk.
- **Reading and writing the disk inode is explicit.** V6 copies words between the disk block and the in-core
  struct in a loop, relying on the two being laid out alike. `iread` and `iwrite` in `iget.rs` name each field.
  That is the same choice as for the super block (note 014).
- **A V6 off-by-one, made safe.** `itrunc` scans each indirect block backwards from `bp->b_addr+512`, one word
  *past* the end of the 512-byte block. This is why V6's buffers are 514 bytes long (`char buffers[NBUF][514]`).
  A literal translation would index out of bounds, so ours starts at the last word.
- **`panic` does not call `update`.** V6 syncs the disks before printing the panic message. With a RAM disk there
  is nothing worth saving, and a panic inside the filesystem could hang in `update` before the message appears.

## Measured

`alloc.c` is now fully translated: 314 lines of C, 222 lines of code in `alloc.rs`, plus 91 in `filsys.rs`.
`iget`, `iput`, `iupdat` and `itrunc` are 142 lines of `iget.c`; `iget.rs` is 180 lines of code, the extra being
`iread` and `iwrite`. `bmap` is 105 lines in C and 95 in Rust.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean. The shell boots; the root inode's reference
count stays at 4 (root, process 0, init, one child) across commands, including one that crashes.

With 36 temporary checks in `main`, not committed, all passing:

- The root inode: one table entry, two references, unlocked; mode, size, link count and first block as `mkfs`
  wrote them. `iget` again returns the same entry, locked, count 3; `iput` restores it.
- A new file from `ialloc`, grown with `bmap`: eight blocks as a small file; the ninth converts it to large and
  the new indirect block lists all nine; blocks 300, 1,791, 1,792, 2,100 and 32,767 reach the second indirect
  block, the last single one, and the double indirect one; block 32,768 gives `EFBIG`. Asking again returns the
  same blocks. The file used exactly 21 blocks: 14 of data and 7 of pointers.
- After `iput`, with the inode block pushed out of the cache, `iget` read the file back from the disk with every
  field and every block number intact.
- `update` wrote the super block.
- Link count set to 0 and `iput`: every one of the 21 blocks returned to the free list, the inode's mode on disk
  was 0, and the next `ialloc` reused it.
- 99 inodes held in core at once, then `Inode table overflow` and `ENFILE` at the next.
- `ialloc` until the disk had none left: 253 (256 less the 3 `mkfs` made), then `Out of inodes` and `ENOSPC`. All
  freed again. This runs the scan of the inode blocks three times.
- An inode number past the end of the disk is refused.
- Afterwards: the same number of free blocks as at the start, only the root in core, all 15 buffers free.

One thing the tests taught: the first inode `ialloc` hands out is **103**, not 4. The scan collects the first 100
free inodes, 4 to 103, and allocation takes from the end of the list.

**Not tested:** the sleeps on `ILOCK` and `s_ilock`, which need a second process inside the filesystem at the same
time. `IMOUNT` (there is no `mount`). Real hardware.

## Decisions and open questions

- **Agent's choices, in the spirit of the developer's "simplicity usually wins":** one `i_size`; explicit `iread` and
  `iwrite`; `NULL` as `usize::MAX`; no `update` in `panic`. Say if any should go the other way.
- **Security (`SECURITY(V6)` markers in `iget.rs`):**
  - *`iget` trusts inode numbers.* They come from directories and from the super block, both read from the disk.
    A number beyond the inode blocks makes the kernel treat file data as an inode. Memory-safe, since the driver
    refuses blocks past the end of the disk, but a crafted disk can make the kernel follow block numbers of its
    choosing. The fix is a range check against `s_isize`.
  - *A read error in `iget` can free an inode it never read*, because the cleanup calls `iput` on a table entry
    still holding the previous occupant's fields.
  - *`iput` unlocks whoever holds the lock.* `exit` gives up its current directory with `iput` without holding
    the lock, and could release a lock another process is asleep under. It cannot happen until something sleeps
    while holding an inode lock, which needs a real disk.
- **Security, not marked because it is the design:** reading a hole allocates blocks, so a process allowed to read
  a sparse file can consume disk space.
- **Next:** `namei`, which turns a path into an inode.
