# 018: `exec` — running a program from a file

**Step:** a process can replace the program it is running with one read from a file. The kernel no longer has a
user program built into it: its first process runs four instructions that `exec` the file `/etc/init`, and
everything else a process ever runs comes off the disk. Programs get arguments, and may have variables that are
not on the stack.

`/etc/init` is still the combined init and shell of the last step, with its commands built in. Splitting it into
separate programs is the next step and needs nothing more from the kernel.

**Files:** `kernel/src/sys1.rs` (`exec`), `kernel/src/elf.rs` (new), `kernel/src/icode.s` (new),
`kernel/src/mmu.rs` (`newvm`, `mapvm`, `protect`, `fuword`, `suword`), `kernel/src/main.rs`,
`kernel/src/sysent.rs`, `kernel/Makefile`, `fs/proto`, `user/link.ld`, `user/src/lib.rs`,
`user/src/bin/init.rs`.

## The idea

`fork` makes a second process running the same program (note 011). `exec` is the other half: it keeps the process
and replaces the program. The process id, the open files, the current directory and the parent all stay. The
memory goes, all of it, and is rebuilt from a file. A successful `exec` does not return, because the code that
called it no longer exists.

The split is what makes a shell simple. Between `fork` and `exec` the child is still the shell's own code,
running in a process that is about to become the command. Anything the command should inherit, the child
arranges with ordinary system calls: output redirection (note 017) is `close(1); creat(file)` in that gap, and
the open file survives the `exec`.

An **executable file** has to tell the kernel three things: which bytes go where in memory, what the program may
do with each part (run it, write it), and where to start. The kernel has to get the **arguments** from the old
program to the new one across the destruction of the memory they were in.

## How V6 did it

**The file format, a.out.** Eight 16-bit words, then the program's code ("text"), then its initialised variables
("data"). The first four words are a magic number and the sizes of the text, the data and the **bss**: variables
that start as zero, which take no room in the file. The magic number says how to lay them out: `0407`, text and
data in one writable piece; `0410`, text read-only and shared between every process running the program. A
program always starts at address 0.

**`sys/ken/sys1.c:exec`** (Lions 3020):

1. `namei` finds the file. It must be an ordinary file with execute permission.
2. **Save the arguments.** They are strings in the memory that is about to be thrown away. `exec` takes a
   buffer from the buffer cache (`getblk(NODEV)`: a buffer for no disk block, borrowed as 512 bytes of kernel
   memory) and copies the strings into it with `fubyte`. More than 510 bytes is the error `E2BIG`. Because each
   `exec` in progress holds one of the 15 buffers, `execnt` allows only `NEXEC` (3) at a time; the rest sleep.
3. Read the header and check the magic number and sizes.
4. **Commit.** Free the old memory, allocate the new size, clear it. The comment says "at this point, committed
   to the new image": there is no old program left to return an error to.
5. Read the data from the file straight into user memory with `readi`. (The text is handled by `text.c`, which
   shares it.)
6. **Build the stack.** At the top, the argument strings. Below them an array of pointers to them, and below
   that the count. The new program's stack pointer is left pointing at the count. This is where C's
   `main(argc, argv)` comes from: `crt0.s` passes those on.
7. If the file has the set-user-id bit, the process takes the file owner's identity. This is how an ordinary
   user runs a program with more rights than their own, such as `passwd`.
8. Clear the registers and set the pc to 0. The system call "returns" into the new program.

**`sys/ken/main.c:icode`** (Lions 1516) is how the first program gets going when there is nothing to `exec`
from. It is an array of eleven numbers: hand-assembled machine code for `exec("/etc/init")` followed by a loop.
`main` copies it to address 0 of process 1. `/etc/init` then starts a shell on each terminal.

## How we do it

### The file format: ELF

**Developer's decision (2026-12-06): programs are ELF files**, not a.out. ELF is what the Rust toolchain produces, so
the file `cargo` builds goes on the disk unchanged, and it is what Linux and the BSDs load, so standard tools
(`llvm-objdump -p`) can show what the kernel will see.

`kernel/src/elf.rs` reads the two structures a kernel needs and ignores the rest of the file:

- The **file header**, 64 bytes at the start. Four bytes of magic (`0x7f`, `E`, `L`, `F`), whether the file is
  32 or 64-bit and which byte order, the kind of file (`ET_EXEC`: linked to run at fixed addresses), the machine
  (183, AArch64), the **entry point** (the address to start at), and where the program headers are.
- The **program headers**, 56 bytes each. One of type `PT_LOAD` describes a **segment**: where its bytes are in
  the file (`p_offset`, `p_filesz`), where they belong in memory (`p_vaddr`), how much memory the segment takes
  (`p_memsz`; if larger than `p_filesz` the rest is zeros, which is how bss is expressed), and flags saying
  whether it may be written or executed.

| | V6 a.out | ELF |
|---|---|---|
| Header | 8 words | 64 bytes, plus 56 per segment |
| Parts of a program | Always text, data, bss | Any number of segments |
| Where a part goes | Fixed by the magic number | Each segment gives its own address |
| Protection | Fixed by the magic number | Flags on each segment |
| Start address | 0 | `e_entry` |

Our programs have three segments (`user/link.ld`): code, read and execute; constants, read-only; variables,
read and write. Each starts on a page boundary, because protection is per page.

Two simplifications. `elf.rs` reads the headers with `bread` on the file's first block, as `namei` reads
directories, and so requires all the program headers to be in the first 512 bytes: room for eight. And only
`ET_EXEC` files for AArch64 are accepted: no shared libraries, no relocation.

### `exec`

A translation of V6's, with the middle replaced. Steps 1, 2, 6, 7 and 8 above are V6's code line for line
(pointers are 8 bytes, so `fuword` and `suword` move 8).

**Building the new image beside the old one.** V6 frees the old memory first, because on a PDP-11 there may be
no room for both. We have room, so `exec` builds a complete new address space (`mmu.rs:newvm`) while the old one
is still intact, and switches only when nothing more can fail. If the file turns out to be bad or memory runs
out half-way, the new one is freed and the caller gets an error and carries on. There is no "committed" state
with a half-built program.

The switch has two parts. `u_pgtbl` is the kernel's record of the process's page table, and it is what `readi`
and `subyte` consult to check a user address (note 008). The MMU has its own copy of that pointer, loaded by
`sureg`. `exec` changes `u_pgtbl` early, so that "user address" means the new image while it is being filled,
and calls `sureg` only at the end. The processor is in the kernel throughout and never uses a user address
directly, so the two can disagree for a while.

**Fill, then protect.** For each `PT_LOAD` segment: `mapvm` gives it cleared pages, writable and not executable;
`readi` reads the file's bytes into them, through the same checked path as a `read` system call; then `protect`
sets the pages to what the segment's flags ask for. Code cannot be read into pages that are already read-only,
so the order matters. No page is ever writable and executable at the same moment, and `exec` refuses a file that
asks for one (W^X).

**The file is not trusted.** A segment must start on a page boundary, come after the previous one, end below the
stack, have no more bytes in the file than in memory, and not be both writable and executable. The entry point
must be below the stack. Anything else is `ENOEXEC`. A file that lies in ways these do not catch (an entry point
in the middle of nowhere, a segment marked read-only that the program writes) produces a program that faults and
is killed, which harms nothing.

**Left out of V6's exec:** shared text (`xfree`, `xalloc`, and the `ETXTBSY` check that goes with them: every
process has its own copy of the code); `u_tsize`, `u_dsize`, `u_ssize`, which `sbreak` will want; signals;
profiling.

**Three errors V6 does not report.** For a file that is not an ordinary file, and for a bad pointer among the
arguments, V6's `exec` jumps to its exit without setting `u_error`, so the call returns as if it had worked.
Ours set `ENOEXEC` and `EFAULT`.

### `icode`

`kernel/src/icode.s` is V6's `icode` in AArch64 assembly: load the addresses of the name and the argument list,
`svc #11`, and a branch to itself in case `exec` fails. The assembler does the work that Thompson did by hand in
octal. The code is assembled into the kernel's read-only data and never run there; `main` copies it to a page at
address 0 of process 1 (`estabur`, as before). The kernel's `include_bytes!` of a user program is gone.

If `/etc/init` is missing or is not a valid program, process 1 sits in that loop for ever and the system is
silent. V6 is the same.

### User programs

- **`user/link.ld`** lays a program out as the three segments, starting at address `0x1000`. **Nothing is at
  address 0**, so following a null pointer faults. `-n` tells the linker not to pad the file to page boundaries:
  the `init` file is 9,928 bytes.
- **`_start`** (`user/src/lib.rs`) passes the stack pointer to a Rust function, which hands `main` an `Args`: an
  iterator over the argument strings on the stack. A program's `main` now takes `Args` and returns its exit code.
- **`exec(name, args)`** in the library builds the C-style array of pointers to zero-terminated strings that the
  kernel expects.
- **Variables.** `.data` and `.bss` work, so a program can have a `static` that is not a constant. Until now a
  user program's only writable memory was its stack.

### The build

`make` builds the user programs, then `mkfs` puts them on the image (a line in `fs/proto` names the file in
`user/target/`), then the kernel is built with the image embedded. `user/init.bin` is gone.

## Measured

V6's `exec` is 186 lines of C. Ours is 147 lines of code, plus 86 in `elf.rs`. ELF costs more than a.out's four
words: about 90 lines against perhaps 20. `icode` is 11 words in V6 and 7 lines of assembly here.

## What was tested

All in QEMU. `cargo fmt --check` and `cargo clippy --release` are clean in `kernel/` and `user/`.

**The committed build** boots to the shell, which means: `icode` ran, `exec` loaded `/etc/init` from the RAM
disk, and the shell's `fork` copied the new layout. `cat`, `echo > file`, `pid` and `crash` behave as before.

**With a temporary test command, test system call and two extra files on the image, none committed,** 73
checks, all passing. The test program was `/etc/init` itself, behaving as a test target when given a first
argument of `T`. Bad files were made by copying `/etc/init` to `/tmp` with bytes of the headers changed.

- **Arguments:** none; three; empty strings; exactly 510 bytes of strings accepted and 511 refused (`E2BIG`);
  200 arguments. The exit code comes back through `wait`.
- **Open files survive:** a child that redirected its output and then called `exec` wrote to the file.
- **Memory:** a variable in `.data` has its initial value and can be changed; 9,000 bytes of `.bss` are zero.
  Writing to a constant, writing to code, jumping to data, jumping to the stack and reading address 0 each ended
  the process with a fault and nothing else.
- **Refused, with the caller unharmed:** a missing file (`ENOENT`); a directory (`ENOEXEC`); a file without
  execute permission (`EACCES`); the path, the argument list or one argument at a kernel or unmapped address
  (`EFAULT`).
- **Bad ELF files, each `ENOEXEC`:** empty; 10, 100 and 1,000 bytes long; wrong magic, 32-bit, big-endian, a
  shared object, x86-64; program header size, offset and count wrong, including offsets of 2^63 and 2^64-1;
  a segment not on a page boundary, at a kernel address, at the top of the address space, 2^40 and 2^64-1
  bytes long, reaching into the stack, with more in the file than in memory, writable and executable,
  overlapping or out of order, or with its bytes past the end of the file; an entry point in the stack or the
  kernel.
- **Bad ELF files that load and are then killed by a fault:** no segments at all; an entry point of 0, of an
  odd address, and in a data page.
- **Memory limits:** a file asking for 200 MiB of bss fails with `ENOMEM`; one asking for 16 MiB runs. The count
  of free pages was the same afterwards in both cases.
- **Set-user-id:** as user 5 (set by the test system call), a program runs as user 5; a set-user-id file owned
  by user 3 runs as user 3; a mode-700 file owned by root is refused. As root, a set-user-id file leaves the
  process root, as in V6.
- **No leaks:** after 500 successful and 40 failed `exec`s, the counts of free pages, free buffers, open files,
  inodes in core and inode references were what they were before.

**Not tested:** real hardware. The `NEXEC` limit: `exec` only waits when three others are in progress, and with
a RAM disk no `exec` ever sleeps part-way, so there are never two. A program with more than eight program
headers, which is refused by construction.

## Decisions and open questions

- **Developer's decisions (2026-12-06):** ELF as the executable format, and V6's boot chain (`icode`, then
  `/etc/init`). Recorded in `CLAUDE.md`.
- **Agent's choice, developer to confirm: user programs are linked at `0x1000` and page 0 is unmapped.**
  `CLAUDE.md` said "user programs start at address 0, as in V6". With ELF the kernel no longer decides: it loads
  each segment where the file says. The choice is one line in `user/link.ld`. `icode` still runs at 0.
- **Agent's choice: build the new image before freeing the old**, described above. It costs memory for both at
  once, and buys an `exec` that either works or leaves the caller untouched.
- **Agent's choice: the argument list ends with a null pointer.** V6 ends it with -1; V7 and everything since
  use 0, and a POSIX `main` expects it.
- **Agent's choice: errors where V6 returns silently**, described above.
- **Security: set-user-id is translated as V6 has it.** It is the standard mechanism and also the standard
  source of privilege-escalation bugs. Nothing on the image is set-user-id.
- **Security: a program can ask for all the memory there is.** A segment's size in memory is limited only by the
  address space below the stack (1 GiB). `exec` fails cleanly when memory runs out, and the memory comes back
  when the process ends, but nothing stops one program taking most of it. V6 had a natural limit of 64 KiB.
  A per-process limit is a decision for later, with `sbreak`.
- **Next:** the shell as its own program, `/bin/sh`, with `echo`, `cat`, `ls`, `rm` and the rest as files in
  `/bin`.
