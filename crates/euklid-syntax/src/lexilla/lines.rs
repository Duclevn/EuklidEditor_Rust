//! Languages whose lexers look at a line as a whole. From LexProps.cxx, LexDiff.cxx, LexMake.cxx, LexYAML.cxx, LexPO.cxx.

use super::*;

pub(crate) fn props(_: &Lexer, _: State, c: &mut Cx) -> State {
    let l = c.line;
    let i = l.iter().position(|&b| !space(b)).unwrap_or(l.len());
    match l.get(i) {
        None => {}
        Some(b'#' | b'!' | b';') => c.rest(1),
        Some(b'[') => c.rest(2),
        Some(b'@') => c.to(i + 1, 4),
        Some(_) => {
            if let Some(p) = l[i..].iter().position(|&b| b == b'=' || b == b':') {
                c.to(i + p, 5);
                c.to(i + p + 1, 3);
            }
        }
    }
    State::default()
}

pub(crate) fn diff(_: &Lexer, _: State, c: &mut Cx) -> State {
    let l = c.line;
    let on = |s: &str| l.starts_with(s.as_bytes());
    let third = l.get(3).copied().unwrap_or(b'\n');
    // atoi of what follows, and no path in the line: "--- 12,14 ----"
    let place = || {
        let t = l.get(4..).unwrap_or(&[]);
        let t = &t[t.iter().position(|&b| !space(b)).unwrap_or(t.len())..];
        let t = t.strip_prefix(b"-").or(t.strip_prefix(b"+")).unwrap_or(t);
        t.iter().take_while(|b| b.is_ascii_digit()).any(|&b| b != b'0') && !l.contains(&b'/')
    };
    let first = l.first().copied().unwrap_or(0);
    let style = if on("diff ") || on("Index: ") {
        2
    } else if on("---") && third != b'-' {
        match third {
            b' ' if place() => 4,
            b'\r' | b'\n' if l.len() > 3 => 4,
            b' ' => 3,
            _ => 5,
        }
    } else if on("+++ ") {
        if place() { 4 } else { 3 }
    } else if on("====") {
        3
    } else if on("***") {
        if third == b' ' && place() || third == b'*' { 4 } else { 3 }
    } else if on("? ") {
        3
    } else if first == b'@' || first.is_ascii_digit() {
        4
    } else if on("++") {
        8
    } else if on("+-") {
        9
    } else if on("-+") {
        10
    } else if on("--") {
        11
    } else {
        match first {
            b'-' | b'<' => 5,
            b'+' | b'>' => 6,
            b'!' => 7,
            b' ' => 0,
            _ => 1,
        }
    };
    c.rest(style);
    keep(style)
}

pub(crate) fn make(_: &Lexer, _: State, c: &mut Cx) -> State {
    let l = c.line;
    let mut i = l.iter().position(|&b| !space(b)).unwrap_or(l.len());
    let command = l.first() == Some(&b'\t');
    match l.get(i) {
        Some(b'#') => {
            c.rest(1);
            return State::default();
        }
        Some(b'!') => {
            c.rest(2);
            return State::default();
        }
        _ => {}
    }
    let (mut st, mut special, mut vars, mut before, mut solid) = (0u8, false, 0i32, 0u8, None);
    while i < l.len() {
        let b = l[i];
        if b == b'#' && !command && vars == 0 && before != b'\\' {
            c.to(i, st);
            c.rest(1);
            return State::default();
        } else if l[i..].starts_with(b"$(") {
            c.to(i, st);
            st = 3;
            vars += 1;
        } else if st == 3 && b == b')' {
            vars -= 1;
            if vars == 0 {
                c.to(i + 1, st);
                st = 0;
            }
        }
        if !special && !command && (b == b':' || b == b'=') {
            let at_once = b == b':' && l.get(i + 1) == Some(&b'=');
            if let Some(p) = solid {
                c.to(p + 1, if b == b':' && !at_once { 5 } else { 3 });
            }
            c.to(i, 0);
            c.to(i + 1 + at_once as usize, 4);
            special = true;
            st = 0;
        }
        if !space(b) {
            solid = Some(i);
        }
        before = b;
        i += 1;
    }
    c.rest(if st == 3 { 9 } else { 0 });
    State::default()
}

const TEXT_PARENT: u8 = 1;
const TEXT: u8 = 2;

pub(crate) fn yaml(lx: &Lexer, from: State, c: &mut Cx) -> State {
    let l = c.line;
    let get = |i: usize| l.get(i).copied().unwrap_or(b'\n');
    let indent = l.iter().take_while(|&&b| b == b' ').count();
    if (from.mode == TEXT || from.mode == TEXT_PARENT) && (indent as u32 > from.n || l.iter().all(|&b| b == b'\r')) {
        c.rest(7);
        return State { mode: TEXT, n: from.n, ..Default::default() };
    }
    let plain = State::default();
    let parent = State { mode: TEXT_PARENT, n: indent as u32, ..Default::default() };
    if l.starts_with(b"---") || l.starts_with(b"...") {
        c.rest(6);
        return plain;
    }
    let mut i = indent;
    if get(i) == b'\t' {
        c.rest(8);
        return plain;
    }
    if get(i) == b'#' {
        c.rest(1);
        return plain;
    }
    let mut quoted = false;
    while i < l.len() {
        let b = l[i];
        if b == b'\'' || b == b'"' {
            quoted = !quoted;
        } else if b == b'#' && i > 0 && space(l[i - 1]) && !quoted {
            c.to(i, 0);
            c.rest(1);
            return plain;
        } else if b == b':' && !quoted && matches!(get(i + 1), b' ' | b'\t' | b'\n' | b'\r') {
            c.to(i, 2);
            c.to(i + 1, 9);
            i += 1;
            while i < l.len() && space(l[i]) {
                i += 1;
            }
            // What trails behind the value is cut off.
            let end = l.iter().rposition(|&b| !space(b)).map_or(0, |p| p + 1).max(i);
            let v = |i: usize| if i < end { l[i] } else { 0 };
            if v(i) == b'|' || v(i) == b'>' {
                i += 1;
                if v(i) == b'+' || v(i) == b'-' {
                    i += 1;
                }
                while i < end && space(l[i]) {
                    i += 1;
                }
                return match v(i) {
                    0 => parent,
                    b'#' => {
                        c.to(i, 0);
                        c.rest(1);
                        parent
                    }
                    _ => {
                        c.rest(8);
                        plain
                    }
                };
            } else if v(i) == b'#' {
                c.to(i, 0);
                c.rest(1);
                return plain;
            }
            let mut comment = i;
            quoted = false;
            while comment < l.len() {
                let b = v(comment);
                if b == b'\'' || b == b'"' {
                    quoted = !quoted;
                }
                if b == b'#' && space(v(comment - 1)) && !quoted {
                    break;
                }
                comment += 1;
            }
            let value = &l[i.min(l.len())..comment.min(l.len())];
            let kind = if matches!(v(i), b'&' | b'*') {
                5
            } else if lx.words.has(1, trim(&value[..value.len().min(end - i)])) {
                3
            } else if !value.is_empty() && l[i..comment.min(end)].iter().all(|b| b.is_ascii_digit() || b"-., ".contains(b)) && end > i {
                4
            } else {
                0
            };
            c.to(comment, kind);
            c.rest(1);
            return plain;
        }
        i += 1;
    }
    plain
}

fn trim(w: &[u8]) -> &[u8] {
    &w[..w.iter().rposition(|&b| b != b' ').map_or(0, |p| p + 1)]
}

pub(crate) fn po(_: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let mut now = from.flag;
    let mut escaped = false;
    let mut first = true;
    while c.more() {
        match c.st {
            1 | 8 | 9 | 10 | 11 => {
                if c.at_end() {
                    c.set(0);
                } else if c.st == 11 && c.is("fuzzy") {
                    c.st = 8;
                }
            }
            2 | 4 | 6 if space(c.ch()) => c.set(0),
            3 | 5 | 7 => {
                if c.at_end() {
                    c.st = match c.st {
                        3 => 12,
                        5 => 13,
                        _ => 14,
                    };
                    c.set(0);
                    escaped = false;
                } else if escaped {
                    escaped = false;
                } else if c.ch() == b'\\' {
                    escaped = true;
                } else if c.ch() == b'"' {
                    c.fwd_set(0);
                }
            }
            15 if c.at_end() => c.set(0),
            _ => {}
        }
        if c.st == 0 {
            let start = first;
            if start {
                if now == 1 {
                    now = 0;
                }
                while !c.at_end() && space(c.ch()) {
                    c.fwd(1);
                }
            }
            if start && c.ch() == b'#' {
                c.set(match c.next() {
                    b'.' => 9,
                    b':' => 10,
                    b',' => 11,
                    _ => 1,
                });
            } else if start && c.is("msgid") {
                c.set(2);
            } else if start && c.is("msgstr") {
                c.set(4);
            } else if start && c.is("msgctxt") {
                c.set(6);
            } else if c.ch() == b'"' {
                c.set(match now {
                    6 | 7 => 7,
                    2 | 3 => 3,
                    4 | 5 => 5,
                    _ => 15,
                });
            } else if !space(c.ch()) && !c.at_end() {
                c.set(15);
            }
            if c.st != 0 {
                now = c.st;
            }
        }
        first = false;
        c.fwd(1);
    }
    c.set(c.st);
    c.net = now as i32;
    State { mode: 0, flag: now, ..Default::default() }
}
