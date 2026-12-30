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
    /// A picture by itself, with its size below.
    Picture(Bytes),
    PdfPage { document: Pages, index: usize },
    /// Blocks `gap` apart, moved right by `indent`; with a colour, in a frame of that colour.
    Group { blocks: Vec<Block>, gap: f32, indent: f32, frame: Option<Color> },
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

/// A file's bytes. Two are the same when they are one.
#[derive(Clone)]
pub struct Bytes(pub std::sync::Arc<Vec<u8>>);
#[derive(Clone)]
pub struct Pages(pub std::sync::Arc<crate::pdf::Document>);
impl PartialEq for Bytes {
    fn eq(&self, o: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &o.0)
    }
}
impl PartialEq for Pages {
    fn eq(&self, o: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &o.0)
    }
}
impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Bytes({:p})", self.0)
    }
}
impl std::fmt::Debug for Pages {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Pages({:p})", self.0)
    }
}
