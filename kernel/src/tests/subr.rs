//! Tests of subr.rs: bmap, which says where on the disk each block of a
//! file is, and passc and cpass, which move one character to or from
//! wherever a read or write is going.
//!
//! An inode has room for eight block numbers. A small file's are its
//! blocks. A large file's (ILARG) are indirect blocks, each a list of 256
//! block numbers, and the eighth is doubly indirect: a list of 256
//! indirect blocks. The files here have no names (`nameless`,
//! tests/mod.rs), and their last iput frees every block.

use super::*;
use crate::bio::{bwrite, clrbuf, getblk, setword};
use crate::iget::iput;
use crate::inode::ILARG;
use crate::subr::{bmap, cpass, passc, rablock};
use crate::user::{EFAULT, EFBIG, ENOSPC};

/// The eight block numbers of the inode in entry ip.
fn addrs(ip: usize) -> Vec<usize> {
    inode[ip].i_addr.iter().map(|a| a.load(Relaxed)).collect()
}

/// Number i in the list of block numbers that is block bn of the disk.
fn listed(bn: usize, i: usize) -> usize {
    let bp = bread(rootdev, bn);
    let n = word(bp, i) as usize;
    brelse(bp);
    n
}

/// Is the file with inode ip a large one?
fn large(ip: usize) -> bool {
    inode[ip].i_mode.load(Relaxed) & ILARG != 0
}

/// Set up a transfer of n bytes at address base, in user memory or (seg)
/// in u_dent, as rdwr and namei set one up for readi and writei.
fn transfer(base: usize, n: usize, seg: bool) {
    let up = u();
    up.u_base.store(base, Relaxed);
    up.u_count.store(n, Relaxed);
    up.u_offset.store(1000, Relaxed);
    up.u_segflg.store(seg as u8, Relaxed);
}

/// Where the transfer has got to: u_base, u_count and u_offset.
fn progress() -> (usize, usize, usize) {
    let up = u();
    (
        up.u_base.load(Relaxed),
        up.u_count.load(Relaxed),
        up.u_offset.load(Relaxed),
    )
}

#[test]
fn the_first_eight_blocks_of_a_small_file_are_named_in_the_inode() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // A block the file does not have is allocated: this is how a file
    // grows.
    let got: Vec<usize> = (0..8).map(|bn| bmap(ip, bn)).collect();
    assert!(got.iter().all(|bn| (18..2048).contains(bn)));
    assert_eq!(addrs(ip), got);
    assert!(!large(ip));
    assert_eq!(free_blocks(), free - 8);
    // Asked again, the answers are the same and nothing is allocated.
    assert_eq!((0..8).map(|bn| bmap(ip, bn)).collect::<Vec<_>>(), got);
    assert_eq!(free_blocks(), free - 8);
    assert_eq!(error(), 0);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn bmap_leaves_the_next_block_in_rablock_for_reading_ahead() {
    let _k = kernel();
    let ip = nameless(0o644);
    let (a, b) = (bmap(ip, 0), bmap(ip, 1));
    assert_eq!(bmap(ip, 0), a);
    assert_eq!(rablock.load(Relaxed), b);
    // The file has no block 2 yet, and 0 means do not read ahead.
    assert_eq!(bmap(ip, 1), b);
    assert_eq!(rablock.load(Relaxed), 0);
    iput(ip);
}

#[test]
fn the_ninth_block_turns_a_small_file_into_a_large_one() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    let direct: Vec<usize> = (0..8).map(|bn| bmap(ip, bn)).collect();
    let ninth = bmap(ip, 8);
    assert!(large(ip));
    // The eight numbers have moved into a new block, the first indirect
    // block, and the ninth follows them there.
    let ind = addrs(ip)[0];
    assert_eq!(addrs(ip)[1..], [0; 7]);
    assert!(!direct.contains(&ind) && ind != ninth);
    for (i, &bn) in direct.iter().enumerate() {
        assert_eq!(listed(ind, i), bn);
        assert_eq!(bmap(ip, i), bn, "the file's blocks are where they were");
    }
    assert_eq!(listed(ind, 8), ninth);
    assert_eq!(listed(ind, 9), 0);
    assert_eq!(free_blocks(), free - 10);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn each_indirect_block_of_a_large_file_names_256_blocks() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // Block 255 is the last under the first entry of the inode, and 256
    // the first under the second.
    let (a, b) = (bmap(ip, 255), bmap(ip, 256));
    assert!(large(ip));
    let ind = addrs(ip);
    assert_eq!(listed(ind[0], 255), a);
    assert_eq!(listed(ind[1], 0), b);
    assert_eq!(ind[2..], [0; 6]);
    // Two indirect blocks and two of data.
    assert_eq!(free_blocks(), free - 4);
    // Block 1791 is the last that is singly indirect.
    let c = bmap(ip, 7 * 256 - 1);
    assert_eq!(listed(addrs(ip)[6], 255), c);
    assert_eq!(addrs(ip)[7], 0);
    assert_eq!(free_blocks(), free - 6);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn the_eighth_entry_of_a_large_file_is_doubly_indirect() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    let a = bmap(ip, 7 * 256);
    let huge = addrs(ip)[7];
    assert_ne!(huge, 0);
    // The doubly indirect block lists indirect blocks, and the first of
    // them lists the block.
    assert_eq!(listed(listed(huge, 0), 0), a);
    // That, the block itself, and the indirect block of the first entry,
    // made when the file became large.
    assert_eq!(free_blocks(), free - 4);
    // The last block a file can have: number 32767. It is under entry
    // 127 - 7 of the doubly indirect block.
    let z = bmap(ip, 32767);
    assert_eq!(listed(listed(huge, 120), 255), z);
    assert_eq!(free_blocks(), free - 6);
    assert_eq!(error(), 0);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

#[test]
fn a_block_number_past_32767_is_efbig() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // "if(bn & ~077777)": a file is at most 2^15 blocks, 16 MiB.
    assert_eq!(bmap(ip, 32768), 0);
    assert_eq!(error(), EFBIG);
    assert_eq!(bmap(ip, usize::MAX), 0);
    assert_eq!(error(), EFBIG);
    assert_eq!(free_blocks(), free);
    iput(ip);
}

#[test]
fn bmap_returns_0_when_the_disk_is_full() {
    let _k = kernel();
    let ip = nameless(0o644);
    let held = take_blocks(0);
    console();
    assert_eq!(bmap(ip, 0), 0);
    assert_eq!(error(), ENOSPC);
    assert_eq!(console(), "no space on dev 0/0\n\r");
    assert_eq!(addrs(ip), [0; 8]);
    // Nor can a small file become large.
    assert_eq!(bmap(ip, 8), 0);
    assert_eq!(error(), ENOSPC);
    assert!(!large(ip));
    console();
    give_blocks(held);
    iput(ip);
}

/// BUG (V6's; PLAN.md, 7): when a large file needs a new indirect block,
/// bmap allocates it and records its number in the inode, and only then
/// allocates the data block. If the disk fills between the two, bmap
/// releases the indirect block's buffer with brelse: the zeros alloc put
/// in the buffer are never written, and the inode now names a block that
/// still holds whatever its last owner left there. Once the buffer has
/// been reused, the file's "list of blocks" is that old data. Here the
/// old data is a block of 1s, so the file's block 256 is block 1 of the
/// disk, the super block, which a write to the file would then
/// overwrite.
///
/// V6 does the same: "ip->i_addr[i] = bp->b_blkno;" comes before the
/// second alloc, and its failure goes to "brelse(bp)".
#[test]
fn bug_bmap_leaves_a_new_indirect_block_unwritten_when_the_disk_fills() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // Two blocks are left: the first the file will be given and then the
    // second, which holds what an earlier file wrote in it.
    let mut held = take_blocks(0);
    let (first, second) = (held.pop().unwrap(), held.pop().unwrap());
    let bp = getblk(rootdev, second);
    for i in 0..256 {
        setword(bp, i, 1);
    }
    bwrite(bp);
    crate::alloc::free(rootdev, second);
    crate::alloc::free(rootdev, first);

    // Block 256 of an empty file: `first` becomes the indirect block of
    // the change to a large file, `second` the indirect block for blocks
    // 256 to 511, and there is nothing left for the data.
    assert_eq!(bmap(ip, 256), 0);
    assert_eq!(error(), ENOSPC);
    assert_eq!(addrs(ip)[..2], [first, second]);
    assert_eq!(on_disk(second), [1, 0].repeat(256), "never cleared");

    // Other use of the cache takes the buffer that held the zeros.
    for bn in 2..2 + NBUF {
        brelse(bread(rootdev, bn));
    }
    assert_eq!(bmap(ip, 256), 1, "the file's block 256 is the super block");
    assert_eq!(error(), 0);

    // Put it right: clear the block, as it should have been.
    let bp = getblk(rootdev, second);
    clrbuf(bp);
    bwrite(bp);
    console();
    iput(ip);
    give_blocks(held);
    assert_eq!(free_blocks(), free);
}

#[test]
fn passc_gives_the_user_program_a_character_and_counts_it() {
    let _k = kernel();
    let a = ubuf(3);
    transfer(a, 3, false);
    assert_eq!(passc(b'a'), 0);
    assert_eq!(progress(), (a + 1, 2, 1001));
    assert_eq!(passc(b'b'), 0);
    // "Return -1 on the last character of the user's read."
    assert_eq!(passc(b'c'), -1);
    assert_eq!(progress(), (a + 3, 0, 1003));
    assert_eq!(peek(a, 3), b"abc");
    assert_eq!(error(), 0);
}

#[test]
fn passc_to_an_address_the_program_may_not_write_is_efault() {
    let _k = kernel();
    // Nothing is mapped at the first address. The second is the
    // program's text, which it may read and not write. The third is the
    // kernel's.
    for bad in [0x2000_0000, 0, crate::mmu::KERNBASE] {
        transfer(bad, 3, false);
        assert_eq!(passc(b'a'), -1, "{bad:#x}");
        assert_eq!(error(), EFAULT);
        assert_eq!(progress(), (bad, 3, 1000), "nothing moved");
    }
}

#[test]
fn cpass_takes_a_character_from_the_user_program_and_counts_it() {
    let _k = kernel();
    let a = ubuf(3);
    poke(a, &[b'x', 0, 0xff]);
    transfer(a, 3, false);
    assert_eq!(cpass(), b'x' as i32);
    assert_eq!(progress(), (a + 1, 2, 1001));
    // A NUL is a character like any other, and so is 0377, which must
    // not be taken for the -1 that means there are no more.
    assert_eq!(cpass(), 0);
    assert_eq!(cpass(), 0o377);
    assert_eq!(progress(), (a + 3, 0, 1003));
    assert_eq!(cpass(), -1, "u_count is used up");
    assert_eq!(error(), 0);
    assert_eq!(progress(), (a + 3, 0, 1003));
}

#[test]
fn cpass_from_an_address_the_program_may_not_read_is_efault() {
    let _k = kernel();
    for bad in [0x2000_0000, crate::mmu::KERNBASE] {
        transfer(bad, 3, false);
        assert_eq!(cpass(), -1, "{bad:#x}");
        assert_eq!(error(), EFAULT);
        assert_eq!(progress(), (bad, 3, 1000));
    }
}

#[test]
fn with_u_segflg_set_the_characters_go_to_and_from_u_dent() {
    let _k = kernel();
    // V6 takes u_base for any address in the kernel when u_segflg is set.
    // Ours is an offset into the directory entry u_dent, the one thing
    // the kernel reads and writes this way (ADR-0017).
    let dent = || -> Vec<u8> { u().u_dent.iter().map(|c| c.load(Relaxed)).collect() };
    for c in &u().u_dent {
        c.store(b'.', Relaxed);
    }
    transfer(2, 4, true);
    for c in *b"name" {
        passc(c);
    }
    assert_eq!(progress(), (6, 0, 1004));
    assert_eq!(dent(), b"..name..........");

    transfer(3, 3, true);
    assert_eq!([cpass(), cpass(), cpass()], b"ame".map(i32::from));
    assert_eq!(cpass(), -1);
    assert_eq!(error(), 0);
    u().u_segflg.store(0, Relaxed);
}

#[test]
fn with_u_segflg_set_an_address_outside_u_dent_is_efault() {
    let _k = kernel();
    // The entry is 16 bytes: offsets 0 to 15.
    transfer(15, 2, true);
    assert_eq!(passc(b'a'), 0);
    assert_eq!(passc(b'b'), -1);
    assert_eq!(error(), EFAULT);
    assert_eq!(progress(), (16, 1, 1001), "the second did not move");
    transfer(16, 1, true);
    assert_eq!(cpass(), -1);
    assert_eq!(error(), EFAULT);
    // What V6 would take for a kernel address is no offset at all.
    transfer(crate::mmu::KERNBASE, 1, true);
    assert_eq!(passc(b'a'), -1);
    assert_eq!(error(), EFAULT);
    u().u_segflg.store(0, Relaxed);
}
