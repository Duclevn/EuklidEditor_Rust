//! LexLua.cxx (Paul Winwood, Marcos E. Wurzius, Philippe Lhoste, Kein-Hong Man).

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const COMMENT_LINE: u8 = 2;
const COMMENT_DOC: u8 = 3;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const CHARACTER: u8 = 7;
const LITERAL: u8 = 8;
const PREPROCESSOR: u8 = 9;
const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const STRING_EOL: u8 = 12;
const LABEL: u8 = 20;

/// The first line is behind.
const LATER: u8 = 1;
/// The last line was a comment of three dashes.
const DOC: u8 = 2;
/// `\z` skips the space that follows, lines too.
const SKIPS: u8 = 4;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'_'
}
fn starts(c: u8) -> bool {
    word(c) && !digit(c)
}
/// `[==[`: how many letters after the first; 0 when it is none.
fn long(c: &Cx) -> usize {
    let mut n = 1;
    while c.at(n) == b'=' && n <= 254 {
        n += 1;
    }
    if c.at(n) == c.ch() { n as usize } else { 0 }
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut doc = from.flag & DOC != 0;
    let mut skips = from.flag & SKIPS != 0;
    let mut sep = from.n as usize;
    if from.flag & LATER == 0 && c.is("#!") {
        c.set(COMMENT_LINE);
    }
    // The length of the name here, and of the part of it that has a colour of its own.
    let (mut name, mut known, mut style, mut goto) = (0, 0, IDENTIFIER, false);
    while c.more() {
        if matches!(c.st, STRING | CHARACTER) && c.ch() == b'\\' && c.next() == b'\n' {
            c.fwd(2);
            break;
        }
        match c.st {
            OPERATOR => {
                if c.ch() == b':' && c.prev() == b':' {
                    c.fwd(1);
                    let mut n = 0;
                    while blank(c.at(n)) {
                        n += 1;
                    }
                    let before = n as usize;
                    if starts(c.at(n)) {
                        while word(c.at(n)) {
                            n += 1;
                        }
                        let label = n as usize;
                        if !lx.words.has(1, &c.line[c.i + before..c.i + label]) {
                            while blank(c.at(n)) {
                                n += 1;
                            }
                            let after = n as usize - label;
                            if c.at(n) == b':' && c.at(n + 1) == b':' {
                                c.st = LABEL;
                                c.set(DEFAULT);
                                c.fwd(before);
                                c.set(LABEL);
                                c.fwd(label - before);
                                c.set(DEFAULT);
                                c.fwd(after);
                                c.set(LABEL);
                                c.fwd(2);
                            }
                        }
                    }
                }
                c.set(DEFAULT);
            }
            NUMBER => {
                let ch = c.ch();
                if !(ch.is_ascii_hexdigit() || b".-+pP".contains(&ch)) || (matches!(ch, b'-' | b'+') && !b"eEpP".contains(&c.prev())) {
                    c.set(DEFAULT);
                }
            }
            IDENTIFIER => {
                // The first letter is passed already.
                if known > 0 {
                    c.st = style;
                    c.fwd(known - 1);
                    if name > known {
                        c.set(IDENTIFIER);
                        c.fwd(name - known);
                    }
                } else {
                    c.fwd(name - 1);
                }
                c.set(DEFAULT);
                if goto {
                    while blank(c.ch()) {
                        c.fwd(1);
                    }
                    if starts(c.ch()) {
                        c.set(LABEL);
                        while word(c.ch()) {
                            c.fwd(1);
                        }
                        if lx.words.has(1, c.word()) {
                            c.st = WORD;
                        }
                    }
                    c.set(DEFAULT);
                }
            }
            COMMENT_LINE | COMMENT_DOC | PREPROCESSOR if c.at_end() => {
                c.set(DEFAULT);
                break;
            }
            STRING | CHARACTER => {
                skips &= space(c.ch());
                let quote = if c.st == STRING { b'"' } else { b'\'' };
                if c.ch() == b'\\' {
                    if matches!(c.next(), b'"' | b'\'' | b'\\') {
                        c.fwd(1);
                    } else if c.next() == b'z' {
                        c.fwd(1);
                        skips = true;
                    }
                } else if c.ch() == quote {
                    c.fwd_set(DEFAULT);
                } else if !skips && c.at_end() {
                    c.st = STRING_EOL;
                    c.set(DEFAULT);
                    break;
                }
            }
            LITERAL | COMMENT if c.ch() == b']' => {
                let n = long(c);
                if n == sep {
                    c.fwd(n);
                    c.fwd_set(DEFAULT);
                }
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let (ch, next) = (c.ch(), c.next());
            if digit(ch) || (ch == b'.' && digit(next)) {
                c.set(NUMBER);
                if ch == b'0' && matches!(next, b'x' | b'X') {
                    c.fwd(1);
                }
            } else if starts(ch) {
                (known, style) = (0, IDENTIFIER);
                let mut end = c.i;
                let mut part = c.i;
                loop {
                    while word(c.get(end as isize)) {
                        end += 1;
                    }
                    if part > c.i && lx.words.has(1, &c.line[part..end]) {
                        // Keywords are no part of a name; the point stays outside.
                        end = part - 1;
                        break;
                    }
                    let all = &c.line[c.i..end];
                    if let Some(k) = (1..=5).find(|&k| lx.words.has(k, all)) {
                        style = if k == 1 { WORD } else { 11 + k as u8 };
                        known = end - c.i;
                    }
                    if style == WORD || !(matches!(c.get(end as isize), b'.' | b':') && starts(c.get(end as isize + 1))) {
                        break;
                    }
                    end += 1;
                    part = end;
                }
                name = end - c.i;
                goto = style == WORD && &c.line[c.i..end] == b"goto";
                c.set(IDENTIFIER);
            } else if ch == b'"' || ch == b'\'' {
                c.set(if ch == b'"' { STRING } else { CHARACTER });
                skips = false;
            } else if ch == b'[' {
                sep = long(c);
                if sep == 0 {
                    c.set(OPERATOR);
                } else {
                    c.set(LITERAL);
                    c.fwd(sep);
                }
            } else if c.is("--") {
                c.set(if doc { COMMENT_DOC } else { COMMENT_LINE });
                if c.is("--[") {
                    c.fwd(2);
                    sep = long(c);
                    if sep > 0 {
                        c.st = COMMENT;
                        c.fwd(sep);
                    }
                } else if c.is("---") {
                    c.set(COMMENT_DOC);
                    doc = true;
                } else {
                    c.fwd(1);
                }
            } else if c.at_start() && ch == b'$' {
                c.set(PREPROCESSOR);
            } else if b"*/-+()={}~[];<>,.^%:#&|".contains(&ch) {
                c.set(OPERATOR);
            }
            if c.st != DEFAULT && c.st != COMMENT_DOC {
                doc = false;
            }
        }
        c.fwd(1);
    }
    c.rest(c.st);
    let long = matches!(c.st, LITERAL | COMMENT);
    State {
        mode: c.st,
        flag: LATER | if doc { DOC } else { 0 } | if skips && matches!(c.st, STRING | CHARACTER) { SKIPS } else { 0 },
        n: if long { sep as u32 } else { 0 },
        ..Default::default()
    }
}
