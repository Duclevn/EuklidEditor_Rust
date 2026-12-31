//! A table of values: CSV and TSV. The heading stays, the cells scroll under it and can be chosen and copied.
use crate::delimited::{self, Limits, Sheet};
use crate::page::boxes;
use crate::viewer::{Origin, Colors, Extent, Pointer, Viewer};
use euklid_core::find::Finder;
use euklid_paint::{draw_layout, with_page_text, Align, Canvas, Color, FontKind, Layout, Rect, SpanStyle};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

const ROW: f32 = 28.0;
const SIZE: f32 = 13.0;
/// Around the text of a cell, with its line.
const AROUND: f32 = 33.0;
const LEAST: f32 = 48.0;
const MOST: f32 = 320.0;
/// So many rows say how wide a column has to be.
const SAMPLE: usize = 2000;
/// A text of more letters shows in full under the pointer.
const LONG: usize = 24;
const TIP_AFTER: Duration = Duration::from_millis(700);
const MOST_COPIED: usize = 100_000;

/// A row (0 is the first under the heading) and a column.
type Spot = (usize, usize);

pub struct Grid {
    s: Sheet,
    summary: String,
    notice: String,
    colors: Colors,
    size: (f32, f32),
    k: f32,
    zoom: f32,
    /// The left edges of the columns and the right one of the last, in pixels.
    edges: Vec<f32>,
    top: f32,
    note: Option<Rc<Layout>>,
    at: (f64, f64),
    /// Where the choice began and where it ends; then what was chosen before with Ctrl.
    now: Option<(Spot, Spot)>,
    more: Vec<(Spot, Spot)>,
    /// Whole columns are chosen by the heading.
    by_heading: bool,
    held: bool,
    keys: (bool, bool),
    hover: Option<(Option<usize>, usize, Instant)>,
    tip_shown: bool,
    changed: bool,
    finder: Option<Finder>,
    origin: Origin,
    /// The heading is row 0 here.
    found: Vec<(usize, usize, Range<usize>)>,
    current: usize,
    texts: HashMap<(usize, usize), Rc<Layout>>,
}

fn one_line(t: &str) -> String {
    t.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ")
}

impl Grid {
    /// `None` finds the separator.
    pub fn new(text: &str, separator: Option<char>, colors: Colors) -> Self {
        let l = Limits::default();
        let s = delimited::parse(text, separator.unwrap_or_else(|| delimited::separator_of(text)), l);
        Self {
            summary: s.summary(),
            notice: s.notice(l),
            s,
            colors,
            size: (0.0, 0.0),
            k: 1.0,
            zoom: 1.0,
            edges: vec![],
            top: 0.0,
            note: None,
            at: (0.0, 0.0),
            now: None,
            more: vec![],
            by_heading: false,
            held: false,
            keys: (false, false),
            hover: None,
            tip_shown: false,
            changed: false,
            finder: None,
            origin: Origin::default(),
            found: vec![],
            current: 0,
            texts: HashMap::new(),
        }
    }
    /// Stands where an older one of the same file stood.
    pub fn stand_as(&mut self, old: &Self) {
        self.at = old.at;
        self.resize(old.size.0 as u32, old.size.1 as u32, old.k, old.zoom);
    }
    pub fn sheet(&self) -> &Sheet {
        &self.s
    }

    fn px(&self, v: f32) -> f32 {
        (v * self.k * self.zoom).round()
    }
    fn rows(&self) -> usize {
        self.s.rows.len().saturating_sub(1)
    }
    fn columns(&self) -> usize {
        self.edges.len().saturating_sub(1)
    }
    /// Row 0 is the heading.
    fn text(&self, row: usize, column: usize) -> String {
        match self.s.rows.get(row).and_then(|r| r.get(column)) {
            Some(t) => t.clone(),
            None if row == 0 => format!("Column {}", column + 1),
            None => String::new(),
        }
    }
    fn style(&self, head: bool, color: Color) -> SpanStyle {
        SpanStyle::new(FontKind::Ui, (SIZE * self.zoom).max(8.0) * self.k, color).weight(if head { 600 } else { 400 })
    }
    fn layout(&mut self) {
        self.texts.clear();
        let columns = self.s.columns();
        let mut longest: Vec<&str> = vec![""; columns];
        for r in self.s.rows.iter().take(SAMPLE).skip(1) {
            for (l, c) in longest.iter_mut().zip(r) {
                // Letters count, not bytes.
                if c.len() > l.len() || c.chars().count() > l.chars().count() {
                    *l = c;
                }
            }
        }
        let wide: Vec<String> = longest.iter().map(|t| one_line(&t.chars().take(200).collect::<String>())).collect();
        let style = self.style(true, Color::BLACK);
        let k = self.k * self.zoom;
        let measure = |t: &str| with_page_text(|e| e.line(t, &[], style)).width();
        let mut x = 0.0;
        let mut edges = vec![0.0];
        for (i, w) in wide.iter().enumerate() {
            let head = one_line(&self.text(0, i).chars().take(200).collect::<String>());
            x += (measure(w).max(measure(&head)) + AROUND * k).clamp(LEAST * k, MOST * k).ceil();
            edges.push(x);
        }
        self.edges = edges;
        let line = (style.size * 1.4).round();
        self.top = self.px(12.0) + line + self.px(8.0);
        self.note = None;
        if !self.notice.is_empty() {
            let room = (self.size.0 - 2.0 * self.px(16.0) - 2.0 * self.px(10.0)).max(40.0);
            let s = self.style(false, self.colors.data.warning[0]);
            let l = with_page_text(|e| e.paragraph(&self.notice, s, &[], &[], Some(room), Align::Start, 1.4));
            self.top += (l.height() + 2.0 * self.px(6.0) + self.px(8.0)).round();
            self.note = Some(Rc::new(l));
        }
    }
    /// The frame of the table in the pane.
    fn frame(&self) -> Rect {
        let m = self.px(16.0);
        Rect::new(m, self.top, (self.size.0 - 2.0 * m).max(0.0), (self.size.1 - self.top - m).max(0.0))
    }
    /// Where the cells are, without the line around them and the heading.
    fn inner(&self) -> Rect {
        let (f, h) = (self.frame(), self.px(ROW));
        Rect::new(f.x + 1.0, f.y + 1.0 + h, (f.w - 2.0).max(0.0), (f.h - 2.0 - h).max(0.0))
    }
    fn clamp(&mut self) {
        let i = self.inner();
        let (w, h) = (*self.edges.last().unwrap_or(&0.0), self.rows() as f64 * self.px(ROW) as f64);
        self.at.0 = self.at.0.min((w - i.w) as f64).max(0.0).round();
        self.at.1 = self.at.1.min(h - i.h as f64).max(0.0).round();
    }
    fn column_at(&self, x: f32) -> usize {
        let x = x - self.inner().x + self.at.0 as f32;
        self.edges.partition_point(|e| *e <= x).clamp(1, self.columns().max(1)) - 1
    }
    fn row_at(&self, y: f32) -> usize {
        let y = (y - self.inner().y) as f64 + self.at.1;
        ((y / self.px(ROW) as f64).max(0.0) as usize).min(self.rows().saturating_sub(1))
    }
    /// The cell under a point: `None` for the row is the heading.
    fn cell_at(&self, x: f32, y: f32) -> Option<(Option<usize>, usize)> {
        let i = self.inner();
        let right = i.x + (self.edges.last().unwrap_or(&0.0) - self.at.0 as f32).min(i.w);
        if self.columns() == 0 || x < i.x || x >= right || y < i.y - self.px(ROW) || y >= i.bottom() {
            return None;
        }
        if y < i.y {
            return Some((None, self.column_at(x)));
        }
        let below = (y - i.y) as f64 + self.at.1 >= self.rows() as f64 * self.px(ROW) as f64;
        (!below).then(|| (Some(self.row_at(y)), self.column_at(x)))
    }
    fn is_chosen(&self, r: usize, c: usize) -> bool {
        let holds = |(a, b): &(Spot, Spot)| (a.0.min(b.0)..=a.0.max(b.0)).contains(&r) && (a.1.min(b.1)..=a.1.max(b.1)).contains(&c);
        self.now.as_ref().is_some_and(holds) || self.more.iter().any(holds)
    }
    /// Scrolls until the cell is in the view.
    fn reveal(&mut self, r: usize, c: usize) {
        // Without a size the columns have none either.
        if self.edges.len() < c + 2 {
            return;
        }
        let (i, h) = (self.inner(), self.px(ROW) as f64);
        let y = r as f64 * h;
        self.at.1 = self.at.1.min(y).max(y + h - i.h as f64);
        let (a, b) = (self.edges[c] as f64, self.edges[c + 1] as f64);
        self.at.0 = self.at.0.max(b - i.w as f64).min(a);
        self.clamp();
    }
    fn select(&mut self, to: Spot, keep: bool) {
        self.now = Some((if keep { self.now.map_or(to, |n| n.0) } else { to }, to));
        if !keep {
            self.more.clear();
        }
        self.by_heading = false;
        self.reveal(to.0, to.1);
    }
    fn cell_layout(&mut self, row: usize, column: usize, chosen: bool) -> Rc<Layout> {
        let key = (row, column * 2 + chosen as usize);
        if let Some(l) = self.texts.get(&key) {
            return l.clone();
        }
        if self.texts.len() > 6000 {
            self.texts.clear();
        }
        let color = if chosen { self.colors.data.selected_text } else { self.colors.foreground };
        let style = self.style(row == 0, color);
        let k = self.k * self.zoom;
        let room = self.edges[column + 1] - self.edges[column] - (AROUND - 8.0) * k;
        // More letters than this never fit.
        let text = one_line(&self.text(row, column).chars().take(400).collect::<String>());
        let mut l = with_page_text(|e| e.line(&text, &[], style));
        if l.width() > room + 0.5 {
            let dots = with_page_text(|e| e.line("…", &[], style)).width();
            let mut cut = crate::page::hit(&l, (room - dots).max(0.0), l.height() / 2.0);
            loop {
                let t = format!("{}…", text[..cut].trim_end());
                l = with_page_text(|e| e.line(&t, &[], style));
                if l.width() <= room + 0.5 || cut == 0 {
                    break;
                }
                cut = text.floor_char_boundary(cut - 1);
            }
        }
        let l = Rc::new(l);
        self.texts.insert(key, l.clone());
        l
    }
    fn paint_cell(&mut self, c: &mut Canvas, r: Rect, row: usize, column: usize, chosen: bool) {
        let l = self.cell_layout(row, column, chosen);
        let (x, y) = (r.x + self.px(12.0), r.y + ((r.h - 1.0 - l.height()) / 2.0).round());
        for (n, (fr, fc, g)) in self.found.iter().enumerate().skip(self.found.partition_point(|f| (f.0, f.1) < (row, column))) {
            if (*fr, *fc) != (row, column) {
                break;
            }
            let marks = Color { a: if n == self.current { 150 } else { 70 }, ..self.colors.accent };
            for b in boxes(&l, g.clone()) {
                c.fill_rect(Rect::new(x + b.x, y + b.y, b.w.min(r.right() - x - b.x), b.h), marks);
            }
        }
        draw_layout(c, &l, x, y);
    }
    fn paint_tip(&mut self, c: &mut Canvas) {
        self.tip_shown = false;
        let Some((row, column, since)) = self.hover.filter(|h| h.2.elapsed() >= TIP_AFTER) else { return };
        let _ = since;
        let row = row.map_or(0, |r| r + 1);
        let text = self.text(row, column);
        if text.encode_utf16().count() <= LONG {
            return;
        }
        self.tip_shown = true;
        let text: String = text.chars().take(1500).collect();
        let k = self.k;
        let l = with_page_text(|e| e.paragraph(&text, SpanStyle::new(FontKind::Ui, 12.0 * k, self.colors.data.control_text), &[], &[], Some((self.size.0 - 40.0 * k).clamp(80.0 * k, 480.0 * k)), Align::Start, 1.4));
        let (w, h) = (l.width() + 16.0 * k, (l.height() + 10.0 * k).min(self.size.1 - 8.0 * k));
        let i = self.inner();
        let y = if row == 0 { i.y } else { i.y + (row as f64 * self.px(ROW) as f64 - self.at.1) as f32 };
        let x = (i.x + self.edges[column] - self.at.0 as f32 + self.px(8.0)).min(self.size.0 - w - 4.0).max(4.0).round();
        let y = if y + h + 4.0 > self.size.1 { (y - self.px(ROW) - h).max(4.0) } else { y + 2.0 }.round();
        let r = Rect::new(x, y, w.round(), h.round());
        c.fill_round_rect(r, 4.0 * k, self.colors.data.control);
        c.stroke_round_rect(r, 4.0 * k, k.max(1.0), self.colors.data.border);
        c.set_clip(Some(r));
        draw_layout(c, &l, r.x + 8.0 * k, r.y + 5.0 * k);
        c.set_clip(None);
    }
    fn show_found(&mut self) {
        if let Some((r, c, _)) = self.found.get(self.current).cloned() {
            self.reveal(r.saturating_sub(1), c);
        }
    }
}

impl Viewer for Grid {
    fn resize(&mut self, width: u32, height: u32, k: f32, zoom: f32) {
        let new = (width as f32, height as f32);
        if (new, k, zoom) == (self.size, self.k, self.zoom) && !self.edges.is_empty() {
            return;
        }
        let by = k * zoom / (self.k * self.zoom);
        let again = by != 1.0 || self.edges.is_empty() || (new.0 != self.size.0 && !self.notice.is_empty());
        (self.size, self.k, self.zoom) = (new, k, zoom);
        if again {
            // The same cells stay at the top left.
            self.at = (self.at.0 * by as f64, self.at.1 * by as f64);
            self.layout();
        }
        self.clamp();
    }
    fn set_colors(&mut self, c: Colors) {
        self.colors = c;
        self.texts.clear();
        self.edges.clear();
    }
    fn paint(&mut self, c: &mut Canvas) {
        self.changed = false;
        let _page = euklid_paint::as_page();
        let d = self.colors.data.clone();
        c.clear(d.background);
        if self.edges.is_empty() {
            self.layout();
        }
        let l = with_page_text(|e| e.line(&self.summary, &[], self.style(false, d.muted)));
        draw_layout(c, &l, self.px(16.0), self.px(12.0));
        if let Some(n) = self.note.clone() {
            let h = n.height() + 2.0 * self.px(6.0);
            let r = Rect::new(self.px(16.0), self.top - self.px(8.0) - h, self.size.0 - 2.0 * self.px(16.0), h);
            c.fill_round_rect(r, 4.0 * self.k, d.warning[1]);
            c.stroke_round_rect(r, 4.0 * self.k, self.k.max(1.0), d.warning[2]);
            draw_layout(c, &n, r.x + self.px(10.0), r.y + self.px(6.0));
        }
        let (frame, inner, h) = (self.frame(), self.inner(), self.px(ROW));
        if self.columns() == 0 || inner.w <= 0.0 || inner.h <= 0.0 {
            return;
        }
        let line = 1.0f32.max(self.k.floor());
        let columns = (self.column_at(inner.x), self.column_at(inner.right() - 1.0));
        c.set_clip(Some(inner));
        if self.rows() > 0 {
            for r in self.row_at(inner.y)..=self.row_at(inner.bottom() - 1.0) {
                let y = inner.y + (r as f64 * h as f64 - self.at.1) as f32;
                for n in columns.0..=columns.1 {
                    let x = inner.x + self.edges[n] - self.at.0 as f32;
                    let cell = Rect::new(x, y, self.edges[n + 1] - self.edges[n], h);
                    let chosen = self.is_chosen(r, n);
                    c.set_clip(Some(inner));
                    if chosen {
                        c.fill_rect(cell, d.selected);
                    }
                    c.fill_rect(Rect::new(cell.right() - line, y, line, h), d.border);
                    c.fill_rect(Rect::new(x, y + h - line, cell.w, line), d.border);
                    if self.now.is_some_and(|s| s.1 == (r, n)) {
                        c.stroke_rect(Rect::new(x, y, cell.w - line, h - line), line, d.focus);
                    }
                    self.paint_cell(c, cell, r + 1, n, chosen);
                }
            }
        }
        let head = Rect::new(inner.x, frame.y + 1.0, inner.w, h);
        c.set_clip(Some(head));
        c.fill_rect(head, d.subtle);
        for n in columns.0..=columns.1 {
            let x = inner.x + self.edges[n] - self.at.0 as f32;
            let cell = Rect::new(x, head.y, self.edges[n + 1] - self.edges[n], h);
            c.fill_rect(Rect::new(cell.right() - line, head.y, line, h), d.border);
            c.fill_rect(Rect::new(x, head.bottom() - line, cell.w, line), d.border);
            self.paint_cell(c, cell, 0, n, false);
        }
        c.set_clip(None);
        // The corners are round: what the cells painted there goes.
        c.stroke_round_rect(frame, 6.0 * self.k, line, d.border);
        self.paint_tip(c);
    }
    fn again(&self) -> Option<Duration> {
        let h = self.hover.filter(|_| !self.tip_shown)?;
        (self.text(h.0.map_or(0, |r| r + 1), h.1).encode_utf16().count() > LONG).then(|| TIP_AFTER.saturating_sub(h.2.elapsed()) + Duration::from_millis(5))
    }
    fn extent(&self) -> Extent {
        let i = self.inner();
        let more = |full: f64, room: f32, pane: f32| (full - room as f64).max(0.0) + pane as f64;
        Extent {
            width: more(*self.edges.last().unwrap_or(&0.0) as f64, i.w, self.size.0),
            height: more(self.rows() as f64 * self.px(ROW) as f64, i.h, self.size.1),
            x: self.at.0,
            y: self.at.1,
        }
    }
    fn scroll_to(&mut self, x: f64, y: f64) {
        self.at = (x, y);
        self.hover = None;
        self.clamp();
    }
    // The pane's own zoom does it.
    fn zoom(&mut self, _: f32, _: f32, _: f32) {}
    fn zoom_step(&mut self, _: bool) {}
    fn zoom_reset(&mut self) {}
    fn zooms_with_pages(&self) -> bool {
        true
    }
    fn hold(&mut self, shift: bool, ctrl: bool) {
        self.keys = (shift, ctrl);
    }
    fn press(&mut self, x: f32, y: f32, _clicks: u32) {
        self.hover = None;
        let (shift, ctrl) = self.keys;
        let Some((row, column)) = self.cell_at(x, y) else {
            if !shift && !ctrl {
                self.clear_selection();
            }
            return;
        };
        self.held = true;
        if ctrl && !shift {
            self.more.extend(self.now.take());
        } else if !ctrl {
            self.more.clear();
        }
        let from = self.now.filter(|_| shift);
        match row {
            Some(r) => {
                self.by_heading = false;
                // What was chosen by itself goes again.
                let own = self.more.iter().position(|(a, b)| a == b && *a == (r, column));
                if let Some(i) = own.filter(|_| ctrl && !shift) {
                    self.more.remove(i);
                    self.held = false;
                    self.now = self.more.pop();
                    return;
                }
                self.now = Some((from.map_or((r, column), |f| f.0), (r, column)));
            }
            None if self.rows() > 0 => {
                self.by_heading = true;
                self.now = Some(((0, from.map_or(column, |f| f.0 .1)), (self.rows() - 1, column)));
            }
            None => {}
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        let Some((from, _)) = self.now.filter(|_| self.held) else { return };
        let i = self.inner();
        let step = self.px(ROW) as f64;
        if !self.by_heading {
            self.at.1 += if y < i.y { -step } else if y > i.bottom() { step } else { 0.0 };
        }
        self.at.0 += if x < i.x { -step } else if x > i.right() { step } else { 0.0 };
        self.clamp();
        let row = if self.by_heading { self.rows() - 1 } else { self.row_at(y.min(i.bottom() - 1.0).max(i.y)) };
        self.now = Some((from, (row, self.column_at(x.min(i.right() - 1.0).max(i.x)))));
    }
    fn release(&mut self, _: f32, _: f32) -> Option<crate::Action> {
        self.held = false;
        None
    }
    fn pointer(&mut self, x: f32, y: f32) -> Pointer {
        let cell = self.cell_at(x, y).filter(|_| !self.held);
        if cell != self.hover.map(|h| (h.0, h.1)) {
            self.changed |= self.tip_shown || cell.is_some_and(|(r, c)| self.text(r.map_or(0, |r| r + 1), c).encode_utf16().count() > LONG);
            self.hover = cell.map(|(r, c)| (r, c, Instant::now()));
        }
        Pointer::Arrow
    }
    fn leave(&mut self) {
        self.changed |= self.tip_shown;
        self.hover = None;
    }
    fn restless(&mut self) -> bool {
        self.changed
    }
    fn key(&mut self, name: &str) -> bool {
        if self.rows() == 0 || self.columns() == 0 {
            return false;
        }
        let (shift, name) = name.strip_prefix("Shift+").map_or((false, name), |n| (true, n));
        let (ctrl, name) = name.strip_prefix("Ctrl+").map_or((false, name), |n| (true, n));
        let (shift, name) = if !shift { name.strip_prefix("Shift+").map_or((false, name), |n| (true, n)) } else { (shift, name) };
        let Some((r, c)) = self.now.map(|n| n.1) else {
            let known = ["Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown"].contains(&name);
            if known {
                self.select((self.row_at(self.inner().y), self.column_at(self.inner().x)), false);
            }
            return known;
        };
        let (last, wide) = (self.rows() - 1, self.columns() - 1);
        let page = ((self.inner().h / self.px(ROW)) as usize).max(1);
        let to = match name {
            "Up" if ctrl => (0, c),
            "Down" if ctrl => (last, c),
            "Left" if ctrl => (r, 0),
            "Right" if ctrl => (r, wide),
            "Up" => (r.saturating_sub(1), c),
            "Down" => ((r + 1).min(last), c),
            "Left" => (r, c.saturating_sub(1)),
            "Right" => (r, (c + 1).min(wide)),
            "Home" if ctrl => (0, 0),
            "End" if ctrl => (last, wide),
            "Home" => (r, 0),
            "End" => (r, wide),
            "PageUp" => (r.saturating_sub(page), c),
            "PageDown" => ((r + page).min(last), c),
            _ => return false,
        };
        self.select(to, shift);
        true
    }
    /// The cells between tabs, a row to a line; what is not chosen in between stays empty.
    fn selected_text(&self) -> Option<String> {
        let now = self.now?;
        let all = || self.more.iter().chain([&now]).flat_map(|(a, b)| [a, b]);
        let bounds = |of: fn(&Spot) -> usize| all().map(of).min().unwrap()..=all().map(of).max().unwrap();
        let (rows, columns) = (bounds(|s| s.0), bounds(|s| s.1));
        let line = |r: usize| columns.clone().map(|c| if self.is_chosen(r, c) { self.s.rows[r + 1].get(c).cloned().unwrap_or_default() } else { String::new() }).collect::<Vec<_>>().join("\t");
        Some(rows.take(MOST_COPIED).map(line).collect::<Vec<_>>().join("\n"))
    }
    fn select_all(&mut self) {
        if self.rows() > 0 && self.columns() > 0 {
            self.more.clear();
            self.now = Some(((0, 0), (self.rows() - 1, self.columns() - 1)));
        }
    }
    fn clear_selection(&mut self) -> bool {
        self.more.clear();
        self.now.take().is_some()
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
        for (r, row) in self.s.rows.iter().enumerate() {
            for (c, t) in row.iter().enumerate() {
                self.found.extend(f.ranges(&one_line(t)).into_iter().map(|g| (r, c, g)));
            }
        }
        // The first one from the view on.
        let from = if same { self.at.1 } else { self.origin.of(self.at.1) };
        let top = (from / self.px(ROW).max(1.0) as f64) as usize + 1;
        self.current = self.found.partition_point(|m| m.0 < top);
        if self.current == self.found.len() {
            self.current = 0;
        }
        if !same {
            self.show_found();
            self.origin.went(self.at.1);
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

    fn grid(text: &str) -> Grid {
        let c = |v| Color::rgb(v, v, v);
        let data = crate::viewer::DataColors { background: c(255), selected: Color::rgb(0, 0, 200), subtle: c(230), border: c(180), ..Default::default() };
        let mut g = Grid::new(text, None, Colors { surface: c(1), foreground: c(2), accent: c(3), error: c(4), light: c(250), dark: c(20), checker: (c(255), c(200)), data });
        g.resize(400, 300, 1.0, 1.0);
        g
    }
    fn paint(g: &mut Grid) -> Vec<u8> {
        let mut px = vec![0; 400 * 300 * 4];
        g.paint(&mut Canvas::new(&mut px, 400, 300));
        px
    }

    #[test]
    fn a_table_is_read_chosen_and_copied() {
        let mut g = grid("Mã;Tên;Giá\n1;\"Bàn, gỗ\";1200000\n2;Ghế;350000\n3;\"Đèn \"\"LED\"\"\";99000\n");
        assert_eq!(g.summary, "3 rows × 3 columns · semicolon-separated");
        let before = paint(&mut g);
        let i = g.inner();
        g.press(i.x + 5.0, i.y + 5.0, 1);
        g.drag(i.x + g.edges[1] + 5.0, i.y + ROW + 5.0);
        g.release(0.0, 0.0);
        assert_eq!(g.selected_text().unwrap(), "1\tBàn, gỗ\n2\tGhế");
        assert_ne!(paint(&mut g), before);
        // Shift goes on from where it began, Ctrl adds.
        g.hold(true, false);
        g.press(i.x + g.edges[2] + 5.0, i.y + 2.0 * ROW + 5.0, 1);
        assert_eq!(g.selected_text().unwrap(), "1\tBàn, gỗ\t1200000\n2\tGhế\t350000\n3\tĐèn \"LED\"\t99000");
        g.hold(false, false);
        g.press(i.x + 5.0, i.y + 5.0, 1);
        g.hold(false, true);
        g.press(i.x + g.edges[1] + 5.0, i.y + 2.0 * ROW + 5.0, 1);
        assert_eq!(g.selected_text().unwrap(), "1\t\n\t\n\tĐèn \"LED\"");
        // Once more with Ctrl takes it away again.
        g.press(i.x + 5.0, i.y + 5.0, 1);
        assert_eq!(g.selected_text().unwrap(), "Đèn \"LED\"");
        // The heading chooses its column.
        g.hold(false, false);
        g.press(i.x + g.edges[2] + 5.0, i.y - 5.0, 1);
        assert_eq!(g.selected_text().unwrap(), "1200000\n350000\n99000");
        g.press(395.0, 295.0, 1);
        assert_eq!(g.selected_text(), None);
    }

    #[test]
    fn keys_walk_and_the_view_follows() {
        let mut t = String::from("a,b\n");
        for i in 0..500 {
            t += &format!("{i},{}\n", i * i);
        }
        let mut g = grid(&t);
        assert!(g.key("Down"));
        assert_eq!(g.now.unwrap().1, (0, 0));
        assert!(g.key("Down") && g.key("Right") && g.key("Shift+Down"));
        assert_eq!(g.selected_text().unwrap(), "1\n4");
        assert!(g.key("Ctrl+End"));
        assert_eq!(g.now.unwrap().1, (499, 1));
        let e = g.extent();
        assert_eq!(e.y, e.height - 300.0);
        assert!(g.key("Ctrl+Home") && !g.key("Esc") && !g.key("a"));
        assert_eq!(g.extent().y, 0.0);
        g.select_all();
        assert_eq!(g.selected_text().unwrap().lines().count(), 500);
    }

    #[test]
    fn found_cells_come_into_view() {
        let mut t = String::from("name;x\n");
        for i in 0..300 {
            t += &format!("row {i};y\n");
        }
        let mut g = grid(&t);
        let f = Finder::new("row 25", Default::default()).unwrap();
        g.find(Some(&f));
        assert_eq!(g.found(), (0, 11));
        paint(&mut g);
        g.find_step(true);
        let i = g.inner();
        let y = 250.0 * ROW as f64 - g.extent().y;
        assert!(y >= 0.0 && y + ROW as f64 <= i.h as f64);
        g.find(None);
        assert_eq!(g.found(), (0, 0));
    }

    #[test]
    fn odd_tables() {
        for t in ["", "\n\n", "only", ";;;\n;;;", "a,b\n1\n1,2,3,4\n", "\"", "x\n\"line\nbreak\"\n"] {
            let mut g = grid(t);
            paint(&mut g);
            for k in ["Down", "Right", "PageDown", "Shift+Up", "Ctrl+End"] {
                g.key(k);
            }
            g.press(30.0, 60.0, 1);
            g.drag(900.0, 900.0);
            g.release(0.0, 0.0);
            g.select_all();
            g.selected_text();
            g.resize(40, 40, 2.0, 3.0);
            g.paint(&mut Canvas::new(&mut vec![0; 40 * 40 * 4], 40, 40));
        }
        // What the heading does not name has a number.
        assert_eq!(grid("a,b\n1,2,3").text(0, 2), "Column 3");
    }
}
