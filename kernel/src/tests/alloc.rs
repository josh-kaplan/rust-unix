//! Tests of alloc.rs: the free list of blocks, the list of free inodes,
//! and the super block.
//!
//! The root disk (fs/proto) has 2048 blocks. Block 0 is the boot block, 1
//! the super block, 2 to 17 hold the inodes, and the rest, 18 to 2047, are
//! for files.

use super::*;
use crate::alloc::{alloc, free, getfs, ialloc, ifree, update};
use crate::bio::{bdwrite, bwrite, getblk};
use crate::clock::time;
use crate::filsys::Filsys;
use crate::iget::iput;
use crate::param::{NINODE, ROOTINO};
use crate::proc::SRUN;
use crate::slp::{chan, wakeup};
use crate::user::ENOSPC;

/// The root filesystem's super block, as the kernel holds it.
fn fs() -> &'static Filsys {
    &mount[0].m_filsys
}

/// The block number of buffer bp.
fn blkno(bp: usize) -> usize {
    buf[bp].b_blkno.load(Relaxed)
}

/// The two lists in the super block: the free blocks it remembers and the
/// free inodes it remembers.
fn lists() -> (Vec<usize>, Vec<usize>) {
    let fp = fs();
    let blocks = &fp.s_free[..fp.s_nfree.load(Relaxed)];
    let inodes = &fp.s_inode[..fp.s_ninode.load(Relaxed)];
    (
        blocks.iter().map(|b| b.load(Relaxed)).collect(),
        inodes.iter().map(|i| i.load(Relaxed)).collect(),
    )
}

/// Put back the two lists `lists` returned.
fn restore((blocks, inodes): (Vec<usize>, Vec<usize>)) {
    let fp = fs();
    fp.s_nfree.store(blocks.len(), Relaxed);
    for (f, b) in fp.s_free.iter().zip(blocks) {
        f.store(b, Relaxed);
    }
    fp.s_ninode.store(inodes.len(), Relaxed);
    for (f, i) in fp.s_inode.iter().zip(inodes) {
        f.store(i, Relaxed);
    }
}

#[test]
fn iinit_read_the_super_block_of_the_root_disk() {
    let _k = kernel();
    assert!(mount[0].m_inuse.load(Relaxed));
    assert_eq!(mount[0].m_dev.load(Relaxed), rootdev);
    // The two sizes are the first line of fs/proto.
    assert_eq!(fs().s_fsize.load(Relaxed), 2048);
    assert_eq!(fs().s_isize.load(Relaxed), 16);
    assert_eq!(fs().s_flock.load(Relaxed), 0);
    assert_eq!(fs().s_ilock.load(Relaxed), 0);
    assert_eq!(fs().s_ronly.load(Relaxed), 0);
    // The kernel's clock was set from the time mkfs wrote in the super
    // block, and has only gone forwards since.
    assert_ne!(fs().s_time.load(Relaxed), 0);
    assert!(time.load(Relaxed) >= fs().s_time.load(Relaxed));
    assert!(core::ptr::eq(getfs(rootdev), fs()));
}

#[test]
fn alloc_gives_a_cleared_block_and_free_takes_it_back() {
    let _k = kernel();
    let n = free_blocks();
    let bp = alloc(rootdev).unwrap();
    let bn = blkno(bp);
    assert!((18..2048).contains(&bn), "block {bn} is not for files");
    // The buffer is the caller's, busy, and all zeros. Nothing has been
    // written to the disk: the caller writes it when it has filled it.
    assert_ne!(buf[bp].b_flags.load(Relaxed) & B_BUSY, 0);
    assert!(b_addr(bp).iter().all(|b| b.load(Relaxed) == 0));
    assert_ne!(fs().s_fmod.load(Relaxed), 0, "the super block has changed");
    brelse(bp);
    assert_eq!(free_blocks(), n - 1);
    free(rootdev, bn);
    assert_eq!(free_blocks(), n);
}

#[test]
fn the_block_freed_last_is_the_next_allocated() {
    let _k = kernel();
    let (a, b) = (alloc(rootdev).unwrap(), alloc(rootdev).unwrap());
    let (an, bn) = (blkno(a), blkno(b));
    assert_ne!(an, bn);
    brelse(a);
    brelse(b);
    // The list is a stack: alloc takes s_free[--s_nfree] and free stores
    // at s_free[s_nfree++].
    free(rootdev, an);
    let c = alloc(rootdev).unwrap();
    assert_eq!(blkno(c), an);
    brelse(c);
    free(rootdev, an);
    free(rootdev, bn);
}

#[test]
fn the_free_list_carries_on_in_a_free_block_when_the_super_block_runs_out() {
    let _k = kernel();
    let n = free_blocks();
    let before = lists().0;
    // The super block remembers at most 100. Taking 250 goes down the
    // chain at least twice: the last block remembered holds the next 100
    // numbers, and is itself handed out.
    let got: Vec<usize> = (0..250)
        .map(|_| {
            let bp = alloc(rootdev).unwrap();
            brelse(bp);
            blkno(bp)
        })
        .collect();
    let mut sorted = got.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 250, "no block was given out twice");
    assert!(sorted.iter().all(|bn| (18..2048).contains(bn)));
    assert_eq!(free_blocks(), n - 250);
    // Freed in the reverse order, each full list of 100 is written into
    // the block it came from, and the list ends as it began.
    for &bn in got.iter().rev() {
        free(rootdev, bn);
    }
    assert_eq!(free_blocks(), n);
    assert_eq!(lists().0, before);
}

#[test]
fn alloc_with_no_block_left_is_enospc_and_says_so_on_the_console() {
    let _k = kernel();
    let n = free_blocks();
    let held = take_blocks(0);
    assert_eq!(held.len(), n);
    console();
    assert_eq!(alloc(rootdev), None);
    assert_eq!(error(), ENOSPC);
    assert_eq!(console(), "no space on dev 0/0\n\r");
    assert_eq!(fs().s_nfree.load(Relaxed), 0);
    assert_eq!(free_blocks(), 0);
    // Every block for files is either one of those or was in use already,
    // and none came out twice.
    let mut sorted = held.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), n);
    give_blocks(held);
    assert_eq!(free_blocks(), n);
}

#[test]
fn free_refuses_a_block_that_is_not_for_files() {
    let _k = kernel();
    let before = lists();
    // The super block, the last block of inodes, and one past the end of
    // the disk: badblock says no, and nothing is added to the list.
    for bn in [1, 17, 2048] {
        free(rootdev, bn);
        assert_eq!(console(), "bad block on dev 0/0\n\r", "block {bn}");
    }
    assert_eq!(lists(), before);
}

#[test]
fn alloc_passes_over_a_bad_number_in_the_free_list() {
    let _k = kernel();
    let fp = fs();
    // The test wants a list with room for one more number, and with two
    // real ones under it. Holding a block or two gets there, wherever
    // earlier tests left the list.
    let mut held = Vec::new();
    while !(2..100).contains(&fp.s_nfree.load(Relaxed)) {
        let bp = alloc(rootdev).unwrap();
        brelse(bp);
        held.push(blkno(bp));
    }
    let n = fp.s_nfree.load(Relaxed);
    let below = fp.s_free[n - 1].load(Relaxed);
    // A number that is no block of the disk, where the next free block's
    // number should be: a damaged super block.
    fp.s_free[n].store(5000, Relaxed);
    fp.s_nfree.store(n + 1, Relaxed);
    let bp = alloc(rootdev).unwrap();
    assert_eq!(console(), "bad block on dev 0/0\n\r");
    assert_eq!(blkno(bp), below, "the next number in the list is used");
    brelse(bp);
    free(rootdev, below);
    assert_eq!(fp.s_nfree.load(Relaxed), n);
    give_blocks(held);
}

#[test]
fn getfs_empties_lists_whose_counts_cannot_be_right() {
    let _k = kernel();
    let before = lists();
    // "bad count on dev x/y -- the count check failed. At this point, all
    // the counts are zeroed which will almost certainly lead to 'no
    // space'". A count over 100 would index past the end of the list.
    fs().s_nfree.store(101, Relaxed);
    getfs(rootdev);
    assert_eq!(console(), "bad count on dev 0/0\n\r");
    assert_eq!(lists(), (vec![], vec![]));
    restore(before.clone());
    fs().s_ninode.store(101, Relaxed);
    getfs(rootdev);
    assert_eq!(console(), "bad count on dev 0/0\n\r");
    assert_eq!(lists(), (vec![], vec![]));
    restore(before);
    // 100 is a full list, and is left alone.
    let n = fs().s_ninode.swap(100, Relaxed);
    getfs(rootdev);
    assert_eq!(console(), "");
    fs().s_ninode.store(n, Relaxed);
}

#[test]
fn getfs_of_a_device_that_is_not_mounted_is_a_panic() {
    let _k = kernel();
    let end = run(|| getfs(rootdev | 1).s_fsize.load(Relaxed));
    assert_eq!(end, Outcome::Panicked("no fs".to_string()));
}

#[test]
fn ialloc_gives_an_unused_inode_and_the_last_iput_gives_it_back() {
    let _k = kernel();
    let ip = ialloc(rootdev).unwrap();
    let p = &inode[ip];
    let ino = p.i_number.load(Relaxed);
    assert!((2..=256).contains(&ino), "16 blocks of 16 inodes");
    // In core, locked, the caller's only, and blank.
    assert_eq!(p.i_count.load(Relaxed), 1);
    assert_ne!(p.i_flag.load(Relaxed) & ILOCK, 0);
    assert_eq!(p.i_mode.load(Relaxed), 0);
    assert_eq!(p.i_nlink.load(Relaxed), 0);
    assert_eq!(p.i_size.load(Relaxed), 0);
    assert!(p.i_addr.iter().all(|a| a.load(Relaxed) == 0));
    let n = fs().s_ninode.load(Relaxed);
    assert!(!lists().1.contains(&ino), "it is off the list");

    // An inode with no links is removed by the iput that drops the last
    // reference, and iput ends by calling ifree.
    iput(ip);
    assert_eq!(fs().s_ninode.load(Relaxed), n + 1);
    assert_eq!(lists().1.last(), Some(&ino));
    // So it is the next one handed out.
    let again = ialloc(rootdev).unwrap();
    assert_eq!(inode[again].i_number.load(Relaxed), ino);
    iput(again);
}

#[test]
fn ialloc_passes_over_an_inode_on_the_list_that_is_in_use() {
    let _k = kernel();
    // The list is only a hint. Hold one inode, so that the list has room,
    // then put the root directory's number on top of it.
    let mut held = vec![ialloc(rootdev).unwrap()];
    if fs().s_ninode.load(Relaxed) == 0 {
        // That was the last on the list. The next one fills it again.
        held.push(ialloc(rootdev).unwrap());
    }
    let n = fs().s_ninode.load(Relaxed);
    let next = fs().s_inode[n - 1].load(Relaxed);
    ifree(rootdev, ROOTINO);
    assert_eq!(fs().s_ninode.load(Relaxed), n + 1);
    // "Inode was allocated after all. Look some more."
    let ip = ialloc(rootdev).unwrap();
    assert_eq!(inode[ip].i_number.load(Relaxed), next);
    assert_eq!(inode[ip].i_mode.load(Relaxed), 0);
    iput(ip);
    for ip in held {
        iput(ip);
    }
}

#[test]
fn ifree_forgets_an_inode_when_the_list_is_full_or_locked() {
    let _k = kernel();
    let before = lists();
    // "stores up to 100 I nodes in the super block and throws away any
    // more". The inode is still free on the disk, where the next search
    // finds it.
    fs().s_ninode.store(100, Relaxed);
    ifree(rootdev, 200);
    assert_eq!(fs().s_ninode.load(Relaxed), 100);
    restore(before.clone());
    // While ialloc is searching the disk it holds s_ilock, and ifree does
    // not wait for it.
    fs().s_ilock.store(1, Relaxed);
    ifree(rootdev, 200);
    fs().s_ilock.store(0, Relaxed);
    assert_eq!(lists(), before);
}

#[test]
fn ialloc_searches_the_disk_when_the_list_is_empty() {
    let _k = kernel();
    let before = lists();
    let used = census().inodes;
    fs().s_ninode.store(0, Relaxed);
    let ip = ialloc(rootdev).unwrap();
    let ino = inode[ip].i_number.load(Relaxed);
    // The search collects the first 100 free inodes, lowest first, and
    // ialloc takes from the end of the list. The inodes in use are the
    // lowest numbers (mkfs hands them out in order), so the hundredth
    // free one is number used + 100.
    assert_eq!(ino, used + 100);
    assert_eq!(fs().s_ninode.load(Relaxed), 99);
    assert_eq!(fs().s_ilock.load(Relaxed), 0);
    // An inode that is free on the disk but in core, as this one now is
    // (allocated, not yet written), is left out of the next search.
    fs().s_ninode.store(0, Relaxed);
    let other = ialloc(rootdev).unwrap();
    assert_eq!(inode[other].i_number.load(Relaxed), used + 101);
    iput(other);
    iput(ip);
    restore(before);
}

#[test]
fn ialloc_with_no_inode_left_is_enospc_and_says_so_on_the_console() {
    let _k = kernel();
    let before = lists();
    // The inode table has room for fewer inodes than the disk has free,
    // so this cannot be done by taking them all. Say instead that the
    // disk has only the two blocks of inodes that are full.
    let used = census().inodes;
    assert!(used >= 32);
    fs().s_isize.store(2, Relaxed);
    fs().s_ninode.store(0, Relaxed);
    assert_eq!(ialloc(rootdev), None);
    assert_eq!(error(), ENOSPC);
    assert_eq!(console(), "Out of inodes on dev 0/0\n\r");
    fs().s_isize.store(16, Relaxed);
    restore(before);
    assert!(NINODE < 256 - used);
}

#[test]
fn update_writes_the_super_block_to_the_disk() {
    let _k = kernel();
    // Change the super block, as any alloc does.
    let bp = alloc(rootdev).unwrap();
    let bn = blkno(bp);
    brelse(bp);
    assert_ne!(fs().s_fmod.load(Relaxed), 0);
    time.fetch_add(100, Relaxed);
    update();
    assert_eq!(fs().s_fmod.load(Relaxed), 0);
    let sb = on_disk(1);
    // The layout is filsys.rs:Filsys::write. The time is two words, high
    // word first.
    assert_eq!(word_of(&sb, 0), 16);
    assert_eq!(word_of(&sb, 1), 2048);
    let n = fs().s_nfree.load(Relaxed);
    assert_eq!(word_of(&sb, 2) as usize, n);
    assert_eq!(word_of(&sb, 3 + n - 1) as usize, lists().0[n - 1]);
    let now = time.load(Relaxed);
    assert_eq!(fs().s_time.load(Relaxed), now);
    assert_eq!(
        (word_of(&sb, 206) as u32) << 16 | word_of(&sb, 207) as u32,
        now
    );

    // A filesystem mounted read-only is not written.
    free(rootdev, bn);
    fs().s_ronly.store(1, Relaxed);
    update();
    assert_ne!(fs().s_fmod.load(Relaxed), 0);
    assert_eq!(on_disk(1), sb);
    fs().s_ronly.store(0, Relaxed);

    time.fetch_sub(100, Relaxed);
    update();
    let sb = on_disk(1);
    assert_eq!(word_of(&sb, 2) as usize, fs().s_nfree.load(Relaxed));
    assert_eq!(word_of(&sb, 205).to_le_bytes(), [0, 0], "s_fmod, s_ronly");
}

#[test]
fn update_writes_the_blocks_whose_writing_was_put_off() {
    let _k = kernel();
    let bp = alloc(rootdev).unwrap();
    let bn = blkno(bp);
    b_addr(bp)[0].store(9, Relaxed);
    bwrite(bp);
    let bp = getblk(rootdev, bn);
    b_addr(bp)[0].store(0x77, Relaxed);
    bdwrite(bp);
    assert_eq!(on_disk(bn)[0], 9);
    // update ends with bflush(NODEV).
    update();
    assert_eq!(on_disk(bn)[0], 0x77);
    free(rootdev, bn);
}

/// Suspected (PLAN.md, 8): alloc does not look at s_nfree again after it
/// has slept on s_flock, so a count read from a damaged disk meanwhile
/// would index past the end of s_free. Not reached here: it takes a second
/// process that changes the count while the first sleeps, and a process
/// that has slept cannot be carried on in these tests (host/machine.rs).
/// What one process can see is tested: alloc with the list locked sleeps,
/// and the count is checked by getfs when alloc is next called
/// (`getfs_empties_lists_whose_counts_cannot_be_right`).
#[test]
fn alloc_would_wait_while_the_free_list_is_locked() {
    let _k = kernel();
    fs().s_flock.store(1, Relaxed);
    assert_eq!(run(|| alloc(rootdev)), Outcome::WaitsForEver);
    assert_eq!(proc[1].p_wchan.load(Relaxed), chan(&fs().s_flock));
    assert_eq!(run(|| free(rootdev, 100)), Outcome::WaitsForEver);
    fs().s_flock.store(0, Relaxed);
    wakeup(chan(&fs().s_flock));
    assert_eq!(proc[1].p_stat.load(Relaxed), SRUN);
}
