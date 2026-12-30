//! Syntax colouring, one line at a time: `Lexer::line` takes the state at the start of a line and
//! returns the state at the start of the next one, so an edit re-lexes only until the states
//! agree again. The keyword lists and what each kind of token is coloured as come from the
//! original's `editor/language-data`.

mod generic;
mod markup;
mod rules;
mod text;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

/// What a stretch of text is; each class is a `syntax.*` colour of the theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
#[repr(u8)]
pub enum Class {
    #[default]
    Text,
    Heading,
    Keyword,
    String,
    Comment,
    Number,
    Link,
    Type,
    Function,
    Variable,
    Operator,
    Property,
    Constant,
    Boolean,
    Tag,
    Attribute,
    Meta,
    Addition,
    Deletion,
    Warning,
    Error,
}

impl Class {
    pub const COUNT: usize = 21;
    /// The key under `syntax` in the theme files; `None` for ordinary text.
    pub fn token(self) -> Option<&'static str> {
        use Class::*;
        Some(match self {
            Text => return None,
            Heading => "heading",
            Keyword => "keyword",
            String => "string",
            Comment => "comment",
            Number => "number",
            Link => "link",
            Type => "type",
            Function => "function",
            Variable => "variable",
            Operator => "operator",
            Property => "property",
            Constant => "constant",
            Boolean => "boolean",
            Tag => "tag",
            Attribute => "attribute",
            Meta => "meta",
            Addition => "addition",
            Deletion => "deletion",
            Warning => "warning",
            Error => "error",
        })
    }
    pub fn all() -> impl Iterator<Item = Class> {
        use Class::*;
        [
            Text, Heading, Keyword, String, Comment, Number, Link, Type, Function, Variable, Operator, Property, Constant,
            Boolean, Tag, Attribute, Meta, Addition, Deletion, Warning, Error,
        ]
        .into_iter()
    }
}

/// Bytes `start..end` of the line are `class`. Text between tokens is `Class::Text`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Token {
    pub start: u32,
    pub end: u32,
    pub class: Class,
}

/// Where a line starts: in ordinary code, in a comment, in a string, ...
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct State {
    pub(crate) mode: u8,
    /// Embedded languages: which one, and its own mode.
    pub(crate) inner: u8,
    pub(crate) inner_mode: u8,
    pub(crate) flag: u8,
    pub(crate) n: u32,
    pub(crate) hash: u32,
}

/// How a language folds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Folding {
    None,
    /// `LineInfo::fold` counts what the line opens minus what it closes.
    Pairs,
    /// By indentation (Python, YAML).
    Indentation,
    /// `LineInfo::fold` is the heading level (Markdown).
    Headings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LineInfo {
    pub next: State,
    pub fold: i16,
}

/// Smart indentation: what opens and closes a block, and the words that start one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocks {
    pub start: &'static str,
    pub end: &'static str,
    pub keywords: &'static str,
}

pub struct Lexer {
    pub(crate) id: &'static str,
    pub(crate) rules: rules::Rules,
    pub(crate) words: Words,
}

#[derive(Default)]
pub(crate) struct Words {
    sets: Vec<HashSet<&'static str>>,
    longest: usize,
    /// Keywords are matched in any case (the sets hold lower case).
    fold_case: bool,
}

impl Words {
    fn load(source: &'static str, fold_case: bool) -> Self {
        let mut w = Words { fold_case, ..Default::default() };
        w.sets.resize_with(7, HashSet::new);
        let mut set = 0;
        for line in source.lines() {
            if let Some(n) = line.strip_prefix("# set ") {
                set = n.trim().parse().unwrap_or(0).min(6);
                continue;
            }
            for word in line.split_ascii_whitespace() {
                w.longest = w.longest.max(word.len());
                w.sets[set].insert(word);
            }
        }
        w
    }
    /// `set` counts from 1.
    pub(crate) fn has(&self, set: usize, word: &[u8]) -> bool {
        if word.len() > self.longest {
            return false;
        }
        let Some(s) = self.sets.get(set) else { return false };
        if s.is_empty() {
            return false;
        }
        if self.fold_case {
            let mut b = [0u8; 64];
            if word.len() > b.len() {
                return false;
            }
            let b = &mut b[..word.len()];
            b.copy_from_slice(word);
            b.make_ascii_lowercase();
            std::str::from_utf8(b).is_ok_and(|w| s.contains(w))
        } else {
            std::str::from_utf8(word).is_ok_and(|w| s.contains(w))
        }
    }
}

macro_rules! keyword_files {
    ($($id:literal),* $(,)?) => {
        fn keyword_file(id: &str) -> &'static str {
            match id { $($id => include_str!(concat!("../keywords/", $id, ".txt")),)* _ => "" }
        }
    };
}
keyword_files!(
    "assembly", "batch", "cmake", "coffeescript", "cpp", "csharp", "css", "d", "dart", "dockerfile", "fortran", "fortran77", "go",
    "groovy", "html", "java", "javascript", "json", "kotlin", "less", "lua", "pascal", "perl", "php", "powershell", "python", "ruby",
    "rust", "scala", "scss", "shellscript", "sql", "swift", "tcl", "tex", "typescript", "verilog", "vhdl", "yaml",
);

static LEXERS: LazyLock<Mutex<HashMap<&'static str, Option<Arc<Lexer>>>>> = LazyLock::new(Default::default);

/// The lexer of a language by its id (`euklid_core::languages`), or `None` when it has none.
pub fn lexer(id: &str) -> Option<Arc<Lexer>> {
    let id = rules::canonical(id)?;
    LEXERS
        .lock()
        .unwrap()
        .entry(id)
        .or_insert_with(|| {
            let rules = rules::rules(id)?;
            let words = Words::load(keyword_file(id), rules.fold_case);
            Some(Arc::new(Lexer { id, rules, words }))
        })
        .clone()
}

/// The language of a fenced code block's info string ("js", "rust,ignore", "c++").
pub fn lexer_for_tag(tag: &str) -> Option<Arc<Lexer>> {
    let tag = tag.trim().split([' ', ',', '{', ':']).next().unwrap_or("").trim_start_matches('.').to_ascii_lowercase();
    let id = match tag.as_str() {
        "js" | "jsx" | "mjs" | "node" => "javascript",
        "ts" | "tsx" => "typescript",
        "c" | "h" | "c++" | "hpp" | "cc" | "cxx" | "objc" | "objective-c" | "arduino" | "glsl" | "hlsl" | "cuda" => "cpp",
        "cs" | "c#" => "csharp",
        "py" | "python3" | "py3" => "python",
        "rs" => "rust",
        "sh" | "bash" | "zsh" | "shell" | "console" | "shellsession" | "ksh" | "fish" => "shellscript",
        "ps" | "ps1" | "pwsh" => "powershell",
        "bat" | "cmd" | "dosbatch" => "batch",
        "yml" => "yaml",
        "kt" | "kts" => "kotlin",
        "rb" => "ruby",
        "md" => "markdown",
        "htm" | "xhtml" | "vue" | "svelte" => "html",
        "xsl" | "xslt" | "plist" | "svg" | "xsd" => "xml",
        "jsonc" | "json5" | "jsonl" | "ndjson" | "webmanifest" => "json",
        "golang" => "go",
        "patch" => "diff",
        "make" | "mk" => "makefile",
        "docker" | "containerfile" => "dockerfile",
        "latex" => "tex",
        "asm" | "nasm" => "assembly",
        "pl" => "perl",
        "conf" | "cfg" => "ini",
        "env" | "dotenv" => "properties",
        "coffee" => "coffeescript",
        "sass" => "scss",
        "sv" | "systemverilog" => "verilog",
        "postgresql" | "mysql" | "plsql" | "tsql" | "sqlite" => "sql",
        t => return lexer(t),
    };
    lexer(id)
}

impl Lexer {
    pub fn id(&self) -> &'static str {
        self.id
    }
    pub fn folding(&self) -> Folding {
        self.rules.folding
    }
    pub fn blocks(&self) -> Option<Blocks> {
        self.rules.blocks
    }

    /// Lexes one line, given without its line break.
    pub fn line(&self, state: State, line: &[u8], out: &mut Vec<Token>) -> LineInfo {
        out.clear();
        let mut s = Scan { line, i: 0, out, fold: 0 };
        // A NUL byte or a very long line is no source code: leave it plain and keep the state.
        if line.len() > MAX_LINE {
            return LineInfo { next: state, fold: 0 };
        }
        let next = match self.rules.family {
            rules::Family::Generic => generic::line(self, state, &mut s),
            rules::Family::Html | rules::Family::Xml | rules::Family::Php => markup::line(self, state, &mut s),
            rules::Family::Css => text::css(self, state, &mut s),
            rules::Family::Json => text::json(state, &mut s),
            rules::Family::Yaml => text::yaml(self, state, &mut s),
            rules::Family::Markdown => text::markdown(state, &mut s),
            rules::Family::Ini => text::ini(self, state, &mut s),
            rules::Family::Diff => text::diff(state, &mut s),
            rules::Family::Makefile => text::makefile(state, &mut s),
            rules::Family::Batch => text::batch(self, state, &mut s),
            rules::Family::Tex => text::tex(self, state, &mut s),
            rules::Family::Po => text::po(state, &mut s),
        };
        LineInfo { next, fold: s.fold.clamp(i16::MIN as i32, i16::MAX as i32) as i16 }
    }
}

/// A longer line is shown without colours.
pub const MAX_LINE: usize = 200_000;

pub(crate) struct Scan<'a> {
    pub line: &'a [u8],
    pub i: usize,
    pub out: &'a mut Vec<Token>,
    pub fold: i32,
}

impl Scan<'_> {
    pub fn peek(&self, k: usize) -> u8 {
        self.line.get(self.i + k).copied().unwrap_or(0)
    }
    pub fn done(&self) -> bool {
        self.i >= self.line.len()
    }
    pub fn at(&self, s: &str) -> bool {
        self.line[self.i.min(self.line.len())..].starts_with(s.as_bytes())
    }
    pub fn at_no_case(&self, s: &str) -> bool {
        self.line.get(self.i..self.i + s.len()).is_some_and(|x| x.eq_ignore_ascii_case(s.as_bytes()))
    }
    pub fn token(&mut self, start: usize, end: usize, class: Class) {
        if start >= end || class == Class::Text {
            return;
        }
        if let Some(l) = self.out.last_mut() {
            if l.end as usize == start && l.class == class {
                l.end = end as u32;
                return;
            }
        }
        self.out.push(Token { start: start as u32, end: end as u32, class });
    }
    /// The bytes from `start` to here.
    pub fn take(&mut self, start: usize, class: Class) {
        let end = self.i.min(self.line.len());
        self.token(start, end, class);
    }
    pub fn rest(&mut self, class: Class) {
        let (a, b) = (self.i, self.line.len());
        self.token(a, b, class);
        self.i = b;
    }
    pub fn find(&self, s: &str) -> Option<usize> {
        find(self.line, self.i, s.as_bytes())
    }
    pub fn skip_space(&mut self) {
        while matches!(self.peek(0), b' ' | b'\t') {
            self.i += 1;
        }
    }
    /// The identifier here: ASCII letters, digits, `_`, any non-ASCII letter and `extra`.
    pub fn word(&self, extra: &[u8]) -> usize {
        self.line[self.i..].iter().take_while(|&&b| is_word(b) || extra.contains(&b)).count()
    }
}

pub(crate) fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let hay = hay.get(from..)?;
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while let Some(p) = hay[i..].iter().position(|&b| b == first) {
        i += p;
        if hay[i..].starts_with(needle) {
            return Some(from + i);
        }
        i += 1;
        if i + needle.len() > hay.len() {
            return None;
        }
    }
    None
}

pub(crate) fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

pub(crate) fn hash(b: &[u8]) -> u32 {
    b.iter().fold(0x811c9dc5u32, |h, &c| (h ^ c as u32).wrapping_mul(0x01000193)) | 1
}

#[cfg(test)]
mod tests;
