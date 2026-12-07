//! pwd: print the name of the current directory.
//!
//! V6: source/s2/pwd.c, the same method. The kernel does not know the name:
//! a process's current directory is an inode (u_cdir), and an inode does
//! not know what it is called. So pwd works it out by walking up. The inode
//! number of "." is looked for among the entries of "..", which gives the
//! last part of the name; then pwd moves to ".." and does it again, until
//! it reaches the root, which is always inode 1.
//!
//! Changing directory as it goes does no harm: the current directory
//! belongs to this process, and it is about to exit.

#![no_std]
#![no_main]

use user::{Args, chdir, close, eprint, open, print, read, stat};

#[unsafe(no_mangle)]
fn main(_args: Args) -> usize {
    // The name is built from its end backwards, in the end of this buffer.
    let mut name = [0u8; 256];
    let mut start = name.len();
    while let Ok(dot) = stat(b".") {
        if dot.ino == 1 {
            // The root.
            if start == name.len() {
                print(b"/");
            }
            print(&name[start..]);
            print(b"\n");
            return 0;
        }
        let Ok(fd) = open(b"..", 0) else { break };
        let mut entry = [0u8; 16];
        let found = loop {
            match read(fd, &mut entry) {
                Ok(16) if u16::from_le_bytes([entry[0], entry[1]]) == dot.ino => break true,
                Ok(16) => {}
                _ => break false,
            }
        };
        let _ = close(fd);
        let part = &entry[2..];
        let part = &part[..part.iter().position(|&c| c == 0).unwrap_or(part.len())];
        if !found || start < part.len() + 1 || chdir(b"..").is_err() {
            break;
        }
        start -= part.len();
        name[start..start + part.len()].copy_from_slice(part);
        start -= 1;
        name[start] = b'/';
    }
    eprint(b"pwd: cannot find the way up\n");
    1
}
