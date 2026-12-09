//! Traps: what the kernel does when an exception arrives.
//!
//! V6: sys/ken/trap.c. A system call is carried out; anything else a user
//! program does to get here is a fault, and becomes a signal to it; and a
//! trap from the kernel's own code is a bug in the kernel ("trap not
//! expected"). On the way back to user mode, signals are acted on.

use core::sync::atomic::Ordering::Relaxed;

use crate::clock::clock;
use crate::machine::{spl0, spl7};
use crate::param::{SIGBUS, SIGINS, SIGSEG, SIGSYS, SIGTRC};
use crate::prf::{Arg, panic, printf};
use crate::proc::proc;
use crate::sig::{issig, psig, psignal};
use crate::slp::{runrun, setpri, swtch};
use crate::sysent::sysent;
use crate::timer;
use crate::uart;
use crate::user::{EINTR, u};

/// user error bit in PS: C-bit
///
/// V6: sys/ken/trap.c:EBIT. On AArch64 the carry flag is bit 29 of the
/// saved processor state.
const EBIT: u64 = 1 << 29;

/// Vector numbers at and above this are traps from user mode (vectors.s).
///
/// V6: sys/ken/trap.c:USER, a flag trap adds to dev after testing the saved
/// ps. Here the vector number already says where the trap came from.
const USER: usize = 8;

/// Bits 31:26 of the syndrome register for an svc instruction.
const EC_SVC: usize = 0x15;

/// The registers saved by vectors.s:call, in the order it saves them.
///
/// V6: the words pushed by the hardware and by m40.s:call, which trap.c
/// receives as its arguments (dev, sp, r1, nps, r0, pc, ps) and reaches
/// through u.u_ar0 and the offsets in reg.h. System call handlers here get
/// a reference to the frame in place of u.u_ar0.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Frame {
    /// General registers x0 to x30. V6: r0, r1, ...
    pub x: [u64; 31],
    /// The interrupted pc. V6: pc.
    pub elr: u64,
    /// The interrupted processor state. V6: ps.
    pub spsr: u64,
    /// The user stack pointer. V6: sp.
    pub sp: u64,
}

impl Frame {
    /// The frame of a process that is about to start a user program at
    /// address pc with stack pointer sp: every register zero (so nothing
    /// from the kernel leaks to it), and a saved state of 0, which is user
    /// mode with interrupts on.
    ///
    /// V6: the user-mode ps and the pc of 0 that sys/conf/m40.s:start
    /// pushes after main returns: "mov $170000,-(sp) ; clr -(sp) ; rtt".
    pub const fn user(pc: u64, sp: u64) -> Frame {
        Frame {
            x: [0; 31],
            elr: pc,
            spsr: 0,
            sp,
        }
    }
}

/// Called from vectors.s when an exception occurs. dev is the kind of trap
/// that occurred: the vector number, 0 to 15.
///
/// V6: sys/ken/trap.c:trap. Device interrupts also arrive here, which they
/// do not in V6: there the vector table sends each device straight to its
/// handler (low.s: "kwlp: jsr r0,call; _clock").
///
/// ("C-unwind" and not "C" for the tests on the build machine, which leave
/// trap by unwinding when the kernel switches process or panics. It makes no
/// difference to the kernel built for the Pi, which cannot unwind.)
#[unsafe(no_mangle)]
pub extern "C-unwind" fn trap(dev: usize, frame: &mut Frame, esr: usize, far: usize) {
    if (dev == 5 || dev == USER + 1) && (timer::pending() || uart::pending()) {
        // An IRQ, from the kernel (5) or from a user program (9). Ask each
        // device we know whether it is the one.
        if timer::pending() {
            clock();
        }
        if uart::pending() {
            uart::klrint();
        }
    } else if dev == USER && esr >> 26 == EC_SVC {
        // sys call
        // V6 runs system calls at processor priority 0: m40.s:call1 does
        // "bic $340,PS" before calling trap.
        spl0();
        let up = u();
        up.u_error.store(0, Relaxed);
        frame.spsr &= !EBIT;
        // V6 fetches the instruction that trapped to get the call number:
        // fuiword(pc-2)&077. The CPU has already put the number from the
        // svc instruction in the syndrome register.
        let callp = &sysent[esr & 0o77];
        // V6 fetches the arguments from the words after the instruction.
        // Ours are in registers: x0 plays r0, and x1 onwards are the
        // arguments.
        for i in 0..callp.count {
            up.u_arg[i].store(frame.x[i + 1] as usize, Relaxed);
        }
        // For the calls that take a file name: where namei will read it.
        up.u_dirp.store(up.u_arg[0].load(Relaxed), Relaxed);
        // V6: trap1(callp->call); if(u.u_intflg) u.u_error = EINTR;
        // trap1 exists so that sleep can abandon the call half-way, by
        // jumping back into it (savu(u.u_qsav) there, aretu in sleep).
        // V6 sets u_intflg before the call and clears it after, so it is
        // still set if the call never returned. Ours is set by sleep when
        // a signal ends it, and the call does return (slp.rs:sleep).
        up.u_intflg.store(0, Relaxed);
        (callp.call)(frame);
        if up.u_intflg.load(Relaxed) != 0 {
            up.u_error.store(EINTR, Relaxed);
        }
        let error = up.u_error.load(Relaxed);
        if error != 0 {
            frame.spsr |= EBIT;
            frame.x[0] = error as u64;
        }
        if error >= 100 {
            // No such system call, or an address the program may not use:
            // not an error to report but a program gone wrong. Unless it
            // has asked to ignore the signal, this ends it.
            //
            // V6: i = SIGSYS; ... psignal(u.u_procp, i);
            // V6 does not return the error number as well. A program that
            // ignores SIGSYS then cannot tell that the call failed.
            psignal(up_procp(), SIGSYS);
        }
    } else if dev == USER {
        // A fault in a user program. The exception class, bits 31:26 of
        // the syndrome register, says what kind, and so which signal.
        // Unless the program ignores it, the signal ends it.
        //
        // V6: trap.c, the cases "0+USER: bus error" to "9+USER:
        // segmentation exception". The PDP-11's kinds of fault are not
        // AArch64's, so the match is by meaning.
        let i = match esr >> 26 {
            // An instruction (0x20) or data (0x24) abort: the address is
            // not mapped, or not for that use.
            0x20 | 0x24 => SIGSEG,
            // The pc (0x22) or the stack pointer (0x26) is not aligned.
            0x22 | 0x26 => SIGBUS,
            // A brk instruction.
            0x3c => SIGTRC,
            // Anything else is an instruction the processor would not
            // carry out.
            _ => SIGINS,
        };
        // TEMPORARY: V6 says nothing here. When the signal ends the
        // program it writes the file "core" (sig.c:core) for a debugger to
        // read. Until then, this is the only record of where it went
        // wrong.
        if u().u_signal[i].load(Relaxed) & 1 == 0 {
            printf(
                "pid %l: fault, esr %o pc %o addr %o\n",
                &[
                    Arg::Int(proc[up_procp()].p_pid.load(Relaxed)),
                    Arg::Int(esr),
                    Arg::Int(frame.elr as usize),
                    Arg::Int(far),
                ],
            );
        }
        psignal(up_procp(), i);
    } else {
        // Trap not expected. The numbers are printed in octal, as V6 does.
        printf("trap type %o\n", &[Arg::Int(dev)]);
        printf("esr = %o\n", &[Arg::Int(esr)]);
        printf("elr = %o\n", &[Arg::Int(frame.elr as usize)]);
        printf("far = %o\n", &[Arg::Int(far)]);
        printf("spsr = %o\n", &[Arg::Int(frame.spsr as usize)]);
        panic("trap");
    }

    // out:
    // A process about to return to user mode looks for a signal sent to
    // it, and acts on it: in this kernel, by exiting. This is the only
    // place a signal takes effect.
    //
    // V6: trap.c, "out: if(issig()) psig(); setpri(u.u_procp);", for system
    // calls and faults. For a program that is only computing, V6 does the
    // same from the clock interrupt once a second (clock.c 127). Ours does
    // it after every interrupt that arrives in user mode.
    if dev >= USER {
        if issig() != 0 {
            spl0();
            psig(frame);
        }
        setpri(up_procp());
    }

    // On the way back to user mode, give the processor to a more deserving
    // process if there is one. This is the only place a process loses the
    // processor without asking.
    //
    // V6: sys/conf/m40.s:call, between the handler returning and "rtt":
    //   bis $340,PS ; tstb _runrun ; beq 2f ; bic $340,PS ; jsr pc,_swtch
    if dev >= USER {
        loop {
            spl7();
            if runrun.load(Relaxed) == 0 {
                break;
            }
            spl0();
            swtch();
        }
    }
}

/// The index in proc[] of the running process.
fn up_procp() -> usize {
    u().u_procp.load(Relaxed)
}

/// nonexistent system call-- set fatal error code.
///
/// V6: sys/ken/trap.c:nosys.
pub fn nosys(_frame: &mut Frame) {
    u().u_error.store(100, Relaxed);
}
