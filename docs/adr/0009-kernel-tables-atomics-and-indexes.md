# ADR-0009: Kernel tables are statics of atomics, named by index

- **Status:** Provisional
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Agent's choice, developer to confirm

## Context

V6 keeps its state in plain global variables (`proc[]`, `runrun`, `lbolt`, `buf[]`) and passes pointers into
those tables around (`u.u_procp`, a buffer's `bp`). Interrupt handlers change them under running code, and V6
relies on the programmer to mask interrupts at the right moments.

Rust will not allow a mutable global to be touched without `unsafe`, because it cannot prove nothing else is
touching it.

## Decision

Kernel globals are Rust statics whose fields are atomics. V6's pointers into the tables are indexes: a process is
its number in `proc`, an inode its number in `inode`, a buffer its number in `buf`. `NULL` is the index
`usize::MAX`, which names no entry.

## Consequences

- No `unsafe`, and it stays sound if an interrupt handler touches the same table.
- The cost is noise: `proc[i].p_stat.store(SRUN, Relaxed)` where C has `p->p_stat = SRUN`.
- The alternative is a wrapper that hands out plain mutable access on the argument "one core, and we mask
  interrupts where it matters". It reads better and puts the burden of being right on us.
- Buffers were the first table to be confirmed by the developer ([ADR-0010](0010-buffers-by-index.md)).

## See also

- `docs/notes/005-processes.md`
