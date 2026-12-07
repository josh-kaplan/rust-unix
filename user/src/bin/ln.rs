//! ln: give a file another name.
//!
//! V6: source/s1/ln.c. "ln file name" makes name a second name for file;
//! with no name, the last part of file is used, in the current directory.
//! The two names are equals: each is a directory entry holding the same
//! inode number.

#![no_std]
#![no_main]

use user::{Args, eprint, error, link, split, stat};

#[unsafe(no_mangle)]
fn main(mut args: Args) -> usize {
    let (Some(_), Some(file)) = (args.next(), args.next()) else {
        eprint(b"usage: ln file [name]\n");
        return 1;
    };
    let name = args.next().unwrap_or(split(file).1);
    // The kernel lets the super-user link to a directory, because mkdir
    // has to. A second name for a directory makes a loop in the tree.
    if stat(file).is_ok_and(|st| st.is_dir()) {
        eprint(b"ln: ");
        eprint(file);
        eprint(b": is a directory\n");
        return 1;
    }
    if let Err(e) = link(file, name) {
        error(b"ln", name, e);
        return 1;
    }
    0
}
