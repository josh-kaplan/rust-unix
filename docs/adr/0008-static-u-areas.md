# ADR-0008: One `u` area per process slot, not one at a fixed address

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

V6 keeps the data about the running process (its open files, its current directory, its saved registers) and that
process's kernel stack in one structure, `u`. There is one `u` in the kernel's address space, at a fixed address,
and switching process means remapping that address onto a different piece of memory. It is elegant, and it depends
on the PDP-11's segmentation registers.

## Decision

Keep a static array with one `u` area and one kernel stack for each slot in the process table. The function `u()`
returns the current one. Switching process changes which element is current.

## Consequences

- Simpler, and it needs no MMU.
- **A kernel stack can no longer be copied to make a child,** because the copy would sit at a different address
  and the pointers saved on it would be wrong. `newproc` builds the child's stack by hand
  ([ADR-0014](0014-hand-built-child-stack.md)), as xv6 does.
- Memory for every slot is reserved whether the slot is in use or not: 50 kernel stacks of 16 KiB.

## See also

- `docs/notes/005-processes.md`
- `kernel/src/user.rs`
