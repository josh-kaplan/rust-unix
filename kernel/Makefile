# Build kernel8.img and run it in QEMU.
#
#   make        build kernel8.img
#   make run    boot it in QEMU with the serial console on this terminal
#               (quit with Ctrl-C)

ELF     := target/aarch64-unknown-none-softfloat/release/kernel
HOST    := $(shell rustc -vV | sed -n 's/^host: //p')
OBJCOPY := $(shell rustc --print sysroot)/lib/rustlib/$(HOST)/bin/llvm-objcopy

.PHONY: all run clean user

all: kernel8.img

# The user programs: one for each file in ../user/src/bin. Cargo leaves each
# as an ELF file in ../user/target, and those files go on the disk as they
# are.
user:
	cd ../user && cargo build --release

# The root filesystem: a disk image in V6's format, built by mkfs (a program
# that runs on this machine) from the description in ../fs/proto, which
# names the user programs to put on it. The kernel embeds the image as the
# contents of its RAM disk (src/rd.rs).
../fs/fs.img: user
	cd ../fs && cargo run --quiet --release --manifest-path ../mkfs/Cargo.toml -- fs.img proto

# The firmware wants a raw memory image, not an ELF file: objcopy strips the
# ELF headers and leaves the bytes that belong at 0x80000.
kernel8.img: ../fs/fs.img
	cargo build --release
	$(OBJCOPY) -O binary $(ELF) $@

run: kernel8.img
	qemu-system-aarch64 -M raspi3b -kernel kernel8.img -display none -serial stdio

clean:
	cargo clean
	cd ../user && cargo clean
	cd ../mkfs && cargo clean
	rm -f kernel8.img ../fs/fs.img
