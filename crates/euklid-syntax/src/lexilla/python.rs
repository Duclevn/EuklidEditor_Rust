//! From LexPython.cxx.

use super::*;

fn is_word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'.' || c == b'_'
}
fn is_start(c: u8) -> bool {
    c >= 0x80 || c.is_ascii_alphabetic() || c == b'_'
}
fn is_quote(c: u8) -> bool {
    c == b'"' || c == b'\''
}
fn formatted(st: u8) -> bool {
    (16..=19).contains(&st)
}
fn single(st: u8) -> bool {
    matches!(st, 3 | 4 | 16 | 17)
}
fn triple(st: u8) -> bool {
    matches!(st, 6 | 7 | 18 | 19)
}
fn quote_of(st: u8) -> u8 {
    if matches!(st, 4 | 17 | 6 | 18) { b'\'' } else { b'"' }
}

/// The style of the string that starts here, and the length of its prefix and quotes.
fn string(c: &Cx) -> Option<(u8, usize)> {
    let mut n = 0;
    let mut f = false;
    let kind = |b: u8| b"bBuUfFtT".contains(&b);
    let raw = |b: u8| b == b'r' || b == b'R';
    let (a, b) = (c.ch(), c.next());
    if raw(a) {
        n = 1;
        if kind(b) && !matches!(b, b'u' | b'U') {
            f = b"fFtT".contains(&b);
            n = 2;
        }
    } else if kind(a) {
        f = b"fFtT".contains(&a);
        n = if raw(b) { 2 } else { 1 };
    }
    let q = c.at(n);
    if !is_quote(q) {
        return None;
    }
    let one = q == b'\'';
    Some(if c.at(n + 1) == q && c.at(n + 2) == q {
        (if one { 6 } else { 7 } + if f { 12 } else { 0 }, n as usize + 3)
    } else {
        (if one { 4 } else { 3 } + if f { 13 } else { 0 }, n as usize + 1)
    })
}

/// `match` and `case` are names where nothing follows them that they could apply to.
fn only_a_name(c: &Cx, w: &[u8]) -> bool {
    if w != b"match" && w != b"case" {
        return false;
    }
    if c.line[..c.seg.min(c.len())].iter().any(|&b| !blank(b)) {
        return true;
    }
    let rest = &c.line[c.i.min(c.len())..];
    let mut solid = rest.iter().filter(|b| !b" \t\r".contains(b));
    match solid.next() {
        Some(b'=' | b'#') => true,
        Some(b'.') => !solid.next().is_some_and(|b| b.is_ascii_digit()),
        _ => false,
    }
}

const CLASS: u8 = 1;
const DEF: u8 = 2;
const IMPORT: u8 = 3;

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut before = from.flag;
    // The strings around the expression that is read, each with its open brackets.
    let mut around: Vec<(u8, i32)> = held(from.hash).as_chunks::<5>().0.iter().map(|&[s, n @ ..]| (s, i32::from_le_bytes(n))).collect();
    let mut on = false;
    let mut based = false;
    while c.more() {
        let end = |c: &mut Cx, on: &mut bool| {
            if single(c.st) {
                if *on {
                    *on = false;
                } else {
                    c.st = 13;
                    c.fwd_set(0);
                }
            }
        };
        if c.at_end() {
            end(c, &mut on);
            if !c.more() {
                break;
            }
        }
        match c.st {
            10 => {
                before = 0;
                c.set(0);
            }
            2 => {
                let ch = c.ch();
                if !(alnum(ch) || ch == b'.' || ch == b'_') && !(!based && matches!(ch, b'+' | b'-') && matches!(c.prev(), b'e' | b'E')) {
                    c.set(0);
                }
            }
            11 if c.ch() == b'.' || !is_word(c.ch()) => {
                let w = c.word();
                let style = if before == IMPORT && w == b"as" || lx.words.has(1, w) && !only_a_name(c, w) {
                    5
                } else if before == CLASS {
                    8
                } else if before == DEF {
                    9
                } else {
                    11
                };
                before = match w {
                    b"class" if style == 5 => CLASS,
                    b"def" if style == 5 => DEF,
                    b"import" if style == 5 => IMPORT,
                    _ => 0,
                };
                c.st = style;
                c.set(0);
            }
            1 | 12 if c.at_end() => c.set(0),
            15 if !is_start(c.ch()) => c.set(0),
            st if single(st) => {
                if c.ch() == b'\\' {
                    if c.next() == b'\n' {
                        on = true;
                    } else {
                        c.fwd(1);
                    }
                } else if c.ch() == quote_of(st) {
                    c.fwd_set(0);
                }
            }
            st if triple(st) => {
                if c.ch() == b'\\' {
                    c.fwd(1);
                } else if c.is(if quote_of(st) == b'"' { "\"\"\"" } else { "'''" }) {
                    c.fwd(2);
                    c.fwd_set(0);
                }
            }
            _ => {}
        }
        if formatted(c.st) && c.ch() == b'{' {
            if c.next() == b'{' {
                c.fwd(1);
            } else {
                around.push((c.st, 0));
                c.fwd_set(0);
            }
        }
        if !c.more() {
            break;
        }
        if let Some((st, open)) = around.last_mut() {
            if !single(c.st) && !triple(c.st) {
                let ch = c.ch();
                if *open == 0 && (matches!(ch, b'}' | b':') || (ch == b'!' && c.next() != b'=')) {
                    let st = *st;
                    around.pop();
                    c.set(st);
                } else if matches!(ch, b'{' | b'[' | b'(') {
                    *open += 1;
                } else if matches!(ch, b'}' | b']' | b')') {
                    *open -= 1;
                }
            }
        }
        if c.st == 0 {
            let ch = c.ch();
            if digit(ch) || (ch == b'.' && digit(c.next())) {
                based = ch == b'0' && b"xXoObB".contains(&c.next());
                c.set(2);
            } else if operator(ch) || ch == b'`' {
                c.set(10);
            } else if ch == b'#' {
                c.set(if c.next() == b'#' { 12 } else { 1 });
            } else if ch == b'@' {
                let first = c.line[..c.i].iter().all(|&b| blank(b));
                c.set(if first { 15 } else { 10 });
            } else if let Some((st, n)) = string(c) {
                c.set(st);
                c.fwd(n - 1);
            } else if is_start(ch) {
                c.set(11);
            }
        }
        c.fwd(1);
    }
    c.set(c.st);
    let kept: Vec<u8> = around.iter().flat_map(|(st, n)| std::iter::once(*st).chain(n.to_le_bytes())).collect();
    State { mode: c.st, flag: before, hash: hold(&kept), ..Default::default() }
}
