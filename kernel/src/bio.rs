//! The buffer cache: every disk block the kernel reads or writes passes
//! through here.
//!
//! V6: sys/dmr/bio.c. Translated: bread, breada, bwrite, bdwrite, bawrite,
//! brelse, incore, getblk, iowait, notavail, iodone, clrbuf, binit, bflush,
//! geterror. Dropped as PDP-11 hardware: devstart, rhstart (start routines
//! for DEC disk controllers), mapalloc, mapfree (the 11/70's UNIBUS map).
//! Dropped with swapping: swap, swbuf. Not yet: physio (raw I/O).
//!
//! A buffer is named by its index in buf.rs:buf, where V6 has a pointer.

use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::buf::{B_ASYNC, B_BUSY, B_DELWRI, B_DONE, B_ERROR, B_READ, B_WANTED, bfreelist, buf};
use crate::conf::{NODEV, bdevsw, major, nblkdev};
use crate::machine::{getps, setps, spl0, spl6};
use crate::param::{NBUF, PRIBIO};
use crate::prf::panic;
use crate::slp::{chan, sleep, wakeup};
use crate::user::{EIO, u};

/// This is the set of buffers proper, whose heads were declared in buf.rs.
///
/// The bytes are atomics so that the array can be a plain shared static.
/// The rule that makes sharing them correct is not one the compiler can
/// see: whoever holds a buffer B_BUSY is the only one to touch its bytes.
///
/// V6: sys/dmr/bio.c:buffers, 514 bytes each.
static buffers: [[AtomicU8; 512]; NBUF] = [const { [const { AtomicU8::new(0) }; 512] }; NBUF];

/// The memory of buffer bp: one disk block.
///
/// V6: bp->b_addr.
pub fn b_addr(bp: usize) -> &'static [AtomicU8; 512] {
    &buffers[bp]
}

/// Word i of buffer bp: the block seen as 256 16-bit numbers, as most of
/// the filesystem's own data is. The low byte comes first, on the disk and
/// in the PDP-11's memory.
///
/// V6: the buffer's address used as an int pointer, "ip = bp->b_addr;".
pub fn word(bp: usize, i: usize) -> u16 {
    let b = b_addr(bp);
    u16::from_le_bytes([b[2 * i].load(Relaxed), b[2 * i + 1].load(Relaxed)])
}

/// Set word i of buffer bp.
pub fn setword(bp: usize, i: usize, w: u16) {
    let b = b_addr(bp);
    let [lo, hi] = w.to_le_bytes();
    b[2 * i].store(lo, Relaxed);
    b[2 * i + 1].store(hi, Relaxed);
}

// The following several routines allocate and free buffers with various
// side effects. In general the arguments to an allocate routine are a
// device and a block number, and the value is a pointer to to the buffer
// header; the buffer is marked "busy" so that no on else can touch it. If
// the block was already in core, no I/O need be done; if it is already
// busy, the process waits until it becomes free. The following routines
// allocate a buffer:
//      getblk
//      bread
//      breada
// Eventually the buffer must be released, possibly with the side effect of
// writing it out, by using one of
//      bwrite
//      bdwrite
//      bawrite
//      brelse

/// Read in (if necessary) the block and return a buffer pointer.
///
/// V6: sys/dmr/bio.c:bread.
pub fn bread(dev: i32, blkno: usize) -> usize {
    let rbp = getblk(dev, blkno);
    if buf[rbp].b_flags.load(Relaxed) & B_DONE != 0 {
        return rbp;
    }
    buf[rbp].b_flags.fetch_or(B_READ, Relaxed);
    (bdevsw[major(dev)].d_strategy)(rbp);
    iowait(rbp);
    rbp
}

/// Read in the block, like bread, but also start I/O on the read-ahead
/// block (which is not allocated to the caller)
///
/// V6: sys/dmr/bio.c:breada.
pub fn breada(adev: i32, blkno: usize, rablkno: usize) -> usize {
    let dev = adev;
    let mut rbp = None;
    if incore(dev, blkno).is_none() {
        let bp = getblk(dev, blkno);
        if buf[bp].b_flags.load(Relaxed) & B_DONE == 0 {
            buf[bp].b_flags.fetch_or(B_READ, Relaxed);
            (bdevsw[major(adev)].d_strategy)(bp);
        }
        rbp = Some(bp);
    }
    if rablkno != 0 && incore(dev, rablkno).is_none() {
        let rabp = getblk(dev, rablkno);
        if buf[rabp].b_flags.load(Relaxed) & B_DONE != 0 {
            brelse(rabp);
        } else {
            buf[rabp].b_flags.fetch_or(B_READ | B_ASYNC, Relaxed);
            (bdevsw[major(adev)].d_strategy)(rabp);
        }
    }
    let Some(rbp) = rbp else {
        return bread(dev, blkno);
    };
    iowait(rbp);
    rbp
}

/// Write the buffer, waiting for completion. Then release the buffer.
///
/// V6: sys/dmr/bio.c:bwrite.
pub fn bwrite(bp: usize) {
    let rbp = &buf[bp];
    let flag = rbp.b_flags.load(Relaxed);
    rbp.b_flags
        .fetch_and(!(B_READ | B_DONE | B_ERROR | B_DELWRI), Relaxed);
    (bdevsw[major(rbp.b_dev.load(Relaxed))].d_strategy)(bp);
    if flag & B_ASYNC == 0 {
        iowait(bp);
        brelse(bp);
    } else if flag & B_DELWRI == 0 {
        geterror(bp);
    }
}

/// Release the buffer, marking it so that if it is grabbed for another
/// purpose it will be written out before being given up (e.g. when writing
/// a partial block where it is assumed that another write for the same
/// block will soon follow).
///
/// V6: sys/dmr/bio.c:bdwrite. Left out: magnetic tape, which must be
/// written in the order requested, so V6 writes it at once (bawrite).
pub fn bdwrite(bp: usize) {
    buf[bp].b_flags.fetch_or(B_DELWRI | B_DONE, Relaxed);
    brelse(bp);
}

/// Release the buffer, start I/O on it, but don't wait for completion.
///
/// V6: sys/dmr/bio.c:bawrite.
pub fn bawrite(bp: usize) {
    buf[bp].b_flags.fetch_or(B_ASYNC, Relaxed);
    bwrite(bp);
}

/// release the buffer, with no I/O implied.
///
/// V6: sys/dmr/bio.c:brelse.
pub fn brelse(bp: usize) {
    let rbp = &buf[bp];
    if rbp.b_flags.load(Relaxed) & B_WANTED != 0 {
        wakeup(chan(rbp));
    }
    if buf[bfreelist].b_flags.load(Relaxed) & B_WANTED != 0 {
        buf[bfreelist].b_flags.fetch_and(!B_WANTED, Relaxed);
        wakeup(chan(&buf[bfreelist]));
    }
    if rbp.b_flags.load(Relaxed) & B_ERROR != 0 {
        // no assoc. on error
        // V6: rbp->b_dev.d_minor = -1; -- a minor number no lookup asks
        // for, so the block will not be found in the cache and is read
        // again.
        rbp.b_dev.fetch_or(0o377, Relaxed);
    }
    let backp = &buf[bfreelist].av_back;
    let sps = getps();
    spl6();
    rbp.b_flags
        .fetch_and(!(B_WANTED | B_BUSY | B_ASYNC), Relaxed);
    buf[backp.load(Relaxed)].av_forw.store(bp, Relaxed);
    rbp.av_back.store(backp.load(Relaxed), Relaxed);
    backp.store(bp, Relaxed);
    rbp.av_forw.store(bfreelist, Relaxed);
    setps(sps);
}

/// See if the block is associated with some buffer (mainly to avoid getting
/// hung up on a wait in breada)
///
/// V6: sys/dmr/bio.c:incore, which returns the buffer or 0.
pub fn incore(adev: i32, blkno: usize) -> Option<usize> {
    let dev = adev;
    let dp = bdevsw[major(adev)].d_tab;
    let mut bp = buf[dp].b_forw.load(Relaxed);
    while bp != dp {
        if buf[bp].b_blkno.load(Relaxed) == blkno && buf[bp].b_dev.load(Relaxed) == dev {
            return Some(bp);
        }
        bp = buf[bp].b_forw.load(Relaxed);
    }
    None
}

/// Assign a buffer for the given block. If the appropriate block is already
/// associated, return it; otherwise search for the oldest non-busy buffer
/// and reassign it. When a 512-byte area is wanted for some random reason
/// (e.g. during exec, for the user arglist) getblk can be called with
/// device NODEV to avoid unwanted associativity.
///
/// V6: sys/dmr/bio.c:getblk.
// SECURITY(V6): a device number with no driver is a panic, not an error.
// Every caller that takes a device number from a user or from the disk
// (mount, opening a special file) must check it first.
pub fn getblk(dev: i32, blkno: usize) -> usize {
    // V6: if(dev.d_major >= nblkdev). There the major part of NODEV is
    // the signed byte -1, which passes the test.
    if dev >= 0 && major(dev) >= nblkdev {
        panic("blkdev");
    }

    'lp: loop {
        let dp;
        if dev < 0 {
            dp = bfreelist;
        } else {
            // V6 panics ("devtab") if the driver has no devtab. Ours all do.
            dp = bdevsw[major(dev)].d_tab;
            let mut bp = buf[dp].b_forw.load(Relaxed);
            while bp != dp {
                if buf[bp].b_blkno.load(Relaxed) != blkno || buf[bp].b_dev.load(Relaxed) != dev {
                    bp = buf[bp].b_forw.load(Relaxed);
                    continue;
                }
                spl6();
                if buf[bp].b_flags.load(Relaxed) & B_BUSY != 0 {
                    buf[bp].b_flags.fetch_or(B_WANTED, Relaxed);
                    sleep(chan(&buf[bp]), PRIBIO);
                    spl0();
                    continue 'lp;
                }
                spl0();
                notavail(bp);
                return bp;
            }
        }
        spl6();
        if buf[bfreelist].av_forw.load(Relaxed) == bfreelist {
            buf[bfreelist].b_flags.fetch_or(B_WANTED, Relaxed);
            sleep(chan(&buf[bfreelist]), PRIBIO);
            spl0();
            continue 'lp;
        }
        spl0();
        let bp = buf[bfreelist].av_forw.load(Relaxed);
        notavail(bp);
        let rbp = &buf[bp];
        if rbp.b_flags.load(Relaxed) & B_DELWRI != 0 {
            rbp.b_flags.fetch_or(B_ASYNC, Relaxed);
            bwrite(bp);
            continue 'lp;
        }
        rbp.b_flags.store(B_BUSY, Relaxed);
        // Take it off its old device's list and put it first on dp's.
        let (back, forw) = (rbp.b_back.load(Relaxed), rbp.b_forw.load(Relaxed));
        buf[back].b_forw.store(forw, Relaxed);
        buf[forw].b_back.store(back, Relaxed);
        rbp.b_forw.store(buf[dp].b_forw.load(Relaxed), Relaxed);
        rbp.b_back.store(dp, Relaxed);
        buf[buf[dp].b_forw.load(Relaxed)].b_back.store(bp, Relaxed);
        buf[dp].b_forw.store(bp, Relaxed);
        rbp.b_dev.store(dev, Relaxed);
        rbp.b_blkno.store(blkno, Relaxed);
        return bp;
    }
}

/// Wait for I/O completion on the buffer; return errors to the user.
///
/// V6: sys/dmr/bio.c:iowait.
pub fn iowait(bp: usize) {
    let rbp = &buf[bp];
    spl6();
    while rbp.b_flags.load(Relaxed) & B_DONE == 0 {
        sleep(chan(rbp), PRIBIO);
    }
    spl0();
    geterror(bp);
}

/// Unlink a buffer from the available list and mark it busy.
/// (internal interface)
///
/// V6: sys/dmr/bio.c:notavail.
fn notavail(bp: usize) {
    let rbp = &buf[bp];
    let sps = getps();
    spl6();
    let (back, forw) = (rbp.av_back.load(Relaxed), rbp.av_forw.load(Relaxed));
    buf[back].av_forw.store(forw, Relaxed);
    buf[forw].av_back.store(back, Relaxed);
    rbp.b_flags.fetch_or(B_BUSY, Relaxed);
    setps(sps);
}

/// Mark I/O complete on a buffer, release it if I/O is asynchronous, and
/// wake up anyone waiting for it.
///
/// V6: sys/dmr/bio.c:iodone. A driver calls this, usually from its
/// interrupt handler.
pub fn iodone(bp: usize) {
    let rbp = &buf[bp];
    rbp.b_flags.fetch_or(B_DONE, Relaxed);
    if rbp.b_flags.load(Relaxed) & B_ASYNC != 0 {
        brelse(bp);
    } else {
        rbp.b_flags.fetch_and(!B_WANTED, Relaxed);
        wakeup(chan(rbp));
    }
}

/// Zero the core associated with a buffer.
///
/// V6: sys/dmr/bio.c:clrbuf.
pub fn clrbuf(bp: usize) {
    for p in b_addr(bp) {
        p.store(0, Relaxed);
    }
}

/// Initialize the buffer I/O system by freeing all buffers and setting all
/// device buffer lists to empty.
///
/// V6: sys/dmr/bio.c:binit, which also counts the rows of bdevsw into
/// nblkdev.
pub fn binit() {
    let fl = &buf[bfreelist];
    fl.b_forw.store(bfreelist, Relaxed);
    fl.b_back.store(bfreelist, Relaxed);
    fl.av_forw.store(bfreelist, Relaxed);
    fl.av_back.store(bfreelist, Relaxed);
    for (i, bp) in buf.iter().enumerate().take(NBUF) {
        bp.b_dev.store(NODEV, Relaxed);
        // V6: bp->b_addr = buffers[i];
        bp.b_back.store(bfreelist, Relaxed);
        bp.b_forw.store(fl.b_forw.load(Relaxed), Relaxed);
        buf[fl.b_forw.load(Relaxed)].b_back.store(i, Relaxed);
        fl.b_forw.store(i, Relaxed);
        bp.b_flags.store(B_BUSY, Relaxed);
        brelse(i);
    }
    for bdp in bdevsw.iter() {
        let dp = &buf[bdp.d_tab];
        dp.b_forw.store(bdp.d_tab, Relaxed);
        dp.b_back.store(bdp.d_tab, Relaxed);
    }
}

/// make sure all write-behind blocks on dev (or NODEV for all) are flushed
/// out. (from umount and update)
///
/// V6: sys/dmr/bio.c:bflush.
pub fn bflush(dev: i32) {
    'lp: loop {
        spl6();
        let mut bp = buf[bfreelist].av_forw.load(Relaxed);
        while bp != bfreelist {
            let rbp = &buf[bp];
            if rbp.b_flags.load(Relaxed) & B_DELWRI != 0
                && (dev == NODEV || dev == rbp.b_dev.load(Relaxed))
            {
                rbp.b_flags.fetch_or(B_ASYNC, Relaxed);
                notavail(bp);
                bwrite(bp);
                continue 'lp;
            }
            bp = rbp.av_forw.load(Relaxed);
        }
        spl0();
        return;
    }
}

/// Pick up the device's error number and pass it to the user; if there is
/// an error but the number is 0 set a generalized code. Actually the latter
/// is always true because devices don't yet return specific errors.
///
/// V6: sys/dmr/bio.c:geterror.
pub fn geterror(bp: usize) {
    if buf[bp].b_flags.load(Relaxed) & B_ERROR != 0 {
        let mut e = buf[bp].b_error.load(Relaxed);
        if e == 0 {
            e = EIO;
        }
        u().u_error.store(e, Relaxed);
    }
}
