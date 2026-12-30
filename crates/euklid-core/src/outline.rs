//! Symbols of a file for Go to Symbol and the Outline panel.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Syntax {
    None,
    Markdown,
    CLike,
    CLikeLines,
    Script,
    Python,
    Shell,
    PowerShell,
    Css,
    Json,
    Yaml,
    Ini,
}
