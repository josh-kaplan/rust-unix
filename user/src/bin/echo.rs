//! echo: print the arguments.
//!
//! V6: source/s1/echo.c.

#![no_std]
#![no_main]

use user::{Args, print};

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    // The first argument is the program's own name.
    for (i, arg) in args.skip(1).enumerate() {
        if i > 0 {
            print(b" ");
        }
        print(arg);
    }
    print(b"\n");
    0
}
