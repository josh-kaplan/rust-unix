//! init: the first program, the file /etc/init. The kernel's first process
//! runs a few instructions whose only job is to exec it
//! (kernel/src/icode.s). It runs for as long as the system does.
//!
//! V6: source/s1/init.c, which starts a login on every terminal listed in
//! /etc/ttys, and starts another when one ends. We have one terminal and no
//! users to log in, so this starts a shell on the console, and another
//! whenever the shell ends.
//!
//! init has one more job, which it gets by being process 1: when a process
//! exits while its children are still running, the kernel makes them
//! children of init (sys1.rs:exit), and init's wait collects them when they
//! end.

#![no_std]
#![no_main]

use user::{Args, dup, eprint, eprintn, exec, exit, fork, open, print, wait};

#[unsafe(no_mangle)]
fn main(_args: Args) -> usize {
    // Is this the first shell since the system started?
    let mut first = true;
    loop {
        match fork() {
            Ok(0) => {
                // The child. A new process has no open files. Open the
                // terminal, which becomes file descriptor 0, and duplicate
                // it twice for 1 and 2: the standard input, the standard
                // output and the standard error output. Every process
                // forked from this one inherits them, and they survive
                // exec, so every program starts with them.
                //
                // It is the child that opens the terminal, and not init
                // once for all of them, for a reason: the first terminal a
                // process opens becomes the one whose interrupt key sends
                // it a signal, and its children's. init itself must have
                // none, or control-C would end it.
                //
                // V6: init.c:dfork, "open(tty, 2); dup(0); dup(0);".
                let _ = open(b"/dev/console", 2);
                let _ = dup(0);
                let _ = dup(0);
                if first {
                    print(b"\nos-unix-v6: the commands are in /bin, and \"man ls\" describes ls\n");
                }
                // Become the shell.
                let e = exec(b"/bin/sh", &[b"sh"]);
                eprint(b"init: cannot run /bin/sh: error ");
                eprintn(e);
                eprint(b"\n");
                exit(1)
            }
            Ok(shell) => loop {
                // Wait for the shell to end. wait also returns for each
                // adopted process that ends; keep waiting.
                match wait() {
                    Ok((pid, _)) if pid == shell => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            },
            // Nothing to say it with: init has no files open. Try again.
            Err(_) => {}
        }
        first = false;
    }
}
