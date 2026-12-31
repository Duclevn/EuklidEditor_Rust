//! LexTeX.cxx, with the original's settings: every command has the colour of commands.

use super::*;

const COMMENT: u8 = 0;
const SPECIAL: u8 = 1;
const GROUP: u8 = 2;
const SYMBOL: u8 = 3;
const COMMAND: u8 = 4;
const TEXT: u8 = 5;

pub(crate) fn line(_: &Lexer, _: State, c: &mut Cx) -> State {
    c.st = TEXT;
    while c.more() {
        if !(c.ch().is_ascii_alphabetic() || matches!(c.ch(), b'@' | b'!' | b'?')) {
            if c.st == COMMAND {
                if c.i - c.seg == 1 {
                    if c.is("^^") {
                        c.fwd(2);
                    }
                    c.fwd_set(TEXT);
                } else {
                    c.set(COMMAND);
                }
            }
            match c.ch() {
                b'%' => {
                    c.set(SYMBOL);
                    c.fwd_set(COMMENT);
                    c.rest(COMMENT);
                    break;
                }
                b'^' if c.next() == b'^' => {
                    c.set(TEXT);
                    c.fwd_set(TEXT);
                }
                b'[' | b']' | b'=' | b'#' | b'(' | b')' | b'<' | b'>' | b'"' => c.set(SPECIAL),
                b'{' | b'}' | b'$' => c.set(GROUP),
                b'~' | b'^' | b'_' | b'&' | b'-' | b'+' | b'`' | b'/' | b'|' => c.set(SYMBOL),
                b'\\' => c.set(COMMAND),
                _ => c.set(TEXT),
            }
        } else if c.st != COMMAND {
            c.set(TEXT);
        }
        c.fwd(1);
    }
    State::default()
}
