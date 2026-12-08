//! NAME
//!     cat
//!
//! SYNOPSIS
//!     cat [file ...]
//!
//! DESCRIPTION
//!     copy files, or with no arguments the standard input, to the
//!     standard output.
//!
//! EXAMPLES
//!     cat file1 file2
//!     cat > output
//!
//! SEE ALSO
//!     ls(1), echo(1), man(1)
//!
//! HISTORY
//!
//!     V6: source/s1/cat.s
//!
//! BUGS
//!     Plenty, I'm sure.

#![no_std]
#![no_main]

use user::{Args, close, error, open, read, write};

/// Copy everything that can be read from fd to the standard output.
fn copy(fd: usize, name: &[u8]) -> bool {
    let mut buf = [0u8; 512];
    loop {
        match read(fd, &mut buf) {
            Ok(0) => return true, // end of file
            Ok(n) => {
                if let Err(e) = write(1, &buf[..n]) {
                    error(b"cat", b"write", e);
                    return false;
                }
            }
            Err(e) => {
                error(b"cat", name, e);
                return false;
            }
        }
    }
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut ok = true;
    let mut files = args.skip(1).peekable();
    if files.peek().is_none() {
        // File descriptor 0 is whatever the shell left there: normally the
        // terminal, where control-D on an empty line is the end of file.
        return if copy(0, b"input") { 0 } else { 1 };
    }
    for name in files {
        match open(name, 0) {
            Ok(fd) => {
                ok &= copy(fd, name);
                let _ = close(fd);
            }
            Err(e) => {
                error(b"cat", name, e);
                ok = false;
            }
        }
    }
    if ok { 0 } else { 1 }
}
