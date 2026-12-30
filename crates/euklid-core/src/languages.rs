//! The one table of file languages: names and extensions, comment tokens and outline rules.

use crate::outline::Syntax;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Comment {
    pub line: &'static str,
    pub block_start: &'static str,
    pub block_end: &'static str,
}

impl Comment {
    pub fn is_empty(&self) -> bool {
        self.line.is_empty() && self.block_start.is_empty()
    }
}

#[derive(Debug)]
pub struct Language {
    /// Stable key; never shown.
    pub id: &'static str,
    /// The status bar and Select Language name, also kept in sessions.
    pub label: &'static str,
    pub extensions: &'static str,
    pub file_names: &'static str,
    pub comment: Comment,
    pub outline: Syntax,
    /// Unlisted languages only give their files comment tokens and outline rules.
    pub listed: bool,
    pub shown_as: &'static str,
}

const NONE: Comment = Comment { line: "", block_start: "", block_end: "" };
const SLASHES: Comment = Comment { line: "//", block_start: "/*", block_end: "*/" };
const HASH: Comment = line("#");
const MARKUP: Comment = Comment { line: "", block_start: "<!--", block_end: "-->" };
const DASHES: Comment = line("--");
const SEMICOLON: Comment = line(";");
const PERCENT: Comment = line("%");

const fn line(l: &'static str) -> Comment {
    Comment { line: l, block_start: "", block_end: "" }
}

const fn l(
    id: &'static str,
    label: &'static str,
    extensions: &'static str,
    file_names: &'static str,
    comment: Comment,
    outline: Syntax,
) -> Language {
    Language { id, label, extensions, file_names, comment, outline, listed: true, shown_as: "" }
}

const fn u(id: &'static str, label: &'static str, extensions: &'static str, comment: Comment, outline: Syntax, shown_as: &'static str) -> Language {
    Language { id, label, extensions, file_names: "", comment, outline, listed: false, shown_as }
}

use Syntax as S;

/// Listed languages in Select Language order, then the unlisted ones.
pub static ALL: &[Language] = &[
    l("plaintext", "Plain Text", "txt text log", "", NONE, S::None),
    l("assembly", "Assembly", "asm masm", "", SEMICOLON, S::None),
    l("batch", "Batch", "bat cmd", "", line("REM"), S::None),
    l("csharp", "C#", "cs csx", "", SLASHES, S::CLike),
    l("cpp", "C++", "c h cc cpp cxx c++ hh hpp hxx inl ipp cu ino", "", SLASHES, S::CLike),
    l("cmake", "CMake", "cmake", "cmakelists.txt", HASH, S::None),
    l("coffeescript", "CoffeeScript", "coffee", "", HASH, S::None),
    l("css", "CSS", "css", "", Comment { line: "", block_start: "/*", block_end: "*/" }, S::Css),
    l("csv", "CSV", "csv", "", NONE, S::None),
    l("d", "D", "d", "", SLASHES, S::None),
    l("dart", "Dart", "dart", "", SLASHES, S::CLike),
    l("diff", "Diff", "diff patch", "", NONE, S::None),
    l("dockerfile", "Dockerfile", "dockerfile", "dockerfile containerfile", HASH, S::None),
    l("fortran", "Fortran", "f90 f95 f03 f08", "", line("!"), S::None),
    l("fortran77", "Fortran 77", "f for f77", "", NONE, S::None),
    l("go", "Go", "go", "", SLASHES, S::CLikeLines),
    l("groovy", "Groovy", "groovy gradle", "", SLASHES, S::CLikeLines),
    l("html", "HTML", "html htm xhtml", "", MARKUP, S::None),
    l("ini", "INI", "ini cfg conf inf reg desktop gitconfig", "", SEMICOLON, S::Ini),
    l("java", "Java", "java", "", SLASHES, S::CLike),
    l("javascript", "JavaScript", "js mjs cjs jsx", "", SLASHES, S::Script),
    l("json", "JSON", "json geojson webmanifest", "", NONE, S::Json),
    l("kotlin", "Kotlin", "kt kts", "", SLASHES, S::CLikeLines),
    l("less", "Less", "less", "", SLASHES, S::Css),
    l("lua", "Lua", "lua", "", DASHES, S::None),
    l("makefile", "Makefile", "mk mak", "makefile gnumakefile", HASH, S::None),
    l("markdown", "Markdown", "md markdown mdown mkd mdx", "", MARKUP, S::Markdown),
    l("pascal", "Pascal", "pas pp dpr lpr", "", SLASHES, S::None),
    l("perl", "Perl", "pl pm perl", "", HASH, S::None),
    l("php", "PHP", "php phtml", "", SLASHES, S::CLike),
    l("po", "PO", "po pot", "", HASH, S::None),
    l("powershell", "PowerShell", "ps1 psm1 psd1", "", HASH, S::PowerShell),
    l("properties", "Properties", "properties env editorconfig gitattributes gitignore gitmodules npmrc", "", HASH, S::Ini),
    l("python", "Python", "py pyw pyi", "", HASH, S::Python),
    l("ruby", "Ruby", "rb gemspec rake", "rakefile gemfile", HASH, S::None),
    l("rust", "Rust", "rs", "", SLASHES, S::CLike),
    l("scala", "Scala", "scala sc", "", SLASHES, S::CLikeLines),
    l("scss", "SCSS", "scss sass", "", SLASHES, S::Css),
    l("shellscript", "Shell Script", "sh bash zsh ksh bashrc zshrc bash_profile profile", "", HASH, S::Shell),
    l("sql", "SQL", "sql", "", DASHES, S::None),
    l("svg", "SVG", "svg", "", MARKUP, S::None),
    l("swift", "Swift", "swift", "", SLASHES, S::CLikeLines),
    l("tcl", "Tcl", "tcl", "", HASH, S::None),
    l("tex", "TeX", "tex sty cls ltx", "", PERCENT, S::None),
    l("toml", "TOML", "toml", "", HASH, S::Ini),
    l("tsv", "TSV", "tsv", "", NONE, S::None),
    l("typescript", "TypeScript", "ts tsx mts cts", "", SLASHES, S::Script),
    l("verilog", "Verilog", "v sv svh vh", "", SLASHES, S::None),
    l("vhdl", "VHDL", "vhd vhdl", "", DASHES, S::None),
    l("xml", "XML", "xml xsd xsl xslt xaml csproj vbproj vcxproj props targets resx nuspec", "", MARKUP, S::None),
    l("yaml", "YAML", "yaml yml", "", HASH, S::Yaml),
    u("jsonc", "JSON with Comments", "jsonc json5", SLASHES, S::Json, "json"),
    u("objectivecpp", "Objective-C++", "mm", SLASHES, S::CLike, ""),
    u("matlab", "MATLAB", "m", PERCENT, S::None, ""),
    u("protobuf", "Protocol Buffers", "proto", SLASHES, S::None, ""),
    u("zig", "Zig", "zig", SLASHES, S::None, ""),
    u("fish", "Fish", "fish", HASH, S::None, ""),
    u("r", "R", "r", HASH, S::None, ""),
    u("terraform", "Terraform", "tf", HASH, S::None, ""),
    u("nix", "Nix", "nix", HASH, S::None, ""),
    u("elixir", "Elixir", "ex exs", HASH, S::None, ""),
    u("julia", "Julia", "jl", HASH, S::None, ""),
    u("haskell", "Haskell", "hs", DASHES, S::None, ""),
    u("elm", "Elm", "elm", DASHES, S::None, ""),
    u("ada", "Ada", "ada", DASHES, S::None, ""),
    u("clojure", "Clojure", "clj", SEMICOLON, S::None, ""),
    u("lisp", "Lisp", "lisp", SEMICOLON, S::None, ""),
    u("emacslisp", "Emacs Lisp", "el", SEMICOLON, S::None, ""),
    u("erlang", "Erlang", "erl", PERCENT, S::None, ""),
    u("vue", "Vue", "vue", MARKUP, S::None, ""),
];

struct Index {
    by_id: HashMap<&'static str, &'static Language>,
    by_label: HashMap<String, &'static Language>,
    by_extension: HashMap<&'static str, &'static Language>,
    by_file_name: HashMap<&'static str, &'static Language>,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let mut i = Index { by_id: HashMap::new(), by_label: HashMap::new(), by_extension: HashMap::new(), by_file_name: HashMap::new() };
    for lang in ALL {
        i.by_id.insert(lang.id, lang);
        i.by_label.insert(lang.label.to_lowercase(), lang);
        for e in lang.extensions.split(' ').filter(|e| !e.is_empty()) {
            i.by_extension.insert(e, lang);
        }
        for n in lang.file_names.split(' ').filter(|n| !n.is_empty()) {
            i.by_file_name.insert(n, lang);
        }
    }
    i
});

pub fn plain_text() -> &'static Language {
    &ALL[0]
}

pub fn by_id(id: &str) -> Option<&'static Language> {
    INDEX.by_id.get(id).copied()
}

/// The language with this label, ignoring case and surrounding spaces.
pub fn by_label(label: &str) -> Option<&'static Language> {
    INDEX.by_label.get(&label.trim().to_lowercase()).copied()
}

/// The language of a file: its whole name first (Makefile), then its extension.
pub fn for_path(path: &str) -> Option<&'static Language> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    if let Some(l) = INDEX.by_file_name.get(name.as_str()) {
        return Some(l);
    }
    // A name with no dot has no extension: a file called "r" is not R.
    let dot = name.rfind('.')?;
    INDEX.by_extension.get(&name[dot + 1..]).copied()
}

/// The language the editor shows for a file: a listed one, else Plain Text.
pub fn shown_for_path(path: &str) -> &'static Language {
    match for_path(path) {
        Some(l) if l.listed => l,
        Some(l) => by_id(l.shown_as).unwrap_or(plain_text()),
        None => plain_text(),
    }
}

/// The comment tokens of the editor language, else those of the file's own.
pub fn comment_for(language_label: &str, path: &str) -> Comment {
    match by_label(language_label) {
        Some(l) if !l.comment.is_empty() => l.comment,
        _ => for_path(path).map(|l| l.comment).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup() {
        assert_eq!(for_path("C:\\a\\Makefile").unwrap().id, "makefile");
        assert_eq!(for_path("/x/CMakeLists.txt").unwrap().id, "cmake");
        assert_eq!(for_path("a.JSONC").unwrap().id, "jsonc");
        assert_eq!(shown_for_path("a.jsonc").label, "JSON");
        assert_eq!(shown_for_path("a.zig").label, "Plain Text");
        assert!(for_path("r").is_none() && for_path("").is_none());
        assert_eq!(for_path(".gitignore").unwrap().id, "properties");
        assert_eq!(by_label(" c++ ").unwrap().id, "cpp");
        assert_eq!(comment_for("Plain Text", "x.zig").line, "//");
        // Labels, ids, extensions and names are unique, so no entry hides another.
        let exts: Vec<_> = ALL.iter().flat_map(|l| l.extensions.split(' ')).filter(|e| !e.is_empty()).collect();
        assert_eq!(exts.len(), INDEX.by_extension.len());
        assert_eq!(ALL.len(), INDEX.by_label.len());
    }
}
