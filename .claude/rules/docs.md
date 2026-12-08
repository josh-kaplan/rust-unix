---
paths:
  - "docs/**/*.md"
  - "/TENETS.md"
---

# Working with the documentation

- **People are the first audience.** Write so that someone who has not seen the code, or this conversation, can
  follow: full sentences, plain words, terms explained where they first appear. Do not write for agents here;
  instructions for agents go in `CLAUDE.md` or `.claude/rules/`.
- **Write for anyone who clones the repository.** Do not name or describe a particular person. Where a role is
  needed, the person directing the work is "the developer". Prefer saying what was decided to saying who wanted
  it.
- `docs/README.md` says what each document is for and when it must be updated. Follow its table.
- **Decision records:** never rewrite an accepted one. Supersede it with a new record, and update the index in
  `docs/adr/README.md`. The template is there.
- **Notes** (`docs/notes/`) record a step as it was. Do not bring an old note up to date; write the new state in
  `docs/architecture.md`.
- **State only what you have checked.** A status of "met", a count, a size or a limit must come from the code or
  from a test you ran, and a date must be the real one.
- Do not change `TENETS.md` or the requirements unasked. Propose the change instead.
