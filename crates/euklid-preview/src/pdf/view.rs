//! A PDF as a column of pages.
use super::{Document, Target, Words};
use crate::draw::Picture;
use crate::viewer::{Origin, line_around, word_around, Colors, Extent, Pointer, Viewer, Wake};
use crate::Action;
use euklid_core::find::Finder;
use euklid_paint::{with_page_text, Canvas, Color, FontKind, Rect, SpanStyle};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const MARGIN: f32 = 12.0;
const GAP: f32 = 10.0;
/// A page of fewer pixels is painted whole; of a larger one only what is near the view.
const WHOLE: u64 = 6_000_000;
const MOST: u64 = 24_000_000;
const CHIP: Duration = Duration::from_millis(1400);

/// A page at a width, and the part of it that is wanted: left, top, width, height.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Job {
    page: usize,
    width: u32,
    scale: f32,
    part: [u32; 4],
}
impl Job {
    fn holds(&self, o: &[u32; 4]) -> bool {
        let p = &self.part;
        p[0] <= o[0] && p[1] <= o[1] && p[0] + p[2] >= o[0] + o[2] && p[1] + p[3] >= o[1] + o[3]
    }
}
#[derive(Default)]
struct Board {
    /// The most wanted first. Each paint writes it anew, so pages scrolled past drop out.
    wanted: Vec<Job>,
    busy: Vec<Job>,
    done: Vec<(Job, Option<Picture>)>,
    closed: bool,
}
struct Painters(Arc<(Mutex<Board>, Condvar)>);

impl Painters {
    fn new(d: &Arc<Document>, wake: &Wake) -> Self {
        let board: Arc<(Mutex<Board>, Condvar)> = Default::default();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).clamp(1, 3);
        for _ in 0..threads {
            let (board, d, wake) = (board.clone(), d.clone(), wake.clone());
            std::thread::spawn(move || loop {
                let job = {
                    let mut b = board.0.lock().unwrap();
                    loop {
                        if b.closed {
                            return;
                        }
                        if !b.wanted.is_empty() {
                            break;
                        }
                        b = board.1.wait(b).unwrap();
                    }
                    let j = b.wanted.remove(0);
                    b.busy.push(j);
                    j
                };
                let [x, y, w, h] = job.part;
                let picture = d.paint(job.page, job.scale, x, y, w, h);
                {
                    let mut b = board.0.lock().unwrap();
                    b.busy.retain(|j| *j != job);
                    b.done.push((job, picture));
                }
                wake();
                // For the mouse, which will ask soon.
                d.words(job.page);
            });
        }
        Self(board)
    }
}
impl Drop for Painters {
    fn drop(&mut self) {
        self.0 .0.lock().unwrap().closed = true;
        self.0 .1.notify_all();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Place {
    page: usize,
    at: usize,
}
struct Press {
    x: f32,
    y: f32,
    from: Option<Place>,
    moved: bool,
}

pub struct PdfView {
    d: Arc<Document>,
    painters: Painters,
    bands: HashMap<usize, (Job, Option<Picture>)>,
    colors: Colors,
    wake: Wake,
    size: (f32, f32),
    k: f32,
    all_zoom: f32,
    own_zoom: f32,
    /// Pixels per CSS pixel of the page.
    scale: f32,
    widest: f32,
    tallest: f32,
    tops: Vec<f64>,
    total: (f64, f64),
    at: (f64, f64),
    selection: Option<(Place, Place)>,
    pressed: Option<Press>,
    finder: Option<Finder>,
    origin: Origin,
    found: Vec<(usize, Range<usize>)>,
    current: usize,
    /// How many pages had been read when it was looked for last.
    looked: usize,
    chip: Option<Instant>,
}

impl PdfView {
    pub fn new(d: Arc<Document>, colors: Colors, wake: Wake) -> Self {
        Self {
            painters: Painters::new(&d, &wake),
            bands: HashMap::new(),
            colors,
            wake,
            size: (0.0, 0.0),
            k: 1.0,
            all_zoom: 1.0,
            own_zoom: 1.0,
            scale: 1.0,
            widest: d.pages.iter().map(|p| p.0).fold(1.0, f32::max),
            tallest: d.pages.iter().map(|p| p.1).fold(1.0, f32::max),
            tops: vec![],
            total: (0.0, 0.0),
            at: (0.0, 0.0),
            selection: None,
            pressed: None,
            finder: None,
            origin: Origin::default(),
            found: vec![],
            current: 0,
            looked: 0,
            chip: Some(Instant::now() + CHIP),
            d,
        }
    }

    /// Takes the place and the zoom of a view of the same file before it changed.
    pub fn stand_as(&mut self, o: &Self) {
        (self.size, self.k, self.all_zoom, self.own_zoom) = (o.size, o.k, o.all_zoom, o.own_zoom);
        self.relayout(0.0, 0.0);
        self.at = o.at;
        self.clamp();
    }

    /// Lays the pages out. What stands at a point of the view stays there.
    fn relayout(&mut self, x: f32, y: f32) {
        let (x, y) = (x as f64, y as f64);
        let keep = (!self.tops.is_empty()).then(|| {
            let page = self.page_at(self.at.1 + y);
            let s = self.scale as f64;
            (page, (self.at.1 + y - self.tops[page]) / s, (self.at.0 + x - self.total.0 / 2.0) / s)
        });
        let (m, gap) = ((MARGIN * self.k).round(), (GAP * self.k).round() as f64);
        let fit = ((self.size.0 - 2.0 * m) / self.widest).max(0.02);
        self.scale = (fit * self.all_zoom * self.own_zoom).min(60_000.0 / self.widest.max(self.tallest));
        let s = self.scale;
        let mut top = m as f64;
        self.tops.clear();
        for p in &self.d.pages {
            self.tops.push(top);
            top += (p.1 * s).round() as f64 + gap;
        }
        self.total = (((self.widest * s + 2.0 * m).round() as f64).max(self.size.0 as f64), top - gap + m as f64);
        if let Some((page, down, across)) = keep {
            self.at = (across * s as f64 + self.total.0 / 2.0 - x, self.tops[page] + down * s as f64 - y);
        }
        self.clamp();
    }
    fn clamp(&mut self) {
        self.at.0 = self.at.0.min(self.total.0 - self.size.0 as f64).max(0.0).round();
        self.at.1 = self.at.1.min(self.total.1 - self.size.1 as f64).max(0.0).round();
    }
    fn show_chip(&mut self) {
        self.chip = Some(Instant::now() + CHIP);
    }
    fn page_at(&self, y: f64) -> usize {
        self.tops.partition_point(|t| *t <= y).saturating_sub(1)
    }
    /// Where a page stands in the view.
    fn page_rect(&self, page: usize) -> Rect {
        let (w, h) = self.d.pages[page];
        let w = (w * self.scale).round();
        Rect::new((((self.total.0 - w as f64) / 2.0).round() - self.at.0) as f32, (self.tops[page] - self.at.1) as f32, w, (h * self.scale).round())
    }
    fn on_page(&self, page: usize, r: &[f32; 4]) -> Rect {
        let (p, s) = (self.page_rect(page), self.scale);
        Rect::new(p.x + r[0] * s, p.y + r[1] * s, (r[2] - r[0]) * s, (r[3] - r[1]) * s)
    }
    fn go_to(&mut self, page: usize, down: f32) {
        self.at.1 = self.tops[page] + (down * self.scale) as f64 - (MARGIN * self.k) as f64;
        self.clamp();
        self.show_chip();
    }

    /// The page under a point, and the point on it.
    fn point(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        if self.tops.is_empty() {
            return None;
        }
        let page = self.page_at(self.at.1 + y as f64);
        let r = self.page_rect(page);
        r.contains(x, y).then(|| (page, (x - r.x) / self.scale, (y - r.y) / self.scale))
    }
    fn link(&self, x: f32, y: f32) -> Option<&Target> {
        let (page, x, y) = self.point(x, y)?;
        let w = self.d.words_ready(page)?;
        w.links.iter().find(|(r, _)| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]).map(|l| &l.1)
    }
    /// The place in the text nearest to a point.
    fn place(&self, x: f32, y: f32) -> Option<Place> {
        if self.tops.is_empty() {
            return None;
        }
        let page = self.page_at((self.at.1 + y as f64).clamp(0.0, self.total.1));
        let r = self.page_rect(page);
        let (x, y) = ((x - r.x) / self.scale, (y - r.y) / self.scale);
        let away = |r: &[f32; 4]| {
            let dx = (r[0] - x).max(x - r[2]).max(0.0);
            let dy = (r[1] - y).max(y - r[3]).max(0.0);
            dx * dx + 9.0 * dy * dy
        };
        let l = self.d.words(page).letters.iter().min_by(|a, b| away(&a.place).total_cmp(&away(&b.place)))?;
        let [left, _, right, bottom] = l.place;
        let after = x > (left + right) / 2.0 || y > bottom + 4.0;
        Some(Place { page, at: if after { l.end } else { l.start } as usize })
    }
    fn chosen(&self, page: usize, len: usize) -> Option<Range<usize>> {
        let (a, b) = self.selection?;
        if page < a.page || page > b.page {
            return None;
        }
        Some(if page == a.page { a.at.min(len) } else { 0 }..if page == b.page { b.at.min(len) } else { len })
    }

    fn look(&mut self) {
        let Some(f) = &self.finder else { return };
        let was = self.found.get(self.current).cloned();
        self.looked = self.d.pages_read();
        self.found.clear();
        for page in 0..self.d.pages.len() {
            let Some(w) = self.d.words_ready(page) else { continue };
            let mut at = 0;
            for line in w.text.split_inclusive('\n') {
                self.found.extend(f.ranges(line.trim_end_matches('\n')).into_iter().map(|r| (page, at + r.start..at + r.end)));
                at += line.len();
            }
        }
        let from = self.origin.of(self.at.1);
        let top = self.page_at(from);
        let at = match &was {
            Some(w) => self.found.iter().position(|f| f == w),
            None => self.found.iter().position(|f| f.0 >= top),
        };
        self.current = at.unwrap_or(0);
        if was.is_none() {
            self.show_found();
            self.origin.went(self.at.1);
        }
    }
    fn show_found(&mut self) {
        let Some((page, g)) = self.found.get(self.current).cloned() else { return };
        if self.tops.is_empty() {
            return;
        }
        let Some(b) = strips(self.d.words(page), &g).first().copied() else { return };
        let r = self.on_page(page, &b);
        let (x, y) = (r.x as f64 + self.at.0, r.y as f64 + self.at.1);
        let (w, h) = (self.size.0, self.size.1);
        // Only when it is outside the middle of the view.
        if r.y < h / 8.0 || r.y > h * 7.0 / 8.0 {
            self.at.1 = y - h as f64 / 3.0;
        }
        if r.x < 0.0 || r.right() > w {
            self.at.0 = x - w as f64 / 3.0;
        }
        self.clamp();
    }

    /// Asks for what is missing in and near the view.
    fn ask(&mut self, first: usize, last: usize) {
        let (w, h) = self.size;
        let mut wanted = vec![];
        let near = [last + 1, last + 2, first.wrapping_sub(1)];
        for page in (first..=last).chain(near.into_iter().filter(|p| *p < self.d.pages.len())) {
            let r = self.page_rect(page);
            let (pw, ph) = (r.w.max(1.0) as u32, r.h.max(1.0) as u32);
            let whole = pw as u64 * ph as u64 <= WHOLE;
            if !whole && !(first..=last).contains(&page) {
                continue;
            }
            let part = |mx: f32, my: f32| {
                let cut = |v: f32, most: u32| v.clamp(0.0, most as f32) as u32;
                let (x0, y0) = (cut(-r.x - mx, pw), cut(-r.y - my, ph));
                [x0, y0, cut(w - r.x + mx, pw) - x0, cut(h - r.y + my, ph) - y0]
            };
            // New room is asked for before the view runs out of the old.
            let need = if whole { [0, 0, pw, ph] } else { part(w / 8.0, h / 8.0) };
            let there = self.bands.get(&page).is_some_and(|(j, _)| j.width == pw && j.holds(&need));
            if there || need[2] == 0 || need[3] == 0 {
                continue;
            }
            let mut take = if whole { need } else { part(w / 2.0, h / 2.0) };
            if take[2] as u64 * take[3] as u64 > MOST {
                take = need;
            }
            wanted.push(Job { page, width: pw, scale: self.scale, part: take });
        }
        let mut b = self.painters.0 .0.lock().unwrap();
        wanted.retain(|j| !b.busy.iter().any(|o| o.page == j.page && o.width == j.width));
        b.wanted = wanted;
        drop(b);
        self.painters.0 .1.notify_all();
    }
    fn take_done(&mut self) {
        for (job, picture) in std::mem::take(&mut self.painters.0 .0.lock().unwrap().done) {
            self.bands.insert(job.page, (job, picture));
        }
    }
}

/// The boxes around a range of letters, one for each stretch on a line.
pub(crate) fn strips(w: &Words, g: &Range<usize>) -> Vec<[f32; 4]> {
    let from = w.letters.partition_point(|l| l.end as usize <= g.start);
    let mut out: Vec<[f32; 4]> = vec![];
    for l in w.letters[from..].iter().take_while(|l| (l.start as usize) < g.end) {
        let p = l.place;
        if let Some(b) = out.last_mut() {
            let high = (p[3] - p[1]).max(b[3] - b[1]);
            let level = (p[1] - b[1]).abs() < 0.5 * high && (p[3] - b[3]).abs() < 0.5 * high;
            if level && p[0] >= b[0] && p[0] - b[2] < 2.0 * high {
                *b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[2]), b[3].max(p[3])];
                continue;
            }
        }
        out.push(p);
    }
    out
}

/// A few words at the foot of the view, for a moment.
fn chip(c: &mut Canvas, text: &str, size: (f32, f32), k: f32, colors: &Colors) {
    let l = with_page_text(|t| t.line(text, &[], SpanStyle::new(FontKind::Ui, 12.0 * k, colors.surface)));
    let (w, h) = (l.width() + 20.0 * k, 24.0 * k);
    let r = Rect::new(((size.0 - w) / 2.0).round(), (size.1 - h - 14.0 * k).round(), w.round(), h.round());
    c.fill_round_rect(r, 6.0 * k, Color { a: 225, ..colors.foreground });
    euklid_paint::draw_layout(c, &l, r.x + 10.0 * k, r.y + (h - l.height()) / 2.0);
}

impl Viewer for PdfView {
    fn resize(&mut self, width: u32, height: u32, k: f32, zoom: f32) {
        let new = (width as f32, height as f32);
        if (new, k, zoom) != (self.size, self.k, self.all_zoom) || self.tops.is_empty() {
            (self.size, self.k, self.all_zoom) = (new, k, zoom);
            self.relayout(0.0, 0.0);
            self.show_found();
        }
    }
    fn set_colors(&mut self, c: Colors) {
        self.colors = c;
    }
    fn paint(&mut self, c: &mut Canvas) {
        self.take_done();
        c.clear(self.colors.surface);
        if self.tops.is_empty() {
            return;
        }
        if self.finder.is_some() && self.looked < self.d.pages_read() {
            self.look();
        }
        let first = self.page_at(self.at.1);
        let mut last = first;
        for page in first..self.tops.len() {
            let r = self.page_rect(page);
            if r.y > self.size.1 {
                break;
            }
            last = page;
            c.fill_rect(r, Color::rgb(255, 255, 255));
            if let Some((_, None)) = self.bands.get(&page) {
                let k = self.k;
                let l = with_page_text(|t| t.line("This page could not be drawn.", &[], SpanStyle::new(FontKind::Ui, 13.0 * k, Color::rgb(90, 90, 90))));
                euklid_paint::draw_layout(c, &l, (r.x + (r.w - l.width()) / 2.0).round(), (r.y + 24.0 * k).round());
            }
            if let Some((j, Some(p))) = self.bands.get(&page) {
                let s = r.w / j.width as f32;
                let (x, y) = (r.x + j.part[0] as f32 * s, r.y + j.part[1] as f32 * s);
                // One of another size does until the new one is there.
                c.draw_image_scaled(&p.data, p.width, p.height, Rect::new(x, y, p.width as f32 * s, p.height as f32 * s), true);
            }
            if self.d.missing(page) {
                let k = self.k;
                let l = with_page_text(|t| t.line("Part of this page could not be drawn.", &[], SpanStyle::new(FontKind::Ui, 12.0 * k, Color::rgb(90, 60, 0))));
                let note = Rect::new(r.x, r.y + r.h - 22.0 * k, (l.width() + 16.0 * k).min(r.w), 22.0 * k);
                c.fill_rect(note, Color::rgb(255, 243, 205));
                euklid_paint::draw_layout(c, &l, (note.x + 8.0 * k).round(), (note.y + 3.0 * k).round());
            }
            let Some(w) = self.d.words_ready(page) else { continue };
            for n in self.found.partition_point(|f| f.0 < page)..self.found.partition_point(|f| f.0 <= page) {
                for b in strips(w, &self.found[n].1) {
                    c.fill_rect(self.on_page(page, &b), Color { a: if n == self.current { 150 } else { 70 }, ..self.colors.accent });
                }
            }
            if let Some(g) = self.chosen(page, w.text.len()) {
                for b in strips(w, &g) {
                    c.fill_rect(self.on_page(page, &b), Color { a: 80, ..Color::rgb(40, 110, 220) });
                }
            }
        }
        // Pages far from the view give their pixels back.
        self.bands.retain(|p, _| *p + 3 >= first && *p <= last + 3);
        self.ask(first, last);
        if self.chip.is_some_and(|t| t > Instant::now()) {
            let page = self.page_at(self.at.1 + self.size.1 as f64 / 3.0);
            let mut text = format!("{} / {}", page + 1, self.tops.len());
            let zoom = self.all_zoom * self.own_zoom;
            if (zoom - 1.0).abs() > 0.005 {
                text += &format!("  ·  {:.0}%", zoom * 100.0);
            }
            chip(c, &text, self.size, self.k, &self.colors);
        }
    }
    fn again(&self) -> Option<Duration> {
        let left = self.chip?.saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| left + Duration::from_millis(20))
    }
    fn extent(&self) -> Extent {
        Extent { width: self.total.0, height: self.total.1, x: self.at.0, y: self.at.1 }
    }
    fn scroll_to(&mut self, x: f64, y: f64) {
        let old = self.at.1;
        self.at = (x, y);
        self.clamp();
        if old != self.at.1 {
            self.show_chip();
        }
    }
    fn zoom(&mut self, steps: f32, x: f32, y: f32) {
        let to = (self.own_zoom * 1.1f32.powf(steps)).clamp(0.25, 6.0);
        // 100 % is easy to come back to.
        self.own_zoom = if (to - 1.0).abs() < 0.04 { 1.0 } else { to };
        self.relayout(x, y);
        self.show_chip();
    }
    fn zoom_step(&mut self, more: bool) {
        self.zoom(if more { 2.0 } else { -2.0 }, self.size.0 / 2.0, self.size.1 / 2.0);
    }
    fn zoom_reset(&mut self) {
        self.own_zoom = 1.0;
        self.relayout(0.0, 0.0);
        self.show_chip();
    }
    fn press(&mut self, x: f32, y: f32, clicks: u32) {
        let from = self.place(x, y);
        self.selection = None;
        self.pressed = Some(Press { x, y, from, moved: false });
        if let (Some(p), 2..) = (from, clicks) {
            let t = &self.d.words(p.page).text;
            let g = if clicks == 2 { word_around(t, p.at) } else { line_around(t, p.at) };
            self.selection = (!g.is_empty()).then_some((Place { at: g.start, ..p }, Place { at: g.end, ..p }));
            self.pressed = None;
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        let far = 4.0 * self.k;
        let Some(p) = &mut self.pressed else { return };
        if !p.moved && (x - p.x).abs() + (y - p.y).abs() < far {
            return;
        }
        p.moved = true;
        let from = p.from;
        let over = if y < 0.0 { y } else { (y - self.size.1).max(0.0) };
        if over != 0.0 {
            self.scroll_to(self.at.0, self.at.1 + over as f64 / 2.0);
        }
        if let (Some(from), Some(to)) = (from, self.place(x, y)) {
            self.selection = (from != to).then_some((from.min(to), from.max(to)));
        }
    }
    fn release(&mut self, x: f32, y: f32) -> Option<Action> {
        if self.pressed.take()?.moved {
            return None;
        }
        match self.link(x, y)?.clone() {
            Target::Web(u) => Some(Action::Link(u)),
            Target::Page(p, down) => {
                self.go_to(p, down);
                None
            }
        }
    }
    fn pointer(&mut self, x: f32, y: f32) -> Pointer {
        match self.link(x, y) {
            Some(_) => Pointer::Hand,
            None if self.point(x, y).is_some() => Pointer::Text,
            None => Pointer::Arrow,
        }
    }
    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let part = |p: usize| {
            let t = &self.d.words(p).text;
            self.chosen(p, t.len()).map(|g| &t[g]).filter(|t| !t.is_empty())
        };
        let parts: Vec<&str> = (a.page..=b.page).filter_map(part).collect();
        Some(parts.join("\n")).filter(|t| !t.is_empty())
    }
    fn facts(&self) -> String {
        let n = self.d.pages.len();
        format!("{n} {}", if n == 1 { "page" } else { "pages" })
    }
    fn select_all(&mut self) {
        self.selection = Some((Place { page: 0, at: 0 }, Place { page: self.d.pages.len() - 1, at: usize::MAX }));
    }
    fn clear_selection(&mut self) -> bool {
        self.selection.take().is_some()
    }
    fn has_text(&self) -> bool {
        true
    }
    fn find(&mut self, f: Option<&Finder>) {
        self.finder = f.cloned();
        self.found.clear();
        self.current = 0;
        if f.is_some() {
            self.d.read_all(self.wake.clone());
            self.look();
        } else {
            self.origin.forget();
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
}
