# ADR-0010: Buffers are named by index, with the list heads in the same table

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

V6's buffer cache links its buffer headers into doubly linked lists with C pointers: the free list, and a list
for each device. The head of the free list is a spare buffer header, and the head of each device's list is a
different structure (`devtab`) laid out to look like one. Translated literally, that is raw pointers and `unsafe`
on every line of `bio.rs`.

## Decision

A buffer is its index in the static table `buf`, as a process is its index in `proc`. The list heads are extra
entries in the same table, so that a link is always an index into one array.

## Consequences

- `bio.rs` has no raw pointers.
- The list code reads differently from `bio.c`, though the functions and their order are the same.

## See also

- `docs/notes/012-buffer-cache.md`
- [ADR-0009](0009-kernel-tables-atomics-and-indexes.md)
