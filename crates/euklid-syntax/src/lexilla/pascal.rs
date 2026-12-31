//! LexPascal.cxx (Laurent le Tynevez, Simon Steele, Scott Price, Marko Njezic).

use super::*;

const DEFAULT: u8 = 0;
const IDENTIFIER: u8 = 1;
const COMMENT: u8 = 2;
const COMMENT2: u8 = 3;
const COMMENT_LINE: u8 = 4;
const PREPROCESSOR: u8 = 5;
const PREPROCESSOR2: u8 = 6;
const NUMBER: u8 = 7;
const HEX: u8 = 8;
const WORD: u8 = 9;
const STRING: u8 = 10;
const STRING_EOL: u8 = 11;
const CHARACTER: u8 = 12;
const OPERATOR: u8 = 13;
const ASM: u8 = 14;
const MULTILINE: u8 = 15;

const IN_ASM: u8 = 1;
const IN_PROPERTY: u8 = 2;
const IN_EXPORT: u8 = 4;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'_'
}

fn classify(lx: &Lexer, c: &mut Cx, at: &mut u8) {
    let w = lowered(c.word());
    if lx.words.has(1, &w) {
        if *at & IN_ASM != 0 {
            if w == b"end" && c.at(-4) != b'@' {
                *at &= !IN_ASM;
                c.st = WORD;
            } else {
                c.st = ASM;
            }
        } else {
            let plain = match &w[..] {
                b"asm" => {
                    *at |= IN_ASM;
                    false
                }
                b"property" => {
                    *at |= IN_PROPERTY;
                    false
                }
                b"exports" => {
                    *at |= IN_EXPORT;
                    false
                }
                b"index" => *at & (IN_PROPERTY | IN_EXPORT) == 0,
                b"name" => *at & IN_EXPORT == 0,
                b"read" | b"write" | b"default" | b"nodefault" | b"stored" | b"implements" | b"readonly" | b"writeonly" | b"add"
                | b"remove" => *at & IN_PROPERTY == 0,
                _ => false,
            };
            if !plain {
                c.st = WORD;
            }
        }
    } else if *at & IN_ASM != 0 {
        c.st = ASM;
    }
    c.set(DEFAULT);
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut at = from.flag;
    let mut quotes = from.n as usize;
    let mut indent = true;
    while c.more() {
        let ch = c.ch();
        match c.st {
            NUMBER => {
                if !(digit(ch) || b".-+eE".contains(&ch))
                    || (ch == b'.' && c.next() == b'.')
                    || (matches!(ch, b'-' | b'+') && !matches!(c.prev(), b'e' | b'E'))
                {
                    c.set(DEFAULT);
                }
            }
            IDENTIFIER if !word(ch) => classify(lx, c, &mut at),
            HEX if !ch.is_ascii_hexdigit() => c.set(DEFAULT),
            COMMENT | PREPROCESSOR if ch == b'}' => c.fwd_set(DEFAULT),
            COMMENT2 | PREPROCESSOR2 if c.is("*)") => {
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            STRING => {
                if c.at_end() {
                    c.st = STRING_EOL;
                } else if c.is("''") {
                    c.fwd(1);
                } else if ch == b'\'' {
                    c.fwd_set(DEFAULT);
                }
            }
            MULTILINE if indent => {
                indent = blank(ch);
                if c.is("'''") {
                    let n = c.line[c.i..].iter().take_while(|&&c| c == b'\'').count();
                    if n >= quotes {
                        c.fwd(quotes);
                        c.set(DEFAULT);
                    }
                }
            }
            CHARACTER if !ch.is_ascii_hexdigit() && ch != b'$' => c.set(DEFAULT),
            OPERATOR => {
                if c.prev() == b';' {
                    at &= !(IN_PROPERTY | IN_EXPORT);
                }
                c.set(DEFAULT);
            }
            ASM => c.set(DEFAULT),
            _ => {}
        }
        if c.st == DEFAULT {
            let ch = c.ch();
            let asm = at & IN_ASM != 0;
            if digit(ch) && !asm {
                c.set(NUMBER);
            } else if word(ch) && !digit(ch) {
                c.set(IDENTIFIER);
            } else if ch == b'$' && !asm {
                c.set(HEX);
            } else if c.is("{$") {
                c.set(PREPROCESSOR);
            } else if ch == b'{' {
                c.set(COMMENT);
            } else if c.is("(*$") {
                c.set(PREPROCESSOR2);
            } else if c.is("(*") {
                c.set(COMMENT2);
                c.fwd(1);
            } else if c.is("//") {
                c.set(COMMENT_LINE);
            } else if ch == b'\'' {
                let n = c.line[c.i..].iter().take_while(|&&c| c == b'\'').count();
                if n >= 3 && n % 2 == 1 && c.i + n == c.len() {
                    quotes = n;
                    c.set(MULTILINE);
                    c.fwd(n);
                } else {
                    c.set(STRING);
                }
            } else if ch == b'#' {
                c.set(CHARACTER);
            } else if b"#$&'()*+,-./:;<=>@[]^{}".contains(&ch) && !asm {
                c.set(OPERATOR);
            } else if asm {
                c.set(ASM);
            }
        }
        c.fwd(1);
    }
    c.rest(c.st);
    let mode = if matches!(c.st, COMMENT | COMMENT2 | PREPROCESSOR | PREPROCESSOR2 | MULTILINE) { c.st } else { DEFAULT };
    State { mode, flag: at, n: if mode == MULTILINE { quotes as u32 } else { 0 }, ..Default::default() }
}
