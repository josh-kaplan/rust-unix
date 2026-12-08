# Build kernel/kernel8.img and run it in QEMU.
#
#   make        build kernel/kernel8.img
#   make run    boot it in QEMU with the serial console on this terminal
#               (quit with Ctrl-C)
#   make clean  remove everything that was built
#
# The kernel, the user programs and mkfs are three separate cargo packages.
# Each is built from inside its own directory, because that is where cargo
# looks for .cargo/config.toml, which says what machine to build for.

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

clean:
	cd kernel && cargo clean
	cd user && cargo clean
	cd mkfs && cargo clean
	rm -f $(IMG) fs/fs.img
