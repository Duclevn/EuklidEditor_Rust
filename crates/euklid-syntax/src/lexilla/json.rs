//! From LexJSON.cxx (nkmathew).

use super::*;

const OPERATORS: &[u8] = b"[{}]:,";

/// The string that starts here is followed by a colon, as far as the original looks.
fn at_property(c: &Cx) -> bool {
    let mut escaped = false;
    for i in 1..=100 {
        let ch = c.at(i);
        if escaped {
            escaped = false;
            continue;
        }
        escaped = ch == b'\\';
        if ch == b'"' {
            for k in 1..=50 {
                match c.at(i + k) {
                    b':' => return true,
                    b if !space(b) || b == b'\n' => return false,
                    _ => {}
                }
            }
            return false;
        }
        if ch == 0 {
            return false;
        }
    }
    false
}

fn next_word(lx: &Lexer, c: &Cx, set: usize, extra: &[u8]) -> bool {
    let rest = &c.line[c.i.min(c.len())..];
    let n = rest.iter().take(50).take_while(|b| b.is_ascii_alphabetic() || extra.contains(b)).count();
    lx.words.has(set, &rest[..n])
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut string = 2u8;
    let mut hex_left = 0i32;
    // "prefix:name", which the original marks as an address in short.
    let (mut colons, mut other) = (0, false);
    let escape = |c: &Cx, hex: &mut i32| {
        *hex = if c.next() == b'u' { 5 } else { 0 };
        c.next() == b'u' || b"\\\"tnbfru/".contains(&c.next())
    };
    while c.more() {
        match c.st {
            7 => {
                if c.is("*/") {
                    c.fwd(1);
                    c.fwd_set(0);
                }
            }
            6 | 13 if c.at_end() => c.set(0),
            3 if c.at_start() => c.set(0),
            5 => {
                hex_left -= 1;
                if hex_left > 0 {
                    if !c.ch().is_ascii_hexdigit() {
                        c.set(13);
                    }
                } else if c.ch() == b'"' {
                    c.set(string);
                    c.fwd_set(0);
                } else if c.ch() == b'\\' {
                    if !escape(c, &mut hex_left) {
                        c.set(13);
                    }
                    c.fwd(1);
                } else {
                    c.set(string);
                    if c.at_end() {
                        c.st = 3;
                    }
                }
            }
            2 | 4 => {
                if c.ch() == b'"' {
                    if !other && colons == 1 {
                        // The original's own style for it has no colour; the string's stays.
                        colons = 0;
                    }
                    c.fwd_set(0);
                } else if c.at_end() {
                    c.st = 3;
                } else if c.ch() == b'\\' {
                    string = c.st;
                    c.set(5);
                    if !escape(c, &mut hex_left) {
                        c.set(13);
                    }
                    c.fwd(1);
                } else if ["https://", "http://", "ssh://", "git://", "svn://", "ftp://", "mailto:"].iter().any(|s| c.is(s)) {
                    string = c.st;
                    c.set(9);
                } else if c.ch() == b'@' {
                    if next_word(lx, c, 2, b":@") {
                        string = c.st;
                        c.set(12);
                    }
                } else if c.ch() == b':' {
                    colons += 1;
                } else {
                    other |= !(c.ch().is_ascii_alphabetic() || b"$_-".contains(&c.ch()));
                }
            }
            9 | 12 => {
                let ch = c.ch();
                if (c.st == 12 && !(ch.is_ascii_alphabetic() || ch == b':' || ch == b'@')) || !(alnum(ch) || b"-._~:/?#[]@!$&'()*+,),=".contains(&ch)) {
                    c.set(string);
                }
                if ch == b'"' {
                    c.fwd_set(0);
                } else if ch == b'\\' {
                    c.set(5);
                    if !escape(c, &mut hex_left) {
                        c.set(13);
                    }
                    c.fwd(1);
                } else if c.at_end() {
                    c.st = 3;
                }
            }
            8 | 1 => c.set(0),
            11 if !(c.ch().is_ascii_alphabetic() || matches!(c.ch(), b'$' | b'_')) => c.set(0),
            _ => {}
        }
        if c.st == 0 && c.more() {
            let (before, ch, next) = (c.prev(), c.ch(), c.next());
            if ch == b'"' {
                (colons, other) = (0, false);
                c.set(if at_property(c) { 4 } else { 2 });
            } else if OPERATORS.contains(&ch) {
                c.set(8);
            } else if c.is("/*") {
                c.set(7);
                c.fwd(1);
            } else if c.is("//") {
                c.set(6);
            } else if (ch.is_ascii_alphabetic() || matches!(ch, b'$' | b'_')) && next_word(lx, c, 1, b"$_") {
                c.set(11);
            }
            let (e, before_e) = (ch.eq_ignore_ascii_case(&b'e'), before.eq_ignore_ascii_case(&b'e'));
            let apart = space(before) || OPERATORS.contains(&before);
            let number = digit(ch) && (matches!(before, b'+' | b'-' | b'.') || apart || digit(before) || before_e)
                || e && digit(before) && (digit(next) || matches!(next, b'+' | b'-'))
                || matches!(ch, b'-' | b'+') && digit(next) && (before_e || apart)
                || ch == b'.' && digit(before) && digit(next);
            if number {
                c.set(1);
            } else if c.st == 0 && !space(ch) {
                c.set(13);
            }
        }
        c.fwd(1);
    }
    c.set(c.st);
    keep(if c.st == 7 { 7 } else { 0 })
}
