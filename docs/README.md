# Documentation

This directory describes the system for the people who build it and read it. It borrows its shape from the systems
engineering practice of NASA and the DoD, cut down to the size of a one-person learning project: say what the
system is for, say what it must do, describe what it is, record why, and keep the four in step.

**People are the first audience.** AI agents work on this project and read these documents too, but nothing here is
written only for them. Their instructions are in `CLAUDE.md`, which points here.

## Where to look

| If you want to know | Read | In systems engineering terms |
|---|---|---|
| What the project is, and how to try it | [../README.md](../README.md) | |
| The principles everything is judged by | [../TENETS.md](../TENETS.md) | Guiding principles |
| What the system must do, and whether it does | [requirements.md](requirements.md) | Requirements, with verification and waivers |
| What the system is today | [architecture.md](architecture.md) | Architecture and design description |
| Why it is the way it is | [adr/](adr/README.md) | Decision records |
| What has been built and what comes next | [roadmap.md](roadmap.md) | Plan and status |
| The rules the code and the history follow | [standards/](#standards) | Project standards |
| How to build and run it | [build.md](build.md) | |
| The machine it runs on | [target-hardware.md](target-hardware.md) | Reference |
| The system it is translated from | [v6-source.md](v6-source.md) | Reference: heritage |
| How one part works, and how it was built | [notes/](notes/) | Engineering notebook |

### Standards

| Standard | Covers |
|---|---|
| [standards/rust.md](standards/rust.md) | How Rust and assembly are written here |
| [standards/traceability.md](standards/traceability.md) | Translating V6, so that the Rust can be read against the C |
| [standards/security.md](standards/security.md) | The security baseline, and how V6's flaws are handled |
| [standards/commit-messages.md](standards/commit-messages.md) | The tag every commit message starts with |
| [standards/directory-layout.md](standards/directory-layout.md) | Where things live |

## How the documents relate

```
   README, TENETS            why the project exists, and its principles
         │
         ▼
   requirements.md           what the system must do          ◄── each requirement names its source
         │                                                         and how it is verified
         ▼
   architecture.md           what the system is today         ◄── kept current, step by step
         ▲
         │ explained by
   adr/NNNN-*.md             why: one decision to a file      ◄── never rewritten, only superseded
         ▲
         │ arise in
   notes/NNN-*.md            how each step was built          ◄── a record; not updated afterwards
         │
         ▼
   roadmap.md                what is done, what is next       ◄── the developer sets the order
```

The notes are the oldest part and the most detailed. Each one teaches a single idea: the concept, what V6 did on
the PDP-11, what we do on the Pi and why, what was tested, and what was decided. Read them in order to follow the
system being built. Notes before 026 speak of decisions as being "in `CLAUDE.md`"; those decisions are now the
records in `adr/`.

## Keeping it current

A document that is out of date is worse than none. Each step of work ends with these questions:

| If the step | Then update |
|---|---|
| is a step at all | a new note in `notes/`, and the status in `roadmap.md` |
| changed what the system is or does | `architecture.md` |
| met a requirement, or the developer asked for something new | `requirements.md` |
| made a decision later work must follow, or settled a conflict between tenets | a new record in `adr/`, and its index |
| changed a rule the code or the history follows | the standard in `standards/` |
| changed how the system is built or run | `build.md` |
| added a directory | `standards/directory-layout.md` |

## What is not here yet

This is a light version of the practice, and some of its usual documents have not been needed:

- **Interface control documents.** The interfaces that matter (the system call convention, the on-disk format, the
  executable format) are described in `architecture.md` and their decision records.
- **A verification plan.** `requirements.md` names a verification method for each requirement, and each note lists
  what was tested. There is no single list of tests, and the kernel has no automated ones.
- **A risk register.** Open problems, security ones included, are recorded in the note for the step that found
  them, and have not been gathered in one place.

Add one when the lack of it starts to cost something.
