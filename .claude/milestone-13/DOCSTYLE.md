# Writing the project's documents for people

The complaint about the documents as they stood: they read as if aimed at agents, not people; they are short and
terse and give no background or context. They are for humans first. Fix exactly that, without overshooting.

## Who reads these documents

A principal-level software engineer who is NOT an operating systems specialist: an engineering degree, well over
a decade of professional programming, a systems engineering background. They have never read a kernel, never
written for a PDP-11, and may be new to AArch64. They expect requirements with rationale and verification, an
architecture description, interface definitions, decision records, a verification plan and a risk list, each able
to stand on its own. They may be reading months from now with none of today's context, or be a stranger who
cloned the repository.

## What "written for people" means here

- **Background before the fact.** Before saying what the system does, say what problem the thing solves and
  what the reader must know to follow. Do not write "Per-process data: one `u` area per slot (ADR-0008)". Say
  what a `u` area is, how V6 arranged for there to be one at a fixed address, why that does not carry over, and
  what is done instead.
- **The why.** For every rule, limit, choice and omission, give the reason in a sentence right there, and link
  to the decision record for more.
- **The V6 story.** Most of this system is the way it is because of what UNIX V6 did in 1975 on a PDP-11. Say
  what V6 did and why, then what this system does and why it differs. Cite V6 by file and function
  (`sys/ken/slp.c:swtch`). Give Lions' line numbers only where an existing note already gives that number.
- **Define each term where it first appears,** briefly, and link to `docs/glossary.md` when it exists.
- **Full sentences and paragraphs.** Tables and lists are for what is really tabular. Prose carries explanation.
- **Worked examples and plain ASCII pictures** where they help (in fenced code blocks, lines under 110 columns).
- **Open with what the document is for, who should read it, and what it does not cover.** A long document gets
  a contents list.
- **Plain words.** Short sentences, active voice, no filler, no marketing words. Never address the reader as an
  agent or a tool. Instructions to a human contributor are fine ("run `make test`").
- **Honest about status.** Say plainly what is built, what is not, what was tested and where, and what has never
  been run. Nothing in milestone 13 has been run in QEMU or on hardware; never imply otherwise.
- **Nobody is named.** The person directing the work is "the developer". Agents are "an agent".
- Line width 115. GitHub Markdown. Relative links that work from the file's own directory. British spelling, as
  the existing documents ("initialise", "behaviour").

## How much to write (read this twice)

Earlier drafts written under this guide overshot badly: a 46-line standard became 935 lines. That is as wrong as
the terseness it replaced. A document nobody finishes teaches nothing, goes stale faster, and buries the rule or
fact the reader came for.

- Do NOT explain general programming or general Rust (what a crate, a compiler target, a linker or `unsafe` is).
  Explain what is specific to operating systems, UNIX V6, the PDP-11, AArch64, the Pi, and this project's
  choices. One sentence of reminder at most for what a working engineer already knows.
- **Say each thing once, in the document that owns it,** and link to it from elsewhere. Definitions: the
  glossary. Hardware facts: `target-hardware.md`. V6 and PDP-11 background: `v6-source.md`. How the system
  works: `architecture.md`. Why: the decision records. How a part was built: its note.
- **Ceilings** (lines, tables and code included): a standard 120 to 250; a reference document 350 to 600;
  `architecture.md` 500 to 800; `requirements.md` 250 to 400; the test plan 300 to 500; a decision record 40 to
  90; a glossary entry 2 to 6; a note as the existing notes (100 to 270).
- Over the ceiling? Cut repetition first, then what another document owns (link instead), then the least
  necessary background. Never cut a fact needed to follow the kernel code, a rule, a reason, or a statement of
  status.

## Accuracy is not optional

- Every statement about the system is checked against the code (read the file; do not trust another document or
  your memory): counts, sizes, limits, addresses, names, paths. Where code and an old document disagree, the
  code is right.
- Statements about V6 are checked against `sys/` and `source/`.
- Statements about hardware must be ones the repository's code and notes establish, or that you are certain of
  from the public manuals (Arm's Architecture Reference Manual, the PL011 manual, Broadcom's BCM2835 peripherals
  document and BCM2836 "QA7" document). Otherwise leave it out. Never invent an address, a bit or a page number.
- Dates are real.

## What must not change

The meaning of any rule in `docs/standards/`, any tenet, any requirement's statement, or any decision in
`docs/adr/`. Notes in `docs/notes/` are historical records and are not edited.
