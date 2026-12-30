//! What a document holds, before it has a width: paragraphs, lists, tables, pictures. Markdown, HTML and OpenAPI
//! all become this, and [`crate::page`] lays it out.
use euklid_paint::Color;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Keyboard,
    Highlight,
    Small,
    Super,
    Sub,
    Color(Color),
    Background(Color),
    /// An index into [`Rich::links`].
    Link(usize),
    /// The size as a multiple of the text around it.
    Scale(f32),
    Muted,
    /// The code font without a panel behind it.
    Mono,
}

/// Something in the line of the text that is not text.
#[derive(Clone, Debug, PartialEq)]
pub enum Inset {
    Math(String),
    Image { source: String, alt: String, width: Option<f32>, height: Option<f32>, link: Option<String> },
    Check(bool),
}

/// Text with marks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub marks: Vec<(Range<usize>, Mark)>,
    pub insets: Vec<(usize, Inset)>,
    pub links: Vec<String>,
}

impl Rich {
    pub fn plain(s: &str) -> Self {
        Self { text: s.into(), ..Default::default() }
    }
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.insets.is_empty()
    }
    pub fn mark(&mut self, from: usize, m: Mark) {
        if self.text.len() > from {
            self.marks.push((from..self.text.len(), m));
        }
    }
    pub fn push(&mut self, s: &str, marks: &[Mark]) {
        let from = self.text.len();
        self.text.push_str(s);
        for m in marks {
            self.mark(from, m.clone());
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cell {
    pub rich: Rich,
    pub align: Align,
    pub head: bool,
    pub columns: usize,
    pub rows: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Paragraph(Rich, Align),
    Heading(u8, Rich, Align),
    Code { language: String, text: String },
    Quote(Vec<Block>, Option<Alert>),
    List { start: Option<u64>, loose: bool, items: Vec<ListItem> },
    Table(Vec<Vec<Cell>>),
    Rule,
    /// Mermaid, PlantUML.
    Diagram { language: String, source: String },
    Math(String),
    Details { open: bool, summary: Rich, blocks: Vec<Block> },
    /// A name and what it means.
    Definition(Rich, Vec<Block>),
    Problem(String),
    /// Blocks `gap` apart, moved right by `indent`; with a colour, in a frame of that colour.
    Group { blocks: Vec<Block>, gap: f32, indent: f32, frame: Option<Color> },
}

/// Whether something in the blocks is a diagram or a formula.
pub fn draws(v: &[Block]) -> bool {
    let math = |r: &Rich| r.insets.iter().any(|i| matches!(i.1, Inset::Math(_)));
    v.iter().any(|b| match &b.kind {
        Kind::Diagram { .. } | Kind::Math(_) => true,
        Kind::Paragraph(r, _) | Kind::Heading(_, r, _) => math(r),
        Kind::Table(rows) => rows.iter().flatten().any(|c| math(&c.rich)),
        Kind::Quote(v, _) | Kind::Group { blocks: v, .. } => draws(v),
        Kind::List { items, .. } => items.iter().any(|i| draws(&i.blocks)),
        Kind::Details { summary, blocks, .. } => math(summary) || draws(blocks),
        Kind::Definition(r, v) => math(r) || draws(v),
        _ => false,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    /// The line of the source it comes from, counted from 0.
    pub line: Option<usize>,
    /// Where a `#link` can go.
    pub id: String,
}

impl Block {
    pub fn new(kind: Kind) -> Self {
        Self { kind, line: None, id: String::new() }
    }
}

