# Building and running

## What you need

- **Rust,** installed with [rustup](https://rustup.rs/). `rust-toolchain.toml` selects stable Rust with the
  `aarch64-unknown-none-softfloat` target and the `llvm-tools` component (for `llvm-objcopy`), and `rustup` installs
  them on first use.
- **QEMU,** for `qemu-system-aarch64`, which emulates the Raspberry Pi.
- **make** and **sed**, which every UNIX-like system has.

## Commands

`make` runs from the top of the repository. `cargo` runs from inside a package's own directory (`kernel/`, `user/`
or `mkfs/`), because that is where it finds `.cargo/config.toml`, which says what machine to build for.

| To | Run | Where |
|---|---|---|
| Build everything | `make` | top |
| Boot it in QEMU | `make run` | top |
| Remove everything built | `make clean` | top |
| Run the host tests | `cargo test` | `mkfs/` |
| Check formatting | `cargo fmt --check` | each package |
| Lint | `cargo clippy --release` | each package |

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

- **`mkfs`** has host tests: `cargo test` in `mkfs/`.
- **The kernel and the user programs have no automated tests.** Each step is tested by booting in QEMU and typing,
  or piping, commands at the shell. What was run for a step is listed in its note under "What was tested".

## Real hardware

Not done yet. `docs/notes/001-boot.md` lists the wiring and the `config.txt` settings. The steps for writing the SD
card will be added here when the system is first run on the Pi.

QEMU emulates the Pi 3 B, not the 3 B+. They are close enough for kernel work, but when the two disagree the real
hardware is right. See [target-hardware.md](target-hardware.md).
