# 009: Console input — the receive interrupt, a line queue, and `read`

**Step:** the kernel accepts typed characters, assembles them into lines, and gives a line to a process that asks
with `read`. The process sleeps until the line is complete.

**Files:** `kernel/src/uart.rs`, `kernel/src/tty.rs` (new), `sys2.rs`, `sysent.rs`, `trap.rs`, `main.rs`.

## The idea

Output is easy: the kernel has a byte and pushes it out. Input is the opposite problem. Characters arrive whenever
someone presses a key, which has nothing to do with what the CPU is doing at the time, and the process that wants
them usually asks long before they exist.

So input is split into two halves that meet at a queue:

- The **bottom half** runs in the **interrupt handler**, at the moment a character arrives. It cannot wait for
  anything. It puts the character in a queue and returns.
- The **top half** runs in the **process**, inside the `read` system call. If the queue has nothing complete, it
  sleeps. The bottom half wakes it.

This is the first real use of `sleep` and `wakeup`, and the shape is the same for every device driver: an
interrupt-time half, a process-time half, a queue between, and `sleep`/`wakeup` to synchronise them.

Terminals add one more idea: **line discipline**. A program reading a terminal normally wants whole lines, with the
user's typing mistakes already corrected. So the kernel, not the program, handles backspace, and does not release
anything to the reader until Enter is pressed. The kernel also **echoes**: the character you see when you type was
sent back by the kernel, not by the terminal and not by the program.

## How V6 did it

**The device (`sys/dmr/kl.c`).** The KL11 has a receive status register and a receive buffer that holds one
character. `klopen` sets the interrupt-enable bit. `klrint`, the receive interrupt handler, reads the character and
calls `ttyinput(c, tp)`.

**The line discipline (`sys/dmr/tty.c`)**, shared by every kind of terminal hardware:

- **`ttyinput`** (interrupt time): turn carriage return into newline; if the character is the interrupt or quit key,
  send a signal; append it to the **raw queue** `t_rawq`; if it is a newline or control-D, count a delimiter in
  `t_delct` and `wakeup(&tp->t_rawq)`; echo it by putting it on the output queue.
- **`canon`** (process time): `while (tp->t_delct==0) sleep(&tp->t_rawq, TTIPRI);` then copy one line from the raw
  queue to the **canonical queue**, applying erase (`#`) and kill (`@`) on the way. On a printing terminal a typed
  mistake cannot be removed from the paper, so V6 does not try: the `#` just stays visible and is applied later.
- **`ttread`**: call `canon`, then hand characters to the user with `passc` (which is `subyte` plus bookkeeping).

**Queues are clists.** A `clist` is a linked list of 6-character blocks drawn from one pool shared by all
terminals, with `getc` and `putc` in assembly (`m40.s`). It was a way to give 50 terminals queues without reserving
a full buffer for each.

**Output is interrupt-driven too.** `ttwrite` fills an output queue and sleeps when it is full; the transmit
interrupt (`klxint`) sends the next character and wakes the writer.

## What we do

### The device (`uart.rs`)

- `klopen()` sets two bits in the PL011's interrupt mask register (character received; characters waiting), and
  enables the UART's line in the interrupt controller.
- `klrint()` is the handler: read characters until the UART is empty, passing each to `ttyinput`. Reading the data
  register is what clears the interrupt.

**A second interrupt controller.** The timer reaches the CPU through the BCM2836 *local* controller (note 004). The
UART is one of 64 numbered lines into the older BCM2835 controller, whose single output is then one input of the
local controller. The PL011 is line 57. `uart::pending()` asks the BCM2835 controller whether line 57 is active,
and `trap` now asks both the timer and the UART on every IRQ.

### The line discipline (`tty.rs`) — TEMPORARY

Developer decision: a shortcut is fine if it is marked. `tty.rs` keeps V6's structure and names (`ttyinput` at
interrupt time, a raw queue, `delct`, `ttread` sleeping on the raw queue) and is otherwise a stand-in:

| V6 | Ours | Why |
|---|---|---|
| A `struct tty` per terminal | One set of statics | There is one terminal. |
| clists | A 256-byte array | Simplest queue that works. |
| Erase and kill applied in `canon`, at read time | Applied in `ttyinput`, as typed | So a video terminal can show the correction. This is how every later UNIX does it. |
| `#` erases, `@` kills | Backspace or DEL erases, control-U kills | What keyboards and people expect now. |
| Echo through the output queue | Echo with the polled `putchar` | No transmit interrupts yet. |
| DEL and control-backslash send signals | Nothing | No signals. |
| `stty` modes (raw, no echo, case mapping) | None | |
| Queue full: discard everything queued | Queue full: drop the new character | Simpler, and loses less. |

Control-D is kept as V6 has it: it ends the line without becoming part of it, so on an empty line `read` returns 0,
which is how a program sees end of file.

**The race that is not there.** `ttread` checks `delct` and then sleeps. If the newline's interrupt arrived between
the check and the sleep, the wakeup would be lost and the process would sleep forever with a line waiting. So
`ttread` masks interrupts (`spl6`) before the check, as V6's `canon` does with `spl5`. `sleep` itself lowers the
level only once the process is marked asleep, at which point a wakeup will find it.

### `read` (`sys2.rs`) — TEMPORARY

System call 3, V6's number. Like `write`, it ignores the file descriptor and goes straight to the terminal.
`subyte` is now in use: the kernel stores each character into the user's buffer only after checking the page table
says that user may write there.

## What was tested

In QEMU, by piping scripted keystrokes into the serial console, with the shell from the next step as the reader
(this commit's own user program never calls `read`):

- lines are delivered on Enter, and the reader sleeps until then;
- typed characters are echoed;
- backspace/DEL removes one character and control-U the whole line, on screen and in what is read;
- two lines typed before the first is read are delivered one per `read`, in order;
- control-D on an empty line reads as 0 bytes; control-D after text delivers the text with no newline;
- the clock keeps running throughout.

**Not tested:** real hardware. One thing to watch there: the firmware may leave the UART's FIFO enabled, in which
case the "character received" interrupt fires only after several characters, and the second mask bit (the receive
timeout) is what delivers the last ones. QEMU does not exercise that. Also not tested: a line longer than 256
characters, and `read` into a bad buffer.

## Decisions and open questions

- **Developer decision used here:** temporary shortcuts on the way to an interactive system.
- **To do properly later:** translate `sys/dmr/tty.c` and `kl.c` (clists, `struct tty`, the canonical queue,
  interrupt-driven output, signals from the keyboard, `stty`/`gtty`) and reach them through the file table and the
  device switch. `tty.rs` goes away then.
- **Security:** the input queue is bounded and every store into user memory goes through `subyte`. Input cannot
  yet interrupt or kill a runaway process: there is no interrupt key.
