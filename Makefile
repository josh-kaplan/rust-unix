# Build kernel/kernel8.img and run it in QEMU.
#
#   make            build kernel/kernel8.img
#   make run        boot it in QEMU with the serial console on this terminal
#                   (quit with Ctrl-C)
#   make test-host  run the tests that need no QEMU: mkfs's, the tests of
#                   the kernel's logic (kernel/src/tests), and the tests of
#                   the program that test-qemu uses (tests)
#   make test-qemu  boot the system in QEMU once for each scenario in
#                   tests/scenarios, type at its console and check what it
#                   prints. Needs QEMU, and says so if it is missing
#   make test       test-host, then test-qemu
#   make lint       check formatting, and run clippy, over every package
#   make clean      remove everything that was built
#
# The kernel, the user programs, mkfs and the test runner (tests) are four
# separate cargo packages. Each is built from inside its own directory,
# because that is where cargo looks for .cargo/config.toml, which says what
# machine to build for.

IMG     := kernel/kernel8.img
ELF     := kernel/target/aarch64-unknown-none-softfloat/release/kernel
HOST    := $(shell rustc -vV | sed -n 's/^host: //p')
OBJCOPY := $(shell rustc --print sysroot)/lib/rustlib/$(HOST)/bin/llvm-objcopy

.PHONY: all run clean user

all: $(IMG)

# The user programs: one for each file in user/src/bin. Cargo leaves each as
# an ELF file in user/target, and those files go on the disk as they are.
user:
	cd user && cargo build --release

# The manual: a page for each user program, which is the comment at the top
# of the program's source file. sed prints the lines that start with "//!",
# without the "//! ", and stops at the first line that does not. The pages
# go in user/target with the programs; fs/proto puts both on the disk.
MAN := $(patsubst user/src/bin/%.rs,user/target/man/%.1,$(wildcard user/src/bin/*.rs))

user/target/man/%.1: user/src/bin/%.rs
	mkdir -p $(@D)
	sed -n '/^\/\/!/!q; s/^\/\/! \{0,1\}//p' $< > $@

# The root filesystem: a disk image in V6's format, built by mkfs (a program
# that runs on this machine) from the description in fs/proto, which names
# the user programs and manual pages to put on it, by where they are from
# the fs directory. The kernel embeds the image as the contents of its RAM
# disk (kernel/src/rd.rs).
fs/fs.img: user $(MAN)
	cd fs && cargo run --quiet --release --manifest-path ../mkfs/Cargo.toml -- fs.img proto

# The firmware wants a raw memory image, not an ELF file: objcopy strips the
# ELF headers and leaves the bytes that belong at 0x80000.
$(IMG): fs/fs.img
	cd kernel && cargo build --release
	$(OBJCOPY) -O binary $(ELF) $@

run: $(IMG)
	qemu-system-aarch64 -M raspi3b -kernel $(IMG) -display none -serial stdio

# The tests that run on this machine, with no QEMU.
#
# The kernel's are the kernel itself, built as an ordinary program for this
# machine (--target $(HOST), in place of the Pi that kernel/.cargo/config.toml
# names) with stand-ins for the hardware (kernel/src/host), and run by cargo's
# test harness. The RAM disk in that program is fs/fs.img, as in the real
# kernel, so the image is built first. See docs/notes/027-host-tests.md.
#
# The last are the tests of the runner that test-qemu uses, at the end of
# this file: they try it against a stand-in for the system, not QEMU.
.PHONY: test-host lint

test-host: fs/fs.img
	cd mkfs && cargo test
	cd kernel && cargo test --target $(HOST)
	cd tests && cargo test

# Formatting and clippy, with every warning an error. The kernel is checked
# twice: as it is built for the Pi, and as it is built for the tests, which
# is the only build that has the tests and the stand-ins in it.
lint: fs/fs.img
	cd mkfs && cargo fmt --check
	cd mkfs && cargo clippy --release --all-targets -- -D warnings
	cd user && cargo fmt --check
	cd user && cargo clippy --release -- -D warnings
	cd kernel && cargo fmt --check
	cd kernel && cargo clippy --release -- -D warnings
	cd kernel && cargo clippy --target $(HOST) --tests -- -D warnings
	cd tests && cargo fmt --check
	cd tests && cargo clippy --release --all-targets -- -D warnings

clean:
	cd kernel && cargo clean
	cd user && cargo clean
	cd mkfs && cargo clean
	cd tests && cargo clean
	rm -f $(IMG) fs/fs.img

# The tests of the whole system. The runner (the package in tests) starts
# the kernel in QEMU as `make run` does, but with the serial console on a
# pipe in place of this terminal. It waits for the shell's prompt, types
# what a scenario says to type and checks what comes back, then ends QEMU:
# a newly started system for each scenario in tests/scenarios. If QEMU is
# not installed the runner says so and stops; it does not wait. To run one
# scenario, or to watch the console, see tests/README.md.
.PHONY: test-qemu test

test-qemu: $(IMG)
	cd tests && cargo run --quiet --release

test: test-host test-qemu
