# ADR-0016: The root filesystem is a V6-format image, built on the host and embedded as a RAM disk

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

The filesystem code needs a disk underneath it. A driver for the Pi's SD card is a large step in unfamiliar
ground, and the filesystem itself is a large step. Doing both at once would teach neither well.

A filesystem also needs something on it before the system can boot: at least `/etc/init` and a shell.

## Decision

- **Storage starts as a RAM disk** (`kernel/src/rd.rs`): a block device whose blocks are kernel memory.
- **The format on it is V6's**, unchanged, so that the filesystem translation can stay literal.
- **The image is built on the host by `mkfs/`**, a translation of V6's `mkfs`, from the description in `fs/proto`.
- **The image is embedded in the kernel** and is the RAM disk's initial contents.
- A real SD card driver comes later, as its own steps.

## Consequences

- **Nothing written survives a restart.** Every boot starts from the image.
- The disk is 1 MiB, and the kernel image carries all of it.
- The same image file should be usable on a card later: in QEMU, `-drive file=fs.img,if=sd,format=raw`.
- V6's format numbers blocks with 16 bits and holds a file's size in 24, so a filesystem is at most 32 MiB and a
  file at most 16 MiB. That is no limit while the disk is 1 MiB. It will be one on an SD card.

## See also

- `docs/notes/012-buffer-cache.md`
- `docs/notes/013-filesystem-format.md`
- [roadmap.md](../roadmap.md), milestone 12, for the SD card
