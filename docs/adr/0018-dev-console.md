# ADR-0018: The console's device file is `/dev/console`

- **Status:** Provisional
- **Date:** Not recorded. In force before these records began (2026-12-07)
- **Decided by:** Agent's choice, developer to confirm

## Context

In UNIX a device is reached through a file. V6's console is `/dev/tty8`, a name that records which serial line
the console was on at one particular PDP-11.

## Decision

The console is `/dev/console`: character device, major 0, minor 0.

## Consequences

- The name says what it is, and it is the name later systems use.
- V6 programs that open `/dev/tty8` by name would need changing. None has been ported.

## See also

- `docs/notes/017-files.md`
- `kernel/src/conf.rs`
