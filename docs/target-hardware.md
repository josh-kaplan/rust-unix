# Target hardware: Raspberry Pi 3 B+

The machine the system is built for, and what a kernel needs to know about it. How the kernel uses it is in
[architecture.md](architecture.md).

- **SoC:** Broadcom BCM2837B0, 4× Cortex-A53, ARMv8-A, run in **AArch64** mode. 1 GB RAM.
- **Boot:** the GPU firmware (`bootcode.bin`, `start.elf`, `config.txt`) loads `kernel8.img` to `0x80000` and starts
  all four cores, usually at EL2. The kernel drops to EL1 and parks cores 1 to 3 until SMP is in scope.
- **Peripherals:** memory-mapped at physical `0x3F00_0000`. Serial console on the PL011 UART or the mini UART; we use the PL011
  ([ADR-0005](adr/0005-pl011-console.md)).
  Interrupts come from the BCM2836 local controller plus the legacy BCM2835 controller; there is no GIC. Timer: the ARM
  generic timer.
- **Emulation:** `qemu-system-aarch64 -M raspi3b`, as `make run` uses it ([build.md](build.md)). QEMU emulates the 3 B, not the
  3 B+. They are close enough for kernel work, but real-hardware behaviour wins when the two disagree.
- **Develop in QEMU first, then confirm on real hardware.** The developer runs hardware tests. Agents cannot.

## Wiring and firmware

`docs/notes/001-boot.md` has the pins for a serial cable and the `config.txt` settings. The system has not yet been
run on a real Pi.
