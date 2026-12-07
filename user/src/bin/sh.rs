//! sh: the shell. Reads commands, runs them, and waits for them to finish.
//! The commands come from the terminal, or from a file: "sh file".
//!
//! Not a translation. Running a command is done as V6's shell does it
//! (source/s2/sh.c). The language is a small part of the Bourne shell's,
//! which replaced V6's in the Seventh Edition (1979): V6 had no variables,
//! and its "if" and "goto" were separate programs.
//!
//! Running a program (V6: sh.c:execute and texec): fork a child; the child
//! execs the program in the file named by the first word, passing it all
//! the words as arguments; the parent waits for the child to exit. The
//! shell knows nothing about any command. "echo" is the file /bin/echo.
//!
//! A program reads file descriptor 0 and writes file descriptor 1 without
//! knowing what they are. Normally both are the terminal. The shell can
//! make them something else before it starts the program:
//!
//!   command < file     descriptor 0 is the file
//!   command > file     descriptor 1 is the file, emptied first
//!   command >> file    descriptor 1 is the file, and writing starts at
//!                      its end
//!   one | two          descriptor 1 of "one" and descriptor 0 of "two" are
//!                      the two ends of a pipe: "two" reads what "one"
//!                      writes, while both run
//!
//! The language:
//!
//!   one ; two          run one, then two. A new line does the same
//!   # ...              a comment, to the end of the line
//!   name=value         set a variable
//!   $name              the variable's value
//!   $1 ... $9          the arguments of "sh file arguments". $0 is the
//!                      file, and $# how many arguments there are
//!   $?                 the exit status of the last command: 0 if it
//!                      succeeded
//!   'a b'  "a b"  \c   quoting: the characters are part of a word, and
//!                      mean nothing to the shell. Inside "..." the shell
//!                      still replaces $name and `command`
//!   `command`          run the command, and put what it writes here
//!   if list            run the commands of the first list; if the last of
//!   then list          them succeeds run the second list, and if not the
//!   else list          third. "else list" may be left out
//!   fi
//!   while list         run the first list; if its last command succeeds
//!   do list            run the second and start again
//!   done
//!   cd directory       change the shell's current directory
//!   exit status        leave the shell
//!
//! A program succeeds by exiting with status 0. The program "test" exists
//! to be used after "if" and "while": "if test $x = yes".
//!
//! The interrupt key, control-C, ends the program that is running, and the
//! shell goes back to reading commands, abandoning the rest of the line or
//! loop.
//!
//! Left out of the Bourne shell: for, case, functions, &, && and ||,
//! file name patterns (*), redirection of if and while, export. A variable
//! is always replaced by one word, spaces and all, where Bourne's shell
//! would split it into several.
//!
//! How it works: the shell reads lines into `text` until they make a whole
//! command (one line, unless it holds an if or a while), and then goes
//! through the text running it. There is no stage that builds a
//! description of the command first. The functions list, command and
//! pipeline each read the part of the text they are named after and run it
//! as they go, or with `run` false read over it and run nothing. That
//! second way is how the branch of an "if" that was not chosen is skipped,
//! and how the shell finds out whether it has a whole command yet. A while
//! loop goes round by moving back to where its text began.

#![no_std]
#![no_main]

use user::{
    Args, SIGINT, SIGQIT, chdir, close, creat, dup, eprint, error, exec, exit, fork, open, pipe,
    print, read, readline, seek, signal, wait,
};

/// The most words in one pipeline.
const NWORDS: usize = 32;
/// The most text in one command: a whole "while ... done", for example.
const NTEXT: usize = 2048;
/// The most bytes in the words of one pipeline. (exec takes 510.)
const NLINE: usize = 512;
/// The most variables, and the longest name and value.
const NVARS: usize = 24;
const NNAME: usize = 16;
const NVALUE: usize = 64;
/// How deep ifs and whiles may be nested.
const NNEST: usize = 16;

/// Why the shell stopped part of the way through a command.
enum Stop {
    /// The text ended too soon: inside quotes, or before a fi or a done.
    /// Another line may complete it.
    More,
    /// The command makes no sense, or could not be done.
    Fail(&'static [u8]),
    /// A program was ended by the interrupt key. Whatever the shell was in
    /// the middle of, a loop for instance, is abandoned.
    Interrupted,
}

/// One piece of a command.
#[derive(Clone, Copy, PartialEq)]
enum Token {
    /// A word: where it starts and ends. In the text of a command, with
    /// its quotes and $s still in it; in a Line, after they are dealt with.
    Word(usize, usize),
    /// ; or a new line
    End,
    /// |
    Pipe,
    /// <
    In,
    /// >
    Out,
    /// >>
    Append,
    /// No more text.
    Eof,
}

/// The words of one pipeline as the programs will get them: quotes gone,
/// variables replaced. One after another in `bytes`; a Token::Word says
/// where each is.
struct Line {
    bytes: [u8; NLINE],
    len: usize,
}

impl Line {
    fn push(&mut self, c: u8) -> Result<(), Stop> {
        if self.len == NLINE {
            return Err(Stop::Fail(b"line too long"));
        }
        self.bytes[self.len] = c;
        self.len += 1;
        Ok(())
    }

    fn extend(&mut self, s: &[u8]) -> Result<(), Stop> {
        s.iter().try_for_each(|&c| self.push(c))
    }

    /// Add a number, in decimal.
    fn number(&mut self, n: usize) -> Result<(), Stop> {
        if n >= 10 {
            self.number(n / 10)?;
        }
        self.push(b'0' + (n % 10) as u8)
    }
}

/// A variable. Not in use if the name is empty.
#[derive(Clone, Copy)]
struct Var {
    name: [u8; NNAME],
    nlen: usize,
    value: [u8; NVALUE],
    vlen: usize,
}

struct Shell {
    /// The command being run, and how much of `text` it takes.
    text: [u8; NTEXT],
    end: usize,
    /// How far through the text the shell has got.
    pos: usize,
    /// How many ifs and whiles it is inside.
    nest: usize,
    /// The exit status of the last command: $?
    status: usize,
    vars: [Var; NVARS],
    /// $0 to $9, and how many of them there are.
    args: [&'static [u8]; 10],
    nargs: usize,
    /// The file descriptor commands are read from: 0, or the file of
    /// "sh file".
    input: usize,
    /// Is this shell ignoring the interrupt and quit keys? One that takes
    /// its commands from the terminal does. The programs it starts must
    /// not.
    ignoring: bool,
}

/// Make file descriptor `to` another name for the open file fd, and close
/// fd.
///
/// There is no call that does this directly. dup gives the lowest
/// descriptor not in use, so close `to` first, and that is the one it
/// gives, as long as every descriptor below `to` is in use.
/// V6: sh.c:execute, "close(0); dup(pf1[0]);".
fn redirect(fd: usize, to: usize) {
    let _ = close(to);
    let _ = dup(fd);
    let _ = close(fd);
}

/// May a variable be called this? Letters, digits and _, not starting with
/// a digit.
fn is_name(s: &[u8]) -> bool {
    !s.is_empty()
        && !s[0].is_ascii_digit()
        && s.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
}

/// What the shell says when a program is ended by a signal.
///
/// V6: sh.c:mesg. Nothing for the interrupt key, which the user has just
/// pressed, or for the end of a pipe.
const MESSAGES: [&[u8]; 14] = [
    b"",
    b"Hangup",
    b"",
    b"Quit",
    b"Illegal instruction",
    b"Trace/BPT trap",
    b"IOT trap",
    b"EMT trap",
    b"Floating exception",
    b"Killed",
    b"Bus error",
    b"Memory fault",
    b"Bad system call",
    b"",
];

/// What a child's status from wait means as an exit status. Err if the
/// child was ended by the interrupt key.
///
/// V6: sh.c:pwait.
fn exit_status(status: usize) -> Result<usize, Stop> {
    // The low byte is the number of the signal that ended the program, or
    // 0 if it called exit, in which case the high byte is what it passed.
    let sig = status & 0o177;
    if sig == 0 {
        return Ok(status >> 8);
    }
    if sig == SIGINT {
        return Err(Stop::Interrupted);
    }
    let message = MESSAGES.get(sig).copied().unwrap_or(b"Signal");
    if !message.is_empty() {
        eprint(message);
        eprint(b"\n");
    }
    Ok(128 + sig)
}

impl Shell {
    // Reading the text.

    /// The next byte of the text, if there is one.
    fn byte(&self) -> Option<u8> {
        (self.pos < self.end).then(|| self.text[self.pos])
    }

    /// Take the next token from the text.
    ///
    /// V6: sh.c:word.
    fn token(&mut self) -> Result<Token, Stop> {
        // Skip spaces, comments, and a \ at the end of a line, which
        // joins the next line to this one.
        loop {
            match self.byte() {
                Some(b' ' | b'\t') => self.pos += 1,
                Some(b'\\') if self.text[self.pos + 1..self.end].first() == Some(&b'\n') => {
                    self.pos += 2;
                    if self.pos == self.end {
                        // The next line has not been read yet.
                        return Err(Stop::More);
                    }
                }
                Some(b'#') => {
                    while !matches!(self.byte(), None | Some(b'\n')) {
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }
        let start = self.pos;
        let Some(c) = self.byte() else {
            return Ok(Token::Eof);
        };
        self.pos += 1;
        Ok(match c {
            b'\n' | b';' => Token::End,
            b'|' => Token::Pipe,
            b'<' => Token::In,
            b'>' if self.byte() == Some(b'>') => {
                self.pos += 1;
                Token::Append
            }
            b'>' => Token::Out,
            _ => {
                // A word: up to a space or one of the characters above
                // that is not quoted. `quote` is the kind of quotes the
                // shell is inside, or 0. What the quotes mean is expand's
                // business; here they only decide where the word ends.
                self.pos = start;
                let mut quote = 0;
                while let Some(c) = self.byte() {
                    if c == b'\\' && (quote == 0 || quote == b'"') {
                        // Whatever follows a \ is part of the word.
                        self.pos += 1;
                    } else if quote != 0 {
                        if c == quote {
                            quote = 0;
                        }
                    } else if matches!(c, b'\'' | b'"' | b'`') {
                        quote = c;
                    } else if b" \t\n;|<>".contains(&c) {
                        break;
                    }
                    self.pos += 1;
                }
                if quote != 0 || self.pos > self.end {
                    return Err(Stop::More);
                }
                Token::Word(start, self.pos)
            }
        })
    }

    /// Take the next token, which must be the word `word`.
    fn expect(&mut self, word: &[u8]) -> Result<(), Stop> {
        match self.token()? {
            Token::Word(a, b) if &self.text[a..b] == word => Ok(()),
            Token::Eof => Err(Stop::More),
            _ => Err(Stop::Fail(b"syntax error")),
        }
    }

    // Variables.

    /// The value of a variable: nothing, if it has not been set.
    fn get(&self, name: &[u8]) -> &[u8] {
        self.vars
            .iter()
            .find(|v| &v.name[..v.nlen] == name)
            .map_or(&[], |v| &v.value[..v.vlen])
    }

    fn set(&mut self, name: &[u8], value: &[u8]) -> Result<(), Stop> {
        if name.len() > NNAME || value.len() > NVALUE {
            return Err(Stop::Fail(b"name or value too long"));
        }
        // The variable of that name, or else the first one not in use.
        let found = self.vars.iter().position(|v| &v.name[..v.nlen] == name);
        let unused = self.vars.iter().position(|v| v.nlen == 0);
        let Some(i) = found.or(unused) else {
            return Err(Stop::Fail(b"too many variables"));
        };
        let v = &mut self.vars[i];
        v.name[..name.len()].copy_from_slice(name);
        v.nlen = name.len();
        v.value[..value.len()].copy_from_slice(value);
        v.vlen = value.len();
        Ok(())
    }

    // Turning a word of the text into what the program gets.

    /// Add the word text[a..b] to line: take the quotes off, and replace
    /// $name with the variable's value and `command` with what the command
    /// writes.
    fn expand(&mut self, a: usize, b: usize, line: &mut Line) -> Result<(), Stop> {
        let mut i = a;
        // Inside "..."?
        let mut quoted = false;
        while i < b {
            let c = self.text[i];
            i += 1;
            match c {
                // '...': everything up to the next ' as it is.
                b'\'' if !quoted => {
                    while self.text[i] != b'\'' {
                        line.push(self.text[i])?;
                        i += 1;
                    }
                    i += 1;
                }
                b'"' => quoted = !quoted,
                // \c: the character c as it is. \ and a new line: nothing.
                b'\\' if i < b => {
                    if self.text[i] != b'\n' {
                        line.push(self.text[i])?;
                    }
                    i += 1;
                }
                b'$' => i = self.dollar(i, b, line)?,
                b'`' => {
                    let n = self.text[i..b].iter().position(|&c| c == b'`');
                    let end = i + n.unwrap_or(b - i);
                    self.substitute(i, end, line)?;
                    i = end + 1;
                }
                _ => line.push(c)?,
            }
        }
        Ok(())
    }

    /// text[i] follows a $. Add the value that is asked for to line, and
    /// return where the text carries on.
    fn dollar(&self, mut i: usize, end: usize, line: &mut Line) -> Result<usize, Stop> {
        match self.text[i..end].first() {
            Some(&c @ b'0'..=b'9') => {
                let n = (c - b'0') as usize;
                if n < self.nargs {
                    line.extend(self.args[n])?;
                }
                Ok(i + 1)
            }
            Some(b'?') => line.number(self.status).map(|_| i + 1),
            Some(b'#') => line.number(self.nargs - 1).map(|_| i + 1),
            _ => {
                let start = i;
                while i < end && (self.text[i].is_ascii_alphanumeric() || self.text[i] == b'_') {
                    i += 1;
                }
                if i == start {
                    // Not a name: the $ is only a $.
                    line.push(b'$')?;
                } else {
                    line.extend(self.get(&self.text[start..i]))?;
                }
                Ok(i)
            }
        }
    }

    /// `command`: run the commands in text[a..b] with their output going
    /// to a pipe, and add what comes out of the pipe to line, without the
    /// new line at its end, and with a space for any other new line.
    ///
    /// The commands are run by a child, which is a copy of this shell with
    /// all its variables. It runs that part of the text and exits.
    fn substitute(&mut self, a: usize, b: usize, line: &mut Line) -> Result<(), Stop> {
        let Ok((r, w)) = pipe() else {
            return Err(Stop::Fail(b"cannot make a pipe"));
        };
        let child = match fork() {
            Ok(0) => {
                redirect(w, 1);
                let _ = close(r);
                self.pos = a;
                self.end = b;
                // This copy of the shell is, to the user, part of the
                // command: the interrupt key should end it too.
                if self.ignoring {
                    let _ = signal(SIGINT, false);
                    let _ = signal(SIGQIT, false);
                    self.ignoring = false;
                }
                if let Err(Stop::Fail(why)) = self.list(true, &[]) {
                    eprint(why);
                    eprint(b"\n");
                }
                exit(self.status);
            }
            Ok(child) => child,
            Err(_) => {
                let _ = close(r);
                let _ = close(w);
                return Err(Stop::Fail(b"cannot fork"));
            }
        };
        let _ = close(w);
        let start = line.len;
        let mut result = Ok(());
        // Read until the child, and whatever it started, has closed the
        // other end.
        let mut buf = [0u8; 64];
        while let Ok(n @ 1..) = read(r, &mut buf) {
            result = line.extend(&buf[..n]);
            if result.is_err() {
                break;
            }
        }
        let _ = close(r);
        while line.len > start && line.bytes[line.len - 1] == b'\n' {
            line.len -= 1;
        }
        // Several lines of output become one line.
        for c in &mut line.bytes[start..line.len] {
            if *c == b'\n' {
                *c = b' ';
            }
        }
        while let Ok((pid, status)) = wait() {
            if pid == child {
                self.status = exit_status(status)?;
                break;
            }
        }
        result
    }

    // Running commands.

    /// Run commands until the next word is one of `ends`: the "then" that
    /// ends the list after "if", for example. That word is left to be
    /// read. With no ends, run to the end of the text.
    ///
    /// With `run` false, here and below: read over the commands without
    /// running them.
    fn list(&mut self, run: bool, ends: &[&[u8]]) -> Result<(), Stop> {
        loop {
            let start = self.pos;
            match self.token()? {
                Token::End => continue,
                Token::Eof if ends.is_empty() => return Ok(()),
                Token::Eof => return Err(Stop::More),
                Token::Word(a, b) if ends.contains(&&self.text[a..b]) => {
                    self.pos = start;
                    return Ok(());
                }
                _ => {
                    self.pos = start;
                    self.command(run)?;
                }
            }
        }
    }

    /// Run one command: an if, a while, or a pipeline.
    fn command(&mut self, run: bool) -> Result<(), Stop> {
        let start = self.pos;
        let word = match self.token()? {
            Token::Word(a, b) => &self.text[a..b],
            _ => &[],
        };
        let (is_if, is_while) = (word == b"if", word == b"while");
        if !is_if && !is_while {
            if [&b"then"[..], b"else", b"fi", b"do", b"done"].contains(&word) {
                return Err(Stop::Fail(b"syntax error"));
            }
            self.pos = start;
            return self.pipeline(run);
        }
        // Each level of nesting is this function calling itself, by way of
        // list, and the stack is not endless.
        if self.nest == NNEST {
            return Err(Stop::Fail(b"too deeply nested"));
        }
        self.nest += 1;
        if is_if {
            self.list(run, &[b"then"])?;
            self.expect(b"then")?;
            let yes = self.status == 0;
            self.list(run && yes, &[b"else", b"fi"])?;
            if self.expect(b"fi").is_err() {
                // It was "else".
                if run && !yes {
                    self.status = 0;
                }
                self.list(run && !yes, &[b"fi"])?;
                self.expect(b"fi")?;
            } else if run && !yes {
                // Nothing was run. That is not a failure.
                self.status = 0;
            }
        } else {
            let top = self.pos;
            loop {
                self.list(run, &[b"do"])?;
                self.expect(b"do")?;
                let yes = run && self.status == 0;
                self.list(yes, &[b"done"])?;
                self.expect(b"done")?;
                if !yes {
                    break;
                }
                // Go round again: back to the text after "while".
                self.pos = top;
            }
            if run {
                self.status = 0;
            }
        }
        self.nest -= 1;
        Ok(())
    }

    /// Run one pipeline: a command, or several with | between them, up to
    /// the ; or new line that ends it.
    fn pipeline(&mut self, run: bool) -> Result<(), Stop> {
        // Collect its tokens, with the words expanded into `line`.
        let mut line = Line {
            bytes: [0; NLINE],
            len: 0,
        };
        let mut tokens = [Token::End; NWORDS];
        let mut n = 0;
        // For checking that it makes sense: how many words the command
        // has so far, whether the last token was < > or >>, which must be
        // followed by a file name, and whether there has been a |.
        let (mut words, mut file, mut piped) = (0, false, false);
        loop {
            let mut token = self.token()?;
            match token {
                Token::End | Token::Eof => break,
                Token::Word(..) if file => file = false,
                Token::Word(..) => words += 1,
                // Each side of a | must be a command, and each < or > must
                // have its file.
                _ if file || (token == Token::Pipe && words == 0) => {
                    return Err(Stop::Fail(b"syntax error"));
                }
                Token::Pipe => (words, piped) = (0, true),
                _ => file = true,
            }
            if n == NWORDS {
                return Err(Stop::Fail(b"too many words"));
            }
            if run && let Token::Word(a, b) = token {
                let start = line.len;
                self.expand(a, b, &mut line)?;
                token = Token::Word(start, line.len);
            }
            tokens[n] = token;
            n += 1;
        }
        // "> file" alone is allowed: it makes the file, or empties it.
        if file || (piped && words == 0) {
            return Err(Stop::Fail(b"syntax error"));
        }
        if !run || n == 0 {
            return Ok(());
        }
        let tokens = &tokens[..n];
        let word = |i: usize| match tokens.get(i) {
            Some(&Token::Word(a, b)) => Some(&line.bytes[a..b]),
            _ => None,
        };

        // What the shell does itself.
        if n == 1
            && let Some(first) = word(0)
            && let Some(eq) = first.iter().position(|&c| c == b'=')
            && is_name(&first[..eq])
        {
            // name=value
            self.status = 0;
            return self.set(&first[..eq], &first[eq + 1..]);
        }
        if word(0) == Some(b"cd") {
            // The current directory belongs to a process. A separate cd
            // program would change its own, exit, and leave the shell
            // where it was. V6: sh.c:execute, "chdir".
            let dir = word(1).unwrap_or(b"/");
            self.status = match chdir(dir) {
                Ok(_) => 0,
                Err(e) => {
                    error(b"cd", dir, e);
                    1
                }
            };
            return Ok(());
        }
        if word(0) == Some(b"exit") {
            let mut status = self.status;
            if let Some(arg) = word(1) {
                status = arg
                    .iter()
                    .filter(|c| c.is_ascii_digit())
                    .fold(0, |n, &c| (n * 10 + (c - b'0') as usize) & 0o377);
            }
            exit(status);
        }

        // Programs. `input` is the reading end of the pipe that the
        // command before this one writes to.
        let mut input = None;
        let mut last = Err(0);
        let mut commands = tokens.split(|t| *t == Token::Pipe).peekable();
        while let Some(command) = commands.next() {
            // Every command but the last writes to a new pipe.
            let output = if commands.peek().is_none() {
                None
            } else {
                match pipe() {
                    Ok(ends) => Some(ends),
                    Err(_) => {
                        eprint(b"cannot make a pipe\n");
                        break;
                    }
                }
            };
            last = fork();
            match last {
                Ok(0) => {
                    // The child has copies of every descriptor the shell
                    // has open. Move the pipe ends to 0 and 1, where the
                    // program will look, and close the rest.
                    if let Some(fd) = input {
                        redirect(fd, 0);
                    }
                    if let Some((r, w)) = output {
                        redirect(w, 1);
                        let _ = close(r);
                    }
                    if self.input != 0 {
                        let _ = close(self.input);
                    }
                    // The interrupt key is for the program, not for the
                    // shell. V6: sh.c:execute, "signal(INTR, 0)".
                    if self.ignoring {
                        let _ = signal(SIGINT, false);
                        let _ = signal(SIGQIT, false);
                    }
                    exit(run_program(command, &line));
                }
                Ok(_) => {}
                Err(_) => eprint(b"cannot fork\n"),
            }
            // The shell must not keep either end open. A reader sees the
            // end of the file only when nobody at all has the writing end
            // open, and the shell would be somebody.
            if let Some(fd) = input.take() {
                let _ = close(fd);
            }
            if let Some((r, w)) = output {
                let _ = close(w);
                input = Some(r);
            }
        }
        if let Some(fd) = input {
            let _ = close(fd);
        }
        // Wait for all of them. The status of the pipeline is the status
        // of its last command.
        self.status = 1;
        let mut result = Ok(());
        while let Ok((pid, status)) = wait() {
            match exit_status(status) {
                Ok(status) if Ok(pid) == last => self.status = status,
                Ok(_) => {}
                Err(stop) => result = Err(stop),
            }
        }
        result
    }
}

/// Become the program that `tokens` names, with its words in `line`.
/// Called in the child. Returns only if no such program could be run.
fn run_program(tokens: &[Token], line: &Line) -> usize {
    // Take out "< file", "> file" and ">> file", and do what they say.
    // The words that are left are the program's arguments.
    let mut args: [&[u8]; NWORDS] = [&[]; NWORDS];
    let mut nargs = 0;
    let mut tokens = tokens.iter();
    while let Some(&token) = tokens.next() {
        if let Token::Word(a, b) = token {
            args[nargs] = &line.bytes[a..b];
            nargs += 1;
            continue;
        }
        // (pipeline has checked that a file name follows.)
        let Some(&Token::Word(a, b)) = tokens.next() else {
            return 2;
        };
        let file = &line.bytes[a..b];
        // The file opened next gets the lowest free descriptor, which is
        // the one just closed. Open files survive exec. The shell's own
        // descriptors are not affected: this is the child.
        // V6: sh.c:execute.
        let opened = match token {
            Token::In => {
                let _ = close(0);
                open(file, 0)
            }
            Token::Append => {
                let _ = close(1);
                match open(file, 1) {
                    // Start writing at the end of what is there.
                    Ok(fd) => seek(fd, 0, 2).map(|_| fd),
                    Err(_) => creat(file, 0o666),
                }
            }
            _ => {
                let _ = close(1);
                creat(file, 0o666)
            }
        };
        if let Err(e) = opened {
            error(b"cannot open", file, e);
            return 1;
        }
    }
    if nargs == 0 {
        // "> file" with no command: making the file was all there was to
        // do.
        return 0;
    }
    let args = &args[..nargs];
    let name = args[0];
    // Try the name as it is, and then in /bin.
    // V6: sh.c:texec, which also tries /usr/bin.
    let mut e = exec(name, args);
    let mut path = [0u8; 64];
    let bin = b"/bin/";
    if !name.contains(&b'/') && bin.len() + name.len() <= path.len() {
        path[..bin.len()].copy_from_slice(bin);
        path[bin.len()..bin.len() + name.len()].copy_from_slice(name);
        e = exec(&path[..bin.len() + name.len()], args);
    }
    if e == 2 {
        eprint(name);
        eprint(b": not found\n");
    } else {
        error(b"cannot run", name, e);
    }
    1
}

#[unsafe(no_mangle)]
fn main(mut args: Args) -> usize {
    let mut sh = Shell {
        text: [0; NTEXT],
        end: 0,
        pos: 0,
        nest: 0,
        status: 0,
        vars: [Var {
            name: [0; NNAME],
            nlen: 0,
            value: [0; NVALUE],
            vlen: 0,
        }; NVARS],
        args: [b""; 10],
        nargs: 1,
        input: 0,
        ignoring: false,
    };
    sh.args[0] = args.next().unwrap_or(b"sh");
    // "sh file arguments": the commands come from the file, which is $0,
    // and the arguments are $1, $2...
    let file = args.next();
    if let Some(file) = file {
        match open(file, 0) {
            Ok(fd) => sh.input = fd,
            Err(e) => {
                error(b"sh", file, e);
                return 1;
            }
        }
        sh.args[0] = file;
        for arg in args.take(9) {
            sh.args[sh.nargs] = arg;
            sh.nargs += 1;
        }
    }
    // The terminal gets a prompt. (V6: sh.c:main, "if(argc > 1) promp = 0".)
    let prompt = file.is_none();
    // A shell at the terminal is not ended by the interrupt key: the
    // program it is running is. A shell running a file of commands is
    // ended like any other program, and the file with it.
    // V6: sh.c:main, "signal(QUIT, 1); signal(INTR, 1);" for a login shell.
    if prompt {
        sh.ignoring = true;
        let _ = signal(SIGINT, true);
        let _ = signal(SIGQIT, true);
    }

    loop {
        // Read lines until they make a whole command.
        sh.end = 0;
        let whole = loop {
            if prompt {
                print(if sh.end == 0 { b"% " } else { b"> " });
            }
            let n = readline(sh.input, &mut sh.text[sh.end..]).unwrap_or(0);
            if n == 0 {
                // End of the input: control-D on the terminal. The shell
                // is done. (init will start another.)
                if sh.end != 0 {
                    eprint(b"syntax error: end of file\n");
                    sh.status = 2;
                }
                if prompt {
                    print(b"\n");
                }
                return sh.status;
            }
            sh.end += n;
            if sh.end == NTEXT {
                // No room for the rest. Read to the end of the line, so as
                // not to take the rest of it as another command.
                let mut c = [0u8];
                while c[0] != b'\n' && read(sh.input, &mut c) == Ok(1) {}
                break Err(Stop::Fail(b"command too long"));
            }
            // Go through it without running anything, to see whether all
            // of it is there.
            sh.pos = 0;
            sh.nest = 0;
            match sh.list(false, &[]) {
                Err(Stop::More) => continue,
                other => break other,
            }
        };
        sh.pos = 0;
        match whole.and_then(|_| sh.list(true, &[])) {
            Err(Stop::Fail(why)) => {
                eprint(why);
                eprint(b"\n");
                sh.status = 2;
                // A file of commands with a mistake in it is not carried
                // on with.
                if !prompt {
                    return 2;
                }
            }
            Err(Stop::Interrupted) => {
                // The rest of the command is abandoned. Start a new line:
                // the program may have stopped in the middle of one.
                eprint(b"\n");
                sh.status = 128 + SIGINT;
            }
            _ => {}
        }
    }
}
