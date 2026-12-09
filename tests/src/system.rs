//! The system under test, as a child process: QEMU running the kernel, or
//! any other program that talks like a console.
//!
//! The child's standard input and output are pipes. What we write to one
//! is what is typed at the console, and what we read from the other is
//! what the system prints.

use std::io::{self, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use crate::run::{Recv, Source};

/// What the two threads that read from the child send to the runner.
enum Msg {
    /// Bytes from its standard output: the console.
    Out(Vec<u8>),
    /// Bytes from its standard error output: where QEMU complains.
    Err(Vec<u8>),
    /// Its standard output has closed: it has exited.
    Eof,
}

pub struct System {
    child: Child,
    /// The console's keyboard.
    stdin: ChildStdin,
    rx: Receiver<Msg>,
    /// What it has written to its standard error output.
    pub stderr: Vec<u8>,
    /// Its standard output has closed.
    eof: bool,
}

/// Read everything `from` produces and pass it on, until it closes.
///
/// A read from a pipe waits for as long as it takes, and the standard
/// library has no read that gives up after a while. So a thread does the
/// waiting, and the runner waits on the channel, which does have one.
fn reader(mut from: impl Read + Send + 'static, tx: Sender<Msg>, console: bool) {
    thread::spawn(move || {
        let mut buf = [0; 4096];
        loop {
            let msg = match from.read(&mut buf) {
                Ok(n) if n > 0 && console => Msg::Out(buf[..n].to_vec()),
                Ok(n) if n > 0 => Msg::Err(buf[..n].to_vec()),
                _ => break,
            };
            if tx.send(msg).is_err() {
                return;
            }
        }
        if console {
            let _ = tx.send(Msg::Eof);
        }
    });
}

impl System {
    /// Start the system: run the program `argv[0]` with the arguments
    /// that follow it.
    pub fn start(argv: &[String]) -> io::Result<System> {
        let mut child = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (tx, rx) = channel();
        reader(child.stdout.take().unwrap(), tx.clone(), true);
        reader(child.stderr.take().unwrap(), tx, false);
        let stdin = child.stdin.take().unwrap();
        Ok(System {
            child,
            stdin,
            rx,
            stderr: Vec::new(),
            eof: false,
        })
    }
}

impl Source for System {
    fn recv(&mut self, timeout: Duration) -> Recv {
        if self.eof {
            return Recv::Closed;
        }
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Msg::Out(bytes)) => return Recv::Data(bytes),
                Ok(Msg::Err(bytes)) => self.stderr.extend(bytes),
                Ok(Msg::Eof) | Err(RecvTimeoutError::Disconnected) => {
                    self.eof = true;
                    return Recv::Closed;
                }
                Err(RecvTimeoutError::Timeout) => return Recv::Timeout,
            }
        }
    }

    fn send(&mut self, bytes: &[u8]) -> bool {
        // Writing to a child that has exited is an error (a broken pipe).
        self.stdin.write_all(bytes).is_ok() && self.stdin.flush().is_ok()
    }

    fn ended(&mut self) -> String {
        // Its output has closed, so it is exiting. Give it a moment to
        // finish, and its last complaints a moment to arrive.
        let deadline = Instant::now() + Duration::from_secs(1);
        let status = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status.to_string(),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                _ => break "its output closed, but it is still running".to_string(),
            }
        };
        while let Ok(msg) = self.rx.recv_timeout(Duration::from_millis(50)) {
            if let Msg::Err(bytes) = msg {
                self.stderr.extend(bytes);
            }
        }
        status
    }
}

impl Drop for System {
    /// The system has no way to shut down, and a scenario leaves it in
    /// whatever state it reached. End the child, and wait until it has
    /// gone, so that the next scenario's system is the only one running.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
