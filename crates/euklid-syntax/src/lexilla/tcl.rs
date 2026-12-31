//! LexTCL.cxx (Andre Arpin).

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const COMMENT_LINE: u8 = 2;
const NUMBER: u8 = 3;
const IN_QUOTE: u8 = 5;
const OPERATOR: u8 = 6;
const IDENTIFIER: u8 = 7;
const SUBSTITUTION: u8 = 8;
const SUB_BRACE: u8 = 9;
const MODIFIER: u8 = 10;
const EXPAND: u8 = 11;
const WORD: u8 = 12;
const COMMENT_BOX: u8 = 20;
const BLOCK_COMMENT: u8 = 21;

const OPEN_COMMENT: u8 = 1;
const OPEN_QUOTE: u8 = 2;
const BOX: u8 = 3;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || matches!(c, b'_' | b':' | b'.')
}
fn starts(c: u8) -> bool {
    c >= 0x80 || c.is_ascii_alphabetic() || matches!(c, b'_' | b':')
}
fn number(c: u8) -> bool {
    c.is_ascii_hexdigit() || matches!(c, b'.' | b'-' | b'+')
}
fn comment(st: u8) -> bool {
    matches!(st, COMMENT | COMMENT_LINE | COMMENT_BOX | BLOCK_COMMENT)
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    let mut brace = from.flag & 1 != 0;
    let mut expected = from.flag & 2 != 0;
    match from.mode {
        OPEN_COMMENT => c.st = COMMENT_LINE,
        OPEN_QUOTE => c.st = IN_QUOTE,
        BOX if c.ch() == b'#' || c.is(" #") => c.st = COMMENT_BOX,
        _ => {}
    }
    let mut slash = false;
    let mut paren = false;
    let mut visible = false;
    let mut open = 0;
    while c.more() {
        let ch = c.ch();
        if brace {
            // ${ goes on to the next }, whatever comes between.
            if ch == b'}' {
                brace = false;
                c.set(OPERATOR);
                c.fwd_set(DEFAULT);
                continue;
            }
            c.set(SUB_BRACE);
            if !c.at_end() {
                c.fwd(1);
                continue;
            }
        } else if c.st == DEFAULT || c.st == OPERATOR {
            expected &= space(ch) || starts(ch) || ch == b'#';
        } else if c.st == SUBSTITUTION {
            match ch {
                b'(' => {
                    paren = true;
                    c.set(OPERATOR);
                    c.fwd_set(SUBSTITUTION);
                    c.fwd(1);
                    continue;
                }
                b')' => {
                    c.set(OPERATOR);
                    paren = false;
                    c.fwd(1);
                    continue;
                }
                b'$' => {
                    c.fwd(1);
                    continue;
                }
                b',' => {
                    c.set(OPERATOR);
                    if paren {
                        c.fwd_set(SUBSTITUTION);
                    } else {
                        c.fwd(1);
                    }
                    continue;
                }
                _ if !word(ch) => {
                    c.set(DEFAULT);
                    paren = false;
                }
                _ => {}
            }
        } else if !comment(c.st) && !word(ch) {
            if (c.st == IDENTIFIER && expected) || c.st == MODIFIER {
                let w = c.word();
                let s = &w[w.iter().position(|&c| c != b':').unwrap_or(w.len())..];
                if expected {
                    if let Some(k) = (1..=4).find(|&k| lx.words.has(k, s)) {
                        c.st = WORD + k as u8 - 1;
                    } else if ch == b'}' && c.at(-(s.len() as isize) - 1) == b'{' && lx.words.has(5, s) {
                        c.st = EXPAND;
                    }
                }
                expected = false;
                c.set(DEFAULT);
            } else if c.st == MODIFIER || c.st == IDENTIFIER {
                c.set(DEFAULT);
            }
        }
        if c.at_end() {
            c.rest(c.st);
            break;
        }
        if slash {
            slash = false;
            if ch == b'#' && number(c.next()) {
                c.fwd_set(NUMBER);
            }
            c.fwd(1);
            continue;
        }
        slash = ch == b'\\';
        if comment(c.st) {
            c.fwd(1);
            continue;
        }
        if c.at_start() && c.st != IN_QUOTE {
            c.set(DEFAULT);
            expected = starts(ch) || space(ch);
        }
        match c.st {
            NUMBER if !number(ch) => c.set(DEFAULT),
            IN_QUOTE => {
                if ch == b'"' {
                    c.fwd_set(DEFAULT);
                    visible = true;
                } else if matches!(ch, b'[' | b']' | b'$') {
                    c.set(OPERATOR);
                    expected = ch == b'[';
                    c.fwd_set(IN_QUOTE);
                } else {
                    c.fwd(1);
                }
                continue;
            }
            OPERATOR => c.set(DEFAULT),
            _ => {}
        }
        if ch == b'#' {
            if visible {
                if expected {
                    c.set(COMMENT);
                }
            } else {
                c.set(COMMENT_LINE);
                if c.next() == b'~' {
                    c.set(BLOCK_COMMENT);
                }
                if c.at_start() && matches!(c.next(), b'#' | b'-') {
                    c.set(COMMENT_BOX);
                }
            }
        }
        visible |= !space(ch);
        if ch == b'\\' {
            c.fwd(1);
            continue;
        }
        if c.st == DEFAULT {
            if starts(ch) {
                c.set(IDENTIFIER);
            } else if digit(ch) && !word(c.prev()) {
                c.set(NUMBER);
            } else {
                match ch {
                    b'"' => c.set(IN_QUOTE),
                    b'{' | b'}' => {
                        c.set(OPERATOR);
                        expected = true;
                        open += if ch == b'{' { 1 } else { -1 };
                    }
                    b'[' | b']' | b'(' | b')' => {
                        expected |= ch == b'[';
                        c.set(OPERATOR);
                    }
                    b';' => expected = true,
                    b'$' => {
                        paren = false;
                        if c.next() != b'{' {
                            c.set(SUBSTITUTION);
                        } else {
                            c.set(OPERATOR);
                            c.fwd(1);
                            c.fwd_set(SUB_BRACE);
                            brace = true;
                        }
                    }
                    b'#' => {
                        if (space(c.prev()) || operator(c.prev())) && c.next().is_ascii_hexdigit() {
                            c.set(NUMBER);
                        }
                    }
                    b'-' => c.set(if digit(c.next()) { NUMBER } else { MODIFIER }),
                    _ if operator(ch) => c.set(OPERATOR),
                    _ => {}
                }
            }
        }
        c.fwd(1);
    }
    c.net = open;
    let mode = if c.st == IN_QUOTE {
        OPEN_QUOTE
    } else if slash && comment(c.st) {
        OPEN_COMMENT
    } else if !slash && c.st == COMMENT_BOX {
        BOX
    } else {
        0
    };
    State { mode, flag: brace as u8 | (expected as u8) << 1, ..Default::default() }
}
