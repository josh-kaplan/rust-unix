# 023: Pipes

**Step:** the `pipe` system call, and a shell that can write `one | two`, `< file` and `>> file`.

**Files:** `kernel/src/pipe.rs` (new: translated), `kernel/src/sys2.rs`, `fio.rs`, `file.rs`, `sysent.rs`;
`user/src/bin/sh.rs`, `user/src/bin/wc.rs` (new), `user/src/lib.rs`.

## The idea

**A pipe is a queue of bytes with a file descriptor at each end.** What one process writes to the writing end,
another reads from the reading end, in order. To both it looks like a file: `read`, `write`, `close`. That is the
point. `ls` writes to descriptor 1 and `wc` reads descriptor 0, neither knows about the other, and
`ls | wc` works without a line of code in either.

Three rules make it more than a buffer:

1. **A read from an empty pipe waits** until something is written.
2. **A write to a full pipe waits** until something is read. A pipe holds 4,096 bytes. This is what keeps a fast
   writer from running arbitrarily far ahead of a slow reader. (`cat /bin/ed | wc` moves 20 KiB through those
   4,096 bytes, the two processes taking turns.)
3. **When one end is closed for the last time, the other end finds out.** A reader of an empty pipe with no
   writer gets 0, the end of the file. A writer with no reader gets an error.

**Two processes come to share a pipe through `fork`.** `pipe` gives one process both ends. A child made by
`fork` has copies of all its parent's descriptors, so now both processes hold both ends, and each closes the
one it does not want. There is no way to open a pipe by name. (Named pipes came later.)

**Rule 3 has a consequence that catches everyone once.** "No writer" means *no process at all* has the writing
end open. After the forks the shell itself still has both ends. If it does not close them, `wc` waits for ever
for an end of file that cannot come, because the shell, which will never write anything, is still counted as a
writer.

## How V6 did it

`sys/ken/pipe.c`, 222 lines (Lions 7723 to 7889). It is short because **a V6 pipe is a file**: an inode on the
root disk that has no name in any directory. `readp` and `writep` call the ordinary `readi` and `writei`, and
the bytes sit in disk blocks, in the buffer cache, like any file's. The file is deleted when the pipe is closed,
because its link count is 0. The limit of 4,096 bytes is the largest file that needs no indirect blocks (note
013).

`pipe.c` reuses the inode's fields rather than add any:

| Field | In a file | In a pipe |
|---|---|---|
| `i_size` | Size of the file | Where the next write goes |
| `f_offset` of the reading end | Position in the file | How much has been read |
| `i_count` | References to the inode | 2 while both ends are open. Less means the other end has gone. |
| `IREAD` bit of `i_mode` | Owner may read | A reader is asleep, waiting for data |
| `IWRITE` bit of `i_mode` | Owner may write | A writer is asleep, waiting for room |

- **`pipe`** (Lions 7723) takes a free inode with `ialloc` and two file structures with `falloc`, one marked
  `FREAD|FPIPE` and the other `FWRITE|FPIPE`, both pointing at the inode. The two descriptors go back in `r0`
  and `r1`.
- **`writep`** (7805) loops: if no reader is left, fail with `EPIPE` and send the process the signal `SIGPIPE`;
  if the pipe is full, set `IWRITE` and sleep; otherwise write as much as fits at offset `i_size`, wake a
  sleeping reader, and go round again for the rest.
- **`readp`** (7758): if everything written has been read, set both the read offset and `i_size` back to 0, so
  the pipe is empty again, and wake a sleeping writer. Then, if there is no writer, return having read nothing;
  otherwise set `IREAD` and sleep. If there is data, read what there is, even if less was asked for.
- **`plock` and `prele`** (7862, 7882) lock the inode while either runs, since `readi` and `writei` can sleep
  waiting for the disk. `prele` is the unlock used for every inode, which is why it was already in `iget.rs`.
- **`sys/ken/fio.c:closef`** wakes both kinds of sleeper every time either end is closed, to look again.
- **`sys2.c:rdwr`** sends reads and writes of an `FPIPE` file to these two; `seek` refuses one (`ESPIPE`).

Note what the pipe is *not*: a circular buffer. The write position only goes forward, and it returns to 0 only
when the reader has caught up completely.

The sleeps use three "addresses" for one inode: `ip` for the lock, `ip+1` for a writer waiting for room and
`ip+2` for a reader waiting for data. A sleep channel is only a number that `sleep` and `wakeup` agree on (note
005), and these are three numbers nobody else will use.

## How we do it

A literal translation: 117 lines of code against 119 of C. The changes:

- The channels are `chan(&inode[ip]) + 1` and `+ 2` (`wchan`, `rchan`), which are V6's values.
- One `f_offset` and one `u_offset`, where V6 has two 16-bit words each.
- The descriptors come back in `x0` and `x1`, as `wait`'s two results do.
- **`TEMPORARY`: no `SIGPIPE`.** There are no signals yet. A writer with no reader gets the error `EPIPE` and
  no more. It matters for a program that ignores errors from `write` and never stops writing; none of ours
  does. To be added with `sig.c`.

**The shell** now splits a line into words properly, with `|`, `<`, `>` and `>>` as words of their own, so
`ls|wc` and `wc</tmp/a>/tmp/b` work. For a line with pipes it goes along the commands; for each but the last it
makes a pipe, forks, and in the child moves the pipe ends to descriptors 0 and 1 (`redirect`: close the
target, then `dup`, which returns the lowest free descriptor). The parent closes its copies at once. Then it
waits for all the children. `>> file` is `open` for writing and a `seek` to the end.

Since the shell and `ed` read their input a byte at a time (note 022), `sh < file` and `ed file < commands`
work, and so does `echo ,p | ed file`. That is a first, crude way to run a script.

**`wc`** is new: lines, words and bytes. A pipe needs something at the far end worth looking at.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in `kernel/` and `user/`.

**The committed build,** scripted: `ls /bin | wc`; `ls -l /bin|cat|cat|wc`, four processes and three pipes;
`cat /bin/ed | wc` giving the same counts as `wc /bin/ed`; `<`, `>` and `>>` with and without spaces, and with
a pipe; `sh < file` running three commands; `ed` driven from a file and from a pipe; a reader that dies
(`cat /bin/ed | crash`: `cat` reports error 32, `EPIPE`); `ls |`, `ls >`, a missing program on either side of
a pipe, a missing input file.

**With a temporary test program and system call, not committed,** 44 checks, run four times, all passing:

- One process: the descriptors; partial reads; `EBADF` for reading the writing end and the reverse; `ESPIPE`;
  `fstat`; a bad address for `read` or `write` (`EFAULT`) leaving the pipe usable; 4,096 bytes written without
  waiting and read back in pieces; end of file once the writer is closed; `EPIPE` once the reader is; a `dup`
  of the writing end keeping the pipe open.
- Two processes: 100,000 bytes child to parent and 50,000 parent to child, every byte checked; a read that
  waits two seconds for data; a waiting reader released by the writer exiting; a write that waits for room; a
  waiting writer released by the reader exiting.
- Limits: the seventh pipe in one process (`EMFILE`); a pipe when only one descriptor is free, which must give
  back the one it took; 20 children filling the table of open files (`ENFILE`, with 98 of 100 in use).
- 300 pipes made and closed. After every group: open files, inodes in core, inode references, free blocks, free
  buffers and free inodes on disk the same as at the start.

**Not tested:** real hardware. Running out of inodes while making a pipe.

**Seen, all V6's behaviour:**

- *An emptied pipe is not reset until the next `read` call.* A lone process that writes 5 bytes, reads them, and
  then writes 4,096 waits for ever: only 4,091 fit. My test did exactly that and hung. With a real reader it
  cannot happen, because the reader's next `read` does the reset before it sleeps.
- *A pipe's inode is not marked as allocated on the disk* until a `sync`. `ialloc` checks the inodes in memory
  before it trusts the disk, for this reason.
- *A process that only computes keeps the processor for up to 4 seconds.* V6 forces a reschedule when the
  clock's seconds are a multiple of 4. V6 also lowers a process's priority as it uses processor time, which we
  have not translated (`clock.c` lines 111 to 130), so ours is the cruder half.

## Decisions and open questions

- **Agent's choice: the shell waits for every command in a pipeline.** V6's waits for the last. Waiting for
  all leaves no finished children behind.
- **To raise: the pipe as a file on the root disk.** It is V6's design and the translation is literal. With a
  RAM disk it costs nothing. With a real SD card, every pipe will write blocks to the card. xv6 uses a
  512-byte circular buffer in memory instead, which is simpler to explain than the borrowed inode fields and
  never touches the disk. A candidate for the `idiomatic:` pass, or sooner if the developer prefers.
- **Security, kept from V6:** a pipe takes an inode, two of the 100 file structures and up to 8 disk blocks,
  and nothing limits how many a user makes. Twenty processes filled the file table in the test, after which
  nobody can open a file. The same is true of plain `open`; pipes make it easier. No marker in the code: it is
  the absence of quotas throughout, not a line.
- **Security, already marked:** `iput` unlocks an inode it did not lock (`iget.rs`, `SECURITY(V6)`). Closing
  one end of a pipe while the other end's process is asleep inside `readi` holding the pipe's lock is a case
  of it. With a RAM disk `readi` never sleeps.
- **Next:** shell scripts: variables, `if`, `while`, `test`, `sh file`.
