//! From LexBash.cxx (Neil Hodgson, Kein-Hong Man, Zufu Liu), with the options 1.1.1 leaves as they are: nothing is
//! coloured inside strings, backquotes, `${}` and here documents.

use super::*;

const DEFAULT: u8 = 0;
const ERROR: u8 = 1;
const COMMENT: u8 = 2;
const NUMBER: u8 = 3;
const WORD: u8 = 4;
const STRING: u8 = 5;
const CHARACTER: u8 = 6;
const OPERATOR: u8 = 7;
const IDENTIFIER: u8 = 8;
const SCALAR: u8 = 9;
const PARAM: u8 = 10;
const BACKTICKS: u8 = 11;
const HERE_DELIM: u8 = 12;
const HERE: u8 = 13;

/// Where in a command the letter is, in the original's order.
mod cmd {
    pub const BODY: u8 = 0;
    pub const START: u8 = 1;
    pub const WORD: u8 = 2;
    pub const TEST: u8 = 3;
    pub const SINGLE: u8 = 4;
    pub const DOUBLE: u8 = 5;
    pub const ARITHMETIC: u8 = 6;
    pub const DELIMITER: u8 = 7;
}
use cmd::ARITHMETIC;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
enum Kind {
    #[default]
    Literal,
    CString,
    String,
    LString,
    HereDoc,
    Backtick,
    Parameter,
    Command,
    Arithmetic,
}
const KINDS: [Kind; 9] = [
    Kind::Literal, Kind::CString, Kind::String, Kind::LString, Kind::HereDoc, Kind::Backtick, Kind::Parameter, Kind::Command, Kind::Arithmetic,
];

/// One open quote or bracket.
#[derive(Clone, Copy, Default)]
struct Quote {
    count: u32,
    /// 0 for a here document, which no letter closes.
    up: u8,
    kind: Kind,
    outer: u8,
    cmd: u8,
}

fn opposite(c: u8) -> u8 {
    match c {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b'<' => b'>',
        _ => c,
    }
}

#[derive(Default)]
struct Lines {
    open: Vec<Quote>,
    /// The style around a variable or a quoted string.
    around: u8,
    on: bool,
    backticks: u32,
    cmd: u8,
    // The here document that waits for its first line, or is open.
    here: u8,
    here_quote: u8,
    here_escaped: bool,
    here_indent: bool,
    slashes: u32,
    delimiter: Vec<u8>,
}

impl Lines {
    fn read(n: u32) -> Self {
        let b = held(n);
        let mut s = Lines { cmd: cmd::START, ..Default::default() };
        if b.len() < 10 {
            return s;
        }
        s.around = b[0];
        s.on = b[1] != 0;
        s.backticks = b[2] as u32;
        s.cmd = b[3];
        s.here = b[4];
        s.here_quote = b[5];
        s.here_escaped = b[6] != 0;
        s.here_indent = b[7] != 0;
        let quotes = b[8] as usize;
        for q in b[9..9 + quotes * 8].as_chunks::<8>().0 {
            s.open.push(Quote { count: u32::from_le_bytes([q[0], q[1], q[2], q[3]]), up: q[4], kind: KINDS[q[5] as usize % 9], outer: q[6], cmd: q[7] });
        }
        s.delimiter = b[9 + quotes * 8..b.len() - 1].to_vec();
        s
    }
    fn write(&self) -> u32 {
        let here = self.here != 0 && self.open.iter().any(|q| q.kind == Kind::HereDoc);
        if self.open.is_empty() && !self.on && self.cmd == cmd::START && self.around == 0 && !here {
            return 0;
        }
        let mut b = vec![self.around, self.on as u8, self.backticks as u8, self.cmd];
        b.extend(if here { [self.here, self.here_quote, self.here_escaped as u8, self.here_indent as u8] } else { [0; 4] });
        b.push(self.open.len() as u8);
        for q in &self.open {
            b.extend(q.count.to_le_bytes());
            b.extend([q.up, q.kind as u8, q.outer, q.cmd]);
        }
        if here {
            b.extend(&self.delimiter);
        }
        b.push(0);
        hold(&b)
    }
    fn top(&self) -> Quote {
        self.open.last().copied().unwrap_or_default()
    }
    fn push(&mut self, up: u8, kind: Kind, outer: u8, cmd: u8) {
        if self.open.len() > 7 {
            return;
        }
        self.open.push(Quote { count: 1, up, kind, outer, cmd });
        if kind == Kind::Backtick {
            self.backticks += 1;
        }
    }
    fn pop(&mut self) {
        if self.open.len() <= 1 {
            self.open.clear();
            self.around = DEFAULT;
            self.backticks = 0;
            return;
        }
        if self.open.pop().is_some_and(|q| q.kind == Kind::Backtick) {
            self.backticks = self.backticks.saturating_sub(1);
        }
    }
    /// The closing letter; true when it closed the quote.
    fn count_down(&mut self, c: &mut Cx) -> bool {
        let Some(q) = self.open.last_mut() else { return false };
        let down = opposite(q.up);
        q.count = q.count.saturating_sub(1);
        while q.count > 0 && c.next() == down {
            q.count -= 1;
            c.fwd(1);
        }
        if q.count == 0 {
            let q = *q;
            self.cmd = q.cmd;
            self.pop();
            c.fwd_set(q.outer);
            return true;
        }
        false
    }
    /// `$` and what follows it; `inside` when it is coloured here.
    fn expand(&mut self, c: &mut Cx, mut inside: bool) {
        let (now, st) = (self.cmd, c.st);
        let mut kind = Kind::Literal;
        self.around = st;
        c.set(SCALAR);
        c.fwd(1);
        match c.ch() {
            b'{' => (kind, c.st) = (Kind::Parameter, PARAM),
            b'\'' => (kind, c.st) = (Kind::CString, STRING),
            b'"' => (kind, c.st) = (Kind::LString, STRING),
            b'[' | b'(' => {
                if c.ch() == b'[' || c.next() == b'(' {
                    self.cmd = ARITHMETIC;
                    (kind, c.st) = (Kind::Arithmetic, OPERATOR);
                } else {
                    (kind, c.st) = (Kind::Command, BACKTICKS);
                }
            }
            b if !(alnum(b) || b"_*@#?-$!".contains(&b)) => inside = false,
            _ => {}
        }
        if !inside {
            c.st = st;
        }
        if kind != Kind::Literal {
            self.push(c.ch(), kind, st, now);
            c.fwd(1);
        }
    }
    fn escape(&mut self, c: &mut Cx) {
        let mut count = 1u32;
        while c.next() == b'\\' {
            count += 1;
            c.fwd(1);
        }
        let mut escaped = count & 1 != 0;
        if escaped && c.next() == b'\n' {
            self.on = true;
            if c.st == IDENTIFIER {
                c.set(OPERATOR);
            }
            return;
        }
        if self.backticks > 0 && self.backticks < 30 {
            match c.next() {
                b'$' => escaped = count >> self.backticks & 1 != 0,
                b'"' | b'\'' => escaped = (count - 1) >> self.backticks & 1 == 0,
                b'`' if escaped => {
                    let mut mask = 1u32 << (self.backticks + 1);
                    count += 1;
                    escaped = count & (mask - 1) == 0;
                    if !escaped {
                        let rest = count.wrapping_sub(mask >> 1) as i32;
                        if rest >= 0 && rest as u32 & (mask - 1) == 0 {
                            escaped = true;
                            self.backticks += 1;
                        } else if self.backticks > 1 {
                            mask >>= 1;
                            let rest = count.wrapping_sub(mask >> 1) as i32;
                            if rest >= 0 && rest as u32 & (mask - 1) == 0 {
                                escaped = true;
                                self.backticks -= 1;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if escaped {
            c.fwd(1);
        }
    }
}

fn is_word(c: u8) -> bool {
    alnum(c) || b"._+-".contains(&c)
}
fn starts_word(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}
fn is_meta(c: u8) -> bool {
    b"|&;()<> \t\r\n\0".contains(&c)
}
fn is_operator(c: u8) -> bool {
    b"^&%()-+=|{}[]:;>,*/<?!.~@".contains(&c)
}
fn delimits(w: &[u8]) -> bool {
    matches!(w, b"|" | b"||" | b"|&" | b"&" | b"&&" | b";" | b";;" | b"(" | b")" | b"{" | b"}")
}
fn test_operator(w: &[u8]) -> bool {
    w.len() == 2 && b"rwxoRWXOezsfdlpSbctugkTBMACahGLNn".contains(&w[1]) || matches!(&w[1..], b"eq" | b"ge" | b"gt" | b"le" | b"lt" | b"ne" | b"ef" | b"nt" | b"ot")
}

/// The pattern of a zsh glob in brackets: `(#...)`.
fn glob(c: &Cx) -> usize {
    let (mut depth, mut hash) = (0, 0);
    for n in 1.. {
        let b = c.at(n);
        match b {
            0 => return 0,
            b if space(b) => return 0,
            b'\'' | b'"' if hash != 2 => return 0,
            b'#' if hash == 0 => hash = if n == 1 { 2 } else { 1 },
            b'(' => depth += 1,
            b')' if depth == 0 => return if hash != 0 { n as usize } else { 0 },
            b')' => depth -= 1,
            _ => {}
        }
    }
    0
}

const NO_BASE: u32 = 65;
const DECIMAL: u32 = 66;
const HEX: u32 = 67;

fn value(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'a'..=b'z' => (c - b'a') as u32 + 10,
        b'A'..=b'Z' => (c - b'A') as u32 + 36,
        b'@' => 62,
        b'_' => 63,
        _ => NO_BASE,
    }
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut s = Lines::read(from.hash);
    let mut base = DECIMAL;
    if !matches!(c.st, CHARACTER | STRING | BACKTICKS | HERE | PARAM) && !s.on && !matches!(s.cmd, cmd::DOUBLE | ARITHMETIC) {
        s.cmd = cmd::START;
    }
    s.on = false;
    'letters: while c.more() {
        let mut new = if (cmd::WORD..=ARITHMETIC).contains(&s.cmd) { s.cmd } else { cmd::BODY };
        let before = c.st;
        let ch = c.ch();
        match c.st {
            OPERATOR => {
                c.set(DEFAULT);
                if s.cmd == cmd::DELIMITER {
                    new = cmd::START;
                } else if c.prev() == b'\\' {
                    new = s.cmd;
                }
            }
            WORD if !is_word(ch) || c.is("+=") || c.is("..") => {
                let w = c.word();
                let ends = space(ch) || is_meta(ch) || delimits(&[ch]);
                let start = s.cmd == cmd::START && ends;
                if s.cmd == cmd::WORD {
                    if w == b"in" && ends {
                        new = cmd::BODY;
                    } else if w == b"do" && ends {
                        new = cmd::START;
                    } else {
                        c.st = IDENTIFIER;
                    }
                } else {
                    let stays = match w {
                        b"test" => {
                            if start {
                                new = cmd::TEST;
                            }
                            start
                        }
                        b"if" | b"elif" | b"fi" | b"while" | b"until" | b"else" | b"then" | b"do" | b"done" | b"esac" | b"eval" => {
                            if start {
                                new = cmd::START;
                            }
                            start
                        }
                        b"for" | b"case" | b"select" => {
                            if start {
                                new = cmd::WORD;
                            }
                            start
                        }
                        _ if w.first() == Some(&b'-') => matches!(s.cmd, cmd::TEST | cmd::SINGLE | cmd::DOUBLE) && ends && test_operator(w),
                        _ => start && lx.words.has(1, w),
                    };
                    if !stays {
                        c.st = IDENTIFIER;
                    }
                }
                c.set(DEFAULT);
            }
            IDENTIFIER if !is_word(ch) || (s.cmd == ARITHMETIC && !starts_word(ch)) => c.set(DEFAULT),
            NUMBER => 'number: {
                let mut d = value(ch);
                match base {
                    DECIMAL => {
                        if ch == b'#' {
                            let w = c.word();
                            let n = w.iter().fold(0u32, |n, b| n.saturating_mul(10).saturating_add(b.wrapping_sub(b'0') as u32));
                            base = if n > 64 || w.len() > 2 { NO_BASE } else { n };
                            if base != NO_BASE {
                                break 'number;
                            }
                        } else if digit(ch) {
                            break 'number;
                        }
                    }
                    HEX if ch.is_ascii_hexdigit() => break 'number,
                    HEX => {}
                    NO_BASE if d <= 9 => break 'number,
                    NO_BASE => {}
                    _ if d != NO_BASE => {
                        if base <= 36 && d >= 36 {
                            d -= 26;
                        }
                        if d < base {
                            break 'number;
                        }
                        if d <= 9 {
                            base = NO_BASE;
                            break 'number;
                        }
                    }
                    _ => {}
                }
                if base == NO_BASE {
                    c.st = ERROR;
                } else if d < 62 || d == 63 || (s.cmd != ARITHMETIC && (ch == b'-' || (ch == b'.' && c.next() != b'.'))) {
                    c.st = IDENTIFIER;
                    break 'number;
                }
                c.set(DEFAULT);
            }
            COMMENT if c.at_end() => c.set(DEFAULT),
            HERE_DELIM => {
                if s.here == 0 {
                    let next = c.next();
                    s.here_quote = 0;
                    s.here_escaped = false;
                    s.slashes = 0;
                    s.delimiter.clear();
                    if next == b'\'' || next == b'"' {
                        c.fwd(1);
                        s.here_quote = next;
                        s.here = 1;
                    } else if next.is_ascii_alphabetic() || b"_\\-+!%*,./:?@[]^`{}~".contains(&next) || (next == b'=' && s.cmd != ARITHMETIC) {
                        s.here = 1;
                    } else if next == b'<' {
                        c.fwd(1);
                        c.fwd_set(DEFAULT);
                    } else if space(next) {
                    } else if digit(next) || next == b'$' || next == b'=' {
                        c.st = OPERATOR;
                        c.fwd_set(DEFAULT);
                    } else {
                        s.here = 1;
                    }
                } else if s.here == 1 {
                    let quoted = s.here_quote != 0;
                    let even = s.slashes & 1 == 0;
                    if quoted && ch == s.here_quote && even {
                        c.fwd_set(DEFAULT);
                    } else if ch == b'\\' && s.here_quote != b'\'' {
                        s.here_escaped = true;
                        s.slashes += 1;
                        if s.slashes & 1 == 0 || (quoted && !matches!(c.next(), b'"' | b'\\')) {
                            s.delimiter.push(ch);
                        }
                    } else if (quoted && !c.at_end()) || alnum(ch) || b"_-+!%*,./:=?@[]^`{}~".contains(&ch) || (ch.is_ascii_graphic() && !even) {
                        s.slashes = 0;
                        s.delimiter.push(ch);
                    } else if !(quoted && c.at_end()) {
                        c.set(DEFAULT);
                    }
                    if s.delimiter.len() >= 255 {
                        c.set(ERROR);
                        s.here = 0;
                    }
                }
            }
            SCALAR if !(alnum(ch) || ch == b'_') => {
                if c.i == c.seg + 1 {
                    c.fwd(1);
                }
                c.set(s.around);
                continue 'letters;
            }
            HERE | STRING | PARAM | BACKTICKS => 'quoted: {
                if c.st == HERE {
                    if c.at_start() && s.top().kind == Kind::HereDoc {
                        if s.here_indent {
                            while c.ch() == b'\t' {
                                c.fwd(1);
                            }
                        }
                        let line = c.line.strip_suffix(b"\r").unwrap_or(c.line);
                        if line.get(c.i..) == Some(&s.delimiter[..]) {
                            if !s.delimiter.is_empty() {
                                c.set(HERE_DELIM);
                                c.i = c.len();
                            }
                            s.pop();
                            c.set(DEFAULT);
                            s.here = 0;
                            break 'quoted;
                        }
                    }
                    if s.here_quote != 0 || s.here_escaped {
                        break 'quoted;
                    }
                }
                let ch = c.ch();
                let q = s.top();
                if ch == b'\\' {
                    if q.kind != Kind::Literal {
                        s.escape(c);
                    }
                } else if q.up != 0 && ch == opposite(q.up) {
                    if s.count_down(c) {
                        continue 'letters;
                    }
                } else if q.up != 0 && ch == q.up {
                    if q.kind != Kind::Parameter {
                        if let Some(q) = s.open.last_mut() {
                            q.count += 1;
                        }
                    }
                } else if matches!(q.kind, Kind::String | Kind::HereDoc | Kind::LString) {
                    if ch == b'`' {
                        s.push(ch, Kind::Backtick, c.st, s.cmd);
                    } else if ch == b'$' && !matches!(c.next(), b'"' | b'\'') {
                        s.expand(c, false);
                        continue 'letters;
                    }
                } else if matches!(q.kind, Kind::Command | Kind::Parameter | Kind::Backtick) {
                    match ch {
                        b'\'' => s.push(ch, Kind::Literal, c.st, s.cmd),
                        b'"' => s.push(ch, Kind::String, c.st, s.cmd),
                        b'`' => s.push(ch, Kind::Backtick, c.st, s.cmd),
                        b'$' => {
                            s.expand(c, false);
                            continue 'letters;
                        }
                        _ => {}
                    }
                }
            }
            CHARACTER if ch == b'\'' => {
                c.fwd_set(s.around);
                continue 'letters;
            }
            _ => {}
        }

        // The line of `<<` is over: from the next one on the document goes.
        if s.here == 1 && c.at_end() {
            s.here = 2;
            let broken = if s.here_quote != 0 { c.st == HERE_DELIM } else { s.delimiter.is_empty() };
            if broken {
                c.st = ERROR;
                c.set(DEFAULT);
                s.here = 0;
            } else {
                c.set(HERE);
                s.push(0, Kind::HereDoc, DEFAULT, s.cmd);
            }
        }
        if before != DEFAULT && c.st == DEFAULT {
            s.cmd = new;
        }
        if c.st == DEFAULT && c.more() {
            let (ch, next, prev) = (c.ch(), c.next(), if c.i == 0 { b'\n' } else { c.prev() });
            if ch == b'\\' {
                c.set(IDENTIFIER);
                s.escape(c);
            } else if digit(ch) {
                c.set(NUMBER);
                base = DECIMAL;
                if ch == b'0' && matches!(next, b'x' | b'X') {
                    base = HEX;
                    c.fwd(1);
                }
            } else if starts_word(ch) {
                c.set(if s.cmd == ARITHMETIC { IDENTIFIER } else { WORD });
            } else if ch == b'#' {
                c.set(if before != WORD && before != IDENTIFIER && is_meta(prev) { COMMENT } else { WORD });
                if s.cmd == ARITHMETIC {
                    if prev == b'[' {
                        c.set(WORD);
                        if next == b'#' {
                            c.fwd(1);
                        }
                    } else if c.is("##^") && c.at(3).is_ascii_uppercase() {
                        c.set(IDENTIFIER);
                        c.fwd(3);
                    } else if next == b'#' && !space(c.at(2)) {
                        c.set(IDENTIFIER);
                        c.fwd(2);
                    } else if starts_word(next) {
                        c.set(IDENTIFIER);
                    }
                }
            } else if ch == b'"' {
                c.set(STRING);
                s.push(ch, Kind::String, DEFAULT, s.cmd);
            } else if ch == b'\'' {
                s.around = DEFAULT;
                c.set(CHARACTER);
            } else if ch == b'`' {
                c.set(BACKTICKS);
                s.push(ch, Kind::Backtick, DEFAULT, s.cmd);
            } else if ch == b'$' {
                s.expand(c, true);
                continue 'letters;
            } else if s.cmd != ARITHMETIC && c.is("<<") {
                c.set(HERE_DELIM);
                s.here = 0;
                s.here_indent = c.at(2) == b'-';
                if s.here_indent {
                    c.fwd(1);
                }
            } else if ch == b'-' && s.cmd != ARITHMETIC && prev != b'~' && !digit(next) {
                c.set(if is_meta(prev) || space(prev) { WORD } else { IDENTIFIER });
            } else if is_operator(ch) {
                c.set(OPERATOR);
                let q = s.top();
                if q.kind == Kind::Arithmetic {
                    if ch == opposite(q.up) {
                        if s.count_down(c) {
                            continue 'letters;
                        }
                    } else if ch == q.up {
                        if let Some(q) = s.open.last_mut() {
                            q.count += 1;
                        }
                    }
                }
                if s.cmd != ARITHMETIC && ch == b'(' && next != b'(' {
                    let n = glob(c);
                    if n > 1 {
                        c.set(IDENTIFIER);
                        c.fwd(n + 1);
                        continue 'letters;
                    }
                }
                if s.cmd == cmd::START || s.cmd == cmd::BODY {
                    if c.is("((") {
                        s.cmd = ARITHMETIC;
                        c.fwd(1);
                    } else if c.is("[[") && space(c.at(2)) {
                        s.cmd = cmd::DOUBLE;
                        c.fwd(1);
                    } else if ch == b'[' && space(next) {
                        s.cmd = cmd::SINGLE;
                    }
                }
                if s.cmd == cmd::WORD && c.is("((") {
                    s.cmd = ARITHMETIC;
                    c.fwd(2);
                    continue 'letters;
                }
                let ch = c.ch();
                if s.cmd < cmd::DOUBLE {
                    let two = is_operator(c.next()) && delimits(&[ch, c.next()]);
                    if two {
                        c.fwd(1);
                    }
                    if two || delimits(&[ch]) {
                        s.cmd = cmd::DELIMITER;
                        c.fwd(1);
                        continue 'letters;
                    }
                }
                if s.cmd == ARITHMETIC && c.is("))") {
                    s.cmd = cmd::BODY;
                    c.fwd(1);
                } else if ch == b']' && space(c.prev()) {
                    if s.cmd == cmd::SINGLE {
                        s.cmd = cmd::BODY;
                    } else if s.cmd == cmd::DOUBLE && c.next() == b']' {
                        s.cmd = cmd::BODY;
                        c.fwd(1);
                    }
                }
            }
        }
        c.fwd(1);
    }
    c.set(c.st);
    State { mode: c.st, hash: s.write(), ..Default::default() }
}
