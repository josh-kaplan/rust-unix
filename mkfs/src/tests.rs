//! Tests: build an image, then read it back with code that shares nothing
//! with mkfs but the constants, the way the kernel will.

use super::*;

/// Word i of block bno.
fn word(img: &[u8], bno: usize, i: usize) -> u16 {
    u16::from_le_bytes([img[bno * 512 + 2 * i], img[bno * 512 + 2 * i + 1]])
}

struct Ino {
    mode: u16,
    nlink: u8,
    size: usize,
    addr: [u16; 8],
}

/// Inode number n, read from the inode blocks.
fn inode(img: &[u8], n: usize) -> Ino {
    let p = &img[2 * 512 + (n - 1) * 32..][..32];
    let w = |i: usize| u16::from_le_bytes([p[2 * i], p[2 * i + 1]]);
    Ino {
        mode: w(0),
        nlink: p[2],
        size: (p[5] as usize) << 16 | w(3) as usize,
        addr: core::array::from_fn(|i| w(4 + i)),
    }
}

/// The numbers of the blocks holding a file's contents, in order, and of
/// its indirect block if it has one.
fn blocks(img: &[u8], ino: &Ino) -> (Vec<u16>, Option<u16>) {
    let n = ino.size.div_ceil(512);
    if ino.mode & ILARG == 0 {
        (ino.addr[..n].to_vec(), None)
    } else {
        let ind = ino.addr[0];
        (
            (0..n).map(|i| word(img, ind as usize, i)).collect(),
            Some(ind),
        )
    }
}

fn contents(img: &[u8], ino: &Ino) -> Vec<u8> {
    let mut v = Vec::new();
    for b in blocks(img, ino).0 {
        v.extend_from_slice(&img[b as usize * 512..][..512]);
    }
    v.truncate(ino.size);
    v
}

/// A directory's entries: (inode number, name).
fn dir(img: &[u8], ino: &Ino) -> Vec<(u16, String)> {
    contents(img, ino)
        .chunks(16)
        .map(|e| {
            let name: Vec<u8> = e[2..].iter().copied().take_while(|&c| c != 0).collect();
            (
                u16::from_le_bytes([e[0], e[1]]),
                String::from_utf8(name).unwrap(),
            )
        })
        .collect()
}

/// Every block number on the free list, by following the chain.
fn freelist(img: &[u8]) -> Vec<u16> {
    let mut v = Vec::new();
    let mut n = word(img, 1, 2) as usize;
    let mut list: Vec<u16> = (0..100).map(|i| word(img, 1, 3 + i)).collect();
    loop {
        v.extend_from_slice(&list[1..n]);
        let next = list[0];
        if next == 0 {
            return v;
        }
        v.push(next);
        n = word(img, next as usize, 0) as usize;
        list = (0..100).map(|i| word(img, next as usize, 1 + i)).collect();
    }
}

/// A file of n bytes in the temporary directory. Returns its path.
fn file(name: &str, n: usize) -> (String, Vec<u8>) {
    let data: Vec<u8> = (0..n).map(|i| (i * 7 + i / 512) as u8).collect();
    let path = std::env::temp_dir().join(format!("mkfs-test-{}-{name}", std::process::id()));
    std::fs::write(&path, &data).unwrap();
    (path.to_str().unwrap().to_string(), data)
}

const T: u32 = 0x1234_5678;

#[test]
fn superblock() {
    let img = mkfs(b"100 4 d--755 0 0 $".to_vec(), T);
    assert_eq!(img.len(), 100 * 512);
    assert_eq!(word(&img, 1, 0), 4, "s_isize");
    assert_eq!(word(&img, 1, 1), 100, "s_fsize");
    assert_eq!(word(&img, 1, 103), 0, "s_ninode");
    // high word first
    assert_eq!((word(&img, 1, 206), word(&img, 1, 207)), (0x1234, 0x5678));
    assert!(img[..512].iter().all(|&b| b == 0), "boot block is empty");
}

#[test]
fn tree() {
    let (motd, data) = file("motd", 23);
    let proto = format!(
        ": comment\n200 2\nd--755 0 0\n etc d--750 3 4\n  motd -u-644 5 6 {motd}\n  tty c--622 0 0 1 2\n $\n empty ---600 0 0 /dev/null\n$\n"
    );
    let img = mkfs(proto.into_bytes(), T);

    let root = inode(&img, 1);
    assert_eq!(root.mode, IALLOC | IFDIR | 0o755);
    assert_eq!(root.nlink, 3, "., its own .., and etc's ..");
    assert_eq!(
        dir(&img, &root),
        [
            (1, "..".into()),
            (1, ".".into()),
            (2, "etc".into()),
            (5, "empty".into())
        ]
    );

    let etc = inode(&img, 2);
    assert_eq!(etc.mode, IALLOC | IFDIR | 0o750);
    assert_eq!(etc.nlink, 2);
    assert_eq!(
        dir(&img, &etc),
        [
            (1, "..".into()),
            (2, ".".into()),
            (3, "motd".into()),
            (4, "tty".into())
        ]
    );
    // uid and gid
    assert_eq!(&img[2 * 512 + 32..][3..5], [3, 4]);

    let m = inode(&img, 3);
    assert_eq!(m.mode, IALLOC | ISUID | 0o644);
    assert_eq!(m.nlink, 1);
    assert_eq!(contents(&img, &m), data);

    let tty = inode(&img, 4);
    assert_eq!(tty.mode, IALLOC | IFCHR | 0o622);
    assert_eq!(tty.addr[0], 1 << 8 | 2, "major and minor");

    let empty = inode(&img, 5);
    assert_eq!((empty.size, empty.addr), (0, [0; 8]));
    assert_eq!(inode(&img, 6).mode, 0, "the next inode is not allocated");
}

#[test]
fn sizes() {
    // 8 blocks is the most that fits in the inode itself.
    let (p8, d8) = file("eight", 8 * 512);
    let (p9, d9) = file("nine", 8 * 512 + 1);
    let (pbig, dbig) = file("big", 70_000);
    let proto =
        format!("600 4 d--755 0 0 a ---644 0 0 {p8} b ---644 0 0 {p9} c ---644 0 0 {pbig} $");
    let img = mkfs(proto.into_bytes(), T);
    let (a, b, c) = (inode(&img, 2), inode(&img, 3), inode(&img, 4));
    assert_eq!(a.mode & ILARG, 0);
    assert_eq!(contents(&img, &a), d8);
    assert_ne!(b.mode & ILARG, 0);
    assert_eq!(b.addr[1..], [0; 7]);
    assert_eq!(contents(&img, &b), d9);
    assert_eq!(c.size, 70_000, "a size that needs i_size0");
    assert_eq!(contents(&img, &c), dbig);
}

/// Every data block is on the free list or in a file, and none is both.
#[test]
fn every_block_accounted_for() {
    let (pbig, _) = file("acct", 30_000);
    // 450 data blocks: the free list needs several links.
    let proto = format!("460 8 d--755 0 0 d d--755 0 0 f ---644 0 0 {pbig} $ $");
    let img = mkfs(proto.into_bytes(), T);
    let mut seen = freelist(&img);
    for n in 1..=3 {
        let ino = inode(&img, n);
        let (data, ind) = blocks(&img, &ino);
        seen.extend(data);
        seen.extend(ind);
    }
    seen.sort();
    let all: Vec<u16> = (10..460).collect();
    assert_eq!(seen, all);
    // Blocks are handed out from the lowest up. The file is written
    // before the directories it is in, so it gets the first of them.
    assert_eq!(word(&img, inode(&img, 3).addr[0] as usize, 0), 10);
}
