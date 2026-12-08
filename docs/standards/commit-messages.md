# Standard: commit messages

Every commit message starts with a tag that says what kind of change it is. The tags keep the history readable as a
record of how the system was built, and they enforce one rule from the [tenets](../../TENETS.md): a translation and a
clean-up are never the same commit.

| Tag | Use it for |
|---|---|
| `translate:` | A literal C to Rust translation (see [traceability.md](traceability.md)). |
| `idiomatic:` | A behaviour-preserving refactor of already-translated Rust. |
| `port:` | Hardware or platform work with no V6 equivalent (boot, UART, MMU, interrupts), replacements for PDP-11 assembly, and the minimal C changes needed to build V6 code for AArch64. |
| `user:` | User programs in `user/`. |
| `security:` | Fixing a `SECURITY(V6)` issue or other security hardening. |
| `fix:` | Bug fixes. |
| `build:` | Build system, toolchain and linker script changes. |
| `docs:` | Everything in `docs/`, and `README.md`, `TENETS.md` and `CLAUDE.md`. |

## Rules

- **One tag to a commit.** If a change needs two tags it is two changes. In particular, never mix
  `translate:` and `idiomatic:`: the literal translation is committed first so that it can be read against
  the C, and the clean-up afterwards so that it can be read against the translation.
- **A `translate:` message lists what differs from the C** and why: what the language or the hardware forced,
  each integer that was widened, anything made memory-safe, and anything left out as specific to the PDP-11.
- **A `security:` message names the `SECURITY(V6)` marker it removes.**
- **Say what was tested** and where (QEMU, the host, the real Pi), and what was not.
- Use the same tag at the start of a pull request title.
