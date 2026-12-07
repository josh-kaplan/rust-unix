//! The memory allocator: who owns which pages of physical memory.
//!
//! V6: sys/ken/malloc.c. A literal translation.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::param::CMAPSIZ;

/// Structure of the coremap array. Consists of non-zero count and base
/// address of that many contiguous units. The addresses are increasing and
/// the list is terminated with the first zero count.
///
/// The coremap unit is one 4 KiB page, and an address is a physical page
/// number. (V6's unit is 64 bytes. V6 has a second map, swapmap, for the
/// swap device; we do not swap.)
///
/// V6: sys/ken/malloc.c:struct map.
pub struct Map {
    m_size: AtomicUsize,
    m_addr: AtomicUsize,
}

/// space for core allocation
///
/// V6: sys/systm.h:coremap, declared there as CMAPSIZ ints and used as
/// CMAPSIZ/2 of these pairs.
pub static coremap: [Map; CMAPSIZ / 2] = [const {
    Map {
        m_size: AtomicUsize::new(0),
        m_addr: AtomicUsize::new(0),
    }
}; CMAPSIZ / 2];

/// Allocate size units from the given map. Return the base of the allocated
/// space. Algorithm is first fit.
///
/// V6: sys/ken/malloc.c:malloc. Returns 0 when nothing fits.
pub fn malloc(mp: &[Map], size: usize) -> usize {
    let mut bp = 0;
    while mp[bp].m_size.load(Relaxed) != 0 {
        if mp[bp].m_size.load(Relaxed) >= size {
            let a = mp[bp].m_addr.load(Relaxed);
            mp[bp].m_addr.fetch_add(size, Relaxed);
            if mp[bp].m_size.fetch_sub(size, Relaxed) - size == 0 {
                loop {
                    bp += 1;
                    mp[bp - 1]
                        .m_addr
                        .store(mp[bp].m_addr.load(Relaxed), Relaxed);
                    let t = mp[bp].m_size.load(Relaxed);
                    mp[bp - 1].m_size.store(t, Relaxed);
                    if t == 0 {
                        break;
                    }
                }
            }
            return a;
        }
        bp += 1;
    }
    0
}

/// Free the previously allocated space aa of size units into the specified
/// map. Sort aa into map and combine on one or both ends if possible.
///
/// V6: sys/ken/malloc.c:mfree.
// SECURITY(V6): nothing checks that the map has room. If memory becomes
// fragmented into more pieces than the map has entries, V6 writes past the
// end of the array. Here the index is bounds-checked, so the kernel panics
// instead of corrupting memory. Neither is acceptable in the end.
pub fn mfree(mp: &[Map], mut size: usize, aa: usize) {
    let mut a = aa;
    let mut bp = 0;
    while mp[bp].m_addr.load(Relaxed) <= a && mp[bp].m_size.load(Relaxed) != 0 {
        bp += 1;
    }
    if bp > 0 && mp[bp - 1].m_addr.load(Relaxed) + mp[bp - 1].m_size.load(Relaxed) == a {
        mp[bp - 1].m_size.fetch_add(size, Relaxed);
        if a + size == mp[bp].m_addr.load(Relaxed) {
            mp[bp - 1]
                .m_size
                .fetch_add(mp[bp].m_size.load(Relaxed), Relaxed);
            while mp[bp].m_size.load(Relaxed) != 0 {
                bp += 1;
                mp[bp - 1]
                    .m_addr
                    .store(mp[bp].m_addr.load(Relaxed), Relaxed);
                mp[bp - 1]
                    .m_size
                    .store(mp[bp].m_size.load(Relaxed), Relaxed);
            }
        }
    } else if a + size == mp[bp].m_addr.load(Relaxed) && mp[bp].m_size.load(Relaxed) != 0 {
        mp[bp].m_addr.fetch_sub(size, Relaxed);
        mp[bp].m_size.fetch_add(size, Relaxed);
    } else if size != 0 {
        loop {
            let mut t = mp[bp].m_addr.load(Relaxed);
            mp[bp].m_addr.store(a, Relaxed);
            a = t;
            t = mp[bp].m_size.load(Relaxed);
            mp[bp].m_size.store(size, Relaxed);
            bp += 1;
            size = t;
            if size == 0 {
                break;
            }
        }
    }
}
