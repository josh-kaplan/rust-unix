# 017: Files — `open`, `read`, `write`, `close`, and the console as a file

**Step:** a user program can open a file by name and read or write it. The shell can `cat /etc/motd`, list a
directory, create a file with `echo text > file`, and remove one. The console stops being special: it is the file
`/dev/console`, and a program reads the keyboard and writes the screen with the same two system calls it uses on
any file. This is the step where the filesystem of notes 012 to 016 becomes visible from user mode.

**Files:** `kernel/src/file.rs`, `kernel/src/rdwri.rs` (new), `kernel/src/sys2.rs`, `kernel/src/fio.rs`,
`kernel/src/sys4.rs` (`unlink`, `sync`), `kernel/src/iget.rs` (`maknode`, `wdir`), `kernel/src/subr.rs` (`passc`,
`cpass`), `kernel/src/conf.rs` (`cdevsw`), `kernel/src/uart.rs`, `kernel/src/tty.rs`, `kernel/src/mmu.rs`
(`copyin`, `copyout`), `kernel/src/slp.rs`, `kernel/src/sys1.rs`, `kernel/src/sysent.rs`, `fs/proto`,
`user/src/lib.rs`, `user/src/bin/init.rs`.

## The idea

### Three tables between a program and its file

A program names an open file by a small number, a **file descriptor**. Getting from that number to bytes on the
disk goes through three tables, and each exists for a reason:

```
per process                 one for the system            one for the system
u.u_ofile[15]               file[100]                     inode[100]
+-----+                     +------------------+          +----------------------+
|  0  | ------------------> | f_flag  (r/w)    |          | i_mode, i_size       |
|  1  | ---+                | f_count          | -------> | i_addr[8]  (blocks)  |
|  2  |    |                | f_inode          |          | i_count              |
| ... |    |                | f_offset         |          +----------------------+
+-----+    |                +------------------+                     ^
           +--------------> | ...              | --------------------+
                            +------------------+
```

- **`u_ofile`, per process**, turns a descriptor into a pointer. Descriptors are private: my 3 and your 3 are
  unrelated.
- **`file`, the open file table,** holds what belongs to *one act of opening*: whether it was for reading or
  writing, and the **offset**, the position the next read or write starts at. There is one entry per `open` call,
  not one per file. Open the same file twice and you get two entries with two offsets.
- **`inode`** (note 015) holds what belongs to the file itself, once, however many times it is open.

The middle table looks redundant until `fork`. A child gets a copy of the parent's `u_ofile`, so both processes
point at the *same* `file` entry and share one offset. That is deliberate. It is why two commands run one after
the other with their output in the same file do not overwrite each other: the second starts where the first
stopped. `f_count` counts the descriptors pointing at an entry, and the entry is free when it reaches 0.

### A device is a file

The second idea is the one UNIX is known for. A **special file** is an inode whose type says "character device"
or "block device" and whose `i_addr[0]` holds a device number in place of a block number. Opening it works like
opening any file: `namei` finds the inode, permissions are checked from its mode bits, a descriptor comes back.
Only at the last moment, in `readi` and `writei`, does the kernel look at the type and call the driver.

The driver is found the same way as for a disk (note 012): the **major** number picks a row of a table,
`cdevsw` for character devices, and the **minor** number is passed to the driver. Our `cdevsw` has one row, the
console.

What this buys: `cat` copies descriptor 0 to descriptor 1 and has no idea whether either is a terminal, a file
on disk, or (later) a pipe. Access to devices is controlled by ordinary file permissions. No program needs a
special "print on the terminal" call.

## How V6 did it

**`open`** (`sys/ken/sys2.c`, Lions 5765). `namei` turns the path into a locked inode. `open1` then checks
permission with `access`, calls `falloc`, and calls `openi`.

- `fio.c:falloc` calls `ufalloc`, which finds the **lowest** free slot in `u_ofile`, then finds a `file` entry
  with `f_count` 0. "Lowest free" is a promise programs rely on: the shell redirects output by closing descriptor
  1 and creating a file, which is therefore given 1.
- `fio.c:openi` does nothing for an ordinary file. For a special file it checks the major number against the size
  of the table and calls the driver's `d_open`.

**`read` and `write`** both go to `sys2.c:rdwr`. It finds the `file` entry with `getf`, checks the entry was
opened for that direction, and then sets up the transfer in the `u` area: `u_base` (the user's buffer), `u_count`
(how many bytes), `u_offset` (copied from `f_offset`), `u_segflg` (0: the buffer is in user space). Then it calls
`readi` or `writei` with the inode, and afterwards advances `f_offset` by however much `u_count` went down.

Passing the request in `u` instead of as arguments is V6's habit (note 016), and here it has a use: the driver
for a character device gets no arguments either, and takes characters one at a time with `subr.c:cpass` or hands
them back with `passc`, which do the bookkeeping on those same fields.

**`rdwri.c:readi`** (Lions 6221) is a loop, one disk block per turn:

1. Split the offset into a block number within the file (`offset >> 9`) and a position within that block
   (`offset & 0777`). Take the smaller of what is left in the block, what the caller asked for, and what is left
   in the file.
2. `bmap` (note 015) turns the block number within the file into a block number on the disk.
3. `bread` the block, or `breada` if the previous read was of the block before: a program reading in order gets
   the next block fetched ahead of time.
4. `iomove` copies the bytes to the user and advances `u_base` and `u_offset` and reduces `u_count`.
5. `brelse`. Loop until the count is used up or an error is set.

**`writei`** is the same loop with three differences. `bmap` allocates blocks the file does not have. If the whole
block is being overwritten there is no point reading it first, so it uses `getblk` rather than `bread`. And the
buffer is released with `bawrite` (start writing now) if the write reached the end of the block and `bdwrite`
(write later, note 012) if it did not, on the guess that more is coming. After each block the file's size is
raised if the offset has passed it.

**`creat`** calls `namei` with flag 1. If the file exists it is truncated (`itrunc`). If not, `namei` has left the
parent directory, the name and a free slot in the `u` area (note 016), and `iget.c:maknode` allocates an inode
and calls `wdir`, which writes the 16-byte entry *with `writei`*, into the directory as a file. The kernel
writes a directory with the same routine a program uses to write a file, with `u_segflg` 1 to say the data is in
the kernel.

**`close`** clears the descriptor and calls `closef`, which drops `f_count`; on the last reference `closei` calls
the driver's `d_close` for a device and `iput`s the inode.

**`unlink`** (`sys4.c`) calls `namei` with flag 2 to get the directory, overwrites the entry's inode number
with 0, and takes one off the inode's link count. It does not free anything. `iput` frees a file when the link
count is 0 *and* the last reference goes (note 015), so a file that is open when it is removed lives until it is
closed. Programs use that for temporary files.

**`fork` and `exit`.** `newproc` adds one to `f_count` for every open file of the parent. `exit` closes them
all, which is why a program does not have to.

## How we do it

A literal translation of `rdwri.c` and of the parts of `sys2.c` and `fio.c` listed at the top of each file. A
file pointer `fp` is an index into `file`, as with processes, buffers and inodes.

| | V6 | Ours |
|---|---|---|
| Path argument | A word after the `sys` instruction | `x1`. `trap` copies it to `u_dirp` |
| Descriptor for `read`/`write`/`close`/`seek` | `r0` | `x0` |
| `iomove` to user space | `copyin`/`copyout` in assembly when everything is at an even address, byte by byte otherwise | Always `copyin`/`copyout`, which are loops over `fubyte`/`subyte` |
| `u_segflg` = 1 | `u_base` is any kernel address | `u_base` is an offset into `u_dent` (see below) |
| `seek` | Six modes; 3 to 5 count in blocks | Three. V6's offset argument is 16 bits; ours is 64 |
| The console | `/dev/tty8`, `klopen` etc. in `dmr/kl.c` | `/dev/console`, the same four functions in `uart.rs` |
| Pipes | `FPIPE` cases in `rdwr`, `closef`, `seek` | Left out, with a comment at each |

**Kernel-space I/O is confined to the directory entry.** V6's `u_segflg` lets `readi` and `writei` copy to or
from any kernel address in `u_base`. Translating that literally means turning an integer into a pointer and
writing through it, which is exactly what Rust is for avoiding. So far the only kernel-space transfers are of
the directory entry `u_dent`: `wdir` writing a new one and `unlink` clearing one. So with `u_segflg` set,
`u_base` is an offset into `u_dent`, and `passc` and `cpass` refuse anything outside it. No `unsafe`. `exec`
will want to read a file's header into kernel memory and will need this widened.

**User pointers.** Every byte to or from user space goes through `fubyte` or `subyte` (note 008), which check
the address against the process's page table and its permissions. A `read` into the program's own text, which is
mapped read-only, fails with `EFAULT` like any other bad address.

**The console.** `uart.rs` has V6's four driver functions. `klopen` turns on receive interrupts, which `main`
used to do at boot; a consequence is that nothing typed is seen until some process has opened the console.
`klread` and `klwrite` call `ttread` and `ttwrite` in `tty.rs`, which is still the stand-in from note 009, now
changed to take its buffer from the `u` area through `passc` and `cpass` instead of from arguments. `read` and
`write` no longer ignore the file descriptor, which retires the project's first `TEMPORARY` shortcut.

**New system calls:** 5 `open`, 6 `close`, 8 `creat`, 10 `unlink`, 19 `seek`, 36 `sync`, with V6's numbers.

### The filesystem image

`fs/proto` gains `/dev/console`, a character device with major 0 and minor 0 and mode 622, and an empty `/tmp`
with mode 777.

### The shell

`user/src/lib.rs` has a stub for each new call. Those that take a name copy it to a small buffer to add the
terminating zero byte the kernel expects.

`init` starts by opening `/dev/console` three times, giving descriptors 0, 1 and 2, which every later process
inherits. (V6's `init` opens once and calls `dup` twice. There is no `dup` yet.) Before this step the kernel
wired every process to the console; now a process has it only because an ancestor opened it.

New built-in commands: `cat [file]`, `ls [dir]`, `rm file`, `sync`. And output redirection, done V6's way
(`source/s2/sh.c`): after `fork`, the child closes descriptor 1 and calls `creat`, which returns the lowest free
descriptor, 1. The command then runs unchanged. The parent's descriptor 1 is untouched, because the child's
`u_ofile` is a copy.

`ls` shows something that later systems took away: in V6 a directory can be opened and read like any file, and
`ls` is a program that reads 16-byte records. There is no `stat` call yet, so `ls` cannot tell a directory from
a file and will print nonsense for `ls /etc/motd`.

Try: `cat > /tmp/note`, type some lines, end with control-D on an empty line; then `cat /tmp/note`.

## Measured

Lines of C (functions translated, with their comments) against lines of Rust code (comments and blank lines not
counted, so the comparison flatters Rust a little):

| | C, about | Rust |
|---|---|---|
| `rdwri.c`: `readi`, `writei`, `iomove` | 170 | 140 |
| `sys2.c`: `read` to `seek` | 190 | 126 |
| `fio.c` without `owner` | 235 | 132 |
| `file.h` | 19 | 18 |

`seek` accounts for much of the `sys2` difference (three modes dropped), and pipes for some of the rest. Elsewhere
the translation is line for line, and the `.load(Relaxed)` noise is as bad here as in the buffer cache.

## What was tested

All in QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in `kernel/` and `user/`; `cargo test`
passes in `mkfs/` (4 tests).

**The committed build**, with scripted keyboard input: `cat /etc/motd`; `ls`, `ls /dev`, `ls /tmp`;
`echo hello there > /tmp/a` then `cat /tmp/a`; `rm /tmp/a` then `cat /tmp/a` (error 2, `ENOENT`);
`cat > /tmp/c` with two typed lines, one corrected with backspace, ended by control-D; `cat` alone echoing
lines, and a part line pushed through with control-D; `ls /tmp > /tmp/l`; a redirection to a directory that does
not exist; `crash > /tmp/z` (the kernel ended the process and closed its files); `time` (now a date in December
2026, from the super block); `sync`.

**With a temporary test command and a temporary system call, neither committed,** 84 checks, run twice in one
boot. 83 passed both times; the other is the finding at the end of this section. The system call reported the number of `file` entries in use, inodes in core, inode references, and free
blocks and free inodes counted from the disk. The image had four extra device files for this.

- **Reading and writing:** end of file returns 0; `seek` from the start, the current position and the end;
  overwriting in the middle leaves the size alone; a gap left by seeking past the end reads as zeros; `creat` of
  an existing file empties it and gives back its blocks.
- **Large files:** 300,000 bytes written in 700-byte pieces and read back in 333-byte pieces, using exactly 589
  blocks (586 of data and 3 indirect); 950,000 bytes, which needs the double-indirect block, using exactly 1,865.
  Every byte compared. All blocks back after `rm`.
- **A full disk:** writing until `ENOSPC` gave about 1 MiB (1,031,168 bytes on that run), then 0 free blocks;
  all of it read back correctly; removed and filled again to the same byte.
- **Sharing:** a child reads 4 bytes from an inherited descriptor and the parent's next read continues after
  them; a second `open` of the same file starts at 0.
- **Remove while open:** the name goes at once, reads still work, the inode is freed by the last `close` and not
  before.
- **Limits:** the 13th open file in a process fails with `EMFILE`; with nine processes holding files, the 98th
  in the system fails with `ENFILE` and the kernel prints `no file`.
- **Bad arguments:** a path, a read buffer or a write buffer at a kernel address, at an unmapped address, or (for
  read) in the program's read-only text: `EFAULT`, and the file offset does not move. Bad, closed and enormous
  descriptors: `EBADF`. Reading a file opened for writing and the reverse: `EBADF`. Opening a directory for
  writing: `EISDIR`. A file used as a directory: `ENOTDIR`.
- **Devices:** a character device with a major number that has no driver, a console with minor 1, a block device
  with no driver: `ENXIO` at open. The RAM disk opened as a block device file: the super block read at byte 512,
  and `EIO` past the end. (This is the only test of the block-device branches of `readi`; the committed image has
  no such file.)
- **No leaks:** after every group, `file` entries in use, inodes in core, inode references and free blocks were
  what they were before. Free inodes were too, with the one exception below.

**Found by the tests: a failed `creat` on a full disk loses an inode.** With the disk full, new files could be
created in `/tmp` until its directory needed a second block. That `creat` failed with `ENOSPC`, correctly, but
the count of free inodes was one lower afterwards, each time. See *Decisions*.

**Not tested:** real hardware. Permission checks through the system calls as anyone but the super-user: every
process is still user 0, and there is no `setuid` call yet (`access` itself was tested in note 016). Two
processes writing one file at once.

## Decisions and open questions

- **Security, `SECURITY(V6)`, found here: `maknode` leaks an inode when the directory cannot grow.** It allocates
  the inode, then `wdir` fails to write the entry, and the inode is left allocated with one link and no name. Any
  user who can fill the disk can use up the inodes. Kept, marked in `iget.rs:maknode`, to be fixed in its own
  `security:` commit as the rules say. The fix is small: on an error from `wdir`, set the link count to 0
  so that `iput` frees it.
- **Security: V6 does not lock a file while reading or writing it.** `rdwr` calls `readi` and `writei` on an
  unlocked inode. Two processes writing the same file can interleave whenever one sleeps for a disk block, and a
  writer growing a file can race with another's `bmap`. With a RAM disk nothing ever sleeps there, so it cannot
  happen yet. It becomes real with the SD card driver. Later systems lock the inode for the whole call. Not yet
  marked in the code; say if you want it marked now.
- **Security: the super-user can unlink a directory.** V6 allows it and relies on the `rm` program to refuse.
  Everything runs as the super-user for now and our `rm` cannot check (no `stat`), so `rm /etc` removes the name
  and orphans what was in it. The RAM disk is rebuilt at every boot, so the damage does not last.
- **Agent's choice, developer to confirm: `u_segflg` = 1 means "an offset into `u_dent`".** Described above. The
  alternative closest to V6 is a raw kernel pointer in `u_base` and an `unsafe` copy.
- **Agent's choice: `/dev/console`**, where V6 has `/dev/tty8`. The V6 name records which serial line the
  console was on a particular PDP-11.
- **Agent's choice: `unlink` and `sync` are in this step,** beyond the four calls asked for. A shell that can
  create files and not remove them fills `/tmp` in a session, and both are a few lines.
- **A partial write that ends in an error reports only the error.** V6's `rdwr` puts the byte count in `r0` and
  `trap` then replaces it with the error number. Kept. A program cannot tell how much of its last `write` reached
  a full disk.
- **Reading a gap in a file allocates the block** (note 015, unchanged): `bmap` cannot tell a read from a write.
- **Open: the kernel image has grown to 3.4 MiB, 0.8 MiB of it zeros.** Since note 015 the `u` areas have fields
  whose initial value is not zero (`NULL` is `usize::MAX`), which moves the whole array, kernel stacks included,
  from the zero-filled section into the image. Harmless, but wasteful. Keeping the kernel stacks in an array of
  their own would undo it. Recommended as a small separate change.
- **Next:** `exec`, which is what turns the built-in commands into programs in `user/src/bin/`, each a file in
  `/bin`. Then `stat`, `chdir`, `link`, `mknod` and `dup` as programs need them.
