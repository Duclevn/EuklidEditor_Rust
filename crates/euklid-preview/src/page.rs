//! A document laid out as one long page, and painted.
use crate::draw::{self, DiagramColors, Drawing, Formula, Picture};
use crate::flow::*;
use crate::viewer::{line_around, word_around};
use euklid_paint::parley::{self, layout::Cursor, Affinity};
use euklid_paint::tiny_skia::{PathBuilder, Stroke};
use euklid_paint::{with_text, Align as TextAlign, Canvas, Color, FontKind, Inline, Rect, Span, SpanStyle};
use euklid_syntax::Class;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod api;
pub mod export;

type Layout = parley::Layout<Color>;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Color,
    pub foreground: Color,
    pub muted: Color,
    pub link: Color,
    pub accent: Color,
    pub code_background: Color,
    pub border: Color,
    pub rule: Color,
    pub quote: Color,
    pub subtle: Color,
    pub paper: Color,
    pub paper_border: Color,
    /// The sheet that the documentation of an API lies on in a dark theme.
    pub api_paper: Color,
    pub api_border: Color,
    pub selection: Color,
    pub error: Color,
    pub alert_note: Color,
    pub alert_good: Color,
    pub alert_careful: Color,
    pub alert_danger: Color,
    pub syntax: [Color; Class::COUNT],
    pub diagram: DiagramColors,
}

enum Shape {
    /// `own` is the text when it is not a part of the block's.
    Text { layout: Rc<Layout>, range: Range<usize>, own: Option<Rc<str>> },
    Fill { radius: f32, color: Color },
    Edge { radius: f32, width: f32, color: Color },
    Picture(Picture),
    Diagram(Drawing),
    Check(bool),
    /// A task as Qt draws it: a square, crossed when it is done.
    Box(bool),
    Triangle { open: bool, color: Color },
    /// The arrows of an API's documentation: a wide one, and a small one before `{`.
    Chevron { to: Way, color: Color },
    Tick { to: Way, color: Color },
    /// An open padlock.
    Lock(Color),
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Up,
    Down,
    Right,
}

struct Item {
    /// In the block.
    rect: Rect,
    shape: Shape,
    /// The pane it scrolls sideways in.
    pane: Option<usize>,
}

/// A part wider than the page.
struct Pane {
    rect: Rect,
    content: f32,
    offset: f32,
    /// The height of what is in it, and how far down it is scrolled.
    tall: f32,
    down: f32,
}
impl Pane {
    fn wide(rect: Rect, content: f32) -> Self {
        Pane { rect, content, offset: 0.0, tall: rect.h, down: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Link(String),
    /// Opens or closes a `<details>`, by its place among them.
    Fold(u64),
    Copy(String),
    /// Chooses one of several, by the name of the choice.
    Pick(u64, usize),
}

#[derive(Default)]
struct Laid {
    height: f32,
    items: Vec<Item>,
    panes: Vec<Pane>,
    text: String,
    /// Where presses do something: a box, or a range of `text`.
    hot: Vec<(Rect, Action)>,
    /// Which parts of an API's documentation are open as they are drawn.
    open: Vec<(u64, bool)>,
    links: Vec<(Range<usize>, String)>,
    anchors: Vec<(f32, String)>,
    lines: Vec<(f32, usize)>,
    /// It shows something that is still being drawn.
    waiting: bool,
}

impl Laid {
    /// A point of the block as a point of what an item stands in; none where the pane does not show it.
    fn in_pane(&self, it: &Item, x: f32, y: f32) -> Option<(f32, f32)> {
        let Some(p) = it.pane.map(|p| &self.panes[p]) else { return Some((x, y)) };
        p.rect.contains(x, y).then_some((x + p.offset, y + p.down))
    }
    /// Where an item is seen: its place, moved by its pane.
    fn moved(&self, it: &Item) -> (f32, f32) {
        it.pane.map_or((0.0, 0.0), |p| (self.panes[p].offset, self.panes[p].down))
    }
}

struct Slot {
    block: Block,
    /// Tells `<details>` of the same name apart.
    seed: u64,
    laid: Option<Laid>,
    /// The guess, and the letters in a line that it was made for.
    guessed: Option<(f32, f32)>,
    y: f32,
    /// Known, or a guess from the length of the text.
    height: f32,
    top: f32,
}

enum Work {
    Waiting,
    Done(Drawing),
    Failed(String),
}

type Key = (String, String);
struct Job {
    key: Key,
    colors: DiagramColors,
}

/// What a page needs while it is laid out.
struct Shop {
    theme: Theme,
    /// Pixels per CSS pixel.
    k: f32,
    /// For paper: nothing scrolls sideways, and there is nothing to press.
    print: bool,
    look: Look,
    folder: Option<PathBuf>,
    formulas: HashMap<(String, bool, u32, Color), Result<Formula, String>>,
    images: HashMap<String, Option<Drawn>>,
    diagrams: HashMap<Key, Work>,
    jobs: Option<mpsc::Sender<Job>>,
    folds: HashMap<u64, bool>,
    /// Every other `<details>` is open or closed, whatever the document says.
    every: Option<bool>,
    /// What was chosen where there are several.
    picks: HashMap<u64, usize>,
    /// Beside each example of an API's documentation, what it is made of is shown and not the example.
    schemas: bool,
    /// So deep the parts of schemas are open where everything is.
    deep: usize,
}
#[derive(Clone)]
enum Drawn {
    Pixels(Picture),
    Vector(Drawing),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub struct Place {
    block: usize,
    at: usize,
}

/// The original draws a Markdown document without diagrams and formulas with Qt's own text view, every other document
/// with a browser. The two do not look the same, and neither do these.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Look {
    Plain,
    /// Markdown with a bar over it that holds the button of the contents.
    Reader,
    #[default]
    Page,
}

pub struct Page {
    slots: Vec<Slot>,
    shop: Shop,
    done: mpsc::Receiver<(Key, Result<Drawing, String>)>,
    send_done: mpsc::Sender<(Key, Result<Drawing, String>)>,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    width: f32,
    height: f32,
    scroll: f64,
    /// Blocks before this one are laid out.
    next: usize,
    /// The bar for scrolling has room beside the text, and whether that is so for good at this size.
    bar: bool,
    settled: bool,
    selection: Option<(Place, Place)>,
    selecting: Option<Place>,
    found: Vec<(usize, Range<usize>)>,
    found_at: usize,
    /// What is looked for as soon as the page has a width.
    awaited: Option<euklid_core::find::Finder>,
    /// What is looked for now.
    finder: Option<euklid_core::find::Finder>,
    /// The block from which Find looks: more letters are looked for from the same place, not from the last match.
    look_from: Option<usize>,
    /// Which parts were open before something was looked for.
    before_find: Option<(HashMap<u64, bool>, Option<bool>)>,
}

const BASE: f32 = 16.0;
/// Text is set no wider than this (45 rem), as in the original.
const MEASURE: f32 = 720.0;

struct Flow<'a> {
    shop: &'a mut Shop,
    out: Laid,
    y: f32,
    x: f32,
    width: f32,
    /// The room a table or a code block may take beyond the measure.
    room: (f32, f32),
    color: Color,
    pane: Option<usize>,
    /// Counts `<details>` in the block, to know them again.
    folds: u64,
    /// How many lists it is in.
    items: u32,
    /// How many tables.
    nest: u32,
    seed: u64,
    /// The letters of its texts, and their size in CSS pixels.
    face: FontKind,
    body: f32,
    /// Lists of choices that lie over the rest.
    menus: Vec<api::Menu>,
    /// The documentation is of OpenAPI 3 and later.
    newer: bool,
    /// What stands in the body of a request now, not in a cell of a table.
    in_body: bool,
    weight: u16,
    /// How the description that is set now is written.
    tone: api::Tone,
}

fn hash(s: &str, seed: u64) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325 ^ seed, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

impl Shop {
    fn px(&self, v: f32) -> f32 {
        v * self.k
    }
    fn formula(&mut self, source: &str, display: bool, size: f32, color: Color) -> Result<Formula, String> {
        let key = (source.to_owned(), display, size.to_bits(), color);
        self.formulas.entry(key).or_insert_with(|| draw::formula(source, display, size, color)).clone()
    }
    /// A local picture. Nothing is fetched from the network.
    fn image(&mut self, source: &str) -> Option<Drawn> {
        if let Some(i) = self.images.get(source) {
            return i.clone();
        }
        let bytes = if source.starts_with("data:") {
            embedded(source)
        } else {
            euklid_core::preview_links::local_image(self.folder.as_ref()?, source)
        };
        let drawn = bytes.and_then(|b| decode(&b));
        self.images.insert(source.to_owned(), drawn.clone());
        drawn
    }
    fn is_open(&self, id: u64, unless_told: bool) -> bool {
        self.folds.get(&id).copied().or(self.every).unwrap_or(unless_told)
    }
    /// The same for what only opens when it is asked for by itself.
    fn told(&self, id: u64) -> bool {
        self.folds.get(&id) == Some(&true)
    }
    /// The same for a part of a schema, which may go on without an end.
    fn opens(&self, id: u64, first: bool, depth: usize, round: bool) -> bool {
        self.folds.get(&id).copied().unwrap_or(match self.every {
            Some(true) => first || !round && depth <= self.deep,
            Some(false) => false,
            None => first,
        })
    }
    fn picked(&self, id: u64) -> usize {
        self.picks.get(&id).copied().unwrap_or(0)
    }
    /// The same, with the one that is chosen until somebody picks another.
    fn picked_or(&mut self, id: u64, first: usize) -> usize {
        *self.picks.entry(id).or_insert(first)
    }
    fn diagram(&mut self, language: &str, source: &str) -> &Work {
        let key = (language.to_owned(), source.to_owned());
        if !self.diagrams.contains_key(&key) {
            if let Some(j) = &self.jobs {
                let _ = j.send(Job { key: key.clone(), colors: self.theme.diagram.clone() });
            }
            self.diagrams.insert(key.clone(), Work::Waiting);
        }
        &self.diagrams[&key]
    }
}

/// What stands in an address that brings its bytes along.
pub(crate) fn embedded(source: &str) -> Option<Vec<u8>> {
    let (head, body) = source.strip_prefix("data:")?.split_once(',')?;
    if head.ends_with(";base64") {
        // Some have line breaks or signs of a percent encoding in them.
        let body: String = percent(body).split_ascii_whitespace().collect();
        euklid_core::text_tools::base64_decode_bytes(&body).ok()
    } else {
        Some(percent(body).into_bytes())
    }
}

pub(crate) fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let v = (b[i] == b'%').then(|| b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(v.unwrap_or(b[i]));
        i += if v.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode(b: &[u8]) -> Option<Drawn> {
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]);
    if head.contains("<svg") {
        return Drawing::of_file(std::str::from_utf8(b).ok()?).ok().map(Drawn::Vector);
    }
    crate::image::decode(b).ok().map(Drawn::Pixels)
}

impl Flow<'_> {
    fn px(&self, v: f32) -> f32 {
        v * self.shop.k
    }
    fn item(&mut self, rect: Rect, shape: Shape) {
        let pane = self.pane;
        self.out.items.push(Item { rect, shape, pane });
    }
    fn plain(&self) -> bool {
        self.shop.look == Look::Plain && !self.shop.print
    }
    /// The font's own line as Qt measures it: over the baseline, and the whole height as it counts for
    /// the distance of lines. At 100 % both halves are whole pixels.
    fn own_line(&self, base: &SpanStyle) -> (f32, f32) {
        let k = self.shop.k;
        let (up, down) = with_text(|t| t.line_metrics(base.font, base.size));
        if k == 1.0 { (up.round(), up.round() + down.round()) } else { (up, ((up + down) / k).ceil() * k) }
    }
    /// The distance of lines, as a part of the text's size, for a CSS line height. In the plain look Qt
    /// makes whole percents of the font's own line of it, by the font of the document or of its code.
    fn leading(&self, base: &SpanStyle, css: f32) -> f32 {
        if !self.plain() || css <= 0.0 {
            return css;
        }
        let own = self.own_line(base).1;
        if css == 1.0 {
            return own / base.size;
        }
        let of = if base.font == FontKind::Code { *base } else { self.base(BASE) };
        let (up, down) = with_text(|t| t.line_metrics(of.font, of.size));
        let spacing = if self.shop.k == 1.0 { up.round() + down.round() } else { up + down };
        own * (css * 100.0 * of.size / spacing).round() / 100.0 / base.size
    }
    fn base(&self, size: f32) -> SpanStyle {
        SpanStyle::new(self.face, self.px(size * self.body / BASE), self.color).weight(self.weight)
    }

    /// The room that a browser leaves on each side of code and keys.
    fn code_room(&self, m: &Mark, base: &SpanStyle) -> f32 {
        match m {
            Mark::Code if base.font == FontKind::Sans => self.px(5.0),
            // 0.4 em of letters of 85 %.
            Mark::Code => base.size * 0.85 * 0.4,
            Mark::Keyboard => self.px(5.0),
            _ => 0.0,
        }
    }

    /// The layout of a text with marks, at most `width` wide.
    fn shape(&mut self, r: &Rich, base: SpanStyle, width: Option<f32>, align: Align, line_height: f32) -> Layout {
        let line_height = self.leading(&base, line_height);
        let plain = self.plain();
        let mut spans: Vec<Span> = vec![];
        // Marks overlap; each stretch between their edges has one style.
        let mut edges: Vec<usize> = r.marks.iter().flat_map(|(g, _)| [g.start, g.end]).collect();
        // A browser gives code room on both sides, which moves the words around it.
        let mut room: Vec<(Range<usize>, f32)> = vec![];
        for (g, m) in r.marks.iter().filter(|(g, _)| !plain && !g.is_empty()) {
            let pad = self.code_room(m, &base);
            if pad > 0.0 {
                let last = r.text[g.clone()].char_indices().next_back().map_or(g.start, |c| g.start + c.0);
                room.push((last..g.end, pad));
                if let Some(c) = r.text[..g.start].chars().next_back() {
                    room.push((g.start - c.len_utf8()..g.start, pad));
                }
            }
        }
        edges.extend(room.iter().flat_map(|(g, _)| [g.start, g.end]));
        edges.sort_unstable();
        edges.dedup();
        let theme = &self.shop.theme;
        let mut marks = Open::new(r.marks.iter().map(|m| &m.0));
        let mut rooms = Open::new(room.iter().map(|m| &m.0));
        for w in edges.windows(2) {
            let mut s = base;
            s.after = rooms.at(w[0]).map(|n| room[n].1).sum();
            for m in marks.at(w[0]).map(|n| &r.marks[n].1) {
                match m {
                    Mark::Bold => s.weight = 700,
                    Mark::Semibold => s.weight = s.weight.max(600),
                    Mark::Italic => s.italic = true,
                    Mark::Underline => s.underline = true,
                    Mark::Strike => s.strike = true,
                    Mark::Code if base.font == FontKind::Sans => {
                        s.font = FontKind::Fixed;
                        s.weight = 600;
                        s.size = 14.0 * self.shop.k;
                        s.color = Color::rgb(0x90, 0x12, 0xfe);
                    }
                    Mark::Code => {
                        s.font = FontKind::Code;
                        s.size *= 0.85;
                        if plain {
                            s.size = (s.size / self.shop.k).round() * self.shop.k;
                        }
                    }
                    Mark::Keyboard => {
                        s.font = FontKind::Code;
                        s.size *= 0.75;
                    }
                    Mark::Mono => s.font = FontKind::Fixed,
                    Mark::Highlight | Mark::Background(_) => {}
                    Mark::Small => s.size *= 0.85,
                    Mark::Super => {
                        s.raise = base.size * 0.35;
                        s.size *= 0.75;
                    }
                    Mark::Sub => {
                        s.raise = -base.size * 0.2;
                        s.size *= 0.75;
                    }
                    Mark::Color(c) => s.color = *c,
                    Mark::Link(_) => {
                        s.color = theme.link;
                        s.underline |= self.shop.look == Look::Plain;
                    }
                    Mark::Scale(v) => s.size *= v,
                    Mark::Muted => s.color = theme.muted,
                }
            }
            if s != base {
                spans.push(Span { range: w[0]..w[1], style: s });
            }
        }
        let mut boxes = vec![];
        for (n, (at, i)) in r.insets.iter().enumerate() {
            let (w, h, b) = self.inset_size(i, base, width);
            boxes.push(Inline { id: n as u64, index: *at, width: w, height: h, baseline: b });
        }
        let align = match align {
            Align::Start => TextAlign::Start,
            Align::Center => TextAlign::Center,
            Align::End => TextAlign::End,
        };
        with_text(|t| t.paragraph(&r.text, base, &spans, &boxes, width, align, line_height))
    }

    fn picture_size(&self, d: &Drawn, w: Option<f32>, h: Option<f32>, room: Option<f32>) -> (f32, f32) {
        let k = self.shop.k;
        let (nw, nh) = match d {
            Drawn::Pixels(p) => (p.width as f32 * k, p.height as f32 * k),
            Drawn::Vector(d) => (d.width * k, d.height * k),
        };
        let (mut w, mut h) = match (w.map(|v| v * k), h.map(|v| v * k)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, nh * w / nw.max(1.0)),
            (None, Some(h)) => (nw * h / nh.max(1.0), h),
            _ => (nw, nh),
        };
        if let Some(room) = room.filter(|r| w > *r) {
            h *= room / w;
            w = room;
        }
        (w.max(1.0), h.max(1.0))
    }
    /// Width, height and the distance from the top to the baseline.
    fn inset_size(&mut self, i: &Inset, base: SpanStyle, width: Option<f32>) -> (f32, f32, f32) {
        match i {
            Inset::Math(s) => match self.shop.formula(s, false, base.size, base.color) {
                Ok(f) => (f.picture.width as f32, f.picture.height as f32, f.baseline),
                Err(_) => {
                    let l = with_text(|t| t.line(&format!("${s}$"), &[], SpanStyle { font: FontKind::Code, size: base.size * 0.85, ..base }));
                    (l.width(), l.height(), l.height() * 0.8)
                }
            },
            Inset::Image { source, alt, width: w, height: h, .. } => match self.shop.image(source) {
                Some(d) => {
                    let (w, h) = self.picture_size(&d, *w, *h, width);
                    (w, h, h)
                }
                None => {
                    let l = with_text(|t| t.line(&missing(source, alt), &[], SpanStyle { size: base.size * 0.85, ..base }));
                    (l.width() + self.px(12.0), l.height() + self.px(6.0), l.height())
                }
            },
            Inset::Check(_) => (self.px(16.0), self.px(14.0), self.px(12.0)),
        }
    }

    /// Puts a text on the page and returns its height.
    fn text(&mut self, r: &Rich, base: SpanStyle, x: f32, width: Option<f32>, align: Align, line_height: f32) -> (f32, f32) {
        let l = Rc::new(self.shape(r, base, width, align, line_height));
        let (w, h) = (l.width(), l.height());
        let start = self.out.text.len();
        // Qt puts what a line has over its font's own height under the letters.
        let lift = match l.get(0) {
            Some(line) if self.plain() && r.insets.is_empty() => line.metrics().baseline - self.own_line(&base).0,
            _ => 0.0,
        };
        let y = self.y - lift;
        // Behind the letters: code, keys, marked text.
        let mut places = Boxes::new(&l);
        for (g, m) in &r.marks {
            let theme = &self.shop.theme;
            let color = match m {
                Mark::Code => theme.code_background,
                Mark::Keyboard => theme.code_background,
                Mark::Highlight => Color::rgb(255, 224, 120),
                Mark::Background(c) => *c,
                _ => continue,
            };
            let key = *m == Mark::Keyboard;
            let (pad, k) = (if self.plain() { 0.0 } else { self.code_room(m, &base) }, self.shop.k);
            let inset = self.px(if base.font == FontKind::Sans { 2.0 } else { 1.0 });
            if self.plain() && *m == Mark::Code {
                for b in places.of(g.clone()) {
                    let h = self.px(22.0).min(b.h);
                    self.item(Rect::new(x + b.x, y + b.y + b.h - h, b.w, h), Shape::Fill { radius: 0.0, color });
                }
                continue;
            }
            for b in places.of(g.clone()) {
                // The room behind the last letter is a part of the text.
                let rect = Rect::new(x + b.x - pad, y + b.y + inset, b.w + pad, b.h - 2.0 * inset);
                self.item(rect, Shape::Fill { radius: 4.0 * k, color });
                if key {
                    let c = self.shop.theme.border;
                    self.item(rect, Shape::Edge { radius: 4.0 * k, width: k, color: c });
                }
            }
        }
        self.item(Rect::new(x, y, w, h), Shape::Text { layout: l.clone(), range: start..start + r.text.len(), own: None });
        for line in l.lines() {
            for i in line.items() {
                let parley::PositionedLayoutItem::InlineBox(b) = i else { continue };
                let rect = Rect::new((x + b.x).round(), (y + b.y).round(), b.width, b.height);
                self.inset(&r.insets[b.id as usize].1.clone(), rect, base);
            }
        }
        for (g, m) in &r.marks {
            if let Mark::Link(i) = m {
                self.out.links.push((start + g.start..start + g.end, r.links[*i].clone()));
            }
        }
        self.out.text.push_str(&r.text);
        self.out.text.push('\n');
        (w, h)
    }
    fn inset(&mut self, i: &Inset, rect: Rect, base: SpanStyle) {
        match i {
            Inset::Math(s) => match self.shop.formula(s, false, base.size, base.color) {
                Ok(f) => self.item(rect, Shape::Picture(f.picture)),
                Err(_) => {
                    let color = self.shop.theme.error;
                    let own = format!("${s}$");
                    let l = with_text(|t| t.line(&own, &[], SpanStyle { font: FontKind::Code, size: base.size * 0.85, color, ..base }));
                    self.item(rect, label(l, &own));
                }
            },
            Inset::Image { source, alt, link, .. } => {
                match self.shop.image(source) {
                    Some(Drawn::Pixels(p)) => self.item(rect, Shape::Picture(p)),
                    Some(Drawn::Vector(d)) => self.item(rect, Shape::Diagram(d)),
                    None => {
                        let (border, muted) = (self.shop.theme.border, self.shop.theme.muted);
                        let k = self.shop.k;
                        self.item(rect, Shape::Edge { radius: 4.0 * k, width: k, color: border });
                        let own = missing(source, alt);
                        let l = with_text(|t| t.line(&own, &[], SpanStyle { size: base.size * 0.85, color: muted, ..base }));
                        self.item(Rect::new(rect.x + 6.0 * k, rect.y + 3.0 * k, rect.w, rect.h), label(l, &own));
                    }
                }
                if let Some(l) = link {
                    self.out.hot.push((rect, Action::Link(l.clone())));
                }
            }
            Inset::Check(on) => self.item(rect, Shape::Check(*on)),
        }
    }

    fn blocks(&mut self, v: &[Block], gap: f32) {
        for (i, b) in v.iter().enumerate() {
            if i > 0 {
                let g = match (&v[i - 1].kind, &b.kind) {
                    (_, Kind::Heading(..)) => gap.max(self.px(24.0)),
                    (before, Kind::List { .. }) if self.plain() && (self.items > 0 || matches!(before, Kind::List { .. })) => self.px(4.0),
                    _ => gap,
                };
                self.y += g;
            }
            self.block(b);
        }
    }

    fn block(&mut self, b: &Block) {
        if let Some(l) = b.line {
            self.out.lines.push((self.y, l));
        }
        if !b.id.is_empty() {
            self.out.anchors.push((self.y, b.id.clone()));
        }
        let (x, width) = (self.x, self.width);
        let k = self.shop.k;
        let theme = self.shop.theme.clone();
        match &b.kind {
            Kind::Paragraph(r, a) => {
                let (_, h) = self.text(r, self.base(BASE), x, Some(width), *a, 1.5);
                self.y += h;
            }
            Kind::Heading(n, r, a) => {
                let size = [26.0, 21.0, 18.0, 16.0, 14.0, 14.0][*n as usize - 1];
                let mut base = self.base(size).weight(600);
                if *n == 6 {
                    base.color = theme.muted;
                }
                let (_, h) = self.text(r, base, x, Some(width), *a, 1.25);
                self.y += h;
            }
            Kind::Rule if self.plain() => {
                self.item(Rect::new(x, self.y + self.px(12.0), width, k), Shape::Fill { radius: 0.0, color: theme.foreground });
                self.y += self.px(25.0);
            }
            Kind::Quote(v, None) if self.plain() => {
                let old = (self.x, self.width);
                let (top, at) = (self.y, self.out.items.len());
                self.x += self.px(44.0);
                self.width -= self.px(84.0);
                self.blocks(v, 16.0 * k);
                (self.x, self.width) = old;
                let base = self.base(BASE);
                // The room under the last line belongs to the page.
                let under = self.leading(&base, 1.5) * base.size - self.own_line(&base).1;
                let r = Rect::new(x + self.px(44.0), top, width - self.px(84.0), self.y - top - under);
                self.out.items.insert(at, Item { rect: r, shape: Shape::Fill { radius: 0.0, color: theme.subtle }, pane: None });
            }
            Kind::Rule => {
                self.item(Rect::new(x, self.y + self.px(8.0), width, self.px(3.0)), Shape::Fill { radius: 0.0, color: theme.rule });
                self.y += self.px(19.0);
            }
            Kind::Quote(v, None) => {
                let top = self.y;
                let old = (self.x, self.width, self.color);
                self.x += self.px(20.0);
                self.width -= self.px(20.0);
                self.color = theme.quote;
                self.blocks(v, 16.0 * k);
                (self.x, self.width, self.color) = old;
                self.item(Rect::new(x, top, self.px(4.0), self.y - top), Shape::Fill { radius: 0.0, color: theme.border });
            }
            Kind::Quote(v, Some(alert)) => {
                let color = match alert.tone {
                    Tone::Note => theme.alert_note,
                    Tone::Good => theme.alert_good,
                    Tone::Careful => theme.alert_careful,
                    Tone::Danger => theme.alert_danger,
                };
                let (top, at) = (self.y, self.out.items.len());
                let old = (self.x, self.width);
                self.x += self.px(20.8);
                self.width -= self.px(36.8);
                self.y += self.px(12.0);
                let mut base = self.base(BASE).weight(700);
                base.color = self.color;
                let (_, h) = self.text(&Rich::plain(&alert.title), base, self.x, Some(self.width), Align::Start, 1.5);
                self.y += h + if v.is_empty() { 0.0 } else { self.px(4.0) };
                self.blocks(v, 16.0 * k);
                self.y += self.px(12.0);
                (self.x, self.width) = old;
                let r = Rect::new(x, top, width, self.y - top);
                let radius = self.px(6.0);
                let pane = self.pane;
                // A strip at the left, rounded with the panel: the panel in the colour, and over it the tint further right.
                self.out.items.insert(at, Item { rect: Rect::new(x + self.px(4.8), top, width - self.px(4.8), r.h), shape: Shape::Fill { radius, color: theme.background.mix(color, 0.08) }, pane });
                self.out.items.insert(at, Item { rect: Rect::new(x, top, 3.0 * radius, r.h), shape: Shape::Fill { radius, color }, pane });
            }
            Kind::List { start, loose, items, .. } => {
                let old = (self.x, self.width);
                let plain = self.plain();
                let indent = self.px(if plain { 22.0 } else { 32.0 });
                self.x += indent;
                self.width -= indent;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        self.y += if *loose && !plain { self.px(16.0) } else { self.px(4.0) };
                    }
                    let base = self.base(BASE);
                    let line = if plain { self.own_line(&base).1 } else { self.px(BASE * 1.5) };
                    let space = if k == 1.0 { 4.0 } else { self.px(4.4) };
                    match (item.task, start) {
                        (Some(on), _) if plain => {
                            let d = self.px(13.0);
                            self.item(Rect::new(self.x - space - d, self.y + (line - d) / 2.0 + self.px(0.5), d, d), Shape::Box(on));
                        }
                        (Some(on), _) => self.item(Rect::new(self.x - self.px(22.0), self.y + (line - self.px(14.0)) / 2.0, self.px(14.0), self.px(14.0)), Shape::Check(on)),
                        (_, Some(s)) => {
                            let own = format!("{}.", s + i as u64);
                            let l = with_text(|t| t.paragraph(&own, base, &[], &[], None, TextAlign::Start, line / base.size));
                            let w = l.width();
                            self.item(Rect::new(self.x - w - if plain { space } else { self.px(6.0) }, self.y, w, l.height()), label(l, &own));
                        }
                        _ => {
                            let d = self.px(if plain { 7.0 } else { 5.0 });
                            let c = self.color;
                            self.item(Rect::new(self.x - if plain { space + d } else { self.px(16.0) }, self.y + (line - d) / 2.0, d, d), Shape::Fill { radius: d / 2.0, color: c });
                        }
                    }
                    if item.blocks.is_empty() {
                        self.y += self.leading(&base, 1.5) * base.size;
                    }
                    let gap = if *loose || plain { 16.0 * k } else { 4.0 * k };
                    self.items += 1;
                    self.blocks(&item.blocks, gap);
                    self.items -= 1;
                }
                (self.x, self.width) = old;
            }
            Kind::Code { language, text } => self.code(language, text),
            Kind::Table(rows) if self.plain() => {
                // Qt keeps a pixel free around the table's own border, and a little more under it.
                let old = (self.x, self.width, self.room);
                self.x += k;
                self.width -= 2.0 * k;
                self.room = (old.2 .0 + k, old.2 .1 - 2.0 * k);
                self.y += k;
                self.table(rows);
                self.y += 3.0 * k;
                (self.x, self.width, self.room) = old;
            }
            Kind::Table(rows) => self.table(rows),
            Kind::Math(s) => match self.shop.formula(s.trim(), true, self.px(BASE), self.color) {
                Ok(f) => {
                    // KaTeX keeps a line's height free around a formula, on top of the paragraph's own.
                    self.y += self.px(BASE);
                    let (w, h) = (f.picture.width as f32, f.picture.height as f32);
                    let fit = if self.shop.print { (width / w).min(1.0) } else { 1.0 };
                    let (w, h) = (w * fit, h * fit);
                    let wide = w > width;
                    let around = self.pane;
                    if wide && around.is_none() {
                        self.pane = Some(self.out.panes.len());
                        self.out.panes.push(Pane::wide(Rect::new(x, self.y, width, h), w));
                    }
                    let left = if wide { x } else { x + (width - w) / 2.0 };
                    self.item(Rect::new(left.round(), self.y.round(), w, h), Shape::Picture(f.picture));
                    self.pane = around;
                    self.y += h + self.px(BASE);
                }
                Err(e) => self.problem(&format!("The formula could not be read: {e}"), s),
            },
            Kind::Diagram { language, source } => {
                let (rx, rw) = self.room;
                match self.shop.diagram(language, source) {
                    Work::Done(d) => {
                        let d = d.clone();
                        let (w, h) = (d.width * k, d.height * k);
                        let fit = (rw / w).min(1.0);
                        let (w, h) = (w * fit, h * fit);
                        self.item(Rect::new((rx + (rw - w) / 2.0).round(), self.y.round(), w, h), Shape::Diagram(d));
                        // A picture stands on the line, over the room for the tails of letters.
                        self.y += h + self.px(6.0);
                    }
                    Work::Failed(e) => {
                        let e = e.clone();
                        self.problem(&e, source);
                    }
                    Work::Waiting => {
                        self.out.waiting = true;
                        let r = Rect::new(x, self.y, width, self.px(120.0));
                        self.item(r, Shape::Edge { radius: 6.0 * k, width: k, color: theme.border });
                        let mut base = self.base(13.0);
                        base.color = theme.muted;
                        self.y += self.px(50.0);
                        self.text(&Rich::plain("Drawing the diagram…"), base, x, Some(width), Align::Center, 0.0);
                        self.y = r.bottom();
                    }
                }
            }
            Kind::Details { open, summary, blocks } => {
                self.folds += 1;
                let id = hash(&summary.text, self.seed ^ self.folds);
                let open = self.shop.print || self.shop.is_open(id, *open);
                let d = self.px(8.0);
                let h = self.px(BASE * 1.5);
                let c = self.color;
                self.item(Rect::new(x, self.y + (h - d) / 2.0, d, d), Shape::Triangle { open, color: c });
                let top = self.y;
                let (w, h) = self.text(summary, self.base(BASE), x + 2.0 * d, Some(width - 2.0 * d), Align::Start, 1.5);
                self.out.hot.push((Rect::new(x, top, w + 2.0 * d, h), Action::Fold(id)));
                self.y += h;
                if open {
                    self.y += self.px(8.0);
                    let tight = matches!(blocks.first(), Some(Block { kind: Kind::Group { .. }, .. }));
                    if tight {
                        self.y -= self.px(6.0);
                    }
                    self.blocks(blocks, if tight { 2.0 } else { 16.0 } * k);
                } else {
                    // Those inside keep their numbers.
                    self.folds += folds_in(blocks);
                }
            }
            Kind::Group { blocks, gap, indent, frame } => {
                let old = (self.x, self.width);
                let (top, at) = (self.y, self.out.items.len());
                let pad = if frame.is_some() { self.px(10.0) } else { 0.0 };
                self.x += self.px(*indent) + pad;
                self.width -= self.px(*indent) + 2.0 * pad;
                self.y += pad * 0.7;
                self.blocks(blocks, *gap * k);
                self.y += pad * 0.7;
                (self.x, self.width) = old;
                if let Some(c) = frame {
                    let r = Rect::new(x + self.px(*indent), top, width - self.px(*indent), self.y - top);
                    let radius = self.px(6.0);
                    self.out.items.insert(at, Item { rect: r, shape: Shape::Edge { radius, width: self.shop.k.max(1.0), color: *c }, pane: None });
                    self.out.items.insert(at, Item { rect: r, shape: Shape::Fill { radius, color: theme.background.mix(*c, 0.07) }, pane: None });
                }
            }
            Kind::Definition(name, v) => {
                if !name.is_blank() {
                    let (_, h) = self.text(name, self.base(BASE).weight(600), x, Some(width), Align::Start, 1.5);
                    self.y += h;
                }
                let d = self.px(24.0);
                self.x += d;
                self.width -= d;
                self.blocks(v, 8.0 * k);
                self.x -= d;
                self.width += d;
            }
            Kind::Problem(t) => self.problem(t, ""),
            Kind::Api(a) => self.api(a),
        }
    }

    fn problem(&mut self, text: &str, source: &str) {
        let k = self.shop.k;
        let (x, top) = (self.x, self.y);
        self.y += self.px(10.0);
        let mut base = self.base(13.0);
        base.color = self.shop.theme.error;
        let (_, h) = self.text(&Rich::plain(text), base, x + self.px(12.0), Some(self.width - self.px(24.0)), Align::Start, 1.4);
        self.y += h + self.px(6.0);
        if !source.is_empty() {
            let base = SpanStyle { font: FontKind::Code, ..self.base(13.0) };
            let (_, h) = self.text(&Rich::plain(source.trim_end()), base, x + self.px(12.0), Some(self.width - self.px(24.0)), Align::Start, 1.45);
            self.y += h + self.px(6.0);
        }
        self.y += self.px(4.0);
        let r = Rect::new(x, top, self.width, self.y - top);
        let c = self.shop.theme.error;
        self.item(r, Shape::Edge { radius: 6.0 * k, width: k, color: c });
    }

    fn code(&mut self, language: &str, text: &str) {
        let k = self.shop.k;
        let theme = self.shop.theme.clone();
        let (rx, rw) = (self.x, self.width);
        let size = if self.plain() { (BASE * 0.85).round() } else { BASE * 0.85 };
        let base = SpanStyle { font: FontKind::Code, ..self.base(size) };
        let mut spans = vec![];
        if let Some(lexer) = euklid_syntax::lexer_for_tag(language) {
            let mut state = Default::default();
            let mut tokens = vec![];
            let mut at = 0;
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            for (n, line) in lines.iter().enumerate() {
                let body = line.trim_end_matches(['\n', '\r']);
                let below = |k: usize| lines.get(n + k).map(|l| l.trim_end_matches(['\n', '\r']).as_bytes().to_vec());
                state = lexer.line_before(state, body.as_bytes(), &below, &mut tokens).next;
                for t in &tokens {
                    if t.class != Class::Text {
                        let mut s = base;
                        s.color = theme.syntax[t.class as usize];
                        s.italic = self.plain() && t.class == Class::Comment;
                        spans.push(Span { range: at + t.start as usize..at + t.end as usize, style: s });
                    }
                }
                at += line.len();
            }
        }
        if self.plain() {
            // One rounded shape, 8 over and under its lines and with nothing on it.
            let text = text.trim_end_matches('\n');
            let leading = self.leading(&base, 1.45);
            let l = Rc::new(with_text(|t| t.paragraph(text, base, &spans.iter().filter(|s| s.range.end <= text.len()).cloned().collect::<Vec<_>>(), &[], None, TextAlign::Start, leading)));
            let (w, h, pad) = (l.width(), l.height(), self.px(8.0));
            let (up, own) = self.own_line(&base);
            let lift = l.get(0).map_or(0.0, |line| line.metrics().baseline - up);
            let sheet = Rect::new(rx, self.y - pad, rw, h - leading * base.size + own + 2.0 * pad);
            self.item(sheet, Shape::Fill { radius: 6.0 * k, color: theme.code_background });
            let side = self.px(14.0);
            let around = self.pane;
            if w + 2.0 * side > rw && around.is_none() {
                self.pane = Some(self.out.panes.len());
                self.out.panes.push(Pane::wide(sheet, w + 2.0 * side));
            }
            let start = self.out.text.len();
            self.item(Rect::new(rx + side, self.y - lift, w, h), Shape::Text { layout: l, range: start..start + text.len(), own: None });
            self.pane = around;
            self.out.text.push_str(text);
            self.out.text.push('\n');
            self.y += h;
            return;
        }
        let pad = self.px(16.0);
        let wrap = self.shop.print.then_some(rw - 2.0 * pad);
        let l = Rc::new(with_text(|t| t.paragraph(text, base, &spans, &[], wrap, TextAlign::Start, 1.45)));
        let language = if language.is_empty() { "text" } else { language };
        let head = self.px(30.0);
        let (w, h) = (l.width(), l.height());
        let sheet = Rect::new(rx, self.y, rw, head + h + 2.0 * pad);
        self.item(sheet, Shape::Fill { radius: 6.0 * k, color: theme.code_background });
        self.item(sheet, Shape::Edge { radius: 6.0 * k, width: k, color: theme.border });
        {
            let mut small = self.base(12.0);
            small.color = theme.muted;
            let name = with_text(|t| t.line(language, &[], small));
            let copy = with_text(|t| t.line("Copy", &[], small));
            let (y, cw) = (self.y + (head - name.height()) / 2.0, copy.width());
            self.item(Rect::new(rx + self.px(12.0), y, name.width(), name.height()), label(name, language));
            if !self.shop.print {
                let place = Rect::new(rx + rw - cw - self.px(12.0), y, cw, copy.height());
                self.item(place, label(copy, "Copy"));
                self.out.hot.push((place.inset(-self.px(6.0)), Action::Copy(text.to_owned())));
            }
            self.item(Rect::new(rx, self.y + head, rw, k), Shape::Fill { radius: 0.0, color: theme.border });
        }
        let inner = Rect::new(rx + k, self.y + head, rw - 2.0 * k, h + 2.0 * pad);
        let around = self.pane;
        if wrap.is_none() && w + 2.0 * pad > inner.w && around.is_none() {
            self.pane = Some(self.out.panes.len());
            self.out.panes.push(Pane::wide(inner, w + 2.0 * pad));
        }
        let start = self.out.text.len();
        self.item(Rect::new(rx + pad, self.y + head + pad, w, h), Shape::Text { layout: l, range: start..start + text.len(), own: None });
        self.pane = around;
        self.out.text.push_str(text);
        self.out.text.push('\n');
        self.y += sheet.h;
    }

    /// Tables in tables in tables: each is measured before it is drawn, so past a few levels only their words are left.
    fn lays_blocks(&self, c: &Cell) -> bool {
        !c.blocks.is_empty() && self.nest < 4
    }
    fn within(&mut self, v: &[Block], x: f32, w: f32) {
        let old = (self.x, self.width, self.room);
        (self.x, self.width, self.room) = (x, w, (x, w));
        self.nest += 1;
        self.blocks(v, 8.0 * self.shop.k);
        self.nest -= 1;
        (self.x, self.width, self.room) = old;
    }
    /// How high blocks are, without a trace of them.
    fn measure(&mut self, v: &[Block], w: f32) -> f32 {
        let (y, folds) = (self.y, self.folds);
        let kept = std::mem::take(&mut self.out);
        let pane = self.pane.take();
        self.within(v, 0.0, w);
        let h = self.y - y;
        let waiting = self.out.waiting;
        self.out = kept;
        self.out.waiting |= waiting;
        (self.y, self.folds, self.pane) = (y, folds, pane);
        h
    }

    fn table(&mut self, rows: &[Vec<Cell>]) {
        let k = self.shop.k;
        let theme = self.shop.theme.clone();
        let base = self.base(BASE);
        let plain = self.plain();
        // In the plain look each cell has a border of its own; in the other two cells share one.
        let (px, py, over) = if plain { (self.px(14.0), self.px(6.0), self.px(1.0)) } else { (self.px(13.5), self.px(6.0), self.px(1.0)) };
        let sides = if plain { self.px(27.0) } else { 2.0 * px };
        let leading = if plain { 1.0 } else { 1.5 };
        // The grid: where each cell starts when cells span rows and columns.
        let mut taken: HashMap<(usize, usize), ()> = HashMap::new();
        let mut places = vec![];
        let mut columns = 0;
        for (r, row) in rows.iter().enumerate() {
            let mut c = 0;
            for cell in row {
                while taken.contains_key(&(r, c)) {
                    c += 1;
                }
                for dr in 0..cell.rows {
                    for dc in 0..cell.columns {
                        taken.insert((r + dr, c + dc), ());
                    }
                }
                places.push((r, c, cell));
                c += cell.columns;
                columns = columns.max(c);
            }
        }
        let (mut least, mut most) = (vec![0f32; columns], vec![0f32; columns]);
        for &(_, c, cell) in &places {
            let l = self.shape(&cell.rich, base, Some(f32::INFINITY), Align::Start, leading);
            let w = l.calculate_content_widths();
            let n = cell.columns as f32;
            for i in c..(c + cell.columns).min(columns) {
                least[i] = least[i].max((w.min.min(self.shop.px(320.0)) + sides) / n);
                most[i] = most[i].max((w.max.ceil() + sides + if plain { 0.0 } else { 1.0 }) / n);
            }
        }
        // As the web does: each column its text on one line if there is room; else shared by need.
        let (total_least, total_most): (f32, f32) = (least.iter().sum(), most.iter().sum());
        let (rx, rw) = self.room;
        let room = if total_most > self.width { rw } else { self.width };
        let mut widths: Vec<f32> = if total_most <= room {
            most.clone()
        } else if total_least >= room {
            least.clone()
        } else if plain {
            // Qt's way: the same share for every column that needs it, but never less than its longest word.
            let mut fixed: Vec<Option<f32>> = vec![None; columns];
            loop {
                let open = fixed.iter().filter(|f| f.is_none()).count().max(1);
                let share = (room - fixed.iter().flatten().sum::<f32>()) / open as f32;
                let held = |i: usize| if least[i] > share { Some(least[i]) } else if most[i] < share { Some(most[i]) } else { None };
                match (0..columns).filter(|&i| fixed[i].is_none()).find_map(|i| Some((i, held(i)?))) {
                    Some((i, w)) => fixed[i] = Some(w),
                    None => break fixed.iter().map(|f| f.unwrap_or(share)).collect(),
                }
            }
        } else {
            let spare = room - total_least;
            let want: f32 = total_most - total_least;
            least.iter().zip(&most).map(|(a, b)| a + spare * (b - a) / want).collect()
        };
        if self.shop.print {
            // Only the widest columns give way, and their words break.
            let (mut spare, mut left) = (rw, widths.len());
            let mut sorted = widths.clone();
            sorted.sort_by(f32::total_cmp);
            let most = sorted.iter().find_map(|w| {
                let share = spare / left as f32;
                spare -= w;
                left -= 1;
                (*w > share).then_some(share)
            });
            if let Some(most) = most {
                widths.iter_mut().for_each(|w| *w = w.min(most.max(2.5 * px)));
            }
        }
        let table_width: f32 = widths.iter().sum();
        let left = if table_width <= self.width { self.x } else { rx + ((rw - table_width) / 2.0).max(0.0).min(self.x - rx) };
        let shown = table_width.min(rx + rw - left);
        let xs: Vec<f32> = widths.iter().scan(left, |x, w| {
            let old = *x;
            *x += w;
            Some(old)
        }).chain([left + table_width]).collect();
        // Heights, then paint.
        let mut heights = vec![0f32; rows.len()];
        let mut laid = vec![];
        for &(r, c, cell) in &places {
            let end = (c + cell.columns).min(columns);
            let w = (xs[end] - xs[c] - sides).ceil();
            let h = if self.lays_blocks(cell) { self.measure(&cell.blocks, w) } else { self.shape(&cell.rich, base, Some(w), cell.align, leading).height() } + 2.0 * py + over;
            if cell.rows == 1 {
                heights[r] = heights[r].max(h);
            }
            laid.push((r, c, end, w, h));
        }
        for (&(_, _, cell), &(r, _, _, _, h)) in places.iter().zip(&laid) {
            if cell.rows > 1 {
                let last = (r + cell.rows).min(rows.len());
                let have: f32 = heights[r..last].iter().sum();
                if have < h {
                    heights[last - 1] += h - have;
                }
            }
        }
        let top = self.y;
        let ys: Vec<f32> = heights.iter().scan(top, |y, h| {
            let old = *y;
            *y += h;
            Some(old)
        }).chain([top + heights.iter().sum::<f32>()]).collect();
        let bottom = *ys.last().unwrap();
        let around = self.pane;
        if table_width > shown + 1.0 && around.is_none() {
            self.pane = Some(self.out.panes.len());
            self.out.panes.push(Pane::wide(Rect::new(left, top, shown, bottom - top + k), table_width + k));
        }
        for r in 0..rows.len() {
            // Every second row under the header, and in the plain look the header itself.
            let r2 = if rows[0].iter().all(|c| c.head) { r } else { r + 1 };
            if (r > 0 || plain) && r2 % 2 == 0 {
                self.item(Rect::new(left, ys[r], table_width, heights[r]), Shape::Fill { radius: 0.0, color: theme.subtle });
            }
        }
        for (&(_, _, cell), &(r, c, end, w, h)) in places.iter().zip(&laid) {
            let last = (r + cell.rows).min(rows.len());
            let rect = Rect::new(xs[c].round(), ys[r].round(), (xs[end] - xs[c]).round() + k, (ys[last] - ys[r]).round() + k);
            self.item(rect, Shape::Edge { radius: 0.0, width: k, color: theme.border });
            self.y = ys[r] + py + over + if cell.rows > 1 { ((ys[last] - ys[r]) - h).max(0.0) / 2.0 } else { 0.0 };
            if self.lays_blocks(cell) {
                self.within(&cell.blocks, xs[c] + px, w);
            } else {
                self.text(&cell.rich, base, xs[c] + px, Some(w), cell.align, leading);
            }
        }
        self.pane = around;
        self.y = bottom;
    }
}

fn label(l: Layout, own: &str) -> Shape {
    Shape::Text { layout: Rc::new(l), range: 0..0, own: Some(own.into()) }
}

fn missing(source: &str, alt: &str) -> String {
    let name = if alt.is_empty() { source.rsplit('/').next().unwrap_or("").chars().take(60).collect() } else { alt.to_owned() };
    if source.contains("://") { format!("Picture on the web: {name}") } else { format!("Picture not found: {name}") }
}

/// The boxes around a range of a laid-out text, one per line.
pub(crate) fn boxes(l: &Layout, g: Range<usize>) -> Vec<Rect> {
    let a = Cursor::from_byte_index(l, g.start, Affinity::Downstream);
    let b = Cursor::from_byte_index(l, g.end, Affinity::Upstream);
    parley::Selection::new(a, b)
        .geometry(l)
        .iter()
        .map(|(b, _)| Rect::new(b.x0 as f32, b.y0 as f32, (b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32))
        .filter(|r| r.w > 0.0)
        .collect()
}

/// A long list as several that go on with each other.
fn in_pieces(b: Block) -> Vec<Block> {
    const PIECE: usize = 100;
    match b.kind {
        Kind::List { start, loose, items, .. } if items.len() > 2 * PIECE => {
            let (mut out, mut left) = (vec![], items.into_iter());
            while left.len() > 0 {
                let items: Vec<_> = left.by_ref().take(PIECE).collect();
                let line = if out.is_empty() { b.line } else { items[0].blocks.first().and_then(|b| b.line) };
                let start = start.map(|s| s + (out.len() * PIECE) as u64);
                let id = if out.is_empty() { b.id.clone() } else { String::new() };
                out.push(Block { kind: Kind::List { start, loose, items, more: !out.is_empty() }, line, id });
            }
            out
        }
        _ => vec![b],
    }
}

/// Which of many ranges hold a place, for places in order: a text with a hundred thousand marks is read once.
struct Open {
    /// Where a range starts and ends, and its number, by the start.
    waiting: std::iter::Peekable<std::vec::IntoIter<(usize, usize, usize)>>,
    /// The number and the end of those that started.
    open: std::collections::BTreeMap<usize, usize>,
}
impl Open {
    fn new<'a>(ranges: impl Iterator<Item = &'a Range<usize>>) -> Self {
        let mut all: Vec<_> = ranges.enumerate().filter(|(_, g)| !g.is_empty()).map(|(n, g)| (g.start, g.end, n)).collect();
        all.sort_unstable();
        Self { waiting: all.into_iter().peekable(), open: Default::default() }
    }
    /// Their numbers, the smallest first.
    fn at(&mut self, place: usize) -> impl Iterator<Item = usize> + '_ {
        while let Some((_, end, n)) = self.waiting.next_if(|r| r.0 <= place) {
            self.open.insert(n, end);
        }
        self.open.retain(|_, end| *end > place);
        self.open.keys().copied()
    }
}

/// [`boxes`] for many ranges of one text: a line is measured once for all that lie in it.
pub(crate) struct Boxes<'a> {
    l: &'a Layout,
    line: usize,
    /// Of the line: where each letter ends in the text, and from where to where it stands.
    letters: Vec<(usize, f64, f64)>,
}
impl<'a> Boxes<'a> {
    pub(crate) fn new(l: &'a Layout) -> Self {
        Self { l, line: usize::MAX, letters: vec![] }
    }
    fn measure(&mut self, i: usize, line: &parley::Line<'a, Color>) {
        (self.line, self.letters) = (i, vec![]);
        let m = line.metrics();
        let mut x = m.offset as f64 + m.inline_min_coord as f64;
        // The width of a picture counts to the letter after it.
        let (mut wide, mut run) = (0.0, None);
        for item in line.items() {
            match item {
                parley::PositionedLayoutItem::InlineBox(b) if run.is_none() => x += b.width as f64,
                parley::PositionedLayoutItem::InlineBox(b) => wide += b.width as f64,
                parley::PositionedLayoutItem::GlyphRun(r) if run != Some(r.run().index()) => {
                    run = Some(r.run().index());
                    for c in r.run().visual_clusters() {
                        let to = x + c.advance() as f64 + std::mem::take(&mut wide);
                        self.letters.push((c.text_range().end, x, to));
                        x = to;
                    }
                }
                _ => {}
            }
        }
    }
    pub(crate) fn of(&mut self, g: Range<usize>) -> Vec<Rect> {
        let l = self.l;
        // The line that holds the start.
        let (mut i, mut end) = (0, l.len());
        while i < end {
            let mid = (i + end) / 2;
            if l.get(mid).is_some_and(|n| n.text_range().end <= g.start) { i = mid + 1 } else { end = mid }
        }
        let Some(line) = l.get(i).filter(|n| n.text_range().contains(&g.start) && g.end < n.text_range().end) else { return boxes(l, g) };
        if self.line != i {
            self.measure(i, &line);
        }
        let m = line.metrics();
        let (top, bottom) = (m.block_min_coord.min(m.content_block_min_coord), m.block_max_coord.max(m.content_block_max_coord));
        let mut found: Vec<(f64, f64)> = vec![];
        for &(_, from, to) in self.letters.iter().filter(|c| c.0 > g.start && c.0 <= g.end) {
            match found.last_mut().filter(|f| f.1 == from) {
                Some(f) => f.1 = to,
                None => found.push((from, to)),
            }
        }
        found.into_iter().map(|(a, b)| Rect::new(a as f32, top, (b - a) as f32, bottom - top)).filter(|r| r.w > 0.0).collect()
    }
}

pub(crate) fn hit(l: &Layout, x: f32, y: f32) -> usize {
    Cursor::from_point(l, x, y).index()
}

impl Theme {
    /// Black on white, for tests and for tools without a window.
    pub fn plain() -> Theme {
        let c = |s: &str| Color::hex(s).unwrap();
        let (white, black, grey) = (c("#FFFFFF"), c("#202020"), c("#808080"));
        Theme {
            background: white,
            foreground: black,
            muted: grey,
            link: c("#0050C0"),
            accent: c("#C05000"),
            code_background: c("#F4F4F4"),
            border: grey,
            rule: grey,
            quote: grey,
            subtle: c("#F8F8F8"),
            paper: white,
            paper_border: grey,
            api_paper: Color::WHITE,
            api_border: grey,
            selection: grey,
            error: c("#C00000"),
            alert_note: grey,
            alert_good: grey,
            alert_careful: grey,
            alert_danger: grey,
            syntax: [black; Class::COUNT],
            diagram: DiagramColors { background: white, text: black, fill: white, stroke: grey, accent: grey, line: grey },
        }
    }
    fn is_dark(&self) -> bool {
        let c = self.background;
        c.r as u32 * 299 + c.g as u32 * 587 + c.b as u32 * 114 < 128_000
    }
}

impl Page {
    /// Whether what it shows lies on a light sheet of its own.
    fn has_sheet(&self) -> bool {
        self.shop.theme.is_dark() && self.slots.first().is_some_and(|s| matches!(s.block.kind, Kind::Api(_)))
    }
    /// `wake` is called from another thread when a diagram is ready.
    pub fn new(theme: Theme, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (send_done, done) = mpsc::channel();
        let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(wake);
        Self {
            slots: vec![],
            shop: Shop {
                theme,
                k: 1.0,
                print: false,
                look: Look::Page,
                folder: None,
                formulas: HashMap::new(),
                images: HashMap::new(),
                diagrams: HashMap::new(),
                jobs: None,
                folds: HashMap::new(),
                every: None,
                picks: HashMap::new(),
                schemas: false,
                deep: 4,
            },
            done,
            send_done,
            wake,
            width: 0.0,
            height: 0.0,
            scroll: 0.0,
            next: 0,
            bar: true,
            settled: false,
            selection: None,
            selecting: None,
            found: vec![],
            found_at: 0,
            awaited: None,
            finder: None,
            look_from: None,
            before_find: None,
        }
    }

    pub fn set_theme(&mut self, t: Theme) {
        if t != self.shop.theme {
            self.shop.theme = t;
            self.shop.formulas.clear();
            self.shop.diagrams.clear();
            self.relayout();
        }
    }
    pub fn set_look(&mut self, look: Look) {
        if look != self.shop.look {
            self.shop.look = look;
            self.relayout();
        }
    }
    pub fn look(&self) -> Look {
        self.shop.look
    }
    /// The headings: how deep, their words, and their names for `go_to_anchor`.
    pub fn headings(&self) -> Vec<(u8, String, String)> {
        self.slots
            .iter()
            .filter_map(|s| match &s.block.kind {
                Kind::Heading(n, r, _) if !r.is_blank() => Some((*n, r.text.clone(), s.block.id.clone())),
                _ => None,
            })
            .collect()
    }
    pub fn set_folder(&mut self, f: Option<PathBuf>) {
        if f != self.shop.folder {
            self.shop.folder = f;
            self.shop.images.clear();
        }
    }
    /// Pictures on disk may have changed.
    pub fn forget_pictures(&mut self) {
        self.shop.images.clear();
        self.relayout();
    }

    fn start_worker(&mut self) {
        if self.shop.jobs.is_some() {
            return;
        }
        let (jobs, work) = mpsc::channel::<Job>();
        let done = self.send_done.clone();
        let wake = self.wake.clone();
        let run = move || {
            for j in work {
                let r = draw::diagram_in_time(&j.key.0, &j.key.1, &j.colors);
                if done.send((j.key, r)).is_err() {
                    return;
                }
                wake();
            }
        };
        if std::thread::Builder::new().name("diagrams".into()).spawn(run).is_ok() {
            self.shop.jobs = Some(jobs);
        }
    }

    /// Shows another state of the document. Blocks that did not change keep their layout.
    pub fn set_blocks(&mut self, blocks: Vec<Block>) {
        let mut old: HashMap<String, Vec<Laid>> = HashMap::new();
        for s in self.slots.drain(..) {
            if let Some(l) = s.laid {
                old.entry(format!("{:?}", s.block.kind)).or_default().push(l);
            }
        }
        let mut names: HashMap<String, u64> = HashMap::new();
        let blocks: Vec<Block> = blocks.into_iter().flat_map(in_pieces).collect();
        self.slots = blocks
            .into_iter()
            .map(|block| {
                let mut laid = old.get_mut(&format!("{:?}", block.kind)).and_then(Vec::pop);
                if let (Some(l), Some(line)) = (&mut laid, block.line) {
                    // The same block further down.
                    if let Some(first) = l.lines.first().map(|f| f.1) {
                        l.lines.iter_mut().for_each(|n| n.1 = n.1 + line - first);
                    }
                }
                let seed = first_summary(&block).map_or(0, |t| {
                    let n = names.entry(t.to_owned()).or_default();
                    *n += 1;
                    *n << 32
                });
                Slot { block, seed, laid, guessed: None, y: 0.0, height: 0.0, top: 0.0 }
            })
            .collect();
        self.selection = None;
        // Whoever looks for something looks again in the new text.
        self.found.clear();
        (self.found_at, self.finder, self.awaited) = (0, None, None);
        self.look_from = None;
        self.next = 0;
        self.settled = false;
        self.place();
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        if self.height == height as f32 && self.width == width as f32 && self.shop.k == scale {
            return;
        }
        self.height = height as f32;
        self.settled = false;
        if width as f32 != self.width || scale != self.shop.k {
            let at = self.top_line();
            self.width = width as f32;
            self.shop.k = scale;
            self.relayout();
            if let Some(l) = at {
                self.scroll_to_line(l);
            }
            if let Some(f) = self.awaited.take().filter(|_| self.width >= 1.0) {
                self.find(Some(&f));
                self.show_found();
            }
        }
    }
    fn relayout(&mut self) {
        for s in &mut self.slots {
            s.laid = None;
        }
        self.next = 0;
        self.place();
    }

    fn margins(&self) -> (f32, f32) {
        if self.shop.print {
            return (0.0, self.width);
        }
        // The bar for scrolling has its own room.
        let shown = self.width - if self.bar { self.shop.px(12.0) } else { 0.0 };
        if self.shop.look == Look::Plain {
            let side = self.shop.px(16.0);
            return (side, (shown - 2.0 * side - self.shop.px(2.0)).max(self.shop.px(80.0)));
        }
        let side = (self.width * 0.04).clamp(self.shop.px(16.0), self.shop.px(48.0));
        let room = (shown - 2.0 * side).clamp(self.shop.px(80.0), self.shop.px(1100.0));
        ((shown - room) / 2.0, room)
    }

    /// Only the plain look is Qt's own text; the others were a browser's.
    fn in_browser(&self) -> Option<euklid_paint::AsPage> {
        (self.shop.look != Look::Plain || self.shop.print).then(euklid_paint::as_page)
    }

    fn lay(&mut self, i: usize) {
        // One block that cannot be drawn is a line that says so, not the end of the window.
        let whole = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.lay_block(i)));
        if whole.is_err() {
            self.slots[i].block.kind = Kind::Problem("This part of the document could not be shown.".into());
            self.lay_block(i);
        }
    }
    fn lay_block(&mut self, i: usize) {
        let _page = self.in_browser();
        self.start_worker();
        let (side, room) = self.margins();
        let width = if self.shop.print || self.shop.look == Look::Plain { room } else { room.min(self.shop.px(MEASURE)) };
        let x = side + ((room - width) / 2.0).max(0.0);
        let color = self.shop.theme.foreground;
        let inset = if self.has_sheet() { self.shop.px(17.0) } else { 0.0 };
        let mut f = Flow {
            shop: &mut self.shop,
            out: Laid::default(),
            y: 0.0,
            x,
            width,
            room: (side + inset, room - 2.0 * inset),
            color,
            pane: None,
            folds: 0,
            items: 0,
            nest: 0,
            seed: self.slots[i].seed,
            face: FontKind::Ui,
            body: BASE,
            menus: vec![],
            newer: false,
            in_body: false,
            weight: 400,
            tone: api::Tone::INFO,
        };
        f.block(&self.slots[i].block);
        let y = f.y;
        let mut l = f.out;
        l.height = y;
        self.slots[i].laid = Some(l);
    }

    /// Where each block stands, by what is known so far.
    fn place(&mut self) {
        let k = self.shop.k;
        // Under the bar with the button of the contents.
        let sheet = if self.has_sheet() { 17.0 * k } else { 0.0 };
        let mut y = if self.shop.look == Look::Reader { 64.0 } else { 16.0 } * k + sheet;
        let columns = (self.margins().1.min(MEASURE * k) / (8.0 * k)).max(10.0);
        let plain = self.shop.look == Look::Plain && !self.shop.print;
        let mut listed = false;
        for (i, s) in self.slots.iter_mut().enumerate() {
            let after = std::mem::replace(&mut listed, matches!(s.block.kind, Kind::List { .. }));
            s.top = match &s.block.kind {
                _ if i == 0 => 0.0,
                Kind::List { more: true, loose: true, .. } if !plain => 16.0 * k,
                Kind::List { more, .. } if *more || plain && after => 4.0 * k,
                Kind::Heading(..) => 24.0 * k,
                Kind::Group { gap, .. } => *gap * k,
                // They bring their own.
                Kind::Api(_) => 0.0,
                _ => 16.0 * k,
            };
            s.height = match &s.laid {
                Some(l) => l.height,
                None => s.guessed.filter(|g| g.0 == columns).map_or_else(|| guess(&s.block.kind, columns), |g| g.1),
            };
            if s.laid.is_none() {
                s.guessed = Some((columns, s.height));
                s.height *= 24.0 * k;
            }
            y += s.top;
            s.y = y;
            y += s.height;
        }
    }
    fn total(&self) -> f64 {
        self.slots.last().map_or(0.0, |s| (s.y + s.height) as f64) + if self.shop.look == Look::Plain { 16.0 } else { 64.0 } * self.shop.k as f64
    }
    fn first_visible(&self) -> usize {
        self.slots.partition_point(|s| ((s.y + s.height) as f64) < self.scroll)
    }

    /// Lays out what is in view, then the rest while `budget` lasts. True when there is more to do.
    pub fn work(&mut self, budget: Duration) -> bool {
        let start = Instant::now();
        while let Ok((key, r)) = self.done.try_recv() {
            self.shop.diagrams.insert(
                key,
                match r {
                    Ok(d) => Work::Done(d),
                    Err(e) => Work::Failed(e),
                },
            );
            // What stands in the view keeps its place while things above grow.
            let top = self.first_visible();
            let offset = self.slots.get(top).map(|s| self.scroll - s.y as f64);
            for i in 0..self.slots.len() {
                if self.slots[i].laid.as_ref().is_some_and(|l| l.waiting) {
                    self.lay(i);
                }
            }
            self.place();
            if let Some(o) = offset.filter(|_| top > 0) {
                self.scroll = self.slots[top].y as f64 + o;
            }
        }
        if self.width < 1.0 {
            return false;
        }
        loop {
            let first = self.first_visible();
            let until = self.scroll + self.height as f64;
            let missing = (first..self.slots.len()).take_while(|&i| (self.slots[i].y as f64) < until).find(|&i| self.slots[i].laid.is_none());
            let Some(i) = missing else { break };
            self.lay(i);
            self.place();
        }
        let mut changed = false;
        let top = self.first_visible();
        let offset = self.slots.get(top).map(|s| self.scroll - s.y as f64);
        while self.next < self.slots.len() && start.elapsed() < budget {
            if self.slots[self.next].laid.is_none() {
                self.lay(self.next);
                changed = true;
            }
            self.next += 1;
        }
        if changed {
            self.place();
            if let Some(o) = offset.filter(|_| top > 0) {
                self.scroll = self.slots[top].y as f64 + o;
            }
        }
        self.clamp();
        let more = self.next < self.slots.len();
        if !more && self.other_bar() {
            return self.work(budget);
        }
        more
    }
    /// The bar for scrolling takes its room only where there is something to scroll. True when that has changed.
    fn other_bar(&mut self) -> bool {
        let needed = self.total() > self.height as f64;
        if self.shop.print || needed == self.bar || !needed && (self.settled || self.is_waiting()) {
            return false;
        }
        // Where a page fits without the bar and not beside it, it has the bar and keeps it.
        self.settled = needed;
        self.bar = needed;
        self.relayout();
        true
    }
    pub fn is_waiting(&self) -> bool {
        self.slots.iter().any(|s| s.laid.as_ref().is_none_or(|l| l.waiting))
    }

    // ---- Scrolling ----

    fn clamp(&mut self) {
        self.scroll = self.scroll.min(self.total() - self.height as f64).max(0.0).round();
    }
    pub fn scroll(&self) -> f64 {
        self.scroll
    }
    pub fn content_height(&self) -> f64 {
        self.total()
    }
    pub fn scroll_to(&mut self, y: f64) {
        self.look_from = None;
        self.scroll = y;
        self.clamp();
    }
    /// Moves the page, or the wide block under the mouse sideways.
    pub fn scroll_by(&mut self, x: f32, y: f32, dx: f32, dy: f32) {
        if dx != 0.0 {
            let y = y as f64 + self.scroll;
            for s in &mut self.slots {
                let top = s.y as f64;
                if let Some(l) = s.laid.as_mut().filter(|l| y >= top && y < top + l.height as f64) {
                    if let Some(p) = l.panes.iter_mut().find(|p| p.rect.contains(x, (y - top) as f32)) {
                        p.offset = (p.offset + dx).clamp(0.0, (p.content - p.rect.w).max(0.0));
                    }
                }
            }
        }
        // Long code scrolls in itself first, and then the page goes on.
        if dy != 0.0 && !self.shop.print {
            if let Some((i, y)) = self.block_at(y) {
                let pane = self.slots[i].laid.as_mut().and_then(|l| l.panes.iter_mut().find(|p| p.tall > p.rect.h && p.rect.contains(x, y)));
                if let Some(p) = pane {
                    let to = (p.down + dy).min(p.tall - p.rect.h).max(0.0);
                    if to != p.down {
                        p.down = to;
                        return;
                    }
                }
            }
        }
        self.scroll_to(self.scroll + dy as f64);
    }
    /// The source line at the top of the view, with a fraction.
    pub fn top_line(&self) -> Option<f64> {
        let at = self.scroll + 1.0;
        let mut before = None;
        for s in &self.slots {
            for (y, line) in s.laid.iter().flat_map(|l| l.lines.iter()).map(|(y, n)| ((s.y + y) as f64, *n as f64)) {
                if y > at {
                    let (y0, l0) = before.unwrap_or((0.0, 0.0));
                    return Some(l0 + (line - l0) * ((at - y0) / (y - y0)).clamp(0.0, 1.0));
                }
                before = Some((y, line));
            }
        }
        before.map(|b| b.1)
    }
    pub fn scroll_to_line(&mut self, line: f64) {
        let i = self.slots.partition_point(|s| s.block.line.is_none_or(|l| l as f64 <= line)).saturating_sub(1);
        // The blocks around it must be laid out to know where its lines are.
        for i in i..(i + 2).min(self.slots.len()) {
            if self.slots[i].laid.is_none() && self.width > 0.0 {
                self.lay(i);
            }
        }
        self.place();
        let mut before = (0.0, 0.0);
        let mut after = None;
        for s in &self.slots[i.min(self.slots.len())..] {
            let own = s.block.line.map(|l| (s.y as f64, l as f64));
            for (y, l) in own.into_iter().chain(s.laid.iter().flat_map(|l| l.lines.iter()).map(|(y, n)| ((s.y + y) as f64, *n as f64))) {
                if l > line {
                    after = Some((y, l));
                    break;
                }
                before = (y, l);
            }
            if after.is_some() {
                break;
            }
        }
        let y = match after {
            Some((y, l)) if l > before.1 => before.0 + (y - before.0) * (line - before.1) / (l - before.1),
            _ => before.0,
        };
        self.scroll_to(if line < 0.5 { 0.0 } else { y - 8.0 });
    }
    /// To the place that a `#link` names: by its id, as GitHub writes them, or as 1.1.1 did (`#cai-dat` for "Cài đặt").
    pub fn go_to_anchor(&mut self, id: &str) -> bool {
        let id = euklid_core::terminal::links::percent_decode(id.trim_start_matches('#'));
        if id.is_empty() {
            return false;
        }
        let slug = crate::markdown::slug(&id);
        let is = |own: &str, exact: bool| {
            let own = own.strip_prefix("user-content-").unwrap_or(own);
            if exact { own == id } else { crate::markdown::slug(own) == slug }
        };
        let Some((i, exact)) = [true, false].into_iter().find_map(|e| Some((self.slots.iter().position(|s| has_id(&s.block, &|own| is(own, e)))?, e))) else { return false };
        if self.width > 0.0 {
            for i in 0..=i {
                if self.slots[i].laid.is_none() {
                    self.lay(i);
                }
            }
            self.place();
        }
        let y = self.slots[i].laid.as_ref().and_then(|l| l.anchors.iter().find(|a| is(&a.1, exact)).map(|a| a.0));
        // What is folded away has no place of its own.
        self.scroll_to((self.slots[i].y + y.unwrap_or(0.0)) as f64 - 8.0);
        true
    }

    // ---- The mouse ----

    fn block_at(&self, y: f32) -> Option<(usize, f32)> {
        let y = y as f64 + self.scroll;
        let i = self.slots.partition_point(|s| ((s.y + s.height) as f64) < y).min(self.slots.len().checked_sub(1)?);
        Some((i, (y - self.slots[i].y as f64) as f32))
    }
    pub fn action_at(&self, x: f32, y: f32) -> Option<Action> {
        let (i, y) = self.block_at(y)?;
        let l = self.slots[i].laid.as_ref()?;
        if let Some((_, a)) = l.hot.iter().rev().find(|(r, _)| r.contains(x, y)) {
            return Some(a.clone());
        }
        for it in &l.items {
            let Shape::Text { layout, range, .. } = &it.shape else { continue };
            let Some((x, y)) = l.in_pane(it, x, y) else { continue };
            let r = &it.rect;
            if range.is_empty() || !r.contains(x, y) {
                continue;
            }
            for (g, url) in l.links.iter().filter(|(g, _)| g.start >= range.start && g.end <= range.end) {
                if boxes(layout, g.start - range.start..g.end - range.start).iter().any(|b| b.contains(x - r.x, y - r.y)) {
                    return Some(Action::Link(url.clone()));
                }
            }
        }
        None
    }
    /// Whether a point is on text that can be selected.
    pub fn is_text(&self, x: f32, y: f32) -> bool {
        let Some((i, y)) = self.block_at(y) else { return false };
        let Some(l) = &self.slots[i].laid else { return false };
        l.items.iter().any(|it| matches!(&it.shape, Shape::Text { range, .. } if !range.is_empty()) && l.in_pane(it, x, y).is_some_and(|(x, y)| it.rect.contains(x, y)))
    }
    /// The source line under a point.
    pub fn line_at(&self, y: f32) -> Option<usize> {
        let (i, y) = self.block_at(y)?;
        let s = &self.slots[i];
        s.laid.as_ref().and_then(|l| l.lines.iter().rev().find(|p| p.0 <= y + 1.0).map(|p| p.1)).or(s.block.line)
    }
    /// The first and the last line of the source, counted from 0, of what is selected, or else of what is in view; and
    /// whether something is selected. The last one may be more than there are.
    pub fn source_lines(&self) -> Option<(usize, usize, bool)> {
        let (top, bottom, selected) = match self.selection {
            Some((a, b)) => (self.height_of(a, false)?, self.height_of(b, true)?, true),
            None => (self.scroll + 1.0, self.scroll + self.height as f64, false),
        };
        let mut lines: Vec<(f64, usize)> = vec![];
        for s in &self.slots {
            lines.extend(s.block.line.map(|l| (s.y as f64, l)));
            lines.extend(s.laid.iter().flat_map(|l| &l.lines).map(|(y, n)| ((s.y + y) as f64, *n)));
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = lines.iter().rev().find(|l| l.0 <= top + 1.0).or(lines.first())?.1;
        let next = lines.iter().find(|l| l.0 >= bottom && l.1 > first);
        Some((first, next.map_or(usize::MAX, |l| l.1 - 1), selected))
    }
    /// Where a letter stands in the document: its top, or the bottom of the one before it.
    fn height_of(&self, p: Place, before: bool) -> Option<f64> {
        let s = self.slots.get(p.block)?;
        let l = s.laid.as_ref()?;
        let at = if before { p.at.saturating_sub(1) } else { p.at };
        let (r, b) = l.items.iter().find_map(|it| match &it.shape {
            Shape::Text { layout, range, .. } if range.contains(&at) => boxes(layout, at - range.start..range.end - range.start).first().map(|b| (it.rect, *b)),
            _ => None,
        })?;
        Some((s.y + r.y + if before { b.bottom() } else { b.y }) as f64)
    }
    pub fn has_folds(&self) -> bool {
        self.slots.iter().any(|s| folds_in(std::slice::from_ref(&s.block)) > 0)
    }
    /// Opens or closes every `<details>`.
    pub fn fold_all(&mut self, open: bool) {
        self.shop.folds.clear();
        self.shop.every = Some(open);
        self.relayout();
        self.clamp();
    }
    /// The nearest place with a name at or above a point.
    pub fn anchor_at(&self, y: f32) -> Option<&str> {
        let (i, y) = self.block_at(y)?;
        self.slots[i].laid.as_ref()?.anchors.iter().rev().find(|a| a.0 <= y + 1.0).map(|a| a.1.as_str())
    }
    pub fn fold(&mut self, id: u64) {
        for i in 0..self.slots.len() {
            let has = self.slots[i].laid.as_ref().is_some_and(|l| l.hot.iter().any(|h| h.1 == Action::Fold(id)));
            if has {
                let drawn = self.slots[i].laid.as_ref().and_then(|l| l.open.iter().find(|o| o.0 == id).map(|o| o.1));
                let now = drawn.unwrap_or_else(|| {
                    let open = details_open(&self.slots[i].block, id, self.slots[i].seed, &mut 0);
                    self.shop.is_open(id, open.unwrap_or(false))
                });
                self.shop.folds.insert(id, !now);
                self.settled = false;
                self.lay(i);
                if matches!(self.slots[i].block.kind, Kind::Api(Api::Tag { .. })) {
                    // What stands under the name goes and comes with it.
                    for j in i + 1..self.slots.len() {
                        if !matches!(self.slots[j].block.kind, Kind::Api(Api::Operation { .. })) {
                            break;
                        }
                        self.lay(j);
                    }
                }
                self.place();
                self.find_anew();
                return;
            }
        }
    }

    /// Chooses one of several.
    pub fn pick(&mut self, id: u64, n: usize) {
        self.shop.picks.insert(id, n);
        self.shop.folds.remove(&api::list_of(id));
        for i in 0..self.slots.len() {
            if self.slots[i].laid.as_ref().is_some_and(|l| l.hot.iter().any(|h| matches!(h.1, Action::Pick(a, _) if a == id))) {
                self.settled = false;
                self.lay(i);
                self.place();
            }
        }
        self.find_anew();
    }
    /// Opens every operation of an API's documentation, and nothing else.
    pub fn open_operations(&mut self) {
        for s in &self.slots {
            if let Kind::Api(Api::Operation { tag, method, path, .. }) = &s.block.kind {
                self.shop.folds.insert(api::operation_id(tag, method, path), true);
            }
        }
        self.relayout();
    }
    /// Shows of an API's documentation what each body is made of, with the parts of the schemas open so deep.
    pub fn show_schemas(&mut self, deep: usize) {
        (self.shop.schemas, self.shop.deep, self.shop.every) = (true, deep, Some(true));
        self.relayout();
    }

    fn place_at(&self, x: f32, y: f32) -> Option<Place> {
        let (block, y) = self.block_at(y)?;
        let l = self.slots[block].laid.as_ref()?;
        // The text on the same line, or the nearest one.
        let score = |it: &Item| {
            let (r, (_, down)) = (&it.rect, l.moved(it));
            // What a pane does not show is as far away as the pane.
            let seen = it.pane.map_or((r.y, r.bottom()), |p| (l.panes[p].rect.y.max(r.y - down), l.panes[p].rect.bottom().min(r.bottom() - down)));
            let dy = (seen.0 - y).max(y - seen.1).max(0.0);
            let dx = (r.x - x).max(x - r.right()).max(0.0);
            dy * 1000.0 + dx
        };
        let best = l.items.iter().filter(|i| matches!(&i.shape, Shape::Text { range, .. } if !range.is_empty())).min_by(|a, b| score(a).total_cmp(&score(b)))?;
        let Shape::Text { layout, range, .. } = &best.shape else { return None };
        let (dx, dy) = l.moved(best);
        let y = best.pane.map_or(y, |p| y.clamp(l.panes[p].rect.y, l.panes[p].rect.bottom()));
        Some(Place { block, at: range.start + hit(layout, x + dx - best.rect.x, y + dy - best.rect.y) })
    }
    pub fn press(&mut self, x: f32, y: f32, clicks: u32) {
        let p = self.place_at(x, y);
        self.selecting = p;
        self.selection = None;
        if let (Some(p), true) = (p, clicks >= 2) {
            let t = &self.slots[p.block].laid.as_ref().unwrap().text;
            let Range { start: a, end: b } = if clicks == 2 { word_around(t, p.at) } else { line_around(t, p.at) };
            self.selection = (a < b).then_some((Place { at: a, ..p }, Place { at: b, ..p }));
            self.selecting = None;
        }
    }
    /// True when the picture changed.
    pub fn drag(&mut self, x: f32, y: f32) -> bool {
        let Some(from) = self.selecting else { return false };
        if y < 0.0 {
            self.scroll_to(self.scroll + y as f64 / 2.0);
        } else if y > self.height {
            self.scroll_to(self.scroll + (y - self.height) as f64 / 2.0);
        }
        let to = self.place_at(x, y);
        self.selection = to.filter(|t| *t != from).map(|t| (from.min(t), from.max(t)));
        true
    }
    pub fn release(&mut self) {
        self.selecting = None;
    }
    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }
    pub fn clear_selection(&mut self) {
        self.selection = None;
    }
    /// Lays out all there is. False while the page has no width yet.
    fn lay_rest(&mut self) -> bool {
        while self.width >= 1.0 && self.next < self.slots.len() {
            self.work(Duration::from_secs(1));
        }
        self.width >= 1.0
    }
    pub fn select_all(&mut self) {
        if !self.lay_rest() {
            return;
        }
        let last = self.slots.len().saturating_sub(1);
        let end = self.slots.last().and_then(|s| s.laid.as_ref()).map_or(0, |l| l.text.len());
        self.selection = (!self.slots.is_empty()).then_some((Place { block: 0, at: 0 }, Place { block: last, at: end }));
    }
    fn chosen(&self, block: usize) -> Option<Range<usize>> {
        let (a, b) = self.selection?;
        if block < a.block || block > b.block {
            return None;
        }
        // A block that was folded since holds less text than when it was chosen.
        let text = &self.slots.get(block)?.laid.as_ref()?.text;
        let within = |at: usize| (0..=at.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        Some(if block == a.block { within(a.at) } else { 0 }..if block == b.block { within(b.at) } else { text.len() })
    }
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let mut text = String::new();
        for i in a.block..(b.block + 1).min(self.slots.len()) {
            let Some(part) = self.slots[i].laid.as_ref().and_then(|l| Some(l.text[self.chosen(i)?].trim_end_matches('\n'))) else { continue };
            if !text.is_empty() {
                text.push_str(if matches!(self.slots[i].block.kind, Kind::List { more: true, .. }) { "\n" } else { "\n\n" });
            }
            // Signs without width only say where a line may end.
            text.extend(part.split('\u{200b}'));
        }
        Some(text)
    }

    // ---- Finding ----

    /// Marks what a finder finds in the whole document; `None` marks nothing. The first one from the view on is current.
    pub fn find(&mut self, finder: Option<&euklid_core::find::Finder>) -> usize {
        self.found.clear();
        self.found_at = 0;
        self.awaited = None;
        self.finder = finder.cloned();
        match (finder.is_some(), &self.before_find) {
            (true, None) if self.has_folds() => {
                // What is folded away is looked through as well.
                self.before_find = Some((std::mem::take(&mut self.shop.folds), self.shop.every));
                self.shop.every = Some(true);
                self.relayout();
            }
            (false, Some(_)) => {
                (self.shop.folds, self.shop.every) = self.before_find.take().unwrap();
                self.relayout();
                self.clamp();
            }
            _ => {}
        }
        if finder.is_none() {
            self.look_from = None;
        }
        if let Some(f) = finder {
            if !self.lay_rest() {
                // Without a width nothing can be laid out: it is looked for once there is one.
                self.awaited = Some(f.clone());
                return 0;
            }
            self.found = self.matches(f);
            let top = self.look_from.unwrap_or_else(|| self.first_visible());
            self.look_from = Some(top);
            self.found_at = self.found.iter().position(|f| f.0 >= top).unwrap_or(0);
        }
        self.found.len()
    }
    fn matches(&self, f: &euklid_core::find::Finder) -> Vec<(usize, Range<usize>)> {
        let mut found = vec![];
        for (i, s) in self.slots.iter().enumerate() {
            let Some(l) = &s.laid else { continue };
            let mut at = 0;
            for line in l.text.split_inclusive('\n') {
                found.extend(f.ranges(line.trim_end_matches('\n')).into_iter().map(|r| (i, at + r.start..at + r.end)));
                at += line.len();
            }
        }
        found
    }
    /// Blocks hold other text now, after a fold or a choice: what was found stands in other places.
    fn find_anew(&mut self) {
        if let Some(f) = self.finder.clone().filter(|_| self.awaited.is_none()) {
            self.found = self.matches(&f);
            self.found_at = self.found_at.min(self.found.len().saturating_sub(1));
        }
    }
    /// Goes to the next (or previous) found place and returns its number.
    pub fn find_step(&mut self, forward: bool) -> Option<usize> {
        let n = self.found.len();
        if n == 0 {
            return None;
        }
        self.found_at = if forward { (self.found_at + 1) % n } else { (self.found_at + n - 1) % n };
        self.show_found();
        self.look_from = None;
        Some(self.found_at)
    }
    pub fn found_count(&self) -> usize {
        self.found.len()
    }
    /// The current match, counted from 0.
    pub fn found_at(&self) -> usize {
        self.found_at
    }
    pub fn show_found(&mut self) {
        let Some((i, g)) = self.found.get(self.found_at).cloned() else { return };
        let s = &mut self.slots[i];
        let Some(l) = &mut s.laid else { return };
        let place = l.items.iter().find_map(|it| match &it.shape {
            Shape::Text { layout, range, .. } if range.start <= g.start && range.end >= g.end => {
                boxes(layout, g.start - range.start..g.end - range.start).first().map(|b| (it.rect.y + b.y, it.pane))
            }
            _ => None,
        });
        let (mut y, pane) = place.unwrap_or((0.0, None));
        if let Some(p) = pane.map(|p| &mut l.panes[p]).filter(|p| p.tall > p.rect.h) {
            let within = y - p.down;
            if within < p.rect.y + 10.0 || within > p.rect.bottom() - 30.0 {
                p.down = (y - p.rect.y - p.rect.h / 3.0).clamp(0.0, p.tall - p.rect.h);
            }
            y -= p.down;
        }
        let y = (s.y + y) as f64;
        if y < self.scroll + 40.0 || y > self.scroll + self.height as f64 - 60.0 {
            self.scroll = y - self.height as f64 / 3.0;
            self.clamp();
        }
    }

    // ---- Painting ----

    pub fn paint(&mut self, c: &mut Canvas) {
        let _page = self.in_browser();
        c.clear(self.shop.theme.background);
        let k = self.shop.k;
        let theme = self.shop.theme.clone();
        // What lies under the letters, for the colours of what is found and selected.
        let (under, selected) = if self.has_sheet() { (theme.api_paper, theme.api_paper.mix(theme.accent, 0.3)) } else { (theme.background, theme.selection) };
        if self.has_sheet() {
            let (x, w) = self.margins();
            let end = self.slots.last().map_or(0.0, |s| s.y + s.height) + 33.0 * k;
            let r = Rect::new(x, (16.0 * k as f64 - self.scroll) as f32, w, end - 16.0 * k);
            // Only the part in sight: a sheet can be very long.
            let top = r.y.max(-40.0 * k);
            let r = Rect::new(r.x, top, r.w, (r.bottom().min(self.height + 40.0 * k) - top).max(0.0));
            c.fill_round_rect(r, 6.0 * k, theme.api_paper);
            c.stroke_round_rect(r, 6.0 * k, k, theme.api_border);
        }
        for i in self.first_visible()..self.slots.len() {
            let s = &self.slots[i];
            let top = (s.y as f64 - self.scroll) as f32;
            if top > self.height {
                break;
            }
            let Some(l) = &s.laid else { continue };
            let chosen = self.chosen(i);
            for it in &l.items {
                let pane = it.pane.map(|p| &l.panes[p]);
                let (dx, dy) = l.moved(it);
                let r = Rect::new(it.rect.x - dx, it.rect.y - dy + top, it.rect.w, it.rect.h);
                if r.bottom() + 20.0 < 0.0 || r.y - 20.0 > self.height || !c.wants(r.y - 20.0, r.bottom() + 20.0) {
                    continue;
                }
                if let Some(p) = pane {
                    c.set_clip(Some(Rect::new(p.rect.x, p.rect.y + top, p.rect.w, p.rect.h)));
                }
                match &it.shape {
                    Shape::Fill { radius, color } if *radius > 0.0 => c.fill_round_rect(r, *radius, *color),
                    Shape::Fill { color, .. } => c.fill_rect(Rect::new(r.x, r.y.round(), r.w, r.h.max(1.0)), *color),
                    Shape::Edge { radius, width, color } if *radius > 0.0 => c.stroke_round_rect(r, *radius, *width, *color),
                    Shape::Edge { width, color, .. } => c.stroke_rect(r, width.round().max(1.0), *color),
                    Shape::Text { layout, range, .. } => {
                        let cut = |g: &Range<usize>| (g.start.max(range.start) < g.end.min(range.end)).then(|| g.start.max(range.start) - range.start..g.end.min(range.end) - range.start);
                        let mut places = Boxes::new(layout);
                        // In order, so that the ones in this text stand together.
                        let first = self.found.partition_point(|f| f.0 < i || f.0 == i && f.1.end <= range.start);
                        for (n, (_, g)) in self.found.iter().enumerate().skip(first).take_while(|(_, f)| f.0 == i && f.1.start < range.end) {
                            for b in cut(g).map(|g| places.of(g)).unwrap_or_default() {
                                let color = theme.accent.mix(under, if n == self.found_at { 0.35 } else { 0.7 });
                                c.fill_rect(Rect::new(r.x + b.x, r.y + b.y, b.w, b.h), color);
                            }
                        }
                        if let Some(g) = chosen.as_ref().and_then(cut) {
                            for b in boxes(layout, g) {
                                c.fill_rect(Rect::new(r.x + b.x, r.y + b.y, b.w.max(3.0), b.h), selected);
                            }
                        }
                        euklid_paint::draw_layout(c, layout, r.x, r.y);
                    }
                    Shape::Picture(p) => {
                        if (r.w - p.width as f32).abs() < 1.0 && (r.h - p.height as f32).abs() < 1.0 {
                            c.draw_image(&p.data, p.width, p.height, r.x.round() as i32, r.y.round() as i32);
                        } else {
                            c.draw_image_scaled(&p.data, p.width, p.height, r, true);
                        }
                    }
                    Shape::Diagram(d) => {
                        PAINTED.with(|cache| {
                            let mut cache = cache.borrow_mut();
                            if cache.len() > 24 {
                                cache.clear();
                            }
                            if let Some(p) = cache.entry((d.id(), r.w.to_bits())).or_insert_with(|| d.paint(r.w / d.width)) {
                                c.draw_image(&p.data, p.width, p.height, r.x.round() as i32, r.y.round() as i32);
                            }
                        });
                    }
                    Shape::Check(on) => {
                        let b = Rect::new(r.x.round() + 0.5, r.y.round() + 0.5, (14.0 * k).min(r.w), (14.0 * k).min(r.h));
                        if *on {
                            c.fill_round_rect(b, 3.0 * k, theme.accent);
                            let mut p = PathBuilder::new();
                            p.move_to(b.x + b.w * 0.24, b.y + b.h * 0.52);
                            p.line_to(b.x + b.w * 0.43, b.y + b.h * 0.71);
                            p.line_to(b.x + b.w * 0.77, b.y + b.h * 0.3);
                            if let Some(p) = p.finish() {
                                c.stroke_path(&p, theme.background, &Stroke { width: 1.8 * k, ..Default::default() });
                            }
                        } else {
                            c.stroke_round_rect(b, 3.0 * k, k, theme.muted);
                        }
                    }
                    Shape::Box(on) => {
                        let line = |from: (f32, f32), to: (f32, f32), c: &mut Canvas, width: f32| {
                            let mut p = PathBuilder::new();
                            p.move_to(from.0, from.1);
                            p.line_to(to.0, to.1);
                            if let Some(p) = p.finish() {
                                c.stroke_path(&p, theme.foreground, &Stroke { width, line_cap: euklid_paint::tiny_skia::LineCap::Square, ..Default::default() });
                            }
                        };
                        let (a, b) = ((r.x, r.y), (r.right(), r.bottom()));
                        for (f, t) in [((a.0, a.1), (b.0, a.1)), ((b.0, a.1), (b.0, b.1)), ((b.0, b.1), (a.0, b.1)), ((a.0, b.1), (a.0, a.1))] {
                            line(f, t, c, k);
                        }
                        if *on {
                            let i = r.w / 4.0;
                            line((a.0 + i, a.1 + i), (b.0 - i, b.1 - i), c, 2.0 * k);
                            line((b.0 - i, a.1 + i), (a.0 + i, b.1 - i), c, 2.0 * k);
                        }
                    }
                    Shape::Chevron { to, color } => {
                        // In a square of 20.
                        let u = r.w / 20.0;
                        let (tip, end) = if *to == Way::Down { (14.35, 6.6) } else { (6.67, 14.42) };
                        let mut p = PathBuilder::new();
                        p.move_to(r.x + 2.1 * u, r.y + end * u);
                        p.line_to(r.x + 10.0 * u, r.y + tip * u);
                        p.line_to(r.x + 17.9 * u, r.y + end * u);
                        if let Some(p) = p.finish() {
                            c.stroke_path(&p, *color, &Stroke { width: 1.37 * u, line_cap: euklid_paint::tiny_skia::LineCap::Round, ..Default::default() });
                        }
                    }
                    Shape::Tick { to, color } => {
                        let u = r.w / 20.0;
                        let mut p = PathBuilder::new();
                        let ends = match to {
                            Way::Down => [(6.0, 8.5), (10.0, 12.5), (14.0, 8.5)],
                            Way::Up => [(6.0, 11.5), (10.0, 7.5), (14.0, 11.5)],
                            Way::Right => [(8.0, 6.0), (12.0, 10.0), (8.0, 14.0)],
                        };
                        p.move_to(r.x + ends[0].0 * u, r.y + ends[0].1 * u);
                        p.line_to(r.x + ends[1].0 * u, r.y + ends[1].1 * u);
                        p.line_to(r.x + ends[2].0 * u, r.y + ends[2].1 * u);
                        if let Some(p) = p.finish() {
                            c.stroke_path(&p, *color, &Stroke { width: 1.6 * u, ..Default::default() });
                        }
                    }
                    Shape::Lock(color) => {
                        let u = r.w / 20.0;
                        c.fill_round_rect(Rect::new(r.x + 3.0 * u, r.y + 8.0 * u, 14.0 * u, 11.0 * u), 1.5 * u, *color);
                        let mut p = PathBuilder::new();
                        p.move_to(r.x + 7.0 * u, r.y + 6.0 * u);
                        p.line_to(r.x + 7.0 * u, r.y + 5.4 * u);
                        p.cubic_to(r.x + 7.0 * u, r.y + 1.1 * u, r.x + 13.0 * u, r.y + 1.1 * u, r.x + 13.0 * u, r.y + 5.4 * u);
                        p.line_to(r.x + 13.0 * u, r.y + 9.0 * u);
                        if let Some(p) = p.finish() {
                            c.stroke_path(&p, *color, &Stroke { width: 2.0 * u, ..Default::default() });
                        }
                    }
                    Shape::Triangle { open, color } => {
                        let mut p = PathBuilder::new();
                        if *open {
                            p.move_to(r.x, r.y + r.h * 0.2);
                            p.line_to(r.right(), r.y + r.h * 0.2);
                            p.line_to(r.x + r.w / 2.0, r.y + r.h * 0.85);
                        } else {
                            p.move_to(r.x + r.w * 0.2, r.y);
                            p.line_to(r.x + r.w * 0.85, r.y + r.h / 2.0);
                            p.line_to(r.x + r.w * 0.2, r.bottom());
                        }
                        p.close();
                        if let Some(p) = p.finish() {
                            c.fill_path(&p, *color);
                        }
                    }
                }
                if pane.is_some() {
                    c.set_clip(None);
                }
            }
            for p in l.panes.iter() {
                if p.tall > p.rect.h {
                    // And how much further down.
                    let h = (p.rect.h * p.rect.h / p.tall).max(24.0 * k);
                    let y = p.rect.y + (p.rect.h - h) * p.down / (p.tall - p.rect.h);
                    c.fill_round_rect(Rect::new(p.rect.right() - 7.0 * k, top + y, 4.0 * k, h), 2.0 * k, theme.muted.mix(theme.code_background, 0.5));
                }
                if p.content <= p.rect.w {
                    continue;
                }
                // Shows how much there is to the side.
                let w = (p.rect.w * p.rect.w / p.content).max(24.0 * k);
                let x = p.rect.x + (p.rect.w - w) * p.offset / (p.content - p.rect.w).max(1.0);
                c.fill_round_rect(Rect::new(x, top + p.rect.bottom() - 7.0 * k, w, 4.0 * k), 2.0 * k, theme.muted.mix(theme.code_background, 0.5));
            }
        }
    }
}

thread_local!(static PAINTED: std::cell::RefCell<HashMap<(usize, u32), Option<Picture>>> = Default::default());

fn details_open(b: &Block, id: u64, seed: u64, n: &mut u64) -> Option<bool> {
    if let Kind::Details { open, summary, .. } = &b.kind {
        *n += 1;
        if hash(&summary.text, seed ^ *n) == id {
            return Some(*open);
        }
    }
    b.inside().into_iter().flatten().find_map(|b| details_open(b, id, seed, n))
}

fn has_id(b: &Block, is: &dyn Fn(&str) -> bool) -> bool {
    (!b.id.is_empty() && is(&b.id)) || b.inside().into_iter().flatten().any(|b| has_id(b, is))
}

/// The first `<details>` in a block.
fn first_summary(b: &Block) -> Option<&str> {
    match &b.kind {
        Kind::Details { summary, .. } => Some(&summary.text),
        _ => b.inside().into_iter().flatten().find_map(first_summary),
    }
}

fn folds_in(v: &[Block]) -> u64 {
    v.iter()
        .map(|b| {
            let own = match &b.kind {
                Kind::Details { .. } => 1,
                Kind::Api(a) => api::folds(a),
                _ => 0,
            };
            own + b.inside().into_iter().map(folds_in).sum::<u64>()
        })
        .sum()
}

/// How many lines of text a block may take.
fn guess(k: &Kind, columns: f32) -> f32 {
    let text = |r: &Rich| (r.text.chars().count() as f32 / columns).ceil().max(1.0);
    let all = |v: &[Block]| v.iter().map(|b| guess(&b.kind, columns) + 0.6).sum::<f32>();
    match k {
        Kind::Paragraph(r, _) => text(r),
        Kind::Heading(_, r, _) => text(r) * 1.4,
        Kind::Code { text, .. } => text.lines().count() as f32 * 0.8 + 2.5,
        Kind::Quote(v, _) | Kind::Definition(_, v) | Kind::Group { blocks: v, .. } => all(v),
        Kind::List { items, .. } => items.iter().map(|i| all(&i.blocks)).sum(),
        Kind::Table(rows) => rows.iter().map(|r| r.iter().map(|c| all(&c.blocks)).fold(1.6, f32::max)).sum(),
        Kind::Rule | Kind::Details { .. } => 1.0,
        Kind::Diagram { .. } => 12.0,
        Kind::Math(_) | Kind::Problem(_) => 3.0,
        Kind::Api(Api::Title { .. }) => 10.0,
        Kind::Api(Api::Models(p)) => 5.0 + 3.6 * p.doc.schemas().len() as f32,
        Kind::Api(_) => 2.7,
    }
}
