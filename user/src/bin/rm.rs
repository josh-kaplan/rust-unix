//! rm: remove files.
//!
//! V6: source/s2/rm.c. Like V6's, it refuses to remove a directory: the
//! kernel lets the super-user unlink one, and whatever was in it is then
//! lost. That is rmdir's job.

#![no_std]
#![no_main]

use user::{Args, eprint, error, stat, unlink};

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut ok = true;
    for name in args.skip(1) {
        if stat(name).is_ok_and(|st| st.is_dir()) {
            eprint(b"rm: ");
            eprint(name);
            eprint(b": is a directory\n");
            ok = false;
        } else if let Err(e) = unlink(name) {
            error(b"rm", name, e);
            ok = false;
        }
    }
    if ok { 0 } else { 1 }
}
