//! Tests of prf.rs: the kernel's own printf, and panic.
//!
//! What the kernel prints goes to the stand-in for the UART, and
//! `console()` (tests/mod.rs) reads it back. V6's putchar follows every new
//! line with a carriage return, so a line the kernel prints ends "\n\r".

use super::*;
use crate::prf::{Arg, panic, prdev, printf, printn, putchar};

/// What printf prints for this format and these arguments.
fn printed(fmt: &str, x: &[Arg]) -> String {
    printf(fmt, x);
    console()
}

#[test]
fn text_with_no_percent_sign_is_printed_as_it_is() {
    let _k = kernel();
    assert_eq!(printed("mem = lots", &[]), "mem = lots");
    assert_eq!(printed("", &[]), "");
}

#[test]
fn a_new_line_is_followed_by_a_carriage_return() {
    let _k = kernel();
    // V6: sys/ken/prf.c:putchar, "if(c == '\n') putchar('\r');".
    assert_eq!(printed("one\ntwo\n", &[]), "one\n\rtwo\n\r");
}

#[test]
fn percent_s_prints_a_string() {
    let _k = kernel();
    assert_eq!(
        printed("%s on %s\n", &[Arg::Str("no space"), Arg::Str("dev")]),
        "no space on dev\n\r"
    );
    assert_eq!(printed("[%s]", &[Arg::Str("")]), "[]");
}

#[test]
fn percent_d_and_percent_l_print_a_number_in_decimal() {
    let _k = kernel();
    // "%l (==%d)", says V6: both are a 16-bit word there.
    assert_eq!(printed("%d", &[Arg::Int(1975)]), "1975");
    assert_eq!(printed("%l", &[Arg::Int(1975)]), "1975");
    assert_eq!(printed("%d/%l", &[Arg::Int(0), Arg::Int(10)]), "0/10");
}

#[test]
fn percent_o_prints_a_number_in_octal() {
    let _k = kernel();
    assert_eq!(printed("%o", &[Arg::Int(0o177546)]), "177546");
    assert_eq!(printed("%o", &[Arg::Int(8)]), "10");
    assert_eq!(printed("%o", &[Arg::Int(0)]), "0");
}

#[test]
fn a_negative_number_is_printed_as_the_unsigned_number_with_the_same_bits() {
    let _k = kernel();
    // printn has no sign: V6's divides with ldiv, which takes its
    // argument as unsigned, so -1 comes out as 65535 there. Our word is 64
    // bits.
    assert_eq!(
        printed("%d", &[Arg::Int(-1isize as usize)]),
        "18446744073709551615"
    );
    assert_eq!(
        printed("%o", &[Arg::Int(-1isize as usize)]),
        "1777777777777777777777"
    );
}

#[test]
fn a_percent_sign_cannot_be_printed_and_uses_up_an_argument() {
    let _k = kernel();
    // V6's printf knows no "%%". After a % it takes the next character as
    // a format whatever it is, prints nothing for one it does not know,
    // and moves on to the next argument all the same ("adx++").
    assert_eq!(
        printed("50%% of %d", &[Arg::Int(1), Arg::Int(2)]),
        "50 of 2"
    );
    assert_eq!(printed("%x%d", &[Arg::Int(1), Arg::Int(2)]), "2");
}

#[test]
fn a_format_that_ends_in_a_percent_sign_ends_there() {
    let _k = kernel();
    assert_eq!(printed("100%", &[]), "100");
}

#[test]
fn an_argument_that_is_missing_or_of_the_wrong_kind_prints_nothing() {
    let _k = kernel();
    // V6 would print whatever word was next on the stack, or follow a
    // number as if it were a pointer. An Arg says what it is (prf.rs:Arg),
    // so ours can decline.
    assert_eq!(printed("a %d b %s c", &[]), "a  b  c");
    assert_eq!(printed("[%d]", &[Arg::Str("seven")]), "[]");
    assert_eq!(printed("[%s]", &[Arg::Int(7)]), "[]");
    // Arguments there is no format for are ignored.
    assert_eq!(printed("%d", &[Arg::Int(1), Arg::Int(2)]), "1");
}

#[test]
fn printn_prints_in_any_base_up_to_ten() {
    let _k = kernel();
    printn(5, 2);
    assert_eq!(console(), "101");
    printn(usize::MAX, 10);
    assert_eq!(console(), usize::MAX.to_string());
}

#[test]
fn putchar_does_not_send_a_nul() {
    let _k = kernel();
    // V6 sends a NUL after every character, to give a slow terminal time
    // to print it, and that putchar(0) is where the recursion ends: "if(c
    // == 0) return" comes before the character is sent.
    putchar(0);
    assert_eq!(uart::output(), b"");
    putchar(b'x');
    assert_eq!(uart::output(), b"x");
}

#[test]
fn prdev_names_the_device_by_its_major_and_minor_numbers() {
    let _k = kernel();
    prdev("bad block", 3 << 8 | 7);
    assert_eq!(console(), "bad block on dev 3/7\n\r");
}

#[test]
fn panic_prints_its_message_and_never_returns() {
    let _k = kernel();
    // panic's type says it does not return: on the Pi it ends in a loop
    // of idle. Here that is reported as the kernel having panicked.
    let end = run::<()>(|| {
        printf("before\n", &[]);
        panic("no fs")
    });
    assert_eq!(end, Outcome::Panicked("no fs".to_string()));
    assert_eq!(console(), "before\n\rpanic: no fs\n\r");
}

#[test]
fn panic_leaves_its_message_in_panicstr() {
    let _k = kernel();
    // "In case console is off, panicstr contains argument to last call to
    // panic." `run` clears it, so this catches the panic itself: the
    // stand-in for idle, which panic ends in, unwinds when it finds
    // panicstr set (host/machine.rs:idle).
    static MSG: &str = "iinit";
    CATCHING.fetch_add(1, Relaxed);
    let end = catch_unwind(|| -> () { panic(MSG) });
    CATCHING.fetch_sub(1, Relaxed);
    assert!(end.is_err());
    assert_eq!(panicstr.load(Relaxed) as *const u8, MSG.as_ptr());
    panicstr.store(core::ptr::null_mut(), Relaxed);
    spl0();
    assert_eq!(console(), "panic: iinit\n\r");
}
