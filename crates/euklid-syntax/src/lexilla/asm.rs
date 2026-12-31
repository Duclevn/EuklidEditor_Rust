//! From LexAsm.cxx (Kein-Hong Man).

use super::*;

fn is_word(c: u8) -> bool {
    alnum(c) || matches!(c, b'.' | b'_' | b'?')
}
fn is_operator(c: u8) -> bool {
    b"*/-+()=^[]<&>,|~%:".contains(&c)
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    // Only a comment of the directive COMMENT, and a string before a backslash, go on in the next line.
    c.st = if from.mode == 1 { 0 } else { from.mode };
    while c.more() {
        if c.ch() == b'\\' && c.next() == b'\n' {
            c.fwd(2);
            continue;
        }
        match c.st {
            4 if !is_operator(c.ch()) => c.set(0),
            2 if !is_word(c.ch()) => c.set(0),
            5 if !is_word(c.ch()) => {
                let w = lowered(c.word());
                let kind = [(1, 6), (2, 7), (3, 8), (4, 9), (5, 10), (6, 14)].iter().find(|(set, _)| lx.words.has(*set, &w));
                c.st = kind.map_or(5, |k| k.1);
                c.set(0);
                if kind.is_some_and(|k| k.1 == 9) && w == b"comment" {
                    while blank(c.ch()) && !c.at_end() {
                        c.fwd_set(0);
                    }
                    if c.ch() == b'~' {
                        c.set(15);
                    }
                }
            }
            15 if c.ch() == b'~' => {
                c.i = c.len();
                c.set(0);
            }
            3 | 12 | 16 => {
                let quote = b"\"'`"[match c.st {
                    3 => 0,
                    12 => 1,
                    _ => 2,
                }];
                if c.ch() == b'\\' {
                    if matches!(c.next(), b'"' | b'\'' | b'\\') || (c.st == 16 && c.next() == b'`') {
                        c.fwd(1);
                    }
                } else if c.ch() == quote {
                    c.fwd_set(0);
                } else if c.at_end() {
                    c.st = 13;
                    c.fwd_set(0);
                }
            }
            _ => {}
        }
        if c.st == 0 {
            let ch = c.ch();
            if ch == b';' {
                c.set(1);
            } else if digit(ch) || (ch == b'.' && digit(c.next())) {
                c.set(2);
            } else if alnum(ch) || matches!(ch, b'_' | b'.' | b'%' | b'@' | b'$' | b'?') {
                c.set(5);
            } else if ch == b'"' {
                c.set(3);
            } else if ch == b'\'' {
                c.set(12);
            } else if ch == b'`' {
                c.set(16);
            } else if is_operator(ch) {
                c.set(4);
            }
        }
        c.fwd(1);
    }
    c.set(c.st);
    keep(c.st)
}
