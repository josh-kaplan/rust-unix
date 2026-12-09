//! Tests of rdwri.rs: readi and writei, which move bytes between a file
//! and a program's memory.
//!
//! `write_at` and `read_at` (tests/mod.rs) set up u_base, u_count and
//! u_offset as the read and write system calls do, with a buffer in the
//! test process's user memory, and call writei and readi. The files have
//! no names (`nameless`), and their last iput frees every block.

use super::*;
use crate::bio::{b_addr, getblk, incore};
use crate::buf::B_DELWRI;
use crate::iget::iput;
use crate::inode::{IACC, IFBLK, ILARG, IUPD, rootdir};
use crate::mmu::KERNBASE;
use crate::rdwri::{readi, writei};
use crate::user::{EFAULT, EIO, ENOSPC};

/// n bytes that are different at every offset a test compares: byte i is
/// a function of i that does not repeat with the block size.
fn pattern(from: usize, n: usize) -> Vec<u8> {
    (from..from + n)
        .map(|i| (i % 251 + i / 251) as u8)
        .collect()
}

/// The size of the file with inode ip.
fn size(ip: usize) -> usize {
    inode[ip].i_size.load(Relaxed)
}

/// Read or write (readi or writei) n bytes of the file with inode ip at
/// this offset, to or from user address base, and return u_count,
/// u_offset and u_base as they are afterwards.
fn io(f: fn(usize), ip: usize, offset: usize, base: usize, n: usize) -> (usize, usize, usize) {
    let up = u();
    up.u_base.store(base, Relaxed);
    up.u_count.store(n, Relaxed);
    up.u_offset.store(offset, Relaxed);
    up.u_segflg.store(0, Relaxed);
    f(ip);
    (
        up.u_count.load(Relaxed),
        up.u_offset.load(Relaxed),
        up.u_base.load(Relaxed),
    )
}

#[test]
fn what_is_written_across_block_boundaries_is_read_back() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // 1300 bytes from offset 300: the end of block 0, all of blocks 1 and
    // 2, and the start of block 3.
    let data = pattern(300, 1300);
    assert_eq!(write_at(ip, 300, &data), 1300);
    assert_eq!(size(ip), 1600);
    assert_eq!(free_blocks(), free - 4);
    assert_eq!(read_at(ip, 300, 1300), data);
    // The part of block 0 before it was never written, and reads as
    // zeros: alloc clears every block it hands out.
    let mut whole = vec![0; 300];
    whole.extend(&data);
    assert_eq!(read_at(ip, 0, 1600), whole);
    // Any piece of it, wherever it starts and ends.
    for (at, n) in [
        (0, 1),
        (299, 2),
        (511, 2),
        (512, 512),
        (1000, 37),
        (1535, 65),
    ] {
        assert_eq!(read_at(ip, at, n), whole[at..at + n], "{n} at {at}");
    }
    assert_eq!(error(), 0);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn what_is_written_across_the_change_to_a_large_file_is_read_back() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // Blocks 5 to 16 of the file: three that the inode names itself, and
    // nine that need the indirect block. Written in pieces of 700 bytes
    // and read in pieces of 333, so that the pieces and the blocks never
    // line up.
    let (start, len) = (5 * 512 + 100, 6000);
    let data = pattern(start, len);
    for (i, piece) in data.chunks(700).enumerate() {
        assert_eq!(write_at(ip, start + 700 * i, piece), piece.len());
    }
    assert_ne!(inode[ip].i_mode.load(Relaxed) & ILARG, 0);
    assert_eq!(size(ip), start + len);
    // Twelve blocks of data and one indirect block.
    assert_eq!(free_blocks(), free - 13);
    let mut back = Vec::new();
    while back.len() < len {
        let piece = read_at(ip, start + back.len(), 333);
        assert!(!piece.is_empty());
        back.extend(piece);
    }
    assert_eq!(back, data, "every byte");
    // The same after the file has been to the disk and back.
    crate::alloc::update();
    for bn in 2..2 + NBUF {
        brelse(bread(rootdev, bn));
    }
    assert_eq!(read_at(ip, start, 4096), data[..4096]);
    assert_eq!(read_at(ip, start + 4096, len - 4096), data[4096..]);
    assert_eq!(error(), 0);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn a_read_stops_at_the_end_of_the_file() {
    let _k = kernel();
    let ip = nameless(0o644);
    let data = pattern(0, 700);
    write_at(ip, 0, &data);
    // A read that reaches past the end gets what there is.
    assert_eq!(read_at(ip, 600, 512), data[600..]);
    // At the end, and anywhere past it, there is nothing, and that is not
    // an error: it is how a program finds the end of a file.
    let a = ubuf(64);
    for at in [700, 701, 1024, 1 << 20] {
        assert_eq!(io(readi, ip, at, a, 64), (64, at, a), "at {at}");
    }
    assert_eq!(error(), 0);
    iput(ip);
}

#[test]
fn a_read_of_no_bytes_does_nothing() {
    let _k = kernel();
    let ip = nameless(0o644);
    write_at(ip, 0, b"abc");
    inode[ip].i_flag.fetch_and(!IACC, Relaxed);
    assert_eq!(io(readi, ip, 0, 0x2000_0000, 0), (0, 0, 0x2000_0000));
    assert_eq!(error(), 0, "the address is not looked at");
    assert_eq!(
        inode[ip].i_flag.load(Relaxed) & IACC,
        0,
        "nor is the file read"
    );
    // Any other read marks the inode: its time of last reading is due.
    read_at(ip, 0, 1);
    assert_ne!(inode[ip].i_flag.load(Relaxed) & IACC, 0);
    iput(ip);
}

#[test]
fn a_write_past_the_end_makes_the_file_longer_and_one_inside_does_not() {
    let _k = kernel();
    let ip = nameless(0o644);
    inode[ip].i_flag.fetch_and(!(IACC | IUPD), Relaxed);
    assert_eq!(write_at(ip, 0, &[b'a'; 100]), 100);
    assert_eq!(size(ip), 100);
    assert_eq!(inode[ip].i_flag.load(Relaxed) & (IACC | IUPD), IACC | IUPD);
    assert_eq!(write_at(ip, 100, &[b'b'; 500]), 500);
    assert_eq!(size(ip), 600);
    // In the middle: the bytes change and the size does not.
    assert_eq!(write_at(ip, 50, &[b'c'; 100]), 100);
    assert_eq!(size(ip), 600);
    // Ending exactly at the end.
    assert_eq!(write_at(ip, 590, &[b'd'; 10]), 10);
    assert_eq!(size(ip), 600);
    // One byte further.
    assert_eq!(write_at(ip, 600, b"e"), 1);
    assert_eq!(size(ip), 601);
    let mut want = [vec![b'a'; 50], vec![b'c'; 100], vec![b'b'; 440]].concat();
    want.extend(b"dddddddddde");
    assert_eq!(read_at(ip, 0, 1000), want);
    iput(ip);
}

#[test]
fn reading_a_gap_in_a_file_gives_zeros_and_allocates_its_block() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // One byte in block 5, after a seek past the end. Blocks 0 to 4 are
    // not allocated: their numbers in the inode are 0.
    assert_eq!(write_at(ip, 5 * 512, b"!"), 1);
    assert_eq!(size(ip), 5 * 512 + 1);
    assert_eq!(free_blocks(), free - 1);
    assert_eq!(read_at(ip, 2 * 512, 512), [0; 512]);
    // V6's bmap does not know whether it is called to read or to write,
    // and allocates the block in either case.
    assert_eq!(free_blocks(), free - 2);
    assert_ne!(inode[ip].i_addr[2].load(Relaxed), 0);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn a_whole_block_is_written_at_once_and_part_of_one_later() {
    let _k = kernel();
    let ip = nameless(0o644);
    // "Finished this block: write it now, without waiting" (bawrite).
    let data = pattern(0, 512);
    write_at(ip, 0, &data);
    let first = inode[ip].i_addr[0].load(Relaxed);
    assert_eq!(on_disk(first), data);
    // "More will probably follow in the same block: write it later"
    // (bdwrite).
    write_at(ip, 512, &data[..100]);
    let second = inode[ip].i_addr[1].load(Relaxed);
    let bp = incore(rootdev, second).unwrap();
    assert_ne!(buf[bp].b_flags.load(Relaxed) & B_DELWRI, 0);
    assert_eq!(read_at(ip, 512, 100), data[..100]);
    iput(ip);
}

#[test]
fn a_write_that_fills_the_disk_writes_what_fits() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    let held = take_blocks(2);
    console();
    // Three blocks' worth, and room for two.
    assert_eq!(write_at(ip, 0, &[7; 1536]), 1024);
    assert_eq!(error(), ENOSPC);
    assert_eq!(console(), "no space on dev 0/0\n\r");
    assert_eq!(size(ip), 1024);
    assert_eq!(read_at(ip, 0, 2000), [7; 1024]);
    iput(ip);
    give_blocks(held);
    assert_eq!(free_blocks(), free);
}

#[test]
fn a_read_into_memory_the_program_may_not_write_is_efault() {
    let _k = kernel();
    let ip = nameless(0o644);
    write_at(ip, 0, &pattern(0, 600));
    // No page; the program's text, which is read-only; the kernel.
    for bad in [0x2000_0000, 0, KERNBASE] {
        // Nothing has moved, so the program's place in the file is kept.
        assert_eq!(io(readi, ip, 10, bad, 100), (100, 10, bad), "{bad:#x}");
        assert_eq!(error(), EFAULT);
    }
    // A buffer that starts in the program's memory and runs off the end
    // of it: the first block's worth cannot all be copied, and none is.
    let end = USTACK - 20;
    assert_eq!(io(readi, ip, 0, end, 100), (100, 0, end));
    assert_eq!(error(), EFAULT);
    iput(ip);
}

#[test]
fn a_write_from_memory_the_program_may_not_read_is_efault() {
    let _k = kernel();
    let ip = nameless(0o644);
    write_at(ip, 0, b"safe");
    for bad in [0x2000_0000, KERNBASE] {
        assert_eq!(io(writei, ip, 0, bad, 4), (4, 0, bad), "{bad:#x}");
        assert_eq!(error(), EFAULT);
    }
    assert_eq!(read_at(ip, 0, 10), b"safe", "the file is as it was");
    assert_eq!(size(ip), 4);
    iput(ip);
}

/// BUG (V6's; PLAN.md, 9): readi does not look at the result of bread
/// before it copies the buffer to the program. When the read fails, the
/// buffer holds whatever block it was last used for, and that is what the
/// program is given, together with the error. Here the file's first
/// block number is no block of the disk (which the super-user can
/// arrange with mknod, and a damaged disk can do unaided), and the cache
/// is first filled with a mark to show where the bytes come from. On the
/// Pi they would be part of some other file.
///
/// V6: "bp = bread(dn, bn); ... iomove(bp, on, n, B_READ);" with no test
/// of B_ERROR between.
#[test]
fn bug_readi_hands_over_a_stale_buffer_when_the_read_fails() {
    let _k = kernel();
    let ip = nameless(0o644);
    inode[ip].i_size.store(512, Relaxed);
    inode[ip].i_addr[0].store(3000, Relaxed);
    let all: Vec<usize> = (0..NBUF).map(|_| getblk(crate::conf::NODEV, 0)).collect();
    for bp in all {
        for b in b_addr(bp) {
            b.store(b'S', Relaxed);
        }
        brelse(bp);
    }
    let got = read_at(ip, 0, 512);
    assert_eq!(error(), EIO);
    assert_eq!(got, [b'S'; 512], "512 bytes that are not the file's");
    inode[ip].i_addr[0].store(0, Relaxed);
    iput(ip);
}

#[test]
fn a_block_device_file_is_read_as_the_blocks_of_the_device() {
    let _k = kernel();
    // The RAM disk as a file: its "first block number" is the device
    // number (conf.rs:rootdev), and byte n of the file is byte n of the
    // disk. The size of the inode is not looked at.
    let ip = nameless(IFBLK | 0o600);
    inode[ip].i_addr[0].store(rootdev as usize, Relaxed);
    crate::alloc::update();
    // The super block is block 1, and starts with the two sizes from
    // fs/proto: 16 blocks of inodes and 2048 blocks in all.
    assert_eq!(read_at(ip, 512, 4), [16, 0, 0, 8]);
    // A read that crosses blocks: the end of the boot block, the super
    // block, and the start of the first block of inodes.
    let want = [&on_disk(0)[500..], &on_disk(1)[..], &on_disk(2)[..500]].concat();
    assert_eq!(read_at(ip, 500, 1024), want);
    // The driver refuses a block past the end of the disk.
    read_at(ip, 2048 * 512, 1);
    assert_eq!(error(), EIO);
    assert_eq!(size(ip), 0);
    iput(ip);
}

#[test]
fn a_write_to_a_character_device_file_is_done_by_its_driver() {
    let _k = kernel();
    // /dev/console is character device 0, 0. writei hands the whole
    // transfer to the driver's d_write, which here prints it.
    let ip = lookup("/dev/console", 0).unwrap();
    console();
    write_at(ip, 0, b"hello");
    assert_eq!(console(), "hello");
    assert_eq!(size(ip), 0, "a device has no size to change");
    iput(ip);
}

#[test]
fn with_u_segflg_set_a_directory_entry_is_read_into_u_dent() {
    let _k = kernel();
    // How the kernel reads and writes directories for itself (ADR-0017).
    let root = rootdir.load(Relaxed);
    let entry = read_at(root, 16, 16);
    let up = u();
    up.u_base.store(0, Relaxed);
    up.u_count.store(16, Relaxed);
    up.u_offset.store(16, Relaxed);
    up.u_segflg.store(1, Relaxed);
    readi(root);
    assert_eq!(up.u_count.load(Relaxed), 0);
    let dent: Vec<u8> = up.u_dent.iter().map(|c| c.load(Relaxed)).collect();
    assert_eq!(dent, entry);
    assert_eq!(up.u_ino(), crate::param::ROOTINO, "\".\" in the root");

    // More than an entry does not fit, and the rest is refused.
    up.u_base.store(10, Relaxed);
    up.u_count.store(16, Relaxed);
    up.u_offset.store(0, Relaxed);
    readi(root);
    assert_eq!(error(), EFAULT);
    assert_eq!(up.u_count.load(Relaxed), 10, "six bytes fitted");
    up.u_segflg.store(0, Relaxed);
}
