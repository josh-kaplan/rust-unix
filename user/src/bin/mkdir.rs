//! mkdir: make directories.
//!
//! V6: source/s2/mkdir.s. The kernel has no "make a directory" call. A new
//! directory is put together from three things it does have:
//!
//!   mknod(name, directory)    an empty directory called name
//!   link(name, "name/.")      its entry for itself
//!   link(parent, "name/..")   its entry for the directory it is in
//!
//! which is why a new directory has two links (its name, and its own ".")
//! and why making one adds a link to its parent (the new "..").
//!
//! mknod, and link to a directory, are for the super-user only, so V6
//! installs mkdir set-user-id root, and mkdir checks for itself that the
//! user may write in the parent. Everyone is the super-user here so far.
//!
//! If the second or third step fails, a broken directory is left behind.
//! Later systems made mkdir a system call so that it happens all at once.

#![no_std]
#![no_main]

use user::{Args, IFDIR, error, join, link, mknod, split};

fn mkdir(name: &[u8]) -> Result<usize, usize> {
    let (parent, _) = split(name);
    // V6 makes directories that anyone may write in (0777).
    mknod(name, IFDIR as usize | 0o755, 0)?;
    let (dot, n) = join(name, b".").ok_or(2usize)?;
    link(name, &dot[..n])?;
    let (dotdot, n) = join(name, b"..").ok_or(2usize)?;
    link(parent, &dotdot[..n])
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut ok = true;
    for name in args.skip(1) {
        if let Err(e) = mkdir(name) {
            error(b"mkdir", name, e);
            ok = false;
        }
    }
    if ok { 0 } else { 1 }
}
