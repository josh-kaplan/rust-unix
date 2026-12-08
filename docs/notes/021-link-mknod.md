# 021: `link` and `mknod` — more names, and directories

**Step:** two system calls, and the programs built on them: `mkdir`, `rmdir`, `ln` and `mv`. Directories can now
be made and removed from the shell.

**Files:** `kernel/src/sys2.rs` (`link`, `mknod`), `kernel/src/sysent.rs`; `user/src/lib.rs`,
`user/src/bin/mkdir.rs`, `rmdir.rs`, `ln.rs`, `mv.rs` (all new).

## The idea

**A name is a directory entry, and a file may have several.** `link(old, new)` writes one more entry holding the
same inode number and adds one to the inode's link count. Nothing is copied. The two names are equals: there is
no "original". `unlink` (note 017) removes an entry and takes one off the count, and the file is freed when the
count reaches zero and nobody has it open. This is why removing a file is called *unlink*, and why there is no
"delete file" call at all.

**V6 has no `mkdir` and no `rename`.** Both are done by programs, out of smaller calls:

```
mkdir d                             mv a b
  mknod("d", directory)               unlink("b")       if it exists
  link("d", "d/.")                    link("a", "b")
  link(parent, "d/..")                unlink("a")
```

A directory is an ordinary file of entries with a type bit set, and `.` and `..` are ordinary links. That
explains two numbers `ls -l` shows: a new directory has **2** links (its name in the parent, and its own `.`),
and each subdirectory adds **1** to its parent's count (the child's `..`).

The price of doing it in pieces is that each can be interrupted half-way. A `mkdir` that dies after `mknod`
leaves a directory with no `.` or `..`. A crash in the middle of `mv` leaves the file with two names (harmless)
and if the order were reversed would leave it with none. Later systems made both into system calls for exactly
this reason: `mkdir` and `rename` in 4.2BSD.

**`mknod` makes an inode of any type**, which is how device files come to exist too: `mknod("/dev/console",
character device, major and minor)`. Because it can make directories without `.` and `..`, and device files that
name any device, it is for the super-user only. So is linking to or unlinking a directory, since extra links to
directories turn the tree into a graph with loops. V6 therefore installs `mkdir` and `rmdir` set-user-id root,
and those programs do the permission checks themselves.

## How V6 did it

- **`sys/ken/sys2.c:link`** looks up the existing file, refuses if it already has 127 links (the count on disk
  is a signed byte) or is a directory and the caller is not root, then *unlocks the inode* before looking up the
  new name. `namei` on the second name may pass through the same inode (linking a directory into itself, as
  `mkdir` does for `.`), and would sleep for ever on a lock its own process holds. Then `namei` with the
  "create" flag: if the name exists, `EEXIST`; otherwise it has left the parent directory in `u_pdir`, and
  `wdir` writes the entry. Both must be on the same device (`EXDEV`): an inode number means nothing on another
  disk.
- **`sys2.c:mknod`** is `suser`, `namei` to check the name is free, `maknode` with the caller's mode word
  as it is, and the third argument stored in `i_addr[0]`.
- **`source/s2/mkdir.s`, `rmdir.s`, `mv.c`, `source/s1/ln.c`** are the programs.

## How we do it

`link` and `mknod` are literal translations. `mknod` keeps only the low 16 bits of its third argument, which is
all that fits on the disk.

The four programs are new, written to do what V6's do:

- **`mkdir`** makes directories with mode 755 where V6 uses 777.
- **`rmdir`** checks that the directory holds nothing but `.` and `..` before unlinking those and the name. The
  kernel does not check: an `unlink` of a directory by root just removes the entry.
- **`ln file [name]`** refuses a directory.
- **`mv from to`** renames, or moves into a directory if `to` is one. It renames a directory only within the
  same parent, because moving it elsewhere would leave its `..` pointing at the old one.

The library gains `link`, `mknod`, and two helpers for path names, `split` and `join`.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in `kernel/` and `user/`.

**The committed build,** scripted: nested `mkdir`; `ls -l` showing link counts of 2 for a new directory and 3
for one with a subdirectory; `cd` into the new directory and `pwd` (`/tmp/d/e`); `ln`, with both names showing
2 links; `mv` to rename and to move into `..`; `cat` under both names; `rmdir` refused for a directory that is
not empty, then accepted; a directory renamed with `mv`; `/tmp` back to 2 links at the end. Errors: `mkdir` of
an existing name and in a missing directory, `rmdir .`, `ln` of a directory, `mv` of a directory to another
parent, `mv` of a file onto itself.

**With a temporary test program and system call, not committed,** 36 checks, run twice, all passing:

- `link`: same inode under both names, count 2; an existing name and the file's own name (`EEXIST`); a missing
  file or directory; either path at a kernel address (`EFAULT`); the count unchanged by failures; the contents
  still there after the first name is unlinked; 126 more links accepted and the next refused (`EMLINK`); the
  inode freed when the last name goes.
- `mknod`: an empty directory with one link; an existing name; a bad pointer; `.` and `..` added with `link`
  and the counts right; a character device file for the console, written to through its new name; a device file
  with a major number that has no driver, which `open` refuses (`ENXIO`).
- As user 5 (set by the test system call): `mknod` refused, linking to a directory refused, unlinking a
  directory refused (all `EPERM`); linking to an ordinary file allowed.
- Open files, inodes in core, inode references, free pages, free buffers and free inodes the same afterwards.

**Not tested:** real hardware. `EXDEV`, which needs a second filesystem.

**Seen, and V6's behaviour: a directory never shrinks.** After the 126-link test `/tmp` is still several blocks
long, with its entries marked unused. `namei` reuses them for new names.

## Decisions and open questions

- **Agent's choice: `mkdir` uses mode 755,** not V6's 777. With no `umask` in V6, 777 means every directory is
  writable by everyone.
- **Security, kept from V6: the pieces are not atomic,** as described above. Nothing is marked in the kernel,
  because the kernel calls are each correct; the weakness is in doing `mkdir` from user space.
- **Security: these programs assume they run as root.** V6 makes `mkdir` and `rmdir` set-user-id and has them
  check the caller's rights. Ours have no such checks, and need none while every process is root. They will
  when there are users.
- **Next:** the editor.
