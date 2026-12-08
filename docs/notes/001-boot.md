# 001: Boot — from power-on to `main`

**Step:** `kernel8.img` boots in QEMU, prints one line on the serial console and parks.

**Files:** `kernel/src/boot.s`, `kernel/link.ld`, `kernel/src/uart.rs`, `kernel/src/main.rs`, `kernel/Makefile`.

## The idea

A kernel's `main` is ordinary compiled code, and compiled code assumes things that are not true at power-on: that
there is a stack, that zero-initialised variables are zero, and that the CPU is in the mode the kernel expects.
Something has to make those true first. That something is a short piece of assembly, and every kernel has one.

## How V6 did it

`sys/conf/m40.s:start` (the PDP-11/40 version; `m45.s` is the 11/45 and 11/70 one). It does four things:

1. **Set up memory management.** Loads the kernel's segmentation registers (`KISA0`…, `KISD0`…) so kernel virtual
   addresses map to the right physical memory, then turns segmentation on (`inc SSR0`).
2. **Get a stack.** `mov $_u+[usize*64.],sp` points `sp` at the top of process 0's `u` area. In V6 the kernel stack
   lives in the per-process `u` area, which will matter a lot when we reach context switching.
3. **Clear BSS**, from `_edata` to `_end`, and then the `u` area.
4. **Call `main`** (`jsr pc,_main`). When `main` returns, the stub does an `rtt` into user mode at address 0, which is
   how the first user process starts.

`sys/ken/main.c:main`'s own comment says it is "called from m40.s or m45.s as soon as a stack and segmentation have
been established".

## How we do it on the Pi

Before our code runs, the GPU firmware has already loaded `kernel8.img` to physical `0x80000` and started the ARM
cores there. `boot.s` then does the same four jobs in AArch64 terms:

| V6 (`m40.s:start`) | Ours (`boot.s:_start`) | Why it differs |
|---|---|---|
| (one CPU) | Park cores 1 to 3 | The Pi has four cores. Only core 0 runs the kernel until SMP is in scope. |
| Load segmentation registers, enable | Drop from EL2 to EL1 | See *Exception levels* below. The MMU stays off until roadmap step 3. |
| `sp` = top of `u` area | `sp` = `__stack_top` from the linker script | We have no `u` area yet. A 64 KiB boot stack sits after BSS. |
| Clear BSS | Clear BSS | The same. |
| `jsr pc,_main`, then `rtt` to user mode | `bl main`, then park | No user mode yet. |

### Exception levels

AArch64 has four privilege levels: EL0 (user programs), EL1 (kernel), EL2 (hypervisor), EL3 (secure firmware). The
PDP-11 equivalent is the kernel/user mode field in the processor status word. The Pi firmware hands over at EL2. We
do not want to be a hypervisor, so we move to EL1.

There is no instruction for "lower my privilege". The only way down is an exception return (`eret`), which restores
the CPU state saved when an exception was taken. So we forge that saved state: `SPSR_EL2` says "the interrupted code
was at EL1 with interrupts masked", `ELR_EL2` says "and it was at this address", and `eret` "returns" there. V6 uses
the same trick in the other direction: the `rtt` after `main` returns enters user mode by returning from an exception
that never happened.

### The linker script and the raw image

The firmware does not understand ELF. It copies the file to `0x80000` and jumps to its first byte. So `link.ld` tells
the linker the code will live at `0x80000` and puts `_start` first, and the Makefile uses `llvm-objcopy -O binary` to
strip the ELF wrapper. The linker script also defines `__bss_start`, `__bss_end` and `__stack_top` for `boot.s`.

### The serial console

`uart.rs:putc` waits for room in the PL011 UART's transmit FIFO and writes a byte to its data register. V6's
`sys/ken/prf.c:putchar` does the same with the KL11 console: spin on the status register's ready bit, then write the
transmit buffer. Both poll instead of using interrupts, so they work before interrupts do, and during a panic.

We do not initialise the UART (baud rate, line format). QEMU does not need it, and on real hardware the firmware does
it for the primary UART.

## What was tested

- Built `kernel8.img` (242 bytes) with `make`.
- Booted in QEMU (`-M raspi3b`): the serial console shows `hello from os-unix-v6`.
- QEMU monitor (`info registers -a`) shows core 0 at EL1 in the `park` loop. Cores 1 to 3 never reach `_start` in
  QEMU: its built-in boot stub holds them at EL2, as current Pi firmware does. So the `mpidr_el1` check in `boot.s` is
  **not exercised** by this test.
- **Not tested on real hardware.**

## For real hardware later

- The PL011 is on the 40-pin header: **GPIO14 (TXD) is pin 8, GPIO15 (RXD) is pin 10, ground is pin 6.** Connect a
  3.3 V USB-to-serial adapter (adapter RX to pin 8, adapter TX to pin 10, ground to ground; do not connect the
  adapter's power pin). 115200 baud, 8N1.
- On the 3 B+ the firmware gives the PL011 to the Bluetooth chip by default and puts the mini UART on those pins.
  `dtoverlay=disable-bt` in `config.txt` puts the PL011 back on pins 8 and 10.
- The SD card needs the firmware files (`bootcode.bin`, `start.elf`, `fixup.dat`), `config.txt` with `arm_64bit=1`,
  and our `kernel8.img`.

## Decisions and open questions

- **Decided: PL011 for the console** (developer). Revisit if real hardware makes the mini UART easier.
- **Decided: the stack comes from the linker script**, not from "below `0x80000`" as many Pi tutorials do. It keeps
  the kernel's memory in one contiguous, self-described block.
- **Settled after this step: floating point in the kernel.** The developer chose `aarch64-unknown-none-softfloat`, and
  the FP-enable lines are gone from `boot.s`. The original question, for the record:
- *(Was open)* **floating point in the kernel.** The `aarch64-unknown-none` target lets the compiler use FP/SIMD registers,
  so `boot.s` has to enable them or the first such instruction traps. The cost comes later: once there are processes,
  every kernel entry that might clobber those 32 × 128-bit registers has to save and restore them. Most kernels
  avoid that by building with `aarch64-unknown-none-softfloat`, which forbids the compiler from touching them. That
  would remove the `cpacr_el1` and `cptr_el2` lines from `boot.s`, but `CLAUDE.md` names `aarch64-unknown-none`, so it
  is the developer's call. Recommendation: switch to softfloat before the context-switch step.
- **Security:** nothing is traded away yet, but nothing is enforced either. The MMU is off, so there is no W^X and no
  kernel/user separation until roadmap step 3.
