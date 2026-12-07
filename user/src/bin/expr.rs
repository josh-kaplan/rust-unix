//! expr: do a sum and print the answer. "expr 2 + 3" prints 5. The
//! operators are + - * / and %, the remainder. Each number and the
//! operator must be an argument of its own.
//!
//! This is how a shell script counts, since the shell itself knows
//! nothing of numbers:  i=`expr $i + 1`
//!
//! No V6 original: this is the Seventh Edition's, much reduced. Left out:
//! more than one operator, comparisons, brackets, and matching strings.
//! The exit status is 0, or 2 if the sum makes no sense. (V7's is 1 when
//! the answer is 0.)

#![no_std]
#![no_main]

use user::{Args, eprint, print};

/// The number a string of digits stands for, with a - in front for a
/// negative one.
fn number(s: &[u8]) -> Option<i64> {
    let (digits, sign) = match s.strip_prefix(b"-") {
        Some(rest) => (rest, -1),
        None => (s, 1),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = digits.iter().fold(0i64, |n, &c| {
        n.saturating_mul(10).saturating_add((c - b'0') as i64)
    });
    Some(sign * n)
}

/// The answer. None if it is not a sum, or it divides by 0, or the answer
/// is too big for 64 bits.
fn sum(mut args: Args) -> Option<i64> {
    let a = number(args.next()?)?;
    let op = args.next()?;
    let b = number(args.next()?)?;
    if args.next().is_some() {
        return None;
    }
    match op {
        b"+" => a.checked_add(b),
        b"-" => a.checked_sub(b),
        b"*" => a.checked_mul(b),
        b"/" => a.checked_div(b),
        b"%" => a.checked_rem(b),
        _ => None,
    }
}

#[unsafe(no_mangle)]
fn main(mut args: Args) -> usize {
    args.next();
    let Some(n) = sum(args) else {
        eprint(b"expr: cannot make sense of that\n");
        return 2;
    };
    // The digits, last first.
    let mut digits = [0u8; 21];
    let mut i = digits.len();
    let mut rest = n.unsigned_abs();
    loop {
        i -= 1;
        digits[i] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if n < 0 {
        i -= 1;
        digits[i] = b'-';
    }
    print(&digits[i..]);
    print(b"\n");
    0
}
