//! What a document holds, before it has a width: paragraphs, lists, tables, pictures. Markdown, HTML and OpenAPI
//! all become this, and [`crate::page`] lays it out.
use euklid_paint::Color;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Bold,
    /// The weight of a table's head.
    Semibold,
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

pub use crate::openapi::Api;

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

/// What a call-out says about its text; the words over it are its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Note,
    Good,
    Careful,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub tone: Tone,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cell {
    /// All its words, also those of `blocks`.
    pub rich: Rich,
    /// Lists, code, tables and whatever else is no plain text.
    pub blocks: Vec<Block>,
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
    /// `more` goes on with the list before it: a long one stands in pieces, so that it is laid out as it is read.
    List { start: Option<u64>, loose: bool, items: Vec<ListItem>, more: bool },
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

/// Whether something in the blocks is a diagram or a formula.
pub fn draws(v: &[Block]) -> bool {
    let math = |r: &Rich| r.insets.iter().any(|i| matches!(i.1, Inset::Math(_)));
    v.iter().any(|b| {
        matches!(b.kind, Kind::Diagram { .. } | Kind::Math(_)) || b.words().into_iter().any(math) || b.inside().into_iter().any(draws)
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

impl Rich {
    /// Links and pictures as their words.
    pub fn without_links(&mut self) {
        self.links.clear();
        self.marks.retain(|m| !matches!(m.1, Mark::Link(_)));
        let mut at = 0;
        while at < self.insets.len() {
            let words = match &self.insets[at].1 {
                Inset::Image { alt, .. } => alt.clone(),
                Inset::Math(t) => t.clone(),
                Inset::Check(_) => {
                    at += 1;
                    continue;
                }
            };
            let (place, _) = self.insets.remove(at);
            self.text.insert_str(place, &words);
            let n = words.len();
            self.insets[at..].iter_mut().for_each(|i| i.0 += n);
            for (g, _) in &mut self.marks {
                g.start += if g.start > place { n } else { 0 };
                g.end += if g.end >= place && g.start < g.end { n } else { 0 };
            }
        }
    }
}

impl Block {
    pub fn new(kind: Kind) -> Self {
        Self { kind, line: None, id: String::new() }
    }
    /// The blocks in this one, a list for each place that holds some.
    pub fn inside(&self) -> Vec<&[Block]> {
        match &self.kind {
            Kind::Quote(v, _) | Kind::Definition(_, v) | Kind::Details { blocks: v, .. } | Kind::Group { blocks: v, .. } => vec![v],
            Kind::List { items, .. } => items.iter().map(|i| &i.blocks[..]).collect(),
            Kind::Table(rows) => rows.iter().flatten().filter(|c| !c.blocks.is_empty()).map(|c| &c.blocks[..]).collect(),
            _ => vec![],
        }
    }
    /// The text that stands in this block itself.
    pub fn words(&self) -> Vec<&Rich> {
        match &self.kind {
            Kind::Paragraph(r, _) | Kind::Heading(_, r, _) | Kind::Definition(r, _) | Kind::Details { summary: r, .. } => vec![r],
            Kind::Table(rows) => rows.iter().flatten().filter(|c| c.blocks.is_empty()).map(|c| &c.rich).collect(),
            _ => vec![],
        }
    }
    /// Links and pictures as their words, and a diagram as its source.
    pub fn without_links(&mut self) {
        if let Kind::Diagram { language, source } = &mut self.kind {
            self.kind = Kind::Code { language: std::mem::take(language), text: std::mem::take(source) };
        }
        match &mut self.kind {
            Kind::Paragraph(r, _) | Kind::Heading(_, r, _) | Kind::Definition(r, _) | Kind::Details { summary: r, .. } => r.without_links(),
            Kind::Table(rows) => rows.iter_mut().flatten().for_each(|c| c.rich.without_links()),
            _ => {}
        }
        self.within_mut().into_iter().flatten().for_each(Block::without_links);
    }
    /// Goes to every line of the source, also of the blocks inside.
    pub fn set_lines(&mut self, to: &dyn Fn(usize) -> Option<usize>) {
        self.line = self.line.and_then(to);
        self.within_mut().into_iter().flatten().for_each(|b| b.set_lines(to));
    }
    fn within_mut(&mut self) -> Vec<&mut Vec<Block>> {
        match &mut self.kind {
            Kind::Quote(v, _) | Kind::Definition(_, v) | Kind::Details { blocks: v, .. } | Kind::Group { blocks: v, .. } => vec![v],
            Kind::List { items, .. } => items.iter_mut().map(|i| &mut i.blocks).collect(),
            Kind::Table(rows) => rows.iter_mut().flatten().map(|c| &mut c.blocks).collect(),
            _ => vec![],
        }
    }
}

