//! fake: a stand-in for the system, for testing the runner. It is not the
//! system and tests nothing about it.
//!
//! The runner's own tests (selftest/main.rs) need something to run that
//! behaves like the system's console and is there on every machine, QEMU
//! or no QEMU. This prints a banner and a prompt on its standard output,
//! and then treats its standard input as a keyboard, the way the kernel's
//! terminal code does (kernel/src/tty.rs:ttyinput): each character typed
//! is echoed, a carriage return ends the line and is echoed as a new line,
//! a new line is printed as a line feed and then a carriage return
//! (kernel/src/prf.rs:putchar), and control-C and control-D are not echoed.
//!
//! The commands it knows:
//!   echo WORDS   print the words
//!   cat          print each line typed after it, until control-D
//!   secret       read one line without echoing it, and say how long it was
//!   garbage      print bytes that are not text
//!   hang         print nothing more, until control-C
//!   exit         exit, with status 3
//! Anything else is "not found".
//!
//! Its one argument makes it fail to start, in the ways a real system can:
//!   silent       print nothing at all, and stay
//!   dies         print the first line of the banner and exit, with status 3
//!   stuck        print the banner and never the prompt
//!
//! No V6 original.

use std::io::{Read, Write};
use std::process::exit;

/// Print, the way the kernel does: a new line is a line feed and then a
/// carriage return. Nothing is held back: a console has no buffer.
fn print(s: &[u8]) {
    let mut out = std::io::stdout().lock();
    for &c in s {
        let _ = match c {
            b'\n' => out.write_all(b"\n\r"),
            _ => out.write_all(&[c]),
        };
    }
    let _ = out.flush();
}

/// What the characters being typed are for.
#[derive(PartialEq)]
enum Mode {
    /// A command for the shell.
    Shell,
    /// The input of cat.
    Cat,
    /// The line secret reads. Not echoed.
    Secret,
    /// Nothing: the program that is running does not read.
    Hang,
}

/// Run one command. Returns what the next line typed is for.
fn command(line: &str) -> Mode {
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    match name {
        "" => {}
        "echo" => print(format!("{rest}\n").as_bytes()),
        "cat" => return Mode::Cat,
        "secret" => {
            print(b"Password: ");
            return Mode::Secret;
        }
        "garbage" => print(b"\x1b[1mbold\x07 \xff\xfe\x00 caf\xc3\xa9\x08\n"),
        "hang" => return Mode::Hang,
        "exit" => exit(3),
        _ => print(format!("{name}: not found\n").as_bytes()),
    }
    print(b"% ");
    Mode::Shell
}

fn main() {
    let how = std::env::args().nth(1).unwrap_or_default();
    if how != "silent" {
        print(b"Initializing fake ...\n");
    }
    if how == "dies" {
        eprintln!("fake: told to die");
        exit(3);
    }
    if how != "silent" {
        print(b"mem = 1000000\n\nfake: this is not the system\n");
    }
    let mut mode = Mode::Shell;
    if how == "silent" || how == "stuck" {
        mode = Mode::Hang;
    } else {
        print(b"% ");
    }

    // The line being typed.
    let mut line = String::new();
    for c in std::io::stdin().lock().bytes() {
        let Ok(mut c) = c else { break };
        if c == b'\r' {
            c = b'\n';
        }
        match c {
            // Control-C: the interrupt key. It ends the program that is
            // running, and the shell prompts again. At the shell's own
            // prompt it throws away the line being typed and no more.
            3 => {
                line.clear();
                if mode != Mode::Shell && how.is_empty() {
                    mode = Mode::Shell;
                    print(b"\n% ");
                }
            }
            // Control-D on an empty line: the end of the input. It ends
            // cat. At the prompt it ends the shell, and init starts
            // another.
            4 if line.is_empty() => match mode {
                Mode::Cat => {
                    mode = Mode::Shell;
                    print(b"% ");
                }
                Mode::Shell => print(b"\n% "),
                _ => {}
            },
            b'\n' => {
                if mode != Mode::Secret {
                    print(b"\n");
                }
                mode = match mode {
                    Mode::Shell => command(&line),
                    Mode::Cat => {
                        print(format!("{line}\n").as_bytes());
                        Mode::Cat
                    }
                    Mode::Secret => {
                        print(format!("\n{} characters\n% ", line.len()).as_bytes());
                        Mode::Shell
                    }
                    Mode::Hang => Mode::Hang,
                };
                line.clear();
            }
            _ => {
                if mode != Mode::Secret {
                    print(&[c]);
                }
                line.push(c as char);
            }
        }
    }
}
