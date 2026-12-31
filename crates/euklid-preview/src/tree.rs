//! A document of values as a tree to fold, to look through and to copy from: YAML.
use crate::page::{boxes, hit};
use crate::structured::{self, Value, Written};
use crate::viewer::{Origin, word_around, Colors, Extent, Pointer, Viewer};
use crate::Action;
use euklid_core::find::Finder;
use euklid_paint::cells::char_cells;
use euklid_paint::tiny_skia;
use euklid_paint::{draw_layout, with_page_text, Align, Canvas, Color, FontKind, Layout, Rect, Span, SpanStyle};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

const SIZE: f32 = 14.08;
const LINE: f32 = 21.12;
/// Above and below the text of a row.
const AIR: f32 = 1.92;
/// The sign before a key.
const SIGN: f32 = 17.6;
/// How far each level goes in, and where its line stands.
const STEP: f32 = 25.0;
const GUIDE: f32 = 8.0;
const MARGIN: f32 = 16.0;
const LONGEST: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Text,
    Number,
    Bool,
    Null,
    List,
    Map,
}
struct Node {
    /// `None` at the top.
    key: Option<String>,
    is: Is,
    /// A scalar as it is shown, or the names of the first keys.
    text: String,
    parent: usize,
    depth: usize,
    /// Its place among its brothers.
    nth: usize,
    children: usize,
    /// The first node that is not in it.
    end: usize,
    open: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Row {
    node: usize,
    /// The bracket at the end of an open one.
    close: bool,
    lines: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Plain,
    Key,
    Index,
    Sign,
    Bracket,
    Badge,
    Names,
    Value(Is),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    row: usize,
    at: usize,
}

struct Drawn {
    lines: Vec<(Range<usize>, Rc<Layout>)>,
}

pub struct Tree {
    pub written: Written,
    root: Value,
    nodes: Vec<Node>,
    rows: Vec<Row>,
    /// The top of each row, and the end.
    tops: Vec<f64>,
    colors: Colors,
    size: (f32, f32),
    k: f32,
    zoom: f32,
    at: f64,
    filter: String,
    /// What the filter found, and what it leaves out.
    hits: Vec<bool>,
    dim: Vec<bool>,
    selection: Option<(Place, Place)>,
    pressed: Option<(f32, f32, Option<Place>, bool)>,
    hover: Option<usize>,
    hot: Option<(usize, usize)>,
    changed: bool,
    finder: Option<Finder>,
    origin: Origin,
    found: Vec<(usize, Range<usize>)>,
    current: usize,
    drawn: HashMap<usize, Rc<Drawn>>,
}

fn quantity(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
fn is_index(k: &str) -> bool {
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit())
}

fn grow(nodes: &mut Vec<Node>, key: Option<String>, v: &Value, parent: usize, depth: usize, nth: usize) {
    let at = nodes.len();
    let (is, text, children) = match v {
        Value::Null => (Is::Null, "null".into(), 0),
        Value::Bool(b) => (Is::Bool, b.to_string(), 0),
        Value::Number(n) => (Is::Number, n.clone(), 0),
        Value::Text(t) => {
            let cut = t.floor_char_boundary(LONGEST);
            let one_line = t[..cut].replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
            (Is::Text, format!("\"{one_line}{}\"", if cut < t.len() { "…" } else { "" }), 0)
        }
        Value::List(l) => (Is::List, String::new(), l.len()),
        Value::Map(m) => {
            let mut names: Vec<&str> = m.iter().take(4).map(|(k, _)| k.as_str()).collect();
            if m.len() > 4 {
                names.push("…");
            }
            (Is::Map, if m.is_empty() { String::new() } else { format!("{{ {} }}", names.join(", ").replace('\n', " ")) }, m.len())
        }
    };
    nodes.push(Node { key: key.map(|k| k.replace(['\n', '\r', '\t'], " ")), is, text, parent, depth, nth, children, end: 0, open: depth < 2 });
    match v {
        Value::List(l) => l.iter().enumerate().for_each(|(i, x)| grow(nodes, Some(i.to_string()), x, at, depth + 1, i)),
        Value::Map(m) => m.iter().enumerate().for_each(|(i, (k, x))| grow(nodes, Some(k.clone()), x, at, depth + 1, i)),
        _ => {}
    }
    nodes[at].end = nodes.len();
}

/// Where a text of letters that are all as wide breaks into lines of `most` cells: after a space, or anywhere.
fn breaks(text: &str, most: usize) -> Vec<Range<usize>> {
    let mut out = vec![];
    let (mut start, mut cells, mut space) = (0, 0, None);
    for (i, c) in text.char_indices() {
        let w = char_cells(c);
        if cells + w > most.max(2) && i > start {
            let cut = space.filter(|s| *s > start).unwrap_or(i);
            out.push(start..cut);
            start = cut;
            cells = text[cut..i].chars().map(char_cells).sum();
            space = None;
        }
        cells += w;
        if c == ' ' {
            space = Some(i + 1);
        }
    }
    out.push(start..text.len());
    out
}

impl Tree {
    /// The message says why it is no tree.
    pub fn new(text: &str, written: Written, colors: Colors) -> Result<Self, String> {
        let root = structured::parse(text, written)?;
        let mut nodes = vec![];
        grow(&mut nodes, None, &root, 0, 0, 0);
        let mut t = Self {
            written,
            root,
            hits: vec![],
            dim: vec![],
            nodes,
            rows: vec![],
            tops: vec![0.0],
            colors,
            size: (0.0, 0.0),
            k: 1.0,
            zoom: 1.0,
            at: 0.0,
            filter: String::new(),
            selection: None,
            pressed: None,
            hover: None,
            hot: None,
            changed: false,
            finder: None,
            origin: Origin::default(),
            found: vec![],
            current: 0,
            drawn: HashMap::new(),
        };
        t.relist();
        Ok(t)
    }
    /// Folds, scrolls and filters like an older one of the same file, as far as the same values are there.
    pub fn stand_as(&mut self, old: &Self) {
        // Both are in the order of the text, so the same paths are found side by side.
        let paths = |t: &Self| -> HashMap<String, bool> { (0..t.nodes.len()).filter(|n| t.nodes[*n].children > 0 && t.nodes[*n].open != (t.nodes[*n].depth < 2)).map(|n| (t.path(n), t.nodes[n].open)).collect() };
        let folded = paths(old);
        if !folded.is_empty() {
            for n in 0..self.nodes.len() {
                if self.nodes[n].children > 0 {
                    if let Some(open) = folded.get(&self.path(n)) {
                        self.nodes[n].open = *open;
                    }
                }
            }
        }
        (self.size, self.k, self.zoom, self.at) = (old.size, old.k, old.zoom, old.at);
        self.set_filter(&old.filter);
        self.at = old.at;
        self.relist();
    }
    /// `7 properties`, `3 items`.
    pub fn about(&self) -> String {
        let n = &self.nodes[0];
        match n.is {
            Is::List => quantity(n.children, "item", "items"),
            Is::Map => quantity(n.children, "property", "properties"),
            Is::Text => "string".into(),
            Is::Number => "number".into(),
            Is::Bool => "boolean".into(),
            Is::Null => "object".into(),
        }
    }

    /// The JSONPath of a node.
    fn path(&self, mut n: usize) -> String {
        let mut steps = vec![];
        while n != 0 {
            steps.push(n);
            n = self.nodes[n].parent;
        }
        let mut path = String::from("$");
        for n in steps.into_iter().rev() {
            let list = self.nodes[self.nodes[n].parent].is == Is::List;
            path = structured::step(&path, self.nodes[n].key.as_deref().unwrap_or(""), list);
        }
        path
    }
    fn value(&self, mut n: usize) -> &Value {
        let mut steps = vec![];
        while n != 0 {
            steps.push(self.nodes[n].nth);
            n = self.nodes[n].parent;
        }
        steps.into_iter().rev().fold(&self.root, |v, i| match v {
            Value::List(l) => &l[i],
            Value::Map(m) => &m[i].1,
            v => v,
        })
    }
    /// The text of the Code view: JSON is set anew, YAML stays as it is written.
    pub fn code(&self, text: &str) -> String {
        match self.written {
            Written::Json => self.root.json(0),
            Written::Yaml => text.into(),
        }
    }
    /// The path and the value of what stands at a height of the pane.
    pub fn what_is_at(&self, y: f32) -> Option<(String, String)> {
        let n = self.rows[self.row_at(y)?].node;
        Some((self.path(n), self.value(n).scalar()))
    }

    pub fn fold_all(&mut self, open: bool) {
        for (i, n) in self.nodes.iter_mut().enumerate() {
            n.open = open || i == 0;
        }
        self.relist();
    }
    fn toggle(&mut self, n: usize) {
        self.nodes[n].open ^= true;
        self.relist();
    }
    fn show(&mut self, n: usize) {
        let mut p = n;
        let mut any = false;
        while p != 0 {
            p = self.nodes[p].parent;
            any |= !self.nodes[p].open;
            self.nodes[p].open = true;
        }
        if any {
            self.relist();
        }
    }
    pub fn filter(&self) -> &str {
        &self.filter
    }
    /// Dims what has neither a key nor a value with these letters, and opens what holds one that does.
    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.to_owned();
        self.drawn.clear();
        let q = text.trim().to_lowercase();
        (self.hits, self.dim) = (vec![], vec![]);
        if q.is_empty() {
            return;
        }
        let holds = |t: &str| t.to_lowercase().contains(&q);
        let n = self.nodes.len();
        let (mut hits, mut above) = (vec![false; n], vec![false; n]);
        for (i, x) in self.nodes.iter().enumerate() {
            // An object is found by the names of what it holds, too.
            let own = x.key.as_deref().is_some_and(holds) || (x.children == 0 && holds(x.text.trim_matches('"')));
            let named = !own && x.is == Is::Map && self.keys_of(i).any(holds);
            if own || named {
                hits[i] = true;
                let mut p = i;
                while p != 0 {
                    p = self.nodes[p].parent;
                    if std::mem::replace(&mut above[p], true) {
                        break;
                    }
                }
            }
        }
        self.dim = (0..n).map(|i| !hits[i] && !above[i]).collect();
        for (x, a) in self.nodes.iter_mut().zip(&above) {
            x.open |= *a;
        }
        self.hits = hits;
        self.relist();
        // The first one comes into view when none is.
        if self.size.1 > 0.0 {
            let (a, b) = (self.at, self.at + self.inner().h as f64);
            let seen = |r: &usize| self.tops[*r] >= a && self.tops[*r + 1] <= b;
            let all: Vec<usize> = (0..self.rows.len()).filter(|r| !self.rows[*r].close && self.hits[self.rows[*r].node]).collect();
            if !all.iter().any(seen) {
                if let Some(r) = all.first() {
                    self.at = self.tops[*r] - self.inner().h as f64 / 3.0;
                    self.clamp();
                }
            }
        }
    }
    fn keys_of(&self, n: usize) -> impl Iterator<Item = &str> {
        let end = self.nodes[n].end;
        std::iter::successors((n + 1 < end).then_some(n + 1), move |c| Some(self.nodes[*c].end).filter(|e| *e < end)).filter_map(|c| self.nodes[c].key.as_deref())
    }

    fn px(&self, v: f32) -> f32 {
        v * self.k * self.zoom
    }
    fn frame(&self) -> Rect {
        let m = (MARGIN * self.k * self.zoom).round();
        Rect::new(m, (2.0 * self.k).round(), (self.size.0 - 2.0 * m).max(0.0), (self.size.1 - m - (2.0 * self.k).round()).max(0.0))
    }
    fn inner(&self) -> Rect {
        let f = self.frame();
        let p = self.px(8.0).round();
        Rect::new(f.x + p, f.y + 1.0, (f.w - 2.0 * p).max(1.0), (f.h - 2.0).max(1.0))
    }
    fn cell(&self) -> f32 {
        with_page_text(|t| t.char_width(FontKind::Code, self.px(SIZE), 400))
    }
    /// The left edge of the text of a row, from the left of the view.
    fn indent(&self, depth: usize) -> f32 {
        self.px(5.6 + SIGN + STEP * depth as f32)
    }
    /// The words of a row and what they are.
    fn line(&self, r: Row) -> (String, Vec<(Range<usize>, Part)>) {
        let n = &self.nodes[r.node];
        let (mut text, mut parts) = (String::new(), vec![]);
        let mut add = |t: &str, p: Part| {
            parts.push((text.len()..text.len() + t.len(), p));
            text.push_str(t);
        };
        let (open, close) = if n.is == Is::List { ("[", "]") } else { ("{", "}") };
        if r.close {
            add(close, Part::Bracket);
            return (text, parts);
        }
        if let Some(k) = &n.key {
            // A number in brackets where the original has it so.
            if n.is != Is::Map && is_index(k) {
                add(&format!("[{k}]"), Part::Index);
            } else {
                add(k, Part::Key);
            }
            add(": ", Part::Sign);
        }
        if !matches!(n.is, Is::List | Is::Map) {
            add(&n.text, Part::Value(n.is));
            return (text, parts);
        }
        add(open, Part::Bracket);
        if !n.open {
            add("  ", Part::Plain);
            add(&if n.is == Is::List { quantity(n.children, "item", "items") } else { quantity(n.children, "prop", "props") }, Part::Badge);
            add("  ", Part::Plain);
            if !n.text.is_empty() {
                add(&n.text, Part::Names);
                add(" ", Part::Plain);
            }
            add(close, Part::Bracket);
        }
        (text, parts)
    }
    /// How many cells of the font fit beside the indent.
    fn room(&self, depth: usize) -> usize {
        // The buttons stand at the right of the row under the pointer.
        ((self.inner().w - self.indent(depth) - self.px(8.0)) / self.cell()).max(4.0) as usize
    }
    /// Which rows there are, and how high they are.
    fn relist(&mut self) {
        self.drawn.clear();
        self.selection = None;
        self.pressed = None;
        self.hover = None;
        let mut rows = vec![];
        let mut ends: Vec<usize> = vec![];
        let mut i = 0;
        while i < self.nodes.len() || !ends.is_empty() {
            while let Some(e) = ends.last().copied().filter(|e| self.nodes[*e].end <= i) {
                rows.push(Row { node: e, close: true, lines: 1 });
                ends.pop();
            }
            let Some(n) = self.nodes.get(i) else { continue };
            rows.push(Row { node: i, close: false, lines: 1 });
            if matches!(n.is, Is::List | Is::Map) {
                if n.open {
                    ends.push(i);
                } else {
                    i = n.end;
                    continue;
                }
            }
            i += 1;
        }
        self.rows = rows;
        self.measure();
    }
    fn measure(&mut self) {
        if self.size.0 > 0.0 {
            for i in 0..self.rows.len() {
                let r = self.rows[i];
                let n = &self.nodes[r.node];
                let most = self.room(n.depth);
                // Most rows are plainly short enough.
                let rough = n.key.as_ref().map_or(0, |k| k.len()) + n.text.len() + 30;
                self.rows[i].lines = if r.close || rough <= most { 1 } else { breaks(&self.line(r).0, most).len() };
            }
        }
        let (line, air) = (self.px(LINE).round() as f64, 2.0 * self.px(AIR).round() as f64);
        let mut y = 0.0;
        self.tops.clear();
        self.tops.push(0.0);
        for r in &self.rows {
            y += r.lines as f64 * line + air;
            self.tops.push(y);
        }
        self.clamp();
    }
    fn height(&self) -> f64 {
        // As much room below as above.
        self.tops.last().unwrap() + 2.0 * self.px(8.0).round() as f64
    }
    fn clamp(&mut self) {
        self.at = self.at.min(self.height() - self.inner().h as f64).max(0.0).round();
    }
    /// The top of a row in the pane.
    fn y_of(&self, row: usize) -> f32 {
        (self.inner().y as f64 + self.px(8.0).round() as f64 + self.tops[row] - self.at) as f32
    }
    fn row_at(&self, y: f32) -> Option<usize> {
        let i = self.inner();
        if y < i.y || y >= i.bottom() {
            return None;
        }
        let y = (y - i.y - self.px(8.0).round()) as f64 + self.at;
        let r = self.tops.partition_point(|t| *t <= y);
        (y >= 0.0 && r <= self.rows.len()).then(|| r - 1)
    }
    fn style(&self, node: usize, p: Part) -> SpanStyle {
        let d = &self.colors.data;
        let size = self.px(SIZE);
        let dim = self.dim.get(node).is_some_and(|d| *d);
        let s = |c: Color| SpanStyle::new(FontKind::Code, size, if dim { d.muted } else { c });
        match p {
            Part::Plain => s(self.colors.foreground),
            Part::Key => s(d.key).weight(500),
            Part::Index => s(d.muted),
            Part::Sign => s(d.sign),
            Part::Bracket => s(d.bracket).weight(600),
            Part::Badge => SpanStyle { size: self.px(11.52), ..s(d.muted) },
            Part::Names => SpanStyle { size: self.px(12.8), italic: true, ..s(d.muted) },
            Part::Value(Is::Text) => s(d.string),
            Part::Value(Is::Number) => s(d.number),
            Part::Value(Is::Bool) => s(d.word).weight(600),
            Part::Value(_) => SpanStyle { italic: true, ..s(d.null) },
        }
    }
    fn draw(&mut self, row: usize) -> Rc<Drawn> {
        if let Some(d) = self.drawn.get(&row) {
            return d.clone();
        }
        if self.drawn.len() > 2000 {
            self.drawn.clear();
        }
        let r = self.rows[row];
        let (text, parts) = self.line(r);
        let all = if r.lines == 1 { vec![0..text.len()] } else { breaks(&text, self.room(self.nodes[r.node].depth)) };
        let lines = all
            .into_iter()
            .map(|g| {
                let spans: Vec<Span> = parts
                    .iter()
                    .filter(|(p, _)| p.start < g.end && p.end > g.start)
                    .map(|(p, what)| Span { range: p.start.max(g.start) - g.start..p.end.min(g.end) - g.start, style: self.style(r.node, *what) })
                    .collect();
                let l = with_page_text(|t| t.paragraph(&text[g.clone()], self.style(r.node, Part::Plain), &spans, &[], None, Align::Start, LINE / SIZE));
                (g, Rc::new(l))
            })
            .collect();
        let d = Rc::new(Drawn { lines });
        self.drawn.insert(row, d.clone());
        d
    }
    /// The boxes of a part of the text of a row, in the pane.
    fn marks(&mut self, row: usize, g: Range<usize>) -> Vec<Rect> {
        let (x, y) = (self.inner().x + self.indent(self.nodes[self.rows[row].node].depth), self.y_of(row) + self.px(AIR).round());
        let line = self.px(LINE).round();
        let d = self.draw(row);
        let mut out = vec![];
        for (i, (at, l)) in d.lines.iter().enumerate() {
            let (a, b) = (g.start.max(at.start), g.end.min(at.end));
            if a < b {
                out.extend(boxes(l, a - at.start..b - at.start).into_iter().map(|b| Rect::new(x + b.x, y + i as f32 * line, b.w, line)));
            }
        }
        out
    }
    fn place(&mut self, x: f32, y: f32) -> Option<Place> {
        let i = self.inner();
        let y = y.min(i.bottom() - 1.0).max(i.y);
        let row = self.row_at(y).unwrap_or(if self.at > 0.0 || y > i.y + self.px(20.0) { self.rows.len() - 1 } else { 0 });
        let left = i.x + self.indent(self.nodes[self.rows[row].node].depth);
        let line = ((y - self.y_of(row) - self.px(AIR)) / self.px(LINE).round()).max(0.0) as usize;
        let d = self.draw(row);
        let (g, l) = &d.lines[line.min(d.lines.len() - 1)];
        Some(Place { row, at: g.start + hit(l, x - left, l.height() / 2.0).min(g.len()) })
    }
    fn chosen(&self, row: usize, length: usize) -> Option<Range<usize>> {
        let (a, b) = self.selection?;
        ((a.row..=b.row).contains(&row)).then_some(if row == a.row { a.at } else { 0 }..if row == b.row { b.at } else { length })
    }
    /// "Copy" and "Path" at the right end of a row.
    fn buttons(&self, row: usize) -> [Rect; 2] {
        let i = self.inner();
        let (w, h) = (self.px(40.0).round(), self.px(18.0).round());
        let y = (self.y_of(row) + (self.px(LINE) + 2.0 * self.px(AIR) - h) / 2.0).round();
        let right = i.right() - self.px(5.6).round();
        [Rect::new(right - 2.0 * w - self.px(4.0), y, w, h), Rect::new(right - w, y, w, h)]
    }
    fn button_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let row = self.row_at(y).filter(|r| !self.rows[*r].close)?;
        self.buttons(row).iter().position(|r| r.contains(x, y)).map(|b| (row, b))
    }
    fn show_found(&mut self) {
        let Some((n, _)) = self.found.get(self.current).cloned() else { return };
        self.show(n);
        let Some(row) = self.rows.iter().position(|r| r.node == n && !r.close) else { return };
        let (h, t) = (self.inner().h as f64, self.tops[row]);
        if t < self.at || self.tops[row + 1] > self.at + h {
            self.at = t - h / 3.0;
            self.clamp();
        }
    }
}

impl Viewer for Tree {
    fn resize(&mut self, width: u32, height: u32, k: f32, zoom: f32) {
        let new = (width as f32, height as f32);
        let same = (new.0, k, zoom) == (self.size.0, self.k, self.zoom);
        if same && new.1 == self.size.1 {
            return;
        }
        // The row at the top stays there.
        let top = self.tops.partition_point(|t| *t <= self.at).saturating_sub(1);
        let into = self.at - self.tops[top];
        (self.size, self.k, self.zoom) = (new, k, zoom);
        if !same {
            self.drawn.clear();
            self.measure();
            self.at = self.tops[top] + into;
        }
        self.clamp();
    }
    fn set_colors(&mut self, c: Colors) {
        self.colors = c;
        self.drawn.clear();
    }
    fn paint(&mut self, c: &mut Canvas) {
        self.changed = false;
        let _page = euklid_paint::as_page();
        let d = self.colors.data.clone();
        c.clear(d.background);
        let (frame, inner) = (self.frame(), self.inner());
        c.set_clip(Some(Rect::new(frame.x, inner.y, frame.w, inner.h)));
        let first = self.tops.partition_point(|t| *t <= self.at - self.px(8.0) as f64).saturating_sub(1);
        let line = 1.0f32.max(self.k.floor());
        let (high, air) = (self.px(LINE).round(), self.px(AIR).round());
        for row in first..self.rows.len() {
            let y = self.y_of(row);
            if y > inner.bottom() {
                break;
            }
            let r = self.rows[row];
            let (depth, node) = (self.nodes[r.node].depth, r.node);
            let bottom = self.y_of(row + 1);
            let edge = inner.x + self.px(STEP * depth as f32);
            let ground = if self.hover == Some(row) && !r.close {
                Some(d.hover)
            } else {
                self.hits.get(node).filter(|h| **h && !r.close).map(|_| d.code)
            };
            if let Some(g) = ground {
                c.fill_round_rect(Rect::new(edge, y, inner.right() - edge, bottom - y), 4.0 * self.k, g);
            }
            for level in 0..depth {
                let x = (inner.x + self.px(STEP * level as f32 + GUIDE)).round();
                c.fill_rect(Rect::new(x, y, line, bottom - y), d.guide);
            }
            let (text, parts) = self.line(r);
            if let Some(g) = parts.iter().find(|p| p.1 == Part::Badge) {
                for b in self.marks(row, g.0.clone()) {
                    let side = self.px(6.4);
                    c.fill_round_rect(Rect::new(b.x - side, b.y + self.px(2.5), b.w + 2.0 * side, b.h - self.px(5.0)), self.px(8.0), d.badge);
                }
            }
            for (at, g) in self.found.clone().iter().enumerate().skip(self.found.partition_point(|f| f.0 < node)) {
                if g.0 != node || r.close {
                    break;
                }
                for b in self.marks(row, g.1.clone()) {
                    c.fill_rect(b, Color { a: if at == self.current { 150 } else { 70 }, ..self.colors.accent });
                }
            }
            if let Some(g) = self.chosen(row, text.len()) {
                for b in self.marks(row, g) {
                    c.fill_rect(b, Color { a: 80, ..Color::rgb(40, 110, 220) });
                }
            }
            let x = inner.x + self.indent(depth);
            let shown = self.draw(row);
            for (i, (_, l)) in shown.lines.iter().enumerate() {
                draw_layout(c, l, x, y + air + i as f32 * high);
            }
            let middle = (x - self.px(SIGN / 2.0), y + air + high / 2.0);
            if !r.close {
                let n = &self.nodes[node];
                if matches!(n.is, Is::List | Is::Map) {
                    let s = self.px(1.5);
                    let mut p = tiny_skia::PathBuilder::new();
                    let points = [(-1.0, -2.0), (1.0, 0.0), (-1.0, 2.0)].map(|(a, b): (f32, f32)| if n.open { (middle.0 + b * s, middle.1 + a * s) } else { (middle.0 + a * s, middle.1 + b * s) });
                    p.move_to(points[0].0, points[0].1);
                    p.line_to(points[1].0, points[1].1);
                    p.line_to(points[2].0, points[2].1);
                    if let Some(p) = p.finish() {
                        c.stroke_path(&p, d.muted, &tiny_skia::Stroke { width: self.px(1.25), line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() });
                    }
                } else {
                    let r = self.px(1.1).max(1.0);
                    c.fill_round_rect(Rect::new(middle.0 - r, middle.1 - r, 2.0 * r, 2.0 * r), r, d.muted);
                }
            }
            if self.hover == Some(row) && !r.close {
                for (i, b) in self.buttons(row).into_iter().enumerate() {
                    let hot = self.hot == Some((row, i));
                    c.fill_round_rect(Rect::new(b.x - self.px(2.0), b.y - self.px(2.0), b.w + self.px(4.0), b.h + self.px(4.0)), 4.0 * self.k, ground.unwrap_or(d.background));
                    c.fill_round_rect(b, 4.0 * self.k, if hot { d.selected } else { d.control });
                    let s = SpanStyle::new(FontKind::Code, self.px(11.2), if hot { d.selected_text } else { d.control_text });
                    let l = with_page_text(|t| t.line(["Copy", "Path"][i], &[], s));
                    draw_layout(c, &l, b.x + (b.w - l.width()) / 2.0, b.y + ((b.h - l.height()) / 2.0).round());
                }
            }
        }
        c.set_clip(None);
        c.stroke_round_rect(frame, 6.0 * self.k, line, d.border);
    }
    fn extent(&self) -> Extent {
        let more = (self.height() - self.inner().h as f64).max(0.0);
        Extent { width: self.size.0 as f64, height: more + self.size.1 as f64, x: 0.0, y: self.at }
    }
    fn scroll_to(&mut self, _: f64, y: f64) {
        self.at = y;
        self.hover = None;
        self.clamp();
    }
    fn zoom(&mut self, _: f32, _: f32, _: f32) {}
    fn zoom_step(&mut self, _: bool) {}
    fn zoom_reset(&mut self) {}
    fn zooms_with_pages(&self) -> bool {
        true
    }
    fn press(&mut self, x: f32, y: f32, clicks: u32) {
        let from = self.place(x, y);
        self.selection = None;
        self.pressed = Some((x, y, from, false));
        let leaf = |t: &Self, p: &Place| t.nodes[t.rows[p.row].node].children == 0 && !matches!(t.nodes[t.rows[p.row].node].is, Is::List | Is::Map);
        if let Some(p) = from.filter(|p| clicks >= 2 && leaf(self, p)) {
            let text = self.line(self.rows[p.row]).0;
            let g = if clicks == 2 { word_around(&text, p.at.min(text.len())) } else { 0..text.len() };
            self.selection = (!g.is_empty()).then_some((Place { at: g.start, ..p }, Place { at: g.end, ..p }));
            self.pressed = None;
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        let far = 4.0 * self.k;
        let Some((px, py, from, moved)) = &mut self.pressed else { return };
        if !*moved && (x - *px).abs() + (y - *py).abs() < far {
            return;
        }
        *moved = true;
        let from = *from;
        let i = self.inner();
        if y < i.y || y > i.bottom() {
            let by = if y < i.y { y - i.y } else { y - i.bottom() };
            self.at += by as f64 / 2.0;
            self.clamp();
        }
        let to = self.place(x, y);
        self.selection = from.zip(to).filter(|(a, b)| a != b).map(|(a, b)| (a.min(b), a.max(b)));
    }
    fn release(&mut self, x: f32, y: f32) -> Option<Action> {
        let (_, _, _, moved) = self.pressed.take()?;
        if moved {
            return None;
        }
        if let Some((row, b)) = self.button_at(x, y) {
            let n = self.rows[row].node;
            return Some(Action::Copy(if b == 0 { self.value(n).scalar() } else { self.path(n) }));
        }
        let r = self.rows[self.row_at(y)?];
        if !r.close && matches!(self.nodes[r.node].is, Is::List | Is::Map) && x >= self.inner().x {
            // It stays where it is while what is below it moves.
            self.toggle(r.node);
        }
        None
    }
    fn pointer(&mut self, x: f32, y: f32) -> Pointer {
        let row = self.row_at(y).filter(|_| self.frame().contains(x, y) && self.pressed.is_none());
        let hot = row.and_then(|_| self.button_at(x, y));
        self.changed |= row != self.hover || hot != self.hot;
        (self.hover, self.hot) = (row, hot);
        let Some(r) = row.map(|r| self.rows[r]) else { return if self.pressed.is_some() { Pointer::Text } else { Pointer::Arrow } };
        match self.nodes[r.node].is {
            _ if hot.is_some() => Pointer::Hand,
            Is::List | Is::Map if !r.close => Pointer::Hand,
            Is::List | Is::Map => Pointer::Arrow,
            _ => Pointer::Text,
        }
    }
    fn leave(&mut self) {
        self.changed |= self.hover.is_some();
        (self.hover, self.hot) = (None, None);
    }
    fn restless(&mut self) -> bool {
        self.changed
    }
    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let least = (a.row..=b.row).map(|r| self.nodes[self.rows[r].node].depth).min()?;
        let one = |r: usize| {
            let t = self.line(self.rows[r]).0;
            let g = self.chosen(r, t.len()).unwrap_or(0..0);
            let pad = if r == a.row { 0 } else { self.nodes[self.rows[r].node].depth - least };
            "  ".repeat(pad) + t.get(g).unwrap_or("")
        };
        Some((a.row..=b.row).map(one).collect::<Vec<_>>().join("\n"))
    }
    fn select_all(&mut self) {
        let last = self.rows.len() - 1;
        self.selection = Some((Place { row: 0, at: 0 }, Place { row: last, at: self.line(self.rows[last]).0.len() }));
    }
    fn clear_selection(&mut self) -> bool {
        self.selection.take().is_some()
    }
    fn has_text(&self) -> bool {
        true
    }
    fn find(&mut self, f: Option<&Finder>) {
        let same = f.is_some_and(|f| self.finder.as_ref().is_some_and(|w| w.is(f)));
        self.finder = f.cloned();
        self.found.clear();
        self.current = 0;
        let Some(f) = f else { return self.origin.forget() };
        for n in 0..self.nodes.len() {
            // As an open one looks: its key and its value.
            let open = std::mem::replace(&mut self.nodes[n].open, true);
            let text = self.line(Row { node: n, close: false, lines: 1 }).0;
            self.nodes[n].open = open;
            self.found.extend(f.ranges(&text).into_iter().map(|g| (n, g)));
        }
        let from = if same { self.at } else { self.origin.of(self.at) };
        let top = self.rows.get(self.tops.partition_point(|t| *t <= from).saturating_sub(1)).map_or(0, |r| r.node);
        self.current = self.found.partition_point(|m| m.0 < top);
        if self.current == self.found.len() {
            self.current = 0;
        }
        if !same {
            self.show_found();
            self.origin.went(self.at);
        }
    }
    fn find_step(&mut self, forward: bool) {
        let n = self.found.len();
        if n > 0 {
            self.current = if forward { (self.current + 1) % n } else { (self.current + n - 1) % n };
            self.show_found();
            self.origin.forget();
        }
    }
    fn found(&self) -> (usize, usize) {
        (self.current, self.found.len())
    }
    fn facts(&self) -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "name: Đơn hàng\nversion: 3\nempty: null\nservers:\n  - host: a.example\n    port: 8080\n    tags: [web, api]\n  - host: b.example\n    port: 9090\nnested:\n  deep:\n    deeper: {x: 1}\n\"weird key\": \"a: b\"\n200: ok\n";

    fn tree(text: &str) -> Tree {
        let c = |v| Color::rgb(v, v, v);
        let data = crate::viewer::DataColors { background: c(255), hover: c(240), key: c(10), string: c(60), ..Default::default() };
        let mut t = Tree::new(text, Written::Yaml, Colors { surface: c(1), foreground: c(2), accent: c(3), error: c(4), light: c(250), dark: c(20), checker: (c(255), c(200)), data }).unwrap();
        t.resize(500, 700, 1.0, 1.0);
        t
    }
    fn paint(t: &mut Tree) -> Vec<u8> {
        let mut px = vec![0; 500 * 700 * 4];
        t.paint(&mut Canvas::new(&mut px, 500, 700));
        px
    }
    fn lines(t: &Tree) -> Vec<String> {
        t.rows.iter().map(|r| "  ".repeat(t.nodes[r.node].depth) + &t.line(*r).0).collect()
    }
    fn row(t: &Tree, start: &str) -> usize {
        lines(t).iter().position(|l| l.trim_start().starts_with(start)).unwrap()
    }

    #[test]
    fn it_reads_as_in_the_original() {
        let t = tree(TEXT);
        assert_eq!(t.about(), "7 properties");
        assert_eq!(
            lines(&t),
            [
                "{",
                "  name: \"Đơn hàng\"",
                "  version: 3",
                "  empty: null",
                "  servers: [",
                "    0: {  3 props  { host, port, tags } }",
                "    1: {  2 props  { host, port } }",
                "  ]",
                "  nested: {",
                "    deep: {  1 prop  { deeper } }",
                "  }",
                "  weird key: \"a: b\"",
                "  [200]: \"ok\"",
                "}",
            ]
        );
        assert_eq!(lines(&tree("[1, [], {}]")), ["[", "  [0]: 1", "  [1]: [", "  ]", "  2: {", "  }", "]"]);
        assert_eq!((tree("").about().as_str(), tree("x").about().as_str(), tree("- 1").about().as_str()), ("object", "string", "1 item"));
        assert!(Tree::new("a: [1", Written::Yaml, tree("a: 1").colors.clone()).is_err());
    }

    #[test]
    fn it_folds_and_copies() {
        let mut t = tree(TEXT);
        let first = paint(&mut t);
        let r = row(&t, "0: {");
        let y = t.y_of(r) + 10.0;
        assert_eq!(t.pointer(100.0, y), Pointer::Hand);
        assert!(t.restless());
        t.press(100.0, y, 1);
        assert!(t.release(100.0, y).is_none());
        assert_eq!(lines(&t)[r..r + 6], ["    0: {", "      host: \"a.example\"", "      port: 8080", "      tags: [  2 items  ]", "    }", "    1: {  2 props  { host, port } }"]);
        assert_ne!(paint(&mut t), first);
        let r = row(&t, "tags");
        let [copy, path] = t.buttons(r);
        for (b, want) in [(copy, "[\n  \"web\",\n  \"api\"\n]"), (path, "$.servers[0].tags")] {
            t.pointer(b.x + 3.0, b.y + 3.0);
            t.press(b.x + 3.0, b.y + 3.0, 1);
            assert!(matches!(t.release(b.x + 3.0, b.y + 3.0), Some(Action::Copy(s)) if s == want));
        }
        assert_eq!(t.what_is_at(t.y_of(row(&t, "weird")) + 5.0).unwrap(), ("$[\"weird key\"]".into(), "a: b".into()));
        t.fold_all(false);
        assert_eq!(t.rows.len(), 9);
        t.fold_all(true);
        assert!(lines(&t).contains(&"        x: 1".to_owned()));
    }

    #[test]
    fn a_filter_opens_and_dims() {
        let mut t = tree(TEXT);
        t.set_filter("  9090 ");
        let l = lines(&t);
        assert!(l.contains(&"      port: 9090".into()));
        // Only what holds one is opened.
        assert!(l.iter().any(|l| l.starts_with("    0: {  3 props")));
        let dim = |t: &Tree, s: &str| t.dim[t.rows[row(t, s)].node];
        assert!(dim(&t, "name") && !dim(&t, "servers") && !dim(&t, "port") && dim(&t, "0: {"));
        paint(&mut t);
        // The one that holds the key counts as well.
        t.set_filter("DEEPER");
        assert!(t.hits[t.rows[row(&t, "deep:")].node]);
        t.set_filter("");
        assert!(t.dim.is_empty());
    }

    #[test]
    fn long_values_wrap() {
        let long = "một hai ba bốn ".repeat(60);
        let mut t = tree(&format!("a: '{long}'\nb: {}\nc: 1", "x".repeat(500)));
        assert!(t.rows[1].lines > 10 && t.rows[2].lines > 5 && t.rows[3].lines == 1);
        let before = t.height();
        paint(&mut t);
        let d = t.draw(1);
        let right = t.inner().right() - t.inner().x - t.indent(1);
        assert!(d.lines.iter().all(|l| l.1.width() <= right));
        assert_eq!(d.lines.iter().map(|l| l.0.len()).sum::<usize>(), t.line(t.rows[1]).0.len());
        t.resize(900, 700, 1.0, 1.0);
        assert!(t.height() < before);
        assert_eq!(breaks("ab cd ef", 4), [0..3, 3..6, 6..8]);
        assert_eq!(breaks("日本語", 4), [0..6, 6..9]);
        assert_eq!(breaks("", 4), [0..0]);
    }

    #[test]
    fn text_is_chosen_and_found() {
        let mut t = tree(TEXT);
        let (a, b) = (row(&t, "name"), row(&t, "empty"));
        let x = t.inner().x + t.indent(1);
        let (ya, yb) = (t.y_of(a) + 10.0, t.y_of(b) + 10.0);
        t.press(x, ya, 1);
        t.drag(490.0, yb);
        t.release(490.0, yb);
        assert_eq!(t.selected_text().unwrap(), "name: \"Đơn hàng\"\nversion: 3\nempty: null");
        t.press(x + 2.0, ya, 2);
        assert_eq!(t.selected_text().unwrap(), "name");
        paint(&mut t);
        let f = Finder::new("9090", Default::default()).unwrap();
        t.find(Some(&f));
        assert_eq!(t.found(), (0, 1));
        assert!(lines(&t).contains(&"      port: 9090".into()));
        paint(&mut t);
        t.select_all();
        assert_eq!(t.selected_text().unwrap().lines().count(), t.rows.len());
    }

    #[test]
    fn a_new_text_keeps_the_folds_and_the_place() {
        let mut t = tree(TEXT);
        t.fold_all(true);
        t.toggle(t.rows[row(&t, "servers")].node);
        let mut n = Tree::new(&format!("first: 1\n{TEXT}"), Written::Yaml, t.colors.clone()).unwrap();
        n.stand_as(&t);
        assert!(lines(&n).iter().any(|l| l.starts_with("  servers: [  2 items")) && lines(&n).contains(&"        x: 1".to_owned()));
        assert!(paint(&mut n).iter().any(|b| *b != 0));
    }
}
