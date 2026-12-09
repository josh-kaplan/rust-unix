//! Tests of fio.rs: permissions, file descriptors, and the table of open
//! files.

use super::*;
use crate::file::{FREAD, FWRITE};
use crate::fio::{access, closef, falloc, getf, suser, ufalloc};
use crate::iget::iput;
use crate::inode::{IEXEC, IFBLK, IFCHR, IREAD, ITEXT, IWRITE};
use crate::param::{NFILE, NOFILE};
use crate::user::{EACCES, EBADF, EMFILE, ENFILE, ENXIO, EPERM, EROFS, ETXTBSY};

/// An inode, in core only, owned by user 5 of group 3, with these
/// permission bits. Given up with iput.
fn owned(mode: u16) -> usize {
    let ip = nameless(mode);
    inode[ip].i_uid.store(5, Relaxed);
    inode[ip].i_gid.store(3, Relaxed);
    ip
}

/// What `access` allows this user of the inode: a string of r, w and x.
fn allowed(ip: usize, uid: u8, gid: u8) -> String {
    as_user(uid, gid, || {
        [(IREAD, 'r'), (IWRITE, 'w'), (IEXEC, 'x')]
            .into_iter()
            .filter(|&(m, _)| {
                let refused = access(ip, m);
                // access says no in two ways at once: its result and
                // EACCES in u_error.
                assert_eq!(error(), if refused { EACCES } else { 0 });
                !refused
            })
            .map(|(_, c)| c)
            .collect()
    })
}

/// Open a file by name, as the super-user. Returns the descriptor.
fn open(path: &str, mode: usize) -> Result<usize, u8> {
    sys(OPEN, [0, ustr(path), mode, 0])
}

/// Close a descriptor. (close leaves r0, where the descriptor is, alone.)
fn close(fd: usize) {
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
}

/// A frame for ufalloc and falloc to leave the new descriptor in, as they
/// leave it in r0 for the system call to return.
fn frame() -> Frame {
    Frame::user(0, 0)
}

#[test]
fn the_owner_of_a_file_is_judged_by_the_owner_bits_alone() {
    let _k = kernel();
    let ip = owned(0o750);
    assert_eq!(allowed(ip, 5, 3), "rwx");
    assert_eq!(allowed(ip, 5, 9), "rwx", "whatever group the owner is in");
    inode[ip].i_mode.store(IALLOC | 0o077, Relaxed);
    // V6 shifts the mode to the owner's, the group's or the others' three
    // bits, and looks at those only. An owner with no bits is refused
    // what the group and everyone else may do.
    assert_eq!(allowed(ip, 5, 3), "");
    iput(ip);
}

#[test]
fn a_member_of_the_files_group_is_judged_by_the_group_bits() {
    let _k = kernel();
    let ip = owned(0o750);
    assert_eq!(allowed(ip, 6, 3), "rx");
    inode[ip].i_mode.store(IALLOC | 0o727, Relaxed);
    assert_eq!(allowed(ip, 6, 3), "w");
    iput(ip);
}

#[test]
fn anyone_else_is_judged_by_the_other_bits() {
    let _k = kernel();
    let ip = owned(0o750);
    assert_eq!(allowed(ip, 6, 4), "");
    inode[ip].i_mode.store(IALLOC | 0o704, Relaxed);
    assert_eq!(allowed(ip, 6, 4), "r");
    inode[ip].i_mode.store(IALLOC | 0o003, Relaxed);
    assert_eq!(allowed(ip, 6, 4), "wx");
    iput(ip);
}

#[test]
fn the_super_user_may_read_and_write_anything_and_execute_what_anyone_may() {
    let _k = kernel();
    let ip = owned(0);
    // "The super user is granted all permissions except for EXEC where at
    // least one of the EXEC bits must be on."
    assert_eq!(allowed(ip, 0, 0), "rw");
    assert_eq!(allowed(ip, 0, 3), "rw", "the group does not matter");
    for mode in [0o100, 0o010, 0o001] {
        inode[ip].i_mode.store(IALLOC | mode, Relaxed);
        assert_eq!(allowed(ip, 0, 0), "rwx");
    }
    inode[ip].i_mode.store(IALLOC | 0o666, Relaxed);
    assert_eq!(allowed(ip, 0, 0), "rw");
    iput(ip);
}

#[test]
fn nobody_may_write_on_a_filesystem_mounted_read_only() {
    let _k = kernel();
    let ip = owned(0o777);
    let fp = &mount[0].m_filsys;
    fp.s_ronly.store(1, Relaxed);
    for (uid, gid) in [(0, 0), (5, 3)] {
        as_user(uid, gid, || {
            assert!(access(ip, IWRITE));
            assert_eq!(error(), EROFS);
            assert!(!access(ip, IREAD));
            assert!(!access(ip, IEXEC));
        });
    }
    fp.s_ronly.store(0, Relaxed);
    iput(ip);
}

#[test]
fn nobody_may_write_a_file_that_is_a_running_programs_text() {
    let _k = kernel();
    // "prototype text segments cannot be written". Nothing sets ITEXT
    // yet (text.c is not translated), so the test sets it.
    let ip = owned(0o777);
    inode[ip].i_flag.fetch_or(ITEXT, Relaxed);
    for (uid, gid) in [(0, 0), (5, 3)] {
        as_user(uid, gid, || {
            assert!(access(ip, IWRITE));
            assert_eq!(error(), ETXTBSY);
            assert!(!access(ip, IREAD));
            assert!(!access(ip, IEXEC));
        });
    }
    inode[ip].i_flag.fetch_and(!ITEXT, Relaxed);
    iput(ip);
}

#[test]
fn suser_is_true_for_user_0_and_eperm_for_anyone_else() {
    let _k = kernel();
    assert!(suser());
    assert_eq!(error(), 0);
    assert!(!as_user(1, 0, suser));
    assert_eq!(error(), EPERM);
    // The group is not asked about.
    assert!(as_user(0, 7, suser));
}

#[test]
fn getf_turns_a_descriptor_into_its_open_file() {
    let _k = kernel();
    let fd = open("/etc/motd", 0).unwrap();
    assert_eq!(fd, 0, "the lowest descriptor not in use");
    let fp = getf(fd).unwrap();
    assert_eq!(u().u_ofile[fd].load(Relaxed), fp);
    let f = &file[fp];
    assert_eq!(f.f_count.load(Relaxed), 1);
    assert_eq!(f.f_flag.load(Relaxed), FREAD);
    assert_eq!(f.f_offset.load(Relaxed), 0);
    assert_eq!(inode[f.f_inode.load(Relaxed)].i_size.load(Relaxed), 23);
    close(fd);
}

#[test]
fn getf_of_a_descriptor_that_is_not_open_is_ebadf() {
    let _k = kernel();
    // One that is closed, the first past the table, and a number that
    // would be far outside it.
    for fd in [0, NOFILE - 1, NOFILE, 1000, usize::MAX] {
        assert_eq!(getf(fd), None, "{fd}");
        assert_eq!(error(), EBADF);
    }
}

#[test]
fn ufalloc_gives_the_lowest_free_descriptor_until_there_are_15() {
    let _k = kernel();
    let mut f = frame();
    assert_eq!(ufalloc(&mut f), Some(0));
    assert_eq!(f.x[0], 0);
    // ufalloc only finds the number. falloc takes it, with an entry of
    // the file table.
    let held: Vec<usize> = (0..NOFILE).map(|_| falloc(&mut f).unwrap()).collect();
    assert_eq!(f.x[0] as usize, NOFILE - 1);
    assert_eq!(census().open, NOFILE);
    assert_eq!(ufalloc(&mut f), None);
    assert_eq!(error(), EMFILE);
    assert_eq!(falloc(&mut f), None);
    assert_eq!(error(), EMFILE);

    // A descriptor that is closed is the next one given.
    u().u_ofile[6].store(NULL, Relaxed);
    assert_eq!(ufalloc(&mut f), Some(6));
    // These files were never opened: there is no inode for closef to give
    // up. Let them go as open1 does when the open fails.
    for (fd, fp) in held.into_iter().enumerate() {
        u().u_ofile[fd].store(NULL, Relaxed);
        file[fp].f_count.store(0, Relaxed);
    }
}

#[test]
fn the_sixteenth_open_in_one_process_is_emfile_and_holds_nothing() {
    let _k = kernel();
    let fds: Vec<usize> = (0..NOFILE).map(|_| open("/etc/motd", 0).unwrap()).collect();
    assert_eq!(fds, (0..NOFILE).collect::<Vec<_>>());
    let during = census();
    assert_eq!(open("/etc/motd", 0), Err(EMFILE));
    assert_eq!(open("/etc/demo", 0), Err(EMFILE));
    // The failed opens gave back the inodes namei had found.
    assert_eq!(census(), during);
    for fd in fds {
        close(fd);
    }
}

#[test]
fn falloc_with_the_file_table_full_is_enfile_and_says_so_on_the_console() {
    let _k = kernel();
    // The table has 100 entries for all the processes together. One
    // process may hold 15, so the test takes each entry and then forgets
    // its descriptor, as if another process had the file.
    let mut f = frame();
    let room = NFILE - census().files;
    let held: Vec<usize> = (0..room)
        .map(|_| {
            let fp = falloc(&mut f).unwrap();
            assert_eq!(file[fp].f_count.load(Relaxed), 1);
            assert_eq!(file[fp].f_offset.load(Relaxed), 0);
            u().u_ofile[f.x[0] as usize].store(NULL, Relaxed);
            fp
        })
        .collect();
    assert_eq!(census().files, NFILE);
    console();
    assert_eq!(falloc(&mut f), None);
    assert_eq!(error(), ENFILE);
    assert_eq!(console(), "no file\n\r");
    assert_eq!(
        census().open,
        0,
        "and no descriptor is left pointing nowhere"
    );
    // The same through a system call.
    assert_eq!(open("/etc/motd", 0), Err(ENFILE));
    console();
    for fp in held {
        file[fp].f_count.store(0, Relaxed);
    }
}

#[test]
fn closef_gives_up_the_inode_when_the_last_descriptor_is_closed() {
    let _k = kernel();
    let fd = open("/etc/motd", 2).unwrap();
    let fp = getf(fd).unwrap();
    assert_eq!(file[fp].f_flag.load(Relaxed), FREAD | FWRITE);
    let ip = file[fp].f_inode.load(Relaxed);
    assert_eq!(inode[ip].i_count.load(Relaxed), 1);
    // dup makes a second descriptor for the same open file.
    let fd2 = sys(DUP, [fd, 0, 0, 0]).unwrap();
    assert_eq!(getf(fd2), Some(fp));
    assert_eq!(file[fp].f_count.load(Relaxed), 2);
    assert_eq!(
        inode[ip].i_count.load(Relaxed),
        1,
        "one open file, one reference"
    );

    // The first close only counts down.
    u().u_ofile[fd2].store(NULL, Relaxed);
    closef(fp);
    assert_eq!(file[fp].f_count.load(Relaxed), 1);
    assert_eq!(inode[ip].i_count.load(Relaxed), 1);
    // The last one gives the inode up, and the entry is free.
    u().u_ofile[fd].store(NULL, Relaxed);
    closef(fp);
    assert_eq!(file[fp].f_count.load(Relaxed), 0);
    assert_eq!(inode[ip].i_count.load(Relaxed), 0);
}

#[test]
fn a_file_opened_twice_has_two_entries_and_one_inode() {
    let _k = kernel();
    let (a, b) = (open("/etc/motd", 0).unwrap(), open("/etc/motd", 1).unwrap());
    let (fa, fb) = (getf(a).unwrap(), getf(b).unwrap());
    assert_ne!(fa, fb, "each open has its own offset");
    assert_eq!(file[fb].f_flag.load(Relaxed), FWRITE);
    let ip = file[fa].f_inode.load(Relaxed);
    assert_eq!(file[fb].f_inode.load(Relaxed), ip);
    assert_eq!(inode[ip].i_count.load(Relaxed), 2);
    close(a);
    assert_eq!(inode[ip].i_count.load(Relaxed), 1);
    close(b);
    assert_eq!(inode[ip].i_count.load(Relaxed), 0);
}

#[test]
fn a_file_removed_while_it_is_open_goes_at_the_last_close() {
    let _k = kernel();
    let before = census();
    let fd = sys(CREAT, [0, ustr("/tmp/open"), 0o644, 0]).unwrap();
    let ip = file[getf(fd).unwrap()].f_inode.load(Relaxed);
    assert_eq!(write_at(ip, 0, &[b'z'; 600]), 600);
    assert_eq!(sys(UNLINK, [0, ustr("/tmp/open"), 0, 0]), Ok(0));
    // The name has gone, and the link with it. The file has not: it is
    // open.
    assert_eq!(lookup("/tmp/open", 0), None);
    error();
    assert_eq!(inode[ip].i_nlink.load(Relaxed), 0);
    assert_eq!(census().blocks, before.blocks - 2);
    assert_eq!(read_at(ip, 598, 10), b"zz");
    // closef, closei, iput: the last reference to a file with no links.
    close(fd);
    assert_eq!(census(), before);
}

#[test]
fn opening_a_device_file_with_no_driver_is_enxio() {
    let _k = kernel();
    // mknod's third argument is the device number: the driver's row in
    // the switch in the high byte, and which of its devices in the low.
    // conf.rs has one row for character devices and one for block.
    for (kind, dev) in [(IFCHR, 1 << 8), (IFBLK, 1 << 8), (IFCHR, 1)] {
        let mode = (IALLOC | kind | 0o666) as usize;
        assert_eq!(sys(MKNOD, [0, ustr("/tmp/dev"), mode, dev]), Ok(0));
        let during = census();
        // The last is the console's driver, which has only minor 0
        // (klopen).
        assert_eq!(open("/tmp/dev", 0), Err(ENXIO), "{kind:o} {dev:o}");
        assert_eq!(census(), during, "the failed open holds nothing");
        assert_eq!(sys(UNLINK, [0, ustr("/tmp/dev"), 0, 0]), Ok(0));
    }
}
