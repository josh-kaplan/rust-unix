//! ls: list files, and for a directory the files in it. With no arguments,
//! the current directory. "ls -l" shows more than the names.
//!
//! V6: source/s1/ls.c. A V6 directory is a file of 16-byte entries, and a
//! program reads it with read like any other file: two bytes of inode
//! number, zero for an unused entry, then 14 bytes of name, ended by a zero
//! byte if shorter. Everything else ls -l shows comes from stat, which is
//! to say from the file's inode: a directory holds names and nothing else.

#![no_std]
#![no_main]

use user::{
    Args, IFBLK, IFCHR, IFDIR, IFMT, Stat, close, error, join, open, print, printn, read, stat,
};

/// Print n in a column `width` wide.
fn column(n: usize, width: usize) {
    let mut digits = 1;
    let mut m = n;
    while m >= 10 {
        m /= 10;
        digits += 1;
    }
    for _ in digits..width {
        print(b" ");
    }
    printn(n);
}

/// One line of ls -l: type and permissions, links, owner, size, name.
fn long(st: &Stat, name: &[u8]) {
    let mut mode = *b"----------";
    mode[0] = match st.mode & IFMT {
        IFDIR => b'd',
        IFCHR => b'c',
        IFBLK => b'b',
        _ => b'-',
    };
    // Nine bits: read, write, execute for the owner, the group, the rest.
    for (i, c) in b"rwxrwxrwx".iter().enumerate() {
        if st.mode & (0o400 >> i) != 0 {
            mode[1 + i] = *c;
        }
    }
    print(&mode);
    column(st.nlink as usize, 3);
    column(st.uid as usize, 4);
    if matches!(st.mode & IFMT, IFCHR | IFBLK) {
        // A device has no size. Show which device it is: major, minor.
        column((st.addr[0] >> 8) as usize, 4);
        print(b",");
        column((st.addr[0] & 0o377) as usize, 3);
    } else {
        column(st.size, 8);
    }
    print(b" ");
    print(name);
    print(b"\n");
}

/// List one file, or the contents of one directory.
fn list(name: &[u8], l: bool) -> bool {
    let st = match stat(name) {
        Ok(st) => st,
        Err(e) => {
            error(b"ls", name, e);
            return false;
        }
    };
    if !st.is_dir() {
        if l {
            long(&st, name);
        } else {
            print(name);
            print(b"\n");
        }
        return true;
    }
    let fd = match open(name, 0) {
        Ok(fd) => fd,
        Err(e) => {
            error(b"ls", name, e);
            return false;
        }
    };
    let mut entry = [0u8; 16];
    while let Ok(16) = read(fd, &mut entry) {
        if entry[0] == 0 && entry[1] == 0 {
            continue;
        }
        let file = &entry[2..];
        let file = &file[..file.iter().position(|&c| c == 0).unwrap_or(file.len())];
        if !l {
            print(file);
            print(b"\n");
            continue;
        }
        // stat wants the whole path: directory/file.
        let Some((path, n)) = join(name, file) else {
            continue;
        };
        match stat(&path[..n]) {
            Ok(st) => long(&st, file),
            Err(e) => error(b"ls", &path[..n], e),
        }
    }
    let _ = close(fd);
    true
}

#[unsafe(no_mangle)]
fn main(args: Args) -> usize {
    let mut ok = true;
    let mut l = false;
    let mut listed = false;
    for arg in args.skip(1) {
        if arg == b"-l" {
            l = true;
        } else {
            ok &= list(arg, l);
            listed = true;
        }
    }
    if !listed {
        ok = list(b".", l);
    }
    if ok { 0 } else { 1 }
}
