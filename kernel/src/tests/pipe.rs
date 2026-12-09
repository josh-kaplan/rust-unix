//! Tests of pipe.rs: pipes, through the system calls pipe, read, write
//! and close.
//!
//! One process plays both ends. Where a real reader or writer would wait
//! for the other, the test sees that the kernel has nothing left to run
//! (`Outcome::WaitsForEver`, tests/mod.rs), looks at how the sleeper was
//! left, and then does by hand what the other process would have done.

use super::*;
use crate::file::{FPIPE, FREAD, FWRITE};
use crate::fio::getf;
use crate::inode::{ILARG, IREAD, IWRITE};
use crate::mmu::KERNBASE;
use crate::param::{PPIPE, SIGPIPE, SIGSYS};
use crate::pipe::{rchan, wchan};
use crate::proc::{SRUN, SWAIT};
use crate::user::{EBADF, EFAULT, EPIPE};

/// Close a descriptor. (close leaves r0, where the descriptor is, alone.)
fn close(fd: usize) {
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
}

/// The inode behind descriptor fd: its index in the inode table.
fn inode_of(fd: usize) -> usize {
    file[getf(fd).unwrap()].f_inode.load(Relaxed)
}

/// How much has been written to the pipe with inode ip since it was last
/// empty, and how much of that has been read through descriptor r.
fn level(ip: usize, r: usize) -> (usize, usize) {
    (
        inode[ip].i_size.load(Relaxed),
        file[getf(r).unwrap()].f_offset.load(Relaxed),
    )
}

/// The bits of a pipe's i_mode that say a reader (IREAD) or a writer
/// (IWRITE) is asleep waiting for the other end.
fn waiting(ip: usize) -> u16 {
    inode[ip].i_mode.load(Relaxed) & (IREAD | IWRITE)
}

/// n bytes that are different from their neighbours.
fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

#[test]
fn pipe_returns_a_descriptor_to_read_from_and_one_to_write_to() {
    let _k = kernel();
    let before = census();
    let (r, w) = pipe().unwrap();
    assert_eq!((r, w), (0, 1), "the two lowest that were free");
    let (rf, wf) = (getf(r).unwrap(), getf(w).unwrap());
    assert_ne!(rf, wf, "two entries of the file table");
    assert_eq!(file[rf].f_flag.load(Relaxed), FREAD | FPIPE);
    assert_eq!(file[wf].f_flag.load(Relaxed), FWRITE | FPIPE);
    // And one inode, with a reference for each end, no name and so no
    // links, and nothing in it. It is left unlocked.
    let ip = inode_of(r);
    assert_eq!(inode_of(w), ip);
    let p = &inode[ip];
    assert_eq!(p.i_count.load(Relaxed), 2);
    assert_eq!(p.i_mode.load(Relaxed), IALLOC);
    assert_eq!(p.i_nlink.load(Relaxed), 0);
    assert_eq!(p.i_size.load(Relaxed), 0);
    assert_eq!(p.i_dev.load(Relaxed), rootdev, "on the root device");
    assert_eq!(p.i_flag.load(Relaxed) & ILOCK, 0);
    assert_eq!(census().files, before.files + 2);
    assert_eq!(census().incore.0, before.incore.0 + 1);
    close(r);
    close(w);
}

#[test]
fn what_is_written_to_a_pipe_is_read_from_its_other_end_in_order() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    assert_eq!(write_fd(w, b"hello, "), Ok(7));
    assert_eq!(write_fd(w, b"world"), Ok(5));
    // i_size is where the next write goes, and the reading end's offset
    // is where the next read comes from.
    assert_eq!(level(ip, r), (12, 0));
    assert_eq!(read_fd(r, 5).unwrap(), b"hello");
    assert_eq!(level(ip, r), (12, 5));
    assert_eq!(write_fd(w, b"!"), Ok(1));
    assert_eq!(read_fd(r, 8).unwrap(), b", world!");
    assert_eq!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0);
    close(r);
    close(w);
}

#[test]
fn a_read_returns_what_is_in_the_pipe_if_that_is_less_than_was_asked_for() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    assert_eq!(write_fd(w, b"abc"), Ok(3));
    // It does not wait for the rest: readi stops at the end of the file.
    assert_eq!(read_fd(r, 100).unwrap(), b"abc");
    // The pipe is empty, and is still where it was. It goes back to the
    // start when the next read finds it so (readp), not before.
    assert_eq!(level(inode_of(r), r), (3, 3));
    close(r);
    close(w);
}

#[test]
fn a_read_of_an_empty_pipe_with_the_writing_end_open_would_wait_for_ever() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    assert_eq!(write_fd(w, b"abc"), Ok(3));
    assert_eq!(read_fd(r, 3).unwrap(), b"abc");

    // Nothing to read, and somebody who may yet write: the reader
    // sleeps. Here there is nobody else, and the kernel has nothing to
    // run.
    let a = ubuf(10);
    assert_eq!(syscall(READ, [r, a, 10, 0]), Outcome::WaitsForEver);
    // It sleeps on the pipe's channel for readers, at a priority a
    // signal can wake it from, with the pipe unlocked and marked as
    // having a reader waiting.
    let p = &proc[1];
    assert_eq!(p.p_stat.load(Relaxed), SWAIT);
    assert_eq!(p.p_wchan.load(Relaxed), rchan(ip));
    assert_eq!(p.p_pri.load(Relaxed), PPIPE);
    assert_eq!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0);
    assert_eq!(waiting(ip), IREAD);
    // Before it slept it put the emptied pipe back to the start.
    assert_eq!(level(ip, r), (0, 0));

    // The writer, when it writes, wakes it.
    assert_eq!(write_fd(w, b"data"), Ok(4));
    assert_eq!(p.p_stat.load(Relaxed), SRUN);
    assert_eq!(waiting(ip), 0);
    // The read that slept cannot be gone back into here. On the Pi it
    // would look again, as this one does, and find the data.
    assert_eq!(read_fd(r, 10).unwrap(), b"data");
    close(r);
    close(w);
}

#[test]
fn a_read_finds_the_end_of_the_file_once_the_writing_end_is_closed() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    assert_eq!(write_fd(w, b"last words"), Ok(10));
    close(w);
    assert_eq!(inode[inode_of(r)].i_count.load(Relaxed), 1);
    // What was written before the close is still to be read.
    assert_eq!(read_fd(r, 4).unwrap(), b"last");
    assert_eq!(read_fd(r, 100).unwrap(), b" words");
    // Then a count of 0, as at the end of any file, and no waiting:
    // nobody is left who could write (V6 readp: "if(ip->i_count < 2)
    // return;").
    assert_eq!(read_fd(r, 100).unwrap(), b"");
    assert_eq!(read_fd(r, 100).unwrap(), b"");
    close(r);
}

#[test]
fn a_copy_of_the_writing_end_keeps_the_pipe_open() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    // As a shell leaves things when it has forked: two descriptors for
    // the writing end. Closing one of them closes nothing.
    let w2 = sys(DUP, [w, 0, 0, 0]).unwrap();
    close(w);
    assert_eq!(inode[ip].i_count.load(Relaxed), 2);
    let a = ubuf(10);
    assert_eq!(syscall(READ, [r, a, 10, 0]), Outcome::WaitsForEver);
    // Closing the last of them wakes the reader, to find the end of the
    // file (fio.rs:closef).
    close(w2);
    assert_eq!(proc[1].p_stat.load(Relaxed), SRUN);
    assert_eq!(waiting(ip), 0);
    assert_eq!(read_fd(r, 10).unwrap(), b"");
    close(r);
}

#[test]
fn a_write_to_a_pipe_nobody_can_read_is_epipe_and_the_signal_sigpipe() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(w);
    close(r);
    // SIGPIPE ends a program that has not asked to ignore it: that is
    // what stops "ls | crash" when the reader dies. The test has asked.
    let (end, sent) = ignoring(SIGPIPE, || write_fd(w, b"anyone?"));
    assert_eq!((end, sent), (Err(EPIPE), true));
    assert_eq!(inode[ip].i_size.load(Relaxed), 0, "nothing was written");
    assert_eq!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0);
    // A write of nothing is not an attempt: V6 writep returns for a
    // count of 0 before it looks for a reader.
    let (end, sent) = ignoring(SIGPIPE, || write_fd(w, b""));
    assert_eq!((end, sent), (Ok(0), false));
    close(w);
}

#[test]
fn each_end_of_a_pipe_is_good_for_one_thing() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    assert_eq!(write_fd(w, b"x"), Ok(1));
    // sys2.rs:rdwr checks the descriptor's flags before it asks what
    // kind of file this is.
    assert_eq!(read_fd(w, 1), Err(EBADF));
    assert_eq!(write_fd(r, b"y"), Err(EBADF));
    assert_eq!(read_fd(r, 10).unwrap(), b"x");
    close(r);
    close(w);
}

#[test]
fn a_write_of_more_than_the_pipe_holds_would_wait_once_4096_bytes_are_in() {
    let _k = kernel();
    let before = census();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    let bytes = pattern(5000);
    let a = ubuf(5000);
    poke(a, &bytes);
    // writep writes what there is room for and sleeps until a reader has
    // emptied the pipe. There is no reader but the test.
    assert_eq!(syscall(WRITE, [w, a, 5000, 0]), Outcome::WaitsForEver);
    let p = &proc[1];
    assert_eq!(p.p_stat.load(Relaxed), SWAIT);
    assert_eq!(p.p_wchan.load(Relaxed), wchan(ip));
    assert_eq!(level(ip, r), (4096, 0));
    assert_eq!(waiting(ip), IWRITE);
    assert_eq!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0);
    // 4096 bytes is the eight blocks an inode names itself: a pipe
    // never needs an indirect block (pipe.rs:PIPSIZ).
    assert_eq!(census().blocks, before.blocks - 8);
    assert_eq!(inode[ip].i_mode.load(Relaxed) & ILARG, 0);

    // The reader takes it all, in pieces.
    let mut got = Vec::new();
    for n in [1000, 1000, 1000, 1000, 1000] {
        got.extend(read_fd(r, n).unwrap());
    }
    assert_eq!(got, bytes[..4096]);
    // Reading does not make room: the pipe is "full" until a read finds
    // it empty. That read puts it back to the start and wakes the
    // writer, and then sleeps itself, for the writer to write the rest.
    assert_eq!(level(ip, r), (4096, 4096));
    assert_eq!(waiting(ip), IWRITE);
    let b = ubuf(10);
    assert_eq!(syscall(READ, [r, b, 10, 0]), Outcome::WaitsForEver);
    assert_eq!(level(ip, r), (0, 0));
    assert_eq!(waiting(ip), IREAD);
    assert_eq!(p.p_wchan.load(Relaxed), rchan(ip));

    close(w);
    assert_eq!(p.p_stat.load(Relaxed), SRUN);
    close(r);
    assert_eq!(census(), before);
}

#[test]
fn a_bad_buffer_is_efault_and_leaves_the_pipe_as_it_was() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    assert_eq!(write_fd(w, b"kept"), Ok(4));
    for bad in [0x2000_0000, KERNBASE] {
        let (end, sent) = ignoring(SIGSYS, || sys(WRITE, [w, bad, 10, 0]));
        assert_eq!((end, sent), (Err(EFAULT), true), "{bad:#x}");
        let (end, sent) = ignoring(SIGSYS, || sys(READ, [r, bad, 10, 0]));
        assert_eq!((end, sent), (Err(EFAULT), true), "{bad:#x}");
        assert_eq!(level(ip, r), (4, 0));
        assert_eq!(inode[ip].i_flag.load(Relaxed) & ILOCK, 0);
    }
    assert_eq!(write_fd(w, b" whole"), Ok(6));
    assert_eq!(read_fd(r, 100).unwrap(), b"kept whole");
    close(r);
    close(w);
}

#[test]
fn fstat_of_a_pipe_shows_an_inode_with_no_links_and_what_is_waiting() {
    let _k = kernel();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    assert_eq!(write_fd(w, b"12345"), Ok(5));
    let a = ubuf(36);
    assert_eq!(sys(FSTAT, [r, a, 0, 0]), Ok(r));
    let b = peek(a, 36);
    let word = |i: usize| u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
    // The layout is at sys3.rs:stat1.
    assert_eq!(word(0), rootdev as u16);
    assert_eq!(word(1) as usize, inode[ip].i_number.load(Relaxed));
    assert_eq!(word(2), IALLOC, "no type and no permissions");
    assert_eq!(word(3), 0, "no links, and the super-user's");
    assert_eq!((word(4), word(5)), (0, 5), "the size is what was written");
    assert_ne!(word(6), 0, "it is kept in a block of the disk");
    // Both ends are the same inode.
    let a2 = ubuf(36);
    assert_eq!(sys(FSTAT, [w, a2, 0, 0]), Ok(w));
    assert_eq!(peek(a2, 36), b);
    close(r);
    close(w);
}

#[test]
fn closing_both_ends_gives_back_the_inode_its_blocks_and_the_file_entries() {
    let _k = kernel();
    let before = census();
    let (r, w) = pipe().unwrap();
    let ip = inode_of(r);
    assert_eq!(write_fd(w, &pattern(1000)), Ok(1000));
    let during = census();
    assert_eq!(during.files, before.files + 2);
    assert_eq!(during.open, before.open + 2);
    assert_eq!(during.incore, (before.incore.0 + 1, before.incore.1 + 2));
    assert_eq!(during.blocks, before.blocks - 2);

    // One end closed: its file entry goes, and one reference.
    close(w);
    assert_eq!(census().files, before.files + 1);
    assert_eq!(inode[ip].i_count.load(Relaxed), 1);
    assert_eq!(
        census().blocks,
        before.blocks - 2,
        "the data is still there"
    );
    // The other: the last reference to a file with no links, which iput
    // removes, with what was never read.
    close(r);
    assert_eq!(census(), before);
    assert_eq!(inode[ip].i_count.load(Relaxed), 0);
}
