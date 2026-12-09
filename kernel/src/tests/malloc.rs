//! Tests of malloc.rs, the allocator of physical memory.
//!
//! malloc and mfree work on any map they are given, so most of these use a
//! small map of their own and leave the kernel's coremap alone. A map's
//! entries are private to malloc.rs. What is in one is found out the way
//! the rest of the kernel has to: by what malloc returns.

use super::*;
use crate::malloc::Map;

/// A map of N entries with nothing in it, as coremap is before main frees
/// memory into it.
fn map<const N: usize>() -> [Map; N] {
    // SAFETY: a Map is two atomic integers, and an atomic integer whose
    // bytes are all zero is a valid one, holding 0.
    unsafe { core::mem::zeroed() }
}

#[test]
fn allocations_are_first_fit_and_adjacent() {
    let m: [Map; 10] = map();
    mfree(&m, 100, 1000);
    // Each comes from the front of the one free run.
    assert_eq!(malloc(&m, 10), 1000);
    assert_eq!(malloc(&m, 20), 1010);
    assert_eq!(malloc(&m, 5), 1030);
    assert_eq!(malloc(&m, 1), 1035);
    // A hole lower down is used first, for as long as the request fits.
    mfree(&m, 20, 1010);
    assert_eq!(malloc(&m, 8), 1010);
    assert_eq!(malloc(&m, 13), 1036, "13 do not fit in the 12 left");
    assert_eq!(malloc(&m, 12), 1018);
    assert_eq!(malloc(&m, 1), 1049, "the hole is used up");
}

#[test]
fn nothing_fits_returns_0() {
    let m: [Map; 10] = map();
    assert_eq!(malloc(&m, 1), 0, "an empty map");
    mfree(&m, 8, 40);
    assert_eq!(malloc(&m, 9), 0);
    assert_eq!(malloc(&m, 8), 40, "exactly what there is");
    assert_eq!(malloc(&m, 1), 0);
}

/// The four cases of mfree: what is freed touches no free run, the one
/// below it, the one above it, or both. Whether runs have been joined is
/// seen by asking for more than either holds alone.
#[test]
fn freed_space_joins_its_neighbours() {
    // Neither: two runs of 10 stay two runs.
    let m: [Map; 10] = map();
    mfree(&m, 10, 1000);
    mfree(&m, 10, 1020);
    assert_eq!(malloc(&m, 11), 0);
    assert_eq!(malloc(&m, 10), 1000);
    assert_eq!(malloc(&m, 10), 1020);

    // The run below.
    let m: [Map; 10] = map();
    mfree(&m, 10, 1000);
    mfree(&m, 10, 1010);
    assert_eq!(malloc(&m, 20), 1000);
    assert_eq!(malloc(&m, 1), 0);

    // The run above.
    let m: [Map; 10] = map();
    mfree(&m, 10, 1010);
    mfree(&m, 10, 1000);
    assert_eq!(malloc(&m, 20), 1000);
    assert_eq!(malloc(&m, 1), 0);

    // Both: the hole between two runs is filled, and the three become one.
    let m: [Map; 10] = map();
    mfree(&m, 10, 1000);
    mfree(&m, 10, 1020);
    mfree(&m, 10, 1040);
    mfree(&m, 10, 1010);
    assert_eq!(malloc(&m, 30), 1000);
    // The run that was after them has moved down the map, and is intact.
    assert_eq!(malloc(&m, 10), 1040);
    assert_eq!(malloc(&m, 1), 0);
}

#[test]
fn freeing_everything_in_any_order_gives_back_one_piece() {
    let m: [Map; 10] = map();
    mfree(&m, 64, 512);
    let got: Vec<usize> = (0..64).map(|_| malloc(&m, 1)).collect();
    assert_eq!(got, (512..576).collect::<Vec<_>>());
    assert_eq!(malloc(&m, 1), 0);
    // An order that makes many separate runs before they start to join.
    for i in (0..64)
        .step_by(8)
        .chain((0..64).filter(|i| i % 8 != 0).rev())
    {
        mfree(&m, 1, got[i]);
    }
    assert_eq!(malloc(&m, 64), 512, "every free run joined up again");
}

/// BUG (V6's, marked SECURITY(V6) in malloc.rs): nothing checks that the
/// map has room for another run. A map of N entries holds N-1 separate
/// runs and the entry of size 0 that ends the list. One run more
/// overwrites that entry, and the next search that reaches the end of the
/// list goes past the end of the array: memory beyond it in V6, an index
/// out of range and so a kernel panic here. coremap has 50 entries, so
/// memory in 50 separate free pieces does it.
#[test]
fn bug_a_full_map_loses_its_end_marker() {
    let _k = kernel();
    let m: [Map; 4] = map();
    for a in [10, 20, 30] {
        mfree(&m, 1, a);
    }
    // Full, and still correct.
    assert_eq!(malloc(&m, 2), 0);
    // A fourth run.
    mfree(&m, 1, 40);
    let end = run(|| malloc(&m, 2));
    let Outcome::Panicked(msg) = end else {
        panic!("{end:?}");
    };
    assert!(msg.contains("index out of bounds"), "{msg}");
}

#[test]
fn coremap_holds_the_memory_main_freed_less_what_process_1_has() {
    let _k = kernel();
    let l1 = u().u_pgtbl.load(Relaxed);
    let (mapped, tables) = pages(l1);
    let all = (crate::mmu::PHYSTOP - crate::machine::end()) / PGSIZE;
    assert_eq!(free_pages(), all - mapped.len() - tables);
    // Pages come out lowest first and next to each other, and go back.
    let a = malloc(&coremap, 3);
    assert_eq!(malloc(&coremap, 1), a + 3);
    mfree(&coremap, 3, a);
    mfree(&coremap, 1, a + 3);
}
