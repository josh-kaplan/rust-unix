# Tenets

Three principles decide how this system is built. All three matter. They are not ranked.

1. **Simplicity above all.** Simple code is understandable, simple code scales, simple code is maintainable. Choose the
   smallest change that works. Do not add abstractions, features, dependencies or configurability before something
   needs them. If a change is hard to explain, it is probably too big. Split it.
2. **Understandable traceability matters.** Every piece of Rust should trace back to the V6 code it came from. Translate
   as directly as you can and commit that literal translation *before* you rewrite it as idiomatic Rust. Never combine a
   translation and a refactor in one commit.
3. **Security is a first-class system quality.** It is a design input from the start, not a hardening pass at the end.
   V6 trusted its users and its hardware in ways we will not.

## When tenets conflict

**Stop and discuss it with the developer.** Do not resolve a conflict yourself. Lay out the tension and the options, and
give a recommendation.

When the developer settles a conflict, the decision is recorded as an architecture decision record in
[docs/adr/](docs/adr/README.md), so that the same question is not argued twice. Three have been settled so far, and
they cover most cases:

| Conflict | Settled as | Record |
|---|---|---|
| Simplicity against traceability, where V6 code exists only because of the PDP-11 | Leave it out, and say what went | [ADR-0003](docs/adr/0003-drop-pdp11-specifics.md) |
| Simplicity against traceability, elsewhere | Simplicity of understanding usually wins, but each case is still raised | [ADR-0024](docs/adr/0024-simplicity-over-literal-translation.md) |
| Security against traceability | A literal translation keeps V6's flaws, marked, and each is fixed in its own change. Memory safety is the exception | [ADR-0025](docs/adr/0025-keep-v6-flaws-marked.md) |

## The tenets in practice

- Traceability: [docs/standards/traceability.md](docs/standards/traceability.md).
- Security: [docs/standards/security.md](docs/standards/security.md).
