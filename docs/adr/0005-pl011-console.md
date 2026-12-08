# ADR-0005: The console is the PL011 UART

- **Status:** Accepted
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Developer

## Context

The Pi 3 B+ has two serial ports: the PL011, a full UART, and the "mini UART", a simpler one whose speed depends
on the CPU clock. By default the firmware gives the PL011 to the Bluetooth chip and puts the mini UART on the
header pins. QEMU's serial console is the PL011.

## Decision

The console is the PL011.

## Consequences

- On a real Pi, `config.txt` needs `dtoverlay=disable-bt` to put the PL011 back on pins 8 and 10.
- The kernel does not yet set the baud rate or the line format. QEMU does not need it and the firmware does it on
  real hardware.
- To revisit if real hardware makes the mini UART easier. The system has not yet run on a real Pi.

## See also

- `docs/notes/001-boot.md`
- [target-hardware.md](../target-hardware.md)
