//! Following a scenario: typing its lines at the system and waiting for
//! what it expects.
//!
//! The system is anything that prints bytes and takes bytes (`Source`):
//! QEMU as a child process (system.rs), or, in the tests at the end of
//! this file, a few lines of Rust that answer like a terminal.

use std::io::Write;
use std::time::{Duration, Instant};

use crate::console::Console;
use crate::scenario::{Scenario, What};

/// What the shell prints when it is ready for a command: a percent sign
/// and a space (user/src/bin/sh.rs:main).
pub const PROMPT: &str = "% ";
/// How long the system has to get from being started to the shell's first
/// prompt, in seconds. On the machine the system was developed on QEMU
/// takes about a second. This allows for a much slower one.
pub const BOOT_TIMEOUT: f64 = 60.0;
/// How long each step has, in seconds, unless a "timeout:" line says.
pub const STEP_TIMEOUT: f64 = 10.0;
/// The most output one scenario may produce. A system that prints without
/// end is stopped here and not when memory runs out.
const MAXOUT: usize = 1 << 20;

/// What reading from the system gave.
pub enum Recv {
    /// Some bytes it printed.
    Data(Vec<u8>),
    /// Nothing, for as long as we were willing to wait.
    Timeout,
    /// Nothing, and there never will be: it has exited.
    Closed,
}

/// A system under test: its console, as bytes out and bytes in.
pub trait Source {
    /// Wait up to `timeout` for the system to print something.
    fn recv(&mut self, timeout: Duration) -> Recv;
    /// Type these bytes. False if the system is no longer there.
    fn send(&mut self, bytes: &[u8]) -> bool;
    /// For a system that has exited: how, in a few words.
    fn ended(&mut self) -> String;
}

/// How a scenario ended.
#[derive(Debug, PartialEq)]
pub enum End {
    Pass,
    /// A step failed. Which, and why.
    Fail(String),
    /// The system printed something but never reached its first prompt.
    /// A failure, and every other scenario would fail the same way.
    NoBoot(String),
    /// There was no system to test: it printed nothing, or exited before
    /// its first prompt. Not a test failure: nothing was tested.
    NotRunning(String),
}

/// How a wait ended.
enum Wait<T> {
    Met(T),
    TimedOut,
    Exited,
    TooMuch,
}

/// A number of seconds, for a message: "10s", "2.5s".
pub fn secs(t: f64) -> String {
    let s = format!("{t:.1}");
    format!("{}s", s.strip_suffix(".0").unwrap_or(&s))
}

pub struct Run<'a, S: Source> {
    pub sys: &'a mut S,
    /// Everything the system has printed, and how far the scenario has
    /// read.
    pub console: Console,
    /// Every time limit is multiplied by this: more than 1 on a slow
    /// machine.
    pub scale: f64,
    /// Copy what the system prints to our own output as it arrives.
    pub live: bool,
}

impl<S: Source> Run<'_, S> {
    /// The system printed these bytes.
    fn printed(&mut self, bytes: &[u8]) {
        let from = self.console.out.len();
        self.console.push(bytes);
        if self.live {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(&self.console.out[from..]);
            let _ = out.flush();
        }
    }

    /// Read what the system prints until `check` finds what it wants in
    /// the console, for `limit` seconds at most.
    fn wait<T>(&mut self, limit: f64, mut check: impl FnMut(&mut Console) -> Option<T>) -> Wait<T> {
        let deadline = Instant::now() + Duration::from_secs_f64(limit);
        loop {
            if let Some(t) = check(&mut self.console) {
                return Wait::Met(t);
            }
            if self.console.out.len() > MAXOUT {
                return Wait::TooMuch;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Wait::TimedOut;
            }
            match self.sys.recv(left) {
                Recv::Data(bytes) => self.printed(&bytes),
                Recv::Timeout => return Wait::TimedOut,
                Recv::Closed => return Wait::Exited,
            }
        }
    }

    /// Type a line: the text, and the Enter key.
    ///
    /// Enter sends a carriage return, on every keyboard and terminal
    /// program there is, and the system's terminal driver turns it into
    /// the line feed that ends a line (kernel/src/tty.rs:ttyinput). Sending
    /// a line feed would work too, today, but it is not what a person's
    /// terminal sends, so it would test a path nobody uses, and would stop
    /// working on a driver that takes only what a keyboard sends.
    ///
    /// Returns how much the system had printed when the line was sent (the
    /// echo comes after that), or None if the system has gone.
    fn type_line(&mut self, text: &str) -> Option<usize> {
        // Take in everything printed so far, without waiting, so that the
        // mark is as late as it can be. (A system that prints without end
        // is given the line anyway, and the wait that follows stops it.)
        while self.console.out.len() <= MAXOUT {
            match self.sys.recv(Duration::ZERO) {
                Recv::Data(bytes) => self.printed(&bytes),
                Recv::Timeout => break,
                Recv::Closed => return None,
            }
        }
        let mark = self.console.out.len();
        let mut line = text.as_bytes().to_vec();
        line.push(b'\r');
        self.sys.send(&line).then_some(mark)
    }

    /// Follow one scenario, on a system that has just been started.
    pub fn scenario(&mut self, s: &Scenario) -> End {
        // Wait for the shell's first prompt. This only looks: the scenario
        // starts reading at the first thing the system printed, so it can
        // expect what is printed while the system starts.
        let limit = BOOT_TIMEOUT * self.scale;
        let prompt = |c: &mut Console| c.seen(PROMPT, 0, c.out.len()).then_some(());
        match self.wait(limit, prompt) {
            Wait::Met(()) => {}
            Wait::TimedOut if self.console.out.is_empty() => {
                return End::NotRunning(format!("the system printed nothing in {}", secs(limit)));
            }
            Wait::TimedOut => {
                return End::NoBoot(format!(
                    "the shell's first prompt (\"{PROMPT}\") did not appear within {}",
                    secs(limit)
                ));
            }
            Wait::Exited => {
                return End::NotRunning(format!(
                    "the system exited ({}) before the shell's first prompt",
                    self.sys.ended()
                ));
            }
            Wait::TooMuch => {
                return End::NoBoot(
                    "the system printed more than 1 MiB without reaching the shell's first prompt"
                        .to_string(),
                );
            }
        }

        // The "absent:" steps that the next "expect:" has to check.
        let mut absent: Vec<(String, &str)> = Vec::new();
        for step in &s.steps {
            let at = format!("step {} (line {})", step.number, step.line);
            let exited = |sys: &mut S, doing: &str| {
                End::Fail(format!("{at}: the system exited ({}) {doing}", sys.ended()))
            };
            match &step.what {
                What::Type(text) => {
                    let Some(mark) = self.type_line(text) else {
                        return exited(self.sys, "before the line could be typed");
                    };
                    let limit = STEP_TIMEOUT * self.scale;
                    match self.wait(limit, |c| c.echo(mark, text).then_some(())) {
                        Wait::Met(()) => {}
                        Wait::Exited => return exited(self.sys, "after the line was typed"),
                        _ => {
                            return End::Fail(format!(
                                "{at}: typed \"{text}\", and the system did not echo the line \
                                 within {}",
                                secs(limit)
                            ));
                        }
                    }
                }
                What::TypeNoEcho(text) => {
                    let Some(mark) = self.type_line(text) else {
                        return exited(self.sys, "before the line could be typed");
                    };
                    // There is no echo to read past. What was printed
                    // before the line was typed is behind us all the same.
                    self.console.pos = mark;
                }
                What::Key(c) => {
                    if !self.sys.send(&[*c]) {
                        return exited(self.sys, "before the key could be pressed");
                    }
                }
                What::Absent(text) => absent.push((at, text)),
                What::Expect { text, timeout } => {
                    let from = self.console.pos;
                    let limit = timeout.unwrap_or(STEP_TIMEOUT) * self.scale;
                    // Met: Ok. Something that must be absent is there:
                    // Err, with which. It is looked for in what this step
                    // has read through: up to the end of the expected text
                    // once that is found, and until then in everything
                    // printed, since the expected text can only come later.
                    let check = |c: &mut Console| {
                        let met = c.expect(text);
                        let to = if met { c.pos } else { c.out.len() };
                        match absent.iter().find(|(_, a)| c.seen(a, from, to)) {
                            Some(found) => Some(Err(found.clone())),
                            None => met.then_some(Ok(())),
                        }
                    };
                    match self.wait(limit, check) {
                        Wait::Met(Ok(())) => {}
                        Wait::Met(Err((which, a))) => {
                            return End::Fail(format!(
                                "{which}: \"{a}\" appeared, and must not before {at}"
                            ));
                        }
                        Wait::TimedOut => {
                            return End::Fail(format!(
                                "{at}: expected \"{text}\" within {}",
                                secs(limit)
                            ));
                        }
                        Wait::Exited => {
                            let doing = format!("while \"{text}\" was expected");
                            return exited(self.sys, &doing);
                        }
                        Wait::TooMuch => {
                            return End::Fail(format!(
                                "{at}: expected \"{text}\", and the system printed more than \
                                 1 MiB without it"
                            ));
                        }
                    }
                    absent.clear();
                }
            }
        }
        End::Pass
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::scenario::parse;

    /// A system for the tests: `shell` is given each thing that is typed
    /// and returns what the system prints in answer. Nothing here waits:
    /// when there is nothing more to read, the time is up at once.
    struct Fake {
        /// Printed, and not yet read.
        printed: VecDeque<Vec<u8>>,
        /// Everything typed so far.
        typed: Vec<u8>,
        shell: fn(&[u8]) -> Vec<u8>,
        /// When everything printed has been read: has it exited?
        exits: bool,
        /// Each time limit a read was given.
        limits: Vec<Duration>,
    }

    impl Source for Fake {
        fn recv(&mut self, timeout: Duration) -> Recv {
            self.limits.push(timeout);
            match self.printed.pop_front() {
                Some(bytes) => Recv::Data(bytes),
                None if self.exits => Recv::Closed,
                None => Recv::Timeout,
            }
        }

        fn send(&mut self, bytes: &[u8]) -> bool {
            self.typed.extend(bytes);
            let answer = (self.shell)(bytes);
            self.printed.push_back(answer);
            !self.exits
        }

        fn ended(&mut self) -> String {
            "exit status: 7".to_string()
        }
    }

    const BANNER: &[u8] = b"Initializing kernel ...\n\rmem = 1000\n\r% ";

    /// A terminal and a shell that knows a few commands. It echoes the
    /// line as the system's terminal does: the text, and a new line for
    /// the carriage return.
    fn shell(typed: &[u8]) -> Vec<u8> {
        let (echo, answer): (&[u8], &[u8]) = match typed {
            b"echo hello\r" => (b"echo hello\n\r", b"hello\n\r% "),
            b"echo hullo\r" => (b"echo hullo\n\r", b"hullo\n\r% "),
            b"nosuch\r" => (b"nosuch\n\r", b"nosuch: not found\n\r% "),
            b"\r" => (b"\n\r", b"% "),
            // A password is not echoed.
            b"secret\r" => (b"", b"\n\rwelcome\n\r% "),
            // The interrupt key is not echoed either.
            b"\x03" => (b"", b"\n\r% "),
            // A terminal with no shell behind it: echo, and nothing more.
            b"lost\r" => (b"lost\n\r", b""),
            _ => (b"", b""),
        };
        [echo, answer].concat()
    }

    fn fake(banner: &[u8], shell: fn(&[u8]) -> Vec<u8>) -> Fake {
        Fake {
            printed: VecDeque::from([banner.to_vec()]),
            typed: Vec::new(),
            shell,
            exits: false,
            limits: Vec::new(),
        }
    }

    /// Follow the steps on the fake, and return how it ended.
    fn follow(sys: &mut Fake, steps: &str) -> End {
        let text = format!("title: t\nverifies: KRN-1\n{steps}");
        let s = parse("x", &text).unwrap();
        let mut run = Run {
            sys,
            console: Console::default(),
            scale: 1.0,
            live: false,
        };
        run.scenario(&s)
    }

    fn fails(steps: &str, want: &str) {
        let got = follow(&mut fake(BANNER, shell), steps);
        assert_eq!(got, End::Fail(want.to_string()), "{steps}");
    }

    fn passes(steps: &str) {
        assert_eq!(
            follow(&mut fake(BANNER, shell), steps),
            End::Pass,
            "{steps}"
        );
    }

    #[test]
    fn a_scenario_that_passes() {
        let mut sys = fake(BANNER, shell);
        let end = follow(
            &mut sys,
            "expect: Initializing kernel\nexpect: mem =\nexpect: \"% \"\n\
             type: echo hello\nexpect: hello\nexpect: \"% \"\n",
        );
        assert_eq!(end, End::Pass);
        // A line is typed with a carriage return after it, as Enter does.
        assert_eq!(sys.typed, b"echo hello\r");
    }

    #[test]
    fn the_echo_of_a_command_does_not_meet_an_expectation() {
        // "hullo" reaches the console twice: in the echo of the command,
        // and as its output. Only the output counts, so it can be expected
        // once and not twice.
        passes("type: echo hullo\nexpect: hullo\nexpect: \"% \"\n");
        fails(
            "type: echo hullo\nexpect: hullo\nexpect: hullo\n",
            "step 3 (line 5): expected \"hullo\" within 10s",
        );
        // A command that is not there prints its own name: the echo of the
        // name is not that message.
        fails(
            "type: lost\nexpect: lost\n",
            "step 2 (line 4): expected \"lost\" within 10s",
        );
    }

    #[test]
    fn wrong_output_fails_the_step_that_expected_it() {
        fails(
            "type: echo hullo\nexpect: hello\n",
            "step 2 (line 4): expected \"hello\" within 10s",
        );
    }

    #[test]
    fn expectations_are_met_in_order() {
        passes("expect: Initializing\nexpect: mem\n");
        fails(
            "expect: mem\nexpect: Initializing\n",
            "step 2 (line 4): expected \"Initializing\" within 10s",
        );
    }

    #[test]
    fn typing_starts_after_what_was_already_printed() {
        // The banner was printed before the line was typed, so after the
        // line it cannot be expected any more.
        fails(
            "type: echo hello\nexpect: mem =\n",
            "step 2 (line 4): expected \"mem =\" within 10s",
        );
    }

    #[test]
    fn a_line_that_is_not_echoed_fails() {
        fails(
            "type: echo quiet\nexpect: quiet\n",
            "step 1 (line 3): typed \"echo quiet\", and the system did not echo the line within 10s",
        );
    }

    #[test]
    fn nothing_is_typed_until_the_expectation_before_it_is_met() {
        let mut sys = fake(BANNER, shell);
        let end = follow(&mut sys, "expect: no such text\ntype: echo hello\n");
        assert!(matches!(end, End::Fail(_)));
        assert!(sys.typed.is_empty());
    }

    #[test]
    fn text_that_must_be_absent() {
        // Not there: pass.
        passes("type: echo hello\nabsent: not found\nexpect: \"% \"\n");
        // There, before the expectation is met.
        fails(
            "type: nosuch\nabsent: not found\nexpect: \"% \"\n",
            "step 2 (line 4): \"not found\" appeared, and must not before step 3 (line 5)",
        );
        // There, and the expectation is never met: it is the absent step
        // that fails, at once, not the expectation when its time is up.
        fails(
            "type: nosuch\nabsent: not found\nexpect: never printed\n",
            "step 2 (line 4): \"not found\" appeared, and must not before step 3 (line 5)",
        );
        // In the echo only: that is not output. Before or after the type
        // step makes no difference.
        passes("type: echo hello\nabsent: echo\nexpect: \"% \"\n");
        passes("absent: echo\ntype: echo hello\nexpect: \"% \"\n");
        // After the end of what the expectation found: not looked at.
        passes("type: nosuch\nabsent: found\nexpect: nosuch: not\nexpect: \"% \"\n");
        // It holds until the next expectation and no longer.
        passes(
            "type: echo hello\nabsent: not found\nexpect: \"% \"\n\
             type: nosuch\nexpect: not found\n",
        );
        // Two of them: either fails.
        fails(
            "type: nosuch\nabsent: panic\nabsent: nosuch:\nexpect: \"% \"\n",
            "step 3 (line 5): \"nosuch:\" appeared, and must not before step 4 (line 6)",
        );
    }

    #[test]
    fn a_control_key_is_sent_as_one_byte() {
        let mut sys = fake(BANNER, shell);
        let end = follow(&mut sys, "expect: \"% \"\nkey: ^C\nexpect: \"% \"\n");
        assert_eq!(end, End::Pass);
        assert_eq!(sys.typed, [3]);
    }

    #[test]
    fn a_line_typed_without_an_echo() {
        let mut sys = fake(BANNER, shell);
        let end = follow(&mut sys, "type-no-echo: secret\nexpect: welcome\n");
        assert_eq!(end, End::Pass);
        assert_eq!(sys.typed, b"secret\r");
        // And what was printed before it is behind us.
        fails(
            "type-no-echo: secret\nexpect: mem =\n",
            "step 2 (line 4): expected \"mem =\" within 10s",
        );
    }

    #[test]
    fn enter_alone() {
        passes("expect: \"% \"\ntype:\nexpect: \"% \"\n");
    }

    #[test]
    fn time_limits() {
        // The limit each read was given is the time left for its step.
        // Nothing here takes any time, so it is all but the whole limit.
        let limit = |steps: &str, scale: f64| {
            let mut sys = fake(BANNER, shell);
            let text = format!("title: t\nverifies: KRN-1\n{steps}");
            let s = parse("x", &text).unwrap();
            let mut run = Run {
                sys: &mut sys,
                console: Console::default(),
                scale,
                live: false,
            };
            let end = run.scenario(&s);
            (end, sys.limits.last().unwrap().as_secs_f64())
        };
        let near = |got: f64, want: f64| got <= want && got > want - 1.0;

        let (end, got) = limit("expect: never\n", 1.0);
        assert_eq!(
            end,
            End::Fail("step 1 (line 3): expected \"never\" within 10s".to_string())
        );
        assert!(near(got, STEP_TIMEOUT), "{got}");

        let (end, got) = limit("timeout: 2.5\nexpect: never\n", 1.0);
        assert_eq!(
            end,
            End::Fail("step 1 (line 4): expected \"never\" within 2.5s".to_string())
        );
        assert!(near(got, 2.5), "{got}");

        // The timeout was for that step only, and the multiplier applies
        // to every limit.
        let (end, got) = limit("timeout: 2.5\nexpect: mem\nexpect: never\n", 3.0);
        assert_eq!(
            end,
            End::Fail("step 2 (line 5): expected \"never\" within 30s".to_string())
        );
        assert!(near(got, 30.0), "{got}");

        let (_, got) = limit("timeout: 2.5\nexpect: never\n", 3.0);
        assert!(near(got, 7.5), "{got}");
    }

    #[test]
    fn a_system_that_prints_nothing_was_not_running() {
        let mut sys = fake(b"", shell);
        sys.printed.clear();
        assert_eq!(
            follow(&mut sys, "expect: x\n"),
            End::NotRunning("the system printed nothing in 60s".to_string())
        );
        // The first read was given the time allowed for starting.
        assert!(sys.limits[0].as_secs_f64() > BOOT_TIMEOUT - 1.0);
    }

    #[test]
    fn a_system_that_exits_before_its_prompt_was_not_running() {
        let mut sys = fake(b"Initializing kernel ...\n\r", shell);
        sys.exits = true;
        assert_eq!(
            follow(&mut sys, "expect: x\n"),
            End::NotRunning(
                "the system exited (exit status: 7) before the shell's first prompt".to_string()
            )
        );
    }

    #[test]
    fn a_system_that_never_prompts_did_not_boot() {
        let mut sys = fake(b"Initializing kernel ...\n\rpanic: no root\n\r", shell);
        assert_eq!(
            follow(&mut sys, "expect: Initializing\n"),
            End::NoBoot("the shell's first prompt (\"% \") did not appear within 60s".to_string())
        );
    }

    #[test]
    fn a_system_that_exits_part_way_fails_the_step() {
        let mut sys = fake(BANNER, shell);
        sys.exits = true;
        assert_eq!(
            follow(&mut sys, "expect: \"% \"\nexpect: more\n"),
            End::Fail(
                "step 2 (line 4): the system exited (exit status: 7) while \"more\" was expected"
                    .to_string()
            )
        );
        let mut sys = fake(BANNER, shell);
        sys.exits = true;
        assert_eq!(
            follow(&mut sys, "type: echo hello\n"),
            End::Fail(
                "step 1 (line 3): the system exited (exit status: 7) before the line could be typed"
                    .to_string()
            )
        );
    }

    #[test]
    fn seconds_are_written_plainly() {
        assert_eq!(secs(10.0), "10s");
        assert_eq!(secs(2.5), "2.5s");
        assert_eq!(secs(0.5), "0.5s");
        assert_eq!(secs(120.0), "120s");
    }
}
