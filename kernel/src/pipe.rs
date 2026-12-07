//! Pipes: a file with two ends, for one process to write and another to
//! read.
//!
//! V6: sys/ken/pipe.c. Translated: pipe, readp, writep, plock. prele, which
//! V6 keeps in pipe.c although every inode is unlocked with it, is in
//! iget.rs.
//!
//! A pipe is an inode on the root device with no name in any directory. It
//! is opened twice: one file structure may only read it and the other only
//! write it. What is written goes into the file's blocks through the
//! buffer cache, like any file's, and what is read comes out of them, so
//! most of a pipe is code that existed already. What this file adds is the
//! waiting: a reader that finds nothing sleeps until there is something,
//! and a writer that finds the pipe full sleeps until there is room.
//!
//! The pipe inode's fields are used in ways of their own:
//!   - i_size is how much has been written since the pipe was last empty,
//!     and so where the next write goes;
//!   - the read end's f_offset is how much of that has been read;
//!   - i_count is 2 while both ends are open, and less when either has
//!     been closed for the last time;
//!   - the IREAD and IWRITE bits of i_mode, which for a file are its
//!     owner's permissions, here mean "a reader is asleep waiting for
//!     data" and "a writer is asleep waiting for room".
//!
//! See docs/notes/023-pipes.md.

use core::sync::atomic::Ordering::Relaxed;

use crate::alloc::ialloc;
use crate::conf::rootdev;
use crate::file::{FPIPE, FREAD, FWRITE, file};
use crate::fio::falloc;
use crate::iget::{iput, prele};
use crate::inode::{IACC, IALLOC, ILOCK, IREAD, IUPD, IWANT, IWRITE, inode};
use crate::param::{NULL, PPIPE, SIGPIPE};
use crate::rdwri::{readi, writei};
use crate::sig::psignal;
use crate::slp::{chan, sleep, wakeup};
use crate::trap::Frame;
use crate::user::{EPIPE, u};

/// Max allowable buffering per pipe. This is also the max size of the file
/// created to implement the pipe. If this size is bigger than 4096, pipes
/// will be implemented in LARG files, which is probably not good.
///
/// V6: sys/ken/pipe.c:PIPSIZ.
const PIPSIZ: usize = 4096;

/// What a writer waiting for room in pipe ip sleeps on.
///
/// V6: "ip+1", the address of the inode's second word. Like every sleep
/// channel it is only a number that sleep and wakeup agree on (slp.rs:chan),
/// and one that nothing else uses: plock sleeps on the inode's own address.
pub fn wchan(ip: usize) -> usize {
    chan(&inode[ip]) + 1
}

/// What a reader waiting for data in pipe ip sleeps on. V6: "ip+2".
pub fn rchan(ip: usize) -> usize {
    chan(&inode[ip]) + 2
}

/// The sys-pipe entry. Allocate an inode on the root device. Allocate 2
/// file structures. Put it all together with flags.
///
/// V6: sys/ken/pipe.c:pipe. The file descriptor to read from comes back in
/// r0 (x0), and the one to write to in r1 (x1).
pub fn pipe(frame: &mut Frame) {
    let Some(ip) = ialloc(rootdev) else {
        return;
    };
    let Some(rf) = falloc(frame) else {
        iput(ip);
        return;
    };
    // falloc leaves the new file descriptor in r0.
    let r = frame.x[0];
    let Some(wf) = falloc(frame) else {
        file[rf].f_count.store(0, Relaxed);
        u().u_ofile[r as usize].store(NULL, Relaxed);
        iput(ip);
        return;
    };
    frame.x[1] = frame.x[0];
    frame.x[0] = r;
    file[wf].f_flag.store(FWRITE | FPIPE, Relaxed);
    file[wf].f_inode.store(ip, Relaxed);
    file[rf].f_flag.store(FREAD | FPIPE, Relaxed);
    file[rf].f_inode.store(ip, Relaxed);
    // One reference for each file structure. ialloc returned the inode
    // locked; storing the flags unlocks it.
    inode[ip].i_count.store(2, Relaxed);
    inode[ip].i_flag.store(IACC | IUPD, Relaxed);
    inode[ip].i_mode.store(IALLOC, Relaxed);
}

/// Read call directed to a pipe.
///
/// V6: sys/ken/pipe.c:readp.
pub fn readp(fp: usize) {
    let rp = &file[fp];
    let ip = rp.f_inode.load(Relaxed);
    let up = u();

    loop {
        // Very conservative locking.
        if plock(ip) {
            return;
        }

        // If the head (read) has caught up with the tail (write), reset
        // both to 0.
        if rp.f_offset.load(Relaxed) == inode[ip].i_size.load(Relaxed) {
            if rp.f_offset.load(Relaxed) != 0 {
                rp.f_offset.store(0, Relaxed);
                inode[ip].i_size.store(0, Relaxed);
                if inode[ip].i_mode.load(Relaxed) & IWRITE != 0 {
                    inode[ip].i_mode.fetch_and(!IWRITE, Relaxed);
                    wakeup(wchan(ip));
                }
            }

            // If there are not both reader and writer active, return
            // without satisfying read.
            // (Nothing read: to the reader, that is the end of the file.)
            prele(ip);
            if inode[ip].i_count.load(Relaxed) < 2 {
                return;
            }
            inode[ip].i_mode.fetch_or(IREAD, Relaxed);
            if sleep(rchan(ip), PPIPE) {
                return;
            }
            continue;
        }

        // Read and return
        // (readi stops at the end of the file, so this reads what there
        // is, which may be less than was asked for.)
        up.u_offset.store(rp.f_offset.load(Relaxed), Relaxed);
        readi(ip);
        rp.f_offset.store(up.u_offset.load(Relaxed), Relaxed);
        prele(ip);
        return;
    }
}

/// Write call directed to a pipe.
///
/// V6: sys/ken/pipe.c:writep.
pub fn writep(fp: usize) {
    let rp = &file[fp];
    let ip = rp.f_inode.load(Relaxed);
    let up = u();
    let mut c = up.u_count.load(Relaxed);

    loop {
        // If all done, return.
        if plock(ip) {
            return;
        }
        if c == 0 {
            prele(ip);
            up.u_count.store(0, Relaxed);
            return;
        }

        // If there are not both read and write sides of the pipe active,
        // return error and signal too.
        if inode[ip].i_count.load(Relaxed) < 2 {
            prele(ip);
            up.u_error.store(EPIPE, Relaxed);
            psignal(up.u_procp.load(Relaxed), SIGPIPE);
            return;
        }

        // If the pipe is full, wait for reads to deplete and truncate it.
        if inode[ip].i_size.load(Relaxed) == PIPSIZ {
            inode[ip].i_mode.fetch_or(IWRITE, Relaxed);
            prele(ip);
            if sleep(wchan(ip), PPIPE) {
                return;
            }
            continue;
        }

        // Write what is possible and loop back.
        up.u_offset.store(inode[ip].i_size.load(Relaxed), Relaxed);
        up.u_count
            .store(c.min(PIPSIZ - up.u_offset.load(Relaxed)), Relaxed);
        c -= up.u_count.load(Relaxed);
        writei(ip);
        prele(ip);
        if inode[ip].i_mode.load(Relaxed) & IREAD != 0 {
            inode[ip].i_mode.fetch_and(!IREAD, Relaxed);
            wakeup(rchan(ip));
        }
    }
}

/// Lock a pipe. If its already locked, set the WANT bit and sleep.
///
/// V6: sys/ken/pipe.c:plock. Returns true if a signal ended the sleep (see
/// slp.rs:sleep). The pipe is then not locked, and the caller gives up.
pub fn plock(ip: usize) -> bool {
    let rp = &inode[ip];
    while rp.i_flag.load(Relaxed) & ILOCK != 0 {
        rp.i_flag.fetch_or(IWANT, Relaxed);
        if sleep(chan(rp), PPIPE) {
            return true;
        }
    }
    rp.i_flag.fetch_or(ILOCK, Relaxed);
    false
}
