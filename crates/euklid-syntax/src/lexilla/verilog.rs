//! LexVerilog.cxx (Avi Yegudin, based on LexCPP). Which parts an `ifdef leaves out has no colour of its own in the original,
//! so it is not followed here.

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const COMMENT_LINE: u8 = 2;
const BANG: u8 = 3;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const WORD2: u8 = 7;
const WORD3: u8 = 8;
const PREPROCESSOR: u8 = 9;
const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const STRING_EOL: u8 = 12;
const USER: u8 = 19;
const PORT: u8 = 24;

/// What the names of a line are: of ports after `input`, `output` and `inout` up to the `;`, of a connection after a point.
const OTHER: u8 = 0;
const DOT: u8 = 1;
const PORTS: u8 = 2;
/// In `flag`, beside those.
const PROTECTED: u8 = 4;
/// The line above ended with a backslash: its state goes on, and the first letter is passed over.
const GOES_ON: u8 = 8;

fn word(c: u8) -> bool {
    alnum(c) || matches!(c, b'_' | b'\'' | b'$')
}
fn starts(c: u8) -> bool {
    alnum(c) || matches!(c, b'_' | b'$')
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut names = from.flag & 3;
    let mut protected = from.flag & PROTECTED != 0;
    let mut escaped = false;
    if from.flag & GOES_ON != 0 {
        c.fwd(1);
    } else if matches!(c.st, PREPROCESSOR | COMMENT_LINE | BANG) {
        c.st = DEFAULT;
    }
    while c.more() {
        let ch = c.ch();
        if c.at_end() {
            escaped = false;
        }
        if ch == b'\\' && c.next() == b'\n' {
            c.rest(c.st);
            return State { mode: c.st, flag: names | GOES_ON | if protected { PROTECTED } else { 0 }, ..Default::default() };
        }
        match c.st {
            OPERATOR => c.set(DEFAULT),
            NUMBER if !(word(ch) || ch == b'?') => c.set(DEFAULT),
            IDENTIFIER if !escaped && !word(ch) => {
                let w = c.word();
                if matches!(w, b"input" | b"output" | b"inout") {
                    names = PORTS;
                }
                c.st = if names != OTHER {
                    if names == DOT {
                        names = OTHER;
                    }
                    PORT
                } else {
                    let set = [(1, WORD), (2, WORD2), (3, WORD3), (4, USER)].iter().find(|(k, _)| lx.words.has(*k, w));
                    set.map_or(IDENTIFIER, |s| s.1)
                };
                c.set(DEFAULT);
            }
            PREPROCESSOR if !word(ch) => c.set(DEFAULT),
            COMMENT if c.is("*/") => {
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            STRING => {
                if ch == b'\\' {
                    if matches!(c.next(), b'"' | b'\'' | b'\\') {
                        c.fwd(1);
                    }
                } else if ch == b'"' {
                    c.fwd_set(DEFAULT);
                } else if c.at_end() {
                    c.st = STRING_EOL;
                    c.set(DEFAULT);
                    break;
                }
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let ch = c.ch();
            if ch == b'`' {
                c.set(PREPROCESSOR);
                c.fwd(1);
                while blank(c.ch()) {
                    c.fwd(1);
                }
                if c.at_end() {
                    c.set(DEFAULT);
                } else if c.is("protected") {
                    protected = true;
                } else if c.is("endprotected") {
                    protected = false;
                }
            } else if !protected {
                if digit(ch) || ch == b'\'' || (ch == b'.' && digit(c.next())) {
                    c.set(NUMBER);
                } else if starts(ch) {
                    c.set(IDENTIFIER);
                } else if c.is("/*") {
                    c.set(COMMENT);
                    c.fwd(1);
                } else if c.is("//") {
                    c.set(if c.is("//!") { BANG } else { COMMENT_LINE });
                } else if ch == b'"' {
                    c.set(STRING);
                } else if ch == b'\\' {
                    escaped = true;
                    c.set(IDENTIFIER);
                } else if operator(ch) || matches!(ch, b'@' | b'#') {
                    c.set(OPERATOR);
                    if ch == b'.' {
                        names = DOT;
                    } else if ch == b';' {
                        names = OTHER;
                    }
                }
            }
        }
        if escaped && space(c.ch()) {
            escaped = false;
        }
        c.fwd(1);
    }
    c.rest(c.st);
    let mode = if c.st == COMMENT { COMMENT } else { DEFAULT };
    State { mode, flag: names | if protected { PROTECTED } else { 0 }, ..Default::default() }
}
