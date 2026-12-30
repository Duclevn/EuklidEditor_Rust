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
    /// A part of the documentation of an API.
    Api(Api),
}

/// The parts of an API's documentation, in the places where Swagger UI has them.
#[derive(Clone, Debug, PartialEq)]
pub enum Api {
    Title { name: String, version: String, kind: String, about: Vec<Block>, facts: Vec<String> },
    Servers(Vec<String>),
    Tag { name: String, about: String },
    Operation { tag: String, method: String, path: String, about: String, gone: bool, parts: Vec<ApiPart> },
    /// It names no operation.
    Nothing,
    Models(Vec<(String, Model)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApiPart {
    Words(Vec<Block>),
    Gone,
    /// A band with a title; `choice` is the media type at its right.
    Head { title: String, required: bool, choice: String },
    Params(Vec<Param>),
    Body(Vec<Block>, Sample),
    Answers(Vec<Answer>),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Param {
    pub name: String,
    pub required: bool,
    pub gone: bool,
    pub kind: String,
    pub place: String,
    pub about: Vec<Block>,
    pub facts: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Answer {
    pub code: String,
    pub about: Vec<Block>,
    pub media: String,
    pub sample: Sample,
}

/// What a body can look like, and what it is made of.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sample {
    pub example: Option<String>,
    pub language: String,
    pub model: Option<Model>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    Object { name: String, about: String, members: Vec<(String, bool, Model)> },
    List { name: String, about: String, of: Box<Model>, facts: Vec<(String, String)> },
    /// One of several, all of several.
    Choice { name: String, word: String, of: Vec<Model> },
    Simple { name: String, about: String, kind: String, format: String, facts: Vec<(String, String)> },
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

