//! From LexCSS.cxx (Jakub Vrána, Philippe Lhoste, Ross McKay).

use super::*;

const DEFAULT: u8 = 0;
const TAG: u8 = 1;
const CLASS: u8 = 2;
const PSEUDO: u8 = 3;
const UNKNOWN_PSEUDO: u8 = 4;
const OPERATOR: u8 = 5;
const NAME: u8 = 6;
const UNKNOWN_NAME: u8 = 7;
const VALUE: u8 = 8;
const COMMENT: u8 = 9;
const ID: u8 = 10;
const IMPORTANT: u8 = 11;
const DIRECTIVE: u8 = 12;
const DOUBLE: u8 = 13;
const SINGLE: u8 = 14;
const NAME2: u8 = 15;
const ATTRIBUTE: u8 = 16;
const NAME3: u8 = 17;
const PSEUDO_ELEMENT: u8 = 18;
const EXTENDED_NAME: u8 = 19;
const EXTENDED_PSEUDO: u8 = 20;
const EXTENDED_ELEMENT: u8 = 21;
const GROUP: u8 = 22;
const VARIABLE: u8 = 23;

fn is_word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || c == b'-' || c == b'_'
}
fn is_operator(c: u8) -> bool {
    b"{}:,;.#!@*>+=~|[]()".contains(&c)
}
fn pseudo(s: u8) -> bool {
    matches!(s, PSEUDO | EXTENDED_PSEUDO | UNKNOWN_PSEUDO)
}
fn selector(s: u8) -> bool {
    matches!(s, TAG | DEFAULT | CLASS | ID) || pseudo(s)
}

/// Which of `;`, `}` and `{` comes next from a place in the line on, also in the lines after it.
struct Next {
    at: usize,
    what: u8,
}
impl Next {
    fn from(&mut self, c: &Cx) -> u8 {
        if self.what != 0 && self.at >= c.i {
            return self.what;
        }
        let stop = |b: &u8| matches!(b, b';' | b'}' | b'{');
        if let Some(p) = c.line.get(c.i..).and_then(|l| l.iter().position(stop)) {
            (self.at, self.what) = (c.i + p, c.line[c.i + p]);
            return self.what;
        }
        self.at = usize::MAX;
        self.what = (1..200).map_while(|n| (c.ahead)(n)).find_map(|l| l.into_iter().find(|b| stop(b))).unwrap_or(b';');
        self.what
    }
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    c.st = from.mode;
    let less = lx.id == "less";
    let nests = less || lx.id == "scss";
    let sigil = if less { b'@' } else { b'$' };
    // Before an operator, a comment, a string, a variable, a value.
    let (mut last, mut last_c) = (from.inner, from.inner_mode);
    let mut last_s = if from.flag & 4 != 0 { ATTRIBUTE } else { VALUE };
    let mut inside = from.flag & 1 != 0;
    let mut to_end = from.flag & 2 != 0;
    let [mut last_var, mut last_val, mut op, mut op_before] = from.hash.to_le_bytes();
    let mut depth = from.n as i32;
    let mut next = Next { at: 0, what: 0 };
    let names = |s: u8| matches!(s, NAME | NAME2 | NAME3 | EXTENDED_NAME | UNKNOWN_NAME);

    while c.more() {
        'step: {
            if c.st == COMMENT && (!to_end && c.is("*/") || to_end && c.at_end()) {
                if to_end {
                    c.set(last_c);
                } else {
                    c.fwd(1);
                    c.fwd_set(last_c);
                }
            }
            if c.st == COMMENT {
                break 'step;
            }
            if c.st == DOUBLE || c.st == SINGLE {
                if c.ch() != if c.st == DOUBLE { b'"' } else { b'\'' } {
                    break 'step;
                }
                if c.line[..c.i].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1 {
                    break 'step;
                }
                c.fwd_set(last_s);
            }
            if c.st == OPERATOR {
                let to = match op {
                    b'@' if last == DEFAULT || nests => Some(DIRECTIVE),
                    b'>' | b'+' if last != DEFAULT && selector(last) => Some(DEFAULT),
                    b'[' if selector(last) => Some(ATTRIBUTE),
                    b']' if last == ATTRIBUTE => Some(TAG),
                    b'{' => {
                        depth += 1;
                        match last {
                            GROUP => Some(DEFAULT),
                            TAG | DIRECTIVE => Some(NAME),
                            _ => None,
                        }
                    }
                    b'}' => {
                        depth = (depth - 1).max(0);
                        match last {
                            DEFAULT | VALUE | IMPORTANT | NAME | NAME2 | NAME3 => Some(if nests && depth > 0 { NAME } else { DEFAULT }),
                            _ => None,
                        }
                    }
                    b'(' if last == PSEUDO => Some(TAG),
                    b'(' if last == EXTENDED_PSEUDO => Some(EXTENDED_PSEUDO),
                    b')' if selector(last) || matches!(last, PSEUDO_ELEMENT | EXTENDED_ELEMENT) => Some(TAG),
                    b':' if selector(last) || matches!(last, PSEUDO_ELEMENT | EXTENDED_ELEMENT) => Some(PSEUDO),
                    b':' if names(last) || last == VARIABLE => {
                        last_val = last;
                        Some(VALUE)
                    }
                    b'.' if selector(last) => Some(CLASS),
                    b'#' if selector(last) => Some(ID),
                    b',' | b'|' | b'~' if last == TAG => Some(DEFAULT),
                    b';' => match last {
                        DIRECTIVE => Some(if nests && depth > 0 { NAME } else { DEFAULT }),
                        VALUE | IMPORTANT if inside => Some(last),
                        VALUE | IMPORTANT => Some(if last_val == VARIABLE { DEFAULT } else { NAME }),
                        VARIABLE if last_var == VALUE => Some(if inside { VALUE } else { NAME }),
                        VARIABLE => Some(DEFAULT),
                        _ => None,
                    },
                    b'!' if last == VALUE => Some(IMPORTANT),
                    _ => None,
                };
                if let Some(to) = to {
                    c.set(to);
                }
            }
            if !c.more() {
                break 'step;
            }
            let ch = c.ch();
            if ch == b'*' && c.st == DEFAULT {
                c.set(TAG);
                break 'step;
            }
            if ch == b'(' {
                inside = true;
            } else if ch == b')' {
                inside = false;
            }
            if nests {
                if ch == sigil && (c.st == VALUE || c.st == DEFAULT && !less) {
                    last_var = c.st;
                    c.set(VARIABLE);
                    break 'step;
                }
                if c.st == VARIABLE {
                    if is_word(ch) {
                        break 'step;
                    }
                    if last_var == VALUE {
                        c.set(VALUE);
                    }
                }
                if ch == b'&' && matches!(c.st, DEFAULT | NAME) {
                    c.set(TAG);
                    break 'step;
                }
                // A name that is followed by a brace before a semicolon is a selector.
                if c.st == NAME && (is_word(ch) || matches!(ch, b':' | b'.' | b'#')) && next.from(c) == b'{' {
                    c.set(DEFAULT);
                }
            }
            if is_word(ch) {
                if c.st == DEFAULT {
                    c.set(TAG);
                }
                break 'step;
            }
            if c.i > 0 && is_word(c.prev()) {
                let w = lowered(c.word());
                let w = &w[w.iter().position(|&b| is_word(b)).unwrap_or(w.len())..];
                match c.st {
                    s if names(s) => {
                        c.st = if lx.words.has(1, w) {
                            NAME
                        } else if lx.words.has(3, w) {
                            NAME2
                        } else {
                            UNKNOWN_NAME
                        }
                    }
                    PSEUDO | PSEUDO_ELEMENT | EXTENDED_PSEUDO | EXTENDED_ELEMENT | UNKNOWN_PSEUDO => {
                        c.st = if op == b':' && op_before != b':' && lx.words.has(2, w) { PSEUDO } else { UNKNOWN_PSEUDO };
                    }
                    IMPORTANT if w != b"important" => c.st = VALUE,
                    DIRECTIVE if op == b'@' && matches!(w, b"media" | b"supports" | b"document" | b"-moz-document") => c.st = GROUP,
                    _ => {}
                }
            }
            if !matches!(ch, b'.' | b':' | b'#')
                && (matches!(c.st, CLASS | ID) || !matches!(ch, b'(' | b')') && (pseudo(c.st) || matches!(c.st, PSEUDO_ELEMENT | EXTENDED_ELEMENT)))
            {
                c.set(TAG);
            }
            if c.is("/*") || nests && c.is("//") && !inside {
                to_end = c.next() == b'/';
                last_c = c.st;
                c.set(COMMENT);
                c.fwd(1);
            } else if matches!(c.st, VALUE | ATTRIBUTE) && matches!(ch, b'"' | b'\'') {
                last_s = c.st;
                c.set(if ch == b'"' { DOUBLE } else { SINGLE });
            } else if is_operator(ch)
                && (c.st != ATTRIBUTE || ch == b']')
                && (c.st != VALUE || matches!(ch, b';' | b'}' | b'!'))
                && (!matches!(c.st, DIRECTIVE | GROUP) || matches!(ch, b';' | b'{'))
            {
                if c.st != OPERATOR {
                    last = c.st;
                }
                c.set(OPERATOR);
                op_before = c.prev();
                op = ch;
            }
        }
        c.fwd(1);
    }
    c.set(c.st);
    State {
        mode: c.st,
        inner: last,
        inner_mode: last_c,
        flag: inside as u8 | (to_end as u8) << 1 | ((last_s == ATTRIBUTE) as u8) << 2,
        n: depth as u32,
        hash: u32::from_le_bytes([last_var, last_val, op, op_before]),
        fold: 0,
    }
}
