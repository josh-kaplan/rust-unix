//! man: print the manual page for a program. "man ls" says what ls does
//! and how to use it, and "man man" prints this.
//!
//! The pages are files, one for each program, in the directory
//! /usr/man/man1: the page for ls is /usr/man/man1/ls.1. So
//! "ls /usr/man/man1" lists what there is to read about, and man does no
//! more than "cat /usr/man/man1/ls.1" would.
//!
//! Nobody wrote the pages as pages. Each is the comment at the top of the
//! program's source file (user/src/bin/ls.rs, the lines that start with
//! "//!"), copied out when the disk is built (Makefile). So a page cannot
//! say one thing while the comment says another, and a page goes on
//! to say how the program works and where it came from, which a manual
//! usually leaves out.
//!
//! V6: man is a shell command file, so it is not among the programs in
//! source/. V6 keeps its pages in /usr/man/man1 to /usr/man/man8, a
//! directory for each section of the manual: 1 is the commands, 2 the
//! system calls. The pages are input for nroff, the text formatter, and man
//! runs nroff on the one asked for. Ours are kept the way they are printed,
//! so there is nothing to run, and there is only section 1 so far.

#![no_std]
#![no_main]

use user::{Args, close, eprint, error, open, read, write};

/// The file a program's page is in: "/usr/man/man1/" then the name then
/// ".1". Returns the buffer and the length used, or None if the name is too
/// long to be a program's.
fn page(name: &[u8]) -> Option<([u8; 64], usize)> {
    let mut path = [0u8; 64];
    let mut n = 0;
    for part in [b"/usr/man/man1/", name, b".1"] {
        path.get_mut(n..n + part.len())?.copy_from_slice(part);
        n += part.len();
    }
    Some((path, n))
}

/// Print the page for one program. False if there is none, or it cannot be
/// read.
fn man(name: &[u8]) -> bool {
    // Error 2 is "no such file" (V6: sys/user.h:ENOENT). A name too long
    // to be a program's has no page either.
    let opened = match page(name) {
        Some((path, n)) => open(&path[..n], 0),
        None => Err(2),
    };
    let fd = match opened {
        Ok(fd) => fd,
        Err(2) => {
            eprint(b"man: no page for ");
            eprint(name);
            eprint(b"\n");
            return false;
        }
        Err(e) => {
            error(b"man", name, e);
            return false;
        }
    };
    // Copy the file to the standard output, as cat does.
    let mut buf = [0u8; 512];
    let mut ok = true;
    loop {
        match read(fd, &mut buf) {
            Ok(0) => break, // end of file
            Ok(n) => {
                if write(1, &buf[..n]).is_err() {
                    ok = false;
                    break;
                }
            }
            Err(e) => {
                error(b"man", name, e);
                ok = false;
                break;
            }
        }
    }
    let _ = close(fd);
    ok
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut names = args.skip(1).peekable();
    if names.peek().is_none() {
        eprint(b"usage: man name\n");
        return 1;
    }
    let mut ok = true;
    for name in names {
        ok &= man(name);
    }
    if ok { 0 } else { 1 }
}
