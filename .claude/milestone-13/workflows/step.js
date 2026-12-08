export const meta = {
  name: 'm13-step',
  description: 'Implement one step of milestone 13 and push it, review it independently, fix what the review finds and push again',
  phases: [
    { title: 'Implement', detail: 'one agent builds the step, runs the gates, commits and pushes' },
    { title: 'Review', detail: 'the code against V6 and for safety; the system as a whole, its tests and documents' },
    { title: 'Fix', detail: 'every confirmed finding; gates; commit and push' },
    { title: 'Recheck', detail: 'only when asked for and there were blockers or majors' },
  ],
}

// args: { id, title, design, scope, note, adr, commits, focus, sources, repo, reviewers, recheck }
const A = args
const REPO = A.repo || '/workspace/josh-kaplan/rust-unix'
const M13 = REPO + '/.claude/milestone-13'
const BRANCH = 'claude/unix-rust-clone-7fcxml'

const COMMON = `You are working in the repository checkout at ${REPO}. FIRST read ${M13}/BRIEF.md (the common brief) in full and follow it. Touch only files under ${REPO}.\n\n`

const STEP = `THE STEP: ${A.id} — ${A.title}
Design to follow: ${A.design}
In scope for THIS step, and nothing more: ${A.scope}
Learning note to write: ${A.note || 'none'}
Decision record(s) to write: ${A.adr || 'none'}
Commit(s) to make, in this order: ${A.commits}
${A.focus ? 'Particular care: ' + A.focus : ''}
${A.sources ? 'Read in full before you write anything: ' + A.sources : ''}
`

const GATES = `THE GATES, all of which must be clean before any commit (run them one at a time with \`export CARGO_BUILD_JOBS=2\`; read the output; quote any failure verbatim):
  1. \`make\` from ${REPO}.
  2. \`cargo fmt --check\` in every cargo package (every directory with a Cargo.toml outside target/).
  3. \`cargo clippy --release -- -D warnings\` in each package (kernel/ needs fs/fs.img, which make builds). If the Makefile has a \`lint\` target, run \`make lint\` instead of 2 and 3.
  4. \`make test-host\` if the Makefile has it; otherwise \`cargo test\` in mkfs/ and any other host package.
There is no QEMU on this machine. Do not try to run the system. Do not install anything.`

const COMMIT = `HOW TO COMMIT AND PUSH (only at the points this prompt names; a machine reset loses whatever is not pushed):
  1. \`git -C ${REPO} status --short\`: look at every path. Stage only files that belong to the commit, by name. Never \`git add -A\` or \`git add .\`. Never stage anything under target/, an image file, or a scratch file.
  2. Write the message to a file outside the repository (\`mktemp\`): the tag and subject line; a blank line; the body that ${REPO}/docs/standards/commit-messages.md requires (for a translate: commit, what differs from the C and why: what the language or machine forced, each integer widened, anything made memory-safe, anything left out as PDP-11-specific or swapping; always what was tested and where, and what was not: QEMU, the Pi); a blank line; then exactly these two lines:
       Co-Authored-By: Claude <noreply@anthropic.com>
       Claude-Session: https://claude.ai/code/session_01E7oeM6XQtL1RsgSXx253Sy
     Commit with \`git commit -F <file>\`. One tag to a commit.
  3. \`git push origin HEAD:${BRANCH}\`. If it is rejected because the remote has commits you lack: \`git fetch origin ${BRANCH} && git merge --no-edit FETCH_HEAD\`, run \`make\` and the host tests again, and push again. On a network error retry up to 4 times, waiting 2, 4, 8, 16 seconds. Never force-push, never rebase or amend a pushed commit.
  4. Confirm with \`git status -sb\` and \`git log --oneline -3\`, and report the commit hashes.`

const implPrompt = COMMON + STEP + `
TASK: implement this step, completely and only this step, and push it.

1. Record where you start: \`git -C ${REPO} rev-parse HEAD\` (report it as BASE in your final message).
2. Read the design in full and the sources named above, in full. Read the notes and decision records for the parts you will touch. Read ${REPO}/docs/notes/025-signals.md as the model of a note, ${REPO}/docs/adr/README.md for the decision record template, and ${M13}/DOCSTYLE.md, the standard for everything written for people.
3. Write the code. A translation is literal: the C beside you, line by line. Keep file header comments true. Mark V6 flaws carried over with \`// SECURITY(V6): ...\`. Anything a user program could use to crash or corrupt the kernel is made safe, and recorded.
4. Write the tests for this step: host tests if the tree has the kernel host test harness (kernel/src/tests/; they must pass here); checks in the on-target test program and scenario transcripts if the tree has them (a tests/ directory at the top with a README; they cannot be run here, so trace every expected character through the code and say in the note that they have not been run); this step's test cases in docs/test-plan.md if it exists, in the form it uses.
5. Write the note in the house format (Step, Files, The idea, How V6 did it, How we do it, What was tested, Decisions and open questions). Teach the one idea of the step to a reader who is not an operating systems specialist. "What was tested" is exact and honest: what ran on this machine and passed, and what is written but has never been run in QEMU or on a Pi. Record lines of C against lines of Rust for what was translated, counted as earlier notes count.
6. Write the decision record(s): status Provisional, "Decided by: Agent's choice, developer to confirm", today's date, house style, enough background to be read on its own, the options laid out honestly.
7. Mark this step's entry in ${REPO}/docs/roadmap.md (milestone 13) as built, with its note number, in words that say it has not yet been run in QEMU.
8. Gates clean, then commit and push. Where the list of commits above has more than one, make them in that order, each one building and passing on its own, and PUSH AFTER EACH so that a machine reset cannot lose it. For a long step, finish and push the first commit as early as you can.

${GATES}

${COMMIT}

If the design is wrong about something (the code is not as it says, or the approach cannot work), do not improvise silently: do the nearest correct thing and report the deviation and the reason prominently.

Final message: BASE; each commit hash with its subject; push confirmed or not; gate results; deviations from the design; provisional choices; anything unfinished; and the doc deltas (what docs/architecture.md, docs/requirements.md and the traceability matrix will need because of this step).`

const FIND_SCHEMA = {
  type: 'object',
  properties: {
    verdict: { type: 'string', description: 'clean | fixes-needed' },
    findings: { type: 'array', items: { type: 'object', properties: {
      severity: { type: 'string', description: 'blocker | major | minor' },
      file: { type: 'string' },
      where: { type: 'string', description: 'function or line' },
      title: { type: 'string' },
      evidence: { type: 'string' },
      fix: { type: 'string' } }, required: ['severity', 'file', 'where', 'title', 'evidence', 'fix'] } },
  },
  required: ['verdict', 'findings'],
}

const reviewHead = impl => COMMON + STEP + `
You are reviewing this step, which another agent has just implemented, committed and pushed. Its report is at the end of this prompt: it names BASE and the commits. See the change with \`git -C ${REPO} log --oneline BASE..HEAD\` and \`git -C ${REPO} diff BASE..HEAD\`, and read every new file whole. Treat the report's claims as unverified. Do not edit, build into, or commit anything in the repository; do not copy the tree; report findings. Nobody can run this code in an emulator before it is merged: what you miss, ships. Every finding needs evidence (file, function or line, the text) and a concrete fix. Severity: blocker = wrong behaviour, a way for a user program to crash or corrupt the kernel, a broken build, a system that would not boot; major = a real defect, or a promised piece that is missing or untested; minor = anything else worth fixing. No style preferences.
` + '\n@@ANGLE@@\n\nTHE IMPLEMENTER\'S REPORT:\n' + impl

const ANGLE_CODE = `YOUR ANGLE: the code, line by line.

(1) Fidelity to UNIX V6. For every translated function in scope, put the C (under ${REPO}/sys or ${REPO}/source) and the Rust side by side.
- Every C line with no Rust counterpart, and every Rust behaviour with no origin in the C: explained in a comment at that place, and listed in the commit message (\`git log\`)? Is the explanation true?
- Translation errors: inverted or weakened conditions; operator precedence lost when translating \`=&\`, \`=|\`, \`=+\`, \`=-\`; octal constants mistyped; signedness (a PDP-11 \`char\` is signed and sign-extends; \`int\` is 16 bits and wraps); a \`do { } while(--i)\` or pointer loop off by one; a missing case or fall-through; side effects reordered; a wakeup, an spl, an iput, a brelse or a flag update lost; an early return that skips cleanup the C did.
- V6 names kept; each translated item has its "V6: file:function" doc comment; file header comments true. Nothing translated that should be dropped (PDP-11 only, swapping) or dropped that should be translated.
- Code with no V6 original says so and is the smallest thing that works.

(2) Memory safety, robustness, security.
- Follow every value a user program controls (system call arguments, bytes from user memory, file contents, typed characters, device numbers, offsets, counts). Can it index out of range, overflow or underflow (the release profile has no overflow checks: a silent wrap can be as wrong as a panic), divide by zero, or otherwise make the kernel panic or touch memory it should not? A kernel panic reachable from user mode is a blocker.
- Every \`unsafe\` block: is its SAFETY comment true and sufficient?
- User memory only through the checked routines in mmu.rs; nothing both writable and executable; page-table changes to the running address space flush the TLB.
- One core, with interrupts: state shared with an interrupt handler touched without interrupts masked; spl raised and not restored on some path; a lost wakeup; \`sleep\` at priority >= 0 whose \`true\` result is not obeyed (ADR-0028), or called with something locked that the signal path never unlocks.
- Error paths: every inode reference, lock, buffer, file-table entry, page and process slot released exactly once.
- V6's permission checks all present. V6 flaws carried over are marked \`SECURITY(V6)\`.`

const ANGLE_SYSTEM = `YOUR ANGLE: the system as a whole, and the tests and documents. You are the substitute for booting it. Read ${M13}/DOCSTYLE.md first.

(1) Does the system still work with this change in it?
- Walk the boot: boot.s, main, the first process, icode, /etc/init, the shell at its prompt. Walk one command (\`ls\`), one pipeline, one control-C. Does anything this step changed break a stage?
- Every caller of every function whose signature or behaviour changed; every invariant other code relies on.
- The user library and programs agree with the kernel: system call numbers and argument counts in sysent.rs against the stubs in user/src/lib.rs (which register carries what: ADR-0013), layouts of structures copied in and out, error numbers, what fs/proto puts on the disk against what programs and the kernel expect, the Makefile producing everything that is embedded.
- Anything that touches the machine (UART, interrupts, timer, exception entry and return, page tables, TLB, system registers, stack alignment): correct for the real BCM2837 and PL011 AND for QEMU's raspi3b model? Say what you are sure of and what cannot be known without running it.
- Does the step do only what its scope says?

(2) The tests.
- Host tests: does each test what its name says, and would it FAIL if the code were wrong? (Reason it through; you may run \`make test-host\` once, with CARGO_BUILD_JOBS=2, but do not modify or copy the tree.) Which functions, branches and error returns of the step have no test?
- On-target checks and scenario transcripts (never run anywhere): trace every expected character through the kernel, the shell and the program. A wrong expectation fails in front of the developer on the first run; a loose one proves nothing.

(3) The documents: the note, the decision record(s), the commit messages, manual pages (the //! comment of each new user program: usage first, then origin, then how it works), the roadmap entry, the test plan entries. True (check against the code)? Honest about what was and was not run? Readable by the person DOCSTYLE.md describes, with the V6 story and the reasons? House format (compare docs/notes/025-signals.md, and the template in docs/adr/README.md)? Every provisional choice recorded?`

const ANGLE_BOTH = ANGLE_CODE + '\n\nALSO, more briefly:\n' + ANGLE_SYSTEM.replace('YOUR ANGLE: ', '')

const fixPrompt = (findings, impl) => COMMON + STEP + `
TASK: fix what the reviewers of this step found. The step is committed and pushed already (the implementer's report, at the end, names BASE and the commits); your fixes are new commits on top.

For EACH finding below: check it against the code and the V6 source yourself. Reviewers are sometimes wrong, and a wrong "fix" to correct code is worse than none. If the finding is right, fix it properly: the code, and any test, note or decision record text it affects; add a host test that would have caught it where one can be written. If it is wrong, change nothing and say why. Every blocker and major ends either fixed or refuted with evidence. Minors: fix those that are right and cheap.

Keep the note, the decision record(s) and the file header comments true. Then gates clean, then commit and push: code fixes (with their tests, and the note's account of them) as one commit \`fix: correct ${A.id} after review\` whose body lists each thing fixed and why; corrections that touch only documents as a separate commit \`docs: correct the documents of ${A.id} after review\`. If nothing needed fixing, commit nothing.

${GATES}

${COMMIT}

FINDINGS:
${JSON.stringify(findings, null, 1)}

Final message: for each finding its disposition ("fixed: ..." or "refuted: ..."); commit hashes and push confirmed; gate results (quote failures); any change to the doc deltas.

THE IMPLEMENTER'S REPORT:
${impl}`

const recheckAngle = (findings, fixReport) => `YOUR ANGLE: a second check, after fixes. Below are the first reviewers' blocker and major findings and the fixer's account of each (its commits are on top of the implementer's).
1. For each the fixer says it FIXED: confirm in the code that the fix is there, is correct, and broke nothing nearby.
2. For each the fixer REFUTED: decide who is right by reading the code and the V6 source. If the reviewer was right, report it again.
3. Look at everything the fixer changed with fresh eyes.
Report only what still needs fixing. If nothing does, return verdict "clean" and no findings.

FINDINGS:
${JSON.stringify(findings, null, 1)}

FIXER'S REPORT:
${fixReport}`

// ---------------------------------------------------------------- run

phase('Implement')
const impl = await agent(implPrompt, { label: `implement:${A.id}`, phase: 'Implement' })
if (!impl) return { id: A.id, error: 'implementer failed or was skipped' }

phase('Review')
const head = reviewHead(impl)
const lenses = (A.reviewers === 1)
  ? [{ key: 'both', angle: ANGLE_BOTH }]
  : [{ key: 'code', angle: ANGLE_CODE }, { key: 'system', angle: ANGLE_SYSTEM }]
const first = await parallel(lenses.map(l => () =>
  agent(head.replace('@@ANGLE@@', l.angle), { label: `review:${l.key}:${A.id}`, phase: 'Review', schema: FIND_SCHEMA })
    .then(r => (r ? r.findings.map(f => ({ ...f, lens: l.key })) : null))))
const reviewersFailed = first.filter(r => r === null).length
const findings = first.filter(Boolean).flat()
const line = f => `[${f.severity}/${f.lens || 'recheck'}] ${f.file} ${f.where}: ${f.title}`
log(`${A.id}: ${findings.length} findings (${findings.filter(f => f.severity !== 'minor').length} blocker/major); ${reviewersFailed} reviewer(s) failed`)

let fixReport = ''
let unresolved = []
if (findings.length > 0) {
  phase('Fix')
  fixReport = await agent(fixPrompt(findings, impl), { label: `fix:${A.id}`, phase: 'Fix' }) || 'FIXER FAILED'
  const serious = findings.filter(f => f.severity !== 'minor')
  if (A.recheck && serious.length > 0) {
    phase('Recheck')
    const re = await agent(head.replace('@@ANGLE@@', recheckAngle(serious, fixReport)), { label: `recheck:${A.id}`, phase: 'Recheck', schema: FIND_SCHEMA })
    unresolved = re ? re.findings : [{ severity: 'major', file: '', where: '', title: 'the recheck agent failed', evidence: '', fix: '' }]
    if (re && unresolved.length > 0) {
      log(`${A.id}: recheck left ${unresolved.length} findings; second fix`)
      const fix2 = await agent(fixPrompt(unresolved.map(f => ({ ...f, lens: 'recheck' })), impl), { label: `fix2:${A.id}`, phase: 'Fix' })
      fixReport = fixReport + '\n\n=== SECOND FIX ===\n' + (fix2 || 'SECOND FIXER FAILED')
    }
  }
}

return {
  id: A.id,
  implement_report: impl,
  reviewers_failed: reviewersFailed,
  findings: findings.map(line),
  fix_report: fixReport,
  recheck_findings: unresolved.map(f => line(f) + ' — ' + f.fix),
}
