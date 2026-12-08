//! ELF, the format of an executable file: the parts of it exec needs.
//!
//! No V6 original. V6's executable format is a.out: eight 16-bit words
//! giving the sizes of the program's text, data and bss, followed by the
//! text and the data. sys/ken/sys1.c:exec reads those words itself ("read
//! in first 8 bytes of file for segment sizes"). Ours are ELF files, which
//! is what the Rust toolchain produces and what every current system
//! loads (developer's decision, docs/notes/018-exec.md).
//!
//! An ELF file starts with a file header. It says what kind of machine the
//! program is for, the address to start it at, and where in the file to
//! find a table of program headers. Each program header of type PT_LOAD
//! describes one segment: a run of bytes in the file, the address in memory
//! they belong at, how much memory the segment takes (more than the bytes
//! in the file if it ends with variables that start as zero), and whether
//! it may be written or executed. That is all a kernel needs. The rest of
//! the file (section headers, symbols) is for linkers and debuggers.
//!
//! Everything in the file is untrusted: whoever can write a file can put
//! anything in these headers.

use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::bio::{b_addr, bread, brelse};
use crate::inode::inode;
use crate::subr::bmap;
use crate::user::{EIO, u};

/// What exec wants from the file header (Elf64_Ehdr).
pub struct Ehdr {
    /// The address execution starts at.
    pub e_entry: usize,
    /// Where in the file the program headers start.
    pub e_phoff: usize,
    /// How many program headers there are.
    pub e_phnum: usize,
}

/// What exec wants from a program header (Elf64_Phdr).
pub struct Phdr {
    /// The kind of header. Only PT_LOAD matters to exec.
    pub p_type: usize,
    /// PF_X, PF_W, PF_R: what the program may do with the segment.
    pub p_flags: usize,
    /// Where in the file the segment's bytes start.
    pub p_offset: usize,
    /// The address in memory the segment belongs at.
    pub p_vaddr: usize,
    /// How many bytes of the segment are in the file.
    pub p_filesz: usize,
    /// How many bytes it takes in memory. The part past p_filesz is zeros.
    pub p_memsz: usize,
}

/// The size of the file header.
const EHSIZE: usize = 64;
/// The size of one program header.
pub const PHENTSIZE: usize = 56;

/// e_type: an executable file, linked to run at fixed addresses.
const ET_EXEC: usize = 2;
/// e_machine: AArch64.
const EM_AARCH64: usize = 183;

/// p_type: a segment to load into memory.
pub const PT_LOAD: usize = 1;
/// p_flags: the segment may be executed.
pub const PF_X: usize = 1;
/// p_flags: the segment may be written.
pub const PF_W: usize = 2;

/// The n-byte number at offset o of a block. ELF numbers on AArch64 have
/// their least significant byte first.
fn field(b: &[AtomicU8; 512], o: usize, n: usize) -> usize {
    let mut x = 0;
    for i in 0..n {
        x |= (b[o + i].load(Relaxed) as usize) << (8 * i);
    }
    x
}

/// Read the first block of file ip, where the headers are. Returns the
/// buffer, to be released by the caller, or None with u_error set.
fn first(ip: usize) -> Option<usize> {
    let bn = bmap(ip, 0);
    if bn == 0 {
        // bmap has set u_error, unless the disk is not to be trusted.
        if u().u_error.load(Relaxed) == 0 {
            u().u_error.store(EIO, Relaxed);
        }
        return None;
    }
    let bp = bread(inode[ip].i_dev.load(Relaxed), bn);
    if u().u_error.load(Relaxed) != 0 {
        brelse(bp);
        return None;
    }
    Some(bp)
}

/// Read and check the file header of file ip. Returns None if the file is
/// not a program this kernel can run, or could not be read (u_error is
/// then set).
///
/// To keep reading simple, all the program headers must be in the first
/// 512-byte block of the file. That allows eight; our programs have three.
pub fn ehdr(ip: usize) -> Option<Ehdr> {
    // (A file with nothing in it has no first block, and bmap would give
    // it one.)
    if inode[ip].i_size.load(Relaxed) < EHSIZE {
        return None;
    }
    let bp = first(ip)?;
    let b = b_addr(bp);
    // e_ident: the four bytes every ELF file starts with, then 2 for a
    // 64-bit file, then 1 for least significant byte first.
    let ident = [0x7f, b'E', b'L', b'F', 2, 1];
    let ok = ident
        .iter()
        .enumerate()
        .all(|(i, &c)| b[i].load(Relaxed) == c)
        && field(b, 16, 2) == ET_EXEC
        && field(b, 18, 2) == EM_AARCH64
        && field(b, 54, 2) == PHENTSIZE;
    let eh = Ehdr {
        e_entry: field(b, 24, 8),
        e_phoff: field(b, 32, 8),
        e_phnum: field(b, 56, 2),
    };
    brelse(bp);
    // e_phnum is below 65536, so the multiplication cannot overflow.
    if !ok || eh.e_phoff > 512 || eh.e_phoff + eh.e_phnum * PHENTSIZE > 512 {
        return None;
    }
    Some(eh)
}

/// Read the program header at offset off of file ip. The caller keeps off
/// within what ehdr checked: e_phoff + i * PHENTSIZE, for i below e_phnum.
/// Returns None, with u_error set, if the block could not be read.
pub fn phdr(ip: usize, off: usize) -> Option<Phdr> {
    let bp = first(ip)?;
    let b = b_addr(bp);
    let ph = Phdr {
        p_type: field(b, off, 4),
        p_flags: field(b, off + 4, 4),
        p_offset: field(b, off + 8, 8),
        p_vaddr: field(b, off + 16, 8),
        p_filesz: field(b, off + 32, 8),
        p_memsz: field(b, off + 40, 8),
    };
    brelse(bp);
    Some(ph)
}
