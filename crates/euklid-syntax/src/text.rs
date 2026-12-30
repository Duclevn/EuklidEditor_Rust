//! The languages with a shape of their own: CSS, JSON, YAML, Markdown, INI and the like.

use crate::generic::{trim_end, trim_start};
use crate::{hash, is_word, Class, Lexer, Scan, State};

// ---- CSS, Less, SCSS --------------------------------------------------------------------------

pub(crate) fn css(lx: &Lexer, mut st: State, s: &mut Scan) -> State {
    // mode: 1 in a comment. n: brace depth. flag: 1 after the colon of a declaration.
    while !s.done() {
        let start = s.i;
        if st.mode == 1 {
            match s.find("*/") {
                Some(p) => {
                    s.i = p + 2;
                    s.take(start, Class::Comment);
                    st.mode = 0;
                }
                None => {
                    s.rest(Class::Comment);
                    return st;
                }
            }
            continue;
        }
        let c = s.peek(0);
        let value = st.flag == 1;
        match c {
            b'/' if s.peek(1) == b'*' => {
                s.i += 2;
                s.take(start, Class::Comment);
                st.mode = 1;
            }
            b'/' if s.peek(1) == b'/' && !lx.rules.line_comments.is_empty() && (start == 0 || s.line[start - 1] != b':') => s.rest(Class::Comment),
            b'"' | b'\'' => {
                s.i += 1;
                while !s.done() && s.peek(0) != c {
                    s.i += if s.peek(0) == b'\\' { 2 } else { 1 };
                }
                s.i = (s.i + 1).min(s.line.len());
                s.take(start, Class::String);
            }
            b'{' => {
                s.i += 1;
                s.take(start, Class::Operator);
                s.fold += 1;
                st.n += 1;
                st.flag = 0;
            }
            b'}' => {
                s.i += 1;
                s.take(start, Class::Operator);
                s.fold -= 1;
                st.n = st.n.saturating_sub(1);
                st.flag = 0;
            }
            b';' => {
                s.i += 1;
                s.take(start, Class::Operator);
                st.flag = 0;
            }
            b'@' => {
                s.i += 1;
                s.i += s.word(b"-");
                s.take(start, Class::Meta);
            }
            b'!' => {
                s.i += 1;
                s.i += s.word(b"");
                s.take(start, Class::Meta);
            }
            b'$' => {
                s.i += 1;
                s.i += s.word(b"-");
                s.take(start, Class::Variable);
            }
            b'#' if s.peek(1) == b'{' => s.i += 2,
            b'#' | b'.' if !value && (is_word(s.peek(1)) || s.peek(1) == b'-') => {
                s.i += 1;
                s.i += s.word(b"-");
                s.take(start, Class::Type);
            }
            b'#' if value => {
                s.i += 1;
                s.i += s.word(b"");
                s.take(start, Class::Constant);
            }
            b':' => {
                // Inside a block "name: value" is a declaration unless a '{' follows on the line.
                let rest = &s.line[s.i + 1..];
                let selector = st.n == 0 || rest.iter().take_while(|&&b| b != b';' && b != b'}').any(|&b| b == b'{');
                s.i += 1;
                if selector {
                    while s.peek(0) == b':' {
                        s.i += 1;
                    }
                    s.i += s.word(b"-");
                    s.take(start, Class::Type);
                } else {
                    s.take(start, Class::Operator);
                    st.flag = 1;
                }
            }
            b'[' if !value => {
                while !s.done() && s.peek(0) != b']' {
                    s.i += 1;
                }
                s.i = (s.i + 1).min(s.line.len());
                s.take(start, Class::Attribute);
            }
            _ if is_word(c) || c == b'-' && (is_word(s.peek(1)) || s.peek(1) == b'-') => {
                s.i += s.word(b"-%.").max(1);
                while s.i > start + 1 && matches!(s.line[s.i - 1], b'.') {
                    s.i -= 1;
                }
                let class = if value {
                    Class::Constant
                } else if st.n > 0 {
                    // A nested selector or a property name: it is a property when a colon follows.
                    let after = trim_start(&s.line[s.i..]);
                    if after.first() == Some(&b':') && !after.iter().take_while(|&&b| b != b';' && b != b'}').any(|&b| b == b'{') { Class::Property } else { Class::Tag }
                } else {
                    // Selectors stop at a class or an id.
                    if let Some(p) = s.line[start..s.i].iter().position(|&b| b == b'.') {
                        if p > 0 {
                            s.i = start + p;
                        }
                    }
                    Class::Tag
                };
                s.take(start, class);
            }
            _ => {
                s.i += 1;
                if c.is_ascii_punctuation() {
                    s.take(start, Class::Operator);
                }
            }
        }
    }
    st
}

// ---- JSON -------------------------------------------------------------------------------------

pub(crate) fn json(mut st: State, s: &mut Scan) -> State {
    while !s.done() {
        let start = s.i;
        if st.mode == 1 {
            match s.find("*/") {
                Some(p) => {
                    s.i = p + 2;
                    s.take(start, Class::Comment);
                    st.mode = 0;
                }
                None => {
                    s.rest(Class::Comment);
                    return st;
                }
            }
            continue;
        }
        let c = s.peek(0);
        match c {
            b'"' => {
                s.i += 1;
                while !s.done() && s.peek(0) != b'"' {
                    s.i += if s.peek(0) == b'\\' { 2 } else { 1 };
                }
                s.i = (s.i + 1).min(s.line.len());
                let key = trim_start(&s.line[s.i..]).first() == Some(&b':');
                s.take(start, if key { Class::Property } else { Class::String });
            }
            b'/' if s.peek(1) == b'/' => s.rest(Class::Comment),
            b'/' if s.peek(1) == b'*' => {
                s.i += 2;
                s.take(start, Class::Comment);
                st.mode = 1;
            }
            b'{' | b'[' | b'}' | b']' | b',' | b':' => {
                s.fold += matches!(c, b'{' | b'[') as i32 - matches!(c, b'}' | b']') as i32;
                s.i += 1;
                s.take(start, Class::Operator);
            }
            b' ' | b'\t' => s.i += 1,
            b'-' | b'+' | b'.' | b'0'..=b'9' => {
                s.i += 1;
                while s.peek(0).is_ascii_alphanumeric() || matches!(s.peek(0), b'.' | b'+' | b'-') {
                    s.i += 1;
                }
                s.take(start, Class::Number);
            }
            _ => {
                let n = s.word(b"$").max(1);
                let w = &s.line[start..start + n];
                let class = if matches!(w, b"true" | b"false" | b"null") {
                    Class::Boolean
                } else if trim_start(&s.line[start + n..]).first() == Some(&b':') {
                    Class::Property
                } else {
                    Class::Error
                };
                s.i += n;
                s.take(start, class);
            }
        }
    }
    st
}

// ---- YAML -------------------------------------------------------------------------------------

/// What Scintilla's YAML lexer tells apart, which the original shows: the first key of a line, a
/// value that is one keyword, number or reference, and comments. Everything else is plain.
pub(crate) fn yaml(lx: &Lexer, st: State, s: &mut Scan) -> State {
    let indent = s.line.iter().take_while(|&&b| b == b' ').count();
    // mode 1: a block of text whose parent is indented by n.
    if st.mode == 1 && (indent > st.n as usize || trim_start(s.line).is_empty()) {
        s.rest(Class::String);
        return st;
    }
    let plain = State::default();
    if s.at("---") || s.at("...") {
        s.rest(Class::Meta);
        return plain;
    }
    s.i = indent;
    match s.peek(0) {
        b'\t' => s.rest(Class::Error),
        b'#' => s.rest(Class::Comment),
        _ => {}
    }
    // The first of `what` or of a comment that is not between quotes.
    let find = |line: &[u8], from: usize, what: u8| {
        let mut quoted = false;
        (from..line.len()).find(|&i| match line[i] {
            b'"' | b'\'' => {
                quoted = !quoted;
                false
            }
            b'#' => !quoted && i > 0 && line[i - 1].is_ascii_whitespace(),
            b => b == what && !quoted,
        })
    };
    let Some(colon) = find(s.line, s.i, b':') else { return plain };
    if s.line[colon] == b'#' {
        s.i = colon;
        s.rest(Class::Comment);
        return plain;
    }
    s.token(indent, colon, Class::Property);
    s.token(colon, colon + 1, Class::Operator);
    s.i = colon + 1;
    s.skip_space();
    let start = s.i;
    let end = find(s.line, start, b'#').unwrap_or(s.line.len());
    let value = trim_end(&s.line[start.min(end)..end]);
    let mut next = plain;
    let class = match value {
        [] => None,
        [b'|' | b'>', how @ ..] => {
            if matches!(how, [] | [b'+' | b'-']) {
                next = State { mode: 1, n: indent as u32, ..Default::default() };
                None
            } else {
                Some(Class::Error)
            }
        }
        [b'&' | b'*', ..] => Some(Class::Link),
        v if lx.words.has(1, v) => Some(Class::Keyword),
        v if v.iter().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.' | b',')) => Some(Class::Number),
        _ => None,
    };
    if let Some(c) = class {
        s.token(start, start + value.len(), c);
    }
    s.i = end;
    if !s.done() {
        s.rest(Class::Comment);
    }
    next
}

// ---- Markdown ---------------------------------------------------------------------------------

pub(crate) fn markdown(st: State, s: &mut Scan) -> State {
    // mode 1: in a code fence of n characters `flag`. mode 2: front matter. mode 3: after the first line.
    let body = State { mode: 3, ..Default::default() };
    let t = trim_start(s.line);
    let indent = s.line.len() - t.len();
    if st.mode == 1 {
        let run = t.iter().take_while(|&&b| b == st.flag & 0x7f).count();
        if indent < 4 && run >= st.n as usize && trim_start(&t[run..]).is_empty() {
            s.rest(Class::String);
            return body;
        }
        s.rest(Class::String);
        return st;
    }
    if st.mode == 2 {
        let end = matches!(trim_end(s.line), b"---" | b"...");
        s.rest(Class::Meta);
        return if end { body } else { st };
    }
    if st.mode == 0 && trim_end(s.line) == b"---" {
        s.rest(Class::Meta);
        return State { mode: 2, ..Default::default() };
    }
    if indent < 4 {
        let c = t.first().copied().unwrap_or(0);
        let run = t.iter().take_while(|&&b| b == c).count();
        if matches!(c, b'`' | b'~') && run >= 3 && !(c == b'`' && t[run..].contains(&b'`')) {
            s.rest(Class::String);
            return State { mode: 1, flag: c, n: run as u32, ..Default::default() };
        }
        if c == b'#' && run <= 6 && matches!(t.get(run), None | Some(b' ' | b'\t')) {
            s.fold = run as i32;
            // The signs only: the words stay in the colour of the text, as in Scintilla.
            s.i = indent + run;
            s.take(indent, Class::Heading);
            inline(s);
            return body;
        }
        if matches!(c, b'-' | b'*' | b'_') && t.iter().filter(|&&b| b == c).count() >= 3 && t.iter().all(|&b| b == c || b == b' ' || b == b'\t') {
            s.rest(Class::Operator);
            return body;
        }
        if c == b'=' && trim_end(t).iter().all(|&b| b == b'=') {
            s.rest(Class::Heading);
            return body;
        }
        if c == b'>' {
            s.i = indent;
            let a = s.i;
            while matches!(s.peek(0), b'>' | b' ') {
                s.i += 1;
            }
            s.take(a, Class::Comment);
        }
    }
    s.skip_space();
    // A list marker.
    let a = s.i;
    if matches!(s.peek(0), b'-' | b'*' | b'+') && matches!(s.peek(1), b' ' | b'\t') {
        s.i += 1;
        s.take(a, Class::Meta);
        s.skip_space();
        if s.peek(0) == b'[' && s.peek(2) == b']' {
            let b = s.i;
            s.i += 3;
            s.take(b, Class::Meta);
        }
    } else {
        let d = s.line[a..].iter().take_while(|b| b.is_ascii_digit()).count();
        if d > 0 && d < 10 && matches!(s.peek(d), b'.' | b')') && matches!(s.peek(d + 1), b' ' | 0) {
            s.i += d + 1;
            s.take(a, Class::Meta);
        }
    }
    inline(s);
    body
}

fn inline(s: &mut Scan) {
    while !s.done() {
        let start = s.i;
        match s.peek(0) {
            b'\\' => s.i += 2,
            b'`' => {
                let run = s.line[start..].iter().take_while(|&&b| b == b'`').count();
                let mut i = start + run;
                let mut closed = None;
                while i < s.line.len() {
                    if s.line[i] == b'`' {
                        let r = s.line[i..].iter().take_while(|&&b| b == b'`').count();
                        if r == run {
                            closed = Some(i + r);
                            break;
                        }
                        i += r;
                    } else {
                        i += 1;
                    }
                }
                match closed {
                    Some(e) => {
                        s.i = e;
                        s.take(start, Class::String);
                    }
                    None => s.i += run,
                }
            }
            c @ (b'*' | b'_') if s.peek(1) == c => {
                let before = start > 0 && is_word(s.line[start - 1]);
                let end = crate::find(s.line, start + 2, &[c, c]);
                match end {
                    Some(e) if e > start + 2 && s.peek(2) != b' ' && !(c == b'_' && before) => {
                        s.i = e + 2;
                        s.take(start, Class::Keyword);
                    }
                    _ => s.i += 2,
                }
            }
            b'!' if s.peek(1) == b'[' => s.i += 1,
            b'[' => {
                let mut depth = 0;
                let mut i = start;
                while i < s.line.len() {
                    match s.line[i] {
                        b'\\' => i += 1,
                        b'[' => depth += 1,
                        b']' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                let from = if start > 0 && s.line[start - 1] == b'!' { start - 1 } else { start };
                let close = match s.line.get(i + 1) {
                    Some(b'(') => s.line[i..].iter().position(|&b| b == b')'),
                    Some(b'[') => s.line[i + 1..].iter().position(|&b| b == b']').map(|p| p + 1),
                    Some(b':') if start == 0 => Some(s.line.len() - i - 1),
                    _ => None,
                };
                match close {
                    Some(p) if depth == 0 => {
                        s.i = i + p + 1;
                        s.take(from, Class::Link);
                    }
                    _ => s.i += 1,
                }
            }
            b'<' if s.at("<http") || s.at("<mailto:") => {
                while !s.done() && s.peek(0) != b'>' {
                    s.i += 1;
                }
                s.i = (s.i + 1).min(s.line.len());
                s.take(start, Class::Link);
            }
            b'h' if (s.at("http://") || s.at("https://")) && (start == 0 || !is_word(s.line[start - 1])) => {
                while !s.done() && !matches!(s.peek(0), b' ' | b'\t' | b'>' | b')' | b'"') {
                    s.i += 1;
                }
                s.take(start, Class::Link);
            }
            _ => s.i += 1,
        }
    }
}

// ---- INI, properties, TOML --------------------------------------------------------------------

pub(crate) fn ini(lx: &Lexer, st: State, s: &mut Scan) -> State {
    let toml = lx.id == "toml";
    if st.mode == 1 {
        // A TOML string over lines.
        let q = [st.flag; 3];
        return match crate::find(s.line, 0, &q) {
            Some(p) => {
                s.i = p + 3;
                s.take(0, Class::String);
                State::default()
            }
            None => {
                s.rest(Class::String);
                st
            }
        };
    }
    s.skip_space();
    let c = s.peek(0);
    if c == b'#' || (c == b';' && !toml) || (c == b'!' && lx.id == "properties") {
        s.rest(Class::Comment);
        return st;
    }
    if c == b'[' {
        let end = s.line.iter().rposition(|&b| b == b']').map_or(s.line.len(), |p| p + 1);
        // An array over lines in TOML starts with a bracket too, but not a section.
        if st.n == 0 {
            let a = s.i;
            s.i = end;
            s.take(a, Class::Heading);
            s.fold = 1;
            comment_tail(s);
            return st;
        }
    }
    if c == b'@' && !toml {
        let a = s.i;
        s.i += 1;
        s.take(a, Class::Constant);
    }
    let a = s.i;
    let sep = |b: &u8| *b == b'=' || (*b == b':' && lx.id == "properties");
    if st.n == 0 {
        if let Some(p) = s.line[a..].iter().position(sep) {
            s.i = a + trim_end(&s.line[a..a + p]).len();
            s.take(a, Class::Property);
            s.i = a + p + 1;
            s.token(a + p, a + p + 1, Class::Operator);
        } else if !toml {
            return st;
        }
    }
    if !toml {
        return st;
    }
    let mut depth = st.n;
    while !s.done() {
        let start = s.i;
        let c = s.peek(0);
        match c {
            b'#' => s.rest(Class::Comment),
            b'"' | b'\'' => {
                if s.line[start..].starts_with(&[c; 3]) {
                    match crate::find(s.line, start + 3, &[c; 3]) {
                        Some(p) => s.i = p + 3,
                        None => {
                            s.rest(Class::String);
                            return State { mode: 1, flag: c, ..Default::default() };
                        }
                    }
                } else {
                    s.i += 1;
                    while !s.done() && s.peek(0) != c {
                        s.i += if c == b'"' && s.peek(0) == b'\\' { 2 } else { 1 };
                    }
                    s.i = (s.i + 1).min(s.line.len());
                }
                s.take(start, Class::String);
            }
            b'[' | b'{' | b']' | b'}' | b',' | b'=' => {
                depth = match c {
                    b'[' | b'{' => depth + 1,
                    b']' | b'}' => depth.saturating_sub(1),
                    _ => depth,
                };
                s.i += 1;
                s.take(start, Class::Operator);
            }
            b' ' | b'\t' => s.i += 1,
            _ => {
                let n = s.word(b"-.:+").max(1);
                let w = &s.line[start..start + n];
                let class = if matches!(w, b"true" | b"false") {
                    Class::Boolean
                } else if trim_start(&s.line[start + n..]).first() == Some(&b'=') {
                    Class::Property
                } else if w[0].is_ascii_digit() || (matches!(w[0], b'-' | b'+') && w.len() > 1) {
                    Class::Number
                } else {
                    Class::Text
                };
                s.i += n;
                s.take(start, class);
            }
        }
    }
    State { n: depth, ..Default::default() }
}

fn comment_tail(s: &mut Scan) {
    s.skip_space();
    if matches!(s.peek(0), b'#' | b';') {
        s.rest(Class::Comment);
    }
    s.i = s.line.len();
}

// ---- Diff, Makefile, Batch, TeX, PO -----------------------------------------------------------

pub(crate) fn diff(st: State, s: &mut Scan) -> State {
    let class = if s.at("diff ") || s.at("Index: ") || s.at("index ") {
        s.fold = 1;
        Class::Keyword
    } else if s.at("--- ") || s.at("+++ ") || s.at("====") || s.at("***") {
        Class::Heading
    } else if s.at("@@") {
        s.fold = 2;
        Class::Heading
    } else {
        match s.peek(0) {
            b'-' | b'<' => Class::Deletion,
            b'+' | b'>' => Class::Addition,
            b'!' => Class::Warning,
            b' ' | 0 | b'\\' => Class::Text,
            _ => Class::Comment,
        }
    };
    s.rest(class);
    st
}

pub(crate) fn makefile(st: State, s: &mut Scan) -> State {
    let t = trim_start(s.line);
    let indent = s.line.len() - t.len();
    if t.starts_with(b"#") {
        s.rest(Class::Comment);
        return st;
    }
    if t.starts_with(b"!") {
        s.rest(Class::Meta);
        return st;
    }
    if s.peek(0) != b'\t' {
        let op = s.line.iter().position(|&b| matches!(b, b':' | b'='));
        if let Some(p) = op {
            let assign = s.line[p] == b'=' || s.line.get(p + 1) == Some(&b'=');
            let mut e = p;
            while e > 0 && matches!(s.line[e - 1], b'+' | b'?' | b' ' | b'!') {
                e -= 1;
            }
            s.token(indent, e, if assign { Class::Variable } else { Class::Heading });
            let after = p + 1 + (s.line[p] == b':' && assign) as usize;
            s.token(e.max(indent), after, Class::Operator);
            s.i = after;
        } else {
            for w in ["ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "-include", "define", "endef", "export", "override"] {
                if t.starts_with(w.as_bytes()) && !t.get(w.len()).copied().is_some_and(is_word) {
                    s.token(indent, indent + w.len(), Class::Meta);
                    s.i = indent + w.len();
                    break;
                }
            }
        }
    }
    while !s.done() {
        let start = s.i;
        if s.peek(0) == b'$' && matches!(s.peek(1), b'(' | b'{') {
            let (o, c) = if s.peek(1) == b'(' { (b'(', b')') } else { (b'{', b'}') };
            let mut depth = 0;
            while !s.done() {
                let b = s.peek(0);
                s.i += 1;
                depth += (b == o) as i32 - (b == c) as i32;
                if b == c && depth == 0 {
                    break;
                }
            }
            s.take(start, Class::Variable);
        } else if s.peek(0) == b'#' && s.line[0] != b'\t' {
            s.rest(Class::Comment);
        } else {
            s.i += 1;
        }
    }
    st
}

pub(crate) fn batch(lx: &Lexer, st: State, s: &mut Scan) -> State {
    s.skip_space();
    if s.at("::") || (s.at_no_case("rem") && !is_word(s.peek(3))) {
        s.rest(Class::Comment);
        return st;
    }
    if s.peek(0) == b':' {
        s.rest(Class::Heading);
        return st;
    }
    if s.peek(0) == b'@' {
        let a = s.i;
        s.i += 1;
        s.take(a, Class::String);
        if s.at_no_case("rem ") {
            s.rest(Class::Comment);
            return st;
        }
    }
    let mut command = true;
    let mut echo = false;
    while !s.done() {
        let start = s.i;
        let c = s.peek(0);
        match c {
            b' ' | b'\t' => s.i += 1,
            b'%' => {
                let end = s.line[start + 1..].iter().position(|&b| b == b'%');
                s.i = if s.peek(1).is_ascii_digit() || s.peek(1) == b'*' {
                    start + 2
                } else if s.peek(1) == b'~' || s.peek(1) == b'%' {
                    let mut e = start + 2;
                    while e < s.line.len() && is_word(s.line[e]) {
                        e += 1;
                    }
                    e
                } else {
                    end.map_or(start + 1, |p| start + p + 2)
                };
                s.take(start, Class::Variable);
                command = false;
            }
            b'!' => {
                match s.line[start + 1..].iter().position(|&b| b == b'!') {
                    Some(p) if p > 0 => {
                        s.i = start + p + 2;
                        s.take(start, Class::Variable);
                    }
                    _ => s.i += 1,
                }
            }
            b'|' | b'&' | b'(' | b')' | b'<' | b'>' | b'=' | b'*' => {
                s.i += 1;
                s.take(start, Class::Operator);
                command |= matches!(c, b'|' | b'&' | b'(');
                echo &= !matches!(c, b'|' | b'&');
            }
            _ if is_word(c) => {
                let n = s.word(b"-.\\:").max(1);
                let w = &s.line[start..start + n];
                let known = lx.words.has(1, w);
                s.i += n;
                if known && !echo {
                    s.take(start, Class::Keyword);
                    echo = w.eq_ignore_ascii_case(b"echo");
                    command = w.eq_ignore_ascii_case(b"do") || w.eq_ignore_ascii_case(b"else");
                } else if command && !echo {
                    s.take(start, Class::Keyword);
                    command = false;
                }
            }
            _ => s.i += 1,
        }
    }
    st
}

pub(crate) fn tex(lx: &Lexer, st: State, s: &mut Scan) -> State {
    while !s.done() {
        let start = s.i;
        match s.peek(0) {
            b'%' => s.rest(Class::Comment),
            b'\\' => {
                s.i += 1;
                let n = s.line[s.i..].iter().take_while(|b| b.is_ascii_alphabetic() || **b == b'@').count();
                let w = &s.line[s.i..s.i + n];
                if w == b"begin" {
                    s.fold += 1;
                } else if w == b"end" {
                    s.fold -= 1;
                }
                s.i += n.max(1);
                s.take(start, if n == 0 { Class::Variable } else { Class::Keyword });
            }
            b'{' | b'}' | b'$' => {
                s.i += 1;
                s.take(start, Class::Meta);
            }
            b'[' | b']' | b'(' | b')' | b'#' | b'&' | b'^' | b'_' | b'=' | b'~' => {
                s.i += 1;
                s.take(start, Class::Operator);
            }
            _ => s.i += 1,
        }
    }
    let _ = lx;
    st
}

pub(crate) fn po(st: State, s: &mut Scan) -> State {
    if s.at("#") {
        let class = match s.peek(1) {
            b':' => Class::Link,
            b',' if crate::find(s.line, 0, b"fuzzy").is_some() => Class::Warning,
            b',' => Class::Meta,
            _ => Class::Comment,
        };
        s.rest(class);
        return st;
    }
    let n = s.word(b"[]");
    s.i += n;
    s.take(0, Class::Keyword);
    s.skip_space();
    if s.peek(0) == b'"' {
        s.rest(Class::String);
    }
    let _ = hash;
    st
}
