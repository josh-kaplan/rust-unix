# 016: `namei` — from a path to an inode

**Step:** the kernel can turn a path such as `/etc/motd` into the inode it names. This is the last piece below the
system calls: after it, `open` is a few lines.

**Files:** `kernel/src/nami.rs`, `kernel/src/fio.rs` (new); `kernel/src/user.rs`, `kernel/src/trap.rs`,
`kernel/src/param.rs`.

## The idea

A path is a walk. Start at a directory, which is the root if the path begins with `/` and the process's current
directory if not. For each component: check the thing you are standing on is a directory and that you may search
it; read it, 16 bytes at a time, looking for an entry whose name matches; take the inode number from that entry and
step to it. When the path runs out, the inode you are standing on is the answer.

That is all `namei` is, and nearly every property of UNIX file names falls out of it:

- **There is nothing special about `.` and `..`.** They are ordinary entries that `mkfs`, and later `mkdir`, put
  in every directory. `namei` does not know the words. `/etc/..` works because `/etc` contains an entry named `..`
  with the root's inode number. The root's `..` points at itself, so `/..` is `/`.
- **Names are at most 14 bytes** because that is the size of the field in a directory entry. A longer component is
  cut to 14 before the comparison, with no error, so `/abcdefghijklmnop` and `/abcdefghijklmnXY` are the same file.
- **Extra slashes mean nothing:** `//etc///motd` is `/etc/motd`. And the empty path is the current directory.
- **Permission to reach a file is the execute bit on every directory along the way.** For a directory, "execute"
  means "search". The file's own permissions are not consulted here; `open` does that. So you can be allowed to
  read a file and still be unable to get to it.
- **The walk holds one inode at a time.** It locks a directory, searches it, releases it (`iput`), and only then
  fetches the next (`iget`). Never two at once, which is why two lookups going opposite ways through `..` cannot
  deadlock.

### One function, three jobs

Creating and deleting files need *nearly* the same walk, so `namei` takes a flag:

| `flag` | For | If the last component exists | If it does not |
|---|---|---|---|
| 0, seek | `open`, `chdir`, `exec` | Returns its inode, locked | `ENOENT` |
| 1, create | `creat`, `link`, `mknod` | Returns its inode, locked | Returns nothing *with no error*, and leaves behind what is needed to make the entry |
| 2, delete | `unlink` | Returns the *parent* directory's inode | `ENOENT` |

"What is needed to make the entry" is the awkward part of V6's design, and worth understanding because the next
step depends on it. `namei` returns results through fields of the u area as side effects:

- `u_dbuf`: the last component of the name, padded to 14 bytes.
- `u_pdir`: the parent directory's inode, still locked.
- `u_offset`: where in the directory the new entry should go: the first unused slot it passed (an entry with
  inode number 0), or the end.
- `u_dent`: the last directory entry read. For delete, that is the entry to remove, and `u_offset` is just past it.

The caller then writes 16 bytes at `u_offset` in `u_pdir`. A lookup and the write that uses its results are
separate steps joined only by these fields and by the lock on the parent. xv6 does the same job with two
functions and explicit return values.

### Permissions: `access`

`access(ip, mode)` is nine bits and three questions. If you are the file's owner, the owner bits (`0700`) apply.
If not, but you are in its group, the group bits (`0070`). Otherwise the other bits (`0007`). It picks *one* set,
not the most generous: a file with mode `705` is closed to its group though open to everyone else. The tests below
check that.

User 0, the super-user, passes every check but one: to execute or search, at least one of the three execute bits
must be set. Root cannot run a file nobody marked executable.

Everything runs as user 0 for now, since there is no login. The checks are in place and tested, and start to
matter when `setuid` exists.

## How V6 did it, and how we do

`nami.rs:namei` is a translation of `sys/ken/nami.c:namei`, with the labels `cloop` and `eloop` as two nested
loops, and `out:` as a small closure. `fio.rs:access` is `sys/ken/fio.c:access`.

- **Where the path's characters come from.** V6 passes `namei` a function, `uchar` or `schar`, that returns the
  next character from user or kernel memory, both reading through the pointer `u.u_dirp`. Ours takes a closure
  with the same job. `uchar` is translated: it fetches each byte with `fubyte`, so a path is validated one byte at
  a time as it is read, and a path that runs off the end of the program's memory gives `EFAULT`. `schar` is left
  out until `exec` needs it.
- **`trap` now sets `u_dirp`** from the first argument before every system call, as V6's does.
- **Directories are read straight from the buffer cache**, with `bmap` and `bread`, not through the general file
  read routine. V6 does the same, for speed.
- **`u_dent` is 16 atomic bytes**, laid out as on the disk, with `u_ino()` and `u_name()` to read the two parts.
- **New u area fields:** `u_segflg`, `u_uid`, `u_gid`, `u_base`, `u_count`, `u_offset`, `u_dbuf`, `u_dirp`,
  `u_dent`, `u_pdir`. `u_offset` is one number, where V6 has two 16-bit halves.

## Measured

`namei` and `uchar` are 167 lines of C and 146 lines of code in Rust. `access` is 35 and 39.

## What was tested

In QEMU. `cargo fmt --check` and `cargo clippy --release` are clean; the shell boots and runs.

With 47 temporary checks in `main`, not committed, on an image with an extra 42-entry directory, all passing:

- **Lookups:** `/`, the empty path, `/etc`, `/etc/motd`, `etc/motd`, `//etc///motd`, `/etc/`, `/etc/.`, `/etc/..`,
  `/..`, `/etc/../etc/./motd`. Each returned inode was locked.
- **Failures:** a missing file and a missing directory in the middle (`ENOENT`); a file used as a directory
  (`ENOTDIR`); a name that is a prefix of an entry, and one with an entry as its prefix (`ENOENT`: the comparison
  is of all 14 bytes).
- **A directory of more than one block:** entries in the first and second blocks found, and one past the end
  missed. **Names:** a 14-character name found; a longer one matched on its first 14; 13 of the 14 did not.
- **Create:** an existing file is returned; a missing one gives no inode and no error, the parent locked in
  `u_pdir`, the name in `u_dbuf`, and `u_offset` at the end of the directory. With one entry of the directory
  blanked on the disk, `u_offset` was that slot instead. `/` and a missing parent give `ENOENT`.
- **Delete:** returns the parent, with the entry in `u_dent` and `u_offset` just past it.
- **Permissions:** as user 5 in group 0, a `750` directory owned by root can be searched (group bits); in group 5
  it cannot (`EACCES`); `705` is open to others and closed to the group; user 5 may neither create in nor delete
  from a `755` directory; and root cannot search a directory with no execute bit.
- After every group of checks only the root inode was in core, with its usual two references, unlocked, and all
  15 buffers were free. Lookups do not leak.

**Not tested:** `uchar` and `EFAULT` on a bad path pointer, which need a system call that takes a path: next step.
Real hardware.

## Decisions and open questions

- **Security: a name longer than 14 bytes is silently cut.** That is V6's behaviour and it is kept. It is a
  classic source of confusion (two different names, one file) and later systems return `ENAMETOOLONG`. Easy to
  change if wanted; not marked `SECURITY(V6)` because nothing unsafe follows from it.
- **Security: the directory's contents are untrusted.** The entry's inode number goes to `iget` unchecked (the
  marker is there, note 015). A directory whose size is not a multiple of 16, or is enormous, only makes the
  search read more or fewer entries. If `bmap` fails in the middle of a directory, V6 reads block 0 instead and
  so do we; that block is the boot block, all zeros here, which reads as unused entries.
- **Not a change, but worth knowing:** results passed back through the u area mean `namei` and its callers must
  agree on which fields are live. Translated literally because the callers are next and are also literal. A good
  candidate for the idiomatic pass.
- **Next:** the file table, `readi` and `writei`, and the system calls.
