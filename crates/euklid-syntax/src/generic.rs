//! One table-driven lexer for the languages made of words, numbers, strings and comments.

use crate::rules::{Directive, Quote, Raw};
use crate::{find, hash, is_word, Class, Folding, Lexer, Scan, State};

const CODE: u8 = 0;
const BLOCK: u8 = 1;
const STRING: u8 = 2;
const TRIPLE: u8 = 3;
const RAW: u8 = 4;
const DIRECTIVE: u8 = 5;
const HEREDOC: u8 = 6;
const VERBATIM: u8 = 7;
const HERE_STRING: u8 = 8;
const POD: u8 = 9;

fn state(mode: u8, flag: u8, n: u32, hash: u32) -> State {
    State { mode, flag, n, hash, ..Default::default() }
}

/// Skips to the closing quote; `true` when it is on this line.
fn string_body(lx: &Lexer, s: &mut Scan, quote: u8) -> bool {
    let r = &lx.rules;
    while !s.done() {
        let c = s.peek(0);
        if c == b'\\' && r.backslash {
            s.i += 2;
        } else if c == quote {
            if r.doubled && s.peek(1) == quote {
                s.i += 2;
                continue;
            }
            s.i += 1;
            return true;
        } else {
            s.i += 1;
        }
    }
    s.i = s.line.len();
    false
}

fn block_comment(lx: &Lexer, s: &mut Scan, start: usize, mut depth: u32) -> u32 {
    let (open, close) = lx.rules.block.unwrap_or(("/*", "*/"));
    while !s.done() {
        if s.at(close) {
            s.i += close.len();
            depth -= 1;
            if depth == 0 {
                break;
            }
        } else if lx.rules.nested_comments && s.at(open) {
            s.i += open.len();
            depth += 1;
        } else {
            s.i += 1;
        }
    }
    s.take(start, Class::Comment);
    depth
}

fn triple_body(lx: &Lexer, s: &mut Scan, start: usize, quote: u8) -> bool {
    let q = [quote; 3];
    while !s.done() {
        if s.peek(0) == b'\\' && lx.rules.backslash {
            s.i += 2;
        } else if s.line[s.i..].starts_with(&q) {
            s.i += 3;
            s.take(start, Class::String);
            return true;
        } else {
            s.i += 1;
        }
    }
    s.i = s.line.len();
    s.take(start, Class::String);
    false
}

/// The end of a raw string: `)delim"`, `"##` or `]==]`, found by its length and hash.
fn raw_body(s: &mut Scan, start: usize, len: usize, h: u32) -> bool {
    while s.i + len <= s.line.len() {
        if hash(&s.line[s.i..s.i + len]) == h {
            s.i += len;
            s.take(start, Class::String);
            return true;
        }
        s.i += 1;
    }
    s.i = s.line.len();
    s.take(start, Class::String);
    false
}

fn number(s: &mut Scan) {
    let start = s.i;
    let hex = s.peek(0) == b'0' && matches!(s.peek(1), b'x' | b'X' | b'b' | b'B' | b'o' | b'O');
    s.i += if hex { 2 } else { 1 };
    loop {
        let c = s.peek(0);
        let more = c.is_ascii_alphanumeric()
            || c == b'_'
            || (c == b'.' && s.peek(1) != b'.' && !hex && (s.peek(1).is_ascii_digit() || !is_word(s.peek(1))) && !s.line[start..s.i].contains(&b'.'))
            || (c == b'\'' && s.peek(1).is_ascii_hexdigit())
            || (matches!(c, b'+' | b'-') && !hex && matches!(s.line[s.i - 1], b'e' | b'E') && s.peek(1).is_ascii_digit());
        if !more || s.done() {
            break;
        }
        s.i += 1;
    }
    s.take(start, Class::Number);
}

/// Whether a `/` here starts a regular expression: not after a value.
fn regex_allowed(s: &Scan, last_word: Option<(usize, usize)>) -> bool {
    let before = s.line[..s.i].iter().rposition(|b| !b.is_ascii_whitespace());
    let Some(p) = before else { return true };
    let c = s.line[p];
    if let Some((a, b)) = last_word {
        if b == p + 1 {
            return matches!(&s.line[a..b], b"return" | b"typeof" | b"case" | b"in" | b"of" | b"delete" | b"void" | b"throw" | b"new" | b"else" | b"do" | b"if" | b"unless" | b"and" | b"or" | b"not" | b"when" | b"split" | b"grep" | b"map" | b"yield" | b"await");
        }
    }
    !(is_word(c) || matches!(c, b')' | b']' | b'}' | b'"' | b'\'' | b'$'))
}

fn regex(s: &mut Scan) -> bool {
    let start = s.i;
    let mut i = s.i + 1;
    let mut class = false;
    while i < s.line.len() {
        match s.line[i] {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                i += 1;
                while i < s.line.len() && s.line[i].is_ascii_alphabetic() {
                    i += 1;
                }
                s.i = i;
                s.take(start, Class::String);
                return true;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// `$name`, `${...}`, `$(` and the like in shells, Perl, PowerShell, Tcl and CMake.
fn variable(s: &mut Scan, sigil: u8) -> bool {
    let start = s.i;
    let n = s.peek(1);
    if n == b'{' {
        let mut depth = 0;
        while !s.done() {
            match s.peek(0) {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        s.i += 1;
                        break;
                    }
                }
                _ => {}
            }
            s.i += 1;
        }
    } else if is_word(n) || n == b':' && is_word(s.peek(2)) {
        s.i += 1;
        while is_word(s.peek(0)) || (s.peek(0) == b':' && is_word(s.peek(1))) || (s.peek(0) == b':' && s.peek(1) == b':') {
            s.i += 1;
        }
    } else if sigil == b'$' && b"@*#?$!-&0123456789".contains(&n) && n != 0 {
        s.i += 2;
    } else {
        return false;
    }
    s.take(start, Class::Variable);
    true
}

/// Colours the variables inside a double-quoted string between `a` and `b`.
fn push_interpolated(s: &mut Scan, a: usize, b: usize) {
    let end = s.i;
    let mut from = a;
    s.i = a;
    while s.i < b {
        match s.peek(0) {
            b'\\' => s.i += 2,
            b'$' => {
                let at = s.i;
                let before = s.out.len();
                // Look first: the string part before the variable has to be pushed before it.
                let mut probe = Scan { line: &s.line[..b], i: at, out: &mut vec![], fold: 0 };
                if variable(&mut probe, b'$') {
                    let stop = probe.i;
                    s.token(from, at, Class::String);
                    s.token(at, stop, Class::Variable);
                    s.i = stop;
                    from = stop;
                } else {
                    s.i += 1;
                }
                debug_assert!(s.out.len() >= before);
            }
            _ => s.i += 1,
        }
    }
    s.token(from.min(b), b, Class::String);
    s.i = end;
}

pub(crate) fn line(lx: &Lexer, st: State, s: &mut Scan) -> State {
    let r = &lx.rules;
    let id = lx.id;
    let sigils = matches!(id, "shellscript" | "dockerfile" | "perl" | "powershell" | "tcl");
    let mut heredoc: Option<State> = None;

    // What the last line left open.
    match st.mode {
        BLOCK => {
            if id == "ruby" {
                let end = s.at("=end");
                s.rest(Class::Comment);
                return if end { State::default() } else { st };
            }
            let depth = block_comment(lx, s, 0, st.n.max(1));
            if depth > 0 {
                return state(BLOCK, 0, depth, 0);
            }
        }
        STRING => {
            let start = s.i;
            let closed = string_body(lx, s, st.flag);
            let end = s.i;
            if sigils && st.flag == b'"' {
                push_interpolated(s, start, end);
            } else {
                s.take(start, Class::String);
            }
            if !closed {
                return st;
            }
        }
        TRIPLE => {
            if !triple_body(lx, s, 0, st.flag) {
                return st;
            }
        }
        RAW => {
            if !raw_body(s, 0, st.n as usize, st.hash) {
                return st;
            }
        }
        VERBATIM => {
            if !verbatim(s, 0) {
                return st;
            }
        }
        DIRECTIVE => {
            let on = s.line.ends_with(b"\\");
            s.rest(Class::Meta);
            return if on { st } else { State::default() };
        }
        HEREDOC => {
            let t = if st.flag & 1 != 0 { trim_start(s.line) } else { s.line };
            if hash(trim_end(t)) == st.hash {
                s.rest(Class::String);
                return State::default();
            }
            s.rest(Class::String);
            return st;
        }
        HERE_STRING => {
            if s.peek(0) == st.flag && s.peek(1) == b'@' {
                s.i = 2;
                s.take(0, Class::String);
            } else {
                s.rest(Class::String);
                return st;
            }
        }
        POD => {
            let end = s.at("=cut");
            s.rest(Class::Comment);
            return if end { State::default() } else { st };
        }
        _ => {}
    }

    let first = s.line.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(s.line.len());
    if st.mode == CODE {
        if id == "ruby" && s.at("=begin") {
            s.rest(Class::Comment);
            return state(BLOCK, 0, 1, 0);
        }
        if id == "perl" && s.peek(0) == b'=' && s.peek(1).is_ascii_alphabetic() {
            s.rest(Class::Comment);
            return state(POD, 0, 0, 0);
        }
        if id == "fortran77" && matches!(s.peek(0), b'c' | b'C' | b'*') {
            s.rest(Class::Comment);
            return st;
        }
        let directive = match r.directive {
            Directive::C => s.line.get(first) == Some(&b'#'),
            Directive::Backtick => s.line.get(first) == Some(&b'`'),
            Directive::No => id.starts_with("fortran") && s.peek(0) == b'#',
        };
        if directive {
            let word = trim_start(&s.line[first + 1..]);
            let is = |w: &str| word.starts_with(w.as_bytes()) && !word.get(w.len()).copied().is_some_and(is_word);
            if is("if") || is("ifdef") || is("ifndef") || is("region") {
                s.fold += 1;
            } else if is("endif") || is("endregion") {
                s.fold -= 1;
            }
            // The directive's word is meta; what follows is lexed for its strings and comments.
            let on = s.line.ends_with(b"\\");
            let mut i = first;
            let mut from = first;
            while i < s.line.len() {
                if s.line[i..].starts_with(b"//") || s.line[i..].starts_with(b"/*") {
                    s.token(from, i, Class::Meta);
                    s.i = i;
                    if s.line[i + 1] == b'/' {
                        s.rest(Class::Comment);
                        return State::default();
                    }
                    s.i += 2;
                    let depth = block_comment(lx, s, i, 1);
                    if depth > 0 {
                        return state(BLOCK, 0, depth, 0);
                    }
                    i = s.i;
                    from = i;
                } else if s.line[i] == b'"' {
                    i += 1;
                    while i < s.line.len() && s.line[i] != b'"' {
                        i += 1;
                    }
                    i += 1;
                } else {
                    i += 1;
                }
            }
            let end = s.line.len();
            s.token(from, end, Class::Meta);
            s.i = end;
            return if on { state(DIRECTIVE, 0, 0, 0) } else { State::default() };
        }
    }

    let mut last_word: Option<(usize, usize)> = None;
    while !s.done() {
        let start = s.i;
        let c = s.peek(0);
        if c == b' ' || c == b'\t' {
            s.i += 1;
            continue;
        }
        // Comments. In shells a '#' starts one only at the start of a word.
        if let Some((open, _)) = r.block {
            if s.at(open) && !(id == "coffeescript" && s.at("####")) && id != "ruby" {
                if id == "pascal" && s.peek(1) == b'$' {
                    while !s.done() && s.peek(0) != b'}' {
                        s.i += 1;
                    }
                    s.i += 1;
                    s.take(start, Class::Meta);
                    continue;
                }
                s.i += open.len();
                let depth = block_comment(lx, s, start, 1);
                if depth > 0 {
                    return state(BLOCK, 0, depth, 0);
                }
                continue;
            }
        }
        if id == "lua" && s.at("--[") {
            let eq = s.line[start + 3..].iter().take_while(|&&b| b == b'=').count();
            if s.peek(3 + eq) == b'[' {
                let mut close = vec![b']'];
                close.resize(eq + 1, b'=');
                close.push(b']');
                s.i += 4 + eq;
                let closed = raw_body(s, start, close.len(), hash(&close));
                if let Some(t) = s.out.last_mut() {
                    t.class = Class::Comment;
                }
                if !closed {
                    return state(RAW, 1, close.len() as u32, hash(&close));
                }
                continue;
            }
        }
        if r.line_comments.iter().any(|t| s.at(t))
            && !(sigils && c == b'#' && start > 0 && !b" \t;(){}|&".contains(&s.line[start - 1]))
        {
            s.rest(Class::Comment);
            break;
        }
        if id == "sql" && c == b'#' && start == first {
            s.rest(Class::Comment);
            break;
        }

        // Raw strings.
        match r.raw {
            Raw::Cpp if (c == b'R' || (matches!(c, b'u' | b'U' | b'L') && s.line[start..].iter().take(4).any(|&b| b == b'R'))) && prev_ok(s, start) => {
                let k = s.line[start..].iter().position(|&b| b == b'R').unwrap();
                if s.peek(k + 1) == b'"' && s.line[start..start + k].iter().all(|b| b"uUL8".contains(b)) {
                    let d = start + k + 2;
                    if let Some(p) = s.line[d..].iter().take(17).position(|&b| b == b'(') {
                        let mut close = vec![b')'];
                        close.extend_from_slice(&s.line[d..d + p]);
                        close.push(b'"');
                        s.i = d + p + 1;
                        if !raw_body(s, start, close.len(), hash(&close)) {
                            return state(RAW, 0, close.len() as u32, hash(&close));
                        }
                        continue;
                    }
                }
            }
            Raw::Rust if matches!(c, b'r' | b'b' | b'c') && prev_ok(s, start) => {
                let k = if matches!(c, b'b' | b'c') && s.peek(1) == b'r' { 2 } else { 1 };
                let hashes = s.line[start + k..].iter().take_while(|&&b| b == b'#').count();
                if (c == b'r' || k == 2) && s.peek(k + hashes) == b'"' {
                    let mut close = vec![b'"'];
                    close.resize(hashes + 1, b'#');
                    s.i += k + hashes + 1;
                    if !raw_body(s, start, close.len(), hash(&close)) {
                        return state(RAW, 0, close.len() as u32, hash(&close));
                    }
                    continue;
                }
            }
            Raw::CSharp => {
                if s.at("\"\"\"") || s.at("$\"\"\"") {
                    s.i += if c == b'$' { 4 } else { 3 };
                    if !triple_body(lx, s, start, b'"') {
                        return state(TRIPLE, b'"', 0, 0);
                    }
                    continue;
                }
                if s.at("@\"") || s.at("$@\"") || s.at("@$\"") {
                    s.i += if s.peek(1) == b'"' { 2 } else { 3 };
                    if !verbatim(s, start) {
                        return state(VERBATIM, 0, 0, 0);
                    }
                    continue;
                }
            }
            Raw::Lua if c == b'[' => {
                let eq = s.line[start + 1..].iter().take_while(|&&b| b == b'=').count();
                if s.peek(1 + eq) == b'[' {
                    let mut close = vec![b']'];
                    close.resize(eq + 1, b'=');
                    close.push(b']');
                    s.i += 2 + eq;
                    if !raw_body(s, start, close.len(), hash(&close)) {
                        return state(RAW, 0, close.len() as u32, hash(&close));
                    }
                    continue;
                }
            }
            _ => {}
        }
        if id == "powershell" && c == b'@' && matches!(s.peek(1), b'"' | b'\'') && trim_end(&s.line[start..]).len() == 2 {
            let q = s.peek(1);
            s.rest(Class::String);
            return state(HERE_STRING, q, 0, 0);
        }

        // Strings.
        let quote = match c {
            b'"' => r.double,
            b'\'' => r.single,
            b'`' => r.back,
            _ => Quote::No,
        };
        if quote != Quote::No {
            if r.triple && c != b'`' && s.line[start..].starts_with(&[c; 3]) {
                s.i += 3;
                if !triple_body(lx, s, start, c) {
                    return state(TRIPLE, c, 0, 0);
                }
                continue;
            }
            if quote == Quote::Char {
                // 'x', '\n' or '\u{1F600}'; anything else is a lifetime, a label or a separator.
                let len = if s.peek(1) == b'\\' {
                    s.line.get(start + 3..).unwrap_or(&[]).iter().take(10).position(|&b| b == b'\'').map(|p| p + 4)
                } else {
                    let ch = utf8_len(s.peek(1));
                    (s.peek(1) != b'\'' && s.peek(1 + ch) == b'\'').then_some(ch + 2)
                };
                match len {
                    Some(n) => {
                        s.i += n;
                        s.take(start, Class::String);
                    }
                    None if id == "rust" && is_word(s.peek(1)) => {
                        s.i += 1;
                        s.i += s.word(b"");
                        s.take(start, Class::Type);
                    }
                    None => s.i += 1,
                }
                last_word = None;
                continue;
            }
            s.i += 1;
            let closed = string_body(lx, s, c);
            let end = s.i.min(s.line.len());
            if sigils && c == b'"' {
                push_interpolated(s, start, end);
            } else {
                s.take(start, Class::String);
            }
            if !closed && quote == Quote::Multi {
                return state(STRING, c, 0, 0);
            }
            last_word = None;
            continue;
        }

        if sigils && matches!(c, b'$') && variable(s, c) {
            continue;
        }
        if id == "perl" && matches!(c, b'@' | b'%') && is_word(s.peek(1)) && regex_allowed(s, last_word) && variable(s, c) {
            continue;
        }
        if id == "cmake" && c == b'$' && s.peek(1) == b'{' && variable(s, c) {
            continue;
        }
        if id == "ruby" && c == b':' && is_word(s.peek(1)) && !s.peek(1).is_ascii_digit() && (start == 0 || s.line[start - 1] != b':') {
            s.i += 1;
            s.i += s.word(b"?!");
            s.take(start, Class::Variable);
            continue;
        }
        // Here documents.
        if matches!(id, "shellscript" | "ruby" | "perl" | "dockerfile") && s.at("<<") && !s.at("<<<") && heredoc.is_none() {
            let mut k = 2;
            let mut flag = 0;
            if matches!(s.peek(k), b'-' | b'~') {
                flag = 1;
                k += 1;
            }
            let q = s.peek(k);
            let quoted = matches!(q, b'"' | b'\'');
            let from = start + k + quoted as usize;
            let len = s.line.get(from..).map_or(0, |l| l.iter().take_while(|&&b| is_word(b)).count());
            let ok = len > 0 && !s.line[from].is_ascii_digit() && (id == "shellscript" || quoted || s.line[from].is_ascii_uppercase());
            if ok {
                let h = hash(&s.line[from..from + len]);
                heredoc = Some(state(HEREDOC, flag, 0, h));
                s.i = from + len + quoted as usize;
                s.take(start, Class::String);
                continue;
            }
        }
        if r.regex && c == b'/' && regex_allowed(s, last_word) && regex(s) {
            last_word = None;
            continue;
        }

        if c.is_ascii_digit() || (c == b'.' && s.peek(1).is_ascii_digit() && (start == 0 || !is_word(s.line[start - 1]))) {
            number(s);
            continue;
        }
        if id == "verilog" && c == b'\'' && is_word(s.peek(1)) {
            s.i += 1;
            s.i += s.word(b"");
            s.take(start, Class::Number);
            continue;
        }

        // Words.
        if id == "python" && c == b'@' && start == first {
            s.i += 1;
            s.i += s.word(b".");
            s.take(start, Class::Meta);
            continue;
        }
        let extra: &[u8] = r.word;
        let starts = is_word(c) || (extra.contains(&c) && (c != b'-' || id == "powershell") && !matches!(c, b'?' | b'!' | b':' | b'.') || (id == "assembly" && matches!(c, b'.' | b'%' | b'@' | b'$')));
        if starts && !(c == b'-' && !s.peek(1).is_ascii_alphabetic()) {
            let mut len = s.word(extra).max(1);
            // A trailing '.', ':' or '-' belongs to what follows.
            while len > 1 && matches!(s.line[start + len - 1], b'.' | b':' | b'-') {
                len -= 1;
            }
            let word = &s.line[start..start + len];
            // A string prefix belongs to its string: b"", f'', u8"".
            let next = s.line.get(start + len).copied().unwrap_or(0);
            if len <= 3
                && (next == b'"' || (next == b'\'' && r.single == Quote::Line))
                && match id {
                    "python" => word.iter().all(|b| b"rRbBfFuUtT".contains(b)),
                    "rust" => word == b"b" || word == b"c",
                    "cpp" => matches!(word, b"u8" | b"u" | b"U" | b"L"),
                    "scala" | "dart" => true,
                    _ => false,
                }
            {
                s.token(start, start + len, Class::String);
                s.i += len;
                continue;
            }
            s.i += len;
            let mut class = Class::Text;
            for (k, &set) in r.sets.iter().enumerate() {
                if set != Class::Text && lx.words.has(k + 1, word) {
                    class = set;
                    break;
                }
            }
            match id {
                "rust" if next == b'!' && s.peek(1) != b'=' && class == Class::Text => {
                    s.i += 1;
                    class = Class::Meta;
                }
                "ruby" if word[0] == b'@' => class = Class::Variable,
                "python" | "ruby" => {
                    if let Some((a, b)) = last_word {
                        match &s.line[a..b] {
                            b"def" => class = Class::Function,
                            b"class" | b"module" => class = Class::Type,
                            _ => {}
                        }
                    }
                }
                "sql" if class == Class::Text => {}
                "shellscript" | "dockerfile" if next == b'=' => class = Class::Text,
                "tcl" | "perl" if start > 0 && s.line[start - 1] == b'>' => class = Class::Text,
                "lua" if start > 0 && s.line[start - 1] == b'.' => class = Class::Text,
                "powershell" if c == b'-' => class = if lx.words.has(1, word) { class } else { Class::Operator },
                _ => {}
            }
            if let Some((open, close)) = r.fold_words {
                fold_word(id, s, start, word, first, last_word, open, close);
            }
            s.take(start, class);
            last_word = Some((start, start + len));
            continue;
        }

        if c.is_ascii_punctuation() {
            s.i += 1;
            if r.folding == Folding::Pairs {
                match c {
                    b'{' if id != "pascal" => s.fold += 1,
                    b'}' if id != "pascal" => s.fold -= 1,
                    b'(' if id == "vhdl" => s.fold += 1,
                    b')' if id == "vhdl" => s.fold -= 1,
                    _ => {}
                }
            }
            if r.operators {
                s.take(start, Class::Operator);
            }
        } else {
            s.i += 1;
        }
    }
    heredoc.unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn fold_word(id: &str, s: &mut Scan, start: usize, word: &[u8], first: usize, last: Option<(usize, usize)>, open: &[&str], close: &[&str]) {
    let eq = |w: &&str| w.as_bytes().eq_ignore_ascii_case(word);
    if close.iter().any(eq) {
        s.fold -= 1;
    } else if open.iter().any(eq) {
        let last = last.map(|(a, b)| &s.line[a..b]);
        let ok = match id {
            // "x if y" and "while c do" open nothing of their own.
            "ruby" => !word.eq(b"do") || !matches!(s.line.get(first..first + 5), Some(b"while" | b"until")),
            "lua" => !(word == b"if" && last == Some(b"else")),
            "vhdl" | "sql" => last != Some(b"end"),
            "shellscript" => start == first || s.line[..start].iter().rposition(|b| !b.is_ascii_whitespace()).is_some_and(|p| b";|&".contains(&s.line[p])),
            _ => true,
        };
        s.fold += ok as i32;
    }
}

fn verbatim(s: &mut Scan, start: usize) -> bool {
    while !s.done() {
        if s.peek(0) == b'"' {
            if s.peek(1) == b'"' {
                s.i += 2;
                continue;
            }
            s.i += 1;
            s.take(start, Class::String);
            return true;
        }
        s.i += 1;
    }
    s.take(start, Class::String);
    false
}

fn prev_ok(s: &Scan, start: usize) -> bool {
    start == 0 || !is_word(s.line[start - 1])
}

pub(crate) fn utf8_len(b: u8) -> usize {
    match b {
        0..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

pub(crate) fn trim_start(b: &[u8]) -> &[u8] {
    &b[b.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(b.len())..]
}
pub(crate) fn trim_end(b: &[u8]) -> &[u8] {
    &b[..b.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |p| p + 1)]
}

#[allow(unused)]
pub(crate) fn contains(b: &[u8], n: &str) -> bool {
    find(b, 0, n.as_bytes()).is_some()
}
