# Building and running

## What you need

- **Rust,** installed with [rustup](https://rustup.rs/). `rust-toolchain.toml` selects stable Rust with the
  `aarch64-unknown-none-softfloat` target and the `llvm-tools` component (for `llvm-objcopy`), and `rustup` installs
  them on first use.
- **QEMU,** for `qemu-system-aarch64`, which emulates the Raspberry Pi.
- **make** and **sed**, which every UNIX-like system has.

## Commands

`make` runs from the top of the repository. `cargo` runs from inside a package's own directory (`kernel/`, `user/`,
`mkfs/` or `tests/`), because that is where it finds `.cargo/config.toml`, which says what machine to build for.

| To | Run | Where |
|---|---|---|
| Build everything | `make` | top |
| Boot it in QEMU | `make run` | top |
| Remove everything built | `make clean` | top |
| Run the tests that need no QEMU | `make test-host` | top |
| Run the tests that boot the system in QEMU | `make test-qemu` | top |
| Run both | `make test` | top |
| Check formatting and lint every package | `make lint` | top |

`make run` puts the serial console on your terminal: what you type goes to the system. Quit with Ctrl-C. It runs
`qemu-system-aarch64 -M raspi3b -kernel kernel/kernel8.img -display none -serial stdio`.

## What `make` does

```
user/src/bin/*.rs ──cargo──> user/target/.../release/NAME      the programs, as ELF files
user/src/bin/*.rs ──sed────> user/target/man/NAME.1            their manual pages
fs/proto + the above ──mkfs──> fs/fs.img                       the root filesystem, 1 MiB
kernel/src + fs/fs.img ──cargo──> kernel/target/.../kernel     the kernel, with the image inside
        └──llvm-objcopy──> kernel/kernel8.img                  the raw image the Pi's firmware loads
```

1. Builds the user programs in `user/`.
2. Copies the comment at the top of each program out as its manual page.
3. Runs `mkfs` on `fs/proto` to build the filesystem image `fs/fs.img` with the programs and pages on it.
4. Builds the kernel, which embeds the image as the contents of its RAM disk.
5. Converts the kernel from an ELF file to the raw image `kernel/kernel8.img`.

Running `cargo build` or `cargo clippy` in `kernel/` directly needs `fs/fs.img` to exist: run `make` once first.

## Tests

There are two kinds, and `make test` runs both.

**`make test-host`** runs the tests that need only the build machine: `cargo test` in `mkfs/`, the kernel's own
tests (the kernel built as an ordinary program, with stand-ins for the hardware:
[ADR-0032](adr/0032-kernel-host-tests.md)), and `cargo test` in `tests/`, which tests the runner described next
against a stand-in for the system.

**`make test-qemu`** tests the whole system from outside. It builds the kernel image, and then for each scenario
in `tests/scenarios/` it starts the system in QEMU, types at its serial console and checks what the system
prints. It needs `qemu-system-aarch64` on the `PATH`. If QEMU is missing it stops at once with an error that
says so, and reports no test as passed or failed. It prints one line for each scenario (`PASS` or `FAIL`, and
for a failure what the system printed) and a summary, and fails if any scenario did.
[tests/README.md](../tests/README.md) describes the scenarios, how to run one, how to watch the console, and
how to allow more time on a slow machine (`TEST_TIME_SCALE=5 make test-qemu`).

`make test-qemu` has not yet been run on a machine that has QEMU: see "What has not been tried" in
[tests/README.md](../tests/README.md).

**`make lint`** runs `cargo fmt --check` and `cargo clippy`, with every warning an error, in each package.

## Real hardware

Not done yet. `docs/notes/001-boot.md` lists the wiring and the `config.txt` settings. The steps for writing the SD
card will be added here when the system is first run on the Pi.

QEMU emulates the Pi 3 B, not the 3 B+. They are close enough for kernel work, but when the two disagree the real
hardware is right. See [target-hardware.md](target-hardware.md).
