---
paths:
  - "kernel/**/*"
  - "sys/**/*"
  - "source/**/*"
  - "mkfs/**/*"
---

# Working with the kernel or the V6 source

Two reference documents are imported below: what matters about the V6 source, and what matters about the Pi. If
their text does not follow this paragraph, read `docs/v6-source.md` and `docs/target-hardware.md` before you go on.

- `sys/` and `source/` are the original V6 and are read-only. Never edit them.
- Before changing a part of the kernel, read the section on it in `docs/architecture.md`, the decision records it
  links to, and the note for the step that built it.

@../../docs/v6-source.md

@../../docs/target-hardware.md
