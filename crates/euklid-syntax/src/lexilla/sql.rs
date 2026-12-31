//! LexSQL.cxx, with the original's settings.

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const COMMENT_LINE: u8 = 2;
const COMMENT_DOC: u8 = 3;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const CHARACTER: u8 = 7;
const SQLPLUS: u8 = 8;
const PROMPT: u8 = 9;
const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const SQLPLUS_COMMENT: u8 = 13;
const WORD2: u8 = 16;
const DOC_WORD: u8 = 17;
const DOC_WORD_ERROR: u8 = 18;
const USER1: u8 = 19;
const QUOTED: u8 = 24;

fn doxygen(c: u8) -> bool {
    c.is_ascii_lowercase() || b"$@\\&<>#{}[]".contains(&c)
}

/// `exec~ute` stands for exec, execu, execut and execute; one letter alone is none of them.
fn abbreviated(lx: &Lexer, w: &[u8]) -> bool {
    lx.words.all(4).any(|k| {
        let (short, rest) = k.split_once('~').unwrap_or((k, ""));
        let r = w.strip_prefix(short.as_bytes());
        r.is_some_and(|r| (w.len() > 1 || k.len() == 1) && rest.as_bytes().starts_with(r))
    })
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut quote = from.flag;
    while c.more() {
        match c.st {
            OPERATOR => c.set(DEFAULT),
            NUMBER => {
                let (ch, prev) = (c.ch(), c.prev());
                if !(digit(ch) || matches!(ch, b'e' | b'E' | b'.') || (matches!(ch, b'-' | b'+') && matches!(prev, b'e' | b'E'))) {
                    c.set(DEFAULT);
                }
            }
            IDENTIFIER if !(alnum(c.ch()) || c.ch() == b'_') => {
                let mut next = DEFAULT;
                let w = lowered(c.word());
                if lx.words.has(1, &w) {
                    c.st = WORD;
                } else if lx.words.has(2, &w) {
                    c.st = WORD2;
                } else if abbreviated(lx, &w) {
                    c.st = SQLPLUS;
                    if w.starts_with(b"rem") {
                        next = SQLPLUS_COMMENT;
                    } else if w.starts_with(b"pro") {
                        next = PROMPT;
                    }
                } else if lx.words.has(5, &w) {
                    c.st = USER1;
                }
                c.set(next);
            }
            COMMENT | COMMENT_DOC if c.is("*/") => {
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            COMMENT_DOC if matches!(c.ch(), b'@' | b'\\') && (space(c.prev()) || c.prev() == b'*') && !space(c.next()) => c.set(DOC_WORD),
            DOC_WORD => {
                if c.is("*/") {
                    c.st = DOC_WORD_ERROR;
                    c.fwd(1);
                    c.fwd_set(DEFAULT);
                } else if !doxygen(c.ch()) {
                    let w = lowered(c.word());
                    if !space(c.ch()) || !lx.words.has(3, w.get(1..).unwrap_or(&[])) {
                        c.st = DOC_WORD_ERROR;
                    }
                    c.set(COMMENT_DOC);
                }
            }
            CHARACTER | STRING => {
                let q = if c.st == CHARACTER { b'\'' } else { b'"' };
                if c.ch() == q {
                    if c.next() == q {
                        c.fwd(1);
                    } else {
                        c.fwd_set(DEFAULT);
                    }
                }
            }
            QUOTED if c.ch() == quote && c.next() == b'\'' => {
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let (ch, next) = (c.ch(), c.next());
            if matches!(ch, b'q' | b'Q') && next == b'\'' {
                c.set(QUOTED);
                c.fwd(1);
                quote = match c.next() {
                    b'<' => b'>',
                    b'(' => b')',
                    b'{' => b'}',
                    b'[' => b']',
                    q => q,
                };
            } else if digit(ch) || (ch == b'.' && digit(next)) || (matches!(ch, b'-' | b'+') && digit(next) && !digit(c.prev())) {
                c.set(NUMBER);
            } else if ch.is_ascii_alphabetic() || ch == b'_' {
                c.set(IDENTIFIER);
            } else if c.is("/*") {
                c.set(if c.is("/**") || c.is("/*!") { COMMENT_DOC } else { COMMENT });
                c.fwd(1);
            } else if c.is("--") {
                c.set(COMMENT_LINE);
            } else if ch == b'\'' {
                c.set(CHARACTER);
            } else if ch == b'"' {
                c.set(STRING);
            } else if operator(ch) {
                c.set(OPERATOR);
            }
        }
        c.fwd(1);
    }
    c.rest(c.st);
    match c.st {
        COMMENT | COMMENT_DOC | CHARACTER | STRING => keep(c.st),
        QUOTED => State { mode: QUOTED, flag: quote, ..Default::default() },
        _ => State::default(),
    }
}
