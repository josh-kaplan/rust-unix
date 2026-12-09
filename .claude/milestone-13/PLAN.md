# Milestone 13: plan and design positions

The orchestrator's working plan. The public statement of the milestone is in `docs/roadmap.md`.

## How the work is run

- The orchestrator (the main session) runs one step at a time with ordinary subagents, in the foreground, so
  that it is there when they finish: one agent working on code in the main checkout, and at most two agents
  working on documents in a separate, documents-only worktree. Each agent gets a piece that finishes in about
  half an hour.
- Agents cannot commit. They stage their files and write a commit message; the orchestrator checks the gates,
  commits, adds the trailers and pushes, straight away. The machine has been reset twice, and each time
  everything unpushed was lost.
- A step is: implement (in pieces, each pushed), then one independent review, then fixes pushed as a `fix:`
  commit (code) and a `docs:` commit (documents only).
- The log at the end of this file says what is done.

## Steps, in order

| Id | Step | Note | Decision record | Commit tag |
|---|---|---|---|---|
| T1 | Kernel host tests: `cargo test` of the kernel's logic with stand-ins for the hardware | 027 | 0032 | build: |
| T2 | System tests: on-target test program, scenario transcripts, QEMU runner, the test plan | 028 | 0033 | build:, user:, docs: |
| K1 | `clock.c` in full: callouts, `timeout`, per-process times, priorities | 029 | none | translate: |
| K2 | Time system calls: `sslep` (sleep), `times`, `nice`, `stime`, `profil` (+ `m40.s:incupc`) | 030 | none | translate: |
| K3 | Users and permissions: `getuid` `setuid` `getgid` `setgid` `chmod` `chown`, `fio.c:owner` | 031 | none | translate: |
| K4 | Terminal: clists (`m40.s` getc/putc, `cinit`), `tty.c`, `partab.c`, `kl.c` on the PL011, `stty`/`gtty`, `sys.c` | 032, 033 | 0034 | translate:, port: |
| K5 | Processes that grow: `sbreak`, `grow`, `expand`; `u_tsize`/`u_dsize`/`u_ssize`; `estabur` | 034 | 0035 | translate: |
| K6 | Shared text: `text.c` | 035 | 0036 | translate: |
| K7 | Signals in full: functions (`psig`), `core`, `ptrace`/`stop`/`procxmt` | 036, 037, 038 | 0037 (supersedes 0029), 0038 | translate: |
| K8 | Mount: `smount`, `sumount`, `getmdev`; a second RAM disk | 039 | 0039 | translate: |
| K9 | The rest: `physio` and a raw RAM disk, `mem.c`, `deverror`, `schar`, `nodev`, `nullsys`, leftovers; fixes for bugs found | 040 | 0040 | translate:, fix:, security: |
| D | Documents for people | 041 | none | docs: |

## Design positions

Starting positions, written after reading the kernel and the V6 source. An implementer verifies each against
the code, improves it, and reports plainly where it was wrong.

### D1. Kernel host tests (T1)
See `designs/t1-host-tests.md`.

### D2. System tests (T2)
See `designs/t2-system-tests.md`.

### D3. The clock (K1, K2)
- Literal translation of `clock.c`. `clock` is given what V6's gets from the stack: whether the interrupted
  code was in user mode, and its pc (for profiling).
- The tests `(ps&0340) != 0` (was the interrupted code at a raised priority?) are always false here: with one
  interrupt level (ADR-0006) an interrupt cannot arrive while interrupts are masked. Dropped, and said so.
  `spl5()`/`spl1()` inside `clock` have no counterpart.
- `callout` is a static table (NCALL = 20) of atomics. A function is stored without `unsafe` if possible (for
  example an index into a small table of the functions that may be called out); otherwise a function pointer in
  an atomic with a one-line `unsafe` to call it.
- V6 calls `psig` from the clock once a second for a process in user mode. Our `trap` already looks for signals
  after every trap from user mode; keep ours and say so.
- `sslep` sleeps at PSLEP (>= 0): it must return when `sleep` returns true (ADR-0028).
- `times`: the buffer copied out has exactly V6's layout (two 16-bit, two 32-bit with V6's word order for
  longs, as `stat` does it). In-memory counters may be wider.
- `profil`/`incupc`: translate; the counters in the user's buffer are 16-bit as in V6.
- `wait` adds the dead child's times to the parent's; `fork` zeroes the child's (both left out today).
- `newproc` leaves the child's `p_pri` and `p_cpu` as the slot's last owner left them (in V6 too, but there the
  child passes through `setpri` at the end of `trap`; ours starts in `forkret`). Decide and record.

### D4. The terminal (K4)
- Literal translation of `tty.c` (cinit, canon, ttyinput, ttyoutput, ttstart, ttrstrt, ttread, ttwrite,
  flushtty, wflushtty, gtty, stty, sgtty, ttystty), `tty.h`, `partab.c`, and `m40.s` getc/putc on clists. One
  `struct tty` per line in a static table of atomics, named by index. clists as V6: a shared pool of small
  blocks, with V6's pointer arithmetic turned into index arithmetic.
- `kl.c` on the PL011 (in `uart.rs`, where klopen etc. already are): receive interrupt as now; **transmit by
  interrupt** through `t_outq`, `ttstart` and `klxint`. Kernel `printf` stays polled, as V6's.
- PL011 facts to respect (QEMU's model AND the real chip): the TX interrupt is raised when the FIFO level
  *crosses* the watermark (or, FIFOs off, when the holding register empties), not merely because the transmitter
  is idle, so the first character must be written from the top half by `ttstart`. QEMU's model raises the TX
  interrupt status after every write and transmits instantly (TXFF never set). The handler must clear the
  interrupt (ICR) before refilling. With FIFOs on, one character per call may never cross the watermark, so
  `ttstart` fills while the transmitter is not full. `klxint`'s `c_cc == TTLOWAT` test must then become `<=`
  (several characters go per call), marked as a difference.
- Keys of a modern keyboard (Provisional decision record): interrupt control-C (as now), quit control-\ (V6),
  end of file control-D (V6), erase DEL 0177 (what the Backspace key sends), kill control-U; erase and kill
  remain settable with `stty` as in V6. Default modes ECHO|CRMOD (no LCASE, no XTABS).
- V6 applies erase and kill in `canon`, when the line is read, and echoes the erase character as typed. A
  literal echo of DEL shows nothing, and the stand-in rubs characters out on screen today. So: the `translate:`
  commit is literal; a following `port:` commit adds "CRT erase" (echo erase as backspace-space-backspace, and
  kill likewise for the whole line, never past what was typed on the current line: a count per tty), small and
  marked "No V6 original".
- `p_ttyp` holds the tty's index in a form in which 0 still means "none".
- `sys.c` (`/dev/tty`) needs `u_ttyp`, `u_ttyd`. A `stty` user program. Raw mode makes single-key reads possible.
- Known faults of the stand-in the translation removes: a false end of file after a part line ended with
  control-D; typed-ahead input surviving the last close; echo busy-waiting inside the interrupt handler.

### D5. Processes that grow (K5)
- No contiguous image and no swapping, so V6's `expand` (resize the one piece of core) has no literal form; its
  job is done by mapping and unmapping pages. `sbreak` and `grow` keep V6's structure and checks.
- `u_tsize`, `u_dsize`, `u_ssize` in pages. Text is the read-only segments, data runs from the first writable
  segment to the break, the stack is `u_ssize` pages below USTACK. `exec` requires the layout `user/link.ld`
  produces: read-only segments first, then writable ones, each on a page boundary.
- `estabur(nt, nd, ns)` keeps V6's role as the one place that checks the three sizes fit: data below the stack,
  the total within memory (`maxmem`).
- `sbreak`: the argument is the new break address. Growing maps cleared pages; shrinking unmaps and frees them
  and flushes the TLB for the running address space. Out of memory is ENOMEM (V6 would swap).
- `grow(sp)`: called on a fault from user mode when the stack pointer is below the stack (V6's rule: it tests
  sp, not the fault address), and from `psig` before pushing. AArch64 restarts the faulting instruction by
  itself, so V6's `backup` (PDP-11) is dropped. SINCR in pages. A wild sp must fail the estabur check, not
  allocate. Check the rule against Rust's stack probes on this target.
- The user library gets `brk`/`sbrk` and the linker symbol for the end of the program.

### D6. Shared text (K6)
- `text.c` minus swapping: `xalloc`, `xfree`, `xccdec`; `xswap` dropped. NTEXT table, `p_textp`, `ITEXT` on the
  inode; writing a running program's file is ETXTBSY.
- Under page tables a text entry owns its pages through **a page table of its own** (`x_caddr` becomes the
  physical address of that prototype table). Attaching a process copies the prototype's entries into the
  process's table with a software bit (one of the entry bits the hardware ignores) meaning "shared, not mine".
  `freevm` skips shared pages; `copyvm` (fork) shares them instead of copying. Freeing the text frees the
  prototype and its pages.
- "Text" for an ELF file is its PT_LOAD segments without PF_W. The first exec reads them from the file; later
  execs of the same inode attach. The inode stays locked through exec, which serialises two execs of one file,
  as in V6.
- `x_ccount` is kept and always moves with `x_count`. The sticky bit (ISVTX) kept the text on the swap device;
  with no swap device it is stored and has no effect.
- exec keeps "build the new image before freeing the old" (ADR-0021): attach the new text, release the old one
  at the commit point.

### D7. Signal functions (K7) — supersedes ADR-0029
- As close to V6 as the machine allows. V6's kernel pushes only pc and ps on the user stack and sets pc to the
  function; V6's *library* (`source/s4/signal.s`, `tvect`) saves and restores the registers around the handler
  and returns with the `rtt` instruction, which pops pc and ps.
- AArch64 has no instruction that pops pc: a jump needs a register, and at an asynchronous signal every register
  may be in use. So the last step needs the kernel: **one new system call that does what `rtt` does** (pop pc
  and the condition flags from the user stack) and changes no register. Proposed number 49 (the first unused in
  V6's table), kernel function `rtt`.
- `psig` is then literal: `n = sp - 16; grow(n); suword(n+8, ps); suword(n, pc); sp = n; pc = p;`, with the
  action reset to 0 unless SIGINS/SIGTRC, exactly as V6.
- The user library gets the translation of V6's `signal.s`: a table of handlers (`dvect`) and per-signal entry
  stubs (`tvect`) that save x0-x18, x29, x30, call the Rust handler with the signal number, restore, and `svc`
  the new call. The value registered with the kernel is the stub's address (always even).
- Security: the popped ps is user data. Only the NZCV flags are taken from it; mode and interrupt mask are forced
  to user mode with interrupts on (compare procxmt's "assure user space"). `ssig` loses its TEMPORARY refusal.

### D8. core (K7)
- V6 writes the whole u area, then data and stack. Ours must not dump raw kernel memory (kernel stack, kernel
  addresses): the file gets a small defined header (magic, signal number, the saved registers, the three sizes
  and where data and stack begin), then the data, then the stack. V6's checks kept (regular file, writable,
  `u_uid == u_ruid`). The kernel's one-line fault message (TEMPORARY in `trap.rs`) is retired. How the header
  reaches the file without arbitrary kernel-space I/O (ADR-0017) is for the implementer; `nami.c:schar` is
  needed for the name "core".

### D9. ptrace (K7)
- Literal: `ptrace`, `stop`, `procxmt`, the STRC part of `issig`, the SSTOP parts of `wait` and `exit`
  (including `exit`'s first line, `p_flag =& ~STRC`, which is missing today with no comment), `ipc`.
- Requests 3 and 6 ("read u"/"write u") index the u area as an array of words in V6. Ours address the saved
  registers (the trap frame) by offset; anything else is an error. Writing the saved state takes only NZCV.

### D10. Mount (K8)
- Literal `smount`/`sumount`/`getmdev`. Check line by line that the mount crossing in `iget`, `iput`, `namei`,
  `getfs` and `update` is complete and correct against the C: nothing has ever exercised it.
- A second RAM disk (minor 1) with a small image built by mkfs from a second proto file; `/dev/rd0`, `/dev/rd1`,
  a mount point `/mnt`; `mount` and `umount` programs. No mtab.

### D11. The rest (K9)
- `physio`: raw I/O straight between the device and the user's memory. V6 computes a physical address from the
  segmentation registers; ours translates the user's pages. A raw character device for the RAM disk.
- `mem.c`: `/dev/null`; `/dev/mem` and `/dev/kmem` readable only within RAM that is really there; writing
  through them refused (it cannot be made memory-safe); SECURITY(V6) marker; root-only.
- `trap.c`: `indir` (call 0) exists because V6's arguments follow the instruction; ours are in registers.
  Dropped (ADR-0003) and said so. `nullsys` translated: V6 gives it calls 0 and 30. `getswit` (console
  switches) dropped. `smdate` is dead code in V6 itself: not translated, and said so.
- `seek` modes 3, 4, 5 (offsets in blocks), `deverror`/`prdev`, `nodev` and ENODEV, `schar`.
- Then a final function-by-function inventory of the whole V6 kernel against the Rust, for the matrix.

## Suspected bugs and unmarked flaws in existing code (from the first inventory; each needs confirming)

1. `sys4.rs:unlink`: `iget` can return None (the inode table is full, or the read fails) and the code panics
   ("unlink -- iget"): a kernel panic a user program can cause. V6 calls it "cannot happen".
2. `sysent.rs`: call 30 is `nosys` (error 100 and SIGSYS); V6 gives it to `nullsys` (success). Call 0 likewise.
3. `slp.rs:newproc`: the child's `p_pri` and `p_cpu` are stale (see D3).
4. `malloc.rs:mfree`: the marked coremap overflow is reachable: 50 separate free runs leave no terminator.
5. `sys2.rs:seek`: any `whence` other than 0 or 1 acts as 2; V6's modes 3 to 5 are silently mode 2.
6. `sys2.rs:link`: `i_nlink` is raised even if `wdir` failed (V6's flaw; no SECURITY(V6) marker).
7. `subr.rs:bmap`: an indirect block is allocated and recorded before the data block; if the second allocation
   fails the file points at an unwritten block (V6's flaw; unmarked).
8. `alloc.rs:alloc`: `s_nfree` is not re-checked after sleeping on `s_flock`; a bad count from the disk indexes
   out of range (a panic here; V6 reads beyond the array).
9. `rdwri.rs:readi`: after a failed `bread` the stale buffer is still copied to the user (V6's flaw; unmarked).
10. `sig.rs:psig`: reads `p_sig` again after `issig`; a signal arriving between the two can make it act on an
    ignored signal (V6 shares the window).
11. `trap.rs:trap`: an interrupt no device claims is "trap not expected" and panics, also from user mode.
12. `timer.rs:restart`: if CNTFRQ_EL0 reads 0 on real hardware the tick is 0 and the clock interrupts for ever.
13. `sys2.rs:open`: `+ 1` on a user-controlled mode overflows in a build with overflow checks.
14. `iget.rs:iwrite`: a file of exactly 2^24 bytes is stored with size 0 (V6's wrap).
Also: about 28 comments in the kernel are stale ("Not yet: X" where X now exists, and the like).

## Log

- 2026-12-08: milestone added to the roadmap (a0e07a6). Working papers added (82ca379).
- 2026-12-08: T1, first commit: the host test harness, 32 tests of the harness, main, malloc and mmu,
  `make test-host`, `make lint`, ADR-0032 (e290723). Two faults recorded as `bug_` tests (mfree overflow;
  `mmu.rs:protect` on an address with no page).
- T1 still to do: tests for prf, bio, alloc, iget, nami, fio, subr, rdwri; then sys2, sys3, sys4, pipe; then
  sys1, sig, slp, tty; then note 027 and the roadmap entry; then the review.
- Documents still to do, all of them: v6-source.md, target-hardware.md, glossary.md, the standards, decision
  record backgrounds, and the final pass (architecture, requirements, interfaces, traceability matrix, risks,
  README map, the rules files' imports).
