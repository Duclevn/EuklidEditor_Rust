//! What an editor asks of a language beside its colours: how it folds and what opens and closes its blocks.

use crate::{Blocks, Folding};

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub folding: Folding,
    pub blocks: Option<Blocks>,
    /// Keywords are matched in any case.
    pub fold_case: bool,
}

const fn blocks(start: &'static str, end: &'static str, keywords: &'static str) -> Option<Blocks> {
    Some(Blocks { start, end, keywords })
}

pub fn rules(id: &str) -> Rules {
    let folding = match id {
        "coffeescript" => Folding::Indentation { indented: true, to_text: true },
        "python" => Folding::Indentation { indented: true, to_text: false },
        "yaml" => Folding::Indentation { indented: false, to_text: true },
        _ => crate::lexilla::folds::of(id).map_or(Folding::None, |f| Folding::Levels(f.1)),
    };
    let blocks = match id {
        "cpp" | "csharp" | "d" | "dart" | "go" | "groovy" | "java" | "javascript" | "kotlin" | "scala" | "swift" | "typescript" => blocks(
            "{",
            "}",
            "case catch class default do else finally for if private protected public struct try union while",
        ),
        "coffeescript" => blocks("{", "}", "catch class do else finally for if try until when while"),
        "css" | "less" | "perl" | "scss" => blocks("{", "}", ""),
        "pascal" => blocks(
            "begin",
            "end",
            "case class do else for then private protected public published repeat try while type",
        ),
        "python" => blocks(":", "", ""),
        "ruby" => blocks("do", "end", "def class if do elsif else case while for"),
        _ => None,
    };
    Rules { folding, blocks, fold_case: matches!(id, "assembly" | "batch" | "fortran" | "fortran77" | "pascal" | "powershell" | "sql" | "vhdl") }
}
