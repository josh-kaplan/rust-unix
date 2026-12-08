# 004: The clock interrupt

**Step:** a timer interrupts the kernel 60 times a second, and the kernel counts seconds. This is the first device
interrupt, and the first time the kernel is interrupted and resumed.

**Files:** `kernel/src/timer.rs`, `kernel/src/clock.rs`, `kernel/src/param.rs`, `kernel/src/trap.rs`,
`kernel/src/main.rs`, `kernel/src/boot.s`.

## The idea

Without a clock interrupt a kernel only runs when something asks it to. A program in an infinite loop would keep the
CPU forever. The clock is what lets the kernel take the CPU back: a device that interrupts at a steady rate, whatever
is running. Everything time-related hangs off that one interrupt: the time of day, timeouts, CPU accounting, and the
decision to switch to another process.

## How V6 did it

**The hardware.** The KW11-L line clock is about as simple as a device gets. It is one register (`lks`, at `0177546`)
and it interrupts on every cycle of the mains supply: 60 times a second in the US, which is why `HZ` is 60 in
`sys/param.h`. A kernel sold in Europe had to be rebuilt with 50.

**Finding it (`sys/ken/main.c` 83–90).** There were two possible clocks at two addresses. `main` reads each address
with `fuiword`; a device that is not there causes a bus error, which `fuiword` turns into −1. If neither answers,
`panic("no clock")`.

**Starting it (`main.c` 106).** `*lks = 0115`. The bit that matters is bit 6, interrupt enable.

**The vector (`low.s`).** `kwlp; br6` then `kwlp: jsr r0,call; _clock`. The clock has its own vector, so the hardware
delivers it straight to `clock` at priority 6, which keeps out everything except the clock itself and higher.

**The handler (`sys/ken/clock.c:clock`).** Its header lists the jobs:

1. reprime the clock (`*lks = 0115` again, which clears the "interrupt happened" bit);
2. copy the switches to the display register;
3. run callouts (functions scheduled for a later tick; the tty driver uses them for delays);
4. charge the tick to the running process as user or system time, and bump its `p_cpu`;
5. count ticks in `lbolt`, and once a second: advance `time`, wake sleepers, recompute priorities, and every four
   seconds set `runrun` to force a reschedule.

## How we do it on the Pi

### Two pieces of hardware instead of one

- **The ARM generic timer** is inside each CPU core. It is not memory-mapped: you reach it through system registers
  with `mrs` and `msr`. It has a 64-bit counter that only ever counts up (`CNTVCT_EL0`), at a rate given by
  `CNTFRQ_EL0`, and a compare register (`CNTV_CVAL_EL0`). It asserts its interrupt whenever counter ≥ compare.
  There is no periodic mode: for a steady tick, the handler must set the next deadline every time.
- **The BCM2836 local interrupt controller**, memory-mapped at `0x4000_0000`, sits between the timers and the
  cores. One register chooses which timer interrupts reach core 0; another reports which are pending. The Pi 3 has
  no GIC, the interrupt controller most ARM boards use.

Each core has several generic timers. We use the **virtual** one. It is the one a kernel at EL1 is always allowed to
use, where the physical timer needs permission from EL2. The virtual counter is the physical counter minus an offset
that EL2 controls, so `boot.s` now sets that offset (`CNTVOFF_EL2`) to zero before leaving EL2.

### V6 against ours

| | V6 | Ours |
|---|---|---|
| Rate | Mains frequency, fixed by the power company | `CNTFRQ_EL0 / HZ` counter ticks; we keep `HZ` = 60 |
| Find the clock | Probe two addresses | Nothing to do: every core has one |
| Start and reprime | `*lks = 0115` | `timer::restart()` sets the next compare value |
| Acknowledge | Writing `lks` clears the done bit | Moving the compare value ahead of the counter drops the interrupt |
| Delivery | Own vector, straight to `clock` | The one IRQ vector, then `trap` asks the controller who it was |
| Keeping others out | Priority 6 from the vector's ps | The CPU masks all IRQs on entry |

**Vectored against non-vectored.** On the PDP-11 the device tells the CPU which vector to use, so the hardware does
the dispatch. AArch64 has a single IRQ vector for all devices, and software finds the culprit by reading the
interrupt controller. That is why `trap` now starts with "if this is an IRQ and the timer is pending, call `clock`".
As more devices arrive this becomes a small dispatch table.

**Level-triggered.** The timer keeps its interrupt line raised for as long as counter ≥ compare. If the handler
returned without moving the compare value, the interrupt would fire again at once, forever. `restart()` is therefore
both "schedule the next tick" and "acknowledge this one", as `*lks = 0115` is in V6.

**Where interrupts get switched on.** V6 enters `main` at processor priority 0, so interrupts are already allowed and
each device stays quiet until it is told to interrupt. We now do the same: `boot.s` unmasks IRQs just before `bl
main`, and nothing happens until `main` calls `timer::restart()`.

### A bug worth remembering: drift

The first version set each deadline as "one tick from now". In QEMU the kernel's seconds were 1.2 real seconds long.
Every interrupt is delivered slightly late, and "from now" adds that lateness to every tick, 60 times a second.
`restart()` now sets each deadline one tick after the *previous deadline*, so lateness does not accumulate. Measured
against host time afterwards: 20 kernel seconds in 20.0 real seconds. V6 never had this problem because its clock
was periodic in hardware.

### What `clock()` is so far

A skeleton, as `main` is. Of the jobs listed above it does 1 and the first half of 5: `lbolt` counts ticks and `time`
counts seconds. The rest are comments citing `clock.c` lines; they need processes and callouts. It is committed as
`port:`, not `translate:`, and the proper translation of `clock.c` replaces it later.

`time` is a single 32-bit value where V6 has `int time[2]`. The PDP-11 had no 32-bit integer, so V6 increments it by
hand: `if(++time[1] == 0) ++time[0];`. `lbolt` and `time` are atomics because both the interrupt handler and `main`
touch them, and Rust will not allow a plain shared mutable global without `unsafe`.

To make the clock visible, `main` ends with a **temporary** loop that idles and prints `time = N` when the second
changes. It stands in for `sched()` and goes away when that arrives.

## What was tested

- Built; `cargo fmt --check` and `cargo clippy --release` are clean.
- In QEMU: `time = 1`, `time = 2`, … appear once a second. Timestamped against the host over 20 seconds, each line
  arrived 1.00 s after the one before.
- That also exercises exception entry and return for real: about 1,200 interrupts, each resuming `main` mid-loop.
- **Not tested:** real hardware. Two things to watch there: the firmware must have set `CNTFRQ_EL0` (it does;
  expect 19.2 MHz where QEMU has 62.5 MHz), and the compare register may hold garbage at power-on, which the
  "start afresh" test in `restart()` is meant to cover.
- **Not tested:** an IRQ from any other source. It would fall through to "trap not expected" and panic.

## Decisions and open questions

- **Decided: the virtual timer**, not the physical one. Needs nothing from EL2 beyond a zero offset.
- **Decided: keep `HZ` = 60.** Nothing forces it now, but V6's arithmetic assumes it and there is no reason to
  change.
- **Open: priority levels (`spl`).** V6 has eight levels and uses `spl5()`, `spl6()` and so on to hold off specific
  devices. AArch64 gives us one bit: IRQs masked or not. The next code that needs `spl` (the process code does,
  heavily) forces a choice: collapse everything above 0 into "masked", or emulate levels through the interrupt
  controller. Collapsing is much simpler and is what xv6 does.
- **Security:** nothing new traded away. Handlers run with IRQs masked, so an interrupt cannot nest.
