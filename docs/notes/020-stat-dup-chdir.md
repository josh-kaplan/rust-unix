# 020: `stat`, `fstat`, `dup` and `chdir`

**Step:** four small system calls, and what they make possible in user programs: `ls -l`, `pwd`, `cd`, an `rm`
that refuses directories, a `cp` that keeps permissions, and an `init` that opens the terminal once. This is the
first step of the "usable system" milestone in `CLAUDE.md`.

**Files:** `kernel/src/sys3.rs` (new: `stat`, `fstat`, `stat1`, `dup`), `kernel/src/sys4.rs` (`chdir`),
`kernel/src/sysent.rs`; `user/src/lib.rs`, `user/src/bin/ls.rs`, `pwd.rs` (new), `sh.rs`, `rm.rs`, `cp.rs`,
`init.rs`.

## The idea

**`stat` is the inode, shown to a program.** A directory holds names and inode numbers and nothing else (note
013). Everything else there is to know about a file (its type, permissions, owner, size, link count, times, even
which disk blocks it occupies) is in the inode, and `stat` copies the inode out. `fstat` does the same for a
file that is already open. This is why `ls` is fast and `ls -l` is slower: the first reads one file, the
directory; the second also looks up every name in it.

**`dup` makes a second descriptor for the same open file.** Not a second `open`: both descriptors point at one
entry in the file table (note 017), so they share an offset, exactly as a parent and child do after `fork`. Its
main use is in the next steps: giving a program a pipe or a file as its descriptor 0 or 1.

**The current directory is an inode the process holds.** `u_cdir` is a reference to an inode, taken at `fork`
and released at `exit`. `namei` starts there for any path that does not begin with `/` (note 016). `chdir`
swaps the reference for another. Three things follow:

- The kernel does not know the *name* of the current directory, only its inode, and an inode does not know its
  own name. `pwd` has to work it out (below).
- The current directory belongs to a process, and a child gets a copy. So `cd` cannot be a program: it would
  change its own directory and exit. It is the first command the shell has to carry out itself.
- A directory that is someone's current directory has a reference, so it cannot disappear under them even if
  it is unlinked: the same rule as an open file.

## How V6 did it

- **`sys/ken/sys3.c:stat1`** calls `iupdat` so the disk copy is current, then copies 14 words straight out of
  the in-core inode starting at `i_dev` (V6 lays the structure out so that this works), and 4 more words, the
  two times, from the disk inode, which is the only place they are kept. 36 bytes in all.
- **`sys3.c:dup`** is `getf`, `ufalloc`, and `f_count++`.
- **`sys/ken/sys4.c:chdir`** is `namei`, a check that the result is a directory the process may search, then
  `iput(u.u_cdir); u.u_cdir = ip`.
- **`source/s2/pwd.c`** finds the inode number of `.`, opens `..` and reads entries until it finds that
  number, which gives the last component of the name. Then it does `chdir("..")` and repeats, until `.` is
  inode 1, the root.

## How we do it

Literal translations. The differences:

| | V6 | Ours |
|---|---|---|
| The 36 bytes | Copied from the in-core inode as it lies | Assembled from the fields, in V6's layout exactly |
| A bad buffer address | Ignored: `suword`'s result is not checked | `EFAULT` |
| `pwd` at the root | `ckroot`, which copes with mounted filesystems | Stops at inode 1: there is one filesystem |

The user library's `Stat` unpacks the 36 bytes into named fields.

**User programs:**

- `ls -l` prints type, permissions, link count, owner and size; for a device, its major and minor numbers in
  place of a size. `ls file` now works.
- `pwd` is V6's method.
- `sh` has `cd`, built in. With no argument it goes to `/`.
- `rm` refuses a directory. `cp` gives the copy the original's permissions, so a copied program can be run.
- `init` opens `/dev/console` once and calls `dup` twice, as V6's does.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in `kernel/` and `user/`.

**The committed build,** scripted: `ls -l /`, `ls -l /dev /etc/motd` (the console shows as `crw--w--w-` with
`0, 0`); `pwd` at `/`, in `/etc`, in `/tmp`, and after `cd ..`; `cd` to a missing name and to a file; `cd` with
no argument; relative names after `cd` (`cat motd`, `echo hi > f`); `rm /tmp` refused; `cp /bin/echo /tmp/e`
and then `/tmp/e` runs.

**With a temporary test program and system call, not committed,** 34 checks, run twice, all passing:

- `stat`: size, mode, links and owner of a file, the root (inode 1, six links) and the console; a missing name;
  the result buffer at a kernel address and in read-only memory, and the path at a kernel address (`EFAULT`).
- `fstat`: a new file, then the same file after a write (larger, a block allocated, same inode); agreement
  with `stat`; a bad descriptor.
- `dup`: the lowest free descriptor; a shared offset; still usable after the original is closed; twelve
  descriptors on one file structure, then `EMFILE`; bad descriptors.
- `chdir`: absolute, relative and `..`; a file (`ENOTDIR`); a missing name; a bad pointer; a failed `chdir`
  leaves the directory unchanged; a child inherits the directory and changing it does not move the parent; 600
  calls, a third of them failing, leave the count of inode references unchanged.

**Not tested:** real hardware. `chdir` into a directory without search permission, as a user other than root.

## Decisions and open questions

- **Agent's choice: the `stat` buffer keeps V6's 36-byte layout,** 16-bit fields and all. It is a format
  boundary, and it matches the disk inode. The cost is that a POSIX `struct stat` is different, so this will
  change if POSIX compatibility is taken up.
- **`ls -l` shows a number for the owner and no date.** Names need `/etc/passwd`, and dates need a routine to
  turn seconds into a calendar date. Both are easy to add when wanted.
- **Next:** `link` and `mknod`, and with them `mkdir`, `rmdir`, `mv` and `ln`.
