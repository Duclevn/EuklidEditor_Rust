//! LexRuby.cxx. Whether `/`, `%`, `<<` or `if` starts something hangs on what stands before it in the line, and, after a
//! backslash, on the line above: `tail` keeps its last word.

use super::back::Back;
use super::{Cx, alnum, blank, digit, held, hold, operator, space, utf8_len};
use crate::{Lexer, State};

const DEFAULT: u8 = 0;
const ERROR: u8 = 1;
const COMMENT: u8 = 2;
const POD: u8 = 3;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const CHARACTER: u8 = 7;
const CLASSNAME: u8 = 8;
const DEFNAME: u8 = 9;
const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const REGEX: u8 = 12;
const GLOBAL: u8 = 13;
const SYMBOL: u8 = 14;
const MODULE_NAME: u8 = 15;
const INSTANCE_VAR: u8 = 16;
const CLASS_VAR: u8 = 17;
const BACKTICKS: u8 = 18;
const DATASECTION: u8 = 19;
const HERE_DELIM: u8 = 20;
const HERE_Q: u8 = 21;
const HERE_QQ: u8 = 22;
const HERE_QX: u8 = 23;
const STRING_Q: u8 = 24;
const STRING_QQ: u8 = 25;
const STRING_QX: u8 = 26;
const STRING_QR: u8 = 27;
const STRING_QW: u8 = 28;
const WORD_DEMOTED: u8 = 29;
const STRING_W: u8 = 41;
const STRING_I: u8 = 42;
const STRING_QI: u8 = 43;
const STRING_QS: u8 = 44;
/// A name after which a pattern may start.
const PREFERS: u8 = 45;

fn eol(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}
fn wide(c: u8) -> bool {
    c >= 0x80
}
fn word(c: u8) -> bool {
    wide(c) || alnum(c) || c == b'_'
}
fn plain_word(c: u8) -> bool {
    alnum(c) || c == b'_'
}
fn starts(c: u8) -> bool {
    word(c) && !digit(c)
}
fn special(c: u8) -> bool {
    b"~*$?!@/\\;,.=:<>\"&`'+".contains(&c)
}
fn opposite(c: u8) -> u8 {
    match c {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b'<' => b'>',
        c => c,
    }
}
fn literal(st: u8) -> bool {
    matches!(st, STRING_Q | STRING_QQ | STRING_W | STRING_QW | STRING_I | STRING_QI | STRING_QS | STRING_QX)
}
fn takes_code(st: u8) -> bool {
    !matches!(st, STRING_Q | STRING_W | STRING_I | STRING_QS | CHARACTER)
}

#[derive(Clone, Copy, Default)]
struct Quote {
    count: i32,
    up: u8,
    down: u8,
}
impl Quote {
    fn open(&mut self, c: u8) {
        self.count += 1;
        self.up = c;
        self.down = opposite(c);
    }
    fn of(c: u8) -> Self {
        let mut q = Quote::default();
        q.open(c);
        q
    }
}

#[derive(Clone, Copy, Default)]
struct Outer {
    st: u8,
    braces: i32,
    quote: Quote,
}

#[derive(Default)]
struct Now {
    prefer: bool,
    after_def: bool,
    real: bool,
    quote: Quote,
    here: u8,
    here_quote: u8,
    quoted: bool,
    indented: bool,
    delimiter: Vec<u8>,
    braces: i32,
    outer: Vec<Outer>,
    /// The keyword before.
    word: Vec<u8>,
    tail: Vec<u8>,
}

/// The parts of `Now` in a row, each with its length.
fn write(st: u8, n: &Now) -> State {
    let mut v = vec![
        n.prefer as u8 | (n.after_def as u8) << 1 | (n.real as u8) << 2 | (n.quoted as u8) << 3 | (n.indented as u8) << 4,
        n.here,
        n.here_quote,
    ];
    let quote = |v: &mut Vec<u8>, q: Quote| {
        v.extend_from_slice(&(q.count as u32).to_le_bytes());
        v.extend_from_slice(&[q.up, q.down]);
    };
    quote(&mut v, n.quote);
    v.extend_from_slice(&n.braces.to_le_bytes());
    v.push(n.outer.len() as u8);
    for o in &n.outer {
        v.push(o.st);
        v.extend_from_slice(&o.braces.to_le_bytes());
        quote(&mut v, o.quote);
    }
    for part in [&n.delimiter, &n.word, &n.tail] {
        v.push(part.len() as u8);
        v.extend_from_slice(part);
    }
    // The start of a document needs no entry.
    let fresh = Now { prefer: true, ..Default::default() };
    if v[..3] == [1, 0, 0] && n.quote.count == 0 && n.braces == fresh.braces && v[13..] == [0, 0, 0, 0] {
        return super::keep(st);
    }
    State { mode: st, n: hold(&v), ..Default::default() }
}
fn read(state: State) -> Now {
    let h = held(state.n);
    let mut at = 0;
    let mut take = |n: usize| {
        let s = h.get(at..at + n).unwrap_or(&[]);
        at += n;
        s
    };
    fn four(s: &[u8]) -> i32 {
        s.try_into().map_or(0, i32::from_le_bytes)
    }
    let &[flags, here, here_quote] = take(3) else { return Now { prefer: true, ..Default::default() } };
    let mut n = Now {
        prefer: flags & 1 != 0,
        after_def: flags & 2 != 0,
        real: flags & 4 != 0,
        quoted: flags & 8 != 0,
        indented: flags & 16 != 0,
        here,
        here_quote,
        ..Default::default()
    };
    let quote = |s: &[u8]| Quote { count: four(&s[..4]), up: s[4], down: s[5] };
    n.quote = quote(take(6));
    n.braces = four(take(4));
    for _ in 0..take(1)[0] {
        let o = take(11);
        n.outer.push(Outer { st: o[0], braces: four(&o[1..5]), quote: quote(&o[5..]) });
    }
    let l = take(1)[0] as usize;
    n.delimiter = take(l).to_vec();
    let l = take(1)[0] as usize;
    n.word = take(l).to_vec();
    let l = take(1)[0] as usize;
    n.tail = take(l).to_vec();
    n
}

fn after_dot(b: &Back, p: usize) -> bool {
    for p in (b.base..=p).rev() {
        match b.style(p) {
            DEFAULT if blank(b.get(p)) => {}
            OPERATOR => return b.get(p) == b'.',
            _ => return false,
        }
    }
    false
}

/// Whether the `do` at `p` belongs to a `while`, `until` or `for` of its line.
fn starts_loop(b: &Back, p: usize) -> bool {
    let words = b.sty[b.base..p].iter().map(|&s| s == WORD);
    let mut from = None;
    for (k, w) in words.chain([false]).enumerate() {
        match (w, from) {
            (true, None) => from = Some(k),
            (false, Some(f)) => {
                if matches!(&b.buf[b.base + f..b.base + k], b"while" | b"until" | b"for") {
                    return true;
                }
                from = None;
            }
            _ => {}
        }
    }
    false
}

/// `x = 1 if y`: the word at `p` closes a statement and starts no block.
fn modifies(b: &Back, w: &[u8], p: usize) -> bool {
    if w == b"do" {
        return starts_loop(b, p);
    }
    // The tail, if any, is of a line that goes on in this one.
    let mut p = p;
    let style = loop {
        if p == 0 {
            return false;
        }
        p -= 1;
        if b.style(p) != DEFAULT {
            break b.style(p);
        }
    };
    match style {
        COMMENT | POD | CLASSNAME | DEFNAME | MODULE_NAME => false,
        OPERATOR => matches!(b.get(p), b')' | b']' | b'}'),
        WORD if w == b"if" => {
            let from = b.sty[..p].iter().rposition(|&s| s != WORD).map_or(0, |k| k + 1);
            &b.buf[from..=p] != b"else"
        }
        _ => true,
    }
}

/// Colours the word that ends at `end`; what it is.
fn classify(lx: &Lexer, b: &mut Back, now: &mut Now, end: usize, ch: u8, next: u8) -> u8 {
    let start = b.seg;
    let s = b.buf[start..end].to_vec();
    let mut attr = IDENTIFIER;
    let mut style = DEFAULT;
    match &now.word[..] {
        b"class" => attr = CLASSNAME,
        b"module" => attr = MODULE_NAME,
        b"def" => {
            attr = DEFNAME;
            if ch == b'.' || (ch == b':' && next == b':') {
                style = if s == b"self" { WORD_DEMOTED } else { IDENTIFIER };
            }
        }
        _ => {
            if (start == 0 || start == b.base || !after_dot(b, start - 1)) && lx.words.has(1, &s) {
                if matches!(&s[..], b"if" | b"do" | b"while" | b"unless" | b"until" | b"for") && modifies(b, &s, start) {
                    attr = WORD_DEMOTED;
                } else {
                    attr = WORD;
                    style = WORD;
                    now.word = s.clone();
                }
            }
        }
    }
    if style == DEFAULT {
        style = attr;
        now.word.clear();
    }
    b.to(end, style);
    if attr == IDENTIFIER && matches!(&s[..], b"puts" | b"print" | b"warn" | b"eval") {
        attr = PREFERS;
    }
    attr
}

fn skip(b: &Back, from: usize, end: usize) -> usize {
    (from..end).find(|&p| !blank(b.get(p))).unwrap_or(end)
}

/// `<<NAME` where a value is wanted: a here document but after `undef`, `def` and `alias`.
fn surely_here(b: &Back, at: usize, now: &mut Now) -> bool {
    let first = skip(b, b.base, at);
    if first >= at {
        return true;
    }
    let style = b.style(first);
    if !matches!(style, WORD | WORD_DEMOTED | IDENTIFIER) {
        return true;
    }
    let end = (first..at).find(|&p| b.style(p) != style).unwrap_or(at);
    now.word = b.buf[first..end].to_vec();
    !matches!(&now.word[..], b"undef" | b"def" | b"alias")
}

/// `x <<NAME` after a value: a here document only when the line starts so and the name comes back below.
fn surely_not_here(b: &Back, at: usize, ahead: &dyn Fn(usize) -> Option<Vec<u8>>) -> bool {
    // The start of the expression.
    let mut depth = 0;
    let mut from = at;
    while from > b.base {
        if b.style(from - 1) == OPERATOR {
            match b.get(from - 1) {
                b'}' | b')' | b']' => depth += 1,
                b'{' | b'(' | b'[' if depth == 0 => break,
                b'{' | b'(' | b'[' => depth -= 1,
                b';' if depth == 0 => break,
                _ => {}
            }
        }
        from -= 1;
    }
    let mut p = skip(b, from, at);
    if p >= at {
        return true;
    }
    let mut old = b.style(p);
    if !matches!(old, IDENTIFIER | GLOBAL | SYMBOL | INSTANCE_VAR | CLASS_VAR) {
        return true;
    }
    let mut new = old;
    p += 1;
    while p <= at {
        while p <= at {
            new = b.style(p);
            if new != old {
                break;
            }
            p += 1;
        }
        if p < at && new == OPERATOR {
            match b.get(p) {
                b'.' => {}
                b':' => {
                    p += 1;
                    if b.style(p) != OPERATOR || b.get(p) != b':' {
                        return true;
                    }
                }
                _ => break,
            }
        } else {
            break;
        }
        old = IDENTIFIER;
        p += 1;
    }
    p = skip(b, p, at);
    if p < at && b.style(p) == SYMBOL {
        while p <= at && b.style(p) == SYMBOL {
            p += 1;
        }
        p = skip(b, p, at);
    }
    if p != at {
        return true;
    }
    let mut j = p + 1;
    if b.style(j) != OPERATOR || b.get(j) != b'<' || ahead(1).is_none() {
        return true;
    }
    j = skip(b, j + 1, b.end());
    let indent = matches!(b.get(j), b'-' | b'~');
    j += indent as usize;
    let quote = Some(b.get(j)).filter(|q| b"'\"`".contains(q));
    j += quote.is_some() as usize;
    if !word(b.get(j)) {
        return true;
    }
    let start = j;
    while word(b.get(j)) {
        j += 1;
    }
    let target = &b.buf[start..j];
    if let Some(q) = quote {
        if b.get(j) != q {
            return true;
        }
        j += 1;
    }
    let ch = b.get(skip(b, j, b.end()));
    if !(ch == b'#' || eol(ch) || ch == b'.' || ch == b',' || ch.is_ascii_lowercase()) {
        return true;
    }
    for k in 1..=50 {
        let Some(l) = ahead(k) else { break };
        let l = if indent { &l[l.iter().position(|&c| !blank(c)).unwrap_or(l.len())..] } else { &l[..] };
        if l.starts_with(target) {
            return false;
        }
    }
    true
}

/// Colours `#@x` and `#$x`; the last letter of it.
fn variable(b: &mut Back) {
    let i = b.i;
    b.complete();
    b.to(i + 1, OPERATOR);
    let mut style = GLOBAL;
    let mut p = i + 2;
    let mut len = 0;
    let next2 = b.get(i + 2);
    if b.get(i + 1) == b'$' {
        if next2 == b'-' {
            p += 1;
            len = 2;
        } else if special(next2) {
            p += 1;
            len = 1;
        }
    } else {
        style = INSTANCE_VAR;
        if next2 == b'@' {
            style = CLASS_VAR;
            p += 1;
        }
    }
    loop {
        len -= 1;
        if len == 0 || !word(b.get(p)) {
            break;
        }
        p += 1;
    }
    b.to(p, style);
    b.i = p - 1;
}

/// How many letters an escape after `?` has.
fn escape(b: &Back, p: usize) -> usize {
    let c = b.get(p);
    if wide(c) {
        return utf8_len(c);
    }
    let (mut n, mut p) = (1, p);
    let (max, base) = match c {
        b'u' if b.get(p + 1) == b'{' => {
            n += 1;
            p += 1;
            (9, 16)
        }
        b'u' => (5, 16),
        b'0'..=b'7' => (3, 8),
        b'x' => (3, 16),
        _ => return 1,
    };
    loop {
        p += 1;
        let c = b.get(p);
        if !(c as char).is_digit(base) {
            if c == b'}' && max == 9 {
                n += 1;
            }
            break;
        }
        n += 1;
        if n >= max {
            break;
        }
    }
    n
}

/// Starts the code of a `#{ }`; false when there are too many inside each other.
fn enter(b: &mut Back, now: &mut Now) -> bool {
    if now.outer.len() >= 5 {
        return false;
    }
    let i = b.i;
    b.to(i, b.st);
    b.to(i + 2, OPERATOR);
    now.outer.push(Outer { st: b.st, braces: now.braces, quote: now.quote });
    now.braces = 0;
    b.st = DEFAULT;
    now.prefer = true;
    b.i = i + 1;
    true
}

pub(crate) fn line(lx: &Lexer, state: State, cx: &mut Cx) -> State {
    if state.mode == DATASECTION || state.mode == ERROR {
        cx.rest(state.mode);
        return super::keep(state.mode);
    }
    let mut now = read(state);
    let tail = std::mem::take(&mut now.tail);
    let mut b = Back::new(&tail, cx.line, state.mode);
    let mut prev = b'\n';
    while b.more() {
        let (mut c, next, next2) = (b.ch(), b.next(), b.at(2));
        let i = b.i;
        // The letter is looked at once more in plain code.
        let mut again = false;
        if now.here == 1 && eol(c) {
            now.here = 2;
            if b.st == WORD {
                classify(lx, &mut b, &mut now, i, c, next);
            } else {
                b.to(i, b.st);
            }
            b.st = match now.here_quote {
                b'\'' if now.quoted => HERE_Q,
                b'`' if now.quoted => HERE_QX,
                _ => HERE_QQ,
            };
        }
        match b.st {
            DEFAULT => {
                if digit(c) {
                    b.set(NUMBER);
                    now.real = true;
                } else if starts(c) {
                    b.set(WORD);
                } else if c == b'#' {
                    b.set(COMMENT);
                } else if c == b'=' {
                    if b.at_start() && prev == b'\n' && b.is("=begin") && !word(b.at(6)) {
                        b.set(POD);
                    } else {
                        b.to(i, DEFAULT);
                        b.to(i + 1, OPERATOR);
                        now.prefer = true;
                    }
                } else if let b'"' | b'\'' | b'`' = c {
                    b.set(match c {
                        b'"' => STRING,
                        b'\'' => CHARACTER,
                        _ => BACKTICKS,
                    });
                    now.quote = Quote::of(c);
                } else if c == b'@' {
                    b.to(i, DEFAULT);
                    if next == b'@' {
                        b.st = CLASS_VAR;
                        b.i += 1;
                    } else {
                        b.st = INSTANCE_VAR;
                    }
                } else if c == b'$' {
                    b.set(GLOBAL);
                } else if c == b'/' && now.prefer {
                    b.set(REGEX);
                    now.quote = Quote::of(c);
                } else if c == b'<' && next == b'<' && next2 != b'=' {
                    if now.after_def {
                        now.after_def = false;
                        now.word.clear();
                    }
                    b.to(i, DEFAULT);
                    b.i += 1;
                    b.to(i + 2, OPERATOR);
                    let named = b"\"'`-~".contains(&next2) || starts(next2);
                    if named && if now.prefer { surely_here(&b, i, &mut now) } else { !surely_not_here(&b, i, cx.ahead) } {
                        b.st = HERE_DELIM;
                        now.here = 0;
                    }
                    now.prefer = b.st != HERE_DELIM;
                } else if c == b':' {
                    now.after_def = false;
                    b.to(i, DEFAULT);
                    if next == b':' {
                        b.to(i + 2, OPERATOR);
                        b.i += 1;
                        now.prefer = false;
                    } else if word(next) {
                        b.st = SYMBOL;
                    } else if matches!(next, b'@' | b'$') && word(next2) {
                        b.i += 1;
                        b.st = SYMBOL;
                    } else if ((next == b'@' && next2 == b'@') || (next == b'$' && next2 == b'-')) && word(b.at(3)) {
                        if next == b'$' {
                            b.to(i + 4, SYMBOL);
                        } else {
                            b.st = SYMBOL;
                        }
                        b.i += 3;
                    } else if next == b'$' && special(next2) {
                        b.to(i + 3, SYMBOL);
                        b.i += 2;
                    } else if b"[*!~+-/%=<>&^|".contains(&next) {
                        let n = match next {
                            b'[' if next2 != b']' => 0,
                            b'[' => 2 + (b.at(3) == b'=') as usize,
                            b'*' => 1 + (next2 == b'*') as usize,
                            b'!' => 1 + matches!(next2, b'=' | b'~') as usize,
                            b'<' if next2 == b'<' => 2,
                            b'<' if next2 == b'=' => 2 + (b.at(3) == b'>') as usize,
                            _ => 1,
                        };
                        if n > 0 {
                            b.to(i + n + 1, SYMBOL);
                            b.i += n;
                        }
                    } else if !now.prefer && !space(next) {
                        b.to(i + 1, SYMBOL);
                    } else {
                        b.to(i + 1, OPERATOR);
                        now.prefer = true;
                    }
                } else if c == b'%' && !now.after_def {
                    b.to(i, DEFAULT);
                    let kind = match next {
                        b'q' => STRING_Q,
                        b'Q' => STRING_QQ,
                        b'r' => STRING_QR,
                        b'w' => STRING_W,
                        b'W' => STRING_QW,
                        b'x' => STRING_QX,
                        b'i' => STRING_I,
                        b'I' => STRING_QI,
                        b's' => STRING_QS,
                        _ => DEFAULT,
                    };
                    if kind != DEFAULT && !word(next2) {
                        b.st = kind;
                        now.quote = Quote::of(next2);
                        b.i += 2;
                    } else if (now.prefer || !(space(next) || next == b'=')) && !word(next) {
                        b.st = STRING_QQ;
                        now.quote = Quote::of(next);
                        b.i += 1;
                    } else {
                        b.to(i + 1, OPERATOR);
                        now.prefer = true;
                    }
                } else if c == b'?' {
                    now.after_def = false;
                    b.to(i, DEFAULT);
                    if wide(next) {
                        now.prefer = false;
                        let n = utf8_len(next);
                        if word(b.get(i + 1 + n)) {
                            b.to(i + 1, OPERATOR);
                            b.st = WORD;
                        } else {
                            b.to(i + 1 + n, NUMBER);
                        }
                        b.i += n;
                    } else if !(if plain_word(next) { !word(next2) } else { !space(next) }) {
                        b.to(i + 1, OPERATOR);
                        now.prefer = next <= b' ';
                    } else {
                        b.st = NUMBER;
                        now.real = false;
                    }
                } else if operator(c) {
                    b.to(i, DEFAULT);
                    if now.after_def && c != b'.' {
                        now.after_def = false;
                        now.word.clear();
                        if next == b'@' && b"+-!".contains(&c) {
                            c = next;
                            b.i += 1;
                        }
                    }
                    b.to(b.i + 1, OPERATOR);
                    if c == b'{' {
                        now.braces += 1;
                        now.prefer = true;
                    } else if c == b'}' && {
                        now.braces -= 1;
                        now.braces < 0
                    } && !now.outer.is_empty()
                    {
                        let o = now.outer.pop().unwrap();
                        b.st = o.st;
                        now.braces = o.braces;
                        now.quote = o.quote;
                    } else {
                        now.prefer = !b")}].".contains(&c);
                    }
                } else if eol(c) {
                    now.after_def = false;
                    if prev != b'\\' {
                        now.prefer = true;
                    }
                }
                if now.after_def && b.st != DEFAULT {
                    now.after_def = false;
                }
            }
            WORD => {
                if c == b'.' || !word(c) {
                    if c == b'='
                        && word(prev)
                        && (next == b'(' || space(next))
                        && (now.word == b"def" || (b.seg > b.base && after_dot(&b, b.seg)))
                    {
                    } else if c == b':' && word(prev) && space(next) {
                        b.to(i + 1, SYMBOL);
                        b.st = DEFAULT;
                        now.prefer = true;
                    } else if matches!(c, b'?' | b'!') && word(prev) && !word(next) {
                    } else if eol(c) && b.buf[..i].ends_with(b"__END__") {
                        b.to(i + 1, DATASECTION);
                        b.st = DATASECTION;
                        now.prefer = false;
                    } else {
                        let what = classify(lx, &mut b, &mut now, i, c, next);
                        match what {
                            WORD => {
                                now.after_def = now.word == b"def";
                                now.prefer = matches!(
                                    &now.word[..],
                                    b"and"
                                        | b"begin"
                                        | b"break"
                                        | b"case"
                                        | b"do"
                                        | b"else"
                                        | b"elsif"
                                        | b"if"
                                        | b"next"
                                        | b"return"
                                        | b"when"
                                        | b"unless"
                                        | b"until"
                                        | b"not"
                                        | b"or"
                                );
                            }
                            WORD_DEMOTED | DEFNAME | PREFERS => now.prefer = true,
                            IDENTIFIER => now.prefer = eol(c),
                            _ => now.prefer = false,
                        }
                        if c == b'.' {
                            now.after_def = what == DEFNAME;
                        }
                        again = true;
                    }
                }
            }
            NUMBER => {
                if !now.real {
                    if c != b'\\' || eol(next) {
                        b.to(i + 1, NUMBER);
                        b.st = DEFAULT;
                        now.prefer = false;
                    } else if matches!(next, b'C' | b'M') && next2 == b'-' {
                        b.i += 2;
                    } else if next == b'c' {
                        b.i += 1;
                    } else {
                        let n = escape(&b, i + 1);
                        b.i += n;
                        b.to(b.i + 1, NUMBER);
                        b.st = DEFAULT;
                        now.prefer = false;
                    }
                } else if !(word(c) || (c == b'.' && digit(next))) {
                    b.to(i, NUMBER);
                    again = true;
                    if !(c == b'.' && next == b'.') {
                        now.prefer = false;
                    }
                }
            }
            COMMENT => {
                if eol(c) {
                    b.set(DEFAULT);
                }
            }
            HERE_DELIM => {
                if now.here == 0 {
                    now.here = 1;
                    now.delimiter.clear();
                    now.indented = matches!(c, b'-' | b'~');
                    if now.indented {
                        b.i += 1;
                        c = b.ch();
                    }
                    if eol(c) {
                        b.st = DEFAULT;
                        now.prefer = false;
                    } else {
                        now.here_quote = c;
                        now.quoted = b"'\"`".contains(&c);
                        if !now.quoted {
                            now.delimiter.push(c);
                        }
                    }
                } else if now.here == 1 {
                    if eol(c) {
                        b.to(i, HERE_DELIM);
                        again = true;
                        now.prefer = false;
                    } else if now.quoted {
                        if c == now.here_quote {
                            b.to(i + 1, HERE_DELIM);
                            b.st = DEFAULT;
                            now.prefer = false;
                        } else {
                            if c == b'\\' && !eol(next) {
                                b.i += 1;
                            }
                            now.delimiter.push(b.ch());
                        }
                    } else if word(c) {
                        now.delimiter.push(c);
                    } else {
                        b.to(i, HERE_DELIM);
                        again = true;
                        now.prefer = false;
                    }
                    if now.delimiter.len() >= 255 {
                        b.to(i, b.st);
                        b.st = ERROR;
                    }
                }
            }
            HERE_Q | HERE_QQ | HERE_QX => {
                let d = now.delimiter.len();
                if c == b'\\' && !eol(next) {
                    b.i += 1;
                } else if c == b'#' && b.st != HERE_Q && matches!(next, b'{' | b'@' | b'$') {
                    if next == b'{' {
                        enter(&mut b, &mut now);
                    } else {
                        variable(&mut b);
                    }
                } else if !now.indented {
                    if b.at_start() && prev == b'\n' && b.matches(i, &now.delimiter) {
                        b.to(i, b.st);
                        b.i = (i + d).saturating_sub(1).max(i);
                        if eol(b.next()) {
                            b.to(b.i + 1, HERE_DELIM);
                            b.st = DEFAULT;
                            now.here = 0;
                            now.prefer = false;
                        }
                    }
                } else if eol(next) && i + 1 >= b.base + d && b.matches(i + 1 - d, &now.delimiter) && b.buf[b.base..i + 1 - d].iter().all(|&c| blank(c)) {
                    b.to(i + 1 - d, b.st);
                    b.to(i + 1, HERE_DELIM);
                    b.st = DEFAULT;
                    now.prefer = false;
                    now.here = 0;
                }
            }
            CLASS_VAR | INSTANCE_VAR | SYMBOL => {
                if b.st == SYMBOL
                    && ((matches!(c, b'!' | b'?') && next != b'=')
                        || (c == b'=' && next != b'~' && next != b'>' && (next != b'=' || next2 == b'>')))
                {
                    b.to(i + 1, SYMBOL);
                    b.st = DEFAULT;
                    now.prefer = false;
                } else if !word(c) {
                    b.to(i, b.st);
                    again = true;
                    now.prefer = false;
                }
            }
            GLOBAL => {
                if !word(c) {
                    if prev == b'$' {
                        if c == b'-' {
                            b.i += 1;
                        }
                        b.to(b.i + 1, GLOBAL);
                        b.st = DEFAULT;
                    } else {
                        b.to(i, GLOBAL);
                        again = true;
                    }
                    now.prefer = false;
                }
            }
            POD => {
                if space(c) && i == b.base + 4 && b.matches(b.base, b"=end") {
                    b.set(DEFAULT);
                    now.prefer = false;
                }
            }
            REGEX | STRING_QR => {
                if c == b'\\' && now.quote.up != b'\\' {
                    b.i += 1;
                } else if c == now.quote.down {
                    now.quote.count -= 1;
                    if now.quote.count == 0 {
                        while plain_word(b.next()) && !digit(b.next()) {
                            b.i += 1;
                        }
                        b.to(b.i + 1, b.st);
                        b.st = DEFAULT;
                        now.prefer = false;
                    }
                } else if c == now.quote.up {
                    now.quote.count += 1;
                } else if c == b'#' {
                    if next == b'{' {
                        enter(&mut b, &mut now);
                    } else if matches!(next, b'@' | b'$') {
                        variable(&mut b);
                    } else {
                        b.to(i, b.st);
                        let mut escaped = false;
                        loop {
                            b.i += 1;
                            c = b.ch();
                            if c == b'\\' {
                                escaped = true;
                            } else if b.at_end() {
                                b.to(b.i, COMMENT);
                                break;
                            } else if escaped {
                                escaped = false;
                            } else if c == now.quote.down {
                                b.i -= 1;
                                break;
                            }
                        }
                    }
                }
            }
            st if literal(st) || matches!(st, STRING | CHARACTER | BACKTICKS) => {
                let q = &mut now.quote;
                if q.down == 0 && !space(c) {
                    q.open(c);
                } else if c == b'\\' && q.up != b'\\' {
                    b.i += 1;
                } else if c == q.down {
                    q.count -= 1;
                    if q.count == 0 {
                        b.to(i + 1, st);
                        b.st = DEFAULT;
                        now.prefer = false;
                    }
                } else if c == q.up {
                    q.count += 1;
                } else if c == b'#' && takes_code(st) {
                    if next == b'{' {
                        enter(&mut b, &mut now);
                    } else if matches!(next, b'@' | b'$') {
                        variable(&mut b);
                    }
                }
            }
            _ => {}
        }
        if b.st == ERROR || b.st == DATASECTION {
            b.to(b.buf.len(), b.st);
            break;
        }
        if again {
            prev = c;
            b.st = DEFAULT;
        } else {
            prev = b.ch();
            b.i += 1;
        }
    }
    b.to(b.buf.len(), b.st);
    b.colour(cx, cx.map);
    if b.st == DATASECTION || b.st == ERROR {
        return super::keep(b.st);
    }
    if cx.line.ends_with(b"\\") && b.st == DEFAULT {
        // The last word before the backslash; of an empty line, the one before it.
        if let Some(last) = b.sty.iter().rposition(|&s| s != DEFAULT) {
            let style = b.sty[last];
            let from = b.sty[..last].iter().rposition(|&s| s != style).map_or(0, |k| k + 1).max(last.saturating_sub(40));
            let mut t = b.buf[from..=last].to_vec();
            t.extend_from_slice(b"\\\n");
            let n = t.len();
            t.resize(n - 2 + n, style);
            t.extend_from_slice(&[DEFAULT, DEFAULT]);
            now.tail = t;
        }
    }
    if !matches!(&now.word[..], b"def" | b"class" | b"module") {
        now.word.clear();
    }
    if !(matches!(b.st, STRING | CHARACTER | BACKTICKS | REGEX | STRING_QR) || literal(b.st)) {
        now.quote = Quote::default();
    }
    if now.here == 0 {
        now.delimiter.clear();
        (now.here_quote, now.quoted, now.indented) = (0, false, false);
    }
    now.real = false;
    write(b.st, &now)
}
