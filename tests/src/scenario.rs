//! The scenario format: reading a scenario file into a list of steps.
//!
//! A scenario is a text file that a person can follow by hand at a
//! terminal: type this line, expect to see that text. Each line is a word,
//! a colon and a value. tests/README.md describes the format in full.

/// One scenario: a file in tests/scenarios.
#[derive(Debug)]
pub struct Scenario {
    /// The file's name without ".txt". How the scenario is asked for.
    pub name: String,
    /// What the scenario shows, in a few words.
    pub title: String,
    /// The requirements of docs/requirements.md that it verifies, by ID.
    pub verifies: Vec<String>,
    pub steps: Vec<Step>,
}

/// One step of a scenario.
#[derive(Debug, PartialEq)]
pub struct Step {
    /// Which step this is, counting from 1.
    pub number: usize,
    /// The line of the file it is on, counting from 1.
    pub line: usize,
    pub what: What,
}

/// What a step does.
#[derive(Debug, PartialEq)]
pub enum What {
    /// "type:" Type the text and press Enter, and wait until the system has
    /// echoed the line.
    Type(String),
    /// "type-no-echo:" The same, for a line the system does not echo (a
    /// password).
    TypeNoEcho(String),
    /// "key:" Press one control key. The byte it sends.
    Key(u8),
    /// "expect:" Wait for the text to appear in the output. A "timeout:"
    /// line before it gives its own time limit, in seconds.
    Expect { text: String, timeout: Option<f64> },
    /// "absent:" The text must not appear in the output that the next
    /// "expect:" reads through.
    Absent(String),
}

/// The longest line a scenario may type. The system's terminal holds 256
/// characters of input that nobody has read yet, and throws all of it away
/// when more arrives (kernel/src/tty.rs:TTYHOG).
const MAXTYPE: usize = 200;

/// The value of a line: what follows the colon, without the spaces round
/// it. Spaces at the two ends that matter (the shell's prompt is a percent
/// sign and a space) are kept by putting the value in double quotes: the
/// quotes are removed, and everything between them is the value.
fn value(s: &str) -> &str {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

/// A control key, written as people write them: ^C is control-C. Control
/// and a letter sends the letter's number in the alphabet (^A is 1, ^C is
/// 3, ^D is 4), and the same rule gives ^\ as 28. ^? is the DEL key, 127.
fn key(s: &str) -> Option<u8> {
    let c = match s.as_bytes() {
        [b'^', c] => c.to_ascii_uppercase(),
        _ => return None,
    };
    match c {
        b'?' => Some(0o177),
        b'@'..=b'_' => Some(c - b'@'),
        _ => None,
    }
}

/// Does this look like a requirement's ID: capital letters, a hyphen and a
/// number, as PLT-2 or KRN-10?
fn is_id(s: &str) -> bool {
    match s.split_once('-') {
        Some((a, n)) => {
            !a.is_empty()
                && a.bytes().all(|c| c.is_ascii_uppercase())
                && !n.is_empty()
                && n.bytes().all(|c| c.is_ascii_digit())
        }
        None => false,
    }
}

/// Read a scenario from the text of its file. A mistake is reported with
/// the number of the line it is on.
pub fn parse(name: &str, text: &str) -> Result<Scenario, String> {
    let mut title = None;
    let mut verifies = None;
    let mut steps: Vec<Step> = Vec::new();
    // A "timeout:" line that the next "expect:" has yet to use.
    let mut timeout: Option<(f64, usize)> = None;
    // The line of an "absent:" that no "expect:" has followed yet.
    let mut absent = None;

    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let err = |why: &str| Err(format!("line {n}: {why}"));
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((word, rest)) = line.split_once(':') else {
            return err(
                "not a step. A line is a word, a colon and a value, as in \"type: ls\"; \
                 a comment starts with #",
            );
        };
        let v = value(rest);
        let what = match word.trim() {
            "title" => {
                if title.is_some() {
                    return err("a second title");
                }
                if v.is_empty() {
                    return err("the title is empty");
                }
                title = Some(v.to_string());
                continue;
            }
            "verifies" => {
                if verifies.is_some() {
                    return err("a second verifies line");
                }
                let ids: Vec<String> = v
                    .split([',', ' '])
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                if ids.is_empty() {
                    return err("verifies names no requirement");
                }
                if let Some(bad) = ids.iter().find(|s| !is_id(s)) {
                    return Err(format!(
                        "line {n}: \"{bad}\" is not a requirement's ID (as PLT-2)"
                    ));
                }
                verifies = Some(ids);
                continue;
            }
            "timeout" => {
                if timeout.is_some() {
                    return err("a second timeout before any expect");
                }
                match v.parse::<f64>() {
                    Ok(t) if t > 0.0 && t.is_finite() => timeout = Some((t, n)),
                    _ => return err("the timeout must be a number of seconds, more than 0"),
                }
                continue;
            }
            "type" | "type-no-echo" => {
                if !v.bytes().all(|c| (b' '..=b'~').contains(&c)) {
                    return err(
                        "a typed line may hold only the printable ASCII characters. \
                         A control key is its own step, as in \"key: ^C\"",
                    );
                }
                if v.len() > MAXTYPE {
                    return err("the typed line is too long: 200 characters at most");
                }
                if word.trim() == "type" {
                    What::Type(v.to_string())
                } else {
                    What::TypeNoEcho(v.to_string())
                }
            }
            "key" => match key(v) {
                Some(c) => What::Key(c),
                None => return err("a key is written as ^C, ^D, ^\\ and so on"),
            },
            "expect" => {
                if v.is_empty() {
                    return err("expect has no text");
                }
                absent = None;
                What::Expect {
                    text: v.to_string(),
                    timeout: timeout.take().map(|(t, _)| t),
                }
            }
            "absent" => {
                if v.is_empty() {
                    return err("absent has no text");
                }
                absent = Some(n);
                What::Absent(v.to_string())
            }
            other => {
                return Err(format!(
                    "line {n}: \"{other}:\" is not known. The words are title, verifies, type, \
                     type-no-echo, key, expect, absent and timeout"
                ));
            }
        };
        if title.is_none() || verifies.is_none() {
            return err("the title and verifies lines come before the first step");
        }
        steps.push(Step {
            number: steps.len() + 1,
            line: n,
            what,
        });
    }

    if let Some((_, n)) = timeout {
        return Err(format!("line {n}: no expect follows this timeout"));
    }
    if let Some(n) = absent {
        return Err(format!("line {n}: no expect follows this absent"));
    }
    let Some(title) = title else {
        return Err("there is no title line".to_string());
    };
    let Some(verifies) = verifies else {
        return Err("there is no verifies line".to_string());
    };
    if steps.is_empty() {
        return Err("there are no steps".to_string());
    }
    Ok(Scenario {
        name: name.to_string(),
        title,
        verifies,
        steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "title: t\nverifies: KRN-1\n";

    fn steps(body: &str) -> Vec<What> {
        let s = parse("x", &format!("{HEAD}{body}")).unwrap();
        s.steps.into_iter().map(|s| s.what).collect()
    }

    fn error(text: &str) -> String {
        parse("x", text).unwrap_err()
    }

    #[test]
    fn a_whole_scenario() {
        let s = parse(
            "echo",
            "# What this shows.\n\
             title: echo prints its arguments\n\
             verifies: KRN-1, USR-1\n\
             \n\
             type: echo hello\n\
             \x20 # An indented comment.\n\
             absent: not found\n\
             timeout: 2.5\n\
             expect: hello\n\
             key: ^C\n\
             expect: \"% \"\n",
        )
        .unwrap();
        assert_eq!(s.name, "echo");
        assert_eq!(s.title, "echo prints its arguments");
        assert_eq!(s.verifies, ["KRN-1", "USR-1"]);
        let expect = |text: &str, timeout| What::Expect {
            text: text.to_string(),
            timeout,
        };
        let want = [
            (5, What::Type("echo hello".to_string())),
            (7, What::Absent("not found".to_string())),
            (9, expect("hello", Some(2.5))),
            (10, What::Key(3)),
            (11, expect("% ", None)),
        ];
        assert_eq!(s.steps.len(), want.len());
        for (i, (line, what)) in want.into_iter().enumerate() {
            let number = i + 1;
            assert_eq!(s.steps[i], Step { number, line, what });
        }
    }

    #[test]
    fn values_and_quotes() {
        assert_eq!(
            steps("type:   ls   -l  \ntype: \"  two spaces\"\ntype:\ntype: say \"hi\"\n"),
            [
                What::Type("ls   -l".to_string()),
                What::Type("  two spaces".to_string()),
                What::Type(String::new()),
                What::Type("say \"hi\"".to_string()),
            ]
        );
        // Only the first colon divides the line, and # starts a comment
        // only at the start of one.
        assert_eq!(
            steps("type: echo a: b # c\ntype-no-echo: secret\n"),
            [
                What::Type("echo a: b # c".to_string()),
                What::TypeNoEcho("secret".to_string()),
            ]
        );
        // A file written on Windows has a carriage return on every line.
        assert_eq!(
            steps("type: ls\r\nexpect: bin\r\n")[0],
            What::Type("ls".to_string())
        );
    }

    #[test]
    fn keys() {
        assert_eq!(
            steps("key: ^C\nkey: ^D\nkey: ^\\\nkey: ^d\nkey: ^?\nkey: ^U\nkey: ^H\n"),
            [3, 4, 0o34, 4, 0o177, 0o25, 0o10].map(What::Key)
        );
        for bad in ["key: C", "key: ^", "key: ^CC", "key: ^1", "key: ctrl-c"] {
            assert!(error(&format!("{HEAD}{bad}\n")).starts_with("line 3: a key is written"));
        }
    }

    #[test]
    fn mistakes_name_their_line() {
        let cases = [
            ("verifies: A-1\n", "there is no title line"),
            ("title: t\ntype: x\n", "line 2: the title and verifies"),
            ("title: t\n", "there is no verifies line"),
            ("title: t\nverifies: KRN-1\n", "there are no steps"),
            ("title: t\ntitle: u\n", "line 2: a second title"),
            ("title:\n", "line 1: the title is empty"),
            ("title: t\nverifies:\n", "line 2: verifies names no"),
            (
                "title: t\nverifies: krn1\n",
                "line 2: \"krn1\" is not a requirement's ID",
            ),
            ("just words\n", "line 1: not a step"),
            (
                "title: t\nverifies: A-1\nexpct: x\n",
                "line 3: \"expct:\" is not known",
            ),
            (
                "title: t\nverifies: A-1\nexpect:\n",
                "line 3: expect has no text",
            ),
            (
                "title: t\nverifies: A-1\nabsent:\n",
                "line 3: absent has no text",
            ),
            (
                "title: t\nverifies: A-1\ntype: caf\u{e9}\n",
                "line 3: a typed line may hold only",
            ),
            (
                "title: t\nverifies: A-1\ntype: a\tb\n",
                "line 3: a typed line may hold only",
            ),
            (
                "title: t\nverifies: A-1\ntimeout: soon\nexpect: x\n",
                "line 3: the timeout must be",
            ),
            (
                "title: t\nverifies: A-1\ntimeout: 0\nexpect: x\n",
                "line 3: the timeout must be",
            ),
            (
                "title: t\nverifies: A-1\ntimeout: 1\ntimeout: 2\nexpect: x\n",
                "line 4: a second timeout",
            ),
            (
                "title: t\nverifies: A-1\nexpect: x\ntimeout: 3\ntype: ls\n",
                "line 4: no expect follows this timeout",
            ),
            (
                "title: t\nverifies: A-1\nexpect: x\nabsent: y\ntype: ls\n",
                "line 4: no expect follows this absent",
            ),
        ];
        for (text, want) in cases {
            let got = error(text);
            assert!(got.starts_with(want), "{text:?}: {got}");
        }
        let long = format!("{HEAD}type: {}\n", "x".repeat(201));
        assert!(error(&long).starts_with("line 3: the typed line is too long"));
    }

    #[test]
    fn a_timeout_is_for_the_next_expect_only() {
        let got = steps("timeout: 30\ntype: slow\nabsent: no\nexpect: a\nexpect: b\n");
        let expect = |text: &str, timeout| What::Expect {
            text: text.to_string(),
            timeout,
        };
        assert_eq!(got[2], expect("a", Some(30.0)));
        assert_eq!(got[3], expect("b", None));
    }
}
