---
paths:
  - "kernel/**/*"
  - "sys/**/*"
  - "source/**/*"
  - "mkfs/**/*"
---

# Working with the kernel or the V6 source

Two reference documents describe what the kernel is translated from and what it runs on. They are written for
people and are too long to load whole each time, so they are not imported here. Before you go on, read the
"In brief" section of each, and then the sections that cover the part you are about to change:

- `docs/v6-source.md`: UNIX V6, how its source is laid out, the PDP-11, and the assumptions that break on the Pi.
- `docs/target-hardware.md`: the Raspberry Pi 3 B+, AArch64, the devices the kernel uses, and QEMU.

- `sys/` and `source/` are the original V6 and are read-only. Never edit them.
- Before changing a part of the kernel, read the section on it in `docs/architecture.md`, the decision records it
  links to, and the note for the step that built it.
