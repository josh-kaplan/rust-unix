# ADR-0027: Shell scripting is Bourne-style

- **Status:** Accepted
- **Date:** 2026-12-06
- **Decided by:** Developer

## Context

The milestone for a usable system included running simple scripts. V6's shell has no variables, and its
`if` and `goto` are separate programs that move the shell's position in the script file. The Bourne shell, which
replaced it in the Seventh Edition (1979), is the language every later shell descends from.

## Decision

The shell's language is a small part of the Bourne shell's: variables, `if`, `while`, quoting, `` `command` ``,
and `sh file`, with the programs `test` and `expr`.

## Consequences

- **None of the scripting traces to V6.** Running a command (fork, exec, wait, redirection, pipes) is still done
  as V6's shell does it.
- What is learned carries over to shells in use today.
- Left out of Bourne's: `for`, `case`, functions, `&`, `&&` and `||`, file name patterns, `export`.

## See also

- `docs/notes/024-shell-scripts.md`
