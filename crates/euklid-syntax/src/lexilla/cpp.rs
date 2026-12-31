//! LexCPP.cxx, for C and C++ and the languages like it: C#, Java, JavaScript, TypeScript, Go, Kotlin, Scala, Swift, Groovy and
//! Dart, with the original's settings. Which parts an #if leaves out has no colour of its own there, so it is not followed.
//!
//! On purpose otherwise than there, where the original is wrong: template literals of JavaScript, strings between three
//! quotes in the languages that have them, `10_000` as a number and `#name` in a class of JavaScript.

use super::*;

const DEFAULT: u8 = 0;
const COMMENT: u8 = 1;
const COMMENT_LINE: u8 = 2;
const COMMENT_DOC: u8 = 3;
const NUMBER: u8 = 4;
const WORD: u8 = 5;
const STRING: u8 = 6;
const CHARACTER: u8 = 7;
const PREPROCESSOR: u8 = 9;
pub(crate) const OPERATOR: u8 = 10;
const IDENTIFIER: u8 = 11;
const STRING_EOL: u8 = 12;
const VERBATIM: u8 = 13;
const REGEX: u8 = 14;
const COMMENT_LINE_DOC: u8 = 15;
const WORD2: u8 = 16;
const GLOBAL: u8 = 19;
const RAW: u8 = 20;
const TRIPLE: u8 = 21;
const PREPROCESSOR_COMMENT: u8 = 23;
const PREPROCESSOR_COMMENT_DOC: u8 = 24;
const USER_LITERAL: u8 = 25;

pub(crate) const COLOURS: &[(Class, &[u8])] = &[
    (Class::Comment, &[1, 2, 3, 15, 23, 24]),
    (Class::Keyword, &[5, 16]),
    (Class::Type, &[19]),
    (Class::String, &[6, 7, 12, 13, 20, 21, 25]),
    (Class::Number, &[4]),
    (Class::Operator, &[10]),
    (Class::Meta, &[9]),
];

/// In `flag`: the first line is behind.
const LATER: u8 = 1;
/// The line above ended with a backslash.
const GOES_ON: u8 = 2;
/// The last + or - stood twice, so a value is before it.
const DOUBLED: u8 = 4;
/// Inside the quotes of an #include.
const QUOTED: u8 = 8;
/// Three of these: ''' and not """.
const SINGLE: u8 = 16;

fn word(c: u8) -> bool {
    c >= 0x80 || alnum(c) || matches!(c, b'_' | b'$')
}
fn starts(c: u8) -> bool {
    word(c) && !digit(c)
}
fn like_space(st: u8) -> bool {
    st <= COMMENT_DOC || st == COMMENT_LINE_DOC
}

pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    let id = lx.id;
    let script = matches!(id, "javascript" | "typescript");
    let triple = !matches!(id, "cpp" | "go") && !script;
    let mut going = from.flag & GOES_ON != 0;
    let mut doubled = from.flag & DOUBLED != 0;
    let mut quoted = from.flag & QUOTED != 0;
    let mut three: &[u8; 3] = if from.flag & SINGLE != 0 { b"'''" } else { b"\"\"\"" };
    // How many { are open in each ${ } of a template; how a raw string ends.
    let kept = held(from.n);
    let mut open: Vec<u8> = Vec::new();
    let mut end: Vec<u8> = Vec::new();
    if from.mode == RAW && !script {
        end = kept.to_vec();
    } else {
        open = kept.to_vec();
    }
    let mut last = if from.inner == 0 { b' ' } else { from.inner };
    let mut visible = false;
    let mut include = false;
    let mut class = false;
    let mut raw = false;
    c.st = match from.mode {
        PREPROCESSOR | COMMENT_LINE | COMMENT_LINE_DOC if !going => DEFAULT,
        IDENTIFIER | REGEX | STRING_EOL => DEFAULT,
        st => st,
    };
    if from.flag & LATER == 0 && c.is("#!") {
        c.set(COMMENT_LINE);
        c.fwd(1);
    }
    going = false;
    while c.more() {
        let (ch, next, prev) = (c.ch(), c.next(), c.prev());
        if ch == b'\\' && next == b'\n' {
            going = true;
            break;
        }
        match c.st {
            OPERATOR => c.set(DEFAULT),
            NUMBER if !(word(ch) || matches!(ch, b'.' | b'\'') || (matches!(prev, b'e' | b'E' | b'p' | b'P') && matches!(ch, b'+' | b'-'))) => c.set(DEFAULT),
            USER_LITERAL if !(word(ch) || ch == b'.') => c.set(DEFAULT),
            IDENTIFIER if !word(ch) => {
                let w = c.word();
                if let Some((_, st)) = [(1, WORD), (2, WORD2), (4, GLOBAL)].iter().find(|(k, _)| lx.words.has(*k, w)) {
                    c.st = *st;
                }
                if ch == b'"' || ch == b'\'' {
                    let is_raw = ch == b'"' && prev == b'R' && !matches!(next, b' ' | b')' | b'\\' | b'\t' | 11 | 12 | b'\n');
                    let w = if is_raw { &w[..w.len() - 1] } else { w };
                    let prefix = matches!(w, b"" | b"L" | b"u" | b"U") || (ch == b'"' && w == b"u8");
                    if !prefix {
                        // s"..." of Scala and r'...' of Dart have no colour there.
                        if w.len() <= 3 && c.st == IDENTIFIER && ((id == "scala" && ch == b'"') || (id == "dart" && w == b"r")) {
                            c.st = STRING;
                        }
                        c.set(DEFAULT);
                    } else if is_raw {
                        c.st = RAW;
                        c.set(DEFAULT);
                        raw = true;
                    } else {
                        c.st = if ch == b'"' { STRING } else { CHARACTER };
                    }
                } else {
                    c.set(DEFAULT);
                }
            }
            PREPROCESSOR => {
                if quoted {
                    quoted = !(matches!(ch, b'>' | b'"') || c.at_end());
                } else if (include && ch == b'<') || ch == b'"' {
                    quoted = true;
                } else if c.is("/*") {
                    c.set(if c.is("/**") || c.is("/*!") { PREPROCESSOR_COMMENT_DOC } else { PREPROCESSOR_COMMENT });
                    c.fwd(1);
                } else if c.is("//") {
                    c.set(DEFAULT);
                }
            }
            PREPROCESSOR_COMMENT | PREPROCESSOR_COMMENT_DOC if c.is("*/") => {
                c.fwd(1);
                c.fwd_set(PREPROCESSOR);
                continue;
            }
            COMMENT | COMMENT_DOC if c.is("*/") => {
                c.fwd(1);
                c.fwd_set(DEFAULT);
            }
            // A tag: its first letter is passed over.
            COMMENT_DOC if (ch == b'<' && !space(next) && next != b'/') || (ch == b'/' && prev == b'<') => c.fwd(1),
            STRING | CHARACTER => {
                let quote = if c.st == STRING { b'"' } else { b'\'' };
                if c.at_end() {
                    c.st = STRING_EOL;
                } else if include && c.st == STRING {
                    if ch == b'>' {
                        c.fwd_set(DEFAULT);
                        include = false;
                    }
                } else if ch == b'\\' {
                    if c.st == STRING || matches!(next, b'"' | b'\'' | b'\\') {
                        c.fwd(1);
                    }
                } else if ch == quote {
                    if next == b'_' {
                        c.st = USER_LITERAL;
                    } else {
                        c.fwd_set(DEFAULT);
                    }
                }
            }
            RAW => {
                if script {
                    if ch == b'`' {
                        c.fwd_set(DEFAULT);
                    } else if ch == b'\\' {
                        c.fwd(1);
                    } else if c.is("${") {
                        open.push(1);
                        c.set(OPERATOR);
                        c.fwd(1);
                    }
                } else if c.line[c.i.min(c.len())..].starts_with(&end) {
                    c.fwd(end.len());
                    c.set(DEFAULT);
                    end.clear();
                }
            }
            REGEX => {
                if !class && ch == b'/' {
                    c.fwd(1);
                    while c.ch().is_ascii_lowercase() {
                        c.fwd(1);
                    }
                    c.set(DEFAULT);
                } else if ch == b'\\' {
                    c.fwd(1);
                } else if matches!(ch, b'[' | b']') {
                    class = ch == b'[';
                }
            }
            VERBATIM if ch == b'"' => {
                if next == b'"' {
                    c.fwd(1);
                } else {
                    c.fwd_set(DEFAULT);
                }
            }
            TRIPLE => {
                if ch == b'\\' && matches!(id, "groovy" | "dart" | "java") && matches!(next, b'"' | b'\'' | b'\\') {
                    c.fwd(1);
                } else if c.line[c.i.min(c.len())..].starts_with(three) {
                    while c.ch() == three[0] {
                        c.fwd(1);
                    }
                    c.set(DEFAULT);
                }
            }
            _ => {}
        }
        if c.st == DEFAULT {
            let (ch, next) = (c.ch(), c.next());
            if c.is("@\"") {
                c.set(VERBATIM);
                c.fwd(1);
            } else if id == "csharp" && c.is("@$\"") {
                c.set(VERBATIM);
                c.fwd(2);
            } else if triple && (c.is("\"\"\"") || (c.is("'''") && matches!(id, "groovy" | "dart"))) {
                three = if ch == b'"' { b"\"\"\"" } else { b"'''" };
                c.set(TRIPLE);
                c.fwd(2);
            } else if ch == b'`' && (script || id == "go") {
                c.set(RAW);
                end = vec![b'`'];
            } else if digit(ch) || (ch == b'.' && digit(next)) {
                c.set(NUMBER);
            } else if starts(ch) || ch == b'@' {
                c.set(IDENTIFIER);
            } else if c.is("/*") {
                c.set(if c.is("/**") || c.is("/*!") { COMMENT_DOC } else { COMMENT });
                c.fwd(1);
            } else if c.is("//") {
                c.set(if (c.is("///") && !c.is("////")) || c.is("//!") { COMMENT_LINE_DOC } else { COMMENT_LINE });
            } else if ch == b'/' && begins_regex(c, last, doubled) {
                c.set(REGEX);
                class = false;
            } else if ch == b'"' {
                c.set(if raw { RAW } else { STRING });
                if raw {
                    let rest = &c.line[c.i + 1..];
                    let n = rest.iter().position(|&c| c == b'(').unwrap_or(rest.len());
                    end = [b")", &rest[..n], b"\""].concat();
                }
                include = false;
            } else if include && ch == b'<' {
                c.set(STRING);
            } else if ch == b'\'' {
                c.set(CHARACTER);
            } else if ch == b'#' && !visible && !(script && starts(next)) {
                c.set(PREPROCESSOR);
                c.fwd(1);
                while blank(c.ch()) {
                    c.fwd(1);
                }
                include = c.is("include");
            } else if operator(ch) {
                c.set(OPERATOR);
                if let (Some(n), b'{' | b'}') = (open.last_mut(), ch) {
                    if ch == b'{' {
                        *n = n.saturating_add(1);
                    } else {
                        *n -= 1;
                        if *n == 0 {
                            open.pop();
                            c.fwd_set(RAW);
                            continue;
                        }
                    }
                }
            }
        }
        raw = false;
        let ch = c.ch();
        if matches!(ch, b'+' | b'-') {
            doubled = c.prev() == ch;
        }
        if !space(ch) && !like_space(c.st) {
            last = ch;
            visible = true;
        }
        c.fwd(1);
    }
    c.rest(c.st);
    // Of the last letter only what a pattern may follow matters.
    let last = match last {
        b'+' | b'-' => last,
        b'(' | b'[' | b'{' | b'=' | b',' | b':' | b';' | b'!' | b'%' | b'^' | b'&' | b'*' | b'|' | b'?' | b'~' | b'>' | b' ' => 0,
        _ => b'x',
    };
    let mut flag = LATER;
    for (on, bit) in [
        (going, GOES_ON),
        (doubled && matches!(last, b'+' | b'-'), DOUBLED),
        (going && quoted, QUOTED),
        (c.st == TRIPLE && three == b"'''", SINGLE),
    ] {
        flag |= if on { bit } else { 0 };
    }
    let mode = match c.st {
        COMMENT | COMMENT_DOC | VERBATIM | RAW | TRIPLE | PREPROCESSOR_COMMENT | PREPROCESSOR_COMMENT_DOC => c.st,
        st if going => st,
        _ => DEFAULT,
    };
    State { mode, inner: last, flag, n: hold(if mode == RAW && !script { &end } else { &open }), ..Default::default() }
}

/// Whether the `/` here starts a pattern: not after a value, and only when it ends in this line.
fn begins_regex(c: &Cx, last: u8, doubled: bool) -> bool {
    let after = || {
        let before = &c.line[..c.i];
        let n = before.iter().rposition(|&c| !blank(c)).map_or(0, |p| p + 1);
        before[..n].ends_with(b"return")
    };
    (b"([{=,:;!%^&*|?~+-> ".contains(&last) || after())
        && !(matches!(last, b'+' | b'-') && doubled)
        && c.line[c.i + 1..].contains(&b'/')
}
