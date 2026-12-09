//! Tests of sys3.rs: the system calls stat, fstat and dup.
//!
//! Every call is made as a program makes it, through trap and the table
//! of system calls (`sys`, tests/mod.rs).

use super::*;
use crate::clock::time;
use crate::fio::getf;
use crate::inode::{IFCHR, IFDIR, ILARG};
use crate::mmu::KERNBASE;
use crate::param::{NOFILE, ROOTINO, SIGSYS};
use crate::user::{EBADF, EFAULT, EMFILE, ENOENT};

fn open(path: &str, mode: usize) -> Result<usize, u8> {
    sys(OPEN, [0, ustr(path), mode, 0])
}

/// Close a descriptor. (close leaves r0, where the descriptor is, alone.)
fn close(fd: usize) {
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
}

fn unlink(path: &str) {
    assert_eq!(sys(UNLINK, [0, ustr(path), 0, 0]), Ok(0), "unlink {path}");
}

fn dup(fd: usize) -> Result<usize, u8> {
    sys(DUP, [fd, 0, 0, 0])
}

/// The eighteen 16-bit words at user address a, low byte first: what
/// stat and fstat give a program (sys3.rs:stat1 has the layout).
fn words(a: usize) -> [u16; 18] {
    let b = peek(a, 36);
    core::array::from_fn(|i| u16::from_le_bytes([b[2 * i], b[2 * i + 1]]))
}

/// The stat system call, by name.
fn stat(path: &str) -> Result<[u16; 18], u8> {
    let a = ubuf(36);
    sys(STAT, [0, ustr(path), a, 0]).map(|_| words(a))
}

/// The fstat system call, of an open file.
fn fstat(fd: usize) -> Result<[u16; 18], u8> {
    let a = ubuf(36);
    sys(FSTAT, [fd, a, 0, 0]).map(|_| words(a))
}

/// The size in what stat returned: 24 bits, the top 8 in the high byte of
/// word 4 and the rest in word 5.
fn size(w: &[u16; 18]) -> usize {
    (w[4] as usize >> 8) << 16 | w[5] as usize
}

/// The two times in what stat returned, each two words, high word first:
/// when the file was last read, and when it was last changed.
fn times(w: &[u16; 18]) -> (u32, u32) {
    let t = |i: usize| (w[i] as u32) << 16 | w[i + 1] as u32;
    (t(14), t(16))
}

#[test]
fn stat_returns_the_inode_in_the_36_bytes_of_v6s_layout() {
    let _k = kernel();
    // A file with something different in every field: made by user 7 of
    // group 3, and with one byte written at offset 70000, which makes it
    // a large file (its first address is an indirect block) whose size
    // does not fit in 16 bits.
    let made = time.load(Relaxed);
    let fd = as_user(7, 3, || sys(CREAT, [0, ustr("/tmp/s"), 0o640, 0])).unwrap();
    assert_eq!(sys(SEEK, [fd, 70000, 0, 0]), Ok(fd));
    assert_eq!(write_fd(fd, b"!"), Ok(1));
    close(fd);
    // 100 seconds later it is read, but not changed.
    time.fetch_add(100, Relaxed);
    let fd = open("/tmp/s", 0).unwrap();
    assert_eq!(sys(SEEK, [fd, 70000, 0, 0]), Ok(fd));
    assert_eq!(read_fd(fd, 1).unwrap(), b"!");

    // The buffer has room for more, to see that 36 bytes is all stat
    // writes.
    let a = ubuf(40);
    poke(a, &[0xaa; 40]);
    assert_eq!(sys(STAT, [0, ustr("/tmp/s"), a, 0]), Ok(0));
    assert_eq!(peek(a + 36, 4), [0xaa; 4]);
    let w = words(a);

    // The inode itself, as the kernel has it in core.
    let ip = file[getf(fd).unwrap()].f_inode.load(Relaxed);
    let p = &inode[ip];
    assert_eq!(w[0], rootdev as u16, "the device");
    assert_eq!(w[1] as usize, p.i_number.load(Relaxed), "the inode number");
    assert_eq!(w[2], IALLOC | ILARG | 0o640, "the mode");
    assert_eq!(w[2], p.i_mode.load(Relaxed));
    assert_eq!(w[3].to_le_bytes(), [1, 7], "links, then the owner");
    assert_eq!(w[4].to_le_bytes(), [3, 1], "the group, then the size's top");
    assert_eq!(w[5], (70001 - 65536) as u16, "the rest of the size");
    assert_eq!(size(&w), p.i_size.load(Relaxed));
    for i in 0..8 {
        assert_eq!(w[6 + i] as usize, p.i_addr[i].load(Relaxed), "address {i}");
    }
    assert_ne!(w[6], 0);
    assert_eq!(w[7..14], [0; 7]);
    // stat brings the inode on the disk up to date first (iupdat), and
    // the times are read from there.
    assert_eq!(times(&w), (made + 100, made), "read, then changed");

    time.fetch_sub(100, Relaxed);
    close(fd);
    unlink("/tmp/s");
}

#[test]
fn stat_tells_a_directory_and_a_device_from_a_file() {
    let _k = kernel();
    let root = stat("/").unwrap();
    assert_eq!(root[1] as usize, ROOTINO);
    assert_eq!(root[2], IALLOC | IFDIR | 0o755);
    // Its own two names, and a ".." in each of the five directories
    // fs/proto puts in it.
    assert_eq!(root[3].to_le_bytes(), [7, 0]);
    // A device file's first address is its device number, and the
    // console is character device 0, 0. It has no size.
    let tty = stat("/dev/console").unwrap();
    assert_eq!(tty[2], IALLOC | IFCHR | 0o622);
    assert_eq!((tty[6], size(&tty)), (0, 0));
    let motd = stat("/etc/motd").unwrap();
    assert_eq!(motd[2], IALLOC | 0o644);
    assert_eq!(size(&motd), 23);
}

#[test]
fn stat_of_a_name_that_is_not_there_is_enoent() {
    let _k = kernel();
    let a = ubuf(36);
    assert_eq!(sys(STAT, [0, ustr("/tmp/nothing"), a, 0]), Err(ENOENT));
    assert_eq!(peek(a, 36), [0; 36], "nothing is written");
    assert_eq!(stat("/nodir/f"), Err(ENOENT));
}

#[test]
fn fstat_says_what_stat_says_and_follows_the_file_as_it_changes() {
    let _k = kernel();
    let fd = sys(CREAT, [0, ustr("/tmp/s"), 0o644, 0]).unwrap();
    let new = fstat(fd).unwrap();
    assert_eq!(new, stat("/tmp/s").unwrap());
    assert_eq!((size(&new), new[6]), (0, 0), "empty, and no block yet");
    // The descriptor need not be open for reading: fstat reads the
    // inode, not the file.
    assert_eq!(write_fd(fd, &[1; 600]), Ok(600));
    let now = fstat(fd).unwrap();
    assert_eq!(now[1], new[1], "the same inode");
    assert_eq!(size(&now), 600);
    assert!(now[6] != 0 && now[7] != 0, "two blocks");
    assert_eq!(now, stat("/tmp/s").unwrap());
    // It goes on working when the name has gone.
    unlink("/tmp/s");
    assert_eq!(stat("/tmp/s"), Err(ENOENT));
    assert_eq!(fstat(fd).unwrap()[3].to_le_bytes(), [0, 0], "no links");
    close(fd);
}

#[test]
fn fstat_of_a_descriptor_that_is_not_open_is_ebadf() {
    let _k = kernel();
    for bad in [0, NOFILE - 1, NOFILE, usize::MAX] {
        assert_eq!(fstat(bad), Err(EBADF), "{bad}");
    }
}

#[test]
fn stat_into_memory_the_program_may_not_write_is_efault() {
    let _k = kernel();
    let fd = open("/etc/motd", 0).unwrap();
    let before = census();
    // No page; the program's text, which is read-only; the kernel. V6
    // ignores what suword returns, and writes nothing without saying so.
    // Ours is an error (sys3.rs:stat1), and one of those that trap
    // sends SIGSYS for.
    for bad in [0x2000_0000, 0, KERNBASE] {
        let (end, sent) = ignoring(SIGSYS, || sys(STAT, [0, ustr("/etc/motd"), bad, 0]));
        assert_eq!((end, sent), (Err(EFAULT), true), "{bad:#x}");
        let (end, sent) = ignoring(SIGSYS, || sys(FSTAT, [fd, bad, 0, 0]));
        assert_eq!((end, sent), (Err(EFAULT), true), "{bad:#x}");
    }
    // A buffer that starts in the program's memory and runs off the end:
    // what fits is written.
    let good = stat("/etc/motd").unwrap();
    let end = USTACK - 20;
    let (r, _) = ignoring(SIGSYS, || sys(STAT, [0, ustr("/etc/motd"), end, 0]));
    assert_eq!(r, Err(EFAULT));
    let whole: Vec<u8> = good.iter().flat_map(|w| w.to_le_bytes()).collect();
    assert_eq!(peek(end, 20), whole[..20]);
    poke(end, &[0; 20]);
    assert_eq!(census(), before, "stat gave the inode back each time");
    close(fd);
}

#[test]
fn dup_returns_the_lowest_free_descriptor_for_the_same_open_file() {
    let _k = kernel();
    let a = open("/etc/motd", 0).unwrap();
    let b = open("/etc/demo", 0).unwrap();
    let c = open("/etc/demo", 0).unwrap();
    assert_eq!((a, b, c), (0, 1, 2));
    close(b);
    // 1 is free again, and lower than 3.
    assert_eq!(dup(a), Ok(1));
    assert_eq!(dup(a), Ok(3));
    // One entry of the file table, counted three times, and so one
    // offset: what is read through one descriptor is not read again
    // through another.
    assert_eq!(getf(1), getf(a));
    assert_eq!(file[getf(a).unwrap()].f_count.load(Relaxed), 3);
    assert_eq!(census().files, 2);
    assert_eq!(read_fd(a, 8).unwrap(), b"Welcome ");
    assert_eq!(read_fd(1, 3).unwrap(), b"to ");
    assert_eq!(read_fd(3, 100).unwrap(), b"os-unix-v6.\n");
    assert_eq!(read_fd(a, 100).unwrap(), b"");
    // The copies outlive the original.
    close(a);
    assert_eq!(sys(SEEK, [1, 0, 0, 0]), Ok(1));
    assert_eq!(read_fd(3, 7).unwrap(), b"Welcome");
    close(1);
    close(3);
    close(c);
}

#[test]
fn dup_of_a_descriptor_that_is_not_open_is_ebadf() {
    let _k = kernel();
    for bad in [0, NOFILE - 1, NOFILE, usize::MAX] {
        assert_eq!(dup(bad), Err(EBADF), "{bad}");
    }
    assert_eq!(census().open, 0);
}

#[test]
fn dup_with_all_15_descriptors_in_use_is_emfile() {
    let _k = kernel();
    let fd = open("/etc/motd", 0).unwrap();
    for i in 1..NOFILE {
        assert_eq!(dup(fd), Ok(i));
    }
    let fp = getf(fd).unwrap();
    assert_eq!(file[fp].f_count.load(Relaxed), NOFILE);
    assert_eq!(dup(fd), Err(EMFILE));
    assert_eq!(file[fp].f_count.load(Relaxed), NOFILE);
    // Fifteen descriptors, one entry of the file table, one inode.
    assert_eq!((census().open, census().files), (NOFILE, 1));
    for i in 0..NOFILE {
        close(i);
    }
}
