//! Tests of sys2.rs: the system calls on files: open, creat, read, write,
//! close, seek, link and mknod.
//!
//! Every call is made as a program makes it: through trap and the table
//! of system calls (`sys`, tests/mod.rs), with its names and buffers in
//! the test process's own memory.

use super::*;
use crate::file::{FREAD, FWRITE};
use crate::fio::getf;
use crate::iget::iput;
use crate::inode::{IFCHR, IFDIR};
use crate::mmu::KERNBASE;
use crate::param::{NOFILE, SIGSYS};
use crate::user::{EACCES, EBADF, EEXIST, EFAULT, EISDIR, EMFILE, EMLINK, ENOENT, EPERM, ESPIPE};

fn open(path: &str, mode: usize) -> Result<usize, u8> {
    sys(OPEN, [0, ustr(path), mode, 0])
}

fn creat(path: &str, mode: usize) -> Result<usize, u8> {
    sys(CREAT, [0, ustr(path), mode, 0])
}

/// Close a descriptor. (close leaves r0, where the descriptor is, alone.)
fn close(fd: usize) {
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
}

fn link(old: &str, new: &str) -> Result<usize, u8> {
    sys(LINK, [0, ustr(old), ustr(new), 0])
}

fn unlink(path: &str) {
    assert_eq!(sys(UNLINK, [0, ustr(path), 0, 0]), Ok(0), "unlink {path}");
}

/// Make a file of any kind. `mode` is its type and permissions, and `dev`
/// goes in its first block address.
fn mknod(path: &str, mode: u16, dev: usize) -> Result<usize, u8> {
    sys(MKNOD, [0, ustr(path), mode as usize, dev])
}

/// Move the place in the file that descriptor fd reads and writes at: by
/// n bytes from the start (0), from where it is (1) or from the end (2).
fn seek(fd: usize, n: isize, from: usize) -> Result<usize, u8> {
    sys(SEEK, [fd, n as usize, from, 0])
}

/// Where descriptor fd will next read or write. No system call of V6
/// tells a program this, so it is read from the table of open files.
fn offset(fd: usize) -> usize {
    file[getf(fd).unwrap()].f_offset.load(Relaxed)
}

/// What descriptor fd may do: FREAD, FWRITE, both or neither.
fn flags(fd: usize) -> u8 {
    file[getf(fd).unwrap()].f_flag.load(Relaxed)
}

/// Make a file with these bytes in it, mode 644, and close it.
fn make(path: &str, bytes: &[u8]) {
    let fd = creat(path, 0o644).unwrap();
    assert_eq!(write_fd(fd, bytes), Ok(bytes.len()));
    close(fd);
}

/// What the inode of a file says.
#[derive(Debug, PartialEq, Clone, Copy)]
struct About {
    ino: usize,
    mode: u16,
    links: i8,
    owner: (u8, u8),
    size: usize,
    addr0: usize,
}

/// Look a file up by name and say what its inode holds. (The error number
/// of a system call that has just failed is cleared first, as trap clears
/// it before the next call.)
fn about(path: &str) -> About {
    error();
    let ip = lookup(path, 0).unwrap_or_else(|| panic!("no {path}"));
    let p = &inode[ip];
    let a = About {
        ino: p.i_number.load(Relaxed),
        mode: p.i_mode.load(Relaxed),
        links: p.i_nlink.load(Relaxed),
        owner: (p.i_uid.load(Relaxed), p.i_gid.load(Relaxed)),
        size: p.i_size.load(Relaxed),
        addr0: p.i_addr[0].load(Relaxed),
    };
    iput(ip);
    a
}

/// Is there a file of this name?
fn exists(path: &str) -> bool {
    error();
    let found = lookup(path, 0).map(iput).is_some();
    error();
    found
}

#[test]
fn open_gives_the_lowest_free_descriptor_for_reading_writing_or_both() {
    let _k = kernel();
    // The mode is 0 to read, 1 to write and 2 for both. One more than
    // that is the flags: FREAD is 1 and FWRITE is 2 (V6: "open1(ip,
    // ++u.u_arg[1], 0)").
    for (mode, flag) in [(0, FREAD), (1, FWRITE), (2, FREAD | FWRITE)] {
        let fd = open("/etc/motd", mode).unwrap();
        assert_eq!(fd, mode, "the descriptors before it are in use");
        assert_eq!(flags(fd), flag);
        assert_eq!(offset(fd), 0);
    }
    // Three opens are three entries of the file table and one inode.
    assert_eq!(census().files, 3);
    for fd in 0..3 {
        close(fd);
    }
}

#[test]
fn open_of_a_name_that_is_not_there_is_enoent() {
    let _k = kernel();
    let before = census();
    assert_eq!(open("/tmp/nothing", 0), Err(ENOENT));
    assert_eq!(open("/nowhere/motd", 2), Err(ENOENT));
    assert_eq!(census(), before, "open never makes a file");
}

#[test]
fn open_of_a_directory_for_writing_is_eisdir() {
    let _k = kernel();
    // Directories are written only by the kernel (wdir, unlink), even
    // for the super-user. Anyone may read one who has permission: that is
    // how ls works.
    assert_eq!(open("/tmp", 1), Err(EISDIR));
    assert_eq!(open("/tmp", 2), Err(EISDIR));
    assert_eq!(census().open, 0);
    let fd = open("/tmp", 0).unwrap();
    close(fd);
}

#[test]
fn open_asks_for_the_access_the_mode_needs() {
    let _k = kernel();
    // /etc/motd is the super-user's, mode 644: others may only read.
    as_user(5, 5, || {
        let fd = open("/etc/motd", 0).unwrap();
        close(fd);
        assert_eq!(open("/etc/motd", 1), Err(EACCES));
        assert_eq!(open("/etc/motd", 2), Err(EACCES));
    });
    assert_eq!(census().open, 0, "a refused open leaves no descriptor");
}

#[test]
fn open_with_a_mode_above_2_looks_only_at_two_bits_of_it() {
    let _k = kernel();
    // V6: "fp->f_flag = m&(FREAD|FWRITE)", where m is the mode and 1. A
    // mode of 3 is flags of 4, which is neither: the file is opened, and
    // nothing can be done with it but close it.
    let fd = open("/etc/motd", 3).unwrap();
    assert_eq!(flags(fd), 0);
    assert_eq!(read_fd(fd, 4), Err(EBADF));
    assert_eq!(write_fd(fd, b"x"), Err(EBADF));
    close(fd);
    // And 4 is flags of 5, which is FREAD and a bit that is dropped.
    let fd = open("/etc/motd", 4).unwrap();
    assert_eq!(flags(fd), FREAD);
    close(fd);
}

/// BUG (PLAN.md, 13): open adds 1 to the mode the program gave with an
/// ordinary "+" (sys2.rs:open, "u_arg[1].fetch_add(1) + 1"). A mode of
/// all ones overflows. In this build, which checks arithmetic, that is a
/// Rust panic, which on the Pi would be a kernel panic if the kernel were
/// built that way. The kernel for the Pi is built without the check, and
/// there the sum is 0: a descriptor that can neither read nor write, as
/// for a mode of 3. V6's "++u.u_arg[1]" wraps to 0 too. So this is a
/// fault of the checked build only, but one any program can cause.
#[test]
fn bug_open_with_a_mode_of_all_ones_overflows() {
    let _k = kernel();
    let n = about("/etc/motd").ino;
    let end = syscall(OPEN, [0, ustr("/etc/motd"), usize::MAX, 0]);
    let Outcome::Panicked(msg) = end else {
        panic!("{end:?}");
    };
    assert!(msg.contains("attempt to add with overflow"), "{msg}");
    // The call was abandoned with the inode namei had found for it still
    // in hand, locked. Give it up, as open1 would have.
    let ip = inode
        .iter()
        .position(|p| p.i_number.load(Relaxed) == n)
        .unwrap();
    assert_eq!(inode[ip].i_count.load(Relaxed), 1);
    assert_ne!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0);
    iput(ip);
    assert_eq!(census().open, 0);
}

#[test]
fn creat_makes_a_new_file_and_opens_it_for_writing() {
    let _k = kernel();
    let before = census();
    // Of the mode only the permissions and the set-user-id and
    // set-group-id bits are the program's to give: V6 "u.u_arg[1]&07777
    // &(~ISVTX)". The kind of file and the sticky bit are not.
    let fd = creat("/tmp/new", 0o177777).unwrap();
    assert_eq!(fd, 0);
    assert_eq!(flags(fd), FWRITE);
    let a = about("/tmp/new");
    assert_eq!(a.mode, IALLOC | 0o6777);
    assert_eq!((a.links, a.owner, a.size), (1, (0, 0), 0));
    assert_eq!(census().blocks, before.blocks, "an empty file has none");
    assert_eq!(write_fd(fd, b"written"), Ok(7));
    assert_eq!(read_fd(fd, 7), Err(EBADF), "for writing only");
    close(fd);
    assert_eq!(about("/tmp/new").size, 7);
    // (The inode reaches the disk when the file is closed, or at a sync.)
    assert_eq!(census().inodes, before.inodes + 1);
    unlink("/tmp/new");
}

#[test]
fn creat_does_not_ask_whether_the_maker_may_write_the_new_file() {
    let _k = kernel();
    // A file its owner may only read. The descriptor creat returns can
    // write it all the same: open1 is told the file is new (trf 2) and
    // skips access. That is how a program makes a read-only file with
    // something in it.
    let fd = as_user(7, 3, || creat("/tmp/mine", 0o444)).unwrap();
    assert_eq!(write_fd(fd, b"once"), Ok(4));
    close(fd);
    let a = about("/tmp/mine");
    assert_eq!(a.mode, IALLOC | 0o444);
    assert_eq!(a.owner, (7, 3), "the file belongs to whoever made it");
    // Afterwards the permissions apply, to open and to another creat.
    as_user(7, 3, || {
        assert_eq!(open("/tmp/mine", 1), Err(EACCES));
        assert_eq!(creat("/tmp/mine", 0o666), Err(EACCES));
    });
    assert_eq!(
        about("/tmp/mine").size,
        4,
        "the refused creat emptied nothing"
    );
    unlink("/tmp/mine");
}

#[test]
fn creat_of_a_file_that_exists_empties_it_and_keeps_its_mode() {
    let _k = kernel();
    let before = census();
    let free = before.blocks;
    let fd = creat("/tmp/f", 0o600).unwrap();
    assert_eq!(write_fd(fd, &[b'x'; 1100]), Ok(1100));
    close(fd);
    let was = about("/tmp/f");
    assert_eq!(free_blocks(), free - 3);

    // The mode given now is not looked at: it is for a file that has to
    // be made.
    let fd = creat("/tmp/f", 0o777).unwrap();
    assert_eq!(flags(fd), FWRITE);
    let now = about("/tmp/f");
    assert_eq!((now.ino, now.mode, now.links), (was.ino, was.mode, 1));
    assert_eq!(now.size, 0);
    assert_eq!(free_blocks(), free, "itrunc gave the blocks back");
    assert_eq!(census().inodes, before.inodes + 1, "still one file");
    close(fd);
    unlink("/tmp/f");
}

#[test]
fn creat_in_a_directory_that_is_not_there_is_enoent() {
    let _k = kernel();
    let before = census();
    assert_eq!(creat("/tmp/nodir/f", 0o644), Err(ENOENT));
    assert_eq!(creat("/nodir/f", 0o644), Err(ENOENT));
    assert_eq!(census(), before, "nothing was made");
}

#[test]
fn creat_of_a_directory_is_eisdir_and_leaves_it_alone() {
    let _k = kernel();
    // creat of a name that exists is an open for writing that empties
    // the file, and a directory may not be opened for writing. The error
    // is found before itrunc is reached.
    let was = about("/usr/man");
    assert_ne!(was.size, 0);
    assert_eq!(creat("/usr/man", 0o644), Err(EISDIR));
    assert_eq!(about("/usr/man"), was);
}

#[test]
fn read_and_write_return_how_much_was_moved_and_move_the_offset() {
    let _k = kernel();
    let fd = creat("/tmp/f", 0o644).unwrap();
    assert_eq!(write_fd(fd, b"hello, "), Ok(7));
    assert_eq!(offset(fd), 7);
    assert_eq!(write_fd(fd, b"world"), Ok(5));
    assert_eq!(offset(fd), 12);
    close(fd);

    let fd = open("/tmp/f", 2).unwrap();
    assert_eq!(read_fd(fd, 5).unwrap(), b"hello");
    assert_eq!(offset(fd), 5);
    // A write in the middle of a file goes over what is there, and the
    // file is no longer for it.
    assert_eq!(write_fd(fd, b"; "), Ok(2));
    assert_eq!(offset(fd), 7);
    assert_eq!(about("/tmp/f").size, 12);
    // A second open of the same file has its own place in it.
    let other = open("/tmp/f", 0).unwrap();
    assert_eq!(read_fd(other, 100).unwrap(), b"hello; world");
    close(other);
    // A read returns what there is, if that is less than was asked for.
    assert_eq!(read_fd(fd, 100).unwrap(), b"world");
    assert_eq!(offset(fd), 12);
    close(fd);
    unlink("/tmp/f");
}

#[test]
fn a_read_at_the_end_of_the_file_returns_0() {
    let _k = kernel();
    let fd = open("/etc/motd", 0).unwrap();
    assert_eq!(read_fd(fd, 512).unwrap(), b"Welcome to os-unix-v6.\n");
    // Not an error: a count of 0 is how a program is told there is no
    // more. It may be told as often as it asks.
    assert_eq!(read_fd(fd, 512).unwrap(), b"");
    assert_eq!(read_fd(fd, 1).unwrap(), b"");
    assert_eq!(offset(fd), 23);
    // A read or a write of no bytes moves nothing either.
    assert_eq!(seek(fd, 0, 0), Ok(fd));
    assert_eq!(read_fd(fd, 0).unwrap(), b"");
    assert_eq!(offset(fd), 0);
    close(fd);
}

#[test]
fn a_descriptor_is_good_only_for_what_it_was_opened_for() {
    let _k = kernel();
    make("/tmp/f", b"contents");
    // V6 rdwr: "if((fp->f_flag&mode) == 0) { u.u_error = EBADF; ..."
    let r = open("/tmp/f", 0).unwrap();
    assert_eq!(write_fd(r, b"no"), Err(EBADF));
    let w = open("/tmp/f", 1).unwrap();
    assert_eq!(read_fd(w, 2), Err(EBADF));
    assert_eq!((offset(r), offset(w)), (0, 0));
    assert_eq!(read_fd(r, 100).unwrap(), b"contents", "nothing was written");
    close(r);
    close(w);
    unlink("/tmp/f");
}

#[test]
fn a_descriptor_that_is_not_open_is_ebadf() {
    let _k = kernel();
    let fd = open("/etc/motd", 0).unwrap();
    close(fd);
    // One that has been closed, the first number past the 15 a process
    // has, and numbers far outside the table (fio.rs:getf).
    for bad in [fd, NOFILE - 1, NOFILE, 1000, usize::MAX] {
        assert_eq!(read_fd(bad, 1), Err(EBADF), "{bad}");
        assert_eq!(write_fd(bad, b"x"), Err(EBADF), "{bad}");
        assert_eq!(sys(CLOSE, [bad, 0, 0, 0]), Err(EBADF), "{bad}");
        assert_eq!(seek(bad, 0, 0), Err(EBADF), "{bad}");
    }
}

#[test]
fn a_buffer_the_program_may_not_use_is_efault_and_the_signal_sigsys() {
    let _k = kernel();
    make("/tmp/f", b"contents");
    let fd = open("/tmp/f", 2).unwrap();
    // An error number of 100 or more is not one for the program to look
    // at: trap sends it SIGSYS, which ends it unless it has asked to
    // ignore the signal (trap.rs:trap; V6 trap.c 2771). The test has, so
    // that it lives to see the error number, which ours returns as well.
    //
    // To read into: an address with no page, the program's text, which
    // it may not write, and the kernel.
    for bad in [0x2000_0000, 0, KERNBASE] {
        let (end, sent) = ignoring(SIGSYS, || sys(READ, [fd, bad, 4, 0]));
        assert_eq!(end, Err(EFAULT), "{bad:#x}");
        assert!(sent, "{bad:#x}");
        assert_eq!(offset(fd), 0, "nothing was read");
    }
    // To write from. (The text may be read, and written to a file.)
    for bad in [0x2000_0000, KERNBASE] {
        let (end, sent) = ignoring(SIGSYS, || sys(WRITE, [fd, bad, 4, 0]));
        assert_eq!(end, Err(EFAULT), "{bad:#x}");
        assert!(sent, "{bad:#x}");
        assert_eq!(offset(fd), 0, "nothing was written");
    }
    assert_eq!(read_fd(fd, 100).unwrap(), b"contents");
    close(fd);
    // A name is fetched from the program's memory too (nami.rs:uchar).
    let (end, sent) = ignoring(SIGSYS, || sys(OPEN, [0, KERNBASE, 0, 0]));
    assert_eq!((end, sent), (Err(EFAULT), true));
    let (end, sent) = ignoring(SIGSYS, || sys(CREAT, [0, 0x2000_0000, 0o644, 0]));
    assert_eq!((end, sent), (Err(EFAULT), true));

    // An ordinary error is only an error.
    let (end, sent) = ignoring(SIGSYS, || open("/tmp/nothing", 0));
    assert_eq!((end, sent), (Err(ENOENT), false));
    unlink("/tmp/f");
}

#[test]
fn close_frees_the_descriptor_and_the_next_open_is_given_it() {
    let _k = kernel();
    let fds: Vec<usize> = (0..3).map(|_| open("/etc/motd", 0).unwrap()).collect();
    assert_eq!(fds, [0, 1, 2]);
    close(1);
    assert_eq!((census().open, census().files), (2, 2));
    assert_eq!(sys(CLOSE, [1, 0, 0, 0]), Err(EBADF), "it is closed");
    assert_eq!(open("/etc/demo", 0), Ok(1));
    for fd in fds {
        close(fd);
    }
}

#[test]
fn seek_measures_from_the_start_the_current_position_or_the_end() {
    let _k = kernel();
    make("/tmp/f", b"0123456789");
    let fd = open("/tmp/f", 2).unwrap();
    // seek returns nothing: r0 is as the program left it, with the
    // descriptor in.
    assert_eq!(seek(fd, 4, 0), Ok(fd));
    assert_eq!(offset(fd), 4);
    assert_eq!(read_fd(fd, 2).unwrap(), b"45");
    // From where it is now, forwards and backwards.
    assert_eq!(seek(fd, 2, 1), Ok(fd));
    assert_eq!(read_fd(fd, 1).unwrap(), b"8");
    assert_eq!(seek(fd, -5, 1), Ok(fd));
    assert_eq!(offset(fd), 4);
    // From the end.
    assert_eq!(seek(fd, -3, 2), Ok(fd));
    assert_eq!(read_fd(fd, 100).unwrap(), b"789");
    assert_eq!(seek(fd, 0, 2), Ok(fd));
    assert_eq!(read_fd(fd, 100).unwrap(), b"");

    // Past the end is allowed. A read there finds nothing. A write makes
    // the file that long, and the bytes between read as zeros.
    assert_eq!(seek(fd, 5, 2), Ok(fd));
    assert_eq!(offset(fd), 15);
    assert_eq!(read_fd(fd, 100).unwrap(), b"");
    assert_eq!(write_fd(fd, b"x"), Ok(1));
    assert_eq!(about("/tmp/f").size, 16);
    assert_eq!(seek(fd, 8, 0), Ok(fd));
    assert_eq!(read_fd(fd, 100).unwrap(), b"89\0\0\0\0\0x");
    close(fd);
    unlink("/tmp/f");
}

/// BUG (PLAN.md, 5): seek takes any third argument but 0 and 1 to mean
/// "from the end" (sys2.rs:seek, the last arm of its match). In V6, 3, 4
/// and 5 are 0, 1 and 2 with the offset counted in blocks of 512 bytes:
/// seek(fd, 1, 3) goes to byte 512. Ours left those out, on purpose, but
/// does not refuse them: the same call goes to one byte past the end of
/// the file, and reports no error. (For 6 and up V6 too measures from the
/// end, in blocks.)
#[test]
fn bug_seek_takes_any_third_argument_but_0_and_1_as_from_the_end() {
    let _k = kernel();
    make("/tmp/f", b"0123456789");
    let fd = open("/tmp/f", 0).unwrap();
    for from in [3, 4, 5, 6, 99, usize::MAX] {
        assert_eq!(seek(fd, 2, 0), Ok(fd));
        assert_eq!(seek(fd, 1, from), Ok(fd), "{from}");
        // V6: 512 for 3, 514 for 4, and 522 for 5.
        assert_eq!(offset(fd), 11, "{from}");
    }
    close(fd);
    unlink("/tmp/f");
}

#[test]
fn seek_on_a_pipe_is_espipe() {
    let _k = kernel();
    // A pipe has no places to go to: what has been read is gone.
    let (r, w) = pipe().unwrap();
    for fd in [r, w] {
        for from in [0, 1, 2] {
            assert_eq!(seek(fd, 0, from), Err(ESPIPE));
        }
    }
    close(r);
    close(w);
}

#[test]
fn link_gives_a_file_a_second_name_and_a_link_count_of_2() {
    let _k = kernel();
    make("/tmp/a", b"one file");
    // (link returns nothing: r0 is as the program left it.)
    assert_eq!(link("/tmp/a", "/tmp/b"), Ok(0));
    let (a, b) = (about("/tmp/a"), about("/tmp/b"));
    assert_eq!(a, b, "the two names are the same inode");
    assert_eq!(a.links, 2);

    // Neither name is the real one. With the first gone the file is
    // still there under the second.
    unlink("/tmp/a");
    assert!(!exists("/tmp/a"));
    assert_eq!(about("/tmp/b").links, 1);
    let fd = open("/tmp/b", 0).unwrap();
    assert_eq!(read_fd(fd, 100).unwrap(), b"one file");
    close(fd);
    unlink("/tmp/b");
}

#[test]
fn link_to_a_name_that_exists_or_from_one_that_does_not_is_refused() {
    let _k = kernel();
    make("/tmp/a", b"a");
    make("/tmp/b", b"b");
    let before = census();
    assert_eq!(link("/tmp/a", "/tmp/b"), Err(EEXIST));
    assert_eq!(link("/tmp/a", "/tmp/a"), Err(EEXIST), "its own name");
    assert_eq!(link("/tmp/nothing", "/tmp/c"), Err(ENOENT));
    assert_eq!(link("/tmp/a", "/tmp/nodir/c"), Err(ENOENT));
    // Either name where the program has no memory.
    let (end, sent) = ignoring(SIGSYS, || sys(LINK, [0, KERNBASE, ustr("/tmp/c"), 0]));
    assert_eq!((end, sent), (Err(EFAULT), true));
    let (end, sent) = ignoring(SIGSYS, || sys(LINK, [0, ustr("/tmp/a"), KERNBASE, 0]));
    assert_eq!((end, sent), (Err(EFAULT), true));
    // EXDEV, for a second name on another device, cannot be reached:
    // there is one device, and mount is not translated.

    assert_eq!(census(), before, "the failures held nothing");
    assert_eq!(about("/tmp/a").links, 1);
    assert_eq!(about("/tmp/b").links, 1);
    assert!(!exists("/tmp/c"));
    unlink("/tmp/a");
    unlink("/tmp/b");
}

#[test]
fn only_the_super_user_may_link_to_a_directory() {
    let _k = kernel();
    // Anyone else could make loops in the tree. An ordinary file may be
    // linked to by anyone who can write the directory for the new name.
    as_user(5, 5, || {
        assert_eq!(link("/etc", "/tmp/etc"), Err(EPERM));
        assert_eq!(link("/etc/motd", "/tmp/m"), Ok(0));
    });
    assert!(!exists("/tmp/etc"));
    assert_eq!(about("/etc/motd").links, 2);
    unlink("/tmp/m");
    assert_eq!(about("/etc/motd").links, 1);

    // The super-user does it to make "." in a new directory, as the
    // mkdir program does.
    assert_eq!(mknod("/tmp/d", IFDIR | 0o755, 0), Ok(0));
    assert_eq!(link("/tmp/d", "/tmp/d/."), Ok(0));
    assert_eq!(about("/tmp/d").links, 2);
    assert_eq!(about("/tmp/d/.").ino, about("/tmp/d").ino);
    unlink("/tmp/d/.");
    unlink("/tmp/d");
}

#[test]
fn a_file_may_have_127_links_and_the_next_is_emlink() {
    let _k = kernel();
    // The link count is a signed byte, on the disk and in core. (The
    // names need a directory of their own: /tmp is small.)
    assert_eq!(mknod("/tmp/d", IFDIR | 0o755, 0), Ok(0));
    make("/tmp/d/f", b"f");
    for i in 0..126 {
        assert_eq!(link("/tmp/d/f", &format!("/tmp/d/l{i:03}")), Ok(0), "{i}");
    }
    assert_eq!(about("/tmp/d/f").links, 127);
    assert_eq!(link("/tmp/d/f", "/tmp/d/more"), Err(EMLINK));
    assert_eq!(about("/tmp/d/f").links, 127);
    assert!(!exists("/tmp/d/more"));
    for i in 0..126 {
        unlink(&format!("/tmp/d/l{i:03}"));
    }
    assert_eq!(about("/tmp/d/f").links, 1);
    unlink("/tmp/d/f");
    unlink("/tmp/d");
}

#[test]
fn mknod_makes_a_directory_with_nothing_in_it() {
    let _k = kernel();
    let before = census();
    // (mknod returns nothing: r0 is as the program left it.)
    assert_eq!(mknod("/tmp/d", IFDIR | 0o750, 0), Ok(0));
    let d = about("/tmp/d");
    // Not even "." and "..": the mkdir program adds those with link.
    assert_eq!(d.mode, IALLOC | IFDIR | 0o750);
    assert_eq!((d.links, d.size, d.addr0), (1, 0, 0));
    assert_eq!(census().inodes, before.inodes + 1);
    // It is a directory: names can be made in it.
    make("/tmp/d/f", b"in d");
    assert_eq!(about("/tmp/d").size, 16);
    assert_eq!(mknod("/tmp/d", IFDIR | 0o750, 0), Err(EEXIST));
    assert_eq!(mknod("/tmp/nodir/d", IFDIR | 0o750, 0), Err(ENOENT));
    unlink("/tmp/d/f");
    unlink("/tmp/d");
}

#[test]
fn mknod_makes_a_device_file_whose_first_address_is_the_device_number() {
    let _k = kernel();
    // Character device 0, 0 is the console (conf.rs:cdevsw), so this is
    // a second name for what /dev/console names.
    assert_eq!(mknod("/tmp/tty", IFCHR | 0o622, 0), Ok(0));
    let t = about("/tmp/tty");
    assert_eq!(t.mode, IALLOC | IFCHR | 0o622);
    assert_eq!((t.links, t.addr0), (1, 0));
    // Opening the console makes it the terminal of a process that has
    // none (klopen). The test process has none, and is put back so.
    let tty = proc[1].p_ttyp.load(Relaxed);
    let fd = open("/tmp/tty", 1).unwrap();
    console();
    assert_eq!(write_fd(fd, b"hello"), Ok(5));
    assert_eq!(console(), "hello");
    close(fd);
    proc[1].p_ttyp.store(tty, Relaxed);
    unlink("/tmp/tty");

    // Only the low 16 bits of the number are kept: that is what there is
    // room for on the disk.
    assert_eq!(mknod("/tmp/dev", IFCHR | 0o600, 0x1_0703), Ok(0));
    assert_eq!(about("/tmp/dev").addr0, 0x0703);
    unlink("/tmp/dev");
}

#[test]
fn mknod_is_refused_to_an_ordinary_user() {
    let _k = kernel();
    let before = census();
    // /tmp is mode 777: it is not the directory that refuses.
    as_user(5, 5, || {
        assert_eq!(mknod("/tmp/d", IFDIR | 0o755, 0), Err(EPERM));
        assert_eq!(mknod("/tmp/f", 0o644, 0), Err(EPERM));
        assert_eq!(mknod("/tmp/tty", IFCHR | 0o666, 0), Err(EPERM));
    });
    assert_eq!(census(), before);
    for name in ["/tmp/d", "/tmp/f", "/tmp/tty"] {
        assert!(!exists(name));
    }
}

#[test]
fn a_process_has_15_descriptors_and_no_call_gives_it_a_sixteenth() {
    let _k = kernel();
    let fds: Vec<usize> = (0..NOFILE).map(|_| open("/etc/motd", 0).unwrap()).collect();
    assert_eq!(fds.last(), Some(&(NOFILE - 1)));
    let during = census();
    assert_eq!(open("/etc/demo", 0), Err(EMFILE));
    assert_eq!(open("/etc/motd", 2), Err(EMFILE));
    // pipe needs two. With none it takes nothing, and with one it gives
    // back the one it took.
    assert_eq!(pipe(), Err(EMFILE));
    close(3);
    assert_eq!(pipe(), Err(EMFILE));
    assert_eq!(open("/etc/motd", 0), Ok(3));
    assert_eq!(census(), during, "the calls that failed hold nothing");
    for fd in fds {
        close(fd);
    }
}

/// BUG (V6's: open1 calls itrunc, and creat calls maknode, before falloc
/// looks for a descriptor): a creat that fails with EMFILE has done its
/// damage already. A file that existed has been emptied, and a file that
/// did not exist has been made.
#[test]
fn bug_creat_that_fails_for_want_of_a_descriptor_has_emptied_or_made_the_file() {
    let _k = kernel();
    make("/tmp/full", b"precious");
    let fds: Vec<usize> = (0..NOFILE).map(|_| open("/etc/motd", 0).unwrap()).collect();
    assert_eq!(creat("/tmp/full", 0o644), Err(EMFILE));
    assert_eq!(about("/tmp/full").size, 0);
    assert_eq!(creat("/tmp/new", 0o644), Err(EMFILE));
    assert_eq!(about("/tmp/new").links, 1);
    for fd in fds {
        close(fd);
    }
    unlink("/tmp/full");
    unlink("/tmp/new");
}
