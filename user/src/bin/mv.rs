//! mv: rename a file, or move it into a directory.
//!
//! V6: source/s2/mv.c. There is no "rename" call. A file is moved by giving
//! it the new name and then removing the old one:
//!
//!   unlink(to)        if there is such a file already
//!   link(from, to)
//!   unlink(from)
//!
//! The file itself does not move: only directory entries change. For a
//! moment it has both names.
//!
//! A directory can be renamed this way, but not moved to a different
//! parent, because its ".." entry would still name the old one.

#![no_std]
#![no_main]

use user::{Args, eprint, error, join, link, split, stat, unlink};

#[unsafe(no_mangle)]
fn main(mut args: Args) -> usize {
    let (Some(_), Some(from), Some(to), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        eprint(b"usage: mv from to\n");
        return 1;
    };
    let old = match stat(from) {
        Ok(st) => st,
        Err(e) => {
            error(b"mv", from, e);
            return 1;
        }
    };
    // "mv file dir" means dir/file.
    let buf;
    let mut to = to;
    let target = stat(to);
    if target.as_ref().is_ok_and(|st| st.is_dir()) && !old.is_dir() {
        let Some((path, n)) = join(to, split(from).1) else {
            eprint(b"mv: name too long\n");
            return 1;
        };
        buf = path;
        to = &buf[..n];
    }
    if old.is_dir() {
        if split(from).0 != split(to).0 {
            eprint(b"mv: a directory can only be renamed where it is\n");
            return 1;
        }
        if target.is_ok() {
            eprint(b"mv: ");
            eprint(to);
            eprint(b": exists\n");
            return 1;
        }
    } else if let Ok(st) = stat(to) {
        if st.dev == old.dev && st.ino == old.ino {
            return 0; // the same file already
        }
        if st.is_dir() {
            eprint(b"mv: ");
            eprint(to);
            eprint(b": is a directory\n");
            return 1;
        }
        if let Err(e) = unlink(to) {
            error(b"mv", to, e);
            return 1;
        }
    }
    if let Err(e) = link(from, to) {
        error(b"mv", to, e);
        return 1;
    }
    if let Err(e) = unlink(from) {
        error(b"mv", from, e);
        return 1;
    }
    0
}
