# 007: Memory allocation — `malloc` and `mfree`

**Step:** the kernel knows which physical memory is free and can hand out pages of it. A literal translation of
`sys/ken/malloc.c`.

**Files:** `kernel/src/malloc.rs`, `kernel/src/main.rs`, `kernel/src/mmu.rs`, `kernel/link.ld`.

## The idea

Before a kernel can give a process memory, something must record which memory is in use. This is the kernel's
allocator for *physical* memory. It has nothing to do with the `malloc` a C program calls, which divides up memory
the kernel has already given that program.

## How V6 did it (`sys/ken/malloc.c`)

A **map** is an array of `(size, address)` pairs, each describing one run of free units. The array is sorted by
address and ends at the first pair with size 0. That is the whole data structure: no headers inside the memory
itself, no linked lists.

```
coremap:  (3, 100)  (10, 200)  (0, -)        free: units 100-102 and 200-209
```

- **`malloc(mp, size)`** is **first fit**: walk the array to the first run that is big enough, take the units from
  its front, and return their address. If that empties the run, close the gap by sliding the later entries down.
  Returns 0 if nothing fits, so address 0 can never be handed out.
- **`mfree(mp, size, addr)`** finds where `addr` belongs in the sorted array, then **coalesces**: if the freed
  space touches the run before it, the run after it, or both, they are merged into one entry. Only if it touches
  neither is a new entry inserted, sliding the later ones up.

Coalescing is what keeps the map short. Without it, memory that is all free could still be recorded as hundreds of
small runs, none big enough for a large request.

V6 uses the same two functions for two maps. `coremap` covers main memory in 64-byte units, and `swapmap` covers
the swap device in 512-byte blocks. At boot, `sys/ken/main.c:main` (lines 58–69) discovers memory by touching each
64-byte unit in turn through a segmentation register until one does not respond, and calls `mfree(coremap, 1, i)`
for each. `mfree`'s coalescing turns those thousands of calls into a single entry. Then it prints `mem = `.

## What we do

The translation is line for line. What changed around it:

| V6 | Ours | Why |
|---|---|---|
| Unit of `coremap` is 64 bytes | 4 KiB, one page; an address is a physical page number | The MMU maps whole pages. |
| `swapmap` | None | No swapping. |
| Probe memory until a bus error | Free one range: end of the kernel up to `PHYSTOP` (128 MiB) | Probing does not work on the Pi: memory past the end belongs to the GPU and does not fault. The real size must come from the firmware, which we do not ask yet. |
| Clear every unit at boot (`clearseg`) | Clear a page when it is allocated | Same guarantee (a process never sees another's old data), less work at boot. |
| `mem = ` in tenths of K words | `mem = ` in KiB | Words are not a useful unit here. |
| Pointers into the map (`bp`, `bp-1`) | Indices | Language. |

`link.ld` gains a symbol, `__end`, for the first page boundary after the kernel's BSS and boot stack.

**`SECURITY(V6)`:** nothing checks that the map has room for another entry. `coremap` holds 50 pairs. If memory
fragments into more free runs than that, V6 writes past the end of the array into whatever follows. In Rust the
index is checked, so the kernel panics instead: no longer memory corruption, but still a way to stop the system.
Marked in `malloc.rs`; to be fixed in its own `security:` commit.

## Measurements

Code lines only: `malloc.c` 51, `malloc.rs` 68. The Rust is longer here, entirely from spelling out atomic loads
and stores (`mp[bp].m_size.load(Relaxed)` for `bp->m_size`). This file is the clearest case so far for the
`idiomatic:` pass.

## What was tested

In QEMU, with a temporary self-test in `main` (not committed): four allocations came back adjacent and in order; a
freed hole in the middle was reused first (first fit); after freeing everything in a scrambled order, one
allocation of *all* memory succeeded, which is only possible if every free run coalesced back into one; and a
further allocation returned 0.

The committed kernel prints `mem = 128148` (KiB) in QEMU. **Not tested:** real hardware; the map-overflow case.
There are no host unit tests yet: this is the kind of pure logic `CLAUDE.md` wants tested with `cargo test`, and
doing so needs the kernel split into a library and a binary. Worth its own small step.

## Decisions and open questions

- **Decided here: `PHYSTOP` = 128 MiB**, a placeholder until the kernel asks the firmware for the memory size.
- **Open: host unit tests** (above).
