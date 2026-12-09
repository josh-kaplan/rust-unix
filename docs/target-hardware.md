# Target hardware: Raspberry Pi 3 B+

This is the project's reference on the machine the system runs on: the board, its processor, how it starts, where
its devices sit in memory, and how they interrupt. It is written for a reader who programs well but may never have
looked at a Raspberry Pi below its operating system, or at AArch64 at all. It gives what is needed to read the
kernel's hardware-facing files (`kernel/src/boot.s`, `vectors.s`, `mmu.rs`, `uart.rs`, `timer.rs`) and to find the
right page of a manufacturer's manual.

It does not cover:

- **how the kernel uses the hardware.** That is [architecture.md](architecture.md). This document describes the
  machine, and names the kernel's code only to show where each fact is relied on;
- **why** the kernel uses it that way: the [decision records](adr/README.md);
- **the PDP-11,** the machine UNIX V6 was written for: [v6-source.md](v6-source.md);
- **building and running:** [build.md](build.md).

**The system has not yet been run on a real Pi.** Everything it has done, it has done in QEMU, an emulator. What
this document says about the real board comes from the manufacturers' documents and from this project's notes, and
is marked where it is an expectation that nobody has yet checked on hardware. Addresses and bit numbers were
checked against the kernel's code on 2026-12-09.

## In brief

- **The machine.** A Raspberry Pi 3 B+: a Broadcom BCM2837B0 system-on-chip with four Arm Cortex-A53 cores
  (ARMv8-A) and 1 GB of RAM. The kernel runs in **AArch64**, the 64-bit mode, on one core.
- **Starting.** The GPU starts first. Its firmware (`bootcode.bin`, `start.elf`, and the settings file
  `config.txt`) loads `kernel8.img` at physical address `0x80000` and starts the processor there, at exception
  level EL2. The kernel drops to EL1 and parks cores 1 to 3 until running on several cores is in scope.
- **Devices** are memory-mapped at physical `0x3F00_0000`, with a few per-core ones at `0x4000_0000`. The serial
  console could be either of two UARTs, the PL011 or the "mini UART"; the system uses the PL011
  ([ADR-0005](adr/0005-pl011-console.md)).
- **Interrupts** come through two controllers: the BCM2836 "local" controller and, behind it, the older BCM2835
  one. There is no GIC, the interrupt controller most Arm boards have. The clock is the Arm generic timer.
- **Storage** is a microSD card, which the kernel cannot drive yet.
- **Emulation.** `qemu-system-aarch64 -M raspi3b`, which is what `make run` starts. QEMU emulates the 3 B, not the
  3 B+. They are close enough for kernel work, but **when the two disagree the real hardware is right.**
- **How to work.** Develop in QEMU first, then confirm on the real board. Only the developer can run anything on
  hardware; an agent working on the project cannot.

## Contents

1. [The board and its system-on-chip](#1-the-board-and-its-system-on-chip)
2. [AArch64: the ideas the kernel depends on](#2-aarch64-the-ideas-the-kernel-depends-on)
3. [How the Pi starts](#3-how-the-pi-starts)
4. [The physical memory map](#4-the-physical-memory-map)
5. [The serial port](#5-the-serial-port)
6. [Interrupts](#6-interrupts)
7. [The timer](#7-the-timer)
8. [Storage](#8-storage)
9. [QEMU, and where it differs from the board](#9-qemu-and-where-it-differs-from-the-board)
10. [On a real Pi: the serial cable and the SD card](#10-on-a-real-pi-the-serial-cable-and-the-sd-card)
11. [The 3 B against the 3 B+](#11-the-3-b-against-the-3-b)
12. [The manufacturers' documents](#12-the-manufacturers-documents)

## 1. The board and its system-on-chip

A Raspberry Pi is a computer on one board, built round one chip. That chip is a *system-on-chip* (SoC): the
processor cores, a graphics processor (GPU) and the controllers for most of the board's devices, in one package.
A kernel sees the SoC, not the board: every device it talks to is a set of registers inside the chip.

| Part | What it is | What the kernel does with it |
|---|---|---|
| Processor | Four Arm Cortex-A53 cores. They implement ARMv8-A, which has a 64-bit mode (AArch64) and a 32-bit one (AArch32) | Uses AArch64 only, and core 0 only. The other three are parked |
| Memory | 1 GB, part of which the GPU keeps for itself | Manages the first 128 MiB (`mmu.rs:PHYSTOP`) |
| GPU | A Broadcom VideoCore IV. It is in charge when the board is switched on ([section 3](#3-how-the-pi-starts)) | Nothing. There is no display: the console is the serial port |
| Serial ports | Two UARTs, either of which can be put on the board's 40-pin header | Uses the PL011 as the console ([section 5](#5-the-serial-port)) |
| Interrupt controllers | Two, chained | Uses both ([section 6](#6-interrupts)) |
| Timers | A "generic timer" in each core, and others in the SoC | Uses the generic timer of core 0 ([section 7](#7-the-timer)) |
| microSD slot | The board's only storage | Not driven yet ([section 8](#8-storage)) |
| USB, Ethernet (reached through USB), Wi-Fi, Bluetooth, HDMI, audio, the camera and display connectors, the other header pins | | Ignored |

The kernel uses 128 MiB because it does not yet find out how much there is. V6 found the size of memory by
touching it until the hardware objected (`sys/ken/main.c:main`). That does not work here: the memory beyond the
processor's share belongs to the GPU, and touching it does not fault (`docs/notes/007-memory-allocation.md`). The
real size has to come from the firmware, which the kernel does not ask. Every Pi 3 has far more than 128 MiB, so
a constant is safe in the meantime.

## 2. AArch64: the ideas the kernel depends on

AArch64 is the 64-bit instruction set and processor model of ARMv8-A. A kernel depends on a small part of it,
and this section explains that part from nothing. Each instruction is four bytes long.

### 2.1 Registers

```
 x0 .. x30   31 general registers of 64 bits. w0 .. w30 are names for their low 32 bits.
               x0 - x7     carry the arguments of a function call, and x0 its result
               x19 - x28   a function must hand these back as it found them
               x29         the frame pointer, by convention
               x30         the link register: a call (bl) puts the return address here, and ret jumps to it
 sp          the stack pointer. Not one of the 31, and there is one for each exception level (2.2)
 pc          the program counter. It cannot be named in an instruction: code reaches it only through
             branches and pc-relative address instructions (adr, adrp)
 xzr         reads as zero and throws away what is written to it
 PSTATE      the processor's state: the condition flags (N, Z, C, V), four mask bits (D, A, I, F; the I bit
             masks interrupts) and the current exception level
```

The roles of `x0` to `x30` are the *calling convention*, an agreement among compilers and not a property of the
processor. The kernel leans on it in two places. A switch from one process to another is a function call, so it
has to save only what a function must preserve: `x19` to `x30` and `sp` (`machine.s:savu_retu`). And a system
call passes its arguments in `x0` onwards ([ADR-0013](adr/0013-syscall-convention.md)).

There are also 32 floating-point and SIMD registers of 128 bits. The kernel is compiled never to touch them, so
that it need not save them on every entry ([ADR-0007](adr/0007-no-fp-simd-in-kernel.md)).

### 2.2 Exception levels

AArch64 has four levels of privilege, called *exception levels*. A higher number may do more. The PDP-11's
equivalent is the two-valued kernel or user mode field in its processor status word.

| Level | Meant for | In this system |
|---|---|---|
| EL0 | Applications | User programs |
| EL1 | An operating system kernel | The kernel |
| EL2 | A hypervisor, which runs several kernels | Where the firmware hands over. The kernel leaves it in its first few instructions and never goes back |
| EL3 | Secure firmware | Not used |

There is no instruction that lowers the level. The only way down is `eret`, "return from exception", which loads
the pc and the processor state from two registers that normally hold what an exception interrupted. So `boot.s`
fills in those two registers by hand (`ELR_EL2` with an address, `SPSR_EL2` with "EL1, interrupts masked") and
executes `eret`. Every entry to a user program is the same instruction, one level further down. Before leaving
EL2, `boot.s` also sets EL2's controls (`HCR_EL2`, `CPTR_EL2`) so that EL1 runs in AArch64 and nothing done at
EL1 or EL0 is ever referred back to EL2.

Each level has its own stack pointer. A user program's is `SP_EL0`, and the kernel's is `SP_EL1`, so the kernel
never runs on a stack a user program chose.

### 2.3 Exceptions and the vector table

*Exception* is AArch64's one word for everything that makes the processor stop what it is doing and enter the
kernel. There are four kinds:

| Kind | What causes it | What the kernel does |
|---|---|---|
| Synchronous | The instruction being executed: `svc` (a system call), a *fault* (an address that is not mapped or not allowed, an instruction the processor will not carry out), a breakpoint | Carries out the system call, or sends the program a signal. A fault in the kernel's own code is a bug, and a panic |
| IRQ | A device asking for attention: an *interrupt* | Asks the interrupt controllers which device ([section 6](#6-interrupts)) |
| FIQ | A second, higher-priority class of interrupt | Nothing: the kernel routes no device to it |
| SError | The hardware reporting an error after the event | Panics |

When an exception is taken to EL1 the processor itself does very little:

1. saves the interrupted pc in `ELR_EL1` and the interrupted processor state in `SPSR_EL1`;
2. records why in `ESR_EL1`, the *syndrome* register (bits 31 to 26 give the class of exception, and for `svc`
   the low bits hold the number written in the instruction), and for a fault the offending address in `FAR_EL1`;
3. masks interrupts, moves to EL1, and switches to `SP_EL1`;
4. jumps to one of 16 slots in the *vector table*, whose address the kernel has put in `VBAR_EL1`.

The slot is chosen by where the processor was and by the kind of exception. Each slot is `0x80` bytes, room for
32 instructions, so the table is `0x800` bytes long and must start on a multiple of `0x800`.

| Slots | Offset | Taken from | In this system |
|---|---|---|---|
| 0 to 3 | `0x000` | EL1, while using `SP_EL0` | Never: the kernel does not run that way |
| 4 to 7 | `0x200` | EL1, using `SP_EL1` | The kernel itself was interrupted |
| 8 to 11 | `0x400` | EL0, in AArch64 | A user program was interrupted |
| 12 to 15 | `0x600` | EL0, in AArch32 | Never: there are no 32-bit programs |

Within each group the four slots are synchronous, IRQ, FIQ and SError, in that order. So slot 8 is a system call
or a fault in a user program, and slots 5 and 9 are a device interrupt. Saving the general registers, calling
the kernel, restoring them and executing `eret` are all left to software: `vectors.s`. The PDP-11 differs in one
way that shapes the kernel's code: there, each device interrupts through a vector of its own, so the hardware
picks the handler. Here every device arrives at the same slot and the kernel has to ask which it was.

### 2.4 System registers

The processor's controls are not in memory. They are *system registers*, each with a name, read with the
instruction `mrs` and written with `msr`. The suffix of a name is the lowest exception level allowed to use it:
`TTBR0_EL1` is the kernel's, and a user program that touches it faults. These are the ones the kernel uses:

| Registers | What they hold | Used in |
|---|---|---|
| `CurrentEL` | The current exception level, in bits 3 and 2 | `boot.s` |
| `MPIDR_EL1` | Which core this is. On this SoC the low two bits are the core number, 0 to 3 | `boot.s` |
| `HCR_EL2`, `CPTR_EL2`, `CNTVOFF_EL2`, `SPSR_EL2`, `ELR_EL2` | EL2's settings, written once on the way down to EL1 (2.2) | `boot.s` |
| `VBAR_EL1` | The address of the vector table | `boot.s` |
| `ELR_EL1`, `SPSR_EL1`, `ESR_EL1`, `FAR_EL1` | What an exception interrupted, and why (2.3) | `vectors.s` |
| `SP_EL0` | The user program's stack pointer, as seen from the kernel | `vectors.s` |
| `DAIF` | The four mask bits of PSTATE. `msr daifset, #2` sets the I bit and masks interrupts; `msr daifclr, #2` clears it | `machine.rs`, `vectors.s`, `boot.s` |
| `SCTLR_EL1`, `TCR_EL1`, `MAIR_EL1`, `TTBR0_EL1`, `TTBR1_EL1` | The memory management unit (2.5) | `boot.s`, `machine.rs` |
| `CNTFRQ_EL0`, `CNTVCT_EL0`, `CNTV_CVAL_EL0`, `CNTV_CTL_EL0` | The generic timer (2.6) | `timer.rs` |

The mask is one bit: interrupts are held off or they are not. V6 was written for a processor with eight priority
levels, and how its `spl` calls are fitted to one bit is [ADR-0006](adr/0006-one-interrupt-level.md).

### 2.5 The MMU, page tables and the TLB

With the *memory management unit* (MMU) off, an address in a program is a location in memory: a *physical*
address. With it on, every address the processor uses is a *virtual* address, and the hardware translates it to
a physical one on each access, using tables the kernel writes. A translation can also refuse: no mapping, or
read-only, or not executable, or for the kernel only. A refusal is a fault (2.3). This is what keeps a user
program out of the kernel's memory and out of other programs'.

**Pages and tables.** Memory is mapped in *pages* of 4 KiB. The mappings live in memory as a tree of *page
tables*, and the processor walks the tree by itself. Each table is one page holding 512 entries of eight bytes,
and nine bits of the address choose the entry at each level. The kernel configures addresses of 39 bits, which
makes three levels:

```
 virtual address, 39 bits:   |  9 bits  |  9 bits  |  9 bits  |  12 bits       |
                               level 1    level 2    level 3    offset in page
 one entry covers:               1 GB       2 MiB      4 KiB
```

An entry at level 1 or 2 either holds the address of the next table down, or maps its whole range at once as a
*block*. An entry at level 3 maps one page. Every mapping entry also carries the permissions: whether user mode
may use it, whether it is read-only, and whether it may be executed in kernel mode and in user mode
(the constants at the top of `mmu.rs` name each bit).

**Two halves.** AArch64 divides the 64-bit address space into a low half, whose addresses begin with zeros, and a
high half, whose addresses begin with ones, with an unusable gap between. Each half has its own root table:
`TTBR0_EL1` points at the tree for the low half and `TTBR1_EL1` at the tree for the high half. `TCR_EL1` sets the
size of each half (here 2^39 bytes, 512 GB) and the page size. The kernel lives in the high half and each user
process in the low half, so a process switch changes one register
([ADR-0011](adr/0011-kernel-high-half.md)); the layout is drawn in [architecture.md](architecture.md), section 4.

**Kinds of memory.** An entry also says whether it maps ordinary memory, which the processor may cache, or
device registers, where every read and write must reach the device, once and in order. `MAIR_EL1` defines the
kinds and the entry picks one by number.

**Switching it on.** `SCTLR_EL1` has the bit that turns the MMU on, the bits that turn the caches on, and a bit
(`WXN`) that makes every writable page non-executable whatever its entry says. `boot.s` sets them all.

**The TLB.** Walking three tables on every access would be slow, so the processor keeps recent translations in a
cache, the *translation lookaside buffer*. It does not notice when the kernel changes a table or a root register:
the kernel must tell it to forget, with a `tlbi` instruction. `boot.s` and `machine.rs:loadvm` discard everything
(`tlbi vmalle1`) whenever they change which tables are in use.

### 2.6 The generic timer

Every core has a *generic timer*, part of the processor and reached through system registers, not memory. It is a
64-bit counter that only counts up, and a compare value:

| Register | What it is |
|---|---|
| `CNTFRQ_EL0` | How many times a second the counter advances. A number left there by the firmware; the processor does not act on it |
| `CNTVCT_EL0` | The counter |
| `CNTV_CVAL_EL0` | The compare value |
| `CNTV_CTL_EL0` | Control: bit 0 enables the timer, bit 1 masks its interrupt |

The timer asks for an interrupt for as long as the counter is at or past the compare value. Two things follow.
There is no periodic mode: for a steady tick, the kernel sets a new compare value at every interrupt. And the
request does not go away by itself: moving the compare value ahead of the counter is also how the interrupt is
acknowledged. The PDP-11's clock, by comparison, interrupted on every cycle of the mains with no help.

A core has several such timers. The kernel uses the *virtual* one (the `V` in the names above), which a kernel at
EL1 may always use. Its counter is the physical counter less an offset that EL2 owns, `CNTVOFF_EL2`, which
`boot.s` sets to zero on its way through EL2.

## 3. How the Pi starts

The Pi does not start the way a PC does. When power is applied the Arm cores are held still and the **GPU** runs
first:

1. The GPU runs a small program from ROM inside the SoC. It reads `bootcode.bin` from the first partition of the
   SD card, which must be a FAT filesystem.
2. `bootcode.bin` loads `start.elf`, the GPU's firmware proper (`fixup.dat` goes with it).
3. `start.elf` reads `config.txt`, a text file of settings. Told that the kernel is 64-bit (`arm_64bit=1`), it
   looks for a file called `kernel8.img` and copies it into memory at physical address `0x80000`.
4. It releases the Arm cores, which run a few instructions of the firmware's own and then jump to `0x80000`.

The firmware does not understand executable file formats. `kernel8.img` is a raw image: the bytes of the kernel
exactly as they must sit in memory, with the first instruction first. [build.md](build.md) says how it is made.

This is the state of the processor when the kernel's first instruction (`boot.s:_start`) runs, and what `boot.s`
does about each item:

| On entry | What `boot.s` does |
|---|---|
| **The pc is `0x80000`,** a physical address, and the MMU is off | The kernel is linked to run at a high virtual address, so until the MMU is on `boot.s` uses only pc-relative addresses. It then installs the first page tables, turns the MMU on and jumps to the high address |
| **The exception level is EL2** | Drops to EL1 (2.2). If it finds itself at EL1 already, it carries on |
| **Which cores arrive depends on the firmware.** Older firmware started all four at `0x80000`. Current firmware, and QEMU, hold cores 1 to 3 back themselves | Reads the core number from `MPIDR_EL1`. Cores 1 to 3 go to sleep in a loop for ever; core 0 continues |
| **There is no stack,** and memory holds whatever it held | Points `sp` at a stack reserved in the kernel image, and clears the kernel's zero-initialised data |
| **No vector table is installed** | Puts the address of `vectors` in `VBAR_EL1` |

`boot.s` relies on nothing else, and the kernel asks the firmware nothing afterwards: this is why the size of
memory is a constant ([section 1](#1-the-board-and-its-system-on-chip)). With all that done, `boot.s` unmasks
interrupts and calls `main`. The whole sequence, with the V6 start-up code it corresponds to
(`sys/conf/m40.s:start`), is in `docs/notes/001-boot.md` and `docs/notes/006-mmu.md`.

In QEMU none of the firmware runs. QEMU itself puts the image at `0x80000` and starts core 0 there, so steps 1 to
4, the SD card and `config.txt` have never been exercised by this project.

## 4. The physical memory map

These are physical addresses: what the processor's address lines carry, and what the kernel's page tables map
to. Once the MMU is on, the kernel never uses them directly: it reaches physical address `a` at the virtual
address `a + KERNBASE` (`mmu.rs:p2v`), which is why the device addresses in the code are wrapped in `p2v(...)`.

| Physical address | What is there | How the kernel maps it |
|---|---|---|
| `0x0000_0000` to `0x0007_FFFF` | Memory below the kernel. The kernel leaves it alone | Read-only, as part of the kernel's first 2 MiB block |
| `0x0008_0000` | The start of `kernel8.img`, where the firmware loads it: the kernel's code and constants | Read-only, executable |
| `0x0020_0000` | The kernel's data: initialised data (the RAM disk is part of it), zero-initialised data, the boot stack | Read/write, never executable |
| end of the kernel to `0x0800_0000` | Free memory, handed out a page at a time. `0x0800_0000` is 128 MiB, `PHYSTOP` | Read/write, never executable |
| `0x0800_0000` to `0x3EFF_FFFF` | The rest of the gigabyte. Not used. On a real Pi the GPU keeps some of the top of it | Read/write, never executable |
| `0x3F00_0000` to `0x3FFF_FFFF` | **The SoC's peripherals** | Device memory |
| `0x3F00_B000` | The BCM2835 interrupt controller ([section 6](#6-interrupts)) | |
| `0x3F20_1000` | The PL011 UART ([section 5](#5-the-serial-port)) | |
| `0x4000_0000` | **The BCM2836 local peripherals:** per-core interrupt and timer routing ([section 6](#6-interrupts)) | Device memory, one 1 GB block |
| above `0x8000_0000` | Nothing the kernel uses | Not mapped: any access faults |

The kernel maps the first gigabyte in 2 MiB blocks (`mmu.rs:KL2`), so what is allowed can change only at a
2 MiB boundary. That is why the kernel's writable data starts at `0x0020_0000` and not straight after its code:
a block is writable or executable, never both (`kernel/link.ld`).

**Reading Broadcom's document.** The BCM2835 peripherals manual gives every register a *bus address* beginning
`0x7E`. That is its address on the SoC's internal bus. On the Pi 3 the processor sees the same register at the
physical address beginning `0x3F`: the PL011, documented at `0x7E20_1000`, is at `0x3F20_1000`.

## 5. The serial port

The system's terminal is a serial line: three wires (send, receive, ground) from the board to another computer
running a terminal program. The device at the Pi's end is a *UART*, which turns bytes into the bits on the wire
and back.

### Two UARTs, one pair of pins

The SoC has two UARTs, and the firmware decides which is connected to the header's serial pins.

| | PL011 ("UART0") | Mini UART ("UART1") |
|---|---|---|
| What it is | A full UART: Arm's standard design, used in many chips, with its own manual | A cut-down UART of Broadcom's own |
| Speed | Has its own clock | Depends on a clock the firmware varies, so its baud rate moves unless that clock is held fixed |
| On a 3 B or 3 B+, by default | Given to the Bluetooth chip | On the header pins |
| In QEMU | The serial console | |

The system uses the PL011 ([ADR-0005](adr/0005-pl011-console.md)): it is a full UART with a steady speed, and
it is the one QEMU presents as the console. The cost is one line in `config.txt` on a real board, to take it
back from Bluetooth ([section 10](#10-on-a-real-pi-the-serial-cable-and-the-sd-card)). The record says to think
again if the real hardware makes the mini UART easier.

### The PL011 registers the kernel uses

The PL011 is at physical `0x3F20_1000`. Its registers are 32 bits wide, four bytes apart. The device has many;
these are the ones `uart.rs` names.

| Offset | Name | What it does |
|---|---|---|
| `0x00` | `DR`, data | Writing a byte queues it to be sent. Reading takes the oldest received byte |
| `0x18` | `FR`, flags (read-only) | Bit 4, `RXFE`: nothing has been received. Bit 5, `TXFF`: no room to send another byte yet |
| `0x38` | `IMSC`, interrupt mask | One bit for each condition that may raise the UART's interrupt. Bit 4: a character has been received. Bit 6: received characters have been waiting for a while. Bit 5 is the matching bit for the transmitter |

Three facts about the device explain the code:

- **It has a queue (a FIFO) in each direction.** So one receive interrupt may stand for several characters, and
  the handler reads `DR` until `RXFE` says the queue is empty. V6's console interface, the KL11, held one
  character.
- **Reading `DR` is what withdraws the receive interrupt.** There is nothing separate to acknowledge.
- **With the queues enabled, "a character has been received" is raised only once several have collected.** The
  "waiting for a while" condition delivers the last few of a burst, which is why the kernel asks for both.

The kernel's own messages (`printf`, `panic`) are sent by polling: wait until `TXFF` is clear, then write `DR`
(`uart.rs:ready` and `xmit`, used by `prf.rs:putchar`). That works with interrupts off and in a panic, and it is
what V6 does (`sys/ken/prf.c:putchar`). How terminal input and output are otherwise driven is the terminal
driver's business: see [architecture.md](architecture.md).

**The kernel does not set the line up.** It never writes the baud rate or the character format. QEMU's PL011
works from reset, and on a real board the firmware is expected to have set it to 115200 baud, 8 data bits, no
parity, 1 stop bit when the PL011 is the primary UART. That expectation is untested.

## 6. Interrupts

Every device's interrupt enters the kernel as the same IRQ exception (2.3). Which device it was, the kernel
finds out by reading an *interrupt controller*: the hardware that gathers the devices' requests into the
processor's one IRQ input. Most Arm boards have a standard one, the GIC. The Pi 3 does not. It has two of
Broadcom's, one behind the other:

```
 generic timer of core 0 ──── CNTVIRQ ─────────────────────┐
 (inside the processor)                                    ▼
                                                  ┌──────────────────┐
 PL011 ── line 57 ──> ┌──────────────────┐        │ BCM2836 "local"  │
 SD, USB, ...  ─────> │ BCM2835          │ ─────> │ controller       │ ── IRQ ──> core 0
 (64 numbered lines)  │ controller       │  one   │ 0x4000_0000      │
                      │ 0x3F00_B000      │  line  └──────────────────┘
                      └──────────────────┘
```

- **The BCM2835 controller** is the older one, from the SoC of the first Pi, which had one core. Each device in
  the peripheral block is one numbered line into it. The PL011 is line 57.
- **The BCM2836 local controller** was added when the SoC gained four cores. It has a set of registers for each
  core. The things that belong to a core, its generic timers among them, come straight into it, and the whole of
  the older controller arrives as a single input. After reset that input is delivered to core 0, and the kernel
  leaves it so.

The registers the kernel uses, with the names the code gives them:

| Address | Register | What it does | In the code |
|---|---|---|---|
| `0x4000_0040` | Core 0 timers interrupt control | Which of core 0's timer interrupts are passed to it. Bit 3: the virtual timer, as an IRQ | `timer.rs:TIMER_INT_CTRL0` |
| `0x4000_0060` | Core 0 IRQ source (read-only) | Which interrupts are pending for core 0. Bit 3: the virtual timer | `timer.rs:IRQ_SOURCE0` |
| `0x3F00_B208` | IRQ pending 2 (read-only) | Which of lines 32 to 63 are asking. Line 57 is bit 25 (57 − 32) | `uart.rs:IRQ_PENDING_2` |
| `0x3F00_B214` | Enable IRQs 2 | Writing a 1 bit allows that line to interrupt. Zero bits change nothing, so one line can be enabled without reading the register first | `uart.rs:ENABLE_IRQS_2` |

**How a timer interrupt arrives.** The kernel sets a compare value, enables the timer, and sets bit 3 of the
timers interrupt control register (`timer.rs:restart`). When the counter reaches the compare value, the local
controller raises core 0's IRQ. The processor takes the exception through slot 5 or 9 of the vector table, and
`trap.rs:trap` reads the IRQ source register: bit 3 set means the clock (`timer.rs:pending`). Setting the next
compare value withdraws the request.

**How a UART interrupt arrives.** The kernel sets the receive bits in the UART's own mask register and enables
line 57 in the BCM2835 controller (`uart.rs:klopen`). So there are two gates, and both must be open. When a
character arrives the UART raises line 57, the BCM2835 controller raises its one line into the local
controller, and that raises core 0's IRQ: the same exception as the clock's. `trap` reads IRQ pending 2: bit 25
set means the UART (`uart.rs:pending`). Reading the characters out withdraws the request.

`trap` asks both questions on every IRQ, because both devices may be asking at once. Both requests are
*level-triggered*: each stays raised until its cause is dealt with, so a handler that returned without doing so
would be interrupted again at once.

Interrupts reach the processor only while the I bit of PSTATE is clear (2.4). The processor sets the bit itself
on entry to an exception, so a handler is not interrupted in its turn unless it chooses to be.

## 7. The timer

The kernel's clock is the virtual generic timer of core 0 (2.6), delivered as described in
[section 6](#6-interrupts). The kernel asks for 60 interrupts a second (`param.rs:HZ`), V6's figure, which on
the PDP-11 was the frequency of the mains.

What differs between machines is how fast the counter runs, and `timer.rs` reads that from `CNTFRQ_EL0` and
never assumes it. QEMU reports 62.5 MHz. A real Pi 3 is expected to report 19.2 MHz
(`docs/notes/004-clock-interrupt.md`). The kernel trusts the firmware to have set the register, and that has not
been tested on hardware.

The SoC has other timers in its peripheral block, described in Broadcom's manual. The kernel does not use them.

## 8. Storage

The board's only storage is a microSD card. The firmware reads its own files and `kernel8.img` from the card
([section 3](#3-how-the-pi-starts)), and after that nothing touches it: **the kernel has no SD card driver.**

Until it has one, the root filesystem is a *RAM disk*: a filesystem image built on the build machine, carried
inside `kernel8.img`, and used in memory ([ADR-0016](adr/0016-ram-disk-root.md)). So nothing written while the
system runs survives a restart. The driver is planned in [roadmap.md](roadmap.md), milestone 12. Because the
firmware needs a FAT partition first on the card, the system's own filesystem will go in a second partition.

## 9. QEMU, and where it differs from the board

QEMU is an emulator: a program that behaves like the hardware, so that the kernel can be run and debugged on the
build machine. `make run` starts it as

```
qemu-system-aarch64 -M raspi3b -kernel kernel/kernel8.img -display none -serial stdio
```

`-M raspi3b` selects QEMU's model of the Raspberry Pi 3 B: four Cortex-A53 cores, 1 GB of memory, and the SoC's
devices at the same addresses. This system relies on its generic timer, its two interrupt controllers and its
PL011, which `-serial stdio` connects to the terminal `make run` was typed in. `-kernel` makes QEMU load the
image at `0x80000` itself, in place of the firmware.

**The rule: when QEMU and the real board disagree, the real board is right.** QEMU is a model of the hardware,
and a forgiving one. Code that works in QEMU has passed a necessary test, not a sufficient one. These are the
differences the project's notes record. The column for the real board is expectation: none of it has been seen,
because the system has not run on a Pi.

| | In QEMU | On the real board, as expected | Recorded in |
|---|---|---|---|
| Model | A 3 B | A 3 B+ ([section 11](#11-the-3-b-against-the-3-b)) | |
| Loading | QEMU loads the image. No firmware, no `config.txt`, no SD card | The firmware does ([section 3](#3-how-the-pi-starts)). Not known: whether it is content with an image of a few MiB, though kernels are routinely far larger | notes 001, 013 |
| Cores 1 to 3 | Held back by QEMU, so they never reach `_start`, and the code that parks them has never run | Held back by current firmware too; older firmware lets them through | note 001 |
| Which UART is on the pins | The PL011, with nothing to configure | The mini UART, unless `config.txt` says otherwise | note 001 |
| UART set-up | Works from reset | Depends on the firmware having set the speed and format ([section 5](#5-the-serial-port)) | note 001 |
| UART receive queue | The path where characters wait in the queue for the "waiting for a while" interrupt has not been exercised | The firmware may leave the queues enabled, and then that path matters | note 009 |
| Timer frequency | 62.5 MHz | 19.2 MHz | note 004 |
| Timer compare value at start | | May hold anything. `timer.rs:restart` checks for a value that makes no sense and starts afresh | note 004 |
| Caches | Not modelled, so the bits that turn them on are untested | Real. If the Pi hangs silently at start-up, suspect the steps that turn the MMU on first | note 006 |
| Size of memory | | The GPU has part of the gigabyte, and touching its part does not fault, so memory cannot be sized by probing | note 007 |

The notes are in [notes/](notes/), by number.

## 10. On a real Pi: the serial cable and the SD card

None of this has been tried. It is taken from `docs/notes/001-boot.md`, and the first run on hardware may show
that more is needed. When it has been done, the steps go in [build.md](build.md).

**The cable.** A USB-to-serial adapter with **3.3 V** signals connects the board to the build machine. The PL011's
pins are on the 40-pin header:

| Header pin | Signal | Connect to the adapter's |
|---|---|---|
| 6 | Ground | Ground |
| 8 | GPIO14, TXD: the Pi sends | RX |
| 10 | GPIO15, RXD: the Pi receives | TX |

Do not connect the adapter's power pin. The terminal program on the build machine is set to 115200 baud, 8 data
bits, no parity, 1 stop bit ("8N1").

**The SD card** needs, in its FAT partition:

- the firmware files `bootcode.bin`, `start.elf` and `fixup.dat`;
- this system's `kernel8.img`;
- `config.txt`, with these two settings:

| Setting | Why |
|---|---|
| `arm_64bit=1` | Start the cores in AArch64 and load `kernel8.img` |
| `dtoverlay=disable-bt` | On a 3 B+ the firmware gives the PL011 to the Bluetooth chip and puts the mini UART on pins 8 and 10. This puts the PL011 back on them |

## 11. The 3 B against the 3 B+

The target is the 3 B+ and QEMU emulates the 3 B. As far as the manuals go, the two are the same machine to
this kernel: the same four cores, the same 1 GB, the same peripherals at the same addresses, the same two
interrupt controllers, the same way of starting. What differs is outside what the kernel touches:

| | 3 B | 3 B+ |
|---|---|---|
| SoC | BCM2837 | BCM2837B0, a later revision of the same chip, in a package that sheds heat better |
| Clock speed of the cores | 1.2 GHz | 1.4 GHz |
| Ethernet | 100 Mbit/s | Gigabit, though still reached through USB 2.0 |
| Wi-Fi and Bluetooth | 2.4 GHz | A different chip: 2.4 and 5 GHz |

That is not a test result. Whether the two are close enough will be known only when the system has run on the
3 B+, and until then the rule of [section 9](#9-qemu-and-where-it-differs-from-the-board) applies.

## 12. The manufacturers' documents

No page or section numbers are given here, because they change between issues. Search the document for the
register's name.

| Document | From | Use it for |
|---|---|---|
| *Arm Architecture Reference Manual for A-profile architecture* (DDI 0487) | [developer.arm.com](https://developer.arm.com/documentation/ddi0487/latest) | Everything in [section 2](#2-aarch64-the-ideas-the-kernel-depends-on): the exception model, every system register bit by bit, the page table format, the generic timer. Very large: look registers up by name |
| *PrimeCell UART (PL011) Technical Reference Manual* (DDI 0183) | [developer.arm.com](https://developer.arm.com/documentation/ddi0183/latest) | The PL011's registers ([section 5](#5-the-serial-port)) |
| *BCM2835 ARM Peripherals* | [datasheets.raspberrypi.com](https://datasheets.raspberrypi.com/bcm2835/bcm2835-peripherals.pdf) | The peripheral block: the older interrupt controller, both UARTs, the SD card controller. Written for the first Pi's SoC; the devices are the same, at different addresses ([section 4](#4-the-physical-memory-map)) |
| *BCM2836 ARM-local peripherals*, known as "QA7" | [datasheets.raspberrypi.com](https://datasheets.raspberrypi.com/bcm2836/bcm2836-peripherals.pdf) | The local interrupt controller at `0x4000_0000` ([section 6](#6-interrupts)) |
| The Raspberry Pi documentation | [raspberrypi.com/documentation](https://www.raspberrypi.com/documentation/) | The boot sequence, `config.txt`, which UART is where, the header's pins |
| The firmware files | [github.com/raspberrypi/firmware](https://github.com/raspberrypi/firmware), directory `boot/` | `bootcode.bin`, `start.elf`, `fixup.dat` |
| QEMU's documentation, "Raspberry Pi boards" | [qemu.org](https://www.qemu.org/docs/master/system/arm/raspi.html) | What `-M raspi3b` emulates and what it leaves out |

This project's own [notes](notes/) are the gentler way in: notes 001, 003, 004, 006 and 009 each introduce one
piece of this hardware at the moment the kernel first needed it, next to what V6 did on the PDP-11.
