//! rmdir: remove directories, which must be empty.
//!
//! V6: source/s2/rmdir.s. mkdir in reverse: remove the directory's ".."
//! (one link fewer to the parent), its ".", and its name. Its link count is
//! then zero and the kernel frees it.
//!
//! The kernel does not check that the directory is empty: unlink on a
//! directory is allowed to the super-user, and whatever is still in it is
//! lost. The check is here.

#![no_std]
#![no_main]

use user::{Args, close, eprint, error, join, open, read, split, stat, unlink};

fn complain(name: &[u8], what: &[u8]) -> bool {
    eprint(b"rmdir: ");
    eprint(name);
    eprint(what);
    false
}

fn rmdir(name: &[u8]) -> bool {
    let (_, last) = split(name);
    if last == b"." || last == b".." || last.is_empty() {
        return complain(name, b": cannot remove\n");
    }
    match stat(name) {
        Ok(st) if st.is_dir() => {}
        Ok(_) => return complain(name, b": not a directory\n"),
        Err(e) => {
            error(b"rmdir", name, e);
            return false;
        }
    }
    // Empty means no entries in use except "." and "..".
    let Ok(fd) = open(name, 0) else {
        return complain(name, b": unreadable\n");
    };
    let mut entry = [0u8; 16];
    let mut empty = true;
    while let Ok(16) = read(fd, &mut entry) {
        let used = entry[0] != 0 || entry[1] != 0;
        let dots = entry[2..5] == *b".\0\0" || entry[2..5] == *b"..\0";
        if used && !dots {
            empty = false;
        }
    }
    let _ = close(fd);
    if !empty {
        return complain(name, b": not empty\n");
    }
    for part in [&b".."[..], b"."] {
        if let Some((path, n)) = join(name, part) {
            let _ = unlink(&path[..n]);
        }
    }
    if let Err(e) = unlink(name) {
        error(b"rmdir", name, e);
        return false;
    }
    true
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut ok = true;
    for name in args.skip(1) {
        ok &= rmdir(name);
    }
    if ok { 0 } else { 1 }
}
