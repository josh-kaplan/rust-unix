# ADR-0006: Interrupt priority is one bit

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

The PDP-11 has eight interrupt priority levels. V6 raises the processor's level with `spl1()` to `spl7()` to keep
out interrupts from devices at or below that level, and lowers it with `spl0()`. Different parts of the kernel
block different sets of devices.

AArch64 has no levels: interrupts (IRQs) are masked or they are not.

## Decision

One level. Every `spl` above 0 masks all IRQs, and `spl0()` unmasks them.

## Consequences

- The calls stay in the translated code where V6 has them, so the two can be read together.
- Some interrupts are held off for longer than V6 would hold them. With one core and two interrupt sources (the
  clock and the UART) that has not mattered.

## See also

- `kernel/src/machine.rs`
- `docs/notes/005-processes.md`
