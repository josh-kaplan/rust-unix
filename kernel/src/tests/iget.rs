//! Tests of iget.rs: the inode table, and what happens to a file when the
//! last reference to it goes.
//!
//! Most of these use a file with no name (`nameless`, tests/mod.rs): an
//! inode straight from ialloc, with a link count of 0, which the last iput
//! removes. A test that wants the file to outlive an iput gives it a link
//! count of 1 for the time being.

use super::*;
use crate::clock::time;
use crate::iget::{iaddr, iget, iput, itrunc, iupdat, maknode, prele};
use crate::inode::{IACC, IFCHR, IFDIR, ILARG, IUPD, IWANT, rootdir};
use crate::param::{NINODE, ROOTINO};
use crate::proc::{SRUN, SSLEEP};
use crate::slp::chan;
use crate::user::{EIO, ENFILE, ENOENT, ENOSPC};

/// The number of the inode in entry ip of the inode table.
fn ino(ip: usize) -> usize {
    inode[ip].i_number.load(Relaxed)
}

/// The flags of the inode in entry ip.
fn flag(ip: usize) -> u8 {
    inode[ip].i_flag.load(Relaxed)
}

/// The eight block numbers of the inode in entry ip.
fn addrs(ip: usize) -> Vec<usize> {
    inode[ip].i_addr.iter().map(|a| a.load(Relaxed)).collect()
}

/// The inode number of the file with this name.
fn ino_of(path: &str) -> usize {
    let ip = lookup(path, 0).unwrap();
    let n = ino(ip);
    iput(ip);
    n
}

/// Word i of inode number n as it is on the disk. An inode is 16 words:
/// the mode; the link count and the owner, a byte each; the group and the
/// top byte of the size; the rest of the size; eight block numbers; and
/// two times of two words each (iget.rs:iread).
fn disk_word(n: usize, i: usize) -> u16 {
    let (bn, o) = iaddr(n);
    word_of(&on_disk(bn), o + i)
}

/// The numbers of the inodes that are in use on the disk: those whose
/// mode is not 0. There are 16 blocks of 16 inodes.
fn in_use() -> Vec<usize> {
    (1..=256).filter(|&n| disk_word(n, 0) != 0).collect()
}

/// Remove the name of a file or an empty directory, as the super-user.
fn unlink(path: &str) {
    assert_eq!(sys(UNLINK, [0, ustr(path), 0, 0]), Ok(0), "unlink {path}");
}

#[test]
fn iget_of_an_inode_in_core_gives_the_same_entry_locked_and_counted() {
    let _k = kernel();
    // The root directory is always in core: rootdir refers to it, and so
    // does each process whose current directory it is.
    let root = rootdir.load(Relaxed);
    let count = inode[root].i_count.load(Relaxed);
    assert_eq!(flag(root) & ILOCK, 0);

    let ip = iget(rootdev, ROOTINO).unwrap();
    assert_eq!(ip, root);
    assert_eq!(inode[root].i_count.load(Relaxed), count + 1);
    assert_ne!(flag(root) & ILOCK, 0, "\"a pointer to a locked inode\"");
    prele(ip);
    let again = iget(rootdev, ROOTINO).unwrap();
    assert_eq!(again, root);
    assert_eq!(inode[root].i_count.load(Relaxed), count + 2);

    // iput gives up one reference and always unlocks.
    iput(again);
    assert_eq!(flag(root) & ILOCK, 0);
    iput(ip);
    assert_eq!(inode[root].i_count.load(Relaxed), count);
}

#[test]
fn iget_reads_an_inode_that_is_not_in_core_from_the_disk() {
    let _k = kernel();
    let n = ino_of("/etc/motd");
    assert!(!inode.iter().any(|p| p.i_number.load(Relaxed) == n));
    let ip = iget(rootdev, n).unwrap();
    let p = &inode[ip];
    // As fs/proto and mkfs made it: a regular file, mode 644, the
    // super-user's, one name, the 23 bytes of fs/motd in one block.
    assert_eq!(p.i_mode.load(Relaxed), IALLOC | 0o644);
    assert_eq!(p.i_nlink.load(Relaxed), 1);
    assert_eq!((p.i_uid.load(Relaxed), p.i_gid.load(Relaxed)), (0, 0));
    assert_eq!(p.i_size.load(Relaxed), 23);
    assert!((18..2048).contains(&addrs(ip)[0]));
    assert_eq!(addrs(ip)[1..], [0; 7]);
    assert_eq!((p.i_count.load(Relaxed), flag(ip)), (1, ILOCK));
    assert_eq!(p.i_dev.load(Relaxed), rootdev);

    // The last iput empties the entry: number 0 is no inode, so a search
    // of the table does not find it, and the entry can be used for
    // another.
    iput(ip);
    assert_eq!((p.i_count.load(Relaxed), flag(ip), ino(ip)), (0, 0, 0));
}

#[test]
fn iget_of_a_locked_inode_would_wait_and_prele_wakes_the_waiter() {
    let _k = kernel();
    let ip = iget(rootdev, ROOTINO).unwrap();
    let count = inode[ip].i_count.load(Relaxed);
    // The test holds the lock, and nobody else will let go of it.
    assert_eq!(run(|| iget(rootdev, ROOTINO)), Outcome::WaitsForEver);
    assert_ne!(flag(ip) & IWANT, 0);
    assert_eq!(proc[1].p_stat.load(Relaxed), SSLEEP);
    assert_eq!(proc[1].p_wchan.load(Relaxed), chan(&inode[ip]));
    assert_eq!(
        inode[ip].i_count.load(Relaxed),
        count,
        "a reference is counted only once the lock is had"
    );
    prele(ip);
    assert_eq!(flag(ip) & (ILOCK | IWANT), 0);
    assert_eq!(proc[1].p_stat.load(Relaxed), SRUN);
    iput(ip);
}

#[test]
fn iget_with_the_inode_table_full_is_enfile() {
    let _k = kernel();
    // Inodes 150 and up are not in use on this disk. They are read into
    // the table all the same (SECURITY(V6) at iget.rs:iget). Each is given
    // a link in core, so that the iput below does not take it for a file
    // to be removed.
    let room = NINODE - census().incore.0;
    let held: Vec<usize> = (150..150 + room)
        .map(|n| {
            let ip = iget(rootdev, n).unwrap();
            assert_eq!(inode[ip].i_mode.load(Relaxed), 0);
            inode[ip].i_nlink.store(1, Relaxed);
            ip
        })
        .collect();
    assert_eq!(census().incore.0, NINODE);
    console();
    assert_eq!(iget(rootdev, 149), None);
    assert_eq!(error(), ENFILE);
    assert_eq!(console(), "Inode table overflow\n\r");
    // One that is in core already needs no entry.
    let root = iget(rootdev, ROOTINO).unwrap();
    iput(root);
    for ip in held {
        iput(ip);
    }
}

#[test]
fn iget_of_an_inode_whose_block_cannot_be_read_is_an_error() {
    let _k = kernel();
    // Inode 40000 would be in block 2501 of a disk of 2048 blocks. The
    // entry iget takes for it is the first one free, which a file with a
    // link has just left.
    ino_of("/etc/motd");
    assert_eq!(iget(rootdev, 40000), None);
    assert_eq!(error(), EIO);
    assert!(!inode.iter().any(|p| p.i_number.load(Relaxed) == 40000));
}

/// BUG (V6's, marked SECURITY(V6) in iget.rs:iget): when the read fails,
/// iget gives the entry up with iput, which looks at whatever the entry
/// held before. If that was a removed file, its link count of 0 is still
/// there, and iput "removes" the inode that was never read: its number
/// goes on the list of free inodes. Here the number is of no inode at all.
/// ialloc would later take it from the list and fail on it.
#[test]
fn bug_a_failed_iget_puts_the_inode_number_on_the_free_list() {
    let _k = kernel();
    let fp = &mount[0].m_filsys;
    // Holding one inode makes sure the free list has room for another.
    let held = nameless(0o644);
    // A file is removed, and leaves its entry of the table behind it.
    iput(nameless(0o644));
    let n = fp.s_ninode.load(Relaxed);

    assert_eq!(iget(rootdev, 40000), None);
    assert_eq!(error(), EIO);
    assert_eq!(fp.s_ninode.load(Relaxed), n + 1);
    assert_eq!(fp.s_inode[n].load(Relaxed), 40000);

    // Take it off again.
    fp.s_ninode.store(n, Relaxed);
    iput(held);
}

#[test]
fn the_last_iput_of_a_file_with_no_links_frees_its_inode_and_its_blocks() {
    let _k = kernel();
    let before = census();
    let ip = nameless(0o644);
    let n = ino(ip);
    // A file of three blocks, which exists on the disk while it has a
    // link.
    inode[ip].i_nlink.store(1, Relaxed);
    assert_eq!(write_at(ip, 0, &[b'x'; 1100]), 1100);
    iput(ip);
    assert_eq!(census().blocks, before.blocks - 3);
    assert_eq!(census().inodes, before.inodes + 1);
    assert_eq!(disk_word(n, 0), IALLOC | 0o644);

    // Two references, and the link goes, as when a file is removed while
    // a program has it open. The first iput changes nothing.
    let ip = iget(rootdev, n).unwrap();
    inode[ip].i_count.fetch_add(1, Relaxed);
    inode[ip].i_nlink.store(0, Relaxed);
    iput(ip);
    assert_eq!(census().blocks, before.blocks - 3);
    assert_eq!(read_at(ip, 1099, 5), b"x", "the file can still be read");
    // The second is the last: itrunc frees the blocks, the mode becomes 0
    // (which is what "free" means on the disk), and ifree remembers the
    // number.
    iput(ip);
    assert_eq!(census(), before);
    assert_eq!(disk_word(n, 0), 0);
    let fp = &mount[0].m_filsys;
    assert_eq!(fp.s_inode[fp.s_ninode.load(Relaxed) - 1].load(Relaxed), n);
}

#[test]
fn the_last_iput_writes_a_changed_inode_to_the_disk() {
    let _k = kernel();
    let ip = nameless(0o604);
    let n = ino(ip);
    let p = &inode[ip];
    p.i_nlink.store(3, Relaxed);
    p.i_uid.store(7, Relaxed);
    p.i_gid.store(9, Relaxed);
    assert_eq!(write_at(ip, 69999, &[1]), 1);
    let blocks = addrs(ip);
    iput(ip);
    // The layout on the disk (iget.rs:iwrite). The size is 24 bits: its
    // top byte shares a word with the group.
    assert_eq!(disk_word(n, 0), IALLOC | ILARG | 0o604);
    assert_eq!(disk_word(n, 1).to_le_bytes(), [3, 7]);
    assert_eq!(disk_word(n, 2).to_le_bytes(), [9, 1]);
    assert_eq!(disk_word(n, 3), (70000 - 65536) as u16);
    assert_eq!(disk_word(n, 4) as usize, blocks[0]);

    // And it is read back the same.
    let ip = iget(rootdev, n).unwrap();
    let p = &inode[ip];
    assert_eq!(p.i_mode.load(Relaxed), IALLOC | ILARG | 0o604);
    assert_eq!(p.i_nlink.load(Relaxed), 3);
    assert_eq!((p.i_uid.load(Relaxed), p.i_gid.load(Relaxed)), (7, 9));
    assert_eq!(p.i_size.load(Relaxed), 70000);
    assert_eq!(addrs(ip), blocks);
    p.i_nlink.store(0, Relaxed);
    iput(ip);
}

#[test]
fn itrunc_frees_the_blocks_of_a_small_file() {
    let _k = kernel();
    let n = free_blocks();
    let ip = nameless(0o644);
    assert_eq!(write_at(ip, 0, &[5; 4096]), 4096);
    // Eight blocks, their numbers in the inode itself.
    assert_eq!(free_blocks(), n - 8);
    let first = addrs(ip)[0];
    assert!(addrs(ip).iter().all(|&a| a != 0));
    inode[ip].i_flag.fetch_and(!IUPD, Relaxed);
    itrunc(ip);
    assert_eq!(free_blocks(), n);
    assert_eq!(addrs(ip), [0; 8]);
    assert_eq!(inode[ip].i_size.load(Relaxed), 0);
    assert_ne!(flag(ip) & IUPD, 0, "the inode has changed");
    // "The blocks of the file are removed in reverse order", so the
    // first block of the file is the first to be allocated again.
    let bp = alloc(rootdev).unwrap();
    assert_eq!(buf[bp].b_blkno.load(Relaxed), first);
    brelse(bp);
    free(rootdev, first);
    iput(ip);
}

#[test]
fn itrunc_frees_the_indirect_blocks_of_a_large_file() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // Blocks 0 to 9 of the file: ten of data, and the indirect block
    // that lists them once there are more than eight.
    assert_eq!(write_at(ip, 0, &[5; 5120]), 5120);
    // Block 300: a second indirect block, and the data.
    assert_eq!(write_at(ip, 300 * 512, &[6]), 1);
    assert_ne!(inode[ip].i_mode.load(Relaxed) & ILARG, 0);
    assert_eq!(free_blocks(), free - 13);
    itrunc(ip);
    assert_eq!(free_blocks(), free);
    assert_eq!(addrs(ip), [0; 8]);
    assert_eq!(
        inode[ip].i_mode.load(Relaxed),
        IALLOC | 0o644,
        "small again"
    );
    assert_eq!(inode[ip].i_size.load(Relaxed), 0);
    iput(ip);
}

#[test]
fn itrunc_frees_the_doubly_indirect_blocks_of_a_huge_file() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    // Block 7*256 of a file is the first that the eighth entry of the
    // inode leads to, through two indirect blocks. With the first entry's
    // indirect block, which the change from small to large makes, that
    // is four blocks for one byte.
    assert_eq!(write_at(ip, 7 * 256 * 512, &[1]), 1);
    assert_eq!(free_blocks(), free - 4);
    // And two more for a byte under another indirect block of the same
    // tree.
    assert_eq!(write_at(ip, 9 * 256 * 512, &[1]), 1);
    assert_eq!(free_blocks(), free - 6);
    itrunc(ip);
    assert_eq!(free_blocks(), free);
    iput(ip);
}

#[test]
fn itrunc_leaves_a_device_file_alone() {
    let _k = kernel();
    // The first "block number" of a device file is its device number.
    let ip = nameless(IFCHR | 0o622);
    inode[ip].i_addr[0].store(100, Relaxed);
    let free = free_blocks();
    itrunc(ip);
    assert_eq!(inode[ip].i_addr[0].load(Relaxed), 100);
    assert_eq!(free_blocks(), free);
    assert_eq!(console(), "");
    iput(ip);
}

#[test]
fn maknode_makes_a_file_and_wdir_writes_its_name_in_the_directory() {
    let _k = kernel();
    // namei, asked to create a name that is not there, leaves the
    // directory locked in u_pdir, the name in u_dbuf and the place for
    // the entry in u_offset. maknode and wdir work from those.
    assert_eq!(lookup("/tmp/newfile", 1), None);
    assert_eq!(error(), 0);
    let pdir = u().u_pdir.load(Relaxed);
    let at = u().u_offset.load(Relaxed);
    assert_ne!(flag(pdir) & ILOCK, 0);

    let ip = as_user(7, 3, || maknode(0o640)).unwrap();
    let p = &inode[ip];
    assert_eq!(p.i_mode.load(Relaxed), IALLOC | 0o640);
    assert_eq!(p.i_nlink.load(Relaxed), 1);
    // The owner is whoever made it.
    assert_eq!((p.i_uid.load(Relaxed), p.i_gid.load(Relaxed)), (7, 3));
    assert_eq!(flag(ip), ILOCK | IACC | IUPD);
    assert_eq!(p.i_count.load(Relaxed), 1);
    // wdir has written the entry, 16 bytes, and given the directory up.
    assert_eq!(u().u_offset.load(Relaxed), at + 16);
    assert_eq!(flag(pdir) & ILOCK, 0);
    let n = ino(ip);
    iput(ip);

    let dir = lookup("/tmp", 0).unwrap();
    let mut entry = (n as u16).to_le_bytes().to_vec();
    entry.extend(b"newfile\0\0\0\0\0\0\0");
    assert_eq!(read_at(dir, at, 16), entry);
    iput(dir);
    assert_eq!(ino_of("/tmp/newfile"), n);
    unlink("/tmp/newfile");
}

#[test]
fn iupdat_writes_the_inode_and_its_times_when_it_is_marked() {
    let _k = kernel();
    let ip = nameless(0o644);
    let n = ino(ip);
    inode[ip].i_nlink.store(1, Relaxed);
    iput(ip);
    let ip = iget(rootdev, n).unwrap();
    let times = || [12, 13, 14, 15].map(|i| disk_word(n, i));
    let was = times();

    // Not marked as changed or as read: nothing is written.
    inode[ip].i_uid.store(4, Relaxed);
    iupdat(ip, 0x1234_5678);
    assert_eq!(disk_word(n, 1).to_le_bytes(), [1, 0]);
    assert_eq!(times(), was);

    // Changed: the inode is written, with the time given as the time of
    // the change, high word first.
    inode[ip].i_flag.fetch_or(IUPD, Relaxed);
    iupdat(ip, 0x1234_5678);
    assert_eq!(disk_word(n, 1).to_le_bytes(), [1, 4]);
    assert_eq!(times(), [was[0], was[1], 0x1234, 0x5678]);
    // iupdat leaves the marks for its caller to clear (iput does).
    assert_ne!(flag(ip) & IUPD, 0);

    // Read: the time of reading is always now.
    inode[ip].i_flag.store(ILOCK | IACC, Relaxed);
    let now = time.load(Relaxed);
    iupdat(ip, 1);
    assert_eq!(times(), [(now >> 16) as u16, now as u16, 0x1234, 0x5678]);

    // Nothing is written to a filesystem mounted read-only.
    mount[0].m_filsys.s_ronly.store(1, Relaxed);
    inode[ip].i_flag.fetch_or(IUPD, Relaxed);
    iupdat(ip, 2);
    mount[0].m_filsys.s_ronly.store(0, Relaxed);
    assert_eq!(times()[2..], [0x1234, 0x5678]);

    inode[ip].i_nlink.store(0, Relaxed);
    iput(ip);
}

/// BUG (V6's; PLAN.md, 14): the size of a file is kept on the disk in 24
/// bits, and nothing stops a file reaching 2^24 bytes, whose low 24 bits
/// are 0. bmap allows block 32767, so one byte written at offset 2^24 - 1
/// makes such a file. In core the size is right. On the disk it is 0, and
/// when the inode is next read the file is empty, with its blocks still
/// allocated to it. In V6 the same sum overflows i_size0, a char.
#[test]
fn bug_a_file_of_exactly_16_mib_has_size_0_on_the_disk() {
    let _k = kernel();
    let free = free_blocks();
    let ip = nameless(0o644);
    let n = ino(ip);
    inode[ip].i_nlink.store(1, Relaxed);
    assert_eq!(write_at(ip, (1 << 24) - 1, b"!"), 1);
    assert_eq!(error(), 0);
    assert_eq!(inode[ip].i_size.load(Relaxed), 1 << 24);
    assert_eq!(read_at(ip, (1 << 24) - 1, 9), b"!");
    iput(ip);

    let ip = iget(rootdev, n).unwrap();
    assert_eq!(inode[ip].i_size.load(Relaxed), 0);
    assert_eq!(
        read_at(ip, (1 << 24) - 1, 9),
        b"",
        "the byte is out of reach"
    );
    // The data block, two indirect blocks, and the one from the change to
    // a large file.
    assert_eq!(free_blocks(), free - 4);
    inode[ip].i_nlink.store(0, Relaxed);
    iput(ip);
    assert_eq!(free_blocks(), free);
}

/// A directory /tmp/d whose one block is full: 32 entries of 16 bytes, f00
/// to f31. The next name written to it needs a second block. Removed by
/// `remove_full_directory`.
fn full_directory() {
    let mode = (IALLOC | IFDIR | 0o777) as usize;
    assert_eq!(sys(MKNOD, [0, ustr("/tmp/d"), mode, 0]), Ok(0));
    for i in 0..32 {
        let fd = sys(CREAT, [0, ustr(&format!("/tmp/d/f{i:02}")), 0o644, 0]).unwrap();
        assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
    }
    let dir = lookup("/tmp/d", 0).unwrap();
    assert_eq!(inode[dir].i_size.load(Relaxed), 512);
    iput(dir);
}

/// Remove what `full_directory` made.
fn remove_full_directory() {
    for i in 0..32 {
        unlink(&format!("/tmp/d/f{i:02}"));
    }
    unlink("/tmp/d");
}

/// BUG (V6's; PLAN.md, 6): link counts the new name whether or not wdir
/// managed to write it (sys2.rs:link, "wdir(ip); ip->i_nlink++;"). With
/// the disk full and the directory needing another block, the name is not
/// written, the call fails with ENOSPC, and the file is left with a link
/// count of 2 and one name. Removing that name then leaves an inode, and
/// its blocks, that nothing refers to and nothing frees.
#[test]
fn bug_link_counts_a_name_that_wdir_could_not_write() {
    let _k = kernel();
    full_directory();
    let held = take_blocks(0);
    console();
    let made = sys(LINK, [0, ustr("/tmp/d/f00"), ustr("/tmp/d/again"), 0]);
    assert_eq!(made, Err(ENOSPC));
    assert_eq!(console(), "no space on dev 0/0\n\r");
    // (trap leaves the error number in u_error until the next call.)
    error();
    give_blocks(held);
    assert_eq!(lookup("/tmp/d/again", 0), None, "there is no such name");
    assert_eq!(error(), ENOENT);

    let ip = lookup("/tmp/d/f00", 0).unwrap();
    assert_eq!(inode[ip].i_nlink.load(Relaxed), 2);
    // Put it right, so that removing the name removes the file.
    inode[ip].i_nlink.store(1, Relaxed);
    inode[ip].i_flag.fetch_or(IUPD, Relaxed);
    iput(ip);
    remove_full_directory();
}

/// BUG (V6's, marked SECURITY(V6) in iget.rs:maknode, and found by hand in
/// docs/notes/017-files.md): maknode allocates the inode before wdir
/// writes the name. When wdir cannot (the disk is full and the directory
/// needs another block) the inode stays allocated on the disk, with a
/// link count of 1 and no name.
#[test]
fn bug_maknode_loses_the_inode_when_wdir_cannot_write_the_name() {
    let _k = kernel();
    full_directory();
    let before = in_use();
    let held = take_blocks(0);
    assert_eq!(sys(CREAT, [0, ustr("/tmp/d/more"), 0o644, 0]), Err(ENOSPC));
    error();
    give_blocks(held);
    assert_eq!(lookup("/tmp/d/more", 0), None);
    assert_eq!(error(), ENOENT);
    // One more inode is in use than before, and no name leads to it.
    let lost: Vec<usize> = in_use()
        .into_iter()
        .filter(|n| !before.contains(n))
        .collect();
    assert_eq!(lost.len(), 1);
    let n = lost[0];
    assert_eq!(disk_word(n, 0), IALLOC | 0o644);
    assert_eq!(disk_word(n, 1).to_le_bytes()[0], 1, "one link");

    // Remove it by hand: nothing else can.
    let ip = iget(rootdev, n).unwrap();
    inode[ip].i_nlink.store(0, Relaxed);
    iput(ip);
    remove_full_directory();
}

#[test]
fn a_directory_entry_goes_in_the_first_empty_place() {
    let _k = kernel();
    full_directory();
    // Removing a name leaves its 16 bytes in the directory with an inode
    // number of 0. The directory never gets shorter: the next name made
    // goes there.
    let n = ino_of("/tmp/d/f05");
    unlink("/tmp/d/f05");
    let dir = lookup("/tmp/d", 0).unwrap();
    assert_eq!(read_at(dir, 5 * 16, 4), b"\0\0f0");
    iput(dir);
    let fd = sys(CREAT, [0, ustr("/tmp/d/f05"), 0o644, 0]).unwrap();
    assert_eq!(sys(CLOSE, [fd, 0, 0, 0]), Ok(fd));
    let dir = lookup("/tmp/d", 0).unwrap();
    assert_eq!(inode[dir].i_size.load(Relaxed), 512);
    assert_eq!(read_at(dir, 5 * 16, 5), [n as u8, 0, b'f', b'0', b'5']);
    iput(dir);
    remove_full_directory();
}
