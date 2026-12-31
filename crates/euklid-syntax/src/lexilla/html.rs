//! From LexHTML.cxx: HTML with JavaScript, PHP, VBScript and Python in it, and XML. Mako and Django are left out, as 1.1.1
//! has them off. One thing is added: what stands between `<style>` and `</style>` is coloured as CSS.

use super::*;

const DEFAULT: u8 = 0;
const TAG: u8 = 1;
const TAG_UNKNOWN: u8 = 2;
const ATTRIBUTE: u8 = 3;
const ATTRIBUTE_UNKNOWN: u8 = 4;
const NUMBER: u8 = 5;
const DOUBLE: u8 = 6;
const SINGLE: u8 = 7;
const OTHER: u8 = 8;
const COMMENT: u8 = 9;
const ENTITY: u8 = 10;
const TAG_END: u8 = 11;
const XML_START: u8 = 12;
const XML_END: u8 = 13;
const ASP: u8 = 15;
const ASP_AT: u8 = 16;
const CDATA: u8 = 17;
const QUESTION: u8 = 18;
const VALUE: u8 = 19;
const XC_COMMENT: u8 = 20;
const SGML: u8 = 21;
const SGML_COMMAND: u8 = 22;
const SGML_PARAM: u8 = 23;
const SGML_DOUBLE: u8 = 24;
const SGML_SINGLE: u8 = 25;
const SGML_ERROR: u8 = 26;
const SGML_SPECIAL: u8 = 27;
const SGML_ENTITY: u8 = 28;
const SGML_COMMENT: u8 = 29;
const SGML_PARAM_COMMENT: u8 = 30;
const SGML_BLOCK: u8 = 31;
const J_START: u8 = 40;
const J_DEFAULT: u8 = 41;
const J_COMMENT: u8 = 42;
const J_LINE: u8 = 43;
const J_DOC: u8 = 44;
const J_NUMBER: u8 = 45;
const J_WORD: u8 = 46;
const J_KEYWORD: u8 = 47;
const J_DOUBLE: u8 = 48;
const J_SINGLE: u8 = 49;
const J_SYMBOLS: u8 = 50;
const J_REGEX: u8 = 52;
const J_TEMPLATE: u8 = 53;
const B_START: u8 = 70;
const B_DEFAULT: u8 = 71;
const B_LINE: u8 = 72;
const B_NUMBER: u8 = 73;
const B_WORD: u8 = 74;
const B_STRING: u8 = 75;
const B_IDENTIFIER: u8 = 76;
const B_EOL: u8 = 77;
const P_START: u8 = 90;
const P_DEFAULT: u8 = 91;
const P_LINE: u8 = 92;
const P_NUMBER: u8 = 93;
const P_STRING: u8 = 94;
const P_CHARACTER: u8 = 95;
const P_WORD: u8 = 96;
const P_TRIPLE: u8 = 97;
const P_TRIPLE_DOUBLE: u8 = 98;
const P_CLASS: u8 = 99;
const P_DEF: u8 = 100;
const P_OPERATOR: u8 = 101;
const P_IDENTIFIER: u8 = 102;
const H_COMPLEX: u8 = 104;
const H_DEFAULT: u8 = 118;
const H_STRING: u8 = 119;
const H_SIMPLE: u8 = 120;
const H_WORD: u8 = 121;
const H_NUMBER: u8 = 122;
const H_VARIABLE: u8 = 123;
const H_COMMENT: u8 = 124;
const H_LINE: u8 = 125;
const H_STRING_VARIABLE: u8 = 126;
const H_OPERATOR: u8 = 127;

/// The languages, in the original's order.
const NONE: u8 = 0;
const JS: u8 = 1;
const VBS: u8 = 2;
const PYTHON: u8 = 3;
const PHP: u8 = 4;
const XML: u8 = 5;
const DTD: u8 = 6;
const DTD_BLOCK: u8 = 7;
const REMARK: u8 = 8;

/// Where the script is: none, `<script>`, `<? ?>`, both.
const PAGE: u8 = 0;
const IN_SCRIPT: u8 = 1;
const IN_CODE: u8 = 2;
const CODE_IN_SCRIPT: u8 = 3;

pub(crate) const COLOURS: &[(Class, &[u8])] = &[
    (Class::Tag, &[TAG, TAG_UNKNOWN, TAG_END]),
    (Class::Attribute, &[ATTRIBUTE, ATTRIBUTE_UNKNOWN]),
    (Class::String, &[DOUBLE, SINGLE, VALUE, CDATA, SGML_DOUBLE, SGML_SINGLE]),
    (Class::Number, &[NUMBER, J_NUMBER, H_NUMBER]),
    (Class::Comment, &[COMMENT, SGML_COMMENT, XC_COMMENT, J_COMMENT, J_LINE, J_DOC, H_COMMENT, H_LINE]),
    (Class::Link, &[ENTITY]),
    (Class::Operator, &[OTHER, J_SYMBOLS, H_OPERATOR]),
    (Class::Meta, &[XML_START, XML_END, QUESTION, ASP, SGML_COMMAND]),
    (Class::Keyword, &[J_KEYWORD, H_WORD]),
    (Class::String, &[J_DOUBLE, J_SINGLE, J_REGEX, J_TEMPLATE, H_STRING, H_SIMPLE]),
    (Class::Function, &[J_WORD]),
    (Class::Variable, &[H_VARIABLE, H_STRING_VARIABLE, H_COMPLEX]),
];

fn script_of(st: u8) -> u8 {
    match st {
        P_START..=P_IDENTIFIER => PYTHON,
        B_START..=B_EOL | ASP_AT | XC_COMMENT => VBS,
        J_START..=J_TEMPLATE => JS,
        H_DEFAULT..=H_OPERATOR | H_COMPLEX => PHP,
        SGML..=SGML_PARAM_COMMENT => DTD,
        SGML_BLOCK => DTD_BLOCK,
        _ => NONE,
    }
}
fn start_of(script: u8) -> u8 {
    match script {
        VBS => B_START,
        PYTHON => P_START,
        PHP => H_DEFAULT,
        XML => TAG_UNKNOWN,
        DTD => SGML,
        REMARK => COMMENT,
        _ => J_START,
    }
}
/// The style on the server's side, `<% %>`, has its own number.
fn shown(st: u8, place: u8) -> u8 {
    if place == IN_SCRIPT {
        return st;
    }
    match st {
        P_START..=P_IDENTIFIER | J_START..=J_TEMPLATE => st + 15,
        B_START..=B_EOL => st + 10,
        _ => st,
    }
}
fn is_string(st: u8) -> bool {
    matches!(st, J_DOUBLE | J_SINGLE | J_REGEX | J_TEMPLATE | B_STRING | P_STRING | P_CHARACTER | P_TRIPLE | P_TRIPLE_DOUBLE | H_STRING | H_SIMPLE | H_STRING_VARIABLE | H_COMPLEX)
}
/// Tags without an end.
const NO_END: [&[u8]; 19] = [
    b"area", b"base", b"basefont", b"br", b"col", b"command", b"embed", b"frame", b"hr", b"img", b"input", b"isindex", b"keygen", b"link",
    b"meta", b"param", b"source", b"track", b"wbr",
];

fn ends(st: u8) -> bool {
    !is_string(st) && st != H_COMMENT && st != P_LINE
}
fn html_word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || b".-_:!#".contains(&c)
}
fn js_word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || matches!(c, b'.' | b'_' | b'$')
}
fn php_start(c: u8) -> bool {
    c >= 0x80 || c.is_ascii_alphabetic() || c == b'_'
}
fn php_word(c: u8) -> bool {
    php_start(c) || digit(c)
}
fn asp_word(c: u8) -> bool {
    alnum(c) || c == b'.' || c == b'_'
}
fn line_end(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}
fn holds(s: &[u8], w: &str) -> bool {
    s.windows(w.len()).any(|x| x == w.as_bytes())
}

/// The language that a `type` or `language` names.
fn language(s: &[u8], before: u8, asp: u8) -> u8 {
    let s = lowered(s);
    for (w, l) in [("java", JS), ("vb", VBS), ("python", PYTHON), ("ecma", JS), ("module", JS), ("php", PHP), ("c#", JS), ("script", JS), ("server", asp)] {
        if holds(&s, w) {
            return l;
        }
    }
    before
}

/// A number of PHP, letter by letter.
#[derive(Default)]
struct Number {
    base: usize,
    decimal: bool,
    exponent: bool,
    invalid: bool,
    finished: bool,
    zero: bool,
    not_octal: bool,
    between: bool,
    after_dot: bool,
    after_e: bool,
}
const DIGITS: [&[u8]; 4] = [b"_0123456789", b"_01", b"_01234567", b"_0123456789abcdefABCDEF"];
impl Number {
    fn has(&self, base: usize, c: u8) -> bool {
        DIGITS[base][!self.between as usize..].contains(&c)
    }
    fn start(&mut self, c: u8, next: u8, third: u8) -> bool {
        *self = Number::default();
        if c == b'.' && self.has(0, next) {
            self.decimal = true;
            self.between = true;
        } else if c == b'0' && matches!(next, b'b' | b'B') {
            self.base = 1;
        } else if c == b'0' && matches!(next, b'o' | b'O') {
            self.base = 2;
        } else if c == b'0' && matches!(next, b'x' | b'X') {
            self.base = 3;
        } else if self.has(0, c) {
            self.zero = c == b'0';
            self.between = true;
            self.step(next, third);
            if self.finished && self.zero {
                self.base = 0;
            }
        } else {
            return false;
        }
        true
    }
    fn step(&mut self, c: u8, next: u8) -> bool {
        if self.has(self.base, c) {
            if self.zero {
                self.not_octal |= !self.has(2, c);
            }
            self.between = c != b'_';
            self.after_dot = false;
            self.after_e = false;
        } else if c == b'_' {
            self.invalid = true;
            self.between = false;
            self.after_dot = false;
        } else if self.base == 0 && c == b'.' && (!(self.decimal || self.exponent) || self.has(0, next)) {
            self.invalid |= !self.between || self.decimal || self.exponent;
            self.decimal = true;
            self.between = false;
            self.after_dot = true;
            self.after_e = false;
        } else if self.base == 0 && matches!(c, b'e' | b'E') {
            self.invalid |= !(self.between || self.after_dot) || self.exponent;
            self.exponent = true;
            self.between = false;
            self.after_dot = false;
            self.after_e = true;
        } else if self.base == 0 && matches!(c, b'-' | b'+') && self.after_e {
            self.invalid |= !self.has(0, next);
            self.between = false;
            self.after_dot = false;
        } else if php_word(c) {
            self.invalid = true;
            self.between = false;
            self.after_dot = false;
            self.after_e = false;
        } else {
            self.invalid |= !(self.between || self.after_dot);
            self.finished = true;
            if self.base == 0 && self.zero && !self.decimal && !self.exponent {
                self.base = 2;
                self.invalid |= self.not_octal;
            }
        }
        self.finished
    }
}

/// What goes on from line to line.
struct At {
    place: u8,
    asp: u8,
    client: u8,
    before: u8,
    level: u8,
    script: u8,
    before_script: u8,
    /// `type` was read: the next value names the language.
    names: bool,
    /// The last letter that is no space, for the start of a regular expression.
    solid: u8,
    in_class: bool,
    /// In `<style ...>`, and after it.
    style: u8,
    /// Open `${` of template literals: whether on the server's side, and the braces in each.
    open: Vec<(u8, u8)>,
    delimiter: Vec<u8>,
    css: State,
}

impl At {
    fn read(n: u32) -> At {
        let b = held(n);
        let mut a = At {
            place: PAGE, asp: JS, client: JS, before: 0, level: 0, script: NONE, before_script: NONE, names: false, solid: b' ', in_class: false,
            style: 0, open: vec![], delimiter: vec![], css: State::default(),
        };
        if b.len() < 25 {
            return a;
        }
        (a.place, a.asp, a.client, a.before, a.level, a.script, a.before_script) = (b[0], b[1], b[2], b[3], b[4], b[5], b[6]);
        (a.names, a.solid, a.in_class, a.style) = (b[7] != 0, b[8], b[9] != 0, b[10]);
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        a.css = State { mode: b[11], inner: b[12], inner_mode: b[13], flag: b[14], n: word(15), hash: word(19), fold: 0 };
        let n = b[23] as usize;
        a.open = b[24..24 + n * 2].as_chunks::<2>().0.iter().map(|&[a, b]| (a, b)).collect();
        a.delimiter = b[24 + n * 2..b.len() - 1].to_vec();
        a
    }
    fn write(&self, st: u8) -> u32 {
        let solid = if self.script == JS { self.solid } else { b' ' };
        let string = matches!(st, H_STRING | H_SIMPLE | H_STRING_VARIABLE | H_COMPLEX);
        let mut b = vec![
            self.place, self.asp, self.client, self.before, self.level, self.script, self.before_script, self.names as u8, solid,
            (self.in_class && st == J_REGEX) as u8, self.style,
        ];
        b.extend([self.css.mode, self.css.inner, self.css.inner_mode, self.css.flag]);
        b.extend(self.css.n.to_le_bytes());
        b.extend(self.css.hash.to_le_bytes());
        b.push(self.open.len().min(100) as u8);
        b.extend(self.open.iter().take(100).flat_map(|p| [p.0, p.1]));
        if string {
            b.extend(&self.delimiter);
        }
        b.push(0);
        if b.iter().enumerate().all(|(i, &v)| v == [0, JS, JS, 0, 0, 0, 0, 0, b' '].get(i).copied().unwrap_or(0)) {
            return 0;
        }
        hold(&b)
    }
    fn leave_code(&mut self) {
        self.place = if self.place == CODE_IN_SCRIPT { IN_SCRIPT } else { PAGE };
    }
    fn enter_code(&mut self) {
        self.place = if self.place == IN_SCRIPT { CODE_IN_SCRIPT } else { IN_CODE };
    }
}

fn js_name(lx: &Lexer, c: &mut Cx, i: usize, place: u8) {
    let w = &c.line[c.seg.min(i)..i.min(c.len())];
    let st = match w {
        [b'.', b, ..] | [b, ..] if digit(*b) => J_NUMBER,
        _ if lx.words.has(2, w) => J_KEYWORD,
        _ => J_WORD,
    };
    c.to(i, shown(st, place));
}
fn vb_name(lx: &Lexer, c: &mut Cx, i: usize, place: u8) -> u8 {
    let w = lowered(&c.line[c.seg.min(i)..i.min(c.len())]);
    let st = match w.first() {
        Some(b'0'..=b'9' | b'.') => B_NUMBER,
        _ if w == b"rem" => B_LINE,
        _ if lx.words.has(3, &w) => B_WORD,
        _ => B_IDENTIFIER,
    };
    c.to(i, shown(st, place));
    if st == B_LINE { B_LINE } else { B_DEFAULT }
}
fn python_name(lx: &Lexer, c: &mut Cx, i: usize, place: u8, before: &mut Vec<u8>) {
    let w = &c.line[c.seg.min(i)..i.min(c.len())];
    let st = match (&before[..], w.first()) {
        (b"class", _) => P_CLASS,
        (b"def", _) => P_DEF,
        (_, Some(b'0'..=b'9')) => P_NUMBER,
        _ if lx.words.has(4, w) => P_WORD,
        _ => P_IDENTIFIER,
    };
    *before = w.to_vec();
    c.to(i, shown(st, place));
}
fn php_name(lx: &Lexer, c: &mut Cx, i: usize) {
    let w = lowered(&c.line[c.seg.min(i)..i.min(c.len())]);
    let st = match &w[..] {
        [b'.', b, ..] | [b, ..] if digit(*b) => H_NUMBER,
        w if lx.words.has(5, w) => H_WORD,
        _ => H_DEFAULT,
    };
    c.to(i, st);
}

/// The word after `<<<`; answers the last letter that goes with it.
fn heredoc(c: &Cx, from: usize) -> (usize, Vec<u8>, bool) {
    let l = c.line;
    let none = (from - 1, vec![], false);
    let mut i = from + l[from.min(l.len())..].iter().take_while(|&&b| blank(b)).count();
    let get = |i: usize| l.get(i).copied().unwrap_or(b'\n');
    let mut quote = 0;
    if !php_start(get(i)) {
        if !matches!(get(i), b'\'' | b'"') || !php_start(get(i + 1)) {
            return none;
        }
        quote = get(i);
        i += 1;
    }
    let mut word = vec![get(i)];
    i += 1;
    while i < l.len() && !line_end(l[i]) {
        if !php_word(l[i]) && quote != 0 {
            if l[i] == quote && line_end(get(i + 1)) {
                return (i, word, quote == b'\'');
            }
            return none;
        }
        word.push(l[i]);
        i += 1;
    }
    if quote != 0 {
        return none;
    }
    (i - 1, word, false)
}

fn php_next(c: &mut Cx, a: &mut At, i: &mut usize, was: u8) -> u8 {
    let (ch, next) = (c.get(*i as isize), c.get(*i as isize + 1));
    match ch {
        b'/' if next == b'*' => {
            *i += 1;
            H_COMMENT
        }
        b'/' if next == b'/' => {
            *i += 1;
            H_LINE
        }
        b'#' if next != b'[' => H_LINE,
        b'"' => {
            a.delimiter = b"\"".to_vec();
            H_STRING
        }
        b'<' if c.line[*i..].starts_with(b"<<<") => {
            let (last, word, simple) = heredoc(c, *i + 3);
            *i = last;
            a.delimiter = word;
            match (a.delimiter.is_empty(), simple) {
                (true, _) => was,
                (_, true) => H_SIMPLE,
                _ => H_STRING,
            }
        }
        b'\'' => {
            a.delimiter = b"'".to_vec();
            H_SIMPLE
        }
        b'$' if php_start(next) || next == b'$' => H_VARIABLE,
        _ if operator(ch) => H_OPERATOR,
        _ => H_DEFAULT,
    }
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    let xml = matches!(lx.id, "xml" | "svg");
    let mut a = At::read(from.hash);
    // These end with their line.
    let mut st = if matches!(from.mode, QUESTION | XML_START | XML_END | ASP) { DEFAULT } else { from.mode };
    let end = c.len();
    let (mut before, mut ch) = (b' ', b'\n');
    let mut number = Number::default();
    let mut name = vec![];
    let mut opens = false;
    let mut solids = 0;
    let mut i = 0usize;
    // For folding, as the original's lexer has it, where it is switched off: whether a tag that opens (1) or closes (2) is
    // being read, whether that one has no end, and what the line opens less what it closes.
    let (mut tag, mut single) = (from.flag & 3, from.flag & 4 != 0);
    let mut net = 0;
    'letters: while i <= end {
        'letter: {
            if a.style == 2 && st == DEFAULT && a.place == PAGE && !(ch == b'<' && c.line[i.min(end)..].starts_with(b"!--")) {
                // CSS, up to the end of its element or to a comment.
                let rest = &c.line[i.min(end)..];
                let close = rest.windows(7).position(|w| w.eq_ignore_ascii_case(b"</style"));
                let comment = rest.windows(4).position(|w| w == b"<!--");
                let stop = close.into_iter().chain(comment).min();
                let css = &rest[..stop.unwrap_or(rest.len())];
                if let Some(css_lexer) = crate::lexer("css") {
                    let mut tokens = vec![];
                    a.css = css_lexer.line(a.css, css, &mut tokens).next;
                    for t in tokens {
                        c.colour(i + t.start as usize, i + t.end as usize, t.class);
                    }
                }
                i += css.len();
                c.seg = i;
                if stop.is_none() {
                    break 'letters;
                }
                if stop == close {
                    a.style = 0;
                    a.css = State::default();
                }
            }
            let before2 = before;
            before = ch;
            if !space(ch) && !matches!(st, J_COMMENT | J_LINE | J_DOC) {
                a.solid = ch;
            }
            let p = i as isize;
            ch = c.get(p);
            let mut next = c.get(p + 1);
            let next2 = if i + 2 <= end { c.get(p + 2) } else { b' ' };
            if !space(ch) {
                solids += 1;
            }
            let print = shown(st, a.place);
            if matches!(a.script, JS | PHP) && !matches!(st, H_COMMENT | H_LINE | J_COMMENT | J_LINE | J_DOC) && !is_string(st) {
                match ch {
                    b'{' => net += 1,
                    b'}' => net -= 1,
                    b'#' => {
                        let l = c.line[i + 1..].trim_ascii_start();
                        net += (l.starts_with(b"region") || l.starts_with(b"if")) as i32 - l.starts_with(b"end") as i32;
                    }
                    _ => {}
                }
            }
            if ch != b'\n' {
                if a.place == IN_SCRIPT && ch == b'<' && next == b'/' {
                    let stays = matches!(
                        st,
                        DOUBLE | SINGLE | J_COMMENT | J_DOC | J_DOUBLE | J_SINGLE | J_REGEX | J_TEMPLATE | B_STRING | P_STRING | P_TRIPLE | P_TRIPLE_DOUBLE
                            | H_STRING | H_SIMPLE | H_COMMENT | H_LINE
                    ) || {
                        let only: &[u8] = match st {
                            _ if xml => b"script",
                            J_LINE | B_LINE => b"script",
                            COMMENT => b"comment",
                            _ => b"",
                        };
                        !c.line.get(i + 2..i + 2 + only.len()).is_some_and(|w| w.eq_ignore_ascii_case(only))
                    };
                    if !stays {
                        c.to(i, print);
                        st = TAG_UNKNOWN;
                        a.place = PAGE;
                        a.script = NONE;
                        a.client = JS;
                        a.names = false;
                        i += 2;
                        opens = false;
                        tag = 2;
                        a.open.clear();
                        break 'letter;
                    }
                } else if ch == b'<' && next == b'?' && script_of(st) != PHP {
                    // 1: `<?xml`, 2: `<?`, 3: `<?=`, 4: `<?php`
                    let word = lowered(c.line.get(i + 2..(i + 5).min(end)).unwrap_or(&[]));
                    let kind = if word == b"php" {
                        4
                    } else if word.first() == Some(&b'=') {
                        3
                    } else if xml || word == b"xml" {
                        matches!(st, DEFAULT | SGML_BLOCK) as u8
                    } else {
                        2
                    };
                    if kind != 0 {
                        a.before_script = a.script;
                        a.script = if kind == 1 { XML } else { PHP };
                        c.to(i, print);
                        a.before = st;
                        i += 1;
                        i += match kind {
                            3 => 1,
                            4 => 3,
                            _ => 0,
                        };
                        c.to(i + 1, if kind == 1 { XML_START } else { QUESTION });
                        st = start_of(a.script);
                        a.enter_code();
                        net += (kind != 1) as i32;
                        ch = c.get(i as isize);
                        break 'letter;
                    }
                } else if ch == b'<' && next == b'%' && !matches!(st, J_COMMENT | J_LINE | J_DOC | B_LINE | P_LINE | H_COMMENT | H_LINE) && !matches!(st, H_STRING | H_SIMPLE | H_STRING_VARIABLE | H_COMPLEX) {
                    c.to(i, print);
                    a.before = st;
                    a.enter_code();
                    net += 1;
                    if next2 == b'@' {
                        i += 2;
                        st = ASP_AT;
                        a.script = VBS;
                    } else if next2 == b'-' && c.get(p + 3) == b'-' {
                        c.to(i + 4, ASP);
                        st = XC_COMMENT;
                        a.script = VBS;
                        break 'letter;
                    } else {
                        i += if b"=!#$:".contains(&next2) { 2 } else { 1 };
                        st = start_of(a.asp);
                        a.script = a.asp;
                    }
                    c.to(i + 1, ASP);
                    ch = c.get(i as isize);
                    break 'letter;
                } else if matches!(a.script, NONE | XML | DTD_BLOCK) && before == b'<' && ch == b'!' && matches!(st, DEFAULT | SGML_BLOCK) {
                    a.before = st;
                    net += 1;
                    c.to(i.saturating_sub(1), print);
                    if st != SGML_BLOCK && next == b'-' && next2 == b'-' {
                        st = COMMENT;
                        c.to(i + 3, COMMENT);
                        i += 2;
                        if !xml {
                            next = c.get(i as isize + 1);
                            if next == b'>' || (next == b'-' && c.get(i as isize + 2) == b'>') {
                                if next == b'-' {
                                    i += 1;
                                }
                                before = b'-';
                                ch = b'-';
                            }
                        }
                    } else if st != SGML_BLOCK && c.line[i + 1..].starts_with(b"[CDATA[") {
                        st = CDATA;
                        c.to(i + 2, SGML);
                        c.to(i + 7, SGML_COMMAND);
                        c.to(i + 8, SGML);
                    } else {
                        c.to(i + 1, SGML);
                        a.before_script = a.script;
                        a.script = DTD;
                        if next == b'-' && next2 == b'-' {
                            i += 2;
                            st = SGML_COMMENT;
                        } else {
                            st = if next == b'[' { SGML } else { SGML_COMMAND };
                        }
                    }
                    break 'letter;
                } else if (matches!(a.place, IN_CODE | CODE_IN_SCRIPT) && a.script != NONE && ends(st) && next == b'>' && {
                    let script = script_of(st);
                    match ch {
                        b'%' => st == ASP || matches!(script, VBS | JS | PYTHON | PHP),
                        b'?' => !(st == ASP || matches!(script, VBS | JS | PYTHON)),
                        _ => false,
                    }
                }) || (a.script == DTD && ch == b'>' && !matches!(st, SGML_COMMENT | SGML_DOUBLE | SGML_SINGLE))
                {
                    if st == ASP_AT {
                        a.asp = language(&c.line[c.seg.min(i)..i], a.asp, a.asp);
                    }
                    match st {
                        J_WORD => js_name(lx, c, i, a.place),
                        B_WORD => {
                            vb_name(lx, c, i, a.place);
                        }
                        P_WORD => python_name(lx, c, i, a.place, &mut name),
                        H_WORD => php_name(lx, c, i),
                        _ => c.to(i, print),
                    }
                    if a.script != DTD {
                        i += 1;
                    }
                    if a.script == JS {
                        while a.open.last().is_some_and(|o| o.0 == 1) {
                            a.open.pop();
                        }
                    }
                    let kind = match a.script {
                        _ if ch == b'%' => ASP,
                        XML => XML_END,
                        DTD => SGML,
                        _ => QUESTION,
                    };
                    c.to(i + 1, kind);
                    st = a.before;
                    a.leave_code();
                    net -= (a.script != XML) as i32;
                    a.script = a.before_script;
                    break 'letter;
                }
            }
            // After a tag: the script it opened, or the page.
            macro_rules! after_tag {
                () => {{
                    if !single {
                        net += (tag == 1) as i32 - (tag == 2) as i32;
                    }
                    tag = 0;
                    if a.style == 1 {
                        a.style = 2;
                    }
                    if a.place == IN_SCRIPT { start_of(a.script) } else { DEFAULT }
                }};
            }
            match st {
                DEFAULT => {
                    if ch == b'<' {
                        opens = next != b'/';
                        tag = if opens { 1 } else { 2 };
                        c.to(i, print);
                        if next != b'!' {
                            st = TAG_UNKNOWN;
                        }
                    } else if ch == b'&' {
                        c.to(i, DEFAULT);
                        st = ENTITY;
                    }
                }
                SGML | SGML_BLOCK => match ch {
                    b'"' | b'\'' => {
                        c.to(i, print);
                        st = if ch == b'"' { SGML_DOUBLE } else { SGML_SINGLE };
                    }
                    b'-' if before == b'-' => {
                        c.to(i.saturating_sub(1), print);
                        st = SGML_COMMENT;
                    }
                    b'%' if next.is_ascii_alphabetic() => {
                        c.to(i, print);
                        st = SGML_ENTITY;
                    }
                    b'#' => {
                        c.to(i, print);
                        st = SGML_SPECIAL;
                    }
                    b'[' => {
                        c.to(i, print);
                        c.to(i + 1, SGML);
                        a.level = a.level.saturating_add(1);
                        a.script = DTD_BLOCK;
                        st = SGML_BLOCK;
                    }
                    b']' => {
                        c.to(i, print);
                        if a.level > 0 {
                            a.level -= 1;
                            if a.level == 0 {
                                a.before = DEFAULT;
                            }
                            c.to(i + 1, SGML);
                            a.script = DTD;
                        } else {
                            c.to(i + 1, SGML_ERROR);
                        }
                        st = SGML;
                    }
                    _ => {}
                },
                SGML_COMMAND if !html_word(ch) || ch == b'-' => {
                    let w = &c.line[c.seg.min(i)..i.min(end)];
                    if matches!(w, b"ELEMENT" | b"DOCTYPE" | b"ATTLIST" | b"ENTITY" | b"NOTATION") {
                        c.to(i, print);
                        st = SGML_PARAM;
                    } else {
                        st = SGML_ERROR;
                    }
                }
                SGML_PARAM => {
                    if ch == b'-' && before == b'-' {
                        c.to(i.saturating_sub(1), SGML);
                        st = SGML_PARAM_COMMENT;
                    } else if html_word(ch) && ch != b'-' {
                        c.to(i, SGML);
                        let n = c.line[i..].iter().skip(1).take_while(|&&b| html_word(b)).count() + 1;
                        c.to(i + n, print);
                        i += n - 1;
                        ch = c.get(i as isize);
                        st = SGML;
                        break 'letter;
                    }
                }
                SGML_ERROR if ch == b'-' && before == b'-' => {
                    c.to(i.saturating_sub(1), print);
                    st = SGML_COMMENT;
                }
                SGML_DOUBLE | SGML_SINGLE if ch == if st == SGML_DOUBLE { b'"' } else { b'\'' } => {
                    c.to(i + 1, print);
                    st = SGML;
                }
                SGML_COMMENT if ch == b'-' && before == b'-' => {
                    c.to(i + 1, print);
                    st = SGML;
                }
                CDATA if before2 == b']' && before == b']' && ch == b'>' => {
                    c.to(i.saturating_sub(2), print);
                    c.to(i + 1, SGML);
                    st = DEFAULT;
                    net -= 1;
                }
                COMMENT if a.script != REMARK && before2 == b'-' && before == b'-' && (ch == b'>' || (!xml && ch == b'!' && next == b'>')) => {
                    if ch == b'!' {
                        i += 1;
                    }
                    c.to(i + 1, print);
                    st = DEFAULT;
                    net -= 1;
                }
                SGML_PARAM_COMMENT if ch == b'-' && before == b'-' => {
                    c.to(i + 1, SGML_COMMENT);
                    st = SGML_PARAM;
                }
                SGML_SPECIAL if !ch.is_ascii_uppercase() => {
                    c.to(i, print);
                    st = if alnum(ch) { SGML_ERROR } else { SGML };
                }
                SGML_ENTITY if !alnum(ch) && !b"-._".contains(&ch) => {
                    c.to(i + 1, if ch == b';' { print } else { SGML_ERROR });
                    st = if a.script == DTD_BLOCK { SGML_BLOCK } else { SGML };
                }
                ENTITY => {
                    if ch == b';' {
                        c.to(i + 1, print);
                        st = DEFAULT;
                    } else if !(alnum(ch) || b".#-_:".contains(&ch)) {
                        // No entity: plain text, and the letter is looked at once more.
                        c.to(i, DEFAULT);
                        st = DEFAULT;
                        if !line_end(ch) {
                            i -= 1;
                            break 'letter;
                        }
                    }
                }
                TAG_UNKNOWN if !(html_word(ch) || ch == b'[') && !(ch == b'/' && before == b'<') => {
                    let word = &c.line[c.seg.min(i)..i.min(end)];
                    let name: Vec<u8> = word.iter().take_while(|&&b| !space(b)).filter(|&&b| b != b'<' && b != b'/').map(|b| b.to_ascii_lowercase()).collect();
                    single = !xml && NO_END.contains(&&name[..]);
                    let mut kind = if name.first() == Some(&b'!') {
                        SGML
                    } else if xml || lx.words.has(1, &name) || (name.len() > 1 && name[0].is_ascii_alphabetic() && name.contains(&b'-')) {
                        TAG
                    } else {
                        TAG_UNKNOWN
                    };
                    if kind != TAG_UNKNOWN {
                        c.to(i, kind);
                    }
                    if kind == TAG {
                        let script = name == b"script" && !closes_itself(c, i);
                        let remark = !xml && name == b"comment";
                        if script || remark {
                            if opens {
                                a.place = IN_SCRIPT;
                                a.script = if script { a.client } else { REMARK };
                            } else {
                                a.script = NONE;
                            }
                            a.names = false;
                        }
                        if !xml && name == b"style" && opens && !closes_itself(c, i) {
                            a.style = 1;
                        }
                    }
                    if ch == b'>' {
                        c.to(i + 1, kind);
                        st = after_tag!();
                    } else if ch == b'/' && next == b'>' {
                        if kind == TAG_UNKNOWN {
                            c.to(i + 2, TAG_UNKNOWN);
                        } else {
                            c.to(i, print);
                            c.to(i + 2, TAG_END);
                        }
                        i += 1;
                        ch = next;
                        st = DEFAULT;
                        a.style = 0;
                        tag = 0;
                    } else if kind != TAG_UNKNOWN {
                        if kind == SGML {
                            tag = 0;
                            st = SGML;
                        } else {
                            st = OTHER;
                        }
                        kind = TAG;
                    }
                    let _ = kind;
                }
                ATTRIBUTE if !(html_word(ch) || ch == b'/') => {
                    let w = lowered(&c.line[c.seg.min(i)..i.min(end)]);
                    let kind = if w.first().is_some_and(|&b| digit(b) || b".-#".contains(&b)) {
                        a.names = false;
                        NUMBER
                    } else {
                        a.names = a.place == IN_SCRIPT && matches!(&w[..], b"type" | b"language" | b"runat");
                        if xml || lx.words.has(1, &w) { ATTRIBUTE } else { ATTRIBUTE_UNKNOWN }
                    };
                    c.to(i, kind);
                    st = match ch {
                        b'>' => {
                            c.to(i + 1, TAG);
                            after_tag!()
                        }
                        b'=' => {
                            c.to(i + 1, OTHER);
                            VALUE
                        }
                        _ => OTHER,
                    };
                }
                OTHER => match ch {
                    b'>' => {
                        c.to(i, print);
                        c.to(i + 1, TAG);
                        st = after_tag!();
                    }
                    b'"' | b'\'' => {
                        c.to(i, print);
                        st = if ch == b'"' { DOUBLE } else { SINGLE };
                    }
                    b'=' => {
                        c.to(i + 1, print);
                        st = VALUE;
                    }
                    b'/' | b'?' if next == b'>' => {
                        c.to(i, print);
                        c.to(i + 2, if ch == b'/' { TAG_END } else { XML_END });
                        i += 1;
                        ch = next;
                        st = DEFAULT;
                        a.style = 0;
                        tag = 0;
                    }
                    _ if html_word(ch) => {
                        c.to(i, print);
                        st = ATTRIBUTE;
                    }
                    _ => {}
                },
                DOUBLE | SINGLE if ch == if st == DOUBLE { b'"' } else { b'\'' } => {
                    if a.names {
                        a.script = language(&c.line[c.seg.min(i)..i], a.script, a.asp);
                        a.client = a.script;
                        a.names = false;
                    }
                    c.to(i + 1, st);
                    st = OTHER;
                }
                VALUE if !html_word(ch) => {
                    if ch == b'"' && before == b'=' {
                        st = DOUBLE;
                    } else if ch == b'\'' && before == b'=' {
                        st = SINGLE;
                    } else {
                        let first = c.get(c.seg as isize);
                        c.to(i, if digit(first) || b".-#".contains(&first) { NUMBER } else { print });
                        if ch == b'>' {
                            c.to(i + 1, TAG);
                            st = after_tag!();
                        } else {
                            st = OTHER;
                        }
                    }
                }
                J_DEFAULT | J_START | J_SYMBOLS if ch > b' ' || (st == J_START && blank(ch)) => {
                    c.to(i, print);
                    st = J_DEFAULT;
                }
                J_WORD if !js_word(ch) => {
                    js_name(lx, c, i, a.place);
                    st = J_DEFAULT;
                }
                J_COMMENT | J_DOC if ch == b'/' && before == b'*' => {
                    c.to(i + 1, print);
                    st = J_DEFAULT;
                    ch = b' ';
                }
                J_LINE if line_end(ch) => {
                    c.to(i, print);
                    st = J_DEFAULT;
                    ch = b' ';
                }
                J_DOUBLE | J_SINGLE => {
                    if ch == b'\\' {
                        if matches!(next, b'"' | b'\'' | b'\\') {
                            i += 1;
                        }
                    } else if ch == if st == J_DOUBLE { b'"' } else { b'\'' } {
                        c.to(i + 1, print);
                        st = J_DEFAULT;
                        break 'letter;
                    } else if line_end(ch) {
                        c.to(i, print);
                        // At the end of its line the string is over, but for a backslash.
                        if before != b'\\' {
                            st = J_DEFAULT;
                        }
                    }
                }
                J_TEMPLATE => {
                    if ch == b'\\' {
                        if matches!(next, b'$' | b'`' | b'\\') {
                            i += 1;
                        }
                    } else if ch == b'$' && next == b'{' {
                        c.to(i, print);
                        c.to(i + 1, shown(J_SYMBOLS, a.place));
                        a.open.push(((a.place != IN_SCRIPT) as u8, 0));
                        net += 1;
                        i += 1;
                        ch = next;
                        st = J_DEFAULT;
                    } else if ch == b'`' {
                        c.to(i + 1, print);
                        st = J_DEFAULT;
                        break 'letter;
                    }
                }
                J_REGEX => {
                    if line_end(ch) || (ch == b'/' && !a.in_class) {
                        if ch == b'/' {
                            while next.is_ascii_lowercase() {
                                i += 1;
                                ch = next;
                                next = c.get(i as isize + 1);
                            }
                        }
                        c.to(i + 1, print);
                        st = J_DEFAULT;
                        break 'letter;
                    } else if ch == b'\\' {
                        if matches!(next, b'\\' | b'/' | b'[' | b']') {
                            i += 1;
                            ch = next;
                        }
                    } else if ch == b'[' || ch == b']' {
                        a.in_class = ch == b'[';
                    }
                }
                B_DEFAULT | B_START if ch > b' ' || (st == B_START && blank(ch)) => {
                    c.to(i, print);
                    st = B_DEFAULT;
                }
                B_WORD if !asp_word(ch) => st = vb_name(lx, c, i, a.place),
                B_STRING if ch == b'"' => {
                    c.to(i + 1, print);
                    st = B_DEFAULT;
                    break 'letter;
                }
                B_STRING | B_LINE if line_end(ch) => {
                    c.to(i, print);
                    st = B_DEFAULT;
                }
                P_DEFAULT | P_START | P_WORD if st != P_WORD || !asp_word(ch) => {
                    let word = st == P_WORD;
                    if word {
                        python_name(lx, c, i, a.place, &mut name);
                        st = P_DEFAULT;
                    }
                    let three = next == ch && next2 == ch;
                    let to = match ch {
                        _ if !word && (alnum(ch) || ch == b'_') => P_WORD,
                        b'<' if !word && c.line[i..].starts_with(b"<!--") => P_LINE,
                        b'#' => P_LINE,
                        b'"' if three => P_TRIPLE_DOUBLE,
                        b'"' => P_STRING,
                        b'\'' if three => P_TRIPLE,
                        b'\'' => P_CHARACTER,
                        _ => P_DEFAULT,
                    };
                    if to != P_DEFAULT {
                        c.to(i, print);
                        st = to;
                        if matches!(to, P_TRIPLE | P_TRIPLE_DOUBLE) {
                            i += 2;
                            (ch, before) = (b' ', b' ');
                        }
                    } else if operator(ch) {
                        c.to(i, print);
                        c.to(i + 1, shown(P_OPERATOR, a.place));
                    } else if blank(ch) && st == P_START {
                        c.to(i, print);
                        st = P_DEFAULT;
                    }
                }
                P_LINE if line_end(ch) => {
                    c.to(i, print);
                    st = P_DEFAULT;
                }
                P_STRING | P_CHARACTER => {
                    if ch == b'\\' {
                        if matches!(next, b'"' | b'\'' | b'\\') {
                            i += 1;
                            ch = next;
                        }
                    } else if ch == if st == P_STRING { b'"' } else { b'\'' } {
                        c.to(i + 1, print);
                        st = P_DEFAULT;
                    }
                }
                P_TRIPLE | P_TRIPLE_DOUBLE => {
                    let q = if st == P_TRIPLE { b'\'' } else { b'"' };
                    if ch == q && before == q && before2 == q {
                        c.to(i + 1, print);
                        st = P_DEFAULT;
                    }
                }
                H_WORD if !php_word(ch) => {
                    php_name(lx, c, i);
                    st = php_next(c, &mut a, &mut i, H_WORD);
                }
                H_NUMBER if number.step(next, next2) => {
                    c.to(i + 1, if number.invalid { H_DEFAULT } else { H_NUMBER });
                    st = H_DEFAULT;
                }
                H_VARIABLE if !php_word(next) => {
                    c.to(i + 1, H_VARIABLE);
                    st = H_DEFAULT;
                }
                H_COMMENT if ch == b'/' && before == b'*' => {
                    c.to(i + 1, print);
                    st = H_DEFAULT;
                }
                H_LINE if line_end(ch) => {
                    c.to(i, print);
                    st = H_DEFAULT;
                }
                H_STRING | H_SIMPLE => {
                    let simple = st == H_SIMPLE;
                    let quoted = a.delimiter == if simple { b"'" } else { b"\"" };
                    let here = c.line.get(i..).is_some_and(|l| l.starts_with(&a.delimiter));
                    if ch == b'\\' && (quoted || (!simple && matches!(next, b'$' | b'{'))) {
                        i += 1;
                    } else if !simple && matches!((ch, next), (b'{', b'$') | (b'$', b'{')) && php_start(next2) {
                        c.to(i, print);
                        st = H_COMPLEX;
                    } else if !simple && ch == b'$' && php_start(next) {
                        c.to(i, print);
                        st = H_STRING_VARIABLE;
                    } else if here && quoted {
                        c.to(i + 1, print);
                        st = H_DEFAULT;
                    } else if here && solids == 1 && !php_word(c.get(p + a.delimiter.len() as isize)) {
                        i += a.delimiter.len().max(1) - 1;
                        c.to(i + 1, print);
                        st = H_DEFAULT;
                    }
                }
                H_STRING_VARIABLE if !php_word(next) => {
                    c.to(i + 1, print);
                    st = H_STRING;
                }
                H_COMPLEX if ch == b'}' => {
                    c.to(i + 1, print);
                    st = H_STRING;
                }
                H_OPERATOR | H_DEFAULT => {
                    c.to(i, print);
                    if number.start(ch, next, next2) {
                        if number.finished {
                            c.to(i + 1, if number.invalid { H_DEFAULT } else { H_NUMBER });
                            st = H_DEFAULT;
                        } else {
                            st = H_NUMBER;
                        }
                    } else if php_start(ch) {
                        st = H_WORD;
                    } else {
                        st = php_next(c, &mut a, &mut i, st);
                    }
                }
                _ => {}
            }
            if st == J_DEFAULT {
                let l = c.line.get(i..).unwrap_or(&[]);
                let next = c.get(i as isize + 1);
                if ch == b'/' && next == b'*' {
                    st = if c.get(i as isize + 2) == b'*' { J_DOC } else { J_COMMENT };
                    i += 1;
                } else if ch == b'/' && next == b'/' {
                    st = J_LINE;
                } else if ch == b'/' && b"([{=,:;!%^&*|?~> ".contains(&a.solid) && l[1..].contains(&b'/') {
                    a.in_class = false;
                    st = J_REGEX;
                } else if ch == b'"' {
                    st = J_DOUBLE;
                } else if ch == b'\'' {
                    st = J_SINGLE;
                } else if ch == b'`' {
                    st = J_TEMPLATE;
                } else if ch != b'.' && (js_word(ch) || ch == b'#') {
                    st = J_WORD;
                } else if l.starts_with(b"<!--") || l.starts_with(b"-->") {
                    st = J_LINE;
                } else if operator(ch) {
                    if let Some(o) = a.open.last_mut() {
                        if ch == b'{' {
                            o.1 = o.1.saturating_add(1);
                        } else if ch == b'}' {
                            o.1 = o.1.saturating_sub(1);
                            if o.1 == 0 {
                                a.open.pop();
                                st = J_TEMPLATE;
                            }
                        }
                    }
                    c.to(i + 1, shown(J_SYMBOLS, a.place));
                }
            } else if st == B_DEFAULT {
                let l = c.line.get(i..).unwrap_or(&[]);
                if ch == b'"' {
                    st = B_STRING;
                } else if ch == b'\'' || l.starts_with(b"<!--") || l.starts_with(b"-->") {
                    st = B_LINE;
                } else if alnum(ch) || ch == b'_' {
                    st = B_WORD;
                } else if operator(ch) {
                    c.to(i + 1, shown(B_DEFAULT, a.place));
                }
            }
        }
        i += 1;
    }
    c.rest(shown(st, a.place));
    c.net = net;
    State { mode: st, flag: tag | (single as u8) << 2, hash: a.write(st), ..Default::default() }
}

/// The tag whose name ends here closes itself, as far as the original looks.
fn closes_itself(c: &Cx, from: usize) -> bool {
    let mut left = 200usize;
    let mut slash = false;
    let mut n = 0;
    let mut l = c.line.get(from.saturating_sub(1)..).unwrap_or(&[]).to_vec();
    loop {
        for &b in &l {
            if b == b'>' {
                return slash;
            }
            if left == 0 {
                return false;
            }
            left -= 1;
            slash = b == b'/';
        }
        slash = false;
        n += 1;
        match (c.ahead)(n) {
            Some(next) => l = next,
            None => return false,
        }
    }
}
