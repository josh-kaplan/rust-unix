//! mkfs: make a filesystem. Runs on the build machine and writes a disk
//! image in UNIX V6's on-disk format, which the kernel is given as its
//! root disk.
//!
//! V6: source/s2/mkfs.c, translated. A V6 disk is laid out as
//!
//!   block 0             the boot block, which we leave empty
//!   block 1             the super block: sizes, and the free lists
//!   blocks 2..2+isize   the inodes, 16 to a block
//!   the rest            data blocks: file contents, directories, and the
//!                       blocks that chain the free list together
//!
//! See docs/notes/013-filesystem-format.md.
//!
//! Changed from V6:
//! - The image is built in memory and written out at the end. V6 seeks
//!   and writes in the output file as it goes (rdfs, wtfs).
//! - V6's globals are the fields of `Mkfs`.
//! - Left out: copying a boot program to block 0 (and so the first line
//!   of a V6 prototype file, which names it); a prototype that is just a
//!   number, meaning an empty filesystem; and f_n and f_m, which order
//!   the free list to suit the rotation speed of an RK or RP disk.
//! - Times are 32 bits in one piece until they are written.

// The names are V6's.
#![allow(non_upper_case_globals)]

use std::process::exit;

/// The super block.
///
/// V6: the struct filsys at the top of mkfs.c. In the kernel it is
/// sys/filsys.h. On the disk it is these fields in this order, each a
/// 16-bit word unless it says otherwise.
struct Filsys {
    /// size in blocks of I list
    s_isize: u16,
    /// size in blocks of entire volume
    s_fsize: u16,
    /// number of in core free blocks (0-100)
    s_nfree: u16,
    /// in core free blocks
    s_free: [u16; 100],
    /// number of in core I nodes (0-100)
    s_ninode: u16,
    /// in core free I nodes
    s_inode: [u16; 100],
    // On the disk, three one-byte flags follow that only mean something
    // to a running kernel (s_flock, s_ilock, s_fmod), and one more
    // (s_ronly) that mkfs.c does not know about. All are written as zero.
    /// current date of last update
    s_time: u32,
}

/// An inode: everything about one file except its name.
///
/// V6: mkfs.c:struct inode. On the disk (sys/ino.h) it is everything
/// here but i_number, 32 bytes.
struct Inode {
    /// Which inode this is. Not stored: it is the inode's position on
    /// the disk.
    i_number: u16,
    i_mode: u16,
    i_nlink: u8,
    i_uid: u8,
    i_gid: u8,
    /// most significant byte of the size
    i_size0: u8,
    /// the other 16 bits of the size
    i_size1: u16,
    /// the block numbers of the file's contents
    i_addr: [u16; 8],
    /// Time last read, then time last changed. (V6: i_time[4].)
    i_time: [u32; 2],
}

// modes
/// file is used
const IALLOC: u16 = 0o100000;
/// type of file
const IFMT: u16 = 0o60000;
/// directory
const IFDIR: u16 = 0o40000;
/// character special
const IFCHR: u16 = 0o20000;
/// block special, 0 is regular
const IFBLK: u16 = 0o60000;
/// large addressing algorithm
const ILARG: u16 = 0o10000;
/// set user id on execution
const ISUID: u16 = 0o4000;
/// set group id on execution
const ISGID: u16 = 0o2000;

/// One block of 16-bit words. V6: int buf[256].
type Block = [u16; 256];

struct Mkfs {
    filsys: Filsys,
    /// The time, in seconds since 1970, to stamp on everything.
    utime: u32,
    /// The prototype file, and how far into it we have read.
    /// V6: fin, the file that getchar reads.
    proto: Vec<u8>,
    charp: usize,
    /// The word most recently read from the prototype.
    string: String,
    /// The disk image. V6: the file descriptors fsi and fso.
    image: Vec<u8>,
    /// The last inode number given out. V6: "static ino" in cfile.
    ino: u16,
}

/// Print a message and give up.
///
/// V6: printf(...); exit();
fn fail(msg: String) -> ! {
    eprintln!("mkfs: {msg}");
    exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        fail("usage: mkfs image prototype".into());
    }
    let (fsys, proto) = (&args[1], &args[2]);
    let utime = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32);
    let Ok(text) = std::fs::read(proto) else {
        fail(format!("{proto}: cannot open"));
    };
    let image = mkfs(text, utime);
    if std::fs::write(fsys, image).is_err() {
        fail(format!("{fsys}: cannot create"));
    }
}

/// Build a filesystem image from the text of a prototype file.
///
/// V6: mkfs.c:main, from the label f2.
fn mkfs(proto: Vec<u8>, utime: u32) -> Vec<u8> {
    let mut m = Mkfs {
        filsys: Filsys {
            s_isize: 0,
            s_fsize: 0,
            s_nfree: 0,
            s_free: [0; 100],
            s_ninode: 0,
            s_inode: [0; 100],
            s_time: 0,
        },
        utime,
        proto,
        charp: 0,
        string: String::new(),
        image: Vec::new(),
        ino: 0,
    };

    // get total disk size and inode block size
    m.filsys.s_fsize = m.getnum();
    m.filsys.s_isize = m.getnum();
    let (fsize, isize) = (m.filsys.s_fsize as usize, m.filsys.s_isize as usize);
    // V6's test, written so that the subtraction cannot go below zero.
    if isize > fsize || fsize < 2 * isize + 2 {
        fail(format!("{fsize}/{isize}: bad ratio"));
    }
    // Every block starts as zeros. (V6 writes zeros over the inode blocks
    // here, and leaves the rest of the disk as it finds it.)
    m.image = vec![0; fsize * 512];
    m.bflist();

    // initialize files
    m.cfile(None);

    // write out super block
    m.filsys.s_time = m.utime;
    let mut buf: Block = [0; 256];
    let f = &m.filsys;
    buf[0] = f.s_isize;
    buf[1] = f.s_fsize;
    buf[2] = f.s_nfree;
    buf[3..103].copy_from_slice(&f.s_free);
    buf[103] = f.s_ninode;
    buf[104..204].copy_from_slice(&f.s_inode);
    // buf[204] and buf[205]: s_flock, s_ilock, s_fmod, s_ronly.
    // The PDP-11 stores a 32-bit number as two words, high word first.
    buf[206] = (f.s_time >> 16) as u16;
    buf[207] = f.s_time as u16;
    m.wtfs(1, &buf);
    m.image
}

impl Mkfs {
    /// Create the next file the prototype describes, and, if it is a
    /// directory, everything in it. `par` is the directory it goes in:
    /// None for the root, which is its own parent.
    ///
    /// V6: mkfs.c:cfile.
    fn cfile(&mut self, par: Option<&mut Inode>) {
        // get mode, uid and gid
        self.getstr();
        let string = self.string.clone().into_bytes();
        if string.len() != 6 {
            fail(format!("{}: bad mode", self.string));
        }
        let mut i_mode = IALLOC;
        i_mode |= self.gmode(string[0], b"bcd", &[IFBLK, IFCHR, IFDIR]);
        i_mode |= self.gmode(string[1], b"u", &[ISUID]);
        i_mode |= self.gmode(string[2], b"g", &[ISGID]);
        for (i, &c) in string.iter().enumerate().skip(3) {
            if !(b'0'..=b'7').contains(&c) {
                fail(format!("{}/{}: bad digit", c as char, self.string));
            }
            i_mode |= ((c - b'0') as u16) << (15 - 3 * i);
        }
        let i_uid = self.getnum() as u8;
        let i_gid = self.getnum() as u8;

        // general initialization prior to switching on format
        self.ino += 1;
        if self.ino / 16 > self.filsys.s_isize {
            fail("too many inodes".into());
        }
        let mut inode = Inode {
            i_number: self.ino,
            i_mode,
            i_nlink: 1,
            i_uid,
            i_gid,
            i_size0: 0,
            i_size1: 0,
            i_addr: [0; 8],
            i_time: [self.utime; 2],
        };
        // db is the data block being filled, and dbc how many words of it
        // are used. ib collects the numbers of the blocks written so far,
        // and ibc is how many.
        let mut db: Block = [0; 256];
        let mut ib: Block = [0; 256];
        let mut dbc = 0;
        let mut ibc = 0;
        // The inode number to put in this directory's ".." entry.
        let parent = match &par {
            Some(par) => par.i_number,
            None => {
                // V6: par = &in; in.i_nlink--;
                inode.i_nlink -= 1;
                inode.i_number
            }
        };
        match inode.i_mode & IFMT {
            0 => {
                // regular file
                // contents is a file name
                self.getstr();
                let Ok(contents) = std::fs::read(&self.string) else {
                    fail(format!("{}: cannot open", self.string));
                };
                // V6 adds each read to i_size1 alone, so a file of 64K or
                // more gets the wrong size. Ours sets i_size0 too.
                inode.i_size0 = (contents.len() >> 16) as u8;
                inode.i_size1 = contents.len() as u16;
                for chunk in contents.chunks(512) {
                    let mut bytes = [0u8; 512];
                    bytes[..chunk.len()].copy_from_slice(chunk);
                    for (w, b) in db.iter_mut().zip(bytes.chunks(2)) {
                        *w = u16::from_le_bytes([b[0], b[1]]);
                    }
                    self.newblk(&mut dbc, &mut db, &mut ibc, &mut ib);
                }
            }
            IFBLK | IFCHR => {
                // special file
                // content is maj/min types
                inode.i_addr[0] = self.getnum() << 8;
                inode.i_addr[0] |= self.getnum();
            }
            _ => {
                // directory
                // put in extra links
                // call recursively until name of "$" found
                //
                // V6: par->i_nlink++; in.i_nlink++; For the root those
                // are the same inode, so it gains two.
                inode.i_nlink += if par.is_some() { 1 } else { 2 };
                if let Some(par) = par {
                    par.i_nlink += 1;
                }
                self.entry(parent, "..", &mut dbc, &mut db, &mut ibc, &mut ib);
                self.entry(inode.i_number, ".", &mut dbc, &mut db, &mut ibc, &mut ib);
                inode.i_size1 = 32;
                loop {
                    self.getstr();
                    if self.string == "$" {
                        break;
                    }
                    let name = self.string.clone();
                    self.entry(self.ino + 1, &name, &mut dbc, &mut db, &mut ibc, &mut ib);
                    inode.i_size1 += 16;
                    self.cfile(Some(&mut inode));
                }
            }
        }
        if dbc != 0 {
            self.newblk(&mut dbc, &mut db, &mut ibc, &mut ib);
        }
        if ibc > 8 {
            // More blocks than i_addr has room for: i_addr[0] names one
            // block that holds the list of them, an indirect block.
            inode.i_mode |= ILARG;
            let bno = self.alloc();
            self.wtfs(bno, &ib);
            inode.i_addr[0] = bno;
        } else {
            inode.i_addr[..ibc].copy_from_slice(&ib[..ibc]);
        }
        // Write the inode into its place among the inode blocks. Inode 1
        // is the first 32 bytes of block 2.
        let i = inode.i_number as usize + 31;
        let bno = (i / 16) as u16;
        let p1 = (i % 16) * 16;
        let mut buf = self.rdfs(bno);
        buf[p1] = inode.i_mode;
        buf[p1 + 1] = u16::from_le_bytes([inode.i_nlink, inode.i_uid]);
        buf[p1 + 2] = u16::from_le_bytes([inode.i_gid, inode.i_size0]);
        buf[p1 + 3] = inode.i_size1;
        buf[p1 + 4..p1 + 12].copy_from_slice(&inode.i_addr);
        for (j, t) in inode.i_time.iter().enumerate() {
            buf[p1 + 12 + 2 * j] = (t >> 16) as u16;
            buf[p1 + 13 + 2 * j] = *t as u16;
        }
        self.wtfs(bno, &buf);
    }

    /// Turn one character of a mode into mode bits: the i'th character of
    /// s means the i'th of m, and '-' means none.
    ///
    /// V6: mkfs.c:gmode(c, s, m0, m1, m2, m3).
    fn gmode(&self, c: u8, s: &[u8], m: &[u16]) -> u16 {
        for i in 0..s.len() {
            if c == s[i] {
                return m[i];
            }
        }
        if c == b'-' {
            return 0;
        }
        fail(format!("{}/{}: bad mode", c as char, self.string));
    }

    /// Read a number from the prototype.
    ///
    /// V6: mkfs.c:getnum. (Ours also refuses a number too big for 16 bits.)
    fn getnum(&mut self) -> u16 {
        self.getstr();
        let mut n: u16 = 0;
        for c in self.string.bytes() {
            if !c.is_ascii_digit() {
                fail(format!("{}: bad number", self.string));
            }
            let Some(m) = n
                .checked_mul(10)
                .and_then(|m| m.checked_add((c - b'0') as u16))
            else {
                fail(format!("{}: bad number", self.string));
            };
            n = m;
        }
        n
    }

    /// Read the next word from the prototype into `string`, skipping
    /// spaces and comments.
    ///
    /// V6: mkfs.c:getstr.
    fn getstr(&mut self) {
        let mut c;
        loop {
            c = self.getch();
            match c {
                b' ' | b'\t' | b'\n' => continue,
                b'\0' => fail("EOF".into()),
                b':' => {
                    // V6 loops forever on a comment with no newline after it.
                    while !matches!(self.getch(), b'\n' | b'\0') {}
                    continue;
                }
                _ => break,
            }
        }
        self.string.clear();
        loop {
            self.string.push(c as char);
            c = self.getch();
            if matches!(c, b' ' | b'\t' | b'\n' | b'\0') {
                break;
            }
        }
    }

    /// Read block bno of the image.
    ///
    /// V6: mkfs.c:rdfs.
    fn rdfs(&self, bno: u16) -> Block {
        let mut bf = [0; 256];
        let block = &self.image[bno as usize * 512..][..512];
        for (w, b) in bf.iter_mut().zip(block.chunks(2)) {
            *w = u16::from_le_bytes([b[0], b[1]]);
        }
        bf
    }

    /// Write block bno of the image. The PDP-11 and the Pi both store the
    /// low byte of a word first.
    ///
    /// V6: mkfs.c:wtfs.
    fn wtfs(&mut self, bno: u16, bf: &Block) {
        let block = &mut self.image[bno as usize * 512..][..512];
        for (w, b) in bf.iter().zip(block.chunks_mut(2)) {
            b.copy_from_slice(&w.to_le_bytes());
        }
    }

    /// Take a block off the free list.
    ///
    /// The super block holds up to 100 free block numbers. The first of
    /// them, s_free[0], is special: that block holds the next 100 (and a
    /// count), and the first of those holds the 100 after that, and so on.
    /// The chain ends with a block number of 0.
    ///
    /// V6: mkfs.c:alloc. The kernel's version is sys/ken/alloc.c:alloc.
    fn alloc(&mut self) -> u16 {
        self.filsys.s_nfree -= 1;
        let bno = self.filsys.s_free[self.filsys.s_nfree as usize];
        self.filsys.s_free[self.filsys.s_nfree as usize] = 0;
        if bno == 0 {
            fail("out of free space".into());
        }
        if self.filsys.s_nfree == 0 {
            let buf = self.rdfs(bno);
            self.filsys.s_nfree = buf[0];
            self.filsys.s_free.copy_from_slice(&buf[1..101]);
        }
        bno
    }

    /// Put a block on the free list. If the super block's list is full,
    /// first move the list into the block being freed, which becomes the
    /// next link of the chain.
    ///
    /// V6: mkfs.c:free. The kernel's version is sys/ken/alloc.c:free.
    fn free(&mut self, bno: u16) {
        if self.filsys.s_nfree >= 100 {
            let mut buf: Block = [0; 256];
            buf[0] = self.filsys.s_nfree;
            buf[1..101].copy_from_slice(&self.filsys.s_free);
            self.wtfs(bno, &buf);
            self.filsys.s_nfree = 0;
        }
        self.filsys.s_free[self.filsys.s_nfree as usize] = bno;
        self.filsys.s_nfree += 1;
    }

    /// Add an entry to the directory being built in db: an inode number,
    /// then a name of up to 14 bytes, padded with zeros. 16 bytes in all.
    ///
    /// V6: mkfs.c:entry.
    fn entry(
        &mut self,
        ino: u16,
        str: &str,
        adbc: &mut usize,
        db: &mut Block,
        aibc: &mut usize,
        ib: &mut Block,
    ) {
        db[*adbc] = ino;
        *adbc += 1;
        // V6 cuts a longer name short without a word.
        let mut name = [0u8; 14];
        for (n, c) in name.iter_mut().zip(str.bytes()) {
            *n = c;
        }
        for (w, b) in db[*adbc..].iter_mut().zip(name.chunks(2)) {
            *w = u16::from_le_bytes([b[0], b[1]]);
        }
        *adbc += 7;
        if *adbc >= 256 {
            self.newblk(adbc, db, aibc, ib);
        }
    }

    /// Write the data block in db to a newly allocated block, and add that
    /// block's number to the list in ib.
    ///
    /// V6: mkfs.c:newblk.
    fn newblk(&mut self, adbc: &mut usize, db: &mut Block, aibc: &mut usize, ib: &mut Block) {
        let bno = self.alloc();
        self.wtfs(bno, db);
        *db = [0; 256];
        *adbc = 0;
        ib[*aibc] = bno;
        *aibc += 1;
        // One indirect block is as far as mkfs goes: a file of at most
        // 255 blocks. (The kernel can go further: bmap, in subr.c.)
        if *aibc >= 256 {
            fail("indirect block full".into());
        }
    }

    /// The next character of the prototype, or '\0' at the end.
    ///
    /// V6: mkfs.c:getch.
    fn getch(&mut self) -> u8 {
        let c = self.proto.get(self.charp).copied().unwrap_or(0);
        self.charp += 1;
        c
    }

    /// Build the free list: every block after the inodes is free.
    ///
    /// V6: mkfs.c:bflist, without the f_n and f_m interleaving. Blocks are
    /// freed from the highest down, so that they are later allocated from
    /// the lowest up. The free(0) puts the 0 that marks the end of the
    /// chain where alloc will find it last.
    fn bflist(&mut self) {
        let high = self.filsys.s_fsize - 1;
        let low = self.filsys.s_isize + 2;
        self.free(0);
        let mut i = high;
        while i >= low {
            self.free(i);
            i -= 1;
        }
    }
}

#[cfg(test)]
mod tests;
