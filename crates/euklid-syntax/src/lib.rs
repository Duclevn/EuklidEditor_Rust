//! Syntax colouring, one line at a time: `Lexer::line` takes the state at the start of a line and
//! returns the state at the start of the next one, so an edit re-lexes only until the states
//! agree again. The keyword lists and what each kind of token is coloured as come from the
//! original's `editor/language-data`.

mod lexilla;
mod rules;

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
    /// What the folder of a language hands on.
    pub(crate) fold: u32,
}

/// How a language folds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Folding {
    None,
    /// By what each line opens and closes (`LineInfo::fold`).
    Levels(Last),
    /// By indentation (Python, YAML, CoffeeScript); lines with only a comment go with the lines around them.
    Indentation {
        /// A comment may have blanks before it.
        indented: bool,
        /// An empty last line takes no part.
        to_text: bool,
    },
}
pub use lexilla::folds::Last;

/// What a line does to the level of folding: it lies on `own`, the next line starts from `next`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Fold {
    pub own: i16,
    pub next: i16,
    pub flags: u8,
}

impl Fold {
    /// `own` and `next` are the levels themselves; without it they count from the level the lines before reached.
    pub const FIXED: u8 = 1;
    /// The line heads a region.
    pub const HEAD: u8 = 2;
    /// It does if the next line lies deeper.
    pub const MAYBE: u8 = 4;
    /// Nothing but blanks: it goes with the region above it.
    pub const BLANK: u8 = 8;
    pub fn has(self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LineInfo {
    pub next: State,
    pub fold: Fold,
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
    run: lexilla::Run,
    folder: Option<lexilla::folds::Folder>,
    /// A line's colours can depend on this many lines after it.
    reach: usize,
    styles: lexilla::Styles,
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
    pub(crate) fn all(&self, set: usize) -> impl Iterator<Item = &'static str> + '_ {
        self.sets.get(set).into_iter().flatten().copied()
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

/// The languages that have a lexer.
pub const IDS: [&str; 48] = [
    "assembly", "batch", "cmake", "coffeescript", "cpp", "csharp", "css", "d", "dart", "diff", "dockerfile", "fortran", "fortran77", "go",
    "groovy", "html", "ini", "java", "javascript", "json", "kotlin", "less", "lua", "makefile", "markdown", "pascal", "perl", "php", "po",
    "powershell", "properties", "python", "ruby", "rust", "scala", "scss", "shellscript", "sql", "svg", "swift", "tcl", "tex", "toml",
    "typescript", "verilog", "vhdl", "xml", "yaml",
];

static LEXERS: LazyLock<Mutex<HashMap<&'static str, Arc<Lexer>>>> = LazyLock::new(Default::default);

/// The lexer of a language by its id (`euklid_core::languages`), or `None` when it has none.
pub fn lexer(id: &str) -> Option<Arc<Lexer>> {
    let id = if id == "jsonc" { "json" } else { IDS.into_iter().find(|i| *i == id)? };
    let made = LEXERS.lock().unwrap().entry(id).or_insert_with(|| {
        let rules = rules::rules(id);
        let folder = lexilla::folds::of(id).map(|f| f.0);
        let words = Words::load(keyword_file(id), rules.fold_case);
        Arc::new(Lexer { id, rules, words, run: lexilla::run(id), folder, reach: lexilla::reach(id), styles: lexilla::styles(id) })
    }).clone();
    Some(made)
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

    /// How many lines before an edit may change with it.
    pub fn reach(&self) -> usize {
        self.reach
    }

    /// Lexes one line, given without its line break.
    pub fn line(&self, state: State, line: &[u8], out: &mut Vec<Token>) -> LineInfo {
        self.line_before(state, line, &|_| None, out)
    }

    /// Lexes one line; `ahead(n)` is the n-th line after it, which a few languages look at.
    pub fn line_before(&self, state: State, line: &[u8], ahead: &dyn Fn(usize) -> Option<Vec<u8>>, out: &mut Vec<Token>) -> LineInfo {
        out.clear();
        if line.len() > MAX_LINE {
            return LineInfo { next: state, fold: Fold::default() };
        }
        let mut scan = Scan { line, out };
        let mut cx = lexilla::Cx::new(&mut scan, &self.styles, ahead);
        let mut next = (self.run)(self, state, &mut cx);
        next.fold = state.fold;
        let fold = self.folder.map_or(Fold::default(), |f| {
            cx.end_style();
            f(self, &cx, &mut next.fold)
        });
        LineInfo { next, fold }
    }
}

/// A longer line is shown without colours.
pub const MAX_LINE: usize = 200_000;

pub(crate) struct Scan<'a> {
    pub line: &'a [u8],
    pub out: &'a mut Vec<Token>,
}

impl Scan<'_> {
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
}

#[cfg(test)]
mod tests;
