//! Tests of bio.rs, the buffer cache.
//!
//! The cache has 15 buffers (NBUF), and gives the one that has gone unused
//! longest to a block that is not in it. So a block is pushed out of the
//! cache by using 15 others (`evict`), and what is then read for it comes
//! from the RAM disk. `on_disk` (tests/mod.rs) looks at the disk without
//! going through the cache at all.
//!
//! The tests write to a block the filesystem is not using: `spare` takes
//! one from the free list and the test gives it back with alloc.rs:free.

use super::*;
use crate::alloc::{alloc, free};
use crate::bio::{
    b_addr, bdwrite, bflush, bread, breada, brelse, bwrite, clrbuf, getblk, incore, setword, word,
};
use crate::buf::{B_DELWRI, B_DONE, B_ERROR, B_WANTED, bfreelist, devtab};
use crate::conf::NODEV;
use crate::proc::{SRUN, SSLEEP};
use crate::slp::chan;
use crate::user::EIO;

/// A block of the root disk that nothing is using, taken from the free
/// list. The test frees it when it has finished.
fn spare() -> usize {
    let bp = alloc(rootdev).unwrap();
    brelse(bp);
    buf[bp].b_blkno.load(Relaxed)
}

/// Set every byte of buffer bp to c.
fn fill(bp: usize, c: u8) {
    for b in b_addr(bp) {
        b.store(c, Relaxed);
    }
}

/// The bytes of buffer bp.
fn bytes(bp: usize) -> Vec<u8> {
    b_addr(bp).iter().map(|b| b.load(Relaxed)).collect()
}

/// The flags of buffer bp.
fn flags(bp: usize) -> usize {
    buf[bp].b_flags.load(Relaxed)
}

/// Use the cache for 15 other blocks, which leaves none of its buffers for
/// anything that was in it before. The blocks are inode blocks, which are
/// only read.
fn evict() {
    for bn in 2..2 + NBUF {
        brelse(bread(rootdev, bn));
    }
}

/// The buffers on the list of available buffers, oldest first.
fn available() -> Vec<usize> {
    let mut list = Vec::new();
    let mut bp = buf[bfreelist].av_forw.load(Relaxed);
    while bp != bfreelist {
        assert_eq!(buf[buf[bp].av_forw.load(Relaxed)].av_back.load(Relaxed), bp);
        list.push(bp);
        bp = buf[bp].av_forw.load(Relaxed);
    }
    list
}

#[test]
fn bread_of_a_block_in_the_cache_does_not_read_the_disk() {
    let _k = kernel();
    let bn = spare();
    let bp = getblk(rootdev, bn);
    fill(bp, 1);
    bwrite(bp);

    // A change made in memory and not written.
    let bp = bread(rootdev, bn);
    fill(bp, 2);
    brelse(bp);
    // The same buffer comes back, with the change: B_DONE says its
    // contents are good, and bread returns without calling the driver.
    let again = bread(rootdev, bn);
    assert_eq!(again, bp);
    assert_eq!(bytes(again), [2; 512]);
    brelse(again);
    assert_eq!(on_disk(bn), [1; 512], "the disk never saw it");

    // Once the block has left the cache, it is read from the disk.
    evict();
    assert_eq!(incore(rootdev, bn), None);
    let bp = bread(rootdev, bn);
    assert_eq!(bytes(bp), [1; 512]);
    brelse(bp);
    free(rootdev, bn);
}

#[test]
fn bwrite_writes_the_block_at_once_and_releases_the_buffer() {
    let _k = kernel();
    let bn = spare();
    let bp = getblk(rootdev, bn);
    assert_ne!(flags(bp) & B_BUSY, 0);
    fill(bp, 0x5a);
    bwrite(bp);
    assert_eq!(on_disk(bn), [0x5a; 512]);
    // Not busy, and its contents are known to be those of the block.
    assert_eq!(flags(bp) & (B_BUSY | B_DELWRI | B_ERROR), 0);
    assert_ne!(flags(bp) & B_DONE, 0);
    assert_eq!(error(), 0);
    free(rootdev, bn);
}

#[test]
fn bdwrite_writes_the_block_only_when_its_buffer_is_wanted_for_another() {
    let _k = kernel();
    let bn = spare();
    let bp = getblk(rootdev, bn);
    clrbuf(bp);
    bwrite(bp);

    let bp = getblk(rootdev, bn);
    fill(bp, 7);
    bdwrite(bp);
    assert_eq!(flags(bp) & B_BUSY, 0, "the buffer is released");
    assert_ne!(flags(bp) & B_DELWRI, 0);
    assert_eq!(on_disk(bn), [0; 512], "and the disk has the old block");
    // Whoever asks for the block meanwhile gets the new contents.
    let again = bread(rootdev, bn);
    assert_eq!(bytes(again), [7; 512]);
    brelse(again);

    // getblk, taking the buffer for another block, finds it marked and
    // writes it first.
    evict();
    assert_eq!(on_disk(bn), [7; 512]);
    free(rootdev, bn);
}

#[test]
fn bflush_writes_the_delayed_blocks_now() {
    let _k = kernel();
    let (a, b) = (spare(), spare());
    for (bn, c) in [(a, 3), (b, 4)] {
        let bp = getblk(rootdev, bn);
        fill(bp, c);
        bdwrite(bp);
    }
    // Another device's blocks: nothing of ours is written.
    bflush(1 << 8);
    assert_ne!(flags(incore(rootdev, a).unwrap()) & B_DELWRI, 0);

    bflush(rootdev);
    assert_eq!(on_disk(a), [3; 512]);
    assert_eq!(on_disk(b), [4; 512]);
    // Both are still in the cache, written and free.
    for bn in [a, b] {
        let bp = incore(rootdev, bn).unwrap();
        assert_eq!(flags(bp) & (B_DELWRI | B_BUSY), 0);
        assert_ne!(flags(bp) & B_DONE, 0);
    }

    // NODEV means every device, which is what sync asks for.
    let bp = getblk(rootdev, a);
    fill(bp, 5);
    bdwrite(bp);
    bflush(NODEV);
    assert_eq!(on_disk(a), [5; 512]);
    free(rootdev, b);
    free(rootdev, a);
}

#[test]
fn brelse_puts_the_buffer_last_in_line_to_be_reused() {
    let _k = kernel();
    let bn = spare();
    let bp = bread(rootdev, bn);
    assert_ne!(flags(bp) & B_BUSY, 0);
    assert!(!available().contains(&bp), "a busy buffer is not available");
    brelse(bp);
    assert_eq!(flags(bp) & B_BUSY, 0);
    assert_eq!(available().last(), Some(&bp));
    assert_eq!(available().len(), NBUF);
    free(rootdev, bn);
}

#[test]
fn the_buffer_unused_longest_is_the_one_reused() {
    let _k = kernel();
    // Fifteen blocks fill the cache, 2 the oldest.
    evict();
    // 2 is used again, which makes 3 the oldest.
    brelse(bread(rootdev, 2));
    // A sixteenth block takes the oldest buffer.
    brelse(bread(rootdev, 2 + NBUF));
    assert_eq!(incore(rootdev, 3), None);
    assert!(incore(rootdev, 2).is_some());
    assert!(incore(rootdev, 4).is_some());
}

#[test]
fn incore_says_whether_a_block_has_a_buffer() {
    let _k = kernel();
    let bn = spare();
    evict();
    assert_eq!(incore(rootdev, bn), None);
    let bp = bread(rootdev, bn);
    // Busy or not makes no difference.
    assert_eq!(incore(rootdev, bn), Some(bp));
    brelse(bp);
    assert_eq!(incore(rootdev, bn), Some(bp));
    // The same block number on another minor device is another block.
    assert_eq!(incore(rootdev | 1, bn), None);
    free(rootdev, bn);
}

#[test]
fn getblk_of_a_busy_buffer_would_wait_until_it_is_released() {
    let _k = kernel();
    let bn = spare();
    let bp = bread(rootdev, bn);
    // The test holds the buffer and is the only process, so nobody will
    // ever release it.
    assert_eq!(run(|| getblk(rootdev, bn)), Outcome::WaitsForEver);
    assert_ne!(flags(bp) & B_WANTED, 0);
    assert_eq!(proc[1].p_stat.load(Relaxed), SSLEEP);
    assert_eq!(proc[1].p_wchan.load(Relaxed), chan(&buf[bp]));
    // brelse sees that the buffer is wanted and wakes whoever sleeps on
    // it.
    brelse(bp);
    assert_eq!(proc[1].p_stat.load(Relaxed), SRUN);
    assert_eq!(flags(bp) & (B_WANTED | B_BUSY), 0);
    free(rootdev, bn);
}

#[test]
fn getblk_with_every_buffer_busy_would_wait_for_any_of_them() {
    let _k = kernel();
    // NODEV asks for a buffer that belongs to no block, as exec does for
    // somewhere to put the arguments.
    let held: Vec<usize> = (0..NBUF).map(|_| getblk(NODEV, 0)).collect();
    assert!(available().is_empty());
    assert_eq!(run(|| getblk(NODEV, 0)), Outcome::WaitsForEver);
    assert_ne!(flags(bfreelist) & B_WANTED, 0);
    assert_eq!(proc[1].p_wchan.load(Relaxed), chan(&buf[bfreelist]));
    brelse(held[0]);
    assert_eq!(proc[1].p_stat.load(Relaxed), SRUN);
    assert_eq!(flags(bfreelist) & B_WANTED, 0);
    for &bp in &held[1..] {
        brelse(bp);
    }
}

#[test]
fn getblk_with_nodev_gives_a_buffer_for_no_block() {
    let _k = kernel();
    let bp = getblk(NODEV, 0);
    assert_eq!(buf[bp].b_dev.load(Relaxed), NODEV);
    assert_ne!(flags(bp) & B_BUSY, 0);
    // It is on no device's list, so no block number finds it.
    assert_eq!(incore(rootdev, 0), None);
    let other = getblk(NODEV, 0);
    assert_ne!(other, bp, "asking again gives another buffer");
    brelse(other);
    brelse(bp);
}

#[test]
fn a_block_past_the_end_of_the_disk_is_an_error() {
    let _k = kernel();
    // The disk has 2048 blocks (fs/proto).
    let bp = bread(rootdev, 2048);
    assert_ne!(flags(bp) & B_ERROR, 0);
    // geterror: the driver gave no number of its own, so EIO.
    assert_eq!(error(), EIO);
    brelse(bp);
    // brelse breaks the buffer's tie to the block, so that the block is
    // not found in the cache and is tried again.
    assert_eq!(incore(rootdev, 2048), None);

    // Writing is refused in the same way.
    let bp = getblk(rootdev, 5000);
    bwrite(bp);
    assert_eq!(error(), EIO);
    assert_eq!(incore(rootdev, 5000), None);

    // There is one RAM disk. Minor device 1 has no blocks at all.
    let bp = bread(rootdev | 1, 0);
    assert_ne!(flags(bp) & B_ERROR, 0);
    assert_eq!(error(), EIO);
    brelse(bp);

    // The last block there is can be read.
    let bp = bread(rootdev, 2047);
    assert_eq!(flags(bp) & B_ERROR, 0);
    assert_eq!(error(), 0);
    brelse(bp);
}

#[test]
fn a_device_with_no_driver_is_a_panic() {
    let _k = kernel();
    // bdevsw has one row. SECURITY(V6) in bio.rs: callers must check.
    assert_eq!(
        run(|| getblk(1 << 8, 0)),
        Outcome::Panicked("blkdev".to_string())
    );
}

#[test]
fn breada_reads_the_block_and_starts_on_the_next() {
    let _k = kernel();
    evict();
    let (a, b) = (100, 101);
    let bp = breada(rootdev, a, b);
    assert_eq!(buf[bp].b_blkno.load(Relaxed), a);
    assert_eq!(bytes(bp), on_disk(a));
    // The read-ahead block is in the cache and nobody holds it: its read
    // was B_ASYNC, so iodone released it.
    let ra = incore(rootdev, b).unwrap();
    assert_eq!(flags(ra) & B_BUSY, 0);
    assert_ne!(flags(ra) & B_DONE, 0);
    assert_eq!(bytes(ra), on_disk(b));
    brelse(bp);
    // With both in the cache already it is bread.
    let again = breada(rootdev, a, b);
    assert_eq!(again, bp);
    brelse(again);
    // Read-ahead block 0 means there is none.
    brelse(breada(rootdev, a, 0));
}

#[test]
fn clrbuf_zeroes_the_buffer_and_word_reads_it_low_byte_first() {
    let _k = kernel();
    let bp = getblk(NODEV, 0);
    fill(bp, 0xff);
    setword(bp, 3, 0x1234);
    assert_eq!(bytes(bp)[6..8], [0x34, 0x12]);
    assert_eq!(word(bp, 3), 0x1234);
    assert_eq!(word(bp, 4), 0xffff);
    clrbuf(bp);
    assert_eq!(bytes(bp), [0; 512]);
    brelse(bp);
}

#[test]
fn every_buffer_is_on_one_device_list_and_all_are_available() {
    let _k = kernel();
    brelse(bread(rootdev, 2));
    assert_eq!(available().len(), NBUF);
    // A buffer is on the list of the device whose block it holds, or on
    // bfreelist's own if it holds none. Follow both lists, forwards.
    let mut seen = Vec::new();
    for head in [bfreelist, devtab(0)] {
        let mut bp = buf[head].b_forw.load(Relaxed);
        while bp != head {
            assert_eq!(buf[buf[bp].b_forw.load(Relaxed)].b_back.load(Relaxed), bp);
            assert_eq!(buf[bp].b_dev.load(Relaxed) >= 0, head != bfreelist);
            seen.push(bp);
            bp = buf[bp].b_forw.load(Relaxed);
        }
    }
    seen.sort();
    assert_eq!(seen, (0..NBUF).collect::<Vec<_>>());
}
