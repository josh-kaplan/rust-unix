//! Tests of the tests' own machinery: the stand-ins for the hardware
//! (src/host) and the helpers in tests/mod.rs. If one of these fails,
//! no other test can be trusted.

use core::sync::atomic::AtomicU8;
use core::sync::atomic::Ordering::Relaxed;

use super::*;
use crate::clock::{lbolt, time};
use crate::machine::{loaded, masked};
use crate::mmu::fubyte;
use crate::param::{PRIBIO, PSLEP};
use crate::prf::{Arg, panic, printf};
use crate::proc::{SRUN, SSLEEP};
use crate::slp::{chan, sleep, wakeup};
use crate::tty::tp;
use crate::user::EBADF;

/// Something to sleep on that nothing else in the kernel wakes.
static NOTHING: AtomicU8 = AtomicU8::new(0);

#[test]
fn run_reports_a_return() {
    let _k = kernel();
    assert_eq!(run(|| 6 * 7), Outcome::Returned(42));
}

#[test]
fn run_reports_a_switch_and_the_test_carries_on_as_the_other_process() {
    let _k = kernel();
    assert_eq!(me(), 1);
    assert_eq!(run(|| retu(0)), Outcome::Switched(0));
    assert_eq!(me(), 0);
    // Process 0 has no user memory, and the MMU has been told so.
    assert_eq!(loaded(), 0);
    resume(1);
    assert_eq!(me(), 1);
    assert_eq!(loaded(), u().u_pgtbl.load(Relaxed));
    // Switching to the process that is running is not a switch.
    assert_eq!(run(|| retu(1)), Outcome::Returned(()));
}

#[test]
fn run_reports_a_sleep_that_nothing_would_end() {
    let _k = kernel();
    // Process 0 is asleep for good and there is no other process, so if
    // this one sleeps the kernel has nothing to run.
    let end = run(|| sleep(chan(&NOTHING), PRIBIO));
    assert_eq!(end, Outcome::WaitsForEver);
    assert!(!masked(), "run turns interrupts back on");
    let p = &proc[1];
    assert_eq!(p.p_stat.load(Relaxed), SSLEEP);
    assert_eq!(p.p_wchan.load(Relaxed), chan(&NOTHING));
    // The sleep itself cannot be gone back into. The process can be made
    // runnable again, by the kernel's own wakeup.
    wakeup(chan(&NOTHING));
    assert_eq!(p.p_stat.load(Relaxed), SRUN);
}

#[test]
fn run_reports_a_kernel_panic_with_its_message() {
    let _k = kernel();
    assert_eq!(
        run::<()>(|| panic("testing")),
        Outcome::Panicked("testing".to_string())
    );
    // V6's putchar sends a carriage return after each new line.
    assert_eq!(console(), "panic: testing\n\r");
    assert!(panicstr.load(Relaxed).is_null(), "run clears panicstr");
}

#[test]
fn run_reports_a_rust_panic_as_a_kernel_panic() {
    let _k = kernel();
    let end = run(|| proc[std::hint::black_box(usize::MAX)].p_pid.load(Relaxed));
    let Outcome::Panicked(msg) = end else {
        panic!("{end:?}");
    };
    assert!(msg.contains("index out of bounds"), "{msg}");
}

#[test]
fn the_console_stand_in_keeps_what_is_printed() {
    let _k = kernel();
    printf("%s has %d legs\n", &[Arg::Str("a spider"), Arg::Int(8)]);
    assert_eq!(console(), "a spider has 8 legs\n\r");
    assert_eq!(console(), "", "console() takes what it returns");
}

#[test]
fn keys_arranged_for_later_arrive_when_the_kernel_has_nothing_to_do() {
    let _k = kernel();
    // The terminal code wakes whoever sleeps on its queue when a whole
    // line has been typed.
    uart::later(b"ok\n");
    let end = run(|| sleep(tp(), PSLEP));
    assert_eq!(end, Outcome::Returned(false));
    assert_eq!(console(), "ok\n\r", "the terminal echoes what is typed");
    // Control-C makes the terminal throw the line away.
    keys(b"\x03");
}

#[test]
fn clock_ticks_arranged_for_later_arrive_when_the_kernel_has_nothing_to_do() {
    let _k = kernel();
    // Sleepers on lbolt are woken when the seconds reach a multiple of
    // four (clock.rs), which is at most 240 ticks away.
    let t = time.load(Relaxed);
    crate::timer::later(1000);
    let end = run(|| sleep(chan(&lbolt), PSLEP));
    assert_eq!(end, Outcome::Returned(false));
    let passed = time.load(Relaxed) - t;
    assert!((1..=4).contains(&passed), "{passed} seconds passed");
    assert_eq!(time.load(Relaxed) % 4, 0);
    assert!(
        !crate::timer::pending(),
        "clock restarts the timer, which is what stops it interrupting"
    );
}

#[test]
fn a_system_call_goes_through_trap() {
    let _k = kernel();
    // The test is process 1, whose process id is 1.
    assert_eq!(sys(GETPID, [0; 4]), Ok(1));
    // An error comes back as trap leaves it for the user program: the
    // carry flag, and the number in x0.
    let end = syscall(CLOSE, [9, 0, 0, 0]);
    let Outcome::Returned(r) = end else {
        panic!("{end:?}");
    };
    assert_eq!(r.error, Some(EBADF));
    assert_eq!(r.x0, EBADF as usize);
    assert_eq!((r.pc, r.sp), (PC, USTACK), "nothing else has changed");
    assert_eq!(sys(CLOSE, [9, 0, 0, 0]), Err(EBADF));
}

#[test]
fn the_test_process_has_user_memory_the_kernel_can_read() {
    let _k = kernel();
    let a = ustr("hello");
    assert_eq!(peek(a, 6), b"hello\0");
    assert_eq!(fubyte(a), b'h' as i32);
    assert_eq!(fubyte(a + 5), 0);
    let b = ubuf(100);
    assert_eq!(b, a + 6, "memory is handed out upwards");
    assert_eq!(peek(b, 100), [0; 100]);
}

#[test]
fn a_test_that_leaves_something_behind_is_caught() {
    let k = kernel();
    let before = census();
    assert_eq!(before, k.before);
    let a = malloc(&coremap, 1);
    assert_ne!(census(), before, "a page is missing");
    mfree(&coremap, 1, a);
    assert_eq!(census(), before);
}
