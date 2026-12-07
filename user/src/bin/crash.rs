//! crash: a program that does something it is not allowed to, to show that
//! the kernel ends the program and nothing else. Not from V6.

#![no_std]
#![no_main]

use user::Args;

#[unsafe(no_mangle)]
fn main(_args: Args) -> usize {
    // Write to kernel memory.
    // SAFETY: none. That is the point.
    unsafe { (0xffff_ff80_0008_0000 as *mut u8).write_volatile(0) };
    0
}
