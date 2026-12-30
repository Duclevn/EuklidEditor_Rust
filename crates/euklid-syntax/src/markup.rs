//! HTML (with its scripts, styles and PHP) and XML.

use crate::{generic, lexer, text, Class, Lexer, Scan, State};
use crate::rules::Family;

const TEXT: u8 = 0;
const TAG: u8 = 1;
const COMMENT: u8 = 2;
const CDATA: u8 = 3;
const VALUE: u8 = 4;
const EMBEDDED: u8 = 5;
const INSTRUCTION: u8 = 6;
const DOCTYPE: u8 = 7;

// `inner`: what follows the open tag, or what is embedded.
const JS: u8 = 1;
const CSS: u8 = 2;
const PHP: u8 = 3;
const JSON: u8 = 4;

const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr", "p", "li"];

pub(crate) fn line(lx: &Lexer, mut st: State, s: &mut Scan) -> State {
    let html = lx.rules.family != Family::Xml;
    loop {
        match st.mode {
            TAG => {
                if !tag(&mut st, s) {
                    return st;
                }
            }
            VALUE => {
                let start = s.i;
                match s.line[s.i..].iter().position(|&b| b == st.flag) {
                    Some(p) => {
                        s.i += p + 1;
                        s.take(start, Class::String);
                        st.mode = TAG;
                        st.flag = 0;
                    }
                    None => {
                        s.rest(Class::String);
                        return st;
                    }
                }
            }
            COMMENT | CDATA | INSTRUCTION | DOCTYPE => {
                let (end, class) = match st.mode {
                    COMMENT => ("-->", Class::Comment),
                    CDATA => ("]]>", Class::String),
                    INSTRUCTION => ("?>", Class::Meta),
                    _ => (">", Class::Meta),
                };
                let start = s.i;
                match s.find(end) {
                    Some(p) => {
                        s.i = p + end.len();
                        s.take(start, class);
                        if st.mode == COMMENT {
                            s.fold -= 1;
                        }
                        st = State::default();
                    }
                    None => {
                        s.rest(class);
                        return st;
                    }
                }
            }
            EMBEDDED => {
                let end = match st.inner {
                    PHP => s.find("?>"),
                    _ => {
                        let close = if st.inner == CSS { "</style" } else { "</script" };
                        (s.i..s.line.len()).find(|&i| s.line[i] == b'<' && s.line.get(i..i + close.len()).is_some_and(|t| t.eq_ignore_ascii_case(close.as_bytes())))
                    }
                };
                let stop = end.unwrap_or(s.line.len());
                let inner = State { mode: st.inner_mode, flag: st.flag, n: st.n, hash: st.hash, ..Default::default() };
                let from = s.i;
                let mut toks = vec![];
                let next = {
                    let mut sub = Scan { line: &s.line[from..stop], i: 0, out: &mut toks, fold: 0 };
                    let r = match st.inner {
                        CSS => lexer("css").map(|l| text::css(&l, inner, &mut sub)),
                        JSON => Some(text::json(inner, &mut sub)),
                        PHP => Some(generic::line(&PHP_LEXER, inner, &mut sub)),
                        _ => lexer("javascript").map(|l| generic::line(&l, inner, &mut sub)),
                    };
                    s.fold += sub.fold;
                    r.unwrap_or_default()
                };
                for t in toks {
                    s.token(from + t.start as usize, from + t.end as usize, t.class);
                }
                s.i = stop;
                if end.is_some() {
                    if st.inner == PHP {
                        s.i += 2;
                        s.take(stop, Class::Meta);
                    }
                    st = State::default();
                } else {
                    return State { mode: EMBEDDED, inner: st.inner, inner_mode: next.mode, flag: next.flag, n: next.n, hash: next.hash };
                }
            }
            _ => {
                while !s.done() {
                    let start = s.i;
                    match s.peek(0) {
                        b'<' => {
                            if s.at("<!--") {
                                s.i += 4;
                                s.take(start, Class::Comment);
                                s.fold += 1;
                                st.mode = COMMENT;
                            } else if s.at("<![CDATA[") {
                                s.i += 9;
                                s.take(start, Class::String);
                                st.mode = CDATA;
                            } else if s.at("<?") {
                                if html && (s.at("<?php") || s.at("<?=") || !s.at("<?xml")) {
                                    s.i += if s.at("<?php") { 5 } else if s.at("<?=") { 3 } else { 2 };
                                    s.take(start, Class::Meta);
                                    st = State { mode: EMBEDDED, inner: PHP, ..Default::default() };
                                } else {
                                    s.i += 2;
                                    s.take(start, Class::Meta);
                                    st.mode = INSTRUCTION;
                                }
                            } else if s.at("<!") {
                                s.i += 2;
                                s.take(start, Class::Meta);
                                st.mode = DOCTYPE;
                            } else {
                                let closing = s.peek(1) == b'/';
                                s.i += 1 + closing as usize;
                                let name = s.i;
                                s.i += s.word(b"-.:");
                                if s.i == name {
                                    continue;
                                }
                                let word = String::from_utf8_lossy(&s.line[name..s.i]).to_ascii_lowercase();
                                s.take(start, Class::Tag);
                                st = State { mode: TAG, ..Default::default() };
                                // `n`: what the end of the tag does to folding: 1 opens, 2 closes, 3 neither.
                                st.n = if closing {
                                    2
                                } else if html && VOID.contains(&word.as_str()) {
                                    3
                                } else {
                                    1
                                };
                                if closing && html && VOID.contains(&word.as_str()) {
                                    st.n = 3;
                                }
                                if html && !closing {
                                    st.inner = match word.as_str() {
                                        "script" => JS,
                                        "style" => CSS,
                                        _ => 0,
                                    };
                                }
                            }
                            break;
                        }
                        b'&' => {
                            s.i += 1;
                            s.i += s.word(b"#");
                            if s.peek(0) == b';' {
                                s.i += 1;
                                s.take(start, Class::Link);
                            }
                        }
                        _ => s.i += 1,
                    }
                }
                if st.mode == TEXT {
                    return st;
                }
            }
        }
        if s.done() && st.mode == TEXT {
            return st;
        }
        if s.done() && matches!(st.mode, TAG | EMBEDDED | COMMENT | CDATA | INSTRUCTION | DOCTYPE | VALUE) {
            return st;
        }
    }
}

/// Lexes attributes; true when the tag ended (the state is then what follows it).
fn tag(st: &mut State, s: &mut Scan) -> bool {
    while !s.done() {
        let start = s.i;
        match s.peek(0) {
            b'>' => {
                s.i += 1;
                s.take(start, Class::Tag);
                match st.n {
                    1 => s.fold += 1,
                    2 => s.fold -= 1,
                    _ => {}
                }
                *st = if st.inner != 0 { State { mode: EMBEDDED, inner: st.inner, ..Default::default() } } else { State::default() };
                return true;
            }
            b'/' if s.peek(1) == b'>' => {
                s.i += 2;
                s.take(start, Class::Tag);
                *st = State::default();
                return true;
            }
            q @ (b'"' | b'\'') => {
                s.i += 1;
                match s.line[s.i..].iter().position(|&b| b == q) {
                    Some(p) => {
                        s.i += p + 1;
                        if st.inner == JS && matches!(&s.line[start + 1..s.i - 1], b"application/json" | b"application/ld+json" | b"importmap") {
                            st.inner = JSON;
                        }
                        s.take(start, Class::String);
                    }
                    None => {
                        s.rest(Class::String);
                        st.mode = VALUE;
                        st.flag = q;
                        return false;
                    }
                }
            }
            b'=' => {
                s.i += 1;
                s.take(start, Class::Operator);
                s.skip_space();
                let v = s.i;
                if !matches!(s.peek(0), b'"' | b'\'' | b'>' | 0) {
                    while !s.done() && !matches!(s.peek(0), b' ' | b'\t' | b'>') {
                        s.i += 1;
                    }
                    s.take(v, Class::String);
                }
            }
            b' ' | b'\t' => s.i += 1,
            _ => {
                let n = s.word(b"-.:@#*()[]").max(1);
                s.i += n;
                s.take(start, Class::Attribute);
            }
        }
    }
    false
}

static PHP_LEXER: std::sync::LazyLock<Lexer> = std::sync::LazyLock::new(|| {
    let mut rules = crate::rules::GENERIC;
    rules.line_comments = &["//", "#"];
    rules.double = crate::rules::Quote::Multi;
    rules.single = crate::rules::Quote::Multi;
    rules.word = b"$";
    rules.sets = [Class::Text, Class::Text, Class::Text, Class::Text, Class::Keyword, Class::Text];
    Lexer { id: "php", rules, words: crate::Words::load(crate::keyword_file("php"), false) }
});
