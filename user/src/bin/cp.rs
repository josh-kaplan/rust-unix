//! cp: copy one file to another.
//!
//! V6: source/s1/cp.c. The copy gets the permissions of the original, so a
//! copy of a program can be run.

#![no_std]
#![no_main]

use user::{Args, creat, eprint, error, fstat, open, read, write};

#[unsafe(no_mangle)]
fn main(mut args: Args) -> usize {
    let (Some(_), Some(from), Some(to), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        eprint(b"usage: cp from to\n");
        return 1;
    };
    let old = match open(from, 0) {
        Ok(fd) => fd,
        Err(e) => {
            error(b"cp", from, e);
            return 1;
        }
    };
    let mode = fstat(old).map_or(0o666, |st| st.mode as usize & 0o777);
    let new = match creat(to, mode) {
        Ok(fd) => fd,
        Err(e) => {
            error(b"cp", to, e);
            return 1;
        }
    };
    let mut buf = [0u8; 512];
    loop {
        match read(old, &mut buf) {
            Ok(0) => return 0,
            Ok(n) => {
                if let Err(e) = write(new, &buf[..n]) {
                    error(b"cp", to, e);
                    return 1;
                }
            }
            Err(e) => {
                error(b"cp", from, e);
                return 1;
            }
        }
    }
    // The files are closed when the program exits.
}
