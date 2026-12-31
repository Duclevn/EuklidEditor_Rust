//! LexFortran.cxx (Chuan-jian Shen).

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const NUMBER: u8 = 2;
const STRING1: u8 = 3;
const STRING2: u8 = 4;
const STRING_EOL: u8 = 5;
const OPERATOR: u8 = 6;
const IDENTIFIER: u8 = 7;
const WORD: u8 = 8;
const PREPROCESSOR: u8 = 11;
const DOTTED: u8 = 12;
const LABEL: u8 = 13;
const CONTINUATION: u8 = 14;

/// The line goes on where a `&` ended the one above.
const GOES_ON: u8 = 1;
/// A string without an end stood above: the line is not seen as a new one.
const RUNS_ON: u8 = 2;

fn word(c: u8) -> bool {
    alnum(c) || matches!(c, b'_' | b'%')
}

fn directive(c: &Cx, starts: &[&str]) -> bool {
    let l = &c.line[c.i.min(c.len())..];
    c.next() == b'$' || starts.iter().any(|s| l.len() >= s.len() && l[..s.len()].eq_ignore_ascii_case(s.as_bytes()))
}

fn fresh(c: &mut Cx, fixed: bool, seen: u32) {
    let (ch, next) = (c.ch(), c.next());
    if ch == b'!' {
        c.set(if directive(c, &["!dec$", "!dir$", "!gcc$", "!ms$"]) { PREPROCESSOR } else { COMMENT });
    } else if !fixed && digit(ch) && seen == 1 {
        c.set(LABEL);
    } else if digit(ch) || (ch == b'.' && digit(next)) {
        c.set(NUMBER);
    } else if matches!(ch.to_ascii_lowercase(), b'b' | b'o' | b'z') && matches!(next, b'"' | b'\'') {
        c.set(NUMBER);
        c.fwd(1);
    } else if ch == b'.' && next.is_ascii_alphabetic() {
        c.set(DOTTED);
    } else if alnum(ch) {
        c.set(IDENTIFIER);
    } else if ch == b'"' {
        c.set(STRING2);
    } else if ch == b'\'' {
        c.set(STRING1);
    } else if operator(ch) {
        c.set(OPERATOR);
    }
}

pub(crate) fn free(lx: &Lexer, from: State, c: &mut Cx) -> State {
    line(lx, from, c, false)
}
pub(crate) fn fixed(lx: &Lexer, from: State, c: &mut Cx) -> State {
    line(lx, from, c, true)
}

fn line(lx: &Lexer, from: State, c: &mut Cx, fixed: bool) -> State {
    // `inner`: the string that a line of the fixed form goes on with.
    let mut previous = from.inner;
    let mut seen = 0;
    let mut offset = 0;
    // The top of the loop is behind.
    let mut within = false;
    if from.flag == GOES_ON {
        while space(c.ch()) {
            if c.at_end() {
                return from;
            }
            c.fwd(1);
        }
        seen = 1;
        c.set(DEFAULT);
        if c.ch() == b'&' {
            c.set(CONTINUATION);
            c.fwd(1);
        }
        c.set(from.mode);
        within = true;
    } else if from.flag == RUNS_ON {
        (offset, seen) = (from.n as usize, from.hash);
        fresh(c, fixed, seen);
        c.fwd(1);
    }
    while c.more() {
        if !within {
            seen += !blank(c.ch()) as u32;
            let column = offset + c.i;
            if fixed && !(6..72).contains(&column) {
                let ch = c.ch();
                if (column == 0 && matches!(ch, b'c' | b'C' | b'*')) || ch == b'!' {
                    let known = ["cdec$", "*dec$", "!dec$", "cdir$", "*dir$", "!dir$", "cms$", "*ms$", "!ms$", "!gcc$"];
                    c.set(if directive(c, &known) { PREPROCESSOR } else { COMMENT });
                    c.i = c.len();
                } else if column >= 72 {
                    c.set(COMMENT);
                    c.i = c.len();
                } else if column < 5 {
                    c.set(if digit(ch) { LABEL } else { DEFAULT });
                } else if !c.at_end() {
                    c.set(CONTINUATION);
                    if !space(ch) && ch != b'0' {
                        c.fwd_set(previous);
                    }
                } else {
                    c.set(DEFAULT);
                }
                c.fwd(1);
                continue;
            }
            if !fixed && c.ch() == b'&' && c.st != COMMENT {
                let mut j = 1;
                while matches!(c.at(j), b' ' | b'\t' | 11) && j < 131 {
                    j += 1;
                }
                match c.at(j) {
                    b'!' => {
                        c.set(CONTINUATION);
                        if c.next() == b'!' {
                            c.fwd_set(COMMENT);
                        }
                    }
                    b'\n' => {
                        let st = c.st;
                        c.set(CONTINUATION);
                        c.fwd_set(DEFAULT);
                        return State { mode: st, flag: GOES_ON, inner: previous, ..Default::default() };
                    }
                    _ => {}
                }
            }
        }
        within = false;
        if c.ch() == b'#' && seen == 1 {
            c.set(PREPROCESSOR);
            c.i = c.len();
        }
        let ch = c.ch();
        match c.st {
            OPERATOR | CONTINUATION => c.set(DEFAULT),
            NUMBER if !(word(ch) || matches!(ch, b'\'' | b'"' | b'.')) => c.set(DEFAULT),
            IDENTIFIER if !word(ch) || ch == b'%' => {
                let w = lowered(c.word());
                let set = (1..=3).find(|&k| lx.words.has(k, &w));
                c.st = set.map_or(IDENTIFIER, |k| WORD + k as u8 - 1);
                c.set(DEFAULT);
            }
            COMMENT | PREPROCESSOR if c.at_end() => c.set(DEFAULT),
            STRING1 | STRING2 => {
                previous = c.st;
                let quote = if c.st == STRING1 { b'\'' } else { b'"' };
                if ch == quote {
                    if c.next() == quote {
                        c.fwd(1);
                    } else {
                        c.fwd_set(DEFAULT);
                        previous = DEFAULT;
                    }
                } else if c.at_end() {
                    c.rest(STRING_EOL);
                    return State { flag: RUNS_ON, inner: previous, n: (offset + c.len() + 1) as u32, hash: seen, ..Default::default() };
                }
            }
            DOTTED if ch == b'.' => c.fwd_set(DEFAULT),
            LABEL if !digit(ch) || (fixed && offset + c.i > 4) || seen > 5 => c.set(DEFAULT),
            _ => {}
        }
        if c.st == DEFAULT {
            fresh(c, fixed, seen);
        }
        c.fwd(1);
    }
    c.rest(c.st);
    State { inner: previous, ..Default::default() }
}
