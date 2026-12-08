# Standard: Rust

How Rust is written in this project: the kernel (`kernel/`), the user programs (`user/`) and the host tool
(`mkfs/`). Two companion standards apply to the same code: [traceability.md](traceability.md), for code translated
from V6, and [security.md](security.md).

## Language and target

- **The kernel and the user programs are `#![no_std]`,** built for the target `aarch64-unknown-none-softfloat`.
  `mkfs` runs on the build machine and is ordinary `std` Rust.
- **The kernel does not use floating point or SIMD registers**
  ([ADR-0007](../adr/0007-no-fp-simd-in-kernel.md)). The softfloat target stops the compiler from touching them,
  so exception entry saves only the general registers. User programs are built the same way for now; if they use
  those registers later, the kernel will have to save them on a process switch.
- **No `alloc`** until a design decision says so. V6 uses fixed static tables, which suits this.

## Dependencies

**None without the developer's agreement.** Every crate is code we have to trust and understand. All three packages
have no dependencies today.

## `unsafe`

- Keep it as small as possible, and keep it at the edges: hardware access, assembly glue, the MMU.
- Give every `unsafe` block a `// SAFETY:` comment saying why it is sound.

## Assembly

- Only where Rust cannot do the job: the entry point, the exception vectors, the context switch.
- Keep it in `global_asm!` or `.s` files, and comment it line by line. It is learning material.

## Comments

The code is read by someone learning how an operating system works. Comments say what a thing is for and why it is
done this way, in plain words, and name the V6 code it came from (see [traceability.md](traceability.md)).

In `user/src/bin/`, the `//!` comment at the top of a program is also its manual page
([ADR-0030](../adr/0030-man-pages-from-doc-comments.md)). Say what the program does and how to use it first, then
where it came from, then how it works.

## Checks

- Run `cargo fmt` and `cargo clippy --release` in each package you changed. Both must be clean.
- Put pure logic (path parsing, buffer cache bookkeeping, filesystem structures) where it can be unit-tested on the
  host with `cargo test`. Today only `mkfs` has host tests: the kernel is a single binary crate
  ([ADR-0015](../adr/0015-kernel-single-binary-crate.md)).
