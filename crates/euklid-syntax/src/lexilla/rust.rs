//! LexRust.cxx (written by the Rust developers).

use super::*;

const BLOCK: u8 = 1;
const LINE: u8 = 2;
const BLOCK_DOC: u8 = 3;
const LINE_DOC: u8 = 4;
const NUMBER: u8 = 5;
const WORD: u8 = 6;
const STRING: u8 = 13;
const RAW: u8 = 14;
const CHARACTER: u8 = 15;
const OPERATOR: u8 = 16;
const IDENTIFIER: u8 = 17;
const LIFETIME: u8 = 18;
const MACRO: u8 = 19;
const ERROR: u8 = 20;
const BYTES: u8 = 21;
const RAW_BYTES: u8 = 22;
const BYTE: u8 = 23;
const C_STRING: u8 = 24;
const RAW_C: u8 = 25;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'_'
}
fn starts(c: u8) -> bool {
    word(c) && !digit(c)
}

/// What was passed gets a colour.
fn done(c: &mut Cx, style: u8) {
    c.to(c.i, style);
}

fn digits(c: &mut Cx, base: u32) -> bool {
    let from = c.i;
    while (c.ch() as char).is_digit(base) || c.ch() == b'_' {
        c.i += 1;
    }
    from != c.i
}

fn number(c: &mut Cx) {
    let mut base = 10;
    if c.ch() == b'0' {
        base = match c.next() {
            b'x' => 16,
            b'b' => 2,
            b'o' => 8,
            _ => 10,
        };
        if base != 10 {
            c.i += 2;
        }
    }
    let mut error = !digits(c, base);
    if matches!(c.ch(), b'u' | b'i') {
        c.i += 1;
        match ["8", "16", "32", "64", "128", "size"].iter().find(|s| c.is(s)) {
            Some(s) => c.i += s.len(),
            None => error = true,
        }
    } else if !error {
        if c.ch() == b'.' && !(starts(c.next()) || c.next() == b'.') {
            error |= base != 10;
            c.i += 1;
            digits(c, 10);
        }
        if matches!(c.ch(), b'e' | b'E') {
            error |= base != 10;
            c.i += 1;
            if matches!(c.ch(), b'-' | b'+') {
                c.i += 1;
            }
            error |= !digits(c, 10);
        }
        if c.ch() == b'f' {
            error |= base != 10;
            c.i += 1;
            if c.is("32") || c.is("64") {
                c.i += 2;
            } else {
                error = true;
            }
        }
    }
    done(c, if error { ERROR } else { NUMBER });
}

fn hex(c: &mut Cx, mut n: i32, stop: bool) -> bool {
    while c.ch().is_ascii_hexdigit() {
        n -= 1;
        c.i += 1;
        if n == 0 && stop {
            return true;
        }
    }
    n == 0
}
/// `{1F600}`
fn braced(c: &mut Cx) -> bool {
    let mut n = 0;
    loop {
        c.i += 1;
        if !c.ch().is_ascii_hexdigit() {
            break;
        }
        n += 1;
        if n > 6 {
            break;
        }
    }
    let ok = n > 0 && c.ch() == b'}';
    c.i += ok as usize;
    ok
}

fn character(c: &mut Cx, ascii: bool) {
    c.i += 1;
    let mut lifetime = !ascii && starts(c.ch());
    let mut valid = true;
    let mut first = true;
    loop {
        match c.ch() {
            b'\\' => {
                match c.next() {
                    b'n' | b'r' | b't' | b'\\' | b'\'' | b'"' | b'0' => c.i += 2,
                    b'x' => {
                        c.i += 2;
                        valid = hex(c, 2, false);
                    }
                    b'u' if !ascii => {
                        c.i += 2;
                        valid = if c.ch() == b'{' { braced(c) } else { hex(c, 4, false) };
                    }
                    b'U' if !ascii => {
                        c.i += 2;
                        valid = hex(c, 8, false);
                    }
                    _ => valid = false,
                }
                break;
            }
            b'\'' => {
                valid = !first;
                break;
            }
            b'\t' | b'\n' | b'\r' | 0 => {
                valid = false;
                break;
            }
            ch if ascii && ch >= 0x80 => {
                valid = false;
                break;
            }
            ch if !word(ch) && !first => break,
            _ => c.i += 1,
        }
        first = false;
    }
    if c.ch() == b'\'' {
        lifetime = false;
    } else {
        valid = false;
    }
    if lifetime {
        done(c, LIFETIME);
    } else if valid {
        c.i += 1;
        done(c, if ascii { BYTE } else { CHARACTER });
    } else {
        done(c, ERROR);
    }
}

/// The rest of a string; true when it goes on in the next line.
fn string(c: &mut Cx, style: u8) -> bool {
    loop {
        match c.ch() {
            b'"' => {
                c.i += 1;
                break;
            }
            b'\n' if c.at_end() => {
                done(c, style);
                return true;
            }
            b'\\' => {
                let wide = style != BYTES;
                let ok = match c.next() {
                    b'n' | b'r' | b't' | b'\\' | b'\'' | b'"' | b'0' => {
                        c.i += 2;
                        true
                    }
                    b'\n' => {
                        c.i += 1;
                        true
                    }
                    b'x' => {
                        c.i += 2;
                        hex(c, 2, true)
                    }
                    b'u' if wide => {
                        c.i += 2;
                        if c.ch() == b'{' { braced(c) } else { hex(c, 4, true) }
                    }
                    b'U' if wide => {
                        c.i += 2;
                        hex(c, 8, true)
                    }
                    _ => {
                        c.i += 1;
                        false
                    }
                };
                if !ok {
                    break;
                }
            }
            ch if style == BYTES && ch >= 0x80 => break,
            _ => c.i += 1,
        }
    }
    done(c, style);
    false
}

/// The rest of a raw string with so many `#` after it.
fn raw(c: &mut Cx, style: u8, hashes: u32) -> bool {
    loop {
        if c.at_end() {
            done(c, style);
            return true;
        }
        let ch = c.ch();
        if style == RAW_BYTES && ch >= 0x80 {
            break;
        }
        c.i += 1;
        if ch == b'"' {
            let mut n = 0;
            while c.ch() == b'#' && n < hashes {
                n += 1;
                c.i += 1;
            }
            if n == hashes {
                break;
            }
        }
    }
    done(c, style);
    false
}

/// The rest of a block comment; how deep it still is at the line's end.
fn block(c: &mut Cx, style: u8, mut level: u32) -> u32 {
    while !c.at_end() {
        if c.is("*/") {
            c.i += 2;
            level -= 1;
            if level == 0 {
                break;
            }
        } else if c.is("/*") {
            c.i += 2;
            level += 1;
        } else {
            c.i += 1;
        }
    }
    done(c, style);
    level
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    // `flag`: the first line is behind.
    let on = |mode: u8, n: u32| State { mode, flag: 1, n, ..Default::default() };
    let open = match from.mode {
        BLOCK | BLOCK_DOC => {
            let level = block(c, from.mode, from.n);
            if level > 0 {
                return on(from.mode, level);
            }
            false
        }
        STRING | BYTES => string(c, from.mode),
        // As there: a C string that goes on over lines has no escapes then.
        RAW | RAW_BYTES | RAW_C | C_STRING => raw(c, from.mode, from.n),
        _ => false,
    };
    if open {
        return on(from.mode, from.n);
    }
    while !c.at_end() {
        let (ch, next, next2) = (c.ch(), c.next(), c.at(2));
        if from.flag == 0 && c.i == 0 && ch == b'#' && next == b'!' && next2 != b'[' {
            c.rest(LINE);
            break;
        } else if space(ch) {
            c.i += 1;
            done(c, 0);
        } else if ch == b'/' && next == b'/' {
            let doc = next2 == b'!' || (next2 == b'/' && c.at(3) != b'/');
            c.rest(if doc { LINE_DOC } else { LINE });
            break;
        } else if ch == b'/' && next == b'*' {
            let doc = next2 == b'!' || (next2 == b'*' && !matches!(c.at(3), b'*' | b'/'));
            let style = if doc { BLOCK_DOC } else { BLOCK };
            c.i += 2;
            let level = block(c, style, 1);
            if level > 0 {
                return on(style, level);
            }
        } else if ch == b'r' && next == b'#' && starts(next2) {
            c.i += 2;
            let from = c.i;
            while word(c.ch()) {
                c.i += 1;
            }
            let wrong = matches!(&c.line[from..c.i], b"crate" | b"self" | b"super" | b"Self");
            done(c, if wrong { ERROR } else { IDENTIFIER });
        } else if (ch == b'r' && matches!(next, b'#' | b'"')) || (matches!(ch, b'b' | b'c') && next == b'r' && matches!(next2, b'#' | b'"')) {
            let style = match ch {
                b'r' => RAW,
                b'b' => RAW_BYTES,
                _ => RAW_C,
            };
            c.i += if ch == b'r' { 1 } else { 2 };
            let mut hashes = 0;
            while c.ch() == b'#' {
                hashes += 1;
                c.i += 1;
            }
            if c.ch() != b'"' {
                done(c, ERROR);
            } else {
                c.i += 1;
                if raw(c, style, hashes) {
                    return on(style, hashes);
                }
            }
        } else if ch == b'"' || (matches!(ch, b'b' | b'c') && next == b'"') {
            let style = match ch {
                b'b' => BYTES,
                b'c' => C_STRING,
                _ => STRING,
            };
            c.i += if ch == b'"' { 1 } else { 2 };
            if string(c, style) {
                return on(style, 0);
            }
        } else if ch == b'b' && next == b'\'' {
            c.i += 1;
            character(c, true);
        } else if starts(ch) {
            let from = c.i;
            while word(c.ch()) {
                c.i += 1;
            }
            if c.ch() == b'!' {
                c.i += 1;
                done(c, MACRO);
            } else {
                let w = &c.line[from..c.i];
                let set = (1..=6).find(|&k| lx.words.has(k, w));
                done(c, set.map_or(IDENTIFIER, |k| WORD + k as u8 - 1));
            }
        } else if digit(ch) {
            number(c);
        } else if ch == b'\'' {
            character(c, false);
        } else {
            c.i += 1;
            done(c, if b";,(){}[]@#~+*/^%.:!<>=-&|$?".contains(&ch) { OPERATOR } else { ERROR });
        }
    }
    on(0, 0)
}
