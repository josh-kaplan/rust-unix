//! sync: write everything the kernel is holding in memory to the disk.
//!
//! V6: source/s2/sync.c.

#![no_std]
#![no_main]

use user::{Args, sync};

#[unsafe(no_mangle)]
fn main(_args: Args) -> usize {
    sync();
    0
}
