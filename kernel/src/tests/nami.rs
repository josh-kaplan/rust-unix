//! Tests of nami.rs: namei, which turns a path into an inode.
//!
//! `lookup` (tests/mod.rs) calls namei as a system call does, with the
//! path in user memory. The files looked up are the ones fs/proto puts on
//! the disk, and a few made under /tmp.

use super::*;
use crate::iget::{iput, prele};
use crate::inode::{IFDIR, IFMT, IUPD, rootdir};
use crate::mmu::KERNBASE;
use crate::nami::{namei, uchar};
use crate::param::ROOTINO;
use crate::user::{EACCES, EFAULT, ENOENT, ENOTDIR};

/// The number of the root directory's inode.
const ROOT: usize = ROOTINO;

/// Look up a path that should be found, check that the inode comes back
/// locked, and give it up. Returns its number.
fn find(path: &str) -> usize {
    let Some(ip) = lookup(path, 0) else {
        panic!("{path}: error {}", error());
    };
    assert_ne!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0, "{path}");
    let n = inode[ip].i_number.load(Relaxed);
    iput(ip);
    n
}

/// Look up a path that should not be found, and return the error.
fn miss(path: &str, flag: usize) -> u8 {
    assert_eq!(lookup(path, flag), None, "{path}");
    error()
}

/// Make an empty file, as the super-user.
fn touch(path: &str) {
    let fd = sys(CREAT, [0, ustr(path), 0o644, 0]).unwrap();
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
}

/// Make a directory with nothing in it, not even "." and "..", as the
/// mknod system call does for the mkdir program.
fn mkdir(path: &str, mode: u16) {
    let mode = (IALLOC | IFDIR | mode) as usize;
    assert_eq!(sys(MKNOD, [0, ustr(path), mode, 0]), Ok(0), "{path}");
}

/// Remove a name.
fn unlink(path: &str) {
    assert_eq!(sys(UNLINK, [0, ustr(path), 0, 0]), Ok(0), "unlink {path}");
}

/// The name namei has gathered into u_dbuf.
fn dbuf() -> Vec<u8> {
    u().u_dbuf.iter().map(|c| c.load(Relaxed)).collect()
}

#[test]
fn a_name_that_starts_with_a_slash_is_looked_up_from_the_root() {
    let _k = kernel();
    let root = rootdir.load(Relaxed);
    let ip = lookup("/", 0).unwrap();
    assert_eq!(ip, root);
    iput(ip);

    let ip = lookup("/etc/motd", 0).unwrap();
    let p = &inode[ip];
    assert_ne!(p.i_flag.load(Relaxed) & ILOCK, 0, "the inode is locked");
    assert_eq!(p.i_count.load(Relaxed), 1);
    assert_eq!(p.i_mode.load(Relaxed), IALLOC | 0o644);
    assert_eq!(p.i_size.load(Relaxed), 23);
    assert_eq!(read_at(ip, 0, 100), b"Welcome to os-unix-v6.\n");
    iput(ip);

    let ip = lookup("/usr/man/man1/cat.1", 0).unwrap();
    assert_eq!(inode[ip].i_mode.load(Relaxed) & IFMT, 0, "a regular file");
    iput(ip);
}

#[test]
fn any_other_name_is_looked_up_from_the_current_directory() {
    let _k = kernel();
    // Process 1's current directory is the root.
    assert_eq!(find("etc/motd"), find("/etc/motd"));
    assert_eq!(sys(CHDIR, [0, ustr("/etc"), 0, 0]), Ok(0));
    assert_eq!(find("motd"), find("/etc/motd"));
    assert_eq!(miss("etc/motd", 0), ENOENT);
    assert_eq!(find("../bin/sh"), find("/bin/sh"));
    assert_eq!(sys(CHDIR, [0, ustr("/"), 0, 0]), Ok(0));
}

#[test]
fn the_empty_name_is_the_current_directory() {
    let _k = kernel();
    // namei returns where it starts when there is nothing to look up.
    assert_eq!(find(""), ROOT);
    // But there is no such name to create or to delete.
    assert_eq!(miss("", 1), ENOENT);
    assert_eq!(miss("/", 1), ENOENT);
    assert_eq!(miss("/", 2), ENOENT);
}

#[test]
fn dot_is_the_directory_itself_and_dot_dot_the_one_above() {
    let _k = kernel();
    // They are ordinary entries, which mkfs and mkdir write.
    let etc = find("/etc");
    assert_ne!(etc, ROOT);
    assert_eq!(find("/etc/."), etc);
    assert_eq!(find("/etc/.."), ROOT);
    assert_eq!(find("/etc/../etc/./motd"), find("/etc/motd"));
    assert_eq!(find("/usr/man/man1/../../../etc"), etc);
    // The root's ".." is the root.
    assert_eq!(find("/.."), ROOT);
    assert_eq!(find("/../../etc"), etc);
}

#[test]
fn slashes_may_be_repeated_and_may_end_the_name() {
    let _k = kernel();
    let motd = find("/etc/motd");
    assert_eq!(find("//etc///motd"), motd);
    assert_eq!(find("/etc/"), find("/etc"));
    assert_eq!(find("///"), ROOT);
    // A slash after a file's name is passed over in the same way: namei
    // only asks for a directory when another name follows.
    assert_eq!(find("/etc/motd/"), motd);
}

#[test]
fn a_name_that_is_not_in_the_directory_is_enoent() {
    let _k = kernel();
    assert_eq!(miss("/etc/nothing", 0), ENOENT);
    assert_eq!(miss("/nothing/motd", 0), ENOENT);
    assert_eq!(miss("nothing", 0), ENOENT);
    // All 14 characters of an entry are compared: the start of a name is
    // not the name, and nor is a name with more after it.
    assert_eq!(miss("/etc/mot", 0), ENOENT);
    assert_eq!(miss("/etc/motdx", 0), ENOENT);
}

#[test]
fn a_file_used_as_a_directory_is_enotdir() {
    let _k = kernel();
    assert_eq!(miss("/etc/motd/x", 0), ENOTDIR);
    assert_eq!(miss("/etc/motd/..", 0), ENOTDIR);
    assert_eq!(miss("/dev/console/x", 1), ENOTDIR);
}

#[test]
fn only_the_first_14_characters_of_a_name_count() {
    let _k = kernel();
    touch("/tmp/abcdefghijklmn");
    let n = find("/tmp/abcdefghijklmn");
    // namei gathers at most DIRSIZ characters of each part of the path
    // and drops the rest.
    assert_eq!(find("/tmp/abcdefghijklmnOPQRST"), n);
    assert_eq!(miss("/tmp/abcdefghijklm", 0), ENOENT);
    assert_eq!(miss("/tmp/abcdefghijklmX", 0), ENOENT);
    // A name that is too long makes the file with the short name.
    touch("/tmp/ABCDEFGHIJKLMNopqrst");
    assert_eq!(dbuf(), b"ABCDEFGHIJKLMN");
    let m = find("/tmp/ABCDEFGHIJKLMN");
    assert_ne!(m, n, "capitals are other letters");
    unlink("/tmp/ABCDEFGHIJKLMN");
    unlink("/tmp/abcdefghijklmn");
}

#[test]
fn a_directory_of_more_than_one_block_is_searched_to_its_end() {
    let _k = kernel();
    mkdir("/tmp/big", 0o755);
    // 32 entries fill a block.
    for i in 0..40 {
        touch(&format!("/tmp/big/f{i}"));
    }
    // Every one is found, the last of block 0 (f31) and those in block 1
    // among them, and each is a file of its own.
    let mut found: Vec<usize> = (0..40).map(|i| find(&format!("/tmp/big/f{i}"))).collect();
    found.sort();
    found.dedup();
    assert_eq!(found.len(), 40);
    assert_eq!(miss("/tmp/big/f40", 0), ENOENT);
    let dir = lookup("/tmp/big", 0).unwrap();
    assert_eq!(inode[dir].i_size.load(Relaxed), 40 * 16);
    iput(dir);
    for i in 0..40 {
        unlink(&format!("/tmp/big/f{i}"));
    }
    unlink("/tmp/big");
}

#[test]
fn to_create_a_name_that_exists_namei_returns_its_inode() {
    let _k = kernel();
    let ip = lookup("/etc/motd", 1).unwrap();
    assert_eq!(inode[ip].i_size.load(Relaxed), 23);
    iput(ip);
}

#[test]
fn to_create_a_new_name_namei_returns_nothing_and_leaves_the_directory_in_u_pdir() {
    let _k = kernel();
    mkdir("/tmp/dir", 0o755);
    let dir = find("/tmp/dir");

    // None, and no error: that is how the caller knows to make the file.
    assert_eq!(lookup("/tmp/dir/one", 1), None);
    assert_eq!(error(), 0);
    let pdir = u().u_pdir.load(Relaxed);
    assert_eq!(inode[pdir].i_number.load(Relaxed), dir);
    assert_ne!(inode[pdir].i_flag.load(Relaxed) & ILOCK, 0);
    assert_eq!(dbuf(), b"one\0\0\0\0\0\0\0\0\0\0\0");
    // The directory is empty, so the entry goes at its end, which is
    // offset 0, and the directory will change.
    assert_eq!(u().u_offset.load(Relaxed), 0);
    assert_ne!(inode[pdir].i_flag.load(Relaxed) & IUPD, 0);
    iput(pdir);

    for name in ["/tmp/dir/one", "/tmp/dir/two", "/tmp/dir/three"] {
        touch(name);
    }
    assert_eq!(lookup("/tmp/dir/four", 1), None);
    assert_eq!(u().u_offset.load(Relaxed), 3 * 16, "after the three");
    iput(u().u_pdir.load(Relaxed));
    // An entry that has been removed is the place for the next.
    unlink("/tmp/dir/two");
    assert_eq!(lookup("/tmp/dir/four", 1), None);
    assert_eq!(u().u_offset.load(Relaxed), 16);
    iput(u().u_pdir.load(Relaxed));

    // The directory the name would be in has to exist.
    assert_eq!(miss("/tmp/none/four", 1), ENOENT);
    unlink("/tmp/dir/one");
    unlink("/tmp/dir/three");
    unlink("/tmp/dir");
}

#[test]
fn to_delete_a_name_namei_returns_the_directory_it_is_in() {
    let _k = kernel();
    let (etc, motd) = (find("/etc"), find("/etc/motd"));
    let dp = lookup("/etc/motd", 2).unwrap();
    assert_eq!(inode[dp].i_number.load(Relaxed), etc);
    assert_ne!(inode[dp].i_flag.load(Relaxed) & ILOCK, 0);
    // The entry found is in u_dent, and u_offset is just past it in the
    // directory, which is what unlink needs to write over it.
    assert_eq!(u().u_ino(), motd);
    let name: Vec<u8> = u().u_name().iter().map(|c| c.load(Relaxed)).collect();
    assert_eq!(name, b"motd\0\0\0\0\0\0\0\0\0\0");
    let at = u().u_offset.load(Relaxed) - 16;
    assert_eq!(read_at(dp, at, 6)[2..], *b"motd");
    iput(dp);

    assert_eq!(miss("/etc/nothing", 2), ENOENT);
}

#[test]
fn an_ordinary_user_needs_search_permission_for_each_directory_on_the_way() {
    let _k = kernel();
    // The super-user's directory: all for the owner, read and search for
    // the group, nothing for anyone else.
    mkdir("/tmp/p", 0o750);
    touch("/tmp/p/f");
    let f = find("/tmp/p/f");
    // User 5 in the owner's group, 0, is let through by the group bits.
    assert_eq!(as_user(5, 0, || find("/tmp/p/f")), f);
    // In another group the bits for everyone else apply.
    assert_eq!(as_user(5, 5, || miss("/tmp/p/f", 0)), EACCES);
    // The directory itself can still be named: it is /tmp that is
    // searched for it.
    as_user(5, 5, || find("/tmp/p"));

    // The other way round: open to everyone else and closed to the group.
    // (The test keeps a reference to the directory, unlocked, to change
    // its mode where chmod would.)
    let ip = lookup("/tmp/p", 0).unwrap();
    prele(ip);
    inode[ip].i_mode.store(IALLOC | IFDIR | 0o705, Relaxed);
    assert_eq!(as_user(5, 5, || find("/tmp/p/f")), f);
    assert_eq!(as_user(5, 0, || miss("/tmp/p/f", 0)), EACCES);

    // The super-user is refused only when nobody at all may search.
    inode[ip].i_mode.store(IALLOC | IFDIR | 0o644, Relaxed);
    assert_eq!(miss("/tmp/p/f", 0), EACCES);
    inode[ip].i_mode.store(IALLOC | IFDIR | 0o750, Relaxed);
    inode[ip].i_flag.fetch_or(IUPD, Relaxed);
    iput(ip);
    unlink("/tmp/p/f");
    unlink("/tmp/p");
}

#[test]
fn creating_and_deleting_need_write_permission_for_the_directory() {
    let _k = kernel();
    // /etc is the super-user's, mode 755.
    assert_eq!(as_user(5, 5, || miss("/etc/new", 1)), EACCES);
    assert_eq!(as_user(5, 5, || miss("/etc/motd", 2)), EACCES);
    // Looking is allowed, and so is "creating" a file that exists, which
    // changes the file and not the directory.
    as_user(5, 5, || find("/etc/motd"));
    let ip = as_user(5, 5, || lookup("/etc/motd", 1)).unwrap();
    iput(ip);
    // /tmp is mode 777.
    assert_eq!(as_user(5, 5, || lookup("/tmp/new", 1)), None);
    assert_eq!(error(), 0);
    iput(u().u_pdir.load(Relaxed));
}

#[test]
fn a_path_the_user_program_cannot_read_is_efault() {
    let _k = kernel();
    // uchar fetches each character with fubyte, which refuses an address
    // with no page, and the kernel's own addresses.
    for bad in [0x2000_0000, KERNBASE, usize::MAX] {
        u().u_dirp.store(bad, Relaxed);
        assert_eq!(namei(&mut uchar, 0), None, "{bad:#x}");
        assert_eq!(error(), EFAULT);
    }
    // A path with no NUL before the end of the program's memory: the
    // names so far are looked up, and the fault comes when the next
    // character is fetched.
    poke(USTACK - 5, b"/etc/");
    u().u_dirp.store(USTACK - 5, Relaxed);
    assert_eq!(namei(&mut uchar, 0), None);
    assert_eq!(error(), EFAULT);
    poke(USTACK - 5, &[0; 5]);
}

#[test]
fn uchar_returns_the_characters_of_the_path_one_at_a_time() {
    let _k = kernel();
    u().u_dirp.store(ustr("ab"), Relaxed);
    assert_eq!([uchar(), uchar(), uchar()], [b'a', b'b', 0]);
    assert_eq!(error(), 0);
}
