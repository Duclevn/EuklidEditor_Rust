//! LexCoffeeScript.cxx (Eric Promislow, based on LexCPP; the interpolation from LexRuby).

use super::*;

const DEFAULT: u8 = 0;
const COMMENT_LINE: u8 = 2;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const CHARACTER: u8 = 7;
const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const REGEX: u8 = 14;
const WORD2: u8 = 16;
const GLOBAL: u8 = 19;
const COMMENT_BLOCK: u8 = 22;
const LONG_REGEX: u8 = 23;
const LONG_REGEX_COMMENT: u8 = 24;
const PROPERTY: u8 = 25;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || matches!(c, b'.' | b'_' | b'$')
}
fn starts(c: u8) -> bool {
    c >= 0x80 || c.is_ascii_alphabetic() || matches!(c, b'_' | b'$' | b'@')
}
fn like_space(st: u8) -> bool {
    matches!(st, DEFAULT | COMMENT_LINE | COMMENT_BLOCK | LONG_REGEX | LONG_REGEX_COMMENT | WORD | REGEX)
}

/// The state holds the strings whose `#{ }` are open, each with the braces open around it.
fn read(from: State) -> Vec<(u8, i32)> {
    held(from.n).as_chunks::<5>().0.iter().map(|&[s, n @ ..]| (s, i32::from_le_bytes(n))).collect()
}
fn write(st: u8, last: u8, doubled: bool, braces: i32, outer: &[(u8, i32)]) -> State {
    let v: Vec<u8> = outer.iter().flat_map(|(s, n)| std::iter::once(*s).chain(n.to_le_bytes())).collect();
    State { mode: st, inner: last, flag: doubled as u8, n: hold(&v), hash: braces as u32, ..Default::default() }
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut outer = read(from);
    let mut braces = from.hash as i32;
    // The last letter of the code; `doubled`: whether the last + or - stood twice.
    let mut last = if from.inner == 0 { b' ' } else { from.inner };
    let mut doubled = from.flag != 0;
    let mut keyword = false;
    if c.st == LONG_REGEX_COMMENT {
        c.st = LONG_REGEX;
    } else if matches!(c.st, REGEX | COMMENT_LINE) {
        c.st = DEFAULT;
    }
    while c.more() {
        let ch = c.ch();
        match c.st {
            OPERATOR => c.set(DEFAULT),
            NUMBER if !word(ch) || c.is("..") => c.set(DEFAULT),
            IDENTIFIER if !word(ch) || matches!(ch, b'.' | b'$') => {
                let w = c.word();
                c.st = match [(1, WORD), (2, WORD2), (4, GLOBAL)].iter().find(|(k, _)| lx.words.has(*k, w)) {
                    Some((_, st)) => *st,
                    None if w.first() == Some(&b'@') => PROPERTY,
                    None => IDENTIFIER,
                };
                keyword = c.st == WORD;
                c.set(DEFAULT);
            }
            STRING | CHARACTER => {
                let quote = if c.st == STRING { b'"' } else { b'\'' };
                if ch == b'\\' {
                    if matches!(c.next(), b'"' | b'\'' | b'\\') {
                        c.fwd(1);
                    }
                } else if ch == quote {
                    c.fwd_set(DEFAULT);
                } else if c.st == STRING && c.is("#{") && outer.len() < 5 {
                    outer.push((STRING, braces));
                    braces = 0;
                    c.set(OPERATOR);
                    c.fwd_set(DEFAULT);
                }
            }
            REGEX => {
                if ch == b'/' {
                    c.fwd(1);
                    while c.ch().is_ascii_lowercase() {
                        c.fwd(1);
                    }
                    c.set(DEFAULT);
                } else if ch == b'\\' && matches!(c.next(), b'\\' | b'/') {
                    c.fwd(1);
                }
            }
            COMMENT_BLOCK | LONG_REGEX => {
                if c.is(if c.st == COMMENT_BLOCK { "###" } else { "///" }) {
                    c.fwd(2);
                    c.fwd_set(DEFAULT);
                } else if ch == b'#' && c.st == LONG_REGEX {
                    c.set(LONG_REGEX_COMMENT);
                } else if ch == b'\\' {
                    c.fwd(1);
                }
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let ch = c.ch();
            if digit(ch) || (ch == b'.' && digit(c.next())) {
                c.set(NUMBER);
            } else if starts(ch) {
                c.set(IDENTIFIER);
            } else if c.is("///") {
                c.set(LONG_REGEX);
                c.fwd(2);
            } else if ch == b'/' && (b"([{=,:;!%^&*|?~+-".contains(&last) || keyword) && !(matches!(last, b'+' | b'-') && doubled) {
                c.set(REGEX);
            } else if ch == b'"' {
                c.set(STRING);
            } else if ch == b'\'' {
                c.set(CHARACTER);
            } else if c.is("###") {
                c.set(COMMENT_BLOCK);
                c.fwd(2);
            } else if ch == b'#' {
                c.set(COMMENT_LINE);
            } else if operator(ch) {
                c.set(OPERATOR);
                if ch == b'.' {
                    for _ in 0..2 {
                        if c.next() == b'.' {
                            c.fwd(1);
                        }
                    }
                } else if ch == b'{' {
                    braces += 1;
                } else if ch == b'}' {
                    braces -= 1;
                    if braces <= 0 && !outer.is_empty() {
                        let (st, n) = outer.pop().unwrap();
                        braces = n;
                        c.fwd_set(st);
                        keyword = false;
                        continue;
                    }
                }
            }
        }
        let ch = c.ch();
        if matches!(ch, b'+' | b'-') {
            doubled = c.prev() == ch;
        }
        if !space(ch) {
            keyword = false;
            if !like_space(c.st) {
                last = ch;
            }
        }
        c.fwd(1);
    }
    c.rest(c.st);
    if c.st == COMMENT_LINE {
        c.st = DEFAULT;
    }
    write(c.st, last, doubled && matches!(last, b'+' | b'-'), braces, &outer)
}
