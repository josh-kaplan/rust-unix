//! Tests of main.rs: what the kernel has set up by the time `main` has
//! switched to process 1. `kernel()` ran `main` (tests/mod.rs:boot), so
//! these look at what it left.

use core::sync::atomic::Ordering::Relaxed;

use super::*;
use crate::filsys::mount;
use crate::inode::{IFDIR, IFMT, rootdir};
use crate::machine::{end, icode_bytes, loaded};
use crate::mmu::PHYSTOP;
use crate::param::{PSWP, ROOTINO};
use crate::proc::{SRUN, SSLEEP, SSYS};
use crate::slp::{chan, runout};
use crate::user::{frame, up};

#[test]
fn main_prints_the_size_of_memory() {
    let _k = kernel();
    // Everything from the end of the kernel to PHYSTOP, in KiB.
    let kib = (PHYSTOP - end()) / 1024;
    assert_eq!(
        banner(),
        format!("Initializing kernel ...\n\rmem = {kib}\n\r")
    );
}

#[test]
fn process_0_is_the_scheduler_asleep_for_good() {
    let _k = kernel();
    let p = &proc[0];
    assert_eq!(p.p_stat.load(Relaxed), SSLEEP);
    assert_eq!(p.p_wchan.load(Relaxed), chan(&runout));
    assert_eq!(p.p_pri.load(Relaxed), PSWP);
    assert_ne!(p.p_flag.load(Relaxed) & SSYS, 0);
    assert_eq!(up(0).u_pgtbl.load(Relaxed), 0, "it has no user memory");
}

#[test]
fn process_1_is_ready_to_run_icode_in_user_mode() {
    let _k = kernel();
    let p = &proc[1];
    assert_eq!(p.p_stat.load(Relaxed), SRUN);
    assert_eq!(p.p_pid.load(Relaxed), 1);
    assert_eq!(p.p_ppid.load(Relaxed), 0);

    // Its memory: icode at address 0, which it may execute and not write,
    // and SSIZE pages of stack below USTACK, which it may write and not
    // execute. Nothing else.
    let l1 = u().u_pgtbl.load(Relaxed);
    assert_eq!(loaded(), l1, "and the MMU has been told to use it");
    let (mapped, _) = pages(l1);
    let stack = USTACK - SSIZE * PGSIZE;
    let want: Vec<usize> = [0]
        .into_iter()
        .chain((0..SSIZE).map(|i| stack + i * PGSIZE))
        .collect();
    assert_eq!(mapped.iter().map(|&(va, _)| va).collect::<Vec<_>>(), want);
    for &(va, p) in &mapped {
        assert!(p.user && !p.kexec, "{va:#x}: {p:?}");
        assert_eq!((p.write, p.exec), (va != 0, va == 0), "{va:#x}: {p:?}");
    }
    assert_eq!(peek(0, icode_bytes().len()), icode_bytes());

    // The registers it will enter user mode with: all zero, the pc at 0
    // and the stack pointer at the top of the stack.
    // SAFETY: no process ever runs on its own kernel stack in a test, so
    // the frame newproc made for process 1 is still there.
    let f = unsafe { frame(1) };
    assert_eq!((f.elr, f.sp, f.spsr), (0, USTACK as u64, 0));
    assert_eq!(f.x, [0; 31]);
}

#[test]
fn the_root_filesystem_is_mounted_and_the_root_directory_is_in_core() {
    let _k = kernel();
    assert!(mount[0].m_inuse.load(Relaxed));
    assert_eq!(mount[0].m_dev.load(Relaxed), rootdev);
    let rd = &inode[rootdir.load(Relaxed)];
    assert_eq!(rd.i_dev.load(Relaxed), rootdev);
    assert_eq!(rd.i_number.load(Relaxed), ROOTINO);
    assert_eq!(rd.i_mode.load(Relaxed) & IFMT, IFDIR);
    assert_eq!(rd.i_flag.load(Relaxed) & ILOCK, 0, "it is left unlocked");
    // One reference is rootdir itself, and one each is the current
    // directory of process 0 and of process 1.
    assert_eq!(rd.i_count.load(Relaxed), 3);
    assert_eq!(up(0).u_cdir.load(Relaxed), rootdir.load(Relaxed));
    assert_eq!(up(1).u_cdir.load(Relaxed), rootdir.load(Relaxed));
}

#[test]
fn main_starts_the_clock() {
    let _k = kernel();
    assert!(crate::timer::restarts() >= 1);
}
