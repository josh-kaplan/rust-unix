//! wc: count the lines, words and bytes in files, or with no arguments in
//! the standard input.
//!
//! V6: source/s2/wc.c, which counts lines and words.

#![no_std]
#![no_main]

use user::{Args, close, error, open, print, printn, read};

/// Count what can be read from fd, and print the three numbers and name.
fn count(fd: usize, name: &[u8]) -> bool {
    let mut buf = [0u8; 512];
    let (mut lines, mut words, mut bytes) = (0, 0, 0);
    // Is the byte before this one part of a word?
    let mut inword = false;
    loop {
        match read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                bytes += n;
                for &c in &buf[..n] {
                    if c == b'\n' {
                        lines += 1;
                    }
                    // A word is a run of anything but spaces.
                    let space = c.is_ascii_whitespace();
                    if !space && !inword {
                        words += 1;
                    }
                    inword = !space;
                }
            }
            Err(e) => {
                error(b"wc", name, e);
                return false;
            }
        }
    }
    for n in [lines, words, bytes] {
        printn(n);
        print(b" ");
    }
    print(name);
    print(b"\n");
    true
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut ok = true;
    let mut files = args.skip(1).peekable();
    if files.peek().is_none() {
        return if count(0, b"") { 0 } else { 1 };
    }
    for name in files {
        match open(name, 0) {
            Ok(fd) => {
                ok &= count(fd, name);
                let _ = close(fd);
            }
            Err(e) => {
                error(b"wc", name, e);
                ok = false;
            }
        }
    }
    if ok { 0 } else { 1 }
}
