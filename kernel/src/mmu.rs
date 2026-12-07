//! Memory management: the kernel's page tables.
//!
//! V6: sys/seg.h, and the segment setup in sys/conf/m40.s:start. V6's
//! kernel address space is eight segments described by sixteen registers.
//! Ours is a tree of tables in memory that the CPU walks by itself. See
//! docs/notes/006-mmu.md.

/// Where the kernel lives: kernel virtual address = physical address +
/// KERNBASE. Must match boot.s and link.ld.
pub const KERNBASE: usize = 0xffff_ff80_0000_0000;

/// The size of a page, the unit of memory allocation and mapping.
pub const PGSIZE: usize = 4096;

/// End of the physical memory the kernel hands out: 128 MiB.
///
/// V6 finds the size of memory by touching it until the hardware objects
/// (main.c 58-69). On the Pi the answer has to come from the firmware,
/// which we do not ask yet. All Pi 3 models have far more than this.
pub const PHYSTOP: usize = 128 * 1024 * 1024;

unsafe extern "C" {
    /// The first byte after the kernel, from link.ld. Only its address
    /// means anything.
    safe static __end: u8;
}

/// The physical address of the end of the kernel image, BSS and boot stack.
pub fn end() -> usize {
    &raw const __end as usize - KERNBASE
}

/// The kernel virtual address of a physical address.
pub const fn p2v(pa: usize) -> usize {
    pa + KERNBASE
}

/// One page table at any level: 512 eight-byte entries, exactly one page.
#[repr(C, align(4096))]
pub struct Table([u64; 512]);

// Bits of a page-table entry.

/// Bits 1:0 = 0b01: this entry maps a block of memory directly (2 MiB at
/// level 2). 0b11 would mean "points to the next table"; 0 is "not mapped".
const BLOCK: u64 = 0b01;
/// Bits 4:2: which MAIR_EL1 memory type (boot.s). 1 = device memory.
const ATTR_DEVICE: u64 = 1 << 2;
/// Bits 7:6, access permissions: 0b00 = kernel read/write, user nothing
/// (the default); 0b10 = kernel read-only, user nothing.
const AP_RO: u64 = 0b10 << 6;
/// Bits 9:8: inner shareable, the normal setting for RAM.
const SH_INNER: u64 = 0b11 << 8;
/// Bit 10, access flag. An entry without it faults on first use.
const AF: u64 = 1 << 10;
/// Bit 53: never executable in kernel mode.
const PXN: u64 = 1 << 53;
/// Bit 54: never executable in user mode.
const UXN: u64 = 1 << 54;

// The three kinds of kernel memory. None is both writable and executable.

/// Kernel code and constants: read-only, executable by the kernel.
const TEXT: u64 = BLOCK | AP_RO | SH_INNER | AF | UXN;
/// Kernel data, stacks and free memory: read/write, never executable.
const DATA: u64 = BLOCK | SH_INNER | AF | UXN | PXN;
/// Device registers: read/write, never executable, device memory type.
const DEVICE: u64 = BLOCK | ATTR_DEVICE | AF | UXN | PXN;

/// Size of the memory one level-2 entry maps.
const BLOCK_SIZE: u64 = 2 * 1024 * 1024;
/// The main peripherals start here (physical), in the last 16 MiB of the
/// first gigabyte.
const PERIPHERALS: u64 = 0x3f00_0000;

/// The kernel's level-2 table: the first gigabyte of physical memory in
/// 512 blocks of 2 MiB. boot.s:kl1 points to it.
///
/// V6: the six kernel segments set up in m40.s:start ("4k rw", meaning 4K
/// words each, all read/write), plus segment 7 for the I/O page. V6 had no
/// read-only kernel memory.
#[unsafe(no_mangle)]
static KL2: Table = {
    let mut t = [0; 512];
    let mut i = 0;
    while i < 512 {
        let pa = i as u64 * BLOCK_SIZE;
        t[i] = pa
            | if i == 0 {
                // The kernel's code and constants. link.ld keeps everything
                // writable out of this block.
                TEXT
            } else if pa < PERIPHERALS {
                DATA
            } else {
                DEVICE
            };
        i += 1;
    }
    Table(t)
};

// ---------------------------------------------------------------------------
// User address spaces.
//
// V6: estabur and sureg in sys/ken/main.c, and fubyte/subyte in
// sys/conf/m40.s. See docs/notes/008-user-mode.md.

use core::arch::asm;
use core::sync::atomic::AtomicU8;
use core::sync::atomic::Ordering::Relaxed;

use crate::malloc::{coremap, malloc, mfree};
use crate::user::{u, up};

/// Top of the user stack: the stack occupies the pages just below this
/// address and grows downwards. 1 GiB. (V6: the top of the 64 KB space.)
pub const USTACK: usize = 0x4000_0000;
/// User addresses are below this: 2^39, the size of the low half (TCR_EL1
/// in boot.s).
const USERTOP: usize = 1 << 39;

/// Bits 1:0 = 0b11 at levels 1 and 2: this entry points to the next table.
const TABLE: u64 = 0b11;
/// Bits 1:0 = 0b11 at level 3: this entry maps one 4 KiB page.
const PAGE: u64 = 0b11;
/// Bit 6: user mode may access this page (and so may the kernel).
const AP_USER: u64 = 1 << 6;
/// Bit 7: read-only. (AP_RO above is this bit.)
const AP_RDONLY: u64 = 1 << 7;
/// Bit 11, not global: the mapping belongs to one process, not to all.
const NG: u64 = 1 << 11;
/// Bits 47:12 of an entry: the physical address it points to.
const ADDR: u64 = 0x0000_ffff_ffff_f000;

/// User code and constants: read-only, executable in user mode only.
const UTEXT: u64 = PAGE | AP_USER | AP_RDONLY | SH_INNER | AF | NG | PXN;
/// User data and stack: read/write, never executable.
const UDATA: u64 = PAGE | AP_USER | SH_INNER | AF | NG | UXN | PXN;
/// User constants: read-only, never executable.
const UREAD: u64 = PAGE | AP_USER | AP_RDONLY | SH_INNER | AF | NG | UXN | PXN;

/// Allocate one page of physical memory, cleared to zero. Returns its
/// physical address, or None if there is no memory left.
///
/// V6: malloc(coremap, ...) followed by clearseg (sys/conf/m40.s).
fn palloc() -> Option<usize> {
    let a = malloc(&coremap, 1);
    if a == 0 {
        return None;
    }
    let pa = a * PGSIZE;
    // SAFETY: malloc has just given us sole ownership of this page, and the
    // kernel maps all of RAM read/write at p2v (KL2).
    unsafe { core::ptr::write_bytes(p2v(pa) as *mut u8, 0, PGSIZE) };
    Some(pa)
}

/// Give back a page that palloc returned.
fn pfree(pa: usize) {
    mfree(&coremap, 1, pa / PGSIZE);
}

/// Read entry i of the page-table page at physical address `table`.
fn pte(table: usize, i: usize) -> u64 {
    // SAFETY: every caller passes the physical address of a page-table page
    // that palloc returned, and an index below 512, so this reads inside
    // that page. The kernel maps all of RAM at p2v.
    unsafe { *((p2v(table) + i * 8) as *const u64) }
}

/// Write entry i of the page-table page at physical address `table`.
fn setpte(table: usize, i: usize, e: u64) {
    // SAFETY: as for pte. Nothing else is using the table: the kernel does
    // not run two things at once, and interrupt handlers do not touch page
    // tables.
    unsafe { *((p2v(table) + i * 8) as *mut u64) = e }
}

/// The physical address a page-table entry points to.
fn addr(e: u64) -> usize {
    (e & ADDR) as usize
}

/// Find the level-3 table that covers user address va, in the page table
/// whose level-1 table is at physical address l1. If `alloc`, create the
/// tables on the way down that do not exist yet. Returns None if one is
/// missing and could not be, or was not to be, created.
///
/// This is in software what the CPU does on every memory access.
fn walk(l1: usize, va: usize, alloc: bool) -> Option<usize> {
    let mut table = l1;
    // Level 1 is indexed by bits 38:30 of the address, level 2 by 29:21.
    for shift in [30, 21] {
        let i = (va >> shift) & 511;
        if pte(table, i) & 1 == 0 {
            if !alloc {
                return None;
            }
            setpte(table, i, palloc()? as u64 | TABLE);
        }
        table = addr(pte(table, i));
    }
    Some(table)
}

/// Map one new, cleared page at user address va with the given entry bits.
/// Returns the page's physical address, or None if memory ran out or there
/// is a page at va already.
fn mappage(l1: usize, va: usize, bits: u64) -> Option<usize> {
    let l3 = walk(l1, va, true)?;
    // Level 3 is indexed by bits 20:12.
    let i = (va >> 12) & 511;
    if pte(l3, i) & 1 != 0 {
        return None;
    }
    let pa = palloc()?;
    setpte(l3, i, pa as u64 | bits);
    Some(pa)
}

/// Make a user address space with nothing in it but ns pages of stack below
/// USTACK. Returns its level-1 table, or None if there is not enough
/// memory.
pub fn newvm(ns: usize) -> Option<usize> {
    let l1 = palloc()?;
    for i in 1..=ns {
        if mappage(l1, USTACK - i * PGSIZE, UDATA).is_none() {
            freevm(l1);
            return None;
        }
    }
    Some(l1)
}

/// Add n bytes of cleared memory at address va, which must be the start of
/// a page, to the address space l1. The pages are writable and not
/// executable: exec fills them and then calls protect. Returns false if
/// memory ran out; the caller frees the address space.
///
/// V6: expand, which changes the size of the process's one piece of
/// memory, and clearseg (sys/ken/sys1.c:exec, "allocate and clear core").
pub fn mapvm(l1: usize, va: usize, n: usize) -> bool {
    for a in (va..va + n).step_by(PGSIZE) {
        if mappage(l1, a, UDATA).is_none() {
            return false;
        }
    }
    true
}

/// Set what a user program may do with the n bytes of address space l1 at
/// address va: execute them, write them, or neither. Never both: a page
/// that can be written and then executed is how injected code gets run.
/// Not for the address space the MMU is using, whose cached translations
/// would need to be forgotten.
///
/// V6: the second estabur in exec, which sets the real protections of the
/// segments once they have been filled.
pub fn protect(l1: usize, va: usize, n: usize, write: bool, exec: bool) {
    let bits = if exec {
        UTEXT
    } else if write {
        UDATA
    } else {
        UREAD
    };
    for a in (va..va + n).step_by(PGSIZE) {
        if let Some(l3) = walk(l1, a, false) {
            let i = (a >> 12) & 511;
            setpte(l3, i, pte(l3, i) & ADDR | bits);
        }
    }
}

/// Give process p a new user address space: `text` at address 0, read-only
/// and executable, and ns pages of stack below USTACK. Returns false, and
/// leaves the process with no user memory, if there is not enough memory.
///
/// V6: sys/ken/main.c:estabur(nt, nd, ns, sep), which computes the
/// segmentation register values for a text, data and stack of the given
/// sizes. The V6 callers allocate the memory separately (expand) and fill
/// it separately (copyout, or exec reading the file); here that is all one
/// step. There is no data segment yet (user/link.ld).
pub fn estabur(p: usize, text: &[u8], ns: usize) -> bool {
    let Some(l1) = newvm(ns) else {
        return false;
    };
    for (i, chunk) in text.chunks(PGSIZE).enumerate() {
        let Some(pa) = mappage(l1, i * PGSIZE, UTEXT) else {
            freevm(l1);
            return false;
        };
        // SAFETY: mappage has just allocated the page at pa for us, and
        // chunk is at most one page long.
        unsafe { core::ptr::copy_nonoverlapping(chunk.as_ptr(), p2v(pa) as *mut u8, chunk.len()) };
    }
    up(p).u_pgtbl.store(l1, Relaxed);
    true
}

/// Make a copy of the user address space whose level-1 table is at l1:
/// new tables and new pages with the same contents and permissions.
/// Returns the new level-1 table, or None if there is not enough memory.
/// An l1 of 0 (no user memory) copies to 0.
///
/// V6: the loop "while(n--) copyseg(a1++, a2++);" in
/// sys/ken/slp.c:newproc, which copies the parent's whole image, 64 bytes
/// at a time, into the memory allocated for the child. V6 does not copy
/// the program text: processes running the same program share one copy
/// (text.h). We copy everything.
pub fn copyvm(l1: usize) -> Option<usize> {
    if l1 == 0 {
        return Some(0);
    }
    let new = palloc()?;
    for i in 0..512 {
        if pte(l1, i) & 1 == 0 {
            continue;
        }
        let l2 = addr(pte(l1, i));
        for j in 0..512 {
            if pte(l2, j) & 1 == 0 {
                continue;
            }
            let l3 = addr(pte(l2, j));
            for k in 0..512 {
                let e = pte(l3, k);
                if e & 1 == 0 {
                    continue;
                }
                let va = (i << 30) | (j << 21) | (k << 12);
                let Some(pa) = mappage(new, va, e & !ADDR) else {
                    freevm(new);
                    return None;
                };
                // SAFETY: addr(e) is a page of the address space being
                // copied and pa is the page just allocated for the copy;
                // both are whole pages, and they are different pages.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        p2v(addr(e)) as *const u8,
                        p2v(pa) as *mut u8,
                        PGSIZE,
                    )
                };
            }
        }
    }
    Some(new)
}

/// Free a user address space: every page it maps, and its tables. The
/// caller must make sure it is not the one loaded in the MMU (sureg).
///
/// V6: "mfree(coremap, q->p_size, q->p_addr);" in sys/ken/sys1.c:exit. A
/// V6 process is one contiguous piece of memory, so one call frees it.
pub fn freevm(l1: usize) {
    if l1 == 0 {
        return;
    }
    for i in 0..512 {
        if pte(l1, i) & 1 == 0 {
            continue;
        }
        let l2 = addr(pte(l1, i));
        for j in 0..512 {
            if pte(l2, j) & 1 == 0 {
                continue;
            }
            let l3 = addr(pte(l2, j));
            for k in 0..512 {
                if pte(l3, k) & 1 != 0 {
                    pfree(addr(pte(l3, k)));
                }
            }
            pfree(l3);
        }
        pfree(l2);
    }
    pfree(l1);
}

/// Load the user hardware segmentation registers from the software
/// prototype: make the running process's user memory the current user
/// memory.
///
/// V6: sys/ken/main.c:sureg, which copies sixteen values from the u area to
/// the segmentation registers. We load one register with the address of the
/// process's page table.
///
/// Also called from vectors.s:forkret, when a new process first runs.
#[unsafe(no_mangle)]
pub extern "C" fn sureg() {
    let l1 = u().u_pgtbl.load(Relaxed);
    // SAFETY: l1 is either 0 or the level-1 table built by estabur for this
    // process. Changing TTBR0 and TCR_EL1.EPD0 changes only what low (user)
    // addresses mean; the kernel runs entirely in the high half.
    unsafe {
        let mut tcr: u64;
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
        if l1 == 0 {
            tcr |= 1 << 7; // EPD0: no user memory, every low address faults
        } else {
            tcr &= !(1 << 7);
            asm!("msr ttbr0_el1, {}", in(reg) l1, options(nomem, nostack, preserves_flags));
        }
        asm!("msr tcr_el1, {}", in(reg) tcr, options(nomem, nostack, preserves_flags));
        // Forget cached translations: they belong to the previous process.
        asm!(
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "isb",
            options(nomem, nostack, preserves_flags)
        );
    }
}

/// Check that the running process may access user address va (for writing,
/// if `write`), and return the kernel address of the same byte.
fn uaddr(va: usize, write: bool) -> Option<usize> {
    let l1 = u().u_pgtbl.load(Relaxed);
    if l1 == 0 || va >= USERTOP {
        return None;
    }
    let e = pte(walk(l1, va, false)?, (va >> 12) & 511);
    if e & 1 == 0 || e & AP_USER == 0 || (write && e & AP_RDONLY != 0) {
        return None;
    }
    Some(p2v((e & ADDR) as usize) + va % PGSIZE)
}

/// Fetch a byte from user address va. Returns -1 if the user program may
/// not read that address.
///
/// V6: sys/conf/m40.s:_fubyte. V6 simply tries the access with a "move from
/// previous space" instruction and catches the fault if there is one
/// (nofault). We look the address up in the process's page table first, and
/// then read the byte through the kernel's own mapping of that page.
pub fn fubyte(va: usize) -> i32 {
    match uaddr(va, false) {
        // SAFETY: uaddr checked that this is a mapped user page.
        Some(ka) => unsafe { *(ka as *const u8) as i32 },
        None => -1,
    }
}

/// Store byte c at user address va. Returns -1 if the user program may not
/// write that address, else 0.
///
/// V6: sys/conf/m40.s:_subyte.
pub fn subyte(va: usize, c: u8) -> i32 {
    match uaddr(va, true) {
        // SAFETY: uaddr checked that this is a mapped, writable user page.
        Some(ka) => {
            unsafe { *(ka as *mut u8) = c };
            0
        }
        None => -1,
    }
}

/// Copy from.len() bytes from the kernel to user address to. Returns true
/// if the user program may not write some part of that; bytes before the
/// bad one will have been copied.
///
/// V6: sys/conf/m40.s:_copyout, which copies words and catches the fault.
/// Ours checks each byte's address as subyte does.
pub fn copyout(from: &[AtomicU8], to: usize) -> bool {
    for (i, b) in from.iter().enumerate() {
        if subyte(to.wrapping_add(i), b.load(Relaxed)) < 0 {
            return true;
        }
    }
    false
}

/// Copy to.len() bytes from user address from into the kernel. Returns true
/// if the user program may not read some part of that.
///
/// V6: sys/conf/m40.s:_copyin.
pub fn copyin(from: usize, to: &[AtomicU8]) -> bool {
    for (i, b) in to.iter().enumerate() {
        let c = fubyte(from.wrapping_add(i));
        if c < 0 {
            return true;
        }
        b.store(c as u8, Relaxed);
    }
    false
}

/// Fetch a word from user address va: 8 bytes, where V6's is 2. Returns
/// None if the user program may not read that address.
///
/// V6: sys/conf/m40.s:_fuword, which returns -1 for a bad address, and so
/// cannot be told from a word that really is -1.
pub fn fuword(va: usize) -> Option<usize> {
    let mut w = 0;
    for i in 0..8 {
        let c = fubyte(va.wrapping_add(i));
        if c < 0 {
            return None;
        }
        w |= (c as usize) << (8 * i);
    }
    Some(w)
}

/// Store word w at user address va. Returns -1 if the user program may not
/// write that address, else 0.
///
/// V6: sys/conf/m40.s:_suword.
pub fn suword(va: usize, w: usize) -> i32 {
    for i in 0..8 {
        if subyte(va.wrapping_add(i), (w >> (8 * i)) as u8) < 0 {
            return -1;
        }
    }
    0
}
