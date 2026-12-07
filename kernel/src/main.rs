//! The os-unix-v6 kernel: UNIX Sixth Edition, ported to Rust on the
//! Raspberry Pi 3 B+.

#![no_std]
#![no_main]
// Translated code keeps V6's names (proc, lbolt, runrun), which are lower case.
#![allow(non_upper_case_globals)]

mod alloc;
mod bio;
mod buf;
mod clock;
mod conf;
mod elf;
mod file;
mod filsys;
mod fio;
mod iget;
mod inode;
mod machine;
mod malloc;
mod mmu;
mod nami;
mod param;
mod pipe;
mod prf;
mod proc;
mod rd;
mod rdwri;
mod sig;
mod slp;
mod subr;
mod sys1;
mod sys2;
mod sys3;
mod sys4;
mod sysent;
mod timer;
mod trap;
mod tty;
mod uart;
mod user;

use core::arch::global_asm;
use core::panic::PanicInfo;

use core::sync::atomic::Ordering::Relaxed;

use conf::rootdev;
use iget::iget;
use inode::{ILOCK, inode, rootdir};
use malloc::{coremap, mfree};
use mmu::{PGSIZE, PHYSTOP, USTACK, estabur};
use param::{ROOTINO, SSIZE};
use prf::panic;
use prf::{Arg, printf};
use proc::{SRUN, SSYS, proc};
use slp::{newproc, sched};
use trap::Frame;
use user::u;

// The entry point, _start. It sets up a stack and calls main.
global_asm!(include_str!("boot.s"));
// The exception vector table and register save/restore.
global_asm!(include_str!("vectors.s"));

/// Initialization code. Called from boot.s as soon as a stack has been
/// established.
///
/// V6: sys/ken/main.c:main (Lions 1550). Not yet a translation: this is the
/// skeleton of V6's main, with each stage we have not built left as a
/// comment. Stages get filled in as their subsystems land. The line numbers
/// below are lines of sys/ken/main.c.
#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    printf("Initializing kernel ...\n", &[]);

    // zero and free all of core
    // V6 probes for the end of memory, and clears and frees one 64-byte
    // unit at a time. We free everything between the end of the kernel and
    // PHYSTOP in one call, and clear pages when they are allocated.
    let first = mmu::end() / PGSIZE;
    let maxmem = PHYSTOP / PGSIZE - first;
    mfree(&coremap, maxmem, first);
    // V6 prints the size in units of 1/10 K words. We print KiB.
    printf("mem = %l\n", &[Arg::Int(maxmem * PGSIZE / 1024)]);

    // main.c 83-90: determine clock. V6 probes two addresses to find which
    // clock is fitted. Every AArch64 core has a generic timer, so there is
    // nothing to determine.

    // set up system process
    // (V6 also records where process 0's memory is, p_addr and p_size, and
    // flags it SLOAD, in core.)
    proc[0].p_stat.store(SRUN, Relaxed);
    proc[0].p_flag.fetch_or(SSYS, Relaxed);
    u().u_procp.store(0, Relaxed);

    // main.c 106: start the clock. V6: *lks = 0115;
    timer::restart();

    // main.c 107: cinit, the character lists the tty driver uses.
    bio::binit();
    alloc::iinit();
    // The root directory, and process 0's current directory, which every
    // other process inherits. iget returns an inode locked; these two stay
    // in core, unlocked, for good.
    let Some(rd) = iget(rootdev, ROOTINO) else {
        panic("no root");
    };
    rootdir.store(rd, Relaxed);
    inode[rd].i_flag.fetch_and(!ILOCK, Relaxed);
    let Some(cd) = iget(rootdev, ROOTINO) else {
        panic("no root");
    };
    u().u_cdir.store(cd, Relaxed);
    inode[cd].i_flag.fetch_and(!ILOCK, Relaxed);

    // make init process
    // V6: if(newproc()) { expand(USIZE+1); estabur(0, 1, 0, 0);
    //                     copyout(icode, 0, sizeof icode); return; }
    // In V6 the child runs those lines itself, and the "return" takes it
    // to user address 0. Our newproc cannot give the child the parent's
    // place in this function (slp.rs:newproc), so the parent builds the
    // child's memory, and the child is created already on its way out of
    // the kernel to address 0.
    let Some(p) = newproc(&Frame::user(0, USTACK as u64)) else {
        panic("init");
    };
    if !estabur(p, icode_bytes(), SSIZE) {
        panic("init");
    }

    // enter scheduling loop with system process
    sched();
}

// The first user program, in assembly: four instructions that exec
// /etc/init.
global_asm!(include_str!("icode.s"));

unsafe extern "C" {
    /// The start and the end of the program in icode.s. Only their
    /// addresses mean anything.
    safe static icode: u8;
    safe static eicode: u8;
}

/// The bytes of the first user program.
///
/// V6: sys/ken/main.c:icode, an array of eleven words.
fn icode_bytes() -> &'static [u8] {
    let start = &raw const icode;
    let len = &raw const eicode as usize - start as usize;
    // SAFETY: icode.s defines icode and eicode around a few dozen bytes of
    // read-only data in the kernel image, which nothing ever changes.
    unsafe { core::slice::from_raw_parts(start, len) }
}

/// A panic raised by Rust itself (a failed bounds check, an overflow, ...)
/// goes to V6's panic.
#[panic_handler]
fn rust_panic(info: &PanicInfo) -> ! {
    prf::panic(info.message().as_str().unwrap_or("rust panic"))
}
