//! From LexMarkdown.cxx (Jon Strait).

use super::*;

const DEFAULT: u8 = 0;
const LINE_BEGIN: u8 = 1;
const PRECHAR: u8 = 12;
const FRONT_MARK: u8 = 22;
const FRONT: u8 = 23;
const FRONT_KEY: u8 = 24;

fn newline(c: u8) -> bool {
    matches!(c, b'\n' | b'\r' | 0)
}

/// `=====` under a heading.
fn underline(c: &mut Cx, style: u8) -> bool {
    let l = &c.line[c.i..];
    let mut n = l.iter().take_while(|&&b| b == l[0]).count();
    n += l[n..].iter().take_while(|&&b| blank(b)).count();
    if newline(c.at(n as isize)) {
        c.set(style);
        c.fwd(n);
        return true;
    }
    false
}

/// The marks at both ends of a heading; its words have no colour of their own.
fn heading(c: &mut Cx, level: usize) {
    let style = 5 + level as u8;
    c.set(style);
    c.fwd(level);
    c.set(DEFAULT);
    c.fwd(1);
    let mut on = false;
    while c.more() && !newline(c.ch()) {
        if c.ch() == b'#' && !on {
            c.set(style);
            on = true;
        } else if c.ch() != b'#' {
            c.set(DEFAULT);
            on = false;
        }
        c.fwd(1);
    }
    c.set(LINE_BEGIN);
}

fn complete(c: &Cx, token: &[u8]) -> bool {
    let mut i = token.len() as isize;
    while !newline(c.at(i)) {
        if c.at(i) == token[0] && c.at(i - 1) != token[0] {
            return term_start(c) && (token.len() < 2 || c.at(i + 1) == token[1]);
        }
        i += 1;
    }
    false
}
fn term_start(c: &Cx) -> bool {
    c.i == 0 || c.prev() == 0 || space(c.prev())
}

fn rule(c: &mut Cx, content: bool) -> bool {
    let (first, mut count, mut i) = (c.ch(), 1, 0);
    loop {
        i += 1;
        let b = c.at(i);
        if b == first {
            count += 1;
        } else if !blank(b) {
            if newline(b) && count >= 3 && !content {
                c.set(17);
                c.fwd(i as usize);
                c.set(LINE_BEGIN);
                return true;
            }
            c.set(DEFAULT);
            return false;
        }
    }
}

/// `n` is the number of the line up to 2, `inner` the kind of the front matter, `inner_mode` 1 when the line before had
/// letters, `flag` 1 inside the address of a link.
pub(crate) fn line(_: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let content = from.inner_mode != 0;
    let mut front = from.inner;
    let mut address = from.flag != 0;
    let mut indent = 0;
    if from.n == 0 {
        front = match c.line.get(..3) {
            Some(b"---") => b':',
            Some(b"+++") => b'=',
            Some(b";;;") => b'{',
            _ => 0,
        };
        if front != 0 {
            c.st = FRONT_MARK;
        }
    }
    while c.more() {
        if c.ch() == b'\\' {
            c.fwd(1);
            continue;
        }
        let mut stay = false;
        if c.st == 15 {
            c.set(LINE_BEGIN);
        }
        match c.st {
            20 if c.is("``") => {
                c.fwd(if c.at(2) == b'`' { 3 } else { 2 });
                c.set(DEFAULT);
            }
            19 if c.ch() == b'`' && c.prev() != b' ' => c.fwd_set(DEFAULT),
            FRONT_MARK if c.at_start() && from.n > 0 => c.set(match c.ch() {
                _ if from.n > 1 => DEFAULT,
                b'{' => FRONT,
                _ => FRONT_KEY,
            }),
            FRONT if c.at_start() => {
                let mark = match front {
                    b':' => "---",
                    b'=' => "+++",
                    _ => ";;;",
                };
                c.set(match c.ch() {
                    _ if c.is(mark) => FRONT_MARK,
                    b'{' | b'}' => FRONT,
                    _ => FRONT_KEY,
                });
            }
            FRONT_KEY if c.at_end() || c.ch() == front || c.ch() == if front == b'{' { b':' } else { b' ' } => c.set(FRONT),
            2 | 3 | 16 => {
                let mark = ["**", "__", "~~"][if c.st == 16 { 2 } else { c.st as usize - 2 }];
                if (c.is(mark) && c.prev() != b' ') || newline(c.at(2)) {
                    c.fwd(2);
                    c.set(DEFAULT);
                }
            }
            4 | 5 if (c.ch() == if c.st == 4 { b'*' } else { b'_' } && c.prev() != b' ') || newline(c.next()) => c.fwd_set(DEFAULT),
            21 if c.at_start() && c.is("~~~") => {
                c.i = c.len();
                c.set(DEFAULT);
            }
            LINE_BEGIN => {
                let marks = c.line[c.i.min(c.len())..].iter().take(6).take_while(|&&b| b == b'#').count();
                if marks == 1 && c.next() == b'.' && blank(c.at(2)) {
                    c.set(PRECHAR);
                } else if marks > 0 {
                    heading(c, marks);
                } else if c.is("~~~") {
                    c.set(if content { DEFAULT } else { 21 });
                } else if c.ch() == b'=' {
                    let done = content && underline(c, 6);
                    c.set(if done { LINE_BEGIN } else { DEFAULT });
                } else if c.ch() == b'-' {
                    let done = content && underline(c, 7);
                    c.set(if done { LINE_BEGIN } else { PRECHAR });
                } else if newline(c.ch()) {
                    c.set(LINE_BEGIN);
                } else {
                    c.set(PRECHAR);
                }
                indent = 0;
            }
            6..=11 if newline(c.ch()) => c.set(LINE_BEGIN),
            _ => {}
        }
        if c.st == PRECHAR {
            let ch = c.ch();
            if ch == b'>' && indent <= 4 {
                c.set(15);
            } else if matches!(ch, b'-' | b'*' | b'_') && rule(c, content) {
            } else if matches!(ch, b'-' | b'*' | b'+') && blank(c.next()) {
                c.set(13);
                c.fwd_set(DEFAULT);
            } else if digit(ch) {
                let n = c.line[c.i..].iter().take_while(|&&b| digit(b)).count();
                if c.at(n as isize) == b'.' && blank(c.at(n as isize + 1)) {
                    c.set(14);
                    c.fwd(n + 1);
                }
                c.set(DEFAULT);
            } else if ch == b'#' && c.next() == b'.' && blank(c.at(2)) {
                c.set(14);
                c.fwd(2);
                c.set(DEFAULT);
            } else if ch != b' ' || indent > 2 {
                c.set(DEFAULT);
            } else {
                indent += 1;
            }
        }
        if c.st == 18 && c.prev() != b'\\' {
            if c.is("](") {
                c.fwd(2);
                address = true;
            } else if c.is("]:") {
                c.fwd(2);
                c.set(DEFAULT);
            } else if !address && c.ch() == b']' {
                c.fwd_set(DEFAULT);
            } else if address && c.ch() == b')' {
                c.fwd_set(DEFAULT);
                address = false;
            }
        }
        if c.st == DEFAULT && c.more() {
            if c.at_start() && c.ch() == b'#' {
                c.set(LINE_BEGIN);
                stay = true;
            }
            if c.is("![") {
                c.set(18);
                c.fwd(1);
            } else if c.ch() == b'[' && c.prev() != b'\\' {
                c.set(18);
            } else if c.is("``") && c.at(3) != b' ' && term_start(c) {
                let n = if c.at(2) == b'`' { 2 } else { 1 };
                c.set(20);
                c.fwd(n);
            } else if c.ch() == b'`' && c.next() != b' ' && complete(c, b"`") {
                c.set(19);
            } else if c.is("**") && c.at(2) != b' ' && complete(c, b"**") {
                c.set(2);
                c.fwd(1);
            } else if c.is("__") && c.at(2) != b' ' && complete(c, b"__") {
                c.set(3);
                c.fwd(1);
            } else if c.ch() == b'*' && c.next() != b' ' && complete(c, b"*") {
                c.set(4);
            } else if c.ch() == b'_' && c.next() != b' ' && complete(c, b"_") {
                c.set(5);
            } else if c.is("~~") && !matches!(c.at(2), b'~' | b' ') && complete(c, b"~~") {
                c.set(16);
                c.fwd(1);
            } else if newline(c.ch()) {
                c.set(LINE_BEGIN);
            }
        }
        if !stay {
            c.fwd(1);
        }
    }
    c.set(c.st);
    State {
        mode: c.st,
        inner: front,
        inner_mode: c.line.iter().any(|&b| !matches!(b, b' ' | b'\t' | b'\r')) as u8,
        flag: address as u8,
        n: (from.n + 1).min(2),
        ..Default::default()
    }
}
