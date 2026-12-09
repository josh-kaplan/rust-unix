# Standard: security

This standard is the third [tenet](../../TENETS.md) in practice: security is a design input from the start, not
a hardening pass at the end. It says what every piece of kernel code must do, how the flaws inherited from UNIX
V6 are handled, and how anything left weak on purpose is kept visible. Read it before writing kernel code, and
before judging what this system can be trusted with.

It does not explain how the MMU or the page tables work ([architecture.md](../architecture.md) does), and it
does not list which requirements are met ([requirements.md](../requirements.md)). The project's terms are in the
[glossary](../glossary.md).

This system is not yet fit for users who are not trusted. It carries flaws of V6's that are known, marked
and listed, and the record that allows them says that one "a user can reach has to be fixed before the system
has users who are not trusted" ([ADR-0025](../adr/0025-keep-v6-flaws-marked.md)).

## The rules in brief

The baseline, for all kernel code:

1. Validate every user pointer and length that crosses the kernel boundary.
2. Map memory W^X: never both writable and executable, in the kernel and in user programs.
3. Keep kernel and user address spaces separate.
4. No secrets, keys or credentials in the repository.

V6's flaws:

5. Do not fix a V6 flaw silently in a translation. Mark it where it is, `// SECURITY(V6): <issue>`, and describe
   it in the step's note.
6. Fix it in its own `security:` commit, which removes the marker.
7. The one exception is memory safety: what would be memory-unsafe in Rust is made safe in the `translate:`
   commit, and the commit message says so.

Deliberate weaknesses:

8. Something may be left weak for now only when it is loud: a decision record, a `// SECURITY(TEMPORARY):`
   marker, a section in the step's note, and an entry under *Waivers* in the requirements.
9. When a design choice trades security away for simplicity, write the trade-off and the reason in the step's
   note. If it constrains later work, it is a decision record.

## What "V6 trusted its users" means

V6's kernel is written as if the people using the machine mean it no harm, above all the super-user (user 0, whom
the kernel lets do anything). The code shows this in three ways: an argument is used without being checked, a
failure part of the way through a system call leaves something behind, and a case nobody was expected to try is
not considered. A literal translation carries all three across. One of each, from the places marked in this
kernel:

- **`mknod` trusts the super-user's argument** (`kernel/src/sys2.rs`; V6: `ip->i_addr[0] = u.u_arg[2];` in
  `sys/ken/sys2.c`). The third argument is meant to be a device number, for a file that stands for a device.
  Nothing checks it. For an ordinary file or a directory the same field is the number of the file's first disk
  block, so the new file can be made to claim any block on the disk, whatever that block already holds.
- **`maknode` loses an inode when the disk is full** (`kernel/src/iget.rs`). It allocates the inode for a new
  file (the record on the disk that describes it) before it writes the file's name into the directory. If the
  name cannot be written, the inode stays allocated with no name leading to it, until the filesystem is rebuilt.
  Any user who can fill the disk can use up the inodes this way.
- **`kill` with process id 0 reaches too far** (`kernel/src/sys4.rs`). Id 0 means every process with the
  caller's terminal. A caller with no terminal matches every other process without one, and the unused slots of
  the process table as well. A signal left in an unused slot is found by the next process to be given that slot.

## The baseline

These four rules hold for all kernel code, and have since the first commit. The rule about V6's flaws does not
touch them: user pointers are always checked and memory is always W^X, whatever V6 did.

**Validate every user pointer and length that crosses the kernel boundary.** These checks are the descendants
of V6's `fubyte` and `subyte`.

A system call's arguments are numbers chosen by the program. If the kernel used one as an address without
checking, a program could have the kernel read or overwrite kernel memory, or another process's, on its behalf:
`read` into an address inside the kernel would be enough. V6's `fubyte` and `subyte` (`sys/conf/m40.s`) reach
user memory with an instruction that uses the user program's own address space, and catch the fault if there
is one. Here every access the kernel makes at an address a program supplied goes through one function,
`uaddr` in `kernel/src/mmu.rs`:

```rust
fn uaddr(va: usize, write: bool) -> Option<usize> {
    let l1 = u().u_pgtbl.load(Relaxed);
    if l1 == 0 || va >= USERTOP {
        return None;
    }
    let e = pte(walk(l1, va, false)?, (va >> 12) & 511);
    if e & 1 == 0 || e & AP_USER == 0 || (write && e & AP_RDONLY != 0) {
        return None;
    }
    Some(p2v((e & ADDR) as usize) + va % PGSIZE)
}
```

It looks the address up in the running process's own page table. The address must be in the user half, mapped,
marked for user access, and writable if it is to be written. What it returns is the kernel's own address for the
same byte, so the kernel never follows the number the program supplied. `fubyte`, `subyte`, `fuword`, `suword`,
`copyin` and `copyout` are all built on it. A length is validated by checking every byte: `copyin` calls
`fubyte` once for each byte it copies.

**Map memory W^X: never both writable and executable.** This applies to the kernel and to user programs.

Injected code needs a page that can be written and then executed: the attacker gets instructions written into
data, and then gets them run. If no page is ever both, the second step fails. The rule is enforced in three
places:

- **The kernel's own mappings.** `kernel/src/mmu.rs` defines three kinds of kernel memory and notes that "None
  is both writable and executable": code is read-only, and data and device registers are never executable. V6
  had no read-only kernel memory.
- **The hardware.** `kernel/src/boot.s` sets the `WXN` bit of `SCTLR_EL1`, under which "any writable page is
  automatically not executable. This is W^X enforced by the hardware, whatever the tables say."
- **User programs.** `protect` in `mmu.rs` lets a page of a program be executed, written, or neither. And `exec`
  in `kernel/src/sys1.rs` does not trust the executable file: one that asks for a segment both writable and
  executable is refused with `ENOEXEC`.

**Keep kernel and user address spaces separate.**

A program must not be able to read or change the kernel, and the kernel must not be led into running a
program's code. The kernel lives in the high half of the address space and each process in the low half,
through two different page-table registers ([ADR-0011](../adr/0011-kernel-high-half.md)). Kernel pages lack the
bit that allows access from user mode (`AP_USER`), so a program that touches a kernel address faults. User pages
carry the bit that forbids execution in kernel mode (`PXN`), so the kernel cannot be made to run a program's
code. And the two kinds of address can be told apart by looking at them, which is the `va >= USERTOP` test in
`uaddr` above.

**No secrets, keys or credentials in the repository.**

The repository is public and its history is permanent: a secret committed once is published for good.

## V6's flaws

**Do not fix a V6 flaw silently in a translation. That breaks traceability. Mark it where it is,
`// SECURITY(V6): <issue>`, and describe it in the step's note.**

**Fix it in its own `security:` commit, which removes the marker.**

This was the first conflict between tenets to be settled ([ADR-0025](../adr/0025-keep-v6-flaws-marked.md)).
Security says fix the flaw. Traceability says a translation that silently differs from its source cannot be read
against it: a reader comparing the two finds a difference and cannot tell a decision from a mistake. Marking
keeps both. The translation still matches the C, the flaw is on a list instead of in someone's memory, and the
fix, when it comes, is a commit of its own that can be read as a change to V6's design. A marker looks like this,
on `kill` in `kernel/src/sys4.rs`:

```rust
// SECURITY(V6): with process id 0, a caller that has no terminal matches
// every other process without one, and unused slots of the process table
// too, whose p_ttyp is 0. A signal left in an unused slot is found by the
// next process to be given the slot.
```

**The one exception is memory safety. Where a literal translation would be memory-unsafe in Rust (out-of-bounds
indexing, an unchecked user pointer, aliasing), make it safe in the `translate:` commit and say so in the commit
message. Rust's safety guarantees are not up for negotiation.**

A flaw in logic is still code with a meaning: a reader can see what it does and how far the damage goes. A
memory-unsafe line has no meaning that can be relied on, and it undoes every other guarantee in the kernel, the
baseline included. `mfree` in `kernel/src/malloc.rs` shows where the line falls. V6's version writes past the
end of its table if memory becomes fragmented into more pieces than the table has entries. The translation
indexes with a bounds check, so the kernel panics instead of corrupting memory. That much is made safe at once.
The marker stays, because a kernel that can be brought to a panic is still flawed: "Neither is acceptable in
the end."

### The two markers, and how to list them

- `// SECURITY(V6): <issue>` marks a flaw inherited from V6, kept so that the translation matches its source.
- `// SECURITY(TEMPORARY): <what is weak, and what replaces it>` marks a weakness this project chose, for now
  (see [Deliberate weaknesses](#deliberate-weaknesses)).

`grep -rn 'SECURITY(V6)' kernel/src` lists the flaws that are still open. Their number changes as files are
translated and flaws are fixed, so it is not written down here. To count them, count the markers themselves:
`grep -rn '// SECURITY(V6):' kernel/src | wc -l`. (The first command also prints comments under
`kernel/src/tests/` that refer to a marker.) `grep -rn 'SECURITY(TEMPORARY)' kernel/src user/src` lists the
deliberate weaknesses. Today it prints nothing. A plain `// SECURITY:` comment, as on `exec`'s checks in
`kernel/src/sys1.rs`, explains a check the kernel makes and marks nothing open.

## Deliberate weaknesses

**Sometimes something is left weak for now, so that the mechanism can be understood before it is hardened. That
is allowed only when it is loud:**

- **A decision record says so.** The first is [ADR-0031](../adr/0031-weak-passwords-for-now.md), on passwords.
- **The code is marked** `// SECURITY(TEMPORARY): <what is weak, and what replaces it>`.
- **The step's note has a section** on what is weak and what would replace it.
- **The weakness is listed under *Waivers*** in [requirements.md](../requirements.md).

This is a learning system, and a mechanism such as logging in is easier to understand whole before any
cryptography is involved. The danger is that a weakness left quietly looks like a mistake, or like the finished
design, and is forgotten or relied on. The four conditions put it in front of each kind of reader: whoever
makes decisions, whoever reads the code, whoever studies the step, and whoever asks what the system as a whole
can be trusted with. ADR-0031 allows `login`, when it is built, to check passwords with V6's `crypt` or something
weaker, and is plain about the result: "Passwords on this system protect nothing." `login` is not built yet, so
no code carries the marker. The waiver is already listed.

## Write it down

**When a design choice trades security away for simplicity, record the trade-off and the reason in the step's
note under "Decisions and open questions". If it constrains later work, it is a decision record.**

A trade made silently cannot be revisited, because nobody knows it was made. It is found again later as a
fault.
