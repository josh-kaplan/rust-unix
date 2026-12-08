# ADR-0014: A new process's kernel stack is built by hand

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer, as a consequence of ADR-0008. The fork return convention is the agent's choice, developer to confirm

## Context

V6's `newproc` makes a child by copying the parent, kernel stack included. Parent and child then both return from
`newproc`, and tell themselves apart by the value it returns. That works because V6 maps every process's kernel
stack at the same address.

Our kernel stacks are at different addresses ([ADR-0008](0008-static-u-areas.md)), so a copied stack would be
full of pointers into the parent's.

## Decision

`newproc` takes the trap frame the child is to leave the kernel with, and builds the child's kernel stack so that
its first switch-in starts in `vectors.s:forkret`, which returns to user mode. The child never returns from
`newproc`.

**Provisional:** V6's convention for what `fork` returns is kept. The child resumes at the instruction after the
trap and the parent one instruction later, and the user library's stub turns that into a return value.

## Consequences

- The kernel's first process cannot be made V6's way either: `main` builds the memory of process 1 for it.
- The fork convention is hidden inside one stub in `user/src/lib.rs`. The modern convention (both resume at the
  same place, and the child gets 0) is simpler to explain; changing to it touches `fork` in `sys1.rs` and the
  stub.

## See also

- `docs/notes/011-fork-exit-wait.md`
