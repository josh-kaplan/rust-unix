# Rust Unix

This is a hobby and experimental project to explore a key moment in computing 
history, learn a bit about OS internals, and explore agentic capabilities in 
building and rebuilding systems where I have no foundational knowledge.

This project began as a fork of [lsahn-gh/unix-v6](https://github.com/lsahn-gh/unix-v6). The `source` directory contains the original Unix V6 user source code.
The `sys` directory contains the original Unix V6 kernel source code. All other
files are mine. See the licenses section below for copyright details.

## Project Status

As of this writing, the OS has a minimal working implementation capable of booting on the Raspberry Pi 3 in QEMU and running basic user programs. The
kernel is partially implemented, with an initial focus on direct translation from the original Unix V6 kernel code except where I've explicitly chosen to deviate for learning or practical purposes. 

Our Kernel is just under 7 KLOC of Rust code and we have ~3 KLOC of user-space code. The filesystem only exists in memory and does not survive reboots.

I have a CLAUDE.md and a series of notes from the agentic development process that I have not yet committed to version control. I feel those need additional
organization, review, and cleanup before they become part of this repository.

## Background

I recently read Kernighan's [*Unix: A History and a Memoir*](https://a.co/d/0aw873Bv) and was inspired to deep dive into operating systems and Unix in particular.

In this project, I have made an attempt to rewrite Unix V6 as a minimal Unix-like system in Rust to run on the Raspberry Pi 3 B+. 
As such, I've deviated from the way the original Unix V6 system was implemented 
in several ways to support my personal project goals.

The key things I wanted to get out of this project were:

1. Learn and understands the kernel. In some cases, that meant making choices to simplify the implementation to better support my own understanding.
2. Run a minimal working OS on real hardware. In my case I chose the
Raspberry Pi 3 B+ in part because I had one available and because it could be easily emulated.
3. Explore agentic capabilities and identifying the right balance of work between agent and human. My intent was to focus on system-level understanding while having the agent write much of the code itself.

A key goal of this project is to explore how to use agentic engineering effectively, and perhaps more importantly understand its limitations, as I use
it to do large amounts of development in a domain I don't have deep expertise in. The goal is to better understand how to understand when using agents extensively.

To do this, I am focusing heavily on how to steer the agent to build the right
set of system documents that benefit both the agent workflow and my own understanding of the system. This is very much an open problem.

## Quick Start (QEMU Emulator)

To get started, you need Rust installed on your system. You can install Rust using [rustup](https://rustup.rs/). You also need QEMU to emulate the Raspberry Pi 3 B+.

From the top of the repository:

```sh
make run
```

This builds everything and boots it in QEMU, with the serial console on your terminal. Quit with Ctrl-C.

## License 

As best I can find, the Unix source code is licensed under the Caldera license
found [here](https://www.tuhs.org/Archive/Caldera-license.pdf) and reproduced
in [LICENSE-CALDERA.md](./LICENSE-CALDERA.md). The rest of the project is 
licensed under the MIT license, as detailed in [LICENSE-MIT.md](./LICENSE-MIT.md).


## Additional Resources

The following are some additional resources I've found helpful or interesting
during this project:

- [The Unix Tree (Minnie's Home Page)](http://minnie.tuhs.org/cgi-bin/utree.pl)
- [MIT 6.828 Operating System Engineering Lecture Notes and Readings](https://ocw.mit.edu/courses/6-828-operating-system-engineering-fall-2012/pages/lecture-notes-and-readings/)
- [TUHS (The Unix Heritage Society) Archive](https://www.tuhs.org/Archive). `Distributions/Research` contains historical Unix distributions and research materials.
- [Rust Embedded Book](https://docs.rust-embedded.org/book/). Useful for understanding low-level programming and bare-metal development in Rust, which is relevant for this project on the Raspberry Pi.

