//! LexD.cxx (Waldemar Augustyn, based on LexCPP).

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const COMMENT_LINE: u8 = 2;
const COMMENT_DOC: u8 = 3;
const NESTED: u8 = 4;
const NUMBER: u8 = 5;
const WORD: u8 = 6;
const TYPEDEF: u8 = 9;
const STRING: u8 = 10;
const STRING_EOL: u8 = 11;
const CHARACTER: u8 = 12;
const OPERATOR: u8 = 13;
const IDENTIFIER: u8 = 14;
const COMMENT_LINE_DOC: u8 = 15;
const DOC_WORD: u8 = 16;
const DOC_WORD_ERROR: u8 = 17;
const BACKQUOTED: u8 = 18;
const RAW: u8 = 19;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'_'
}
fn doxygen(c: u8) -> bool {
    c.is_ascii_lowercase() || b"$@\\&<>#{}[]".contains(&c)
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut level = from.n;
    let mut before = COMMENT_DOC;
    let (mut float, mut hex) = (false, false);
    while c.more() {
        let (ch, next, prev) = (c.ch(), c.next(), c.prev());
        match c.st {
            OPERATOR => c.set(DEFAULT),
            NUMBER => {
                if alnum(ch) || ch == b'_' {
                    c.fwd(1);
                    continue;
                } else if ch == b'.' && next != b'.' && !float {
                    float = true;
                    c.fwd(1);
                    continue;
                } else if matches!(ch, b'-' | b'+') && ((!hex && matches!(prev, b'e' | b'E')) || matches!(prev, b'p' | b'P')) {
                    c.fwd(1);
                    continue;
                }
                c.set(DEFAULT);
            }
            IDENTIFIER if !word(ch) => {
                let set = [(1, WORD), (2, WORD + 1), (4, TYPEDEF)].iter().find(|(k, _)| lx.words.has(*k, c.word()));
                c.st = set.map_or(IDENTIFIER, |s| s.1);
                c.set(DEFAULT);
            }
            COMMENT | COMMENT_DOC if c.is("*/") => {
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            COMMENT_DOC | COMMENT_LINE_DOC
                if matches!(ch, b'@' | b'\\')
                    && !space(next)
                    && (space(prev) || if c.st == COMMENT_DOC { prev == b'*' } else { matches!(prev, b'/' | b'!') }) =>
            {
                before = c.st;
                c.set(DOC_WORD);
            }
            DOC_WORD => {
                if before == COMMENT_DOC && c.is("*/") {
                    c.st = DOC_WORD_ERROR;
                    c.fwd(1);
                    c.fwd_set(DEFAULT);
                } else if !doxygen(ch) {
                    if !space(ch) || !lx.words.has(3, c.word().get(1..).unwrap_or(&[])) {
                        c.st = DOC_WORD_ERROR;
                    }
                    c.set(before);
                }
            }
            NESTED => {
                if c.is("+/") {
                    level = level.saturating_sub(1);
                    c.fwd(1);
                    if level == 0 {
                        c.fwd_set(DEFAULT);
                    }
                } else if c.is("/+") {
                    level += 1;
                    c.fwd(1);
                }
            }
            STRING | CHARACTER if ch == b'\\' => {
                if next == b'\\' || next == if c.st == STRING { b'"' } else { b'\'' } {
                    c.fwd(1);
                }
            }
            CHARACTER if c.at_end() => c.st = STRING_EOL,
            CHARACTER if ch == b'\'' => c.fwd_set(DEFAULT),
            STRING | BACKQUOTED | RAW if ch == if c.st == BACKQUOTED { b'`' } else { b'"' } => {
                if matches!(next, b'c' | b'w' | b'd') {
                    c.fwd(1);
                }
                c.fwd_set(DEFAULT);
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let (ch, next) = (c.ch(), c.next());
            if digit(ch) || (ch == b'.' && digit(next)) {
                c.set(NUMBER);
                float = ch == b'.';
                hex = ch == b'0' && matches!(next, b'x' | b'X');
            } else if matches!(ch, b'r' | b'x' | b'q') && next == b'"' {
                c.set(RAW);
                c.fwd(1);
            } else if word(ch) || ch == b'$' {
                c.set(IDENTIFIER);
            } else if c.is("/+") {
                level += 1;
                c.set(NESTED);
                c.fwd(1);
            } else if c.is("/*") {
                c.set(if c.is("/**") || c.is("/*!") { COMMENT_DOC } else { COMMENT });
                c.fwd(1);
            } else if c.is("//") {
                let doc = (c.is("///") && !c.is("////")) || c.is("//!");
                c.set(if doc { COMMENT_LINE_DOC } else { COMMENT_LINE });
            } else if ch == b'"' {
                c.set(STRING);
            } else if ch == b'\'' {
                c.set(CHARACTER);
            } else if ch == b'`' {
                c.set(BACKQUOTED);
            } else if operator(ch) {
                c.set(OPERATOR);
                if ch == b'.' && next == b'.' {
                    c.fwd(1);
                }
            }
        }
        c.fwd(1);
    }
    c.rest(c.st);
    match c.st {
        COMMENT | COMMENT_DOC | STRING | BACKQUOTED | RAW | NESTED => State { mode: c.st, n: level, ..Default::default() },
        _ => State { n: level, ..Default::default() },
    }
}
