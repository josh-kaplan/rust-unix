//! Tests of mmu.rs: building user address spaces, and the kernel's reading
//! and writing of user memory.
//!
//! There is no MMU here to obey the page tables. `translate` and `pages`
//! (tests/mod.rs) read them in its place, and say what the hardware would
//! allow.

use core::sync::atomic::AtomicU8;

use super::*;
use crate::mmu::{
    KERNBASE, copyin, copyout, copyvm, estabur, freevm, fubyte, fuword, mapvm, newvm, protect,
    subyte, suword,
};
use crate::param::NPROC;
use crate::user::up;

/// Make the address space at l1 the running process's, as exec does while
/// it builds a new image, so that user addresses mean addresses in it.
/// Returns the one it had.
fn install(l1: usize) -> usize {
    u().u_pgtbl.swap(l1, Relaxed)
}

/// The addresses of the pages mapped in the address space at l1.
fn mapped(l1: usize) -> Vec<usize> {
    pages(l1).0.iter().map(|&(va, _)| va).collect()
}

#[test]
fn a_new_address_space_is_a_stack_of_cleared_pages() {
    let _k = kernel();
    let free = free_pages();

    // Dirty the pages the next address space will be given.
    let l1 = newvm(2).unwrap();
    let old = install(l1);
    poke(USTACK - 2 * PGSIZE, &[0xff; 2 * PGSIZE]);
    install(old);
    freevm(l1);

    let l1 = newvm(2).unwrap();
    assert_eq!(mapped(l1), [USTACK - 2 * PGSIZE, USTACK - PGSIZE]);
    let (stack, tables) = pages(l1);
    for (va, p) in stack {
        assert!(p.user && p.write && !p.exec && !p.kexec, "{va:#x}: {p:?}");
    }
    // A table at each of the three levels, and the two pages.
    assert_eq!(tables, 3);
    assert_eq!(free_pages(), free - 5);
    let old = install(l1);
    assert_eq!(peek(USTACK - 2 * PGSIZE, 2 * PGSIZE), vec![0; 2 * PGSIZE]);
    install(old);

    freevm(l1);
    assert_eq!(free_pages(), free);
}

#[test]
fn mapvm_adds_writable_pages_and_protect_says_what_they_are_for() {
    let _k = kernel();
    let l1 = newvm(1).unwrap();
    assert!(mapvm(l1, 0x1000, 3 * PGSIZE));
    // The size is in bytes: one byte takes a page, a page and a byte two.
    assert!(mapvm(l1, 0x10000, 1));
    assert!(mapvm(l1, 0x20000, PGSIZE + 1));
    assert_eq!(
        mapped(l1),
        [
            0x1000,
            0x2000,
            0x3000,
            0x10000,
            0x20000,
            0x21000,
            USTACK - PGSIZE
        ]
    );
    for (va, p) in pages(l1).0 {
        assert!(p.user && p.write && !p.exec && !p.kexec, "{va:#x}: {p:?}");
    }

    let before = translate(l1, 0x1000).unwrap();
    protect(l1, 0x1000, PGSIZE, false, true);
    protect(l1, 0x2000, PGSIZE, false, false);
    protect(l1, 0x3000, PGSIZE, true, false);
    let text = translate(l1, 0x1000).unwrap();
    let constants = translate(l1, 0x2000).unwrap();
    let data = translate(l1, 0x3000).unwrap();
    assert_eq!((text.write, text.exec), (false, true));
    assert_eq!((constants.write, constants.exec), (false, false));
    assert_eq!((data.write, data.exec), (true, false));
    assert_eq!(text.pa, before.pa, "the same page, with new permissions");

    // Asked for both, protect gives a page that can be executed and not
    // written.
    protect(l1, 0x10000, PGSIZE, true, true);
    let both = translate(l1, 0x10000).unwrap();
    assert_eq!((both.write, both.exec), (false, true));

    // A page cannot be mapped where there is one already.
    assert!(!mapvm(l1, 0x3000, PGSIZE));
    assert_wx(l1);
    freevm(l1);
}

/// BUG: protect, given an address that has no page, makes one there out of
/// physical page 0, which the user program can then read, and write if
/// that was the protection asked for. It happens when the level-3 table
/// for the address exists (because some other page nearby is mapped):
/// protect keeps "the address in the entry", which for an empty entry is
/// 0, and adds the bits that make an entry valid. The memory at physical
/// address 0 is not the allocator's and no process should be given it.
///
/// Nothing reaches this today: exec only calls protect on the pages mapvm
/// has just mapped. Reported in docs/notes/027-host-tests.md.
#[test]
fn bug_protect_makes_a_page_out_of_physical_address_0() {
    let _k = kernel();
    let l1 = newvm(1).unwrap();
    assert!(mapvm(l1, 0x1000, PGSIZE));
    // No page here, in the level-3 table that 0x1000 is in.
    assert_eq!(translate(l1, 0x40000), None);
    protect(l1, 0x40000, PGSIZE, true, false);
    let p = translate(l1, 0x40000).expect("this should be None");
    assert_eq!(p.pa, 0);
    assert!(p.user && p.write);
    // Where the level-3 table does not exist either, protect is right,
    // and does nothing.
    protect(l1, 0x20_0000, PGSIZE, true, false);
    assert_eq!(translate(l1, 0x20_0000), None);

    // Take the entry out again by hand. freevm would hand physical page
    // 0 to the allocator, which never had it.
    let l2 = (entry(l1, 0) & ADDR) as usize;
    let l3 = (entry(l2, 0) & ADDR) as usize;
    // SAFETY: l3 is the level-3 table of this address space, inside the
    // stand-in for physical memory, and 0x40 is the index of 0x40000.
    unsafe { *((p2v(l3) + 8 * 0x40) as *mut u64) = 0 };
    assert_eq!(translate(l1, 0x40000), None);
    freevm(l1);
}

#[test]
fn the_kernel_reaches_user_memory_only_where_the_user_program_may() {
    let _k = kernel();
    let l1 = newvm(1).unwrap();
    assert!(mapvm(l1, 0x1000, 2 * PGSIZE));
    protect(l1, 0x2000, PGSIZE, false, false);
    let old = install(l1);

    // A page the program may write.
    assert_eq!(subyte(0x1000, 0x5a), 0);
    assert_eq!(fubyte(0x1000), 0x5a);
    assert_eq!(peek(0x1000, 1), [0x5a]);
    // A byte of 0377 is 255. Only a bad address is -1.
    assert_eq!(subyte(0x1fff, 0xff), 0);
    assert_eq!(fubyte(0x1fff), 255);

    // A page it may only read.
    poke(0x2000, b"r");
    assert_eq!(fubyte(0x2000), b'r' as i32);
    assert_eq!(subyte(0x2000, b'w'), -1);
    assert_eq!(peek(0x2000, 1), b"r");

    // No page: next to the mapped ones, at address 0, and where there is
    // not even a table.
    for va in [0, 0xfff, 0x3000, 0x20_0000, 0x8000_0000, USTACK] {
        assert_eq!(fubyte(va), -1, "{va:#x}");
        assert_eq!(subyte(va, 1), -1, "{va:#x}");
    }

    // Kernel addresses: everything from the end of the user half up.
    for va in [1 << 39, KERNBASE, KERNBASE + 0x8_0000, usize::MAX] {
        assert_eq!(fubyte(va), -1, "{va:#x}");
        assert_eq!(subyte(va, 1), -1, "{va:#x}");
    }

    // A process with no user memory at all, as process 0 is.
    install(0);
    assert_eq!(fubyte(0x1000), -1);
    assert_eq!(subyte(0x1000, 1), -1);

    install(old);
    freevm(l1);
}

#[test]
fn words_and_blocks_of_user_memory_stop_at_the_first_bad_byte() {
    let _k = kernel();
    // Three pages: writable, read-only, and none.
    let l1 = newvm(1).unwrap();
    assert!(mapvm(l1, 0x1000, 2 * PGSIZE));
    protect(l1, 0x2000, PGSIZE, false, false);
    let old = install(l1);

    // A word is eight bytes, least significant first.
    assert_eq!(suword(0x1008, 0x0123_4567_89ab_cdef), 0);
    assert_eq!(
        peek(0x1008, 8),
        [0xef, 0xcd, 0xab, 0x89, 0x67, 0x45, 0x23, 0x01]
    );
    assert_eq!(fuword(0x1008), Some(0x0123_4567_89ab_cdef));
    // A word of all ones is not mistaken for an error, as it is in V6.
    assert_eq!(suword(0x1010, usize::MAX), 0);
    assert_eq!(fuword(0x1010), Some(usize::MAX));

    // A word that starts in the writable page and ends in the read-only
    // one can be read. Writing it fails, after the bytes in the first page
    // have been written.
    poke(0x1ffc, &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(fuword(0x1ffc), Some(0x0807_0605_0403_0201));
    assert_eq!(suword(0x1ffc, 0), -1);
    assert_eq!(peek(0x1ffc, 8), [0, 0, 0, 0, 5, 6, 7, 8]);
    // One that runs off the end of the mapped pages cannot be read.
    assert_eq!(fuword(0x2ffc), None);
    assert_eq!(suword(0x2ffc, 0), -1);
    // Nor one at the very top of the address space, where the address of
    // its last bytes wraps round to 0.
    assert_eq!(fuword(usize::MAX - 3), None);
    assert_eq!(suword(usize::MAX - 3, 0), -1);

    // copyout and copyin return true for a bad address. The bytes before
    // the bad one have been copied.
    let k = [1, 2, 3, 4, 5, 6].map(AtomicU8::new);
    assert!(!copyout(&k, 0x1100));
    assert_eq!(peek(0x1100, 6), [1, 2, 3, 4, 5, 6]);
    poke(0x1ffd, &[0; 3]);
    assert!(
        copyout(&k, 0x1ffd),
        "the last three are for a read-only page"
    );
    assert_eq!(peek(0x1ffd, 3), [1, 2, 3]);
    assert_eq!(peek(0x2000, 3), [5, 6, 7], "which is as it was");
    assert!(copyout(&k, usize::MAX - 2));

    let k = [0, 0, 0, 0].map(AtomicU8::new);
    assert!(!copyin(0x1100, &k));
    assert_eq!(k.each_ref().map(|b| b.load(Relaxed)), [1, 2, 3, 4]);
    poke(0x2ffe, &[8, 9]);
    assert!(copyin(0x2ffe, &k), "only two bytes are mapped");
    assert_eq!(k.each_ref().map(|b| b.load(Relaxed)), [8, 9, 3, 4]);
    assert!(copyin(usize::MAX - 2, &k));

    install(old);
    freevm(l1);
}

#[test]
fn copyvm_copies_contents_and_permissions_into_pages_of_its_own() {
    let _k = kernel();
    // What a program looks like: code, constants, data and a stack.
    let l1 = newvm(2).unwrap();
    assert!(mapvm(l1, 0x1000, 3 * PGSIZE));
    let old = install(l1);
    let contents = [
        (0x1000, "code"),
        (0x2000, "constants"),
        (0x3000, "data"),
        (USTACK - 5, "stack"),
    ];
    for (va, s) in contents {
        poke(va, s.as_bytes());
    }
    protect(l1, 0x1000, PGSIZE, false, true);
    protect(l1, 0x2000, PGSIZE, false, false);

    let free = free_pages();
    let copy = copyvm(l1).unwrap();
    let (a, ta) = pages(l1);
    let (b, tb) = pages(copy);
    assert_eq!(free_pages(), free - a.len() - ta);
    assert_eq!((b.len(), tb), (a.len(), ta));
    for (&(va, p), &(vb, q)) in a.iter().zip(&b) {
        assert_eq!(va, vb);
        assert_eq!(
            (p.user, p.write, p.exec, p.kexec),
            (q.user, q.write, q.exec, q.kexec),
            "{va:#x}"
        );
        assert_ne!(p.pa, q.pa, "{va:#x} is a page of the copy's own");
    }
    assert_wx(copy);

    // The same contents, and writing one does not change the other.
    install(copy);
    for (va, s) in contents {
        assert_eq!(peek(va, s.len()), s.as_bytes(), "{va:#x}");
    }
    poke(0x3000, b"DATA");
    install(l1);
    assert_eq!(peek(0x3000, 4), b"data");

    // A process with no user memory copies to another with none.
    assert_eq!(copyvm(0), Some(0));

    install(old);
    freevm(copy);
    freevm(l1);
}

#[test]
fn freevm_gives_back_every_page_and_every_table() {
    let _k = kernel();
    let free = free_pages();
    // Pages far enough apart to need a table each at level 3, and one
    // that needs its own at level 2.
    let l1 = newvm(1).unwrap();
    for va in [0x1000, 0x20_0000, 0x8000_0000] {
        assert!(mapvm(l1, va, PGSIZE));
    }
    let (mapped, tables) = pages(l1);
    assert_eq!((mapped.len(), tables), (4, 7));
    assert_eq!(free_pages(), free - 11);
    freevm(l1);
    assert_eq!(free_pages(), free);
    // Freeing no address space is allowed, and does nothing.
    freevm(0);
    assert_eq!(free_pages(), free);
}

#[test]
fn running_out_of_memory_is_reported_and_loses_nothing() {
    let _k = kernel();
    // Take all the free memory but ten pages. (It is one piece.)
    let free = free_pages();
    let hog = malloc(&coremap, free - 10);
    assert_ne!(hog, 0);

    // A stack of 8 pages needs 11 with its tables.
    assert_eq!(newvm(8), None);
    assert_eq!(free_pages(), 10, "what it had taken is given back");
    // estabur fails the same way, and leaves the process as it was.
    let p = NPROC - 1;
    assert!(!estabur(p, &[0; PGSIZE], 8));
    assert_eq!(up(p).u_pgtbl.load(Relaxed), 0);
    assert_eq!(free_pages(), 10);

    // One of 3 pages needs 6, which leaves 4.
    let l1 = newvm(3).unwrap();
    assert_eq!(copyvm(l1), None, "a copy needs 6 too");
    assert_eq!(free_pages(), 4);
    // 4 more pages need a table as well. mapvm says so, and leaves what it
    // did map for the caller to free with the rest.
    assert!(!mapvm(l1, 0x1000, 4 * PGSIZE));
    assert_eq!(free_pages(), 0);
    freevm(l1);
    assert_eq!(free_pages(), 10);

    mfree(&coremap, free - 10, hog);
}

#[test]
fn estabur_gives_a_process_its_text_and_a_stack() {
    let _k = kernel();
    // An unused slot of the process table stands for the new process.
    let p = NPROC - 1;
    assert_eq!(proc[p].p_stat.load(Relaxed), 0);
    // Text of a page and a bit.
    let text: Vec<u8> = (0..5000).map(|i| (i % 251) as u8).collect();
    assert!(estabur(p, &text, 2));
    let l1 = up(p).u_pgtbl.load(Relaxed);

    assert_eq!(
        mapped(l1),
        [0, 0x1000, USTACK - 2 * PGSIZE, USTACK - PGSIZE]
    );
    for (va, pg) in pages(l1).0 {
        let is_text = va < USTACK - 2 * PGSIZE;
        assert_eq!((pg.write, pg.exec), (!is_text, is_text), "{va:#x}");
    }
    assert_wx(l1);
    let old = install(l1);
    assert_eq!(peek(0, 5000), text);
    assert_eq!(peek(5000, 2 * PGSIZE - 5000), vec![0; 2 * PGSIZE - 5000]);
    install(old);

    freevm(up(p).u_pgtbl.swap(0, Relaxed));
}

unsafe extern "C" {
    /// The kernel's own level-2 table (mmu.rs:KL2), found the way boot.s
    /// finds it: by its name.
    safe static KL2: [u64; 512];
}

/// The kernel maps the first gigabyte of physical memory for itself in 512
/// blocks of 2 MiB. Nothing reads this table in a test, but its contents
/// are the same constant the Pi's MMU is given.
#[test]
fn the_kernels_own_memory_is_never_both_writable_and_executable() {
    for (i, &e) in KL2.iter().enumerate() {
        assert_eq!(e & 3, 1, "entry {i} maps a block");
        assert_eq!((e & ADDR) as usize, i << 21, "at its own address");
        let p = page(e);
        assert!(!p.user, "entry {i}: user programs cannot reach it");
        assert!(!p.exec, "entry {i}: nor execute it");
        // Only the first block, the kernel's code and constants, can be
        // executed, and it cannot be written.
        assert_eq!((p.write, p.kexec), (i != 0, i == 0), "entry {i}");
    }
}
