//! Format Document for JSON (with comments and trailing commas) and XML. Every token stays as it
//! is written; only the white space between tokens changes. No recursion, so depth is no danger.

pub const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Json,
    Xml,
}
pub fn kind_of(language: &str) -> Option<Kind> {
    match language {
        "json" | "jsonc" => Some(Kind::Json),
        "xml" | "svg" => Some(Kind::Xml),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
pub struct Problem {
    pub message: String,
    /// Where it stopped, in bytes; `None` when it is about the whole document.
    pub at: Option<usize>,
}

fn stop<T>(at: usize, message: impl Into<String>) -> Result<T, Problem> {
    Err(Problem { message: message.into(), at: Some(at) })
}

/// `indent` is one level; `eol` the line break written. A last line break is written only when there was one.
pub fn format(kind: Kind, text: &str, indent: &str, eol: &str) -> Result<String, Problem> {
    if text.len() > MAX_BYTES {
        return Err(Problem { message: "The document is larger than 16 MiB".into(), at: None });
    }
    let mut w = Writer { indent, eol, out: String::with_capacity(text.len() * 5 / 4), limit: (text.len() * 8).max(32 << 20), over: false };
    let changed = match kind {
        Kind::Json => json(text, &mut w)?,
        Kind::Xml => xml(text, &mut w)?,
    };
    if !changed {
        return Ok(text.to_owned());
    }
    if text.ends_with(['\n', '\r']) {
        w.add(eol);
    }
    if w.over {
        return Err(Problem { message: "The formatted document would be too large (it is nested too deeply)".into(), at: None });
    }
    Ok(w.out)
}

struct Writer<'a> {
    indent: &'a str,
    eol: &'a str,
    out: String,
    limit: usize,
    over: bool,
}
impl Writer<'_> {
    fn fits(&mut self, n: usize) -> bool {
        self.over |= self.out.len() + n > self.limit;
        !self.over
    }
    fn add(&mut self, s: &str) {
        if self.fits(s.len()) {
            self.out.push_str(s);
        }
    }
    fn line(&mut self, depth: usize) {
        if self.fits(self.eol.len() + depth * self.indent.len()) {
            self.out.push_str(self.eol);
            for _ in 0..if self.indent.is_empty() { 0 } else { depth } {
                self.out.push_str(self.indent);
            }
        }
    }
    /// As written, but with the document's own line breaks.
    fn verbatim(&mut self, s: &str) {
        if self.fits(s.len() * 2) {
            let mut rest = s;
            while let Some(i) = rest.find(['\r', '\n']) {
                self.out.push_str(&rest[..i]);
                self.out.push_str(self.eol);
                rest = &rest[i + if rest[i..].starts_with("\r\n") { 2 } else { 1 }..];
            }
            self.out.push_str(rest);
        }
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

// ---- JSON ----

#[derive(Clone, Copy, PartialEq)]
enum Expect {
    Value,
    ValueOrClose,
    KeyOrClose,
    Colon,
    CommaOrClose,
    End,
}
#[derive(Clone, Copy, PartialEq)]
enum Token {
    Open,
    Close,
    Comma,
    Colon,
    Text,
    Word,
    LineComment,
    BlockComment,
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.' | b'_')
}
fn is_scalar(w: &str) -> bool {
    if matches!(w, "true" | "false" | "null") {
        return true;
    }
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mut s = w.strip_prefix('-').unwrap_or(w);
    let n = digits(s);
    if n == 0 || (n > 1 && s.starts_with('0')) {
        return false;
    }
    s = &s[n..];
    if let Some(r) = s.strip_prefix('.') {
        let n = digits(r);
        if n == 0 {
            return false;
        }
        s = &r[n..];
    }
    if let Some(r) = s.strip_prefix(['e', 'E']) {
        let r = r.strip_prefix(['+', '-']).unwrap_or(r);
        let n = digits(r);
        if n == 0 {
            return false;
        }
        s = &r[n..];
    }
    s.is_empty()
}

/// The end of the token at `at`.
fn token(t: &str, at: usize) -> Result<(Token, usize), Problem> {
    let b = t.as_bytes();
    Ok(match b[at] {
        b'{' | b'[' => (Token::Open, at + 1),
        b'}' | b']' => (Token::Close, at + 1),
        b',' => (Token::Comma, at + 1),
        b':' => (Token::Colon, at + 1),
        b'"' => {
            let mut i = at + 1;
            loop {
                match b.get(i) {
                    Some(b'"') => return Ok((Token::Text, i + 1)),
                    Some(b'\\') => match b.get(i + 1) {
                        Some(b'u') => {
                            for k in i + 2..i + 6 {
                                if !b.get(k).is_some_and(u8::is_ascii_hexdigit) {
                                    return stop(k, "Invalid escape sequence");
                                }
                            }
                            i += 6;
                        }
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => i += 2,
                        _ => return stop(i + 1, "Invalid escape sequence"),
                    },
                    Some(c) if *c >= 0x20 => i += 1,
                    _ => return stop(at, "Unterminated string"),
                }
            }
        }
        b'/' => match b.get(at + 1) {
            Some(b'/') => (Token::LineComment, t[at..].find(['\n', '\r']).map_or(t.len(), |n| at + n)),
            Some(b'*') => match t[at + 2..].find("*/") {
                Some(n) => (Token::BlockComment, at + n + 4),
                None => return stop(at, "Unterminated comment"),
            },
            _ => return stop(at, "Unexpected character"),
        },
        c if is_word(c) => (Token::Word, b[at..].iter().position(|c| !is_word(*c)).map_or(t.len(), |n| at + n)),
        _ => return stop(at, "Unexpected character"),
    })
}

fn json(t: &str, w: &mut Writer) -> Result<bool, Problem> {
    let b = t.as_bytes();
    let mut frames: Vec<u8> = vec![];
    let mut expect = Expect::Value;
    // The next key or value starts a line; a comment took the rest of this one.
    let (mut pending, mut forced, mut colon) = (false, false, false);
    let (mut any, mut at) = (false, 0);
    let after_value = |e: Expect, frame: Option<&u8>| match e {
        Expect::End => "Unexpected content after the end of the JSON value",
        Expect::Colon => "Expected ':'",
        Expect::KeyOrClose => "Expected a string key or '}'",
        _ if frame == Some(&b'{') => "Expected ',' or '}'",
        _ => "Expected ',' or ']'",
    };
    loop {
        let mut newline = false;
        while at < b.len() && is_space(b[at]) {
            newline |= matches!(b[at], b'\n' | b'\r');
            at += 1;
        }
        if at >= b.len() {
            break;
        }
        let (kind, end) = token(t, at)?;
        let (start, piece) = (at, &t[at..end]);
        at = end;
        if matches!(kind, Token::LineComment | Token::BlockComment) {
            let piece = if kind == Token::LineComment { piece.trim_end_matches([' ', '\t']) } else { piece };
            any = true;
            if newline || w.out.is_empty() || forced {
                if !w.out.is_empty() {
                    w.line(frames.len());
                }
                w.verbatim(piece);
                (forced, pending, colon) = (true, false, false);
            } else {
                w.add(" ");
                w.verbatim(piece);
                forced |= kind == Token::LineComment;
            }
            continue;
        }
        any = true;
        let frame = frames.last().copied();
        let value = matches!(expect, Expect::Value | Expect::ValueOrClose);
        let done = |frames: &Vec<u8>| if frames.is_empty() { Expect::End } else { Expect::CommaOrClose };
        let mut prefix = |w: &mut Writer, depth: usize| {
            if forced || pending {
                if !w.out.is_empty() {
                    w.line(depth);
                }
            } else if colon {
                w.add(" ");
            }
            (forced, pending, colon) = (false, false, false);
        };
        match kind {
            Token::Open => {
                if !value {
                    return stop(start, after_value(expect, frames.last()));
                }
                prefix(w, frames.len());
                w.add(piece);
                let close = if piece == "{" { b'}' } else { b']' };
                let next = at + b[at..].iter().position(|c| !is_space(*c)).unwrap_or(0);
                if b.get(next) == Some(&close) {
                    w.add(&t[next..next + 1]);
                    at = next + 1;
                    expect = done(&frames);
                } else {
                    frames.push(piece.as_bytes()[0]);
                    pending = true;
                    expect = if piece == "{" { Expect::KeyOrClose } else { Expect::ValueOrClose };
                }
            }
            Token::Close => {
                let Some(f) = frame else { return stop(start, format!("Unexpected '{piece}'")) };
                if (f == b'{') != (piece == "}") {
                    return stop(start, if f == b'{' { "Expected '}'" } else { "Expected ']'" });
                }
                match expect {
                    Expect::Colon => return stop(start, "Expected ':'"),
                    Expect::Value => return stop(start, "Expected a value"),
                    _ => {}
                }
                frames.pop();
                w.line(frames.len());
                w.add(piece);
                (forced, pending, colon) = (false, false, false);
                expect = done(&frames);
            }
            Token::Comma => {
                match expect {
                    Expect::CommaOrClose => {}
                    Expect::End => return stop(start, "Unexpected content after the end of the JSON value"),
                    _ => return stop(start, "Unexpected ','"),
                }
                if std::mem::take(&mut forced) {
                    w.line(frames.len());
                }
                w.add(",");
                pending = true;
                expect = if frame == Some(b'{') { Expect::KeyOrClose } else { Expect::ValueOrClose };
            }
            Token::Colon => {
                if expect != Expect::Colon {
                    return stop(start, "Unexpected ':'");
                }
                if std::mem::take(&mut forced) {
                    w.line(frames.len());
                }
                w.add(":");
                colon = true;
                expect = Expect::Value;
            }
            Token::Text if expect == Expect::KeyOrClose => {
                prefix(w, frames.len());
                w.add(piece);
                expect = Expect::Colon;
            }
            _ => {
                if !value {
                    return stop(start, after_value(expect, frames.last()));
                }
                if kind == Token::Word && !is_scalar(piece) {
                    return stop(start, format!("Invalid value '{piece}'"));
                }
                prefix(w, frames.len());
                w.add(piece);
                expect = done(&frames);
            }
        }
    }
    if !any {
        return Ok(false);
    }
    if let Some(f) = frames.last() {
        return stop(t.len(), format!("Unclosed '{}'", *f as char));
    }
    // Nothing but comments.
    Ok(expect == Expect::End)
}

// ---- XML ----

#[derive(Clone, Copy, PartialEq)]
enum Node {
    Text,
    Start,
    End,
    Closed,
    /// A comment, an instruction or a DOCTYPE.
    Other,
    Data,
}
struct Piece {
    node: Node,
    begin: usize,
    end: usize,
    name: (usize, usize),
    /// A start tag's end tag.
    pair: usize,
    /// It holds elements and white space only, so its children get lines of their own.
    open: bool,
}

fn scan(t: &str) -> Result<Vec<Piece>, Problem> {
    let b = t.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    let until = |from: usize, what: &str| t[from.min(t.len())..].find(what).map(|n| from + n + what.len());
    while i < b.len() {
        let begin = i;
        let rest = &t[i..];
        let mut name = (0, 0);
        let node = if b[i] != b'<' {
            i = rest.find('<').map_or(t.len(), |n| i + n);
            Node::Text
        } else if rest.starts_with("<!--") {
            i = until(i + 4, "-->").map_or_else(|| stop(begin, "Unterminated comment"), Ok)?;
            Node::Other
        } else if rest.starts_with("<![CDATA[") {
            i = until(i + 9, "]]>").map_or_else(|| stop(begin, "Unterminated CDATA section"), Ok)?;
            Node::Data
        } else if rest.starts_with("<?") {
            i = until(i + 2, "?>").map_or_else(|| stop(begin, "Unterminated processing instruction"), Ok)?;
            Node::Other
        } else {
            let doctype = rest.starts_with("<!");
            let closing = rest.starts_with("</");
            let mut j = i + if closing || doctype { 2 } else { 1 };
            if !doctype {
                if !b.get(j).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b':' | 0x80..)) {
                    return stop(j.min(t.len()), "Expected an element name");
                }
                let from = j;
                while j < b.len() && !is_space(b[j]) && !matches!(b[j], b'>' | b'/' | b'<') {
                    j += 1;
                }
                name = (from, j);
            }
            let mut brackets = 0;
            loop {
                // A comment of the subset may hold anything.
                if doctype && brackets > 0 && b[j.min(b.len())..].starts_with(b"<!--") {
                    j = until(j + 4, "-->").map_or_else(|| stop(j, "Unterminated comment"), Ok)?;
                    continue;
                }
                match b.get(j) {
                    None => return stop(begin, if doctype { "Unterminated declaration" } else { "Unterminated tag" }),
                    Some(q @ (b'"' | b'\'')) => match b[j + 1..].iter().position(|c| c == q) {
                        Some(n) => j += n + 2,
                        None => return stop(j, if doctype { "Unterminated quoted string" } else { "Unterminated attribute value" }),
                    },
                    Some(b'>') if brackets <= 0 => break,
                    Some(b'<') if !doctype => return stop(begin, "Unterminated tag"),
                    Some(c) => {
                        if doctype {
                            brackets += (*c == b'[') as i32 - (*c == b']') as i32;
                        }
                        j += 1;
                    }
                }
            }
            i = j + 1;
            match (doctype, closing) {
                (true, _) => Node::Other,
                (_, true) => Node::End,
                _ if j > name.1 && b[j - 1] == b'/' => Node::Closed,
                _ => Node::Start,
            }
        };
        out.push(Piece { node, begin, end: i, name, pair: 0, open: false });
    }
    Ok(out)
}

fn preserves_space(tag: &str) -> bool {
    let Some(i) = tag.find("xml:space") else { return false };
    let Some(r) = tag[i + 9..].trim_start().strip_prefix('=') else { return false };
    r.trim_start().strip_prefix(['"', '\'']).is_some_and(|r| r.starts_with("preserve"))
}

fn xml(t: &str, w: &mut Writer) -> Result<bool, Problem> {
    let mut v = scan(t)?;
    // An open element: its place, whether it has child nodes and whether it has text.
    let mut frames: Vec<(usize, bool, bool)> = vec![];
    let mut root = false;
    for i in 0..v.len() {
        let (node, begin, end, name) = (v[i].node, v[i].begin, v[i].end, v[i].name);
        let name = &t[name.0..name.1];
        match node {
            Node::Text | Node::Data => {
                let blank = node == Node::Text && t[begin..end].bytes().all(is_space);
                match frames.last_mut() {
                    Some(f) => f.2 |= !blank,
                    None if blank => {}
                    None => return stop(begin, if node == Node::Text { "Text outside the root element" } else { "CDATA outside the root element" }),
                }
            }
            Node::Other => {
                if let Some(f) = frames.last_mut() {
                    f.1 = true;
                }
            }
            Node::Closed | Node::Start => {
                match frames.last_mut() {
                    Some(f) => f.1 = true,
                    None if root => return stop(begin, "Only one root element is allowed"),
                    None => root = true,
                }
                if node == Node::Start {
                    frames.push((i, false, false));
                }
            }
            Node::End => {
                let Some((s, child, text)) = frames.pop() else { return stop(begin, format!("Unexpected closing tag </{name}>")) };
                let open = &t[v[s].name.0..v[s].name.1];
                if open != name {
                    return stop(begin, format!("Expected </{open}> but found </{name}>"));
                }
                v[s].open = child && !text && !preserves_space(&t[v[s].begin..v[s].end]);
                v[s].pair = i;
            }
        }
    }
    if let Some(f) = frames.last() {
        let p = &v[f.0];
        return stop(p.begin, format!("Unclosed element <{}>", &t[p.name.0..p.name.1]));
    }
    if v.iter().all(|p| p.node == Node::Text) {
        return Ok(false);
    }
    let (mut depth, mut i) = (0, 0);
    while i < v.len() {
        let p = &v[i];
        i += 1;
        if matches!(p.node, Node::Text | Node::Data) {
            continue;
        }
        if p.node == Node::End {
            depth -= 1;
        }
        if !w.out.is_empty() {
            w.line(depth);
        }
        if p.node == Node::Start && !p.open {
            w.verbatim(&t[p.begin..v[p.pair].end]);
            i = p.pair + 1;
            continue;
        }
        w.verbatim(&t[p.begin..p.end]);
        if p.node == Node::Start {
            depth += 1;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(k: Kind, from: &str, to: &str) {
        let r = format(k, from, "  ", "\n").unwrap_or_else(|e| panic!("{from}: {e:?}"));
        assert_eq!(r, to);
        assert_eq!(format(k, &r, "  ", "\n").unwrap(), r);
    }
    fn bad(k: Kind, from: &str, message: &str, at: usize) {
        assert_eq!(format(k, from, "  ", "\n"), Err(Problem { message: message.into(), at: Some(at) }), "{from}");
    }

    // The cases of the original's test_formatting.cpp.
    #[test]
    fn json_documents() {
        let j = |a, b| ok(Kind::Json, a, b);
        j(r#"{"b":1,"a":[1,2,{"x":null}],"e":{},"f":[]}"#, "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2,\n    {\n      \"x\": null\n    }\n  ],\n  \"e\": {},\n  \"f\": []\n}");
        j("[1,2]\n\n\n", "[\n  1,\n  2\n]\n");
        j("[1.0, 1E+5, -0, 0.10, 1e-7, \"\\u00e9\\n\\/\", \"é☃\", true, false, null]", "[\n  1.0,\n  1E+5,\n  -0,\n  0.10,\n  1e-7,\n  \"\\u00e9\\n\\/\",\n  \"é☃\",\n  true,\n  false,\n  null\n]");
        j("{\"a\"  :   \"x   y\"  ,\"b\":[ ]}", "{\n  \"a\": \"x   y\",\n  \"b\": []\n}");
        j("{ // lead\n\"a\":1, // trailing\n/* own */\n\"b\": /*inline*/ 2,}\n", "{ // lead\n  \"a\": 1, // trailing\n  /* own */\n  \"b\": /*inline*/ 2,\n}\n");
        j("// header\n[1,\n// before two\n2]\n", "// header\n[\n  1,\n  // before two\n  2\n]\n");
        j("[1 // a\n,2]", "[\n  1 // a\n  ,\n  2\n]");
        j("{\"a\":/* multi\n   line */1}", "{\n  \"a\": /* multi\n   line */ 1\n}");
        j("[[],[[]],{\"a\":{}}]", "[\n  [],\n  [\n    []\n  ],\n  {\n    \"a\": {}\n  }\n]");
        j("\"just a string\"", "\"just a string\"");
        j("  \n \t\n", "  \n \t\n");
        j("// nothing\n/* here */\n", "// nothing\n/* here */\n");
        assert_eq!(format(Kind::Json, "{\"a\":[1]}\r\n", "    ", "\r\n").unwrap(), "{\r\n    \"a\": [\r\n        1\r\n    ]\r\n}\r\n");
    }

    #[test]
    fn json_problems() {
        let j = |a, b, c| bad(Kind::Json, a, b, c);
        j("{\"a\":1 \"b\":2}", "Expected ',' or '}'", 7);
        j("{\"a\" 1}", "Expected ':'", 5);
        j("[1,,2]", "Unexpected ','", 3);
        j("{\"a\":}", "Expected a value", 5);
        j("[1 2]", "Expected ',' or ']'", 3);
        j("{\"a\":tru}", "Invalid value 'tru'", 5);
        j("{\"a\":01}", "Invalid value '01'", 5);
        j("{a:1}", "Expected a string key or '}'", 1);
        j("{\"a\":'x'}", "Unexpected character", 5);
        j("[\"a\nb\"]", "Unterminated string", 1);
        j("[\"\\u12G4\"]", "Invalid escape sequence", 6);
        j("{\"a\":1}}", "Unexpected '}'", 7);
        j("{\"a\":1] ", "Expected '}'", 6);
        j("{\"a\":1", "Unclosed '{'", 6);
        j("{} {}", "Unexpected content after the end of the JSON value", 3);
        j("/* open", "Unterminated comment", 0);
    }

    #[test]
    fn a_comment_among_declarations_may_hold_anything() {
        let t = "<!DOCTYPE a [\n<!ELEMENT a EMPTY>\n<!-- it's ] > \" -->\n]>\n<a><b/></a>";
        assert_eq!(format(Kind::Xml, t, "  ", "\n").unwrap(), "<!DOCTYPE a [\n<!ELEMENT a EMPTY>\n<!-- it's ] > \" -->\n]>\n<a>\n  <b/>\n</a>");
    }

    #[test]
    fn xml_documents() {
        let x = |a, b| ok(Kind::Xml, a, b);
        x("<?xml version=\"1.0\"?><root xmlns:x=\"urn:x\"><x:a id=\"1\"><b>t</b><c/></x:a><d></d></root>\n", "<?xml version=\"1.0\"?>\n<root xmlns:x=\"urn:x\">\n  <x:a id=\"1\">\n    <b>t</b>\n    <c/>\n  </x:a>\n  <d></d>\n</root>\n");
        x("<doc><p>Hello <b>bold</b>  world</p><q/></doc>", "<doc>\n  <p>Hello <b>bold</b>  world</p>\n  <q/>\n</doc>");
        x("<a><pre xml:space=\"preserve\">  <x/>\n  y</pre><b/></a>", "<a>\n  <pre xml:space=\"preserve\">  <x/>\n  y</pre>\n  <b/>\n</a>");
        x("<!DOCTYPE html [<!ENTITY e \"v>\">]><r><!--c--><?pi x?><t><![CDATA[<raw> & stuff]]></t></r>", "<!DOCTYPE html [<!ENTITY e \"v>\">]>\n<r>\n  <!--c-->\n  <?pi x?>\n  <t><![CDATA[<raw> & stuff]]></t>\n</r>");
        x("<r a=\"1\"\n   b='2 > 3'>\n<t>a &amp; b &#x41; &lt;</t>\n</r>", "<r a=\"1\"\n   b='2 > 3'>\n  <t>a &amp; b &#x41; &lt;</t>\n</r>");
        x("<r>\r\n<a>1</a>\r\n</r>\r\n", "<r>\n  <a>1</a>\n</r>\n");
        x("<r><a>\n  </a><b> x </b></r>", "<r>\n  <a>\n  </a>\n  <b> x </b>\n</r>");
        x("<r><!-- only a comment --></r>", "<r>\n  <!-- only a comment -->\n</r>");
        bad(Kind::Xml, "<a><b></a>", "Expected </b> but found </a>", 6);
        bad(Kind::Xml, "<a>", "Unclosed element <a>", 0);
        bad(Kind::Xml, "<a/><b/>", "Only one root element is allowed", 4);
        bad(Kind::Xml, "x<a/>", "Text outside the root element", 0);
        bad(Kind::Xml, "<a b=\"1>", "Unterminated attribute value", 5);
    }

    #[test]
    fn deep() {
        let n = 100_000;
        assert_eq!(format(Kind::Json, &format!("{}{}", "[".repeat(n), "]".repeat(n)), "  ", "\n").unwrap_err().at, None);
        assert!(format(Kind::Json, &format!("{}{}", "[".repeat(3000), "]".repeat(3000)), "  ", "\n").is_ok());
    }
}
