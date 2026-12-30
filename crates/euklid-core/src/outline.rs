//! Symbols of a file for Go to Symbol: line rules for most languages, a scanner of braces for the C family,
//! scripts and CSS. No parser: what looks like a declaration is one.
use regex::{Regex, RegexBuilder};
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Syntax {
    None,
    Markdown,
    /// Statements end with a semicolon.
    CLike,
    /// They end with their line (Go, Kotlin, Swift).
    CLikeLines,
    /// They may end with their line (JavaScript, TypeScript).
    Script,
    Python,
    Shell,
    PowerShell,
    Css,
    Json,
    Yaml,
    Ini,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    /// The class or section around it.
    pub container: String,
    /// Counted from 0.
    pub line: usize,
    pub depth: usize,
}

#[derive(Default, Debug)]
pub struct Outline {
    pub symbols: Vec<Symbol>,
    pub truncated: bool,
}

pub const MOST_BYTES: usize = 4 << 20;
pub const MOST_SYMBOLS: usize = 5000;
/// A longer line is generated text: it is skipped as if it were blank.
const LONGEST_LINE: usize = 20_000;

macro_rules! re {
    ($s:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).unwrap());
        &*R
    }};
}

impl Outline {
    fn add(&mut self, name: &str, kind: &str, line: usize, depth: usize, container: &str) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.truncated || name.is_empty() {
            return;
        }
        if self.symbols.len() >= MOST_SYMBOLS {
            self.truncated = true;
            return;
        }
        self.symbols.push(Symbol { name, kind: kind.into(), container: container.into(), line, depth });
    }
}

fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).map(|l| if l.len() > LONGEST_LINE { "" } else { l }).collect()
}

fn indent(line: &str) -> usize {
    let mut w = 0;
    for b in line.bytes() {
        match b {
            b' ' => w += 1,
            b'\t' => w += 8 - w % 8,
            _ => break,
        }
    }
    w
}

fn markdown(lines: &[&str], out: &mut Outline) {
    let atx = re!(r"^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$");
    let fence = re!(r"^ {0,3}(`{3,}|~{3,})");
    let setext = re!(r"^ {0,3}(=+|-+)[ \t]*$");
    let not_paragraph = re!(r"^(?: {4,}|\t| {0,3}(?:[-*+>]|\d+[.)])(?:[ \t]|$)| {0,3}#)");
    let mut start = 0;
    if lines.first().is_some_and(|l| l.trim() == "---") {
        if let Some(end) = lines[1..].iter().position(|l| matches!(l.trim(), "---" | "...")) {
            start = end + 2;
        }
    }
    let mut parents: Vec<(usize, String)> = vec![];
    let mut heading = |level: usize, name: &str, line: usize, out: &mut Outline| {
        let name = name.replace("**", "").replace('`', "");
        while parents.last().is_some_and(|p| p.0 >= level) {
            parents.pop();
        }
        out.add(&name, &format!("H{level}"), line, level - 1, parents.last().map_or("", |p| &p.1));
        parents.push((level, name.split_whitespace().collect::<Vec<_>>().join(" ")));
    };
    let mut open: Option<&str> = None;
    for (i, line) in lines.iter().enumerate().skip(start) {
        if out.truncated {
            break;
        }
        let mark = fence.captures(line).map(|c| c.get(1).unwrap().as_str());
        if let Some(o) = open {
            if mark.is_some_and(|m| m.as_bytes()[0] == o.as_bytes()[0] && m.len() >= o.len() && line.trim().len() == m.len()) {
                open = None;
            }
        } else if mark.is_some() {
            open = mark;
        } else if let Some(c) = atx.captures(line) {
            heading(c[1].len(), c.get(2).map_or("", |m| m.as_str()), i, out);
        } else if let Some(c) = setext.captures(line).filter(|_| i > start) {
            let before = lines[i - 1];
            if !before.trim().is_empty() && !not_paragraph.is_match(before) && !setext.is_match(before) && !fence.is_match(before) {
                heading(if c[1].starts_with('=') { 1 } else { 2 }, before.trim(), i - 1, out);
            }
        }
    }
}

fn python(lines: &[&str], out: &mut Outline) {
    let declaration = re!(r"^[ \t]*(?:(?:async[ \t]+)?(def)|(class))[ \t]+([A-Za-z_]\w*)");
    let mut scopes: Vec<(usize, String, bool)> = vec![];
    let mut in_string = false;
    for (i, line) in lines.iter().enumerate() {
        let inside = in_string;
        if (line.matches("\"\"\"").count() + line.matches("'''").count()) % 2 == 1 {
            in_string = !in_string;
        }
        let t = line.trim();
        if inside || t.is_empty() || t.starts_with('#') {
            continue;
        }
        let at = indent(line);
        while scopes.last().is_some_and(|s| s.0 >= at) {
            scopes.pop();
        }
        let Some(c) = declaration.captures(line) else { continue };
        let class = c.get(2).is_some();
        let parent = scopes.last();
        let kind = if class { "class" } else if parent.is_some_and(|p| p.2) { "method" } else { "function" };
        out.add(&c[3], kind, i, scopes.len(), parent.map_or("", |p| &p.1));
        scopes.push((at, c[3].into(), class));
    }
}

/// One rule for every line. With no `kind`, the first capture says it.
fn line_rules(lines: &[&str], out: &mut Outline, rule: &Regex, kind: &str, comment: char) {
    for (i, line) in lines.iter().enumerate() {
        if line.trim().starts_with(comment) {
            continue;
        }
        let Some(c) = rule.captures(line) else { continue };
        let name = (1..c.len()).rev().filter_map(|k| c.get(k)).map(|m| m.as_str()).find(|s| !s.is_empty()).unwrap_or("");
        let own = c.get(1).map_or(String::new(), |m| m.as_str().to_lowercase());
        let kind = match (kind, own.as_str()) {
            ("", "class" | "enum") => own.as_str(),
            ("", _) => "function",
            _ => kind,
        };
        out.add(name, kind, i, 0, "");
    }
}

fn yaml(lines: &[&str], out: &mut Outline) {
    let key = re!(r##"^( *)("[^"]*"|'[^']*'|[^\s#\-"'{\[][^:#]*?|-[^\s:#][^:#]*?)[ \t]*:(?:[ \t]+(.*))?$"##);
    let scalar = re!(r"^[|>][-+0-9]*[ \t]*(?:#.*)?$");
    let mut block: Option<usize> = None;
    let mut child: Option<usize> = None;
    let mut parent = String::new();
    for (i, line) in lines.iter().enumerate() {
        let at = indent(line);
        if let Some(b) = block {
            if line.trim().is_empty() || at > b {
                continue;
            }
            block = None;
        }
        let Some(c) = key.captures(line) else { continue };
        if c.get(3).is_some_and(|m| scalar.is_match(m.as_str())) {
            block = Some(at);
        }
        let mut name = &c[2];
        if name.len() >= 2 && name.starts_with(['"', '\'']) {
            name = &name[1..name.len() - 1];
        }
        if at == 0 {
            out.add(name, "key", i, 0, "");
            parent = name.into();
            child = None;
        } else if !parent.is_empty() && *child.get_or_insert(at) == at {
            out.add(name, "key", i, 1, &parent);
        }
    }
}

/// The keys of the outermost object and of the objects right inside it.
fn json(text: &str, out: &mut Outline) {
    let b = text.as_bytes();
    let mut stack: Vec<u8> = vec![];
    let mut parent = String::new();
    let (mut line, mut i) = (0, 0);
    while i < b.len() && !out.truncated {
        match b[i] {
            b'\n' => line += 1,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i + 1 < b.len() && b[i + 1] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    line += (b[i] == b'\n') as usize;
                    i += 1;
                }
                i += 1;
            }
            c @ (b'{' | b'[') => stack.push(c),
            b'}' | b']' => {
                stack.pop();
            }
            b'"' => {
                let (at, start) = (line, i + 1);
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    } else {
                        line += (b[i] == b'\n') as usize;
                    }
                    i += 1;
                }
                let end = i.min(b.len());
                let next = b[(end + 1).min(b.len())..].iter().find(|c| !c.is_ascii_whitespace());
                if next == Some(&b':') && end >= start {
                    let name: String = text[start..end].chars().take(200).collect();
                    if stack == b"{" {
                        out.add(&name, "key", at, 0, "");
                        parent = name;
                    } else if stack == b"{{" && !parent.is_empty() {
                        out.add(&name, "key", at, 1, &parent);
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
}

const STATEMENTS: &[&str] = &[
    "if", "for", "while", "switch", "catch", "return", "sizeof", "alignof", "decltype", "typeof", "new", "delete", "throw", "case", "using", "else", "do",
    "foreach", "lock", "fixed", "synchronized", "with", "when", "match", "assert", "static_assert", "defined", "await", "yield", "function", "func", "fn",
    "fun", "loop", "unsafe", "try", "super", "this", "import", "require", "elif", "guard", "defer",
];
const TYPES: &[&str] = &["class", "struct", "interface", "trait", "impl", "record", "union", "object", "extension", "protocol", "enum"];

#[derive(Default)]
struct Scope {
    container: bool,
    name: String,
    kind: String,
}

#[derive(Default, PartialEq)]
enum What {
    #[default]
    Block,
    Container,
    Function,
    Transparent,
}
#[derive(Default)]
struct Class {
    what: What,
    name: String,
    kind: String,
    qualifier: String,
}
fn class(what: What, name: &str, kind: &str, qualifier: &str) -> Class {
    Class { what, name: name.into(), kind: kind.into(), qualifier: qualifier.into() }
}

struct Braces<'a> {
    syntax: Syntax,
    out: &'a mut Outline,
    scopes: Vec<Scope>,
    blocks: usize,
    header: String,
    parens: usize,
    header_line: usize,
    line: usize,
    in_comment: bool,
    in_template: bool,
    in_directive: bool,
}

impl Braces<'_> {
    fn run(&mut self, lines: &[&str]) {
        for (i, line) in lines.iter().enumerate() {
            if self.out.truncated {
                break;
            }
            self.line = i;
            self.scan(line);
            self.end_line(lines, i);
        }
    }
    fn parent(&self) -> Option<&Scope> {
        self.scopes.iter().rev().find(|s| s.container && !s.name.is_empty())
    }
    fn parent_name(&self) -> String {
        self.parent().map_or(String::new(), |p| p.name.clone())
    }
    fn depth(&self) -> usize {
        self.scopes.iter().filter(|s| s.container && !s.name.is_empty()).count()
    }
    fn append(&mut self, c: char) {
        if self.blocks > 0 {
            return;
        }
        if self.header.is_empty() {
            if c.is_whitespace() {
                return;
            }
            self.header_line = self.line;
        }
        match c {
            '(' | '[' => self.parens += 1,
            ')' | ']' => self.parens = self.parens.saturating_sub(1),
            _ => {}
        }
        self.header.push(c);
        // Generated code: no declaration is this long.
        if self.header.len() > 2000 {
            self.clear();
        }
    }
    fn clear(&mut self) {
        self.header.clear();
        self.parens = 0;
        self.header_line = self.line;
    }

    fn scan(&mut self, line: &str) {
        if self.syntax == Syntax::CLike && !self.in_comment && (self.in_directive || line.trim().starts_with('#') && !line.trim().starts_with("#[") && !line.trim().starts_with("#![")) {
            self.in_directive = line.trim().ends_with('\\');
            return;
        }
        let c: Vec<char> = line.chars().collect();
        let at = |i: usize| c.get(i).copied();
        let mut i = 0;
        while i < c.len() {
            let (ch, next) = (c[i], at(i + 1));
            if self.in_comment {
                if ch == '*' && next == Some('/') {
                    self.in_comment = false;
                    i += 1;
                }
                i += 1;
                continue;
            }
            if self.in_template {
                if ch == '\\' {
                    i += 1;
                } else if ch == '`' {
                    self.in_template = false;
                }
                i += 1;
                continue;
            }
            // In CSS "//" can be part of an address.
            if ch == '/' && next == Some('/') && (self.syntax != Syntax::Css || i == 0 || c[i - 1].is_whitespace()) {
                return;
            }
            if ch == '/' && next == Some('*') {
                self.in_comment = true;
                i += 2;
                continue;
            }
            let c_like = matches!(self.syntax, Syntax::CLike | Syntax::CLikeLines);
            if matches!(ch, '"' | '`') || ch == '\'' && !c_like {
                let mut end = i + 1;
                while at(end).is_some_and(|x| x != ch) {
                    end += if c[end] == '\\' { 2 } else { 1 };
                }
                if end >= c.len() && ch == '`' {
                    self.in_template = true;
                }
                self.append('"');
                self.append('"');
                i = end + 1;
                continue;
            }
            if ch == '\'' {
                // A letter in quotes; else a lifetime of Rust or a separator of digits.
                if next == Some('\\') {
                    let mut end = i + 3;
                    while at(end).is_some_and(|x| x != '\'') {
                        end += 1;
                    }
                    i = end + 1;
                    continue;
                }
                if at(i + 2) == Some('\'') {
                    i += 3;
                    continue;
                }
            }
            match ch {
                '{' => self.open(),
                '}' => self.close(),
                ';' => self.end_statement(),
                _ => self.append(ch),
            }
            i += 1;
        }
    }

    fn end_line(&mut self, lines: &[&str], index: usize) {
        if self.blocks > 0 || self.header.is_empty() {
            return;
        }
        if self.in_comment {
            return self.append(' ');
        }
        // A line of only `public:` or an attribute doesn't move the line of what follows.
        if self.clean().is_empty() {
            return self.clear();
        }
        let next = lines[index + 1..].iter().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
        let starts = |list: &[&str]| list.iter().any(|s| next.starts_with(s));
        let own = self.header.trim();
        let mut keep = self.parens > 0 || next.starts_with('{');
        match self.syntax {
            Syntax::Script | Syntax::CLikeLines => {
                keep |= own.ends_with(|c| ",([{=+-*/%&|<>?:.!\\".contains(c));
                keep |= starts(&[".", "?", ":", ")", "]", ",", "=>", "&&", "||", "extends", "implements", "where", "->"]);
                if !keep {
                    if self.syntax == Syntax::Script {
                        self.record_terminated();
                    }
                    return self.clear();
                }
            }
            // A macro with no semicolon isn't part of what follows.
            Syntax::CLike if own.ends_with(')') && !keep => {
                if !starts(&[":", "-", ",", ")", "const", "override", "final", "noexcept", "throws", "where", "requires", "&", "=", "volatile", "mutable", "try", "[["]) {
                    return self.clear();
                }
            }
            _ => {}
        }
        self.append(' ');
    }

    fn open(&mut self) {
        if self.blocks > 0 {
            self.scopes.push(Scope::default());
            self.blocks += 1;
            return;
        }
        let header = self.clean();
        let r = self.classify(&header, false);
        let (line, depth) = (self.header_line, self.depth());
        let mut block = false;
        match r.what {
            What::Container => {
                let parent = self.parent_name();
                self.out.add(&r.name, &r.kind, line, depth, &parent);
                let name = if r.name.is_empty() { " ".into() } else { r.name };
                self.scopes.push(Scope { container: true, name, kind: r.kind });
            }
            What::Transparent => self.scopes.push(Scope { container: true, ..Default::default() }),
            What::Function => {
                self.add_function(&r);
                block = true;
            }
            What::Block if self.syntax == Syntax::Css => {
                let name: String = header.chars().take(120).collect();
                if re!(r"^@(media|supports|layer|container|document|scope)\b").is_match(&header) {
                    self.out.add(&name, "at-rule", line, 0, "");
                    self.scopes.push(Scope { container: true, ..Default::default() });
                } else {
                    self.out.add(&name, if name.starts_with('@') { "at-rule" } else { "rule" }, line, depth, "");
                    block = true;
                }
            }
            What::Block => block = true,
        }
        if block {
            self.scopes.push(Scope::default());
            self.blocks += 1;
        }
        self.clear();
    }

    fn close(&mut self) {
        if self.scopes.pop().is_some_and(|s| !s.container) {
            self.blocks -= 1;
        }
        if self.blocks == 0 {
            self.clear();
        }
    }

    fn end_statement(&mut self) {
        if self.blocks > 0 {
            return;
        }
        if self.syntax == Syntax::Script {
            self.record_terminated();
        } else if self.syntax != Syntax::Css {
            // Declarations with no body: methods of a type, functions of a header file.
            let kind = self.scopes.last().map_or("", |s| s.kind.as_str());
            if (TYPES.contains(&kind) || self.syntax == Syntax::CLike) && kind != "enum" {
                let r = self.classify(&self.clean(), true);
                if r.what == What::Function {
                    self.add_function(&r);
                }
            }
        }
        self.clear();
    }

    /// `const f = (a) => a + 1;`, `type T = …`.
    fn record_terminated(&mut self) {
        let header = self.clean();
        if header.is_empty() {
            return;
        }
        let mut r = self.function(&header, true);
        if r.what == What::Block {
            r = Self::script_type(&header);
        }
        match r.what {
            What::Function => self.add_function(&r),
            What::Container => {
                let (line, depth, parent) = (self.header_line, self.depth(), self.parent_name());
                self.out.add(&r.name, &r.kind, line, depth, &parent);
            }
            _ => {}
        }
    }

    fn add_function(&mut self, r: &Class) {
        let mut kind = r.kind.as_str();
        let mut container = r.qualifier.clone();
        if let (true, Some(p)) = (container.is_empty(), self.parent()) {
            container = p.name.clone();
            if kind == "function" && TYPES.contains(&p.kind.as_str()) {
                kind = "method";
            }
        } else if !container.is_empty() && kind == "function" {
            kind = "method";
        }
        let (line, depth) = (self.header_line, self.depth());
        self.out.add(&r.name, kind, line, depth, container.trim());
    }

    fn clean(&self) -> String {
        let mut h = self.header.split_whitespace().collect::<Vec<_>>().join(" ");
        if matches!(self.syntax, Syntax::CLike | Syntax::CLikeLines) {
            let access = re!(r"\b(?:public|private|protected|signals|Q_SIGNALS|Q_SLOTS|internal)(?:\s+(?:slots|Q_SLOTS))?\s*:(:?)");
            h = access.replace_all(&h, |c: &regex::Captures| if c[1].is_empty() { String::new() } else { c[0].to_owned() }).into_owned();
        }
        if self.syntax != Syntax::Css {
            h = re!(r"\[\[.*?\]\]|^(?:\s*#?!?\[[^\]]*\])+|@[A-Za-z_][\w.]*(?:\([^()]*\))?").replace_all(&h, "").into_owned();
        }
        re!(r"^template\s*<[^{};]*?>\s*").replace(&h, "").trim().to_owned()
    }

    fn classify(&self, h: &str, declaration: bool) -> Class {
        if h.is_empty() || self.syntax == Syntax::Css {
            return Class::default();
        }
        if self.syntax == Syntax::CLike && re!(r#"^extern\s+""$"#).is_match(h) {
            return class(What::Transparent, "", "", "");
        }
        let f = self.function(h, declaration);
        let t = self.type_of(h);
        if t.what == What::Container && (f.what != What::Function || f.name == t.name) {
            return t;
        }
        if f.what == What::Function { f } else { t }
    }

    fn type_of(&self, h: &str) -> Class {
        let known: &[&str] = match self.syntax {
            Syntax::CLike => &["class", "struct", "interface", "enum", "namespace", "trait", "impl", "mod", "record", "union"],
            Syntax::CLikeLines => &["class", "struct", "interface", "enum", "trait", "object", "extension", "protocol"],
            _ => &["class", "interface", "enum", "namespace", "module"],
        };
        if self.syntax == Syntax::CLikeLines {
            if let Some(c) = re!(r"^type\s+([A-Za-z_]\w*)\s*(?:\[[^\]]*\]\s*)?(struct|interface)\b").captures(h) {
                return class(What::Container, &c[1], &c[2], "");
            }
        }
        if self.syntax == Syntax::Script {
            let alias = Self::script_type(h);
            if alias.what != What::Block {
                return alias;
            }
        }
        let pre = &h[..h.find('(').unwrap_or(h.len())];
        let word = re!(r"(?:^|\s)(class|struct|interface|enum|namespace|trait|impl|mod|module|record|union|object|extension|protocol)(?:[\s<]|$)");
        let Some(m) = word.captures(pre).map(|c| c.get(1).unwrap()) else { return Class::default() };
        let mut kind = m.as_str();
        if !known.contains(&kind) {
            return Class::default();
        }
        // `Record record = …` uses the word and declares nothing.
        if self.syntax != Syntax::Script && pre[..m.start()].contains(['=', '(']) {
            return Class::default();
        }
        let mut rest = pre[m.end()..].trim();
        if kind == "enum" {
            rest = rest.strip_prefix("class ").or_else(|| rest.strip_prefix("struct ")).unwrap_or(rest).trim();
        }
        if kind == "mod" {
            kind = "module";
        }
        // `struct tm* localtime_r(…)` gives back a pointer to a type.
        let base = rest.char_indices().find(|&(i, c)| c == ':' && !rest[i + 1..].starts_with(':') && !rest[..i].ends_with(':'));
        let head = &rest[..base.map_or(rest.len(), |b| b.0)];
        if head.contains(['*', '&']) {
            return Class::default();
        }
        let mut name = String::new();
        if kind == "impl" {
            let rest = re!(r"^<[^>]*>\s*").replace(rest, "");
            name = rest.split(" where ").next().unwrap_or("").trim().into();
        } else {
            for c in re!(r"([A-Za-z_$][\w$]*(?:(?:::|\.)[A-Za-z_$][\w$]*)*)|(:|<|=|\()").captures_iter(rest) {
                let Some(w) = c.get(1).map(|m| m.as_str()) else { break };
                let stop = ["extends", "implements", "where", "final", "sealed", "open"].contains(&w);
                if stop && !name.is_empty() {
                    break;
                }
                if !stop {
                    name = w.into();
                }
            }
        }
        if name.is_empty() {
            if matches!(kind, "namespace" | "module") {
                return class(What::Transparent, "", "", "");
            }
            if !matches!(kind, "struct" | "union" | "enum") && !(self.syntax == Syntax::Script && kind == "class") {
                return Class::default();
            }
        }
        class(What::Container, &name, kind, "")
    }

    fn script_type(h: &str) -> Class {
        match re!(r"^(?:export\s+)?(?:declare\s+)?type\s+([A-Za-z_$][\w$]*)").captures(h) {
            Some(c) => class(What::Container, &c[1], "type", ""),
            None => Class::default(),
        }
    }

    fn script_assignment(h: &str) -> Class {
        let to = re!(r"^(?:export\s+)?(?:(?:public|private|protected|static|readonly|override|declare)\s+)*(?:(?:const|let|var)\s+)?([A-Za-z_$#][\w$.#]*)\s*(?::[^=]*)?=\s*(?:async\s*)?(?:function\b|\([^()]*\)\s*(?::[^=]*)?=>|[A-Za-z_$][\w$]*\s*=>)");
        let property = re!(r"^([A-Za-z_$][\w$]*)\s*:\s*(?:async\s*)?(?:function\b|\([^()]*\)\s*=>)");
        let Some(c) = to.captures(h).or_else(|| property.captures(h)) else { return Class::default() };
        match c[1].rsplit_once('.') {
            Some((q, n)) => class(What::Function, n, "function", if c[1].starts_with("this.") { "" } else { q }),
            None => class(What::Function, &c[1], "function", ""),
        }
    }

    fn function(&self, h: &str, declaration: bool) -> Class {
        let word = re!(r"(?:^|[\s(])(?:function\b\*?|(?:func|fn|fun|def|sub|proc)\b)\s*(?:<[^>]*>\s*)?(?:\([^)]*\)\s*)?([A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)\s*(?:<[^>]*>\s*)?\(");
        if let Some(c) = word.captures(h).filter(|c| !STATEMENTS.contains(&&c[1])) {
            let (q, n) = c[1].rsplit_once('.').unwrap_or(("", &c[1]));
            return class(What::Function, n, "function", q);
        }
        let parent = self.scopes.last();
        if self.syntax == Syntax::Script {
            let a = Self::script_assignment(h);
            if a.what == What::Function {
                return a;
            }
            if parent.is_some_and(|p| p.container && matches!(p.kind.as_str(), "class" | "interface")) {
                let method = re!(r"^(?:(?:public|private|protected|static|async|get|set|override|readonly|abstract|declare)\s+)*\*?\s*(#?[A-Za-z_$][\w$]*)\s*\??\s*(?:<[^()]*>)?\s*\(");
                if let Some(c) = method.captures(h).filter(|c| !STATEMENTS.contains(&&c[1])) {
                    return class(What::Function, &c[1], "method", "");
                }
            }
            return Class::default();
        }
        if self.syntax != Syntax::CLike {
            return Class::default();
        }
        let none = Class::default;
        let Some(paren) = h.find('(').filter(|&p| p > 0) else { return none() };
        let mut depth = 0;
        let Some(close) = h[paren..].char_indices().find_map(|(i, c)| {
            depth += (c == '(') as i32 - (c == ')') as i32;
            (c == ')' && depth == 0).then_some(paren + i)
        }) else {
            return none();
        };
        let mut pre = h[..paren].trim();
        let name: String;
        if let Some(p) = pre.strip_suffix("operator") {
            if !h[paren..].starts_with("()") {
                return none();
            }
            name = "operator()".into();
            pre = p;
        } else {
            let m = re!(r"((?:[A-Za-z_]\w*::)*operator\s*\S+)$").captures(pre).or_else(|| re!(r"(~?[A-Za-z_]\w*(?:\s*::\s*~?[A-Za-z_]\w*)*)\s*(?:<[^<>()]*>)?$").captures(pre));
            let Some(m) = m.map(|c| c.get(1).unwrap()) else { return none() };
            name = m.as_str().replace(' ', "");
            pre = pre[..m.start()].trim();
        }
        let last = name.rsplit("::").next().unwrap_or("");
        if STATEMENTS.contains(&last) || STATEMENTS.contains(&name.as_str()) {
            return none();
        }
        // A call or a first value declares nothing.
        if pre.contains(['=', ',']) || pre.ends_with(['.', '(']) || pre.ends_with("->") || re!(r"\b(?:return|new|else|throw|co_return|goto|echo|print|await|yield|delete)$").is_match(pre) {
            return none();
        }
        let after = &h[close + 1..];
        if after.contains('=') && !after.contains("=>") && !re!(r"=\s*(?:0|default|delete)\s*$").is_match(after) {
            return none();
        }
        let in_type = parent.is_some_and(|p| p.container && TYPES.contains(&p.kind.as_str()));
        let constructor = in_type && parent.is_some_and(|p| last == p.name || last.strip_prefix('~') == Some(&p.name));
        if pre.is_empty() && !name.contains("::") && !constructor {
            return none();
        }
        // Outside a type a declaration needs a type before it: `f(x);` is a call.
        if declaration && !in_type && (pre.is_empty() || name.contains("::")) {
            return none();
        }
        let (q, n) = name.rsplit_once("::").unwrap_or(("", &name));
        class(What::Function, n, "function", q)
    }
}

/// The rules of the file's own language, else of the one it is shown in.
pub fn syntax_for(file_name: &str, language: &crate::languages::Language) -> Syntax {
    match crate::languages::for_path(file_name).map(|l| l.outline) {
        Some(s) if s != Syntax::None => s,
        _ => language.outline,
    }
}

pub fn extract(text: &str, syntax: Syntax) -> Outline {
    let mut end = text.len().min(MOST_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = end < text.len();
    let text = &text[..end];
    let mut out = Outline::default();
    let lines = if matches!(syntax, Syntax::Json | Syntax::None) { vec![] } else { split_lines(text) };
    static POWERSHELL: LazyLock<Regex> = LazyLock::new(|| {
        RegexBuilder::new(r"^[ \t]*(function|filter|workflow|configuration|class|enum)[ \t]+([\w-]+(?::[\w-]+)?)").case_insensitive(true).build().unwrap()
    });
    match syntax {
        Syntax::None => {}
        Syntax::Markdown => markdown(&lines, &mut out),
        Syntax::Python => python(&lines, &mut out),
        Syntax::Shell => {
            let rule = re!(r"^[ \t]*(?:function[ \t]+([A-Za-z_][\w.:-]*)(?:[ \t]*\(\))?|([A-Za-z_][\w.:-]*)[ \t]*\(\))");
            line_rules(&lines, &mut out, rule, "function", '#');
        }
        Syntax::PowerShell => line_rules(&lines, &mut out, &POWERSHELL, "", '#'),
        Syntax::Ini => {
            let rule = re!(r"^[ \t]*\[\[?[ \t]*([^\]]+?)[ \t]*\]\]?[ \t]*(?:[#;].*)?$");
            line_rules(&lines, &mut out, rule, "section", ';');
        }
        Syntax::Yaml => yaml(&lines, &mut out),
        Syntax::Json => json(text, &mut out),
        Syntax::CLike | Syntax::CLikeLines | Syntax::Script | Syntax::Css => Braces {
            syntax,
            out: &mut out,
            scopes: vec![],
            blocks: 0,
            header: String::new(),
            parens: 0,
            header_line: 0,
            line: 0,
            in_comment: false,
            in_template: false,
            in_directive: false,
        }
        .run(&lines),
    }
    out.truncated |= cut;
    out
}

/// `name:12` or `name:12:5` in Go to File: the name, the line and the column (0 with none), counted from 1.
pub fn line_suffix(query: &str) -> Option<(&str, usize, usize)> {
    let c = re!(r"^(.*?\S)\s*:(\d+)(?::(\d+))?:?$").captures(query.trim())?;
    let line = c[2].parse().ok().filter(|&n| n > 0)?;
    Some((c.get(1)?.as_str(), line, c.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(text: &str, syntax: Syntax, wanted: &str, what: &str) {
        let got: Vec<String> = extract(text, syntax)
            .symbols
            .iter()
            .map(|s| format!("{} {}{}@{}", s.kind, if s.container.is_empty() { String::new() } else { format!("{}.", s.container) }, s.name, s.line + 1))
            .collect();
        assert_eq!(got.join("|"), wanted, "{what}");
    }

    /// The original's own examples.
    #[test]
    fn symbols_of_every_syntax() {
        check(r###"---
title: x
---
# Intro
text
## Install `npm`
```
# not a heading
```
Setup
-----
- item
---
#hashtag
### Deep ###
"###, Syntax::Markdown, r###"H1 Intro@4|H2 Intro.Install npm@6|H2 Intro.Setup@10|H3 Setup.Deep@15"###, "Markdown headings skip front matter, fences, list rules and hashtags");
        check(r###"#include <x>
#define MAX(a, b) \
    ((a) > (b) ? (a) : (b))
namespace app {
namespace {
int helper(int value) {
    if (value) { return call(value); }
    return 0;
}
}
class Q_DECL_EXPORT Widget final : public Base {
    DECLARE_THING
    DECLARE_PROPERTY(int x READ x)
public:
    explicit Widget(QObject* parent = nullptr)
        : Base(parent) {}
    ~Widget() override;
    int x() const;
    virtual void paint(Painter& p) = 0;
    int count_ = 0;
private slots:
    void onClick();
};
enum class Color : int { Red, Green };
struct tm* localtime_r(const time_t* t, struct tm* out) {
    return out;
}
void Widget::draw(int x,
                  int y)
{
    auto f = [](int a) { return a; };
}
bool operator==(const A& a, const B& b) { return true; }
static const int table[] = { 1, 2 };
extern "C" {
void exported() {}
}
TEST(Suite, Name) {
}
}
"###, Syntax::CLike, r###"namespace app@4|function app.helper@6|class app.Widget@11|method Widget.Widget@15|method Widget.~Widget@17|method Widget.x@18|method Widget.paint@19|method Widget.onClick@22|enum app.Color@24|function app.localtime_r@25|method Widget.draw@28|function app.operator==@33|function app.exported@36"###, "C++ classes, methods, declarations and functions; calls, lambdas and macros are not symbols");
        check(r###"namespace Runtime {
using Handler = std::function<bool(int)>;
HRESULT forwardKeys(Controller* c, Handler h);
int x = compute(1);
REGISTER_TYPE(Foo);
std::string name() const;
}
"###, Syntax::CLike, r###"namespace Runtime@1|function Runtime.forwardKeys@3|function Runtime.name@6"###, "Header function declarations; aliases, initializers and macro calls are not symbols");
        check(r###"package demo;
@Service
public class Store<T> extends Base implements Api {
    private final Map<String, T> items = new HashMap<>();
    @Override
    public <R> List<R> load(String key) throws IOException {
        Runnable r = new Runnable() { public void run() {} };
        return null;
    }
    interface Listener { void changed(int value); }
    enum Kind { A("a"), B("b"); Kind(String s) {} }
}
"###, Syntax::CLike, r###"class Store@3|method Store.load@6|interface Store.Listener@10|method Listener.changed@10|enum Store.Kind@11|method Kind.Kind@11"###, "Java classes, generic methods, nested types and enum constructors; anonymous classes are not symbols");
        check(r###"use std::fmt;
#[derive(Debug)]
pub struct Point<'a> { name: &'a str }
impl<'a> fmt::Display for Point<'a> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "{}", '{') }
}
pub trait Shape { fn area(&self) -> f64; }
mod tests {
    #[test]
    fn works() { let c = '}'; }
}
"###, Syntax::CLike, r###"struct Point@3|impl fmt::Display for Point<'a>@4|method fmt::Display for Point<'a>.fmt@5|trait Shape@7|method Shape.area@7|module tests@8|function tests.works@10"###, "Rust items, lifetimes and character literals");
        check(r###"package main

import (
	"fmt"
)

type Server struct {
	name string
}

func (s *Server) Start() error {
	if s == nil {
		return nil
	}
	return nil
}

func main() {
	fmt.Println("{")
}
"###, Syntax::CLikeLines, r###"struct Server@7|function Start@11|function main@18"###, "Go types and functions");
        check(r###"import React from 'react';
export default function App() {
  const inner = () => {};
  return <div>{'}'}</div>;
}
export const useThing = async (id) => {
  return id
}
const add = (a, b) => a + b;
module.exports.helper = function () {}
export type Props = { title: string }
interface Api {
  load(id: string): Promise<void>;
}
@Component({
  selector: 'x',
})
export class Panel extends Base {
  state = { open: false };
  static async create() {
    return new Panel()
  }
  handleClick = (event) => {
  }
  get value() {
    return 1
  }
}
describe('panel', () => {
  it('works', () => {})
})
app.get('/', (req, res) => {
})
const message = `multi
line { template`
function after() {}
"###, Syntax::Script, r###"function App@2|function useThing@6|function add@9|method module.exports.helper@10|type Props@11|interface Api@12|method Api.load@13|class Panel@18|method Panel.create@20|method Panel.handleClick@23|method Panel.value@25|function after@36"###, "JavaScript and TypeScript functions, arrows, classes and types; callbacks are not symbols");
        check(r###"import os

class Loader(Base):
    """A docstring.
    def not_a_function():
    """
    def load(self):
        def inner():
            pass
    async def fetch(self):
        pass

def main():
    pass
"###, Syntax::Python, r###"class Loader@3|method Loader.load@7|function load.inner@8|method Loader.fetch@10|function main@13"###, "Python classes, methods and nested functions; docstrings are skipped");
        check(r###"# comment() {
function setup {
}
build() {
}
"###, Syntax::Shell, r###"function setup@2|function build@4"###, "Shell functions");
        check(r###"function Get-Thing {
}
class Helper {
}
FILTER Only-Odd { }
"###, Syntax::PowerShell, r###"function Get-Thing@1|class Helper@3|function Only-Odd@5"###, "PowerShell functions and classes");
        check(r###"[core]
name = x
[[servers]]
; [comment]
"###, Syntax::Ini, r###"section core@1|section servers@3"###, "INI and TOML sections");
        check(r###"@import "base.css";
body, html {
  margin: 0; /* { */
  background: url(http://example.com/a.png);
}
@media (max-width: 600px) {
  .card { padding: 0; }
}
@font-face { font-family: x; }
"###, Syntax::Css, r###"rule body, html@2|at-rule @media (max-width: 600px)@6|rule .card@7|at-rule @font-face@9"###, "CSS rules and at-rules");
        check(r###"{
  // comment
  "name": "x",
  "scripts": {
    "build": "vite",
    "deep": { "no": 1 }
  },
  "list": [ { "no": 2 } ],
  "text": "a: b"
}
"###, Syntax::Json, r###"key name@3|key scripts@4|key scripts.build@5|key scripts.deep@6|key list@8|key text@9"###, "JSON keys of the first two object levels");
        check(r###"openapi: 3.0.0
paths:
  /users:
    get:
      summary: x
  /items:
    get: {}
description: |
  key: not
  more: text
# comment: no
- item: no
"###, Syntax::Yaml, r###"key openapi@1|key paths@2|key paths./users@3|key paths./items@6|key description@8"###, "YAML keys of the first two levels; block scalars and comments are skipped");
    }

    #[test]
    fn bounds() {
        let o = extract(&"# H\n".repeat(MOST_SYMBOLS + 10), Syntax::Markdown);
        assert!(o.symbols.len() == MOST_SYMBOLS && o.truncated);
        let o = extract(&format!("# Top\n{}", "x".repeat(MOST_BYTES + 10)), Syntax::Markdown);
        assert!(o.symbols.len() == 1 && o.truncated);
        let mut s = String::from("var a=");
        while s.len() < MOST_BYTES - 100 {
            s += "{x:[1,2,(3)],";
        }
        let o = extract(&(s + "\nfunction later() {\n}\n"), Syntax::Script);
        assert_eq!((o.symbols.len(), o.symbols[0].line), (1, 1));
    }

    #[test]
    fn a_line_after_a_name() {
        assert_eq!(line_suffix("main.cpp:42"), Some(("main.cpp", 42, 0)));
        assert_eq!(line_suffix(" src/app.ts:7:3 "), Some(("src/app.ts", 7, 3)));
        assert_eq!(line_suffix(r"C:\work\a.txt:12"), Some((r"C:\work\a.txt", 12, 0)));
        for q in ["main.cpp", ":12", "main.cpp:0", "main.cpp:x"] {
            assert_eq!(line_suffix(q), None, "{q}");
        }
    }
}
