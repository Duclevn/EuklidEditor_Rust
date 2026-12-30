use crate::{Blocks, Class, Folding};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Generic,
    Html,
    Xml,
    Php,
    Css,
    Json,
    Yaml,
    Markdown,
    Ini,
    Diff,
    Makefile,
    Batch,
    Tex,
    Po,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quote {
    /// Not a string delimiter.
    No,
    /// A string that ends with its line at the latest.
    Line,
    /// A string that goes on over lines.
    Multi,
    /// A character literal; a lone quote is something else (a Rust lifetime, a digit separator).
    Char,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Raw {
    No,
    /// R"delimiter( ... )delimiter"
    Cpp,
    /// r#" ... "#
    Rust,
    /// @"..." with doubled quotes, and """raw""" strings.
    CSharp,
    /// [==[ ... ]==]
    Lua,
}

/// Lines that start with `#` or the like.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Directive {
    No,
    /// `#include`, going on after a backslash; `#if` and `#region` fold.
    C,
    /// Verilog's `` `define ``
    Backtick,
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub family: Family,
    pub folding: Folding,
    pub blocks: Option<Blocks>,
    pub fold_case: bool,
    pub line_comments: &'static [&'static str],
    pub block: Option<(&'static str, &'static str)>,
    pub nested_comments: bool,
    pub double: Quote,
    pub single: Quote,
    pub back: Quote,
    /// Three quotes open a string over lines.
    pub triple: bool,
    pub backslash: bool,
    /// Two quotes inside a string stand for one.
    pub doubled: bool,
    pub raw: Raw,
    pub regex: bool,
    pub directive: Directive,
    /// Other bytes that belong to an identifier.
    pub word: &'static [u8],
    /// The class of the words of each keyword set.
    pub sets: [Class; 6],
    pub operators: bool,
    /// Blocks open and close with words (Pascal, Ruby, Lua).
    pub fold_words: Option<(&'static [&'static str], &'static [&'static str])>,
}

pub const GENERIC: Rules = Rules {
    family: Family::Generic,
    folding: Folding::Pairs,
    blocks: None,
    fold_case: false,
    line_comments: &["//"],
    block: Some(("/*", "*/")),
    nested_comments: false,
    double: Quote::Line,
    single: Quote::Line,
    back: Quote::No,
    triple: false,
    backslash: true,
    doubled: false,
    raw: Raw::No,
    regex: false,
    directive: Directive::No,
    word: b"",
    sets: [Class::Keyword, Class::Keyword, Class::Text, Class::Type, Class::Type, Class::Type],
    operators: true,
    fold_words: None,
};

const C_BLOCKS: Option<Blocks> = Some(Blocks {
    start: "{",
    end: "}",
    keywords: "case catch class default do else finally for if private protected public struct try union while",
});
const BRACES: Option<Blocks> = Some(Blocks { start: "{", end: "}", keywords: "" });
const HASH: Rules = Rules { line_comments: &["#"], block: None, ..GENERIC };
const TEXT: Rules = Rules { folding: Folding::None, line_comments: &[], block: None, ..GENERIC };

/// Ids that share a lexer, and the unlisted languages near enough to one that has it.
pub fn canonical(id: &str) -> Option<&'static str> {
    const IDS: &[&str] = &[
        "assembly", "batch", "csharp", "cpp", "cmake", "coffeescript", "css", "d", "dart", "diff", "dockerfile", "fortran", "fortran77",
        "go", "groovy", "html", "ini", "java", "javascript", "json", "kotlin", "less", "lua", "makefile", "markdown", "pascal", "perl",
        "php", "po", "powershell", "properties", "python", "ruby", "rust", "scala", "scss", "shellscript", "sql", "svg", "swift", "tcl",
        "tex", "toml", "typescript", "verilog", "vhdl", "xml", "yaml",
    ];
    if id == "jsonc" {
        return Some("json");
    }
    IDS.iter().find(|&&i| i == id).copied()
}

pub fn rules(id: &str) -> Option<Rules> {
    use Class::*;
    let c = Rules { blocks: C_BLOCKS, ..GENERIC };
    Some(match id {
        "cpp" => Rules { single: Quote::Char, raw: Raw::Cpp, directive: Directive::C, ..c },
        "csharp" => Rules { single: Quote::Char, raw: Raw::CSharp, directive: Directive::C, ..c },
        "java" => Rules { single: Quote::Char, triple: true, word: b"$", ..c },
        "kotlin" | "scala" => Rules { single: Quote::Char, triple: true, back: Quote::Line, ..c },
        "swift" => Rules { single: Quote::No, triple: true, directive: Directive::C, nested_comments: true, ..c },
        "dart" | "groovy" => Rules { triple: true, word: b"$", ..c },
        "go" => Rules { single: Quote::Char, back: Quote::Multi, ..c },
        "javascript" | "typescript" => Rules { back: Quote::Multi, regex: true, word: b"$", ..c },
        "d" => Rules { single: Quote::Char, back: Quote::Multi, double: Quote::Multi, nested_comments: true, ..c },
        "rust" => Rules {
            single: Quote::Char,
            double: Quote::Multi,
            raw: Raw::Rust,
            nested_comments: true,
            sets: [Keyword, Type, Keyword, Text, Text, Text],
            blocks: None,
            ..GENERIC
        },
        "coffeescript" => Rules {
            line_comments: &["#"],
            block: Some(("###", "###")),
            triple: true,
            regex: true,
            word: b"$",
            blocks: Some(Blocks { start: "{", end: "}", keywords: "catch class do else finally for if try until when while" }),
            ..GENERIC
        },
        "verilog" => Rules { single: Quote::No, directive: Directive::Backtick, word: b"$", sets: [Keyword, Keyword, Function, Text, Text, Text],
            fold_words: Some((&["begin", "case", "casex", "casez", "module", "function", "task", "generate", "class", "package", "interface"],
                &["end", "endcase", "endmodule", "endfunction", "endtask", "endgenerate", "endclass", "endpackage", "endinterface"])), ..GENERIC },
        "python" => Rules {
            folding: Folding::Indentation,
            triple: true,
            blocks: Some(Blocks { start: ":", end: "", keywords: "" }),
            sets: [Keyword, Text, Text, Text, Text, Text],
            ..HASH
        },
        "ruby" => Rules {
            block: Some(("=begin", "=end")),
            double: Quote::Multi,
            single: Quote::Multi,
            back: Quote::Multi,
            regex: true,
            word: b"@?!",
            blocks: Some(Blocks { start: "do", end: "end", keywords: "def class if do elsif else case while for" }),
            fold_words: Some((&["def", "class", "module", "do", "begin", "case"], &["end"])),
            ..HASH
        },
        "perl" => Rules { double: Quote::Multi, single: Quote::Multi, back: Quote::Multi, regex: true, blocks: BRACES, ..HASH },
        "shellscript" => Rules { double: Quote::Multi, single: Quote::Multi, back: Quote::Multi, word: b"-", 
            fold_words: Some((&["if", "case", "do"], &["fi", "esac", "done"])), ..HASH },
        "dockerfile" => Rules { fold_case: false, word: b"-", ..HASH },
        "powershell" => Rules {
            fold_case: true,
            block: Some(("<#", "#>")),
            double: Quote::Multi,
            single: Quote::Multi,
            backslash: false,
            doubled: true,
            word: b"-",
            sets: [Keyword, Function, Variable, Function, Text, Text],
            ..HASH
        },
        "tcl" => Rules { single: Quote::No, double: Quote::Multi, sets: [Keyword, Keyword, Keyword, Keyword, Keyword, Text], word: b":", ..HASH },
        "cmake" => Rules { fold_case: false, block: Some(("#[[", "]]")), single: Quote::No, double: Quote::Multi, folding: Folding::Pairs, 
            sets: [Function, Variable, Text, Text, Text, Text], operators: false,
            fold_words: Some((&["if", "foreach", "while", "function", "macro"], &["endif", "endforeach", "endwhile", "endfunction", "endmacro"])), ..HASH },
        "lua" => Rules {
            line_comments: &["--"],
            block: None,
            raw: Raw::Lua,
            sets: [Keyword, Function, Function, Function, Text, Text],
            word: b".",
            fold_words: Some((&["function", "if", "do", "repeat"], &["end", "until"])),
            ..GENERIC
        },
        "sql" => Rules {
            fold_case: true,
            line_comments: &["--"],
            backslash: false,
            doubled: true,
            single: Quote::Multi,
            double: Quote::Multi,
            back: Quote::Line,
            sets: [Keyword, Keyword, Text, Keyword, Text, Text],
            word: b"$#",
            fold_words: Some((&["begin", "case"], &["end"])),
            ..GENERIC
        },
        "vhdl" => Rules {
            fold_case: true,
            line_comments: &["--"],
            backslash: false,
            doubled: true,
            single: Quote::Char,
            sets: [Keyword, Operator, Attribute, Function, Type, Type],
            folding: Folding::Pairs,
            ..GENERIC
        },
        "pascal" => Rules {
            fold_case: true,
            block: Some(("{", "}")),
            backslash: false,
            doubled: true,
            double: Quote::No,
            blocks: Some(Blocks { start: "begin", end: "end", keywords: "case class do else for then private protected public published repeat try while type" }),
            fold_words: Some((&["begin", "case", "try", "record", "asm"], &["end"])),
            ..GENERIC
        },
        "fortran" | "fortran77" => Rules {
            fold_case: true,
            line_comments: &["!"],
            block: None,
            backslash: false,
            doubled: true,
            sets: [Keyword, Function, Function, Text, Text, Text],
            folding: Folding::None,
            ..GENERIC
        },
        "assembly" => Rules {
            fold_case: true,
            line_comments: &[";"],
            block: None,
            backslash: false,
            word: b".@%$?",
            sets: [Keyword, Keyword, Variable, Meta, Meta, Keyword],
            folding: Folding::None,
            ..GENERIC
        },
        "html" => Rules { family: Family::Html, ..GENERIC },
        "php" => Rules { family: Family::Php, ..GENERIC },
        "xml" | "svg" => Rules { family: Family::Xml, ..GENERIC },
        "css" => Rules { family: Family::Css, line_comments: &[], blocks: BRACES, word: b"-", ..GENERIC },
        "less" | "scss" => Rules { family: Family::Css, blocks: BRACES, word: b"-", ..GENERIC },
        "json" => Rules { family: Family::Json, ..GENERIC },
        "yaml" => Rules { family: Family::Yaml, folding: Folding::Indentation, ..TEXT },
        "markdown" => Rules { family: Family::Markdown, folding: Folding::Headings, ..TEXT },
        "ini" | "properties" | "toml" => Rules { family: Family::Ini, folding: Folding::Headings, ..TEXT },
        "diff" => Rules { family: Family::Diff, folding: Folding::Headings, ..TEXT },
        "makefile" => Rules { family: Family::Makefile, ..TEXT },
        "batch" => Rules { family: Family::Batch, fold_case: true, ..TEXT },
        "tex" => Rules { family: Family::Tex, folding: Folding::Pairs, ..TEXT },
        "po" => Rules { family: Family::Po, ..TEXT },
        _ => return None,
    })
}
