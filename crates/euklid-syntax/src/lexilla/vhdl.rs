//! LexVHDL.cxx (Phil Reid).

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const BANG: u8 = 2;
const NUMBER: u8 = 3;
const STRING: u8 = 4;
const OPERATOR: u8 = 5;
const IDENTIFIER: u8 = 6;
const STRING_EOL: u8 = 7;
const KEYWORD: u8 = 8;
const BLOCK: u8 = 15;

fn word(c: u8) -> bool {
    alnum(c) || c == b'_'
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    // \any name at all\
    let mut extended = false;
    while c.more() {
        let mut stay = false;
        let ch = c.ch();
        match c.st {
            OPERATOR => c.set(DEFAULT),
            NUMBER if !(word(ch) || matches!(ch, b'.' | b'#')) => c.set(DEFAULT),
            IDENTIFIER => {
                if !extended && !word(ch) {
                    let w = lowered(c.word());
                    let set = (1..=6).find(|&k| lx.words.has(k, &w));
                    c.st = set.map_or(IDENTIFIER, |k| KEYWORD + k as u8 - 1);
                    c.set(DEFAULT);
                } else if extended && (ch == b'\\' || c.at_end()) {
                    extended = false;
                    c.fwd_set(DEFAULT);
                    stay = true;
                }
            }
            COMMENT | BANG if c.at_end() => c.set(DEFAULT),
            STRING => {
                if ch == b'"' {
                    stay = true;
                    c.fwd(1);
                    if c.ch() == b'"' {
                        c.fwd(1);
                    } else {
                        c.set(DEFAULT);
                    }
                } else if c.at_end() {
                    c.rest(STRING_EOL);
                    c.st = DEFAULT;
                    break;
                }
            }
            BLOCK if c.is("*/") => {
                stay = true;
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let ch = c.ch();
            if digit(ch) || (ch == b'.' && digit(c.next())) {
                c.set(NUMBER);
            } else if word(ch) {
                c.set(IDENTIFIER);
            } else if c.is("--") {
                c.set(if c.is("--!") { BANG } else { COMMENT });
            } else if c.is("/*") {
                c.set(BLOCK);
            } else if ch == b'"' {
                c.set(STRING);
            } else if ch == b'\'' {
                if c.at(2) == b'\'' && (c.next() != b'(' || c.at(4) != b'\'') {
                    c.set(STRING);
                    c.fwd(2);
                    c.fwd_set(DEFAULT);
                    stay = true;
                }
            } else if ch == b'\\' {
                extended = true;
                c.set(IDENTIFIER);
            } else if operator(ch) {
                c.set(OPERATOR);
            }
        }
        if !stay {
            c.fwd(1);
        }
    }
    c.rest(c.st);
    keep(if c.st == BLOCK { BLOCK } else { DEFAULT })
}
