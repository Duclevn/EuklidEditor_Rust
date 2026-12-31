//! LexPerl.cxx. Perl can only be told apart by what came before: whether `/` divides or opens a pattern hangs on the last
//! word, the bracket it closed and what stood before that one. `tail` keeps as much of the lines above as that needs.

use super::back::Back;
use super::{alnum, blank, digit, held, hold, space, Cx};
use crate::{Lexer, State};

const DEFAULT: u8 = 0;
const ERROR: u8 = 1;
const COMMENT: u8 = 2;
const POD: u8 = 3;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const CHARACTER: u8 = 7;
const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const SCALAR: u8 = 12;
const ARRAY: u8 = 13;
const HASH: u8 = 14;
const SYMBOLTABLE: u8 = 15;
const REGEX: u8 = 17;
const REGSUBST: u8 = 18;
const BACKTICKS: u8 = 20;
const DATASECTION: u8 = 21;
const HERE_DELIM: u8 = 22;
const HERE_Q: u8 = 23;
const HERE_QQ: u8 = 24;
const HERE_QX: u8 = 25;
const STRING_Q: u8 = 26;
const STRING_QQ: u8 = 27;
const STRING_QX: u8 = 28;
const STRING_QR: u8 = 29;
const STRING_QW: u8 = 30;
const SUB_PROTOTYPE: u8 = 40;
const FORMAT_IDENT: u8 = 41;
const FORMAT: u8 = 42;
const STRING_VAR: u8 = 43;
const XLAT: u8 = 44;
const VAR: u8 = STRING_VAR - STRING;

/// Numbers: 1 to 3 have no point, 6 and 7 are strings.
const BINARY: u8 = 1;
const OCTAL: u8 = 2;
const EXPONENT: u8 = 3;
const HEX: u8 = 4;
const DECIMAL: u8 = 5;
const VECTOR: u8 = 6;
const V_VECTOR: u8 = 7;
const BAD: u8 = 8;

#[derive(Clone, Copy, PartialEq)]
enum Before {
    Other,
    Operator,
    Keyword,
}

fn word(c: u8) -> bool {
    alnum(c) || c == b'_' || c >= 0x80
}
fn starts(c: u8) -> bool {
    word(c) && !digit(c)
}
fn letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}
fn opposite(c: u8) -> u8 {
    match c {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b'<' => b'>',
        c => c,
    }
}

#[derive(Clone, Copy, Default)]
struct Quote {
    rep: i32,
    count: i32,
    up: u8,
    down: u8,
}
impl Quote {
    fn new(rep: i32) -> Self {
        Quote { rep, ..Default::default() }
    }
    fn open(&mut self, c: u8) {
        self.count += 1;
        self.up = c;
        self.down = opposite(c);
    }
}

#[derive(Default)]
struct Here {
    state: u8,
    quote: u8,
    quoted: bool,
    strip: bool,
    delimiter: Vec<u8>,
}

fn skip_blank(b: &Back, p: &mut usize) {
    while *p > 0 && matches!(b.style(*p), DEFAULT | COMMENT) {
        *p -= 1;
    }
}

/// A word that stands where a name is wanted: 1 after `->`, `::` or `sub`; 2 before `=>` or inside `{ }`.
fn bareword(b: &Back, mut fw: usize, before: Before, back: usize) -> u8 {
    if before == Before::Other {
        return 0;
    }
    let mut result = 0;
    let bk = back.wrapping_sub(1);
    let ch = b.get(bk);
    let earlier = |n: usize, s: &[u8]| bk.checked_sub(n).is_some_and(|p| b.matches(p, s));
    let brace = ch == b'{' && back > b.base;
    if !brace
        && ((ch == b'&' && b.get(bk.wrapping_sub(1)) != b'&')
            || earlier(1, b"->")
            || earlier(1, b"::")
            || earlier(2, b"sub")
            || earlier(5, b"method"))
    {
        result |= 1;
    }
    if b"{([,".contains(&ch) {
        while blank(b.get(fw)) {
            fw += 1;
        }
        if (b.get(fw) == b'}' && brace) || b.matches(fw, b"=>") {
            result |= 2;
        }
    }
    result
}

/// The lexeme that ends at `bk` or before: its start, length and style.
fn lexeme(b: &Back, mut bk: usize) -> (usize, usize, u8) {
    skip_blank(b, &mut bk);
    if bk == 0 {
        return (0, 0, DEFAULT);
    }
    let (style, end) = (b.style(bk), bk);
    while bk > 0 && b.style(bk - 1) == style {
        bk -= 1;
    }
    (bk, end + 1 - bk, style)
}

/// The style before the `{` that a `}` closes.
fn before_pair(b: &Back, mut bk: usize) -> u8 {
    let mut open = 1;
    while bk > 1 {
        bk -= 1;
        if b.style(bk) == OPERATOR {
            match b.get(bk) {
                b';' => break,
                b'}' => open += 1,
                b'{' => {
                    open -= 1;
                    if open == 0 {
                        bk -= 1;
                        skip_blank(b, &mut bk);
                        return b.style(bk);
                    }
                }
                _ => {}
            }
        }
    }
    DEFAULT
}

/// What a name follows: 1 it is `<name>`, 2 `->` or `::`, 3 another word, 0 nothing.
fn name_follows(b: &Back, mut bk: usize) -> u8 {
    if b.get(bk) == b'>' {
        return 1;
    }
    while bk > 0 && b.style(bk) == IDENTIFIER {
        bk -= 1;
    }
    after_operators(b, bk)
}
fn after_operators(b: &Back, mut bk: usize) -> u8 {
    while bk > 0 {
        match b.style(bk) {
            DEFAULT | COMMENT => {}
            OPERATOR => {
                if b.matches(bk - 1, b"->") || b.matches(bk - 1, b"::") {
                    return 2;
                }
            }
            _ => return 3,
        }
        bk -= 1;
    }
    0
}

/// Whether a `(` starts the prototype of a `sub`.
fn prototype(b: &Back, mut bk: usize) -> bool {
    let mut state = 0;
    loop {
        let (pos2, len2, style2) = lexeme(b, bk);
        let (pos1, len1, style1) = if len2 == 0 { (0, 0, 0) } else { lexeme(b, pos2.saturating_sub(1)) };
        if len1 == 0 || len2 == 0 {
            return false;
        }
        if style1 == OPERATOR && len1 == 1 && b.get(pos1) == b':' {
            if style2 != IDENTIFIER && style2 != WORD {
                return false;
            }
            if len2 == 9 && b.matches(pos2, b"prototype") {
                if state != 0 {
                    return false;
                }
                state = 1;
            } else {
                if state != 1 && state != 2 {
                    return false;
                }
                state = 2;
            }
        } else if style1 == OPERATOR && len1 == 2 && b.matches(pos1, b"::") {
            if style2 != IDENTIFIER {
                return false;
            }
            state = 3;
        } else {
            return matches!(style1, WORD | IDENTIFIER)
                && ((len1 == 3 && b.matches(pos1, b"sub")) || (len1 == 6 && b.matches(pos1, b"method")))
                && style2 == IDENTIFIER;
        }
        bk = pos1.saturating_sub(1);
    }
}

/// Colours the variables in the next `max` letters of a string.
fn interpolate(b: &mut Back, mut max: usize, pattern: bool) {
    let get = |b: &Back, k: usize| b.at(k as isize);
    while max > 0 {
        let mut var = false;
        let mut n = 0;
        if max > 1 && matches!(b.ch(), b'$' | b'@') {
            let mut braces = false;
            n = 1;
            if b.ch() == b'$' && b.next() == b'#' {
                n += 1;
            }
            while max > n && get(b, n) == b'$' {
                n += 1;
            }
            if max > n && get(b, n) == b'{' {
                n += 1;
                braces = true;
            }
            if max > n {
                let c = get(b, n);
                if starts(c) {
                    n += 1;
                    var = true;
                    while max > n && word(get(b, n)) {
                        n += 1;
                    }
                } else if braces && digit(c) && n == 2 {
                    n += 1;
                    var = true;
                }
            }
            if braces {
                if max > n && get(b, n) == b'}' {
                    n += 1;
                } else {
                    var = false;
                }
            }
        }
        if !var && max > 1 {
            let c = b.next();
            if b.ch() == b'$' {
                n = 1;
                if digit(c) {
                    n += 1;
                    var = true;
                    while max > n && digit(get(b, n)) {
                        n += 1;
                    }
                } else if b"\"$;<>&`'+,./\\%:=~!?@[]".contains(&c) || (!pattern && b"()|".contains(&c)) {
                    n += 1;
                    var = true;
                } else if c == b'^' {
                    n += 1;
                    if max > n && b"ACDEFHILMNOPRSTVWX".contains(&get(b, n)) {
                        n += 1;
                        var = true;
                    }
                }
            } else if b.ch() == b'@' {
                n = 1;
                if !pattern && matches!(c, b'+' | b'-') {
                    n += 1;
                    var = true;
                }
            }
        }
        if var {
            if b.st < STRING_VAR {
                b.set(b.st + VAR);
            }
            b.fwd(n);
            max -= n;
        } else {
            if b.st >= STRING_VAR {
                b.set(b.st - VAR);
            }
            b.fwd(1);
            max -= 1;
        }
    }
    if b.st >= STRING_VAR {
        b.set(b.st - VAR);
    }
}

/// What the lines below may still look at: after a `;` nothing but that there was something, after a `,` the open brackets,
/// and of each closed pair what stood before it.
fn tail(b: &Back) -> Vec<u8> {
    let mut out = Back { buf: vec![b'\n'], sty: vec![DEFAULT], ..Default::default() };
    // Where the letters after each open `{` start.
    let mut open: Vec<usize> = Vec::new();
    let mut blank = true;
    let push = |out: &mut Back, c: u8, s: u8| {
        out.buf.push(c);
        out.sty.push(s);
    };
    // Cuts back to `from`, but keeps whether operators alone, `->` or something else stood there.
    let cut = |out: &mut Back, from: usize| {
        let seen = after_operators(out, out.buf.len() - 1);
        out.buf.truncate(from);
        out.sty.truncate(from);
        match seen {
            2 => {
                out.buf.extend_from_slice(b"\n->\n");
                out.sty.extend_from_slice(&[DEFAULT, OPERATOR, OPERATOR, DEFAULT]);
            }
            3 => {
                out.buf.extend_from_slice(b"\nx\n");
                out.sty.extend_from_slice(&[DEFAULT, CHARACTER, DEFAULT]);
            }
            _ => {}
        }
    };
    let first = if b.base > 0 { 1 } else { 0 };
    for p in first..b.buf.len() {
        let (c, s) = (b.buf[p], b.sty[p]);
        match s {
            DEFAULT | COMMENT => {
                blank = true;
                continue;
            }
            OPERATOR => {
                match c {
                    b';' => {
                        cut(&mut out, 1);
                        open.clear();
                    }
                    b',' => {
                        let from = open.last().copied().unwrap_or(1);
                        cut(&mut out, from);
                    }
                    b'{' => {
                        let from = open.last().copied().unwrap_or(1);
                        // The last lexeme stands before the bracket.
                        let last = lexeme(&out, out.buf.len() - 1);
                        let (lc, ls) = (out.get(last.0 + last.1.max(1) - 1), last.2);
                        if last.1 > 0 {
                            cut(&mut out, from);
                            push(&mut out, lc, ls);
                        }
                    }
                    b'}' => {
                        if let Some(from) = open.pop() {
                            cut(&mut out, from);
                        }
                    }
                    _ => {}
                }
                if blank && *out.buf.last().unwrap() != b'\n' {
                    push(&mut out, b'\n', DEFAULT);
                }
                push(&mut out, c, s);
                if c == b'{' {
                    open.push(out.buf.len());
                }
            }
            _ => {
                if blank && *out.buf.last().unwrap() != b'\n' {
                    push(&mut out, b'\n', DEFAULT);
                }
                // Of long texts one letter is enough.
                let named = matches!(s, WORD | IDENTIFIER);
                if named || blank || *out.sty.last().unwrap() != s {
                    push(&mut out, c, s);
                }
            }
        }
        blank = false;
    }
    if out.buf.len() > 400 {
        let from = out.buf.len() - 200;
        out.buf.drain(1..from);
        out.sty.drain(1..from);
    }
    if out.sty.last() == Some(&DEFAULT) && out.buf.len() > 1 {
        out.buf.pop();
        out.sty.pop();
    }
    if blank {
        push(&mut out, b'\n', DEFAULT);
    }
    out.buf.extend_from_slice(&out.sty);
    out.buf
}

/// What the state holds beside the tail.
fn read(state: State) -> (Quote, Here, Before, Vec<u8>) {
    let h = held(state.n);
    let Some((head, rest)) = h.split_at_checked(16) else { return (Quote::new(1), Here::default(), Before::Other, Vec::new()) };
    let four = |k: usize| i32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]);
    let n = head[15] as usize;
    let here = Here { state: head[10], quote: head[11], quoted: head[12] & 1 != 0, strip: head[12] & 2 != 0, delimiter: rest[..n].to_vec() };
    let before = [Before::Other, Before::Operator, Before::Keyword][head[13] as usize % 3];
    (Quote { rep: four(0), count: four(4), up: head[8], down: head[9] }, here, before, rest[n..].to_vec())
}
fn write(st: u8, q: Quote, here: &Here, before: Before, tail: &[u8]) -> State {
    let mut v = Vec::with_capacity(16 + tail.len());
    let quoted = matches!(st, STRING | CHARACTER | BACKTICKS | REGEX | REGSUBST | XLAT | STRING_Q..=STRING_QW);
    let q = if quoted { q } else { Quote::new(1) };
    v.extend_from_slice(&q.rep.to_le_bytes());
    v.extend_from_slice(&q.count.to_le_bytes());
    v.extend_from_slice(&[q.up, q.down]);
    let nothing = Here::default();
    let here = if here.state == 0 { &nothing } else { here };
    v.extend_from_slice(&[here.state, here.quote, here.quoted as u8 | (here.strip as u8) << 1, before as u8, 0, here.delimiter.len() as u8]);
    v.extend_from_slice(&here.delimiter);
    v.extend_from_slice(tail);
    State { mode: st, n: hold(&v), ..Default::default() }
}

/// Styles whose letters are no part of the program: nothing below them looks back at more than the style.
fn apart(st: u8) -> bool {
    matches!(st, POD | HERE_Q | HERE_QQ | HERE_QX | FORMAT)
}

pub(crate) fn line(lx: &Lexer, state: State, cx: &mut Cx) -> State {
    if state.mode == DATASECTION {
        cx.rest(DATASECTION);
        cx.st = DATASECTION;
        return super::keep(DATASECTION);
    }
    let (mut quote, mut here, mut before, old) = read(state);
    let mut b = Back::new(&old, cx.line, state.mode);
    let mut back = b.base;
    if before != Before::Other {
        let mut p = b.base.saturating_sub(1);
        skip_blank(&b, &mut p);
        back = p + 1;
    }
    let (mut num, mut dots) = (DECIMAL, 0);
    while b.more() {
        let c = b.ch();
        match b.st {
            OPERATOR => {
                b.set(DEFAULT);
                before = Before::Operator;
                back = b.i;
            }
            IDENTIFIER => {
                if (!word(c) && c != b'\'') || b.is("..") || b.prev() == b'>' {
                    b.set(DEFAULT);
                }
            }
            WORD => {
                if !word(c) {
                    match &b.buf[b.seg..b.i] {
                        b"__DATA__" | b"__END__" => {
                            b.st = DATASECTION;
                            b.i = b.buf.len();
                            break;
                        }
                        b"format" => {
                            b.set(FORMAT_IDENT);
                            here.state = 0;
                        }
                        _ => b.set(DEFAULT),
                    }
                    before = Before::Keyword;
                    back = b.i;
                }
            }
            SCALAR | ARRAY | HASH | SYMBOLTABLE => {
                if b.is("::") {
                    b.fwd(1);
                } else if !(alnum(c) || b"#$_'".contains(&c) || c >= 0x80) {
                    if b.i - b.seg == 1 {
                        b.fwd(1);
                    }
                    b.set(DEFAULT);
                }
            }
            NUMBER => {
                let mut on = false;
                let mut operator = false;
                if c == b'.' {
                    if b.next() == b'.' {
                    } else if num <= EXPONENT {
                        operator = true;
                    } else {
                        dots += 1;
                        if num == DECIMAL {
                            if dots <= 1 {
                                on = true;
                            } else if digit(b.next()) {
                                num = VECTOR;
                                on = true;
                            }
                        } else if num == HEX {
                            if dots <= 1 && b.next().is_ascii_hexdigit() {
                                on = true;
                            } else {
                                operator = true;
                            }
                        } else if digit(b.next()) {
                            on = true;
                        }
                    }
                } else if c == b'_' {
                    on = true;
                } else if num == DECIMAL {
                    if matches!(c, b'E' | b'e') {
                        num = EXPONENT;
                        if matches!(b.next(), b'+' | b'-') {
                            b.fwd(1);
                        }
                        on = true;
                    } else if digit(c) {
                        on = true;
                    }
                } else if num == HEX {
                    if matches!(c, b'P' | b'p') {
                        num = EXPONENT;
                        if matches!(b.next(), b'+' | b'-') {
                            b.fwd(1);
                        }
                        on = true;
                    } else if c.is_ascii_hexdigit() {
                        on = true;
                    }
                } else if num == VECTOR || num == V_VECTOR {
                    if digit(c) {
                        on = true;
                    } else if word(c) && dots == 0 {
                        b.st = IDENTIFIER;
                        on = true;
                    }
                } else if digit(c) {
                    if !(num == EXPONENT || (num == OCTAL && c <= b'7') || (num == BINARY && c <= b'1')) {
                        num = BAD;
                    }
                    on = true;
                }
                if operator {
                    b.set(OPERATOR);
                } else if !on {
                    b.st = match num {
                        VECTOR | V_VECTOR => STRING,
                        BAD => ERROR,
                        _ => NUMBER,
                    };
                    b.set(DEFAULT);
                }
            }
            COMMENT => {
                if b.at_start() {
                    b.set(DEFAULT);
                }
            }
            HERE_DELIM => {
                if here.state == 0 {
                    let mut delim = b.next();
                    let mut skip = 0;
                    here = Here { state: 1, quote: delim, ..Default::default() };
                    if delim == b'~' {
                        b.fwd(1);
                        here.strip = true;
                        delim = b.next();
                        here.quote = delim;
                    }
                    if blank(delim) {
                        let mut i = b.i + 1;
                        while blank(delim) {
                            i += 1;
                            delim = b.get(i);
                        }
                        skip = i - b.i - 1;
                    }
                    if matches!(delim, b'\'' | b'"' | b'`') {
                        b.fwd(skip + 1);
                        here.quote = delim;
                        here.quoted = true;
                    } else if skip > 0 || digit(b.next()) || b"=$@".contains(&b.next()) {
                        b.st = OPERATOR;
                        b.fwd_set(DEFAULT);
                        before = Before::Operator;
                        back = b.i;
                        here.state = 0;
                    } else if here.quote == b'\\' {
                        b.fwd(1);
                    }
                } else if here.state == 1 {
                    before = Before::Other;
                    if here.quoted {
                        if c == here.quote {
                            b.fwd_set(DEFAULT);
                        } else if !b.at_end() {
                            if c == b'\\' && b.next() == here.quote {
                                b.fwd(1);
                            }
                            here.delimiter.push(b.ch());
                        }
                    } else if alnum(c) || c == b'_' {
                        here.delimiter.push(c);
                    } else {
                        b.set(DEFAULT);
                    }
                    if here.delimiter.len() >= 251 {
                        b.set(ERROR);
                        here.state = 0;
                    }
                }
            }
            HERE_Q | HERE_QQ | HERE_QX => {
                b.complete();
                if here.strip {
                    while blank(b.ch()) {
                        b.fwd(1);
                    }
                }
                if b.matches(b.i, &here.delimiter) && b.i + here.delimiter.len() == b.end() {
                    b.fwd(here.delimiter.len());
                    b.set(DEFAULT);
                    before = Before::Other;
                    here.state = 0;
                } else if b.st == HERE_Q {
                    b.i = b.end();
                } else {
                    while !b.at_end() {
                        let n = b.buf[b.i..b.end()].iter().position(|&c| c == b'\\');
                        let all = b.end() - b.i;
                        interpolate(&mut b, n.unwrap_or(all), false);
                        if n.is_some() {
                            b.fwd(1);
                            if !b.at_end() {
                                b.fwd(1);
                            }
                        }
                    }
                }
            }
            POD => {
                if b.at_start() && b.is("=cut") {
                    b.fwd(4);
                    b.set(DEFAULT);
                } else {
                    b.i = b.end();
                }
            }
            REGEX | STRING_QR => {
                if quote.rep <= 0 {
                    if !letter(c) {
                        b.set(DEFAULT);
                    }
                } else if quote.up == 0 && !space(c) {
                    quote.open(c);
                } else {
                    let (mut n, mut escape) = (0, false);
                    loop {
                        let c = b.at(n as isize);
                        if c == 0 || space(c) {
                            break;
                        } else if c == b'\\' && quote.up != b'\\' {
                            escape = true;
                            break;
                        } else if c == quote.down {
                            quote.count -= 1;
                            if quote.count == 0 {
                                quote.rep -= 1;
                                break;
                            }
                        } else if c == quote.up {
                            quote.count += 1;
                        }
                        n += 1;
                    }
                    if n > 0 {
                        if quote.up != b'\'' {
                            interpolate(&mut b, n, true);
                        } else {
                            b.fwd(n);
                        }
                    }
                    if escape {
                        b.fwd(1);
                    }
                }
            }
            REGSUBST | XLAT => {
                if quote.rep <= 0 {
                    if !letter(c) {
                        b.set(DEFAULT);
                    }
                } else if quote.up == 0 && !space(c) {
                    quote.open(c);
                } else {
                    let (mut n, mut end) = (0, 0);
                    let pattern = quote.rep == 2;
                    loop {
                        let c = b.at(n as isize);
                        if c == 0 {
                            break;
                        }
                        if c == b'\\' && quote.up != b'\\' {
                            end = 2;
                            break;
                        } else if quote.count == 0 && quote.rep == 1 {
                            if space(c) {
                            } else if c == b'#' && blank(b.at(n as isize - 1)) {
                                end = 3;
                            } else {
                                quote.open(c);
                            }
                            break;
                        } else if c == quote.down {
                            quote.count -= 1;
                            if quote.count == 0 {
                                quote.rep -= 1;
                                end = 1;
                            }
                            if quote.up == quote.down {
                                quote.count += 1;
                            }
                            if end == 1 {
                                break;
                            }
                        } else if c == quote.up {
                            quote.count += 1;
                        } else if space(c) {
                            break;
                        }
                        n += 1;
                    }
                    if n > 0 {
                        if b.st == REGSUBST && quote.up != b'\'' {
                            interpolate(&mut b, n, pattern);
                        } else {
                            b.fwd(n);
                        }
                    }
                    if end == 2 {
                        b.fwd(1);
                    } else if end == 3 {
                        b.set(DEFAULT);
                    }
                }
            }
            STRING_Q | STRING_QQ | STRING_QX | STRING_QW | STRING | CHARACTER | BACKTICKS => {
                if quote.down == 0 && !space(c) {
                    quote.open(c);
                } else {
                    let (mut n, mut end) = (0, 0);
                    loop {
                        let c = b.at(n as isize);
                        if c == 0 || space(c) {
                            break;
                        } else if c == b'\\' && quote.up != b'\\' {
                            end = 2;
                            break;
                        } else if c == quote.down {
                            quote.count -= 1;
                            if quote.count == 0 {
                                end = 3;
                                break;
                            }
                        } else if c == quote.up {
                            quote.count += 1;
                        }
                        n += 1;
                    }
                    if n > 0 {
                        if matches!(b.st, STRING | STRING_QQ | BACKTICKS) || (b.st == STRING_QX && quote.up != b'\'') {
                            interpolate(&mut b, n, false);
                        } else {
                            b.fwd(n);
                        }
                    }
                    if end == 2 {
                        b.fwd(1);
                    } else if end == 3 {
                        b.fwd_set(DEFAULT);
                    }
                }
            }
            SUB_PROTOTYPE => {
                let mut n = 0;
                while b"\\[$@%&*+];_ \t".contains(&b.at(n)) {
                    n += 1;
                }
                if b.at(n) == b')' {
                    b.fwd(n as usize);
                    b.fwd_set(DEFAULT);
                } else {
                    b.st = OPERATOR;
                    b.set(DEFAULT);
                }
            }
            FORMAT => {
                b.complete();
                if c == b'.' {
                    b.fwd(1);
                    if b.at_end() {
                        b.set(DEFAULT);
                    }
                }
                b.i = b.i.max(b.end());
            }
            ERROR if b.at_end() => b.set(DEFAULT),
            _ => {}
        }

        if b.st == FORMAT_IDENT {
            if blank(b.ch()) {
                b.st = DEFAULT;
                while blank(b.ch()) {
                    b.fwd(1);
                }
                b.set(FORMAT_IDENT);
            }
            if letter(b.ch()) || matches!(b.ch(), b'_' | b'=') {
                if b.ch() != b'=' {
                    b.fwd(1);
                    while alnum(b.ch()) || b.ch() == b'_' {
                        b.fwd(1);
                    }
                }
                while blank(b.ch()) {
                    b.fwd(1);
                }
                if b.ch() == b'=' {
                    b.fwd_set(DEFAULT);
                    here.state = 3;
                } else {
                    b.st = IDENTIFIER;
                    b.set(DEFAULT);
                }
            } else {
                b.st = DEFAULT;
            }
            before = Before::Other;
        }

        if b.at_end() && b.more() {
            if here.state == 1 {
                here.state = 2;
                let mut st = HERE_QQ;
                if here.quoted {
                    if b.st == HERE_DELIM {
                        b.st = ERROR;
                    }
                    st = match here.quote {
                        b'\'' => HERE_Q,
                        b'`' => HERE_QX,
                        _ => HERE_QQ,
                    };
                } else if here.quote == b'\\' {
                    st = HERE_Q;
                }
                b.set(st);
            } else if here.state == 3 {
                here.state = 0;
                b.set(FORMAT);
            }
        }

        if b.st == DEFAULT {
            fresh(lx, &mut b, &mut quote, &mut here, &mut before, &mut back, &mut num, &mut dots);
        }
        b.fwd(1);
    }
    b.complete();
    b.colour(cx, cx.map);
    if b.st == COMMENT {
        b.st = DEFAULT;
    }
    if b.st == DATASECTION {
        return super::keep(DATASECTION);
    }
    let left = if apart(b.st) && apart(state.mode) { old } else { tail(&b) };
    write(b.st, quote, &here, before, &left)
}

/// What starts at a letter in plain code.
#[allow(clippy::too_many_arguments)]
fn fresh(lx: &Lexer, b: &mut Back, quote: &mut Quote, here: &mut Here, before: &mut Before, back: &mut usize, num: &mut u8, dots: &mut i32) {
    let (c, next) = (b.ch(), b.next());
    if digit(c) || (digit(next) && (c == b'.' || c == b'v')) {
        b.set(NUMBER);
        *before = Before::Other;
        *num = DECIMAL;
        *dots = 0;
        if c == b'0' {
            *num = match next {
                b'x' | b'X' => HEX,
                b'b' | b'B' => BINARY,
                n if digit(n) => OCTAL,
                _ => DECIMAL,
            };
            if *num != DECIMAL {
                b.fwd(1);
            }
        } else if c == b'v' {
            *num = V_VECTOR;
        }
    } else if word(c) {
        b.set(WORD);
        if b.prev() == b':' && b.at(-2) == b':' {
            b.st = IDENTIFIER;
        }
        let bk = b.i;
        let mut fw = b.i + 1;
        let alone = !word(next);
        if c == b's' && alone {
            b.st = REGSUBST;
            *quote = Quote::new(2);
        } else if c == b'm' && alone {
            b.st = REGEX;
            *quote = Quote::new(1);
        } else if c == b'q' && alone {
            b.st = STRING_Q;
            *quote = Quote::new(1);
        } else if c == b'y' && alone {
            b.st = XLAT;
            *quote = Quote::new(2);
        } else if b.is("tr") && !word(b.at(2)) {
            b.st = XLAT;
            *quote = Quote::new(2);
            b.fwd(1);
            fw += 1;
        } else if c == b'q' && b"qrwx".contains(&next) && !word(b.at(2)) {
            b.st = match next {
                b'q' => STRING_QQ,
                b'x' => STRING_QX,
                b'r' => STRING_QR,
                _ => STRING_QW,
            };
            *quote = Quote::new(1);
            b.fwd(1);
            fw += 1;
        } else if c == b'x' && (next == b'=' || alone || ((digit(b.prev()) || b")\"'".contains(&b.prev())) && digit(next))) {
            b.st = OPERATOR;
        }
        if b.st == WORD {
            while word(b.get(fw)) {
                fw += 1;
            }
            let end = fw.min(b.seg + 30);
            if !lx.words.has(1, &b.buf[b.seg..end]) {
                b.st = IDENTIFIER;
            }
        }
        if b.st != IDENTIFIER && bk > 0 && bareword(b, fw, *before, *back) != 0 {
            b.st = IDENTIFIER;
        }
        *before = Before::Other;
    } else if c == b'#' {
        b.set(COMMENT);
        b.i = b.end() - 1;
    } else if c == b'"' {
        b.set(STRING);
        *quote = Quote::new(1);
        quote.open(c);
        *before = Before::Other;
    } else if c == b'\'' {
        if b.prev() == b'&' && starts(next) {
            b.set(IDENTIFIER);
        } else {
            b.set(CHARACTER);
            *quote = Quote::new(1);
            quote.open(c);
        }
        *before = Before::Other;
    } else if c == b'`' {
        b.set(BACKTICKS);
        *quote = Quote::new(1);
        quote.open(c);
        *before = Before::Other;
    } else if c == b'$' {
        b.set(SCALAR);
        if next == b'{' {
            b.fwd_set(OPERATOR);
        } else if space(next) {
            b.fwd_set(DEFAULT);
        } else {
            b.fwd(1);
            if b.is("``") || b.is("::") {
                b.fwd(1);
            }
        }
        *before = Before::Other;
    } else if c == b'@' {
        b.set(ARRAY);
        if letter(next) || b"#$_+-".contains(&next) || next >= 0x80 {
        } else if next == b':' && b.at(2) == b':' {
            b.fwd(2);
        } else if next == b'{' || next == b'[' {
            b.fwd_set(OPERATOR);
        } else {
            b.st = OPERATOR;
        }
        *before = Before::Other;
    } else if b"*/<%".contains(&c) {
        let doc = b.is("<<");
        b.complete();
        let pattern = wants_pattern(b, doc);
        *before = Before::Other;
        if doc {
            if b.is("<<>>") {
                b.set(OPERATOR);
                b.fwd(3);
            } else if pattern {
                b.set(HERE_DELIM);
                here.state = 0;
            } else {
                b.set(OPERATOR);
                b.fwd(1);
            }
        } else if c == b'*' {
            if pattern {
                b.set(SYMBOLTABLE);
                if next == b':' && b.at(2) == b':' {
                    b.fwd(2);
                } else if next == b'{' {
                    b.fwd_set(OPERATOR);
                } else {
                    b.fwd(1);
                }
            } else {
                b.set(OPERATOR);
                if next == b'*' {
                    b.fwd(1);
                }
            }
        } else if c == b'%' {
            if pattern {
                b.set(HASH);
                if letter(next) || b"#$_!^+-".contains(&next) || next >= 0x80 {
                    b.fwd(1);
                } else if next == b':' && b.at(2) == b':' {
                    b.fwd(2);
                } else if next == b'{' {
                    b.fwd_set(OPERATOR);
                } else {
                    b.st = OPERATOR;
                }
            } else {
                b.set(OPERATOR);
            }
        } else if c == b'<' {
            let n = if pattern && !b.is("<=>") { b.buf[b.i + 1..b.end()].iter().position(|&c| c == b'>') } else { None };
            match n {
                Some(n) => {
                    b.set(IDENTIFIER);
                    b.fwd(n + 1);
                }
                None => b.set(OPERATOR),
            }
        } else if pattern {
            b.set(REGEX);
            *quote = Quote::new(1);
            quote.open(c);
        } else {
            b.set(OPERATOR);
            if next == b'/' {
                b.fwd(1);
            }
        }
    } else if c == b'=' && letter(next) && b.at_start() {
        b.set(POD);
        *before = Before::Other;
    } else if c == b'-' && starts(next) {
        let mut fw = 2;
        if b"rwxoRWXOezsfdlpSbctugkTBMAC".contains(&next) && !word(b.at(2)) {
            b.set(WORD);
        } else {
            while word(b.at(fw)) {
                fw += 1;
            }
            b.set(OPERATOR);
        }
        if bareword(b, b.i + fw as usize, *before, *back) & 2 != 0 {
            b.st = IDENTIFIER;
        }
        *before = Before::Other;
    } else if c == b'(' && b.i > 0 {
        b.complete();
        if prototype(b, b.i - 1) {
            b.set(SUB_PROTOTYPE);
            *before = Before::Other;
        } else {
            b.set(OPERATOR);
        }
    } else if b"^&\\()-+=|{}[]:;>,?!.~".contains(&c) {
        b.set(OPERATOR);
        if b.is("..") {
            b.fwd(1);
            if b.next() == b'.' {
                b.fwd(1);
            }
        }
    } else if c == 4 || c == 26 {
        b.set(DATASECTION);
    }
}

/// Whether `/`, `<`, `*` or `%` starts something here, and is no operator.
fn wants_pattern(b: &Back, doc: bool) -> bool {
    let (c, next) = (b.ch(), b.next());
    let mut bk = b.i.saturating_sub(1);
    let spaced = b.style(bk) == DEFAULT;
    skip_blank(b, &mut bk);
    if bk == 0 {
        return true;
    }
    // After a word: an operator has room or a number after it.
    let divides = || match c {
        b'/' => space(next) || digit(next) || next == b'/',
        b'*' | b'%' => space(next) || digit(next) || b.is("**"),
        _ => space(next) || next == b'=',
    };
    match b.style(bk) {
        OPERATOR => match b.get(bk) {
            b')' | b']' => false,
            b'}' => !matches!(before_pair(b, bk), SCALAR | ARRAY | HASH | SYMBOLTABLE | OPERATOR),
            s @ (b'+' | b'-') => !(b.get(bk - 1) == s && b.get(bk.wrapping_sub(2)) != s),
            _ => true,
        },
        IDENTIFIER => match name_follows(b, bk) {
            1 | 2 => false,
            3 => !divides(),
            _ => true,
        },
        SCALAR => doc && spaced,
        WORD => {
            if c == b'/' {
                let end = bk + 1;
                while bk > 0 && b.style(bk - 1) == WORD {
                    bk -= 1;
                }
                if matches!(&b.buf[bk..end], b"elsif" | b"if" | b"split" | b"while") {
                    return true;
                }
            }
            !divides()
        }
        POD | HERE_Q | HERE_QQ | HERE_QX => true,
        _ => false,
    }
}
