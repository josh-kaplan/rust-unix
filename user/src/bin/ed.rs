//! ed: the editor.
//!
//! V6: source/s1/ed.c. Not a translation: a new, smaller program that
//! works the same way for the commands it has.
//!
//! ed keeps a copy of a file in memory, the buffer, and changes the copy.
//! Nothing happens to the file until the command w writes the buffer back.
//! There is no screen of text: you tell ed which lines you mean by number,
//! and ask to see them.
//!
//! A command is one line: the lines it applies to, a letter, and for some
//! letters something more. "2,5p" prints lines 2 to 5.
//!
//!   Lines:     7        line 7
//!              .        the current line: the last one a command touched
//!              $        the last line
//!              /text/   the next line containing text, going round from
//!                       the end to the start
//!              +2  -1   counted from the current line, or from any of the
//!                       above: $-1, /text/+2
//!              a,b      lines a to b.  ,  alone is 1,$: every line
//!
//!   Commands:  p        print the lines                      (.)
//!              n        print them with their numbers        (.)
//!              a        add lines after the line             (.)
//!              i        add lines before the line            (.)
//!              c        replace the lines with new ones      (.)
//!              d        delete the lines                     (.)
//!              s/old/new/   change the first "old" in each of the
//!                       lines to "new"; all of them with g after the
//!                       last /, and print the result with p   (.)
//!              w file   write the lines to the file          (1,$)
//!              r file   add the file's lines after the line  ($)
//!              e file   start again with the file
//!              f file   the remembered file name: show it, or set it
//!              =        print the line's number              ($)
//!              q        quit.  Q  quits without the warning
//!
//! In brackets, the lines a command applies to if it is given none. A line
//! number alone prints that line, and an empty command prints the next
//! line. w, r and e without a name use the remembered one: the name ed was
//! started with, or the first one given.
//!
//! After a, i or c, ed is in input mode: what is typed is text, not
//! commands, until a line with only a full stop on it.
//!
//! When a command cannot be done ed prints ? and a few words, where V6's ed
//! prints only the ?.
//!
//! Left out of V6's ed: regular expressions (text is matched as it is
//! typed, in s and in /text/); the commands g, v, j, k, m, t, l, u and !;
//! backward searches; marks.

#![no_std]
#![no_main]

use user::{
    Args, SIGINT, SIGQIT, close, creat, exit, open, print, printn, read, readline, signal, write,
};

/// The most text ed can hold, in bytes.
const SIZE: usize = 64 * 1024;

/// Why a command could not be done.
type Error = &'static [u8];

const NOLINE: Error = b"no such line";
const NOROOM: Error = b"no room";
const NOTFOUND: Error = b"not found";
const UNKNOWN: Error = b"unknown command";
const UNSAVED: Error = b"not written; again to lose changes";

/// The editor's state.
///
/// The buffer is as simple as it could be: the bytes of the file, as they
/// would be written to it, in one array. Adding a line moves everything
/// after it up to make room, and deleting one moves everything down. A
/// line is found by counting newlines from the start. That is far too slow
/// for a big file and fine for 64 KiB.
///
/// (V6's ed keeps the text in a temporary file, /tmp/e12345, and in memory
/// only an array with each line's position in that file. A PDP-11 process
/// has 64 KiB for program and data together, and files are bigger than
/// that.)
struct Ed {
    /// The text: its lines one after another, each ended by a newline.
    text: [u8; SIZE],
    /// How many bytes of text are in use.
    len: usize,
    /// How many lines that is. The address "$".
    last: usize,
    /// The current line, the address ".". 0 if there is none.
    dot: usize,
    /// Has the text been changed since it was last written to a file?
    changed: bool,
    /// Was the last command a q or e that was refused because of that?
    warned: bool,
    /// The remembered file name, and its length. 0 if there is none.
    name: [u8; 64],
    namelen: usize,
}

/// The one editor. It is far too big for the stack, which is 16 KiB. All
/// zeros to start with, so it takes no room in the program's file: the
/// kernel's exec supplies the memory (the .bss of user/link.ld).
static mut ED: Ed = Ed {
    text: [0; SIZE],
    len: 0,
    last: 0,
    dot: 0,
    changed: false,
    warned: false,
    name: [0; 64],
    namelen: 0,
};

/// Where pat first occurs in s. pat is not empty.
fn find(s: &[u8], pat: &[u8]) -> Option<usize> {
    s.windows(pat.len()).position(|w| w == pat)
}

/// Take a decimal number off the front of s, if there is one.
fn number(s: &mut &[u8]) -> Option<usize> {
    let digits = s.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let mut n: usize = 0;
    for &c in &s[..digits] {
        n = n.saturating_mul(10).saturating_add((c - b'0') as usize);
    }
    *s = &s[digits..];
    Some(n)
}

impl Ed {
    /// The lines of the text, each with its newline.
    fn lines(&self) -> impl Iterator<Item = &[u8]> {
        self.text[..self.len].split_inclusive(|&c| c == b'\n')
    }

    /// Where in text line n starts. Line last + 1, which does not exist,
    /// "starts" at the end of the text, so that the lines a to b are the
    /// bytes from start(a) up to start(b + 1).
    fn start(&self, n: usize) -> usize {
        self.lines()
            .take(n.saturating_sub(1))
            .map(<[u8]>::len)
            .sum()
    }

    /// Put bytes into the text at offset at, moving what is there up.
    /// Returns false if there is no room.
    fn insert(&mut self, at: usize, bytes: &[u8]) -> bool {
        let n = bytes.len();
        if self.len + n > SIZE {
            return false;
        }
        self.text.copy_within(at..self.len, at + n);
        self.text[at..at + n].copy_from_slice(bytes);
        self.len += n;
        true
    }

    /// Take n bytes out of the text at offset at, moving the rest down.
    fn remove(&mut self, at: usize, n: usize) {
        self.text.copy_within(at + n..self.len, at);
        self.len -= n;
    }

    /// The next line after the current one that contains pat, going round
    /// from the last line to the first.
    fn search(&self, pat: &[u8]) -> Result<usize, Error> {
        if pat.is_empty() {
            return Err(NOTFOUND);
        }
        let mut before = None;
        for (i, line) in self.lines().enumerate() {
            if find(line, pat).is_some() {
                if i + 1 > self.dot {
                    return Ok(i + 1);
                }
                before = before.or(Some(i + 1));
            }
        }
        before.ok_or(NOTFOUND)
    }

    /// Take a line address off the front of s. Ok(None) if there is none.
    fn address(&self, s: &mut &[u8]) -> Result<Option<usize>, Error> {
        let mut line = match s.first() {
            Some(b'.') => {
                *s = &s[1..];
                Some(self.dot)
            }
            Some(b'$') => {
                *s = &s[1..];
                Some(self.last)
            }
            Some(b'/') => {
                let mut parts = s[1..].splitn(2, |&c| c == b'/');
                let pat = parts.next().unwrap_or(&[]);
                *s = parts.next().unwrap_or(&[]);
                Some(self.search(pat)?)
            }
            _ => number(s),
        };
        // Any number of +n and -n may follow. With nothing before them
        // they count from the current line, and "+" alone means +1.
        while let Some(&sign @ (b'+' | b'-')) = s.first() {
            *s = &s[1..];
            let n = number(s).unwrap_or(1);
            let from = line.unwrap_or(self.dot);
            line = Some(if sign == b'+' {
                from.saturating_add(n)
            } else {
                from.checked_sub(n).ok_or(NOLINE)?
            });
        }
        match line {
            Some(n) if n > self.last => Err(NOLINE),
            _ => Ok(line),
        }
    }

    /// The file a command is to use: the name in arg, which is what
    /// followed the command letter, or without one the remembered name.
    /// Remembers the name if told to, or if none is remembered yet.
    /// Returns the name and its length.
    fn filename(&mut self, arg: &[u8], remember: bool) -> Result<([u8; 64], usize), Error> {
        if arg.is_empty() {
            if self.namelen == 0 {
                return Err(b"no file name");
            }
            return Ok((self.name, self.namelen));
        }
        // "wq" is not "write to the file q".
        if arg[0] != b' ' {
            return Err(UNKNOWN);
        }
        let name = arg.trim_ascii();
        let mut buf = [0; 64];
        if name.is_empty() || name.len() >= buf.len() {
            return Err(b"bad file name");
        }
        buf[..name.len()].copy_from_slice(name);
        if remember || self.namelen == 0 {
            self.name = buf;
            self.namelen = name.len();
        }
        Ok((buf, name.len()))
    }

    /// p and n: print lines a to b, with their numbers if asked.
    fn print(&mut self, a: usize, b: usize, numbers: bool) {
        if numbers {
            for (i, line) in self.lines().enumerate().skip(a - 1).take(b + 1 - a) {
                printn(i + 1);
                print(b"\t");
                print(line);
            }
        } else {
            print(&self.text[self.start(a)..self.start(b + 1)]);
        }
        self.dot = b;
    }

    /// d: delete lines a to b. The line after them becomes the current
    /// line.
    fn delete(&mut self, a: usize, b: usize) {
        let at = self.start(a);
        self.remove(at, self.start(b + 1) - at);
        self.last -= b + 1 - a;
        self.dot = a.min(self.last);
        self.changed = true;
    }

    /// a, i and c: input mode. Add the lines that are typed after line n,
    /// until a line that is only a full stop, or the end of the input.
    fn append(&mut self, mut n: usize) -> Result<(), Error> {
        let mut line = [0u8; 256];
        let mut full = false;
        loop {
            // One byte is kept back for the newline below.
            let mut len = match readline(0, &mut line[..255]) {
                Ok(0) | Err(_) => break,
                Ok(len) => len,
            };
            if &line[..len] == b".\n" {
                break;
            }
            // A line too long for `line` arrives in pieces. Each piece
            // becomes a line.
            if line[len - 1] != b'\n' {
                line[len] = b'\n';
                len += 1;
            }
            // When the text is full, keep reading to the full stop all the
            // same. Going back to command mode now would take the rest of
            // what is typed as commands.
            let at = self.start(n + 1);
            if full || !self.insert(at, &line[..len]) {
                full = true;
                continue;
            }
            n += 1;
            self.last += 1;
            self.changed = true;
        }
        self.dot = n;
        if full { Err(NOROOM) } else { Ok(()) }
    }

    /// s: in each of lines a to b, replace the first "old" with "new", or
    /// every "old" if the command ends with g. arg is what followed the s:
    /// /old/new/ and perhaps g or p. Any character may stand for the /.
    ///
    /// If the text fills up part of the way through, the replacements
    /// already made stay made.
    fn substitute(&mut self, a: usize, b: usize, arg: &[u8]) -> Result<(), Error> {
        let Some((&delim, rest)) = arg.split_first() else {
            return Err(UNKNOWN);
        };
        let mut parts = rest.split(|&c| c == delim);
        let old = parts.next().unwrap_or(&[]);
        let new = parts.next().ok_or(UNKNOWN)?;
        let flags = parts.next().unwrap_or(&[]);
        if old.is_empty() || parts.next().is_some() || flags.iter().any(|c| !b"gp".contains(c)) {
            return Err(UNKNOWN);
        }
        let global = flags.contains(&b'g');

        let mut found = false;
        // `at` walks through the text: the start of line n, and then the
        // end of each replacement made in it.
        let mut at = self.start(a);
        for n in a..=b {
            let mut first = true;
            loop {
                // The rest of line n, without its newline.
                let end = at + self.to_newline(at);
                let hit = if first || global {
                    find(&self.text[at..end], old)
                } else {
                    None
                };
                let Some(i) = hit else {
                    at = end + 1;
                    break;
                };
                if self.len - old.len() + new.len() > SIZE {
                    return Err(NOROOM);
                }
                self.remove(at + i, old.len());
                self.insert(at + i, new);
                at += i + new.len();
                first = false;
                found = true;
                self.dot = n;
                self.changed = true;
            }
        }
        if !found {
            return Err(NOTFOUND);
        }
        if flags.contains(&b'p') {
            self.print(self.dot, self.dot, false);
        }
        Ok(())
    }

    /// How many bytes from offset at to the newline that ends its line.
    fn to_newline(&self, at: usize) -> usize {
        self.text[at..self.len]
            .iter()
            .position(|&c| c == b'\n')
            .unwrap_or(self.len - at)
    }

    /// r and e: add the lines of the file called name after line `after`.
    /// Prints the number of bytes read, as V6's ed does.
    fn read_file(&mut self, name: &[u8], after: usize) -> Result<(), Error> {
        let Ok(fd) = open(name, 0) else {
            return Err(b"cannot open file");
        };
        // Read the file into the unused part of `text`, after everything
        // that is there...
        let mut end = self.len;
        let result = loop {
            // (One byte is kept back, for the newline that the file's last
            // line may be missing.)
            if end >= SIZE - 1 {
                break Err(NOROOM);
            }
            match read(fd, &mut self.text[end..SIZE - 1]) {
                Ok(0) => break Ok(()),
                Ok(n) => end += n,
                Err(_) => break Err(b"cannot read file" as Error),
            }
        };
        let _ = close(fd);
        result?;
        let n = end - self.len;
        printn(n);
        print(b"\n");
        if n == 0 {
            return Ok(());
        }
        if self.text[end - 1] != b'\n' {
            self.text[end] = b'\n';
            end += 1;
        }
        let lines = self.text[self.len..end]
            .iter()
            .filter(|&&c| c == b'\n')
            .count();
        // ...and then turn the text round so that the new lines come
        // after line `after` and the lines that followed it come last.
        let at = self.start(after + 1);
        self.text[at..end].rotate_right(end - self.len);
        self.len = end;
        self.last += lines;
        self.dot = after + lines;
        self.changed = true;
        Ok(())
    }

    /// w: write lines a to b to the file called name, replacing what the
    /// file held. Prints the number of bytes written.
    ///
    /// V6: ed.c creates the file with mode 666 too.
    fn write_file(&mut self, name: &[u8], a: usize, b: usize) -> Result<(), Error> {
        let Ok(fd) = creat(name, 0o666) else {
            return Err(b"cannot create file");
        };
        let lines = &self.text[self.start(a)..self.start(b + 1)];
        let written = write(fd, lines);
        let _ = close(fd);
        if written != Ok(lines.len()) {
            // Most likely the disk is full. What the file held before is
            // gone: creat emptied it.
            return Err(b"cannot write file");
        }
        printn(lines.len());
        print(b"\n");
        if a == 1 && b == self.last {
            self.changed = false;
        }
        Ok(())
    }

    /// Do one command. `line` is the command without its newline.
    fn command(&mut self, line: &[u8]) -> Result<(), Error> {
        let warned = core::mem::replace(&mut self.warned, false);
        let mut s = line;

        // The lines it applies to: "a,b", or "a", or nothing.
        let first = self.address(&mut s)?;
        let given = if let Some(rest) = s.strip_prefix(b",") {
            s = rest;
            let second = self.address(&mut s)?;
            Some((first.unwrap_or(1), second.unwrap_or(self.last)))
        } else {
            first.map(|n| (n, n))
        };
        // For most commands, the current line if none are given.
        let (a, b) = given.unwrap_or((self.dot, self.dot));
        // Are a to b lines that exist? (address has checked the upper end.)
        let exist = 1 <= a && a <= b;

        // The command letter, and what follows it.
        let (c, arg) = match s.split_first() {
            Some((&c, arg)) => (c, arg),
            None => (b'\n', s),
        };
        if !arg.is_empty() && !b"swref".contains(&c) {
            return Err(UNKNOWN);
        }
        if b"pndcs".contains(&c) && !exist {
            return Err(NOLINE);
        }

        match c {
            // No letter. A line number alone prints that line, and nothing
            // at all prints the line after the current one.
            b'\n' => {
                let n = if given.is_some() { b } else { self.dot + 1 };
                if n < 1 || n > self.last {
                    return Err(NOLINE);
                }
                self.print(n, n, false);
            }
            b'p' | b'n' => self.print(a, b, c == b'n'),
            b'd' => self.delete(a, b),
            // a may be given line 0: add before the first line.
            b'a' => self.append(b)?,
            b'i' => self.append(b.max(1) - 1)?,
            b'c' => {
                self.delete(a, b);
                self.append(a - 1)?;
            }
            b's' => self.substitute(a, b, arg)?,
            b'=' => {
                printn(if given.is_some() { b } else { self.last });
                print(b"\n");
            }
            b'w' => {
                // Every line, unless told otherwise. With no lines at all
                // that is lines 1 to 0: an empty file.
                if given.is_some() && !exist {
                    return Err(NOLINE);
                }
                let (a, b) = given.unwrap_or((1, self.last));
                let (name, n) = self.filename(arg, false)?;
                self.write_file(&name[..n], a, b)?;
            }
            b'r' => {
                let after = if given.is_some() { b } else { self.last };
                let (name, n) = self.filename(arg, false)?;
                self.read_file(&name[..n], after)?;
            }
            b'e' => {
                if self.changed && !warned {
                    self.warned = true;
                    return Err(UNSAVED);
                }
                let (name, n) = self.filename(arg, true)?;
                self.len = 0;
                self.last = 0;
                self.dot = 0;
                let result = self.read_file(&name[..n], 0);
                self.changed = false;
                result?;
            }
            b'f' => {
                let (name, n) = self.filename(arg, true)?;
                print(&name[..n]);
                print(b"\n");
            }
            b'q' => {
                if self.changed && !warned {
                    self.warned = true;
                    return Err(UNSAVED);
                }
                exit(0);
            }
            b'Q' => exit(0),
            _ => return Err(UNKNOWN),
        }
        Ok(())
    }

    /// Do a command, and say so if it could not be done.
    fn run(&mut self, line: &[u8]) {
        if let Err(why) = self.command(line) {
            print(b"? ");
            print(why);
            print(b"\n");
        }
    }
}

#[unsafe(no_mangle)]
fn main(mut args: Args) -> usize {
    let ed = &raw mut ED;
    // SAFETY: this is the only reference to ED ever made, and a program
    // has one thread, so nothing else can be using it.
    let ed = unsafe { &mut *ed };
    let mut line = [0u8; 256];

    // The interrupt key must not end the editor and lose the text.
    // (V6: ed.c has the kernel call its function onintr instead, which
    // prints "?" and goes back to reading commands.)
    let _ = signal(SIGINT, true);
    let _ = signal(SIGQIT, true);

    // "ed file" starts with the command "e file". If there is no such file
    // that fails, and the name is remembered for a later w to create.
    if let Some(name) = args.nth(1) {
        let n = name.len().min(line.len() - 2);
        line[..2].copy_from_slice(b"e ");
        line[2..2 + n].copy_from_slice(&name[..n]);
        ed.run(&line[..2 + n]);
    }
    loop {
        match readline(0, &mut line) {
            // The end of the input is a q. If that q is refused because
            // the text has not been written, the next one is not.
            Ok(0) | Err(_) => ed.run(b"q"),
            Ok(n) => ed.run(line[..n].strip_suffix(b"\n").unwrap_or(&line[..n])),
        }
    }
}
