export const meta = {
  name: 'm13-docs',
  description: 'Rewrite project documents for human readers: a writer, then an independent fact-checker who corrects, commits and pushes',
  phases: [
    { title: 'Write', detail: 'one writer per document' },
    { title: 'Check and publish', detail: 'a second agent fact-checks against the code, tightens, commits and pushes' },
  ],
}

// args: { repo, tasks: [{ id, files, brief, commit, adr }] }
const REPO = args.repo
const M13 = REPO + '/.claude/milestone-13'
const BRANCH = 'claude/unix-rust-clone-7fcxml'

const COMMON = `You are working on documentation in the repository checkout at ${REPO} (a git worktree used only for documents). FIRST read ${M13}/BRIEF.md and ${M13}/DOCSTYLE.md in full and follow them: DOCSTYLE.md is the standard your writing is judged by, including its ceilings on length. Edit ONLY the files this prompt names. Do not build anything (no cargo, no make): other agents are using the machine's memory.\n\n` +
  `Context: the system is mid-way through "milestone 13" (${REPO}/docs/roadmap.md). Other agents are adding, in another checkout: tests of the kernel on the build machine and a QEMU test runner, the full clock, user ids and permissions, the real V6 terminal driver in place of the stand-in, the break system call and a growing stack, shared text, signal functions, core files, ptrace, mount, raw I/O and /dev/null. Do not describe any of those as present, and do not describe them as absent in words that will soon be false: where your document must touch such a part, word it so that it stays true, or leave it for the final pass that brings every document up to date. Everything else you write must be true of the code as it is in ${REPO}.\n\n`

const ADR_RULES = `Rules for editing decision records (docs/adr/NNNN-*.md). A decision record is history: the decision stays exactly as it was made.
- Keep the title line, the header block (Status, Date, Decided by) and the entire "## Decision" section WORD FOR WORD.
- Add a section "## Background" immediately before "## Context": what a reader who is not an operating systems specialist needs in order to understand the question (what the thing is, what UNIX V6 did on the PDP-11 and why, what differs on AArch64 or in Rust, each term defined in a sentence). Two to four short paragraphs. Check every fact against the code, the V6 source and the note the record points to.
- "## Context" and "## Consequences": you may make sentences clearer and add why a consequence follows. Do not remove a point, change what a point says, or bring it up to date with anything that happened later.
- "## See also": you may add links to relevant notes (and to ../glossary.md if it exists).
- End the file with this line, exactly, in italics: *Background added on 2026-12-08 so that this record can be read on its own. The decision is unchanged.*
- Do not edit docs/adr/README.md.`

const writePrompt = t => COMMON + `TASK (${t.id}). Files you may edit: ${t.files}.

${t.brief}

${t.adr ? ADR_RULES : ''}

Before you write, read what you need: the current file(s), ${REPO}/docs/README.md (how the documents relate), ${REPO}/TENETS.md, the code and the V6 source your subject concerns, and the notes in ${REPO}/docs/notes/ that cover it. Verify every fact as DOCSTYLE.md requires. Stay under the ceiling for this kind of document.

When you have written it, read it once more from the top as the reader DOCSTYLE.md describes, and fix what that reader would stumble on. Do NOT commit: the next agent checks your work and commits. Return: the files written, their line counts, and any fact you wanted to state but could not verify (and so left out).`

const checkPrompt = (t, w) => COMMON + `TASK (${t.id}): another agent has just rewritten ${t.files} (uncommitted, in ${REPO}). You are the independent check before it is published. Correct the files in place, then commit and push.

The brief the writer was given:
---
${t.brief}
${t.adr ? ADR_RULES : ''}
---

1. FACT-CHECK, claim by claim. Every statement about this system: find it in the code (kernel/, user/, mkfs/, the Makefile, fs/) and confirm names, paths, numbers, sizes, addresses, bit positions and what functions do. Every statement about UNIX V6: confirm it in sys/ or source/. Every quoted piece of code matches its file. Every link's target exists (relative to the file). Hardware statements: remove or soften any register address, bit number or behaviour that the repository's code does not establish and that you are not certain is in the public manuals. Correct every error you find. Remove anything that describes the milestone-13 work in progress as present, or as absent in words that will go stale.
2. WHAT MUST NOT HAVE CHANGED. Compare with the original (\`git -C ${REPO} show HEAD:<path>\`). ${t.adr ? 'For each decision record the title, the header block and the "## Decision" section must be identical to the original, character for character (check with diff); nothing in Context or Consequences removed, changed in meaning or brought up to date; the closing italic line present exactly. Restore anything that fails.' : 'Every rule, table row and fact of the original must still be there with the same meaning (unless it was wrong). Restore anything dropped, weakened, strengthened or newly invented as a rule.'}
3. READ IT AS THE READER in DOCSTYLE.md and fix: terms used before they are defined; background that is assumed; compressed fragments; "what" with no "why"; explanations of general programming or general Rust that the reader does not need; repetition; anything addressed to an agent; anything naming a person. Enforce the ceiling on length for this kind of document by cutting as DOCSTYLE.md says.
4. PUBLISH. \`git -C ${REPO} fetch origin ${BRANCH} && git -C ${REPO} merge --no-edit FETCH_HEAD\` first (other agents push to the same branch; your uncommitted files are not ones they touch). Then stage exactly the files named above, by name, and commit with a message file written outside the repository: subject \`${t.commit}\`; a body of a few sentences saying what was rewritten and why (the documents were too terse for a human reader), what was checked against the code, and "Tested: no code changed."; a blank line; then exactly these two lines:
       Co-Authored-By: Claude <noreply@anthropic.com>
       Claude-Session: https://claude.ai/code/session_01E7oeM6XQtL1RsgSXx253Sy
   Then \`git push origin HEAD:${BRANCH}\`. If the push is rejected because the remote moved, fetch and merge again (\`git merge --no-edit FETCH_HEAD\`) and push again; on a network error retry up to 4 times, waiting 2, 4, 8, 16 seconds. Never force-push, rebase or amend.

Return: the errors you corrected (each in a line), what you restored, the final line counts, the commit hash, and whether the push succeeded.

THE WRITER'S REPORT:
${w}`

const results = await pipeline(
  args.tasks,
  t => agent(writePrompt(t), { label: `write:${t.id}`, phase: 'Write' }),
  (w, t) => agent(checkPrompt(t, w || '(the writer returned nothing: check what is in the working tree)'), { label: `check:${t.id}`, phase: 'Check and publish' })
    .then(r => ({ id: t.id, report: r })),
)
return results
