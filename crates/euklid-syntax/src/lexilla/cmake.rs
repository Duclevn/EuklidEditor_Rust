//! From LexCmake.cxx (Cristian Adam).

use super::*;

fn is_word(c: u8) -> bool {
    c == b'.' || c == b'_' || alnum(c)
}

fn kind(lx: &Lexer, w: &[u8]) -> u8 {
    let low = lowered(w);
    match &low[..] {
        b"macro" | b"endmacro" => return 12,
        b"if" | b"endif" | b"elseif" | b"else" => return 11,
        b"while" | b"endwhile" => return 9,
        b"foreach" | b"endforeach" => return 10,
        _ => {}
    }
    if lx.words.has(1, &low) {
        5
    } else if lx.words.has(2, w) {
        6
    } else if w.len() > 3 && w[1] == b'{' && w.ends_with(b"}") {
        7
    } else if !w.is_empty() && w.iter().all(|b| b.is_ascii_digit()) {
        14
    } else {
        0
    }
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    let mut st = from.mode;
    // A name after '$' in a string, and one in braces.
    let (mut bare, mut braced) = (false, false);
    for i in 0..=c.len() {
        let (ch, next) = (c.get(i as isize), c.get(i as isize + 1));
        match st {
            0 => {
                let opens = match ch {
                    b'#' => 1,
                    b'"' => 2,
                    b'\'' => 4,
                    b'`' => 3,
                    b'$' => 7,
                    _ if is_word(ch) => 7,
                    _ => 0,
                };
                if opens != 0 {
                    c.to(i, 0);
                    st = opens;
                    if opens == 7 {
                        if digit(ch) && matches!(next, b'\t' | b' ' | b'\r' | b'\n') {
                            c.to(i + 1, 14);
                        }
                    } else {
                        (bare, braced) = (false, false);
                    }
                }
            }
            1 if ch == b'\n' => {
                if i > 0 && c.line[i - 1] == b'\\' {
                    c.to(i - 1, 1);
                } else {
                    c.to(i, 1);
                    st = 0;
                }
            }
            2..=4 => {
                if !(c.get(i as isize - 1) == b'\\' && c.get(i as isize - 2) == b'$') {
                    let quote = b"\"`'"[st as usize - 2];
                    if ch == quote {
                        c.to(i + 1, st);
                        st = 0;
                    } else if next == b'\n' && i < c.len() {
                        // Only a backslash at its end takes a string over the line.
                        let on = c.line[..=i].iter().rev().find(|b| !matches!(b, b'\t' | b' ')) == Some(&b'\\');
                        c.to(i + 1, st);
                        if !on {
                            st = 0;
                        }
                    }
                }
            }
            7 => {
                if ch == b'$' || (ch == b'\\' && matches!(next, b'n' | b'r' | b't')) {
                    st = 0;
                } else if (is_word(ch) && !is_word(next) && next != b'}') || ch == b'}' {
                    let k = kind(lx, &c.line[c.seg.min(i)..(i + 1).min(c.len())]);
                    c.to(i + 1, k);
                    st = 0;
                } else if !is_word(ch) && ch != b'{' {
                    if kind(lx, &c.line[c.seg.min(i)..i]) == 14 {
                        c.to(i, 14);
                    }
                    st = match ch {
                        b'"' => 2,
                        b'`' => 3,
                        b'\'' => 4,
                        b'#' => 1,
                        _ => 0,
                    };
                    if matches!(st, 2..=4) {
                        (bare, braced) = (false, false);
                    }
                }
            }
            _ => {}
        }
        if matches!(st, 2..=4) {
            let mut skip = false;
            if bare && ch == b'$' {
                bare = false;
                skip = true;
            } else if bare && ch == b'\\' && matches!(next, b'n' | b'r' | b't' | b'"' | b'`' | b'\'') {
                c.to(i + 2, 13);
                bare = false;
            } else if bare && !is_word(next) {
                if kind(lx, &c.line[c.seg.min(i)..(i + 1).min(c.len())]) == 7 {
                    c.to(i + 1, 13);
                }
                bare = false;
            } else if braced && next == b'}' {
                c.to(i + 2, 13);
                braced = false;
            }
            if !skip && ch == b'$' {
                c.to(i, st);
                braced = next == b'{';
                bare = !braced;
            }
        }
    }
    c.rest(st);
    keep(st)
}
