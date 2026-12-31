//! From LexPowerShell.cxx (Tim Gerundt).

use super::*;

fn is_word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'-' || c == b'_'
}
fn in_number(prev: u8, c: u8, next: u8) -> bool {
    let (prev, c) = (prev.to_ascii_lowercase(), c.to_ascii_lowercase());
    c.is_ascii_hexdigit() || (c == b'x' && prev == b'0') || (c == b'.' && next != b'.') || (matches!(c, b'+' | b'-') && prev == b'e') || b"gklmnpstuy".contains(&c)
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    while c.more() {
        match c.st {
            1 if c.at_end() => c.set(0),
            13 => {
                if c.at_start() {
                    while blank(c.ch()) {
                        c.fwd(1);
                    }
                    if c.ch() == b'.' && is_word(c.next()) {
                        c.set(16);
                    }
                }
                if c.ch() == b'>' && c.prev() == b'#' {
                    c.fwd_set(0);
                }
            }
            16 if !is_word(c.ch()) => c.set(13),
            2 => {
                if c.ch() == b'"' {
                    c.fwd_set(0);
                } else if c.ch() == b'`' {
                    c.fwd(1);
                }
            }
            3 if c.ch() == b'\'' => c.fwd_set(0),
            14 | 15 => {
                let quote = if c.st == 14 { b'"' } else { b'\'' };
                if c.at_start() && c.ch() == quote && c.next() == b'@' {
                    c.fwd(2);
                    c.set(0);
                }
            }
            4 if !in_number(c.prev(), c.ch(), c.next()) => {
                if c.at_end() || blank(c.ch()) || operator(c.ch()) {
                    c.set(0);
                } else {
                    c.st = 7;
                }
            }
            5 if !is_word(c.ch()) => c.set(0),
            6 if !operator(c.ch()) => c.set(0),
            7 if !is_word(c.ch()) => {
                let w = lowered(c.word());
                c.st = (1..=5).find(|&set| lx.words.has(set, &w)).map_or(7, |set| 7 + set as u8);
                c.set(0);
            }
            _ => {}
        }
        if c.st == 0 && c.more() {
            let ch = c.ch();
            if ch == b'#' {
                c.set(1);
            } else if c.is("<#") {
                c.set(13);
            } else if ch == b'"' {
                c.set(2);
            } else if ch == b'\'' {
                c.set(3);
            } else if c.is("@\"") {
                c.set(14);
            } else if c.is("@'") {
                c.set(15);
            } else if ch == b'$' {
                c.set(5);
            } else if digit(ch) || (c.prev() != b'.' && ch == b'.' && digit(c.next())) {
                c.set(4);
            } else if operator(ch) {
                c.set(6);
            } else if is_word(ch) {
                c.set(7);
            } else if ch == b'`' {
                c.fwd(1);
            }
        }
        c.fwd(1);
    }
    c.set(c.st);
    keep(c.st)
}
