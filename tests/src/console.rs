//! What the system has printed on its console, and how far a scenario has
//! read through it.
//!
//! Everything the system prints is kept, in order, with the carriage
//! returns taken out. A scenario reads through it from the start and never
//! goes back: `pos` is how far it has got. Each expectation that is met
//! moves `pos` to the end of the text it found, so the next one can only be
//! met by something printed later. That is what puts expectations in order.

/// Where `needle` first appears in `hay` at or after `from`: the index of
/// its first byte.
fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| from + i)
}

#[derive(Default)]
pub struct Console {
    /// Everything printed so far, without the carriage returns.
    pub out: Vec<u8>,
    /// How much of `out` the scenario has read past.
    pub pos: usize,
}

impl Console {
    /// The system printed these bytes.
    ///
    /// The carriage returns are dropped. The system ends a line with a
    /// line feed and then a carriage return (kernel/src/prf.rs:putchar), a
    /// terminal driver may well send them the other way round, and to the
    /// person reading the screen both are "a new line". Without them a
    /// line ends with a line feed and nothing else, whichever it was.
    pub fn push(&mut self, bytes: &[u8]) {
        self.out
            .extend(bytes.iter().copied().filter(|&c| c != b'\r'));
    }

    /// Has `text` been printed since `pos`? If so, read past it.
    pub fn expect(&mut self, text: &str) -> bool {
        match find(&self.out, text.as_bytes(), self.pos) {
            Some(i) => {
                self.pos = i + text.len();
                true
            }
            None => false,
        }
    }

    /// Does `text` appear between `from` and `to`?
    pub fn seen(&self, text: &str, from: usize, to: usize) -> bool {
        find(&self.out[..to], text.as_bytes(), from).is_some()
    }

    /// The echo rule. A line was typed when `mark` bytes had been printed.
    /// Has the system echoed all of it yet? If so, read past the echo.
    ///
    /// The terminal shows what is typed, so the text of a command appears
    /// in the output before the command has printed anything, and
    /// "type: echo hello" followed by "expect: hello" would be met by the
    /// echo, with the command never run. So the line the command was typed
    /// on is not output to be matched: look for the typed text, printed
    /// after it was sent (the echo cannot come before the typing), and then
    /// for the end of that line, and carry on from the line after.
    ///
    /// This needs only two things of the terminal: that it shows ordinary
    /// characters as they were typed, and starts a new line when Enter is
    /// pressed. It does not matter how it ends a line, or what it does with
    /// erase, kill or control characters.
    pub fn echo(&mut self, mark: usize, typed: &str) -> bool {
        let from = mark.max(self.pos);
        // Enter alone echoes as an empty line: there is no text to find.
        let after = if typed.is_empty() {
            Some(from)
        } else {
            find(&self.out, typed.as_bytes(), from).map(|i| i + typed.len())
        };
        let end = after.and_then(|i| find(&self.out, b"\n", i));
        match end {
            Some(i) => {
                self.pos = i + 1;
                true
            }
            None => false,
        }
    }
}

/// Bytes as a person can read them: one string for each line, with every
/// control character made visible the way they are typed (^C, ^[ for
/// escape, ^? for DEL) and every byte that is not ASCII as \x and two hex
/// digits.
pub fn visible(bytes: &[u8]) -> Vec<String> {
    let mut lines = vec![String::new()];
    for &c in bytes {
        let line = lines.last_mut().unwrap();
        match c {
            b'\n' => lines.push(String::new()),
            0..=0o37 => {
                line.push('^');
                line.push((c + b'@') as char);
            }
            0o177 => line.push_str("^?"),
            b' '..=b'~' => line.push(c as char),
            _ => line.push_str(&format!("\\x{c:02x}")),
        }
    }
    // Output that ends with a new line has no last, unfinished line.
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn console(printed: &[u8]) -> Console {
        let mut c = Console::default();
        c.push(printed);
        c
    }

    #[test]
    fn carriage_returns_are_removed() {
        // The kernel's order, a terminal's order, and one split in two.
        let mut c = console(b"one\n\rtwo\r\nthr");
        c.push(b"ee\r");
        c.push(b"\n");
        assert_eq!(c.out, b"one\ntwo\nthree\n");
        assert!(c.expect("two\nthree"));
    }

    #[test]
    fn expectations_are_met_in_order() {
        let mut c = console(b"first second first\n");
        assert!(c.expect("second"));
        // The "first" before "second" is behind us. The one after is not.
        assert!(c.expect("first"));
        assert!(!c.expect("first"));
        assert!(!c.expect("second"));
        // More output, and it is found.
        c.push(b"second\n");
        assert!(c.expect("second"));
    }

    #[test]
    fn an_expectation_reads_to_the_end_of_its_match_and_no_further() {
        let mut c = console(b"aXbXc");
        assert!(c.expect("X"));
        assert_eq!(c.pos, 2);
        assert!(c.expect("b"));
        assert!(c.expect("X"));
        assert!(c.expect("c"));
        assert_eq!(c.pos, 5);
    }

    #[test]
    fn text_split_between_two_reads_is_found() {
        let mut c = console(b"hel");
        assert!(!c.expect("hello"));
        assert_eq!(c.pos, 0);
        c.push(b"lo\n");
        assert!(c.expect("hello"));
    }

    #[test]
    fn the_echo_of_a_command_is_not_its_output() {
        // "echo hello" is typed at the prompt. The terminal echoes it.
        let mut c = console(b"% ");
        let mark = c.out.len();
        c.push(b"echo hel");
        assert!(!c.echo(mark, "echo hello"));
        c.push(b"lo");
        // All the text, but the line has not ended yet.
        assert!(!c.echo(mark, "echo hello"));
        c.push(b"\n\r");
        assert!(c.echo(mark, "echo hello"));
        // Nothing has been printed after the echo: "hello" is not there.
        assert!(!c.expect("hello"));
        c.push(b"hello\n\r% ");
        assert!(c.expect("hello"));
        assert!(c.expect("% "));
    }

    #[test]
    fn the_echo_is_looked_for_after_the_typing() {
        // The banner has the word "ls" in it, twice, and was printed
        // before the line was typed: it is not the echo.
        let mut c = console(b"\"man ls\" describes ls\n% ");
        let mark = c.out.len();
        assert!(!c.echo(mark, "ls"));
        c.push(b"ls\nbin\n% ");
        assert!(c.echo(mark, "ls"));
        assert!(c.expect("bin"));
    }

    #[test]
    fn the_echo_does_not_depend_on_what_comes_before_it_on_the_line() {
        // The end of the previous command's output, and the prompt, arrive
        // after the next line was typed.
        let mut c = console(b"");
        let mark = c.out.len();
        c.push(b"late output\n% echo bye\nbye\n% ");
        assert!(c.echo(mark, "echo bye"));
        assert!(c.expect("bye"));
        assert!(c.expect("% "));
    }

    #[test]
    fn enter_alone_echoes_as_a_new_line() {
        let mut c = console(b"% ");
        let mark = c.out.len();
        assert!(!c.echo(mark, ""));
        c.push(b"\n% ");
        assert!(c.echo(mark, ""));
        assert!(c.expect("% "));
        assert!(!c.expect("% "));
    }

    #[test]
    fn seen_looks_only_between_its_limits() {
        let c = console(b"bad good bad");
        assert!(c.seen("bad", 0, 3));
        assert!(!c.seen("bad", 1, 11));
        assert!(c.seen("bad", 1, 12));
        assert!(!c.seen("bad", 12, 12));
    }

    #[test]
    fn control_characters_are_made_visible() {
        assert_eq!(
            visible(b"% \x03\n\x08 \x08\ta\x7f\x1b[1m\xff\x00\nlast"),
            ["% ^C", "^H ^H^Ia^?^[[1m\\xff^@", "last"]
        );
        assert_eq!(visible(b"one\n"), ["one"]);
        assert_eq!(visible(b"one\n\n"), ["one", ""]);
        assert!(visible(b"").is_empty());
    }
}
