//! test: say whether something is true, by the exit status: 0 if it is, 1
//! if it is not, 2 if the question makes no sense. For "if" and "while" in
//! the shell, which ask no more of a command than whether it succeeded.
//!
//!   test a = b      the two strings are the same         also  !=
//!   test 3 -lt 5    the first number is the smaller      also  -le -eq
//!                                                        -ne -ge -gt
//!   test -f name    name is an ordinary file
//!   test -d name    name is a directory
//!   test -e name    name exists
//!   test -n string  the string is not empty
//!   test -z string  the string is empty
//!   test string     the same as -n
//!   test ! ...      the opposite of any of these
//!
//! No V6 original: this is the Seventh Edition's, which came with the
//! Bourne shell. (V6 has the tests built into its "if" program,
//! source/s1/if.c.) Left out: -r, -w, -s, -a, -o and brackets.

#![no_std]
#![no_main]

use user::{Args, IFMT, eprint, stat};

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

/// Is it true? None if it is not a question.
fn truth(args: &[&[u8]]) -> Option<bool> {
    match args {
        [b"!", rest @ ..] => truth(rest).map(|t| !t),
        [s] => Some(!s.is_empty()),
        [b"-n", s] => Some(!s.is_empty()),
        [b"-z", s] => Some(s.is_empty()),
        [b"-e", name] => Some(stat(name).is_ok()),
        [b"-d", name] => Some(stat(name).is_ok_and(|s| s.is_dir())),
        [b"-f", name] => Some(stat(name).is_ok_and(|s| s.mode & IFMT == 0)),
        [a, b"=", b] => Some(a == b),
        [a, b"!=", b] => Some(a != b),
        [a, op, b] => {
            let (a, b) = (number(a)?, number(b)?);
            match *op {
                b"-eq" => Some(a == b),
                b"-ne" => Some(a != b),
                b"-lt" => Some(a < b),
                b"-le" => Some(a <= b),
                b"-gt" => Some(a > b),
                b"-ge" => Some(a >= b),
                _ => None,
            }
        }
        _ => None,
    }
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut list: [&[u8]; 8] = [&[]; 8];
    let mut n = 0;
    for arg in args.skip(1) {
        if n == list.len() {
            n = 0;
            break;
        }
        list[n] = arg;
        n += 1;
    }
    match truth(&list[..n]) {
        Some(true) => 0,
        Some(false) => 1,
        None => {
            eprint(b"test: cannot make sense of that\n");
            2
        }
    }
}
