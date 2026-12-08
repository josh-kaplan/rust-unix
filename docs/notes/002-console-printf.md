# 002: Console output — `printf` and `panic`

**Step:** the first literal translation. `sys/ken/prf.c` becomes `kernel/src/prf.rs`.

**Files:** `kernel/src/prf.rs`, `kernel/src/uart.rs`, `kernel/src/machine.rs`, `kernel/src/main.rs`.

## The idea

A kernel needs to print before almost anything else works: before interrupts, before the tty driver, and when it is
about to die. So V6 has a second, tiny output path that depends on nothing. It talks straight to the console
hardware and **polls**: it spins until the device is ready instead of sleeping until an interrupt says so. The
comment on `printf` says what that costs: "since it is not interrupt driven, all system activities are pretty much
suspended. Printf should not be used for chit-chat."

This is separate from what user programs get when they write to the terminal. That goes through the tty driver
(`sys/dmr/kl.c`, `tty.c`), with queues and interrupts, much later in the roadmap.

## How V6 did it (`sys/ken/prf.c`)

- **`printf(fmt, x1, x2, ...)`** walks the format string and prints ordinary characters. On `%` it takes the next
  argument and prints it as a number (`%d`, `%l`, `%o`) or a string (`%s`). There is no `%%`, no `%x`, no `%c`, no
  field widths. To find its arguments it takes the address of the first one (`adx = &x1`) and steps along the stack:
  this is 1975, and `stdarg` does not exist yet.
- **`printn(n, b)`** prints a number in base `b` by recursion: print everything but the last digit, then the last
  digit. `ldiv` and `lrem` are assembly helpers in `m40.s` because the PDP-11 needs care to divide an unsigned
  16-bit number.
- **`putchar(c)`** waits for the KL11's transmitter-ready bit (`KL->xsr & 0200`), then writes the character to the
  transmit buffer (`KL->xbr`). After a newline it sends a carriage return and two DEL characters. The DELs are
  padding: a Teletype needs time to move its print head back to the left margin. It finishes with `putchar(0)`,
  which sends nothing and only waits for the transmitter to be ready again, so `putchar` does not return until the
  character has really gone. It also checks the front-panel switch register: with all switches down (`SW->integ ==
  0`), printing is suppressed.
- **`panic(s)`** records the message in `panicstr` (so it can be found in a memory dump "in case console is off"),
  calls `update()` to flush the filesystem to disk, prints `panic: ...`, and loops on `idle()` forever.
- **`prdev`, `deverror`** print device error messages for drivers.

## What changed in translation, and why

Put `sys/ken/prf.c` and `kernel/src/prf.rs` side by side; the control flow matches. The differences:

| V6 | Rust | Forced by |
|---|---|---|
| Arguments read off the stack through `adx = &x1` | A slice, `x: &[Arg]`; `adx` is an iterator over it | Language. Stable Rust cannot define a C-style variadic function. |
| An argument is an untyped word; `%s` uses it as a pointer | `enum Arg { Int(usize), Str(&str) }` | **Memory safety.** A `%s` given a number would dereference it. Now a missing or wrong-typed argument prints nothing. |
| Strings end at a NUL byte | Strings are `&str` with a length; loops end when the iterator does | Language. |
| A format ending in `%` reads past the terminating NUL | Returns at the end of the string | **Memory safety.** |
| `int` arguments are 16 bits | `usize` (64 bits) | Width rule: in-memory values widen. `printn` now prints the full range. |
| `ldiv(n, b)`, `lrem(n, b)` | `n / b`, `n % b` | Hardware. AArch64 has a divide instruction for full-width unsigned values. |
| `KL->xsr & 0200`, `KL->xbr = rc` | `uart::ready()`, `uart::xmit(rc)` | Hardware. PL011 instead of KL11; the register accesses live in `uart.rs` so the `unsafe` stays at the edge. |
| `SW->integ == 0` suppresses output | Dropped | Hardware. The Pi has no switch register. |
| Saves `KL->xsr`, clears it, restores it | Dropped | That turns the transmitter interrupt off while polling. We have no UART interrupts yet. **Revisit when the tty driver arrives.** |
| Two DELs after a newline | Dropped | Hardware. No print head to wait for. |
| `char *panicstr` | `AtomicPtr<u8>` holding the message's address | Language. A plain mutable global needs `unsafe` in Rust; an atomic does not. |
| `panic` calls `update()` | Left as a comment | `sys/ken/alloc.c:update` is not translated yet. |
| `idle()` in `m40.s` | `machine::idle`, a `wfi` | Hardware. Unlike V6's, it does not unmask interrupts yet; see the next step. |
| `prdev`, `deverror` | Not translated yet | They need `conf.h` and `buf.h`. They come with the buffer cache. |

Kept deliberately: the newline is sent as `\n` then `\r` (V6's order), and `%%` is not supported.

Also in this step: Rust's own panics (a failed bounds check, an arithmetic overflow) are routed to V6's `panic`, so
they print `panic: ...` on the console. Most of them print `panic: rust panic`, because Rust builds those messages
with its formatting machinery, which we do not use. Showing the real message and source location is a possible
later improvement.

## Measurements

Code lines only (no blanks or comments), for the part of `prf.c` translated so far:

| | Lines |
|---|---|
| V6 C (`prf.c` without `prdev` and `deverror`) | 72 |
| Literal Rust (`prf.rs`) | 70 |
| Hardware glue with no line-for-line C equivalent (`uart.rs` 11, `machine.rs` 4) | 15 |

## What was tested

- Built with `make`; `cargo fmt --check` and `cargo clippy --release` are clean.
- Booted in QEMU: `Initializing kernel ...` appears on the serial console.
- With a temporary `main` (not committed), in QEMU: `%d`, `%l`, `%o` and `%s`; zero; `usize::MAX`; a missing
  argument; a mismatched argument; a format ending in `%`; and a deliberate out-of-bounds index, which printed
  `panic: rust panic` and left core 0 in the idle loop.
- There are **no host unit tests** for `printf`, because `putchar` writes straight to hardware. Making it testable
  means putting something between `printf` and the UART, which belongs in the `idiomatic:` pass.
- **Not tested on real hardware.**

## Decisions and open questions

- **Decided here, developer to confirm: `printf(fmt, &[Arg::Int(n)])`.** It keeps V6's format parser intact for the
  literal step, at the cost of clumsy call sites. The `idiomatic:` pass can replace it with `core::fmt` and a
  `println!`-style macro.
- **Security:** no `SECURITY(V6)` markers. The two memory-safety problems in V6's `printf` (above) could not be
  kept, under the rule that translations must be memory-safe.
