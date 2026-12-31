//! PDF files: their pages as pictures, their text and their links.
use crate::draw::Picture;
use hayro::hayro_interpret::hayro_syntax::object::{Array, Dict, Name, Object, ObjectIdentifier, Rect as PdfRect, String as PdfString};
use hayro::hayro_interpret::kurbo::{Affine, BezPath, Point, Rect as BRect};
use hayro::hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, RectExt, SoftMask, TransformExt};
use hayro::hayro_interpret::font::{Glyph, GlyphRun, OutlineGlyph};
use hayro::hayro_syntax::{page::Page, LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{self, Pixmap, RenderContext};
use hayro::{render_into, RenderCache, RenderSettings};
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

mod fonts;
pub mod view;

/// CSS pixels in a point.
const PX: f64 = 96.0 / 72.0;
const MAX_PAGES: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    /// Left, top, right, bottom, in CSS pixels on the page.
    pub place: [f32; 4],
    /// In the text of the page.
    pub start: u32,
    pub end: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Web(String),
    /// A page, and how far down it.
    Page(usize, f32),
}
#[derive(Debug, Default)]
pub struct Words {
    pub text: String,
    pub letters: Vec<Letter>,
    pub links: Vec<([f32; 4], Target)>,
}

pub struct Document {
    pdf: Pdf,
    /// In CSS pixels.
    pub pages: Vec<(f32, f32)>,
    words: Vec<OnceLock<Words>>,
    /// Pages whose text is known.
    read: AtomicUsize,
    reading: AtomicBool,
    numbers: OnceLock<HashMap<ObjectIdentifier, usize>>,
    /// Pages with parts that could not be drawn.
    gaps: Arc<Mutex<HashSet<usize>>>,
}

/// The size of a page in points, and what brings its own measures there. One without a usable size is a US Letter.
fn placed(p: &Page) -> ((f32, f32), Affine) {
    let b = p.intersected_crop_box();
    let fine = |v: f64| (1.0..200_000.0).contains(&v);
    if fine(b.width()) && fine(b.height()) {
        (p.render_dimensions(), p.initial_transform(true).to_kurbo())
    } else {
        ((612.0, 792.0), Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, 792.0]))
    }
}

impl Document {
    pub fn open(bytes: Arc<Vec<u8>>) -> Result<Arc<Self>, String> {
        let load = || Pdf::new(bytes);
        let pdf = catch_unwind(AssertUnwindSafe(load)).map_err(|_| "This PDF could not be opened, so it is not previewed.".to_owned())?.map_err(|e| match e {
            LoadPdfError::Decryption(_) => "This PDF is password-protected or uses an unsupported security scheme, so it is not previewed.".to_owned(),
            _ => "This PDF is damaged or truncated, so it is not previewed.".to_owned(),
        })?;
        let pages: Vec<_> = pdf.pages().iter().map(|p| placed(p).0).map(|(w, h)| (w * PX as f32, h * PX as f32)).collect();
        if pages.is_empty() {
            return Err("This PDF has no pages, so it is not previewed.".into());
        }
        if pages.len() > MAX_PAGES {
            return Err(format!("This PDF has more than {MAX_PAGES} pages, so it is not previewed."));
        }
        let words = (0..pages.len()).map(|_| OnceLock::new()).collect();
        Ok(Arc::new(Self { pdf, pages, words, read: AtomicUsize::new(0), reading: AtomicBool::new(false), numbers: OnceLock::new(), gaps: Default::default() }))
    }

    /// The part of a page `w` × `h` pixels large at `x`, `y`, when the page is shown `scale` pixels to the CSS pixel.
    /// Slow; meant for a thread of its own.
    pub fn paint(&self, page: usize, scale: f32, x: u32, y: u32, w: u32, h: u32) -> Option<Picture> {
        let p = self.pdf.pages().get(page)?;
        let (w, h) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);
        let t = Affine::translate((-(x as f64), -(y as f64))) * Affine::scale(scale as f64 * PX) * placed(p).1;
        let gaps = self.gaps.clone();
        let settings = InterpreterSettings {
            // Whatever cannot be drawn is said, not left out in silence.
            warning_sink: Arc::new(move |_| {
                gaps.lock().unwrap().insert(page);
            }),
            font_resolver: Arc::new(fonts::find),
            ..Default::default()
        };
        let draw = || {
            let mut c = RenderContext::new(w, h);
            render_into(p, &RenderCache::new(), &settings, &RenderSettings::default(), &mut c, t);
            c.flush();
            let mut map = Pixmap::new(w, h);
            let start = vello_cpu::RasterizerSettings { target_init: vello_cpu::TargetInit::Clear(WHITE), ..Default::default() };
            c.render_with(&mut map, &mut vello_cpu::Resources::default(), start);
            map
        };
        let map = catch_unwind(AssertUnwindSafe(draw)).ok()?;
        Some(Picture { width: w as u32, height: h as u32, data: Arc::new(map.data_as_u8_slice().to_vec()) })
    }

    /// Whether something on a page could not be drawn, once it has been.
    pub fn missing(&self, page: usize) -> bool {
        self.gaps.lock().unwrap().contains(&page)
    }

    /// The text of a page, read when it is asked for first.
    pub fn words(&self, page: usize) -> &Words {
        self.words[page].get_or_init(|| {
            let w = catch_unwind(AssertUnwindSafe(|| self.read_page(page))).unwrap_or_default();
            self.read.fetch_add(1, Ordering::Relaxed);
            w
        })
    }
    pub fn words_ready(&self, page: usize) -> Option<&Words> {
        self.words[page].get()
    }
    pub fn pages_read(&self) -> usize {
        self.read.load(Ordering::Relaxed)
    }
    /// Reads the text of all pages on threads of its own; `wake` is called now and then, and at the end.
    pub fn read_all(self: &Arc<Self>, wake: crate::viewer::Wake) {
        if self.reading.swap(true, Ordering::Relaxed) {
            return;
        }
        let next = Arc::new(AtomicUsize::new(0));
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 6);
        for _ in 0..threads {
            let (d, next, wake) = (self.clone(), next.clone(), wake.clone());
            std::thread::spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                // Nobody looks at it any more.
                if i >= d.pages.len() || Arc::strong_count(&d) <= 1 {
                    return;
                }
                d.words(i);
                let read = d.pages_read();
                if read % 64 == 0 || read == d.pages.len() {
                    wake();
                }
            });
        }
    }

    fn read_page(&self, page: usize) -> Words {
        let p = &self.pdf.pages()[page];
        let t = Affine::scale(PX) * placed(p).1;
        let (w, h) = self.pages[page];
        let cache = InterpreterCache::new();
        let mut c = Context::new(t, BRect::new(0.0, 0.0, w as f64, h as f64), &cache, p.xref(), InterpreterSettings { font_resolver: Arc::new(fonts::find), ..Default::default() });
        let mut d = Reader { out: Words::default(), last: None, size: (w as f64, h as f64), drawn: HashMap::new(), shapes: HashMap::new(), marked: 0, said: None };
        interpret_page(p, &mut c, &mut d);
        d.finish_said();
        let mut out = d.out;
        for a in p.raw().get::<Array>("Annots").iter().flat_map(|a| a.filter_iter::<Dict>()) {
            if a.get::<Name>("Subtype").is_none_or(|n| n.as_str() != "Link") {
                continue;
            }
            let (Some(r), Some(to)) = (a.get::<PdfRect>("Rect"), self.target(&a)) else { continue };
            let r = t.transform_rect_bbox(r.to_kurbo());
            out.links.push(([r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32], to));
        }
        out
    }

    fn target(&self, link: &Dict) -> Option<Target> {
        let action = link.get::<Dict>("A");
        if let Some(u) = action.as_ref().and_then(|a| a.get::<PdfString>("URI")) {
            return Some(Target::Web(String::from_utf8_lossy(u.as_bytes()).into_owned()));
        }
        let to = link.get::<Object>("Dest").or_else(|| action.as_ref()?.get::<Object>("D"))?;
        self.destination(to, 0)
    }
    /// A place in the document: `[page /XYZ left top zoom]`, or a name for one.
    fn destination(&self, to: Object, depth: usize) -> Option<Target> {
        if depth > 4 {
            return None;
        }
        let name = match to {
            Object::Array(a) => return self.place(&a),
            Object::Dict(d) => return self.destination(d.get::<Object>("D")?, depth + 1),
            Object::Name(n) => n.as_str().as_bytes().to_vec(),
            Object::String(s) => s.as_bytes().to_vec(),
            _ => return None,
        };
        let x = self.pdf.xref();
        let root = x.get::<Dict>(x.root_id())?;
        if let Some(o) = root.get::<Dict>("Dests").and_then(|d| d.get::<Object>(&name)) {
            return self.destination(o, depth + 1);
        }
        let tree = root.get::<Dict>("Names")?.get::<Dict>("Dests")?;
        self.destination(named(&tree, &name, 0)?, depth + 1)
    }
    fn place(&self, a: &Array) -> Option<Target> {
        let mut parts = a.raw_iter();
        let first = parts.next()?;
        let page = match first.as_obj_ref() {
            Some(r) => *self.numbers.get_or_init(|| self.pdf.pages().iter().enumerate().filter_map(|(i, p)| Some((p.raw().obj_id()?, i))).collect()).get(&r.into())?,
            None => a.iter::<Object>().next()?.into_i32().and_then(|n| usize::try_from(n).ok())?,
        };
        let p = self.pdf.pages().get(page)?;
        let rest: Vec<Object> = a.flex_items();
        let kind = rest.get(1).cloned().and_then(Object::into_name).map(|n| n.as_str().to_owned()).unwrap_or_default();
        let top = match kind.as_str() {
            "XYZ" => rest.get(3),
            "FitH" | "FitBH" => rest.get(2),
            "FitR" => rest.get(5),
            _ => None,
        };
        let y = top.cloned().and_then(Object::into_f32).map_or(0.0, |v| {
            let at = Affine::scale(PX) * placed(p).1 * Point::new(0.0, v as f64);
            (at.y as f32).clamp(0.0, self.pages[page].1)
        });
        Some(Target::Page(page, y))
    }
}

trait Items<'a> {
    fn flex_items(&self) -> Vec<Object<'a>>;
}
impl<'a> Items<'a> for Array<'a> {
    /// Every item, also `null`, at its place.
    fn flex_items(&self) -> Vec<Object<'a>> {
        self.iter::<Object>().collect()
    }
}

/// Looks a name up in a name tree.
fn named<'a>(node: &Dict<'a>, name: &[u8], depth: usize) -> Option<Object<'a>> {
    if depth > 32 {
        return None;
    }
    if let Some(l) = node.get::<Array>("Limits") {
        let v: Vec<PdfString> = l.filter_iter().collect();
        if v.len() == 2 && (name < v[0].as_bytes() || name > v[1].as_bytes()) {
            return None;
        }
    }
    if let Some(a) = node.get::<Array>("Names") {
        let v: Vec<Object> = a.iter().collect();
        for p in v.as_chunks::<2>().0 {
            if matches!(&p[0], Object::String(s) if s.as_bytes() == name) {
                return Some(p[1].clone());
            }
        }
    }
    node.get::<Array>("Kids")?.filter_iter::<Dict>().find_map(|k| named(&k, name, depth + 1))
}

/// Collects letters in the order the page draws them, with spaces and line ends where the gaps show them.
struct Reader {
    out: Words,
    last: Option<Last>,
    size: (f64, f64),
    /// Where each letter stands, by squares of four pixels.
    drawn: HashMap<(char, i32, i32), Vec<Point>>,
    /// The letters of fonts that do not say what their shapes stand for, by the shape.
    shapes: HashMap<usize, HashMap<u32, char>>,
    /// The parts that are marked, with those inside, and the letters drawn in one that says what it reads as.
    marked: usize,
    said: Option<Said>,
}
/// A part of a page that comes with the words it stands for, as ligatures, broken words and Arabic often do.
struct Said {
    text: String,
    /// Its place among the marked parts.
    depth: usize,
    drawn: Vec<(String, Affine, f64)>,
}
#[derive(Clone, Copy)]
struct Last {
    /// Where the next letter would stand.
    end: Point,
    start: Point,
    size: f64,
    char: char,
}
impl Reader {
    /// The letter that a font itself gives a shape to.
    fn of_shape(&mut self, g: &OutlineGlyph) -> Option<char> {
        use skrifa::MetadataProvider;
        let data = g.font_data()?.data;
        let bytes: &[u8] = (*data).as_ref();
        let shapes = self.shapes.entry(bytes.as_ptr() as usize).or_insert_with(|| {
            let mut all = HashMap::new();
            if let Ok(f) = skrifa::FontRef::new(bytes) {
                for (c, g) in f.charmap().mappings() {
                    if let Some(c) = char::from_u32(c).filter(|c| !matches!(c, '\u{e000}'..='\u{f8ff}')) {
                        all.entry(g.to_u32()).or_insert(c);
                    }
                }
            }
            all
        });
        shapes.get(&g.glyph_id().to_u32()).copied()
    }
    fn letter(&mut self, text: &str, t: Affine, advance: f64) {
        let start = t * Point::ZERO;
        let end = t * Point::new(advance, 0.0);
        let up = (t * Point::new(0.0, 1000.0)) - start;
        let size = up.hypot();
        let shown = start.x.is_finite() && start.y.is_finite() && size > 0.1;
        if !shown || start.x > self.size.0 + size || start.y > self.size.1 + size || end.x < -size || start.y < -size {
            return;
        }
        let along = (end - start).normalize();
        let along = if along.x.is_finite() { along } else { (1.0, 0.0).into() };
        let first = text.chars().next().unwrap_or(' ');
        // A letter drawn again on its own place, for a shadow or a bolder look, is there once.
        if !first.is_whitespace() {
            let (x, y) = ((start.x / 4.0).floor() as i32, (start.y / 4.0).floor() as i32);
            let near = (0.1 * size).clamp(0.5, 4.0);
            let mut around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (first, x.saturating_add(dx), y.saturating_add(dy))));
            if around.any(|k| self.drawn.get(&k).is_some_and(|v| v.iter().any(|p| (*p - start).hypot() < near))) {
                return;
            }
            self.drawn.entry((first, x, y)).or_default().push(start);
        }
        // A letter drawn twice, a little to the side, is a bold one.
        if self.last.is_some_and(|l| l.char == first && (start - l.start).hypot() < 0.12 * size) {
            return;
        }
        self.space(start, along, size, first);
        self.push(text, reach(t, advance));
        self.last = Some(Last { end, start, size, char: first });
    }
    /// What stands between the letter before and one at `start`: nothing, a space or a new line.
    fn space(&mut self, start: Point, along: hayro::vello_cpu::kurbo::Vec2, size: f64, first: char) {
        if let Some(l) = self.last {
            let d = start - l.end;
            let (ahead, off) = (d.dot(along), d.cross(along).abs());
            let big = size.max(l.size);
            let ends = self.out.text.ends_with(char::is_whitespace);
            if off > 0.6 * big || ahead < -1.2 * big {
                while self.out.text.ends_with(' ') {
                    self.out.text.pop();
                    let n = self.out.text.len() as u32;
                    self.out.letters.pop_if(|l| l.end > n);
                }
                self.out.text.push('\n');
            } else if ahead > 0.18 * size && !ends && !first.is_whitespace() {
                self.out.text.push(' ');
            }
        }
    }
    fn push(&mut self, text: &str, place: [f32; 4]) {
        let start = self.out.text.len() as u32;
        self.out.text.push_str(text);
        self.out.letters.push(Letter { place, start, end: self.out.text.len() as u32 });
    }
    /// Takes the words that a part says it stands for in place of its letters, spread over the places of those.
    fn finish_said(&mut self) {
        let Some(said) = self.said.take() else { return };
        let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let shown: String = said.drawn.iter().map(|d| d.0.as_str()).collect();
        if bare(&shown) == bare(&said.text) {
            for (text, t, advance) in said.drawn {
                self.letter(&text, t, advance);
            }
            return;
        }
        let mut drawn: Vec<(Point, Point, f64, [f32; 4])> = vec![];
        for (_, t, advance) in &said.drawn {
            let (start, end) = (*t * Point::ZERO, *t * Point::new(*advance, 0.0));
            let size = (*t * Point::new(0.0, 1000.0) - start).hypot();
            let on = start.x > -size && start.y > -size && start.x < self.size.0 + size && start.y < self.size.1 + size;
            if size > 0.1 && on {
                drawn.push((start, end, size, reach(*t, *advance)));
            }
        }
        let letters: Vec<char> = said.text.chars().collect();
        let (Some(&(start, end, size, _)), Some(&first)) = (drawn.first(), letters.first()) else { return };
        // The same part drawn again, for a shadow.
        if self.last.is_some_and(|l| l.char == first && (start - l.start).hypot() < 0.12 * size) {
            return;
        }
        let along = (end - start).normalize();
        let along = if along.x.is_finite() { along } else { (1.0, 0.0).into() };
        self.space(start, along, size, first);
        let &(_, last_end, last_size, _) = drawn.last().unwrap();
        // Arabic and Hebrew are drawn from left to right and read from right to left.
        let to_left = letters.iter().any(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'));
        if to_left && drawn.iter().all(|d| (d.0 - start).cross(along).abs() < size) {
            drawn.sort_by(|a, b| (b.0 - start).dot(along).total_cmp(&(a.0 - start).dot(along)));
        }
        let (n, m) = (letters.len(), drawn.len());
        for k in 0..n.min(m) {
            let (text, own) = if n >= m { (k * n / m..(k + 1) * n / m, k..k + 1) } else { (k..k + 1, k * m / n..(k + 1) * m / n) };
            let mut place = drawn[own.start].3;
            for d in &drawn[own] {
                // Letters on another line do not make a box that covers both.
                if d.3[1] < place[3] && place[1] < d.3[3] {
                    place = [place[0].min(d.3[0]), place[1].min(d.3[1]), place[2].max(d.3[2]), place[3].max(d.3[3])];
                }
            }
            self.push(&letters[text].iter().collect::<String>(), place);
        }
        self.last = Some(Last { end: last_end, start, size: last_size, char: first });
    }
}
/// The box around a letter.
fn reach(t: Affine, advance: f64) -> [f32; 4] {
    let corners = [(0.0, -220.0), (0.0, 880.0), (advance, -220.0), (advance, 880.0)].map(|p| t * Point::from(p));
    let least = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min) as f32;
    let most = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max) as f32;
    [least(|p| p.x), least(|p| p.y), most(|p| p.x), most(|p| p.y)]
}
/// Without what only steers: control characters, soft hyphens and marks of the byte order.
fn plain(text: &str) -> String {
    let text = text.replace(['\r', '\n', '\t', '\u{a0}'], " ");
    text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{ad}' | '\u{feff}')).collect()
}
/// The words of a string outside the content of a page.
fn text_of(bytes: &[u8]) -> String {
    match bytes {
        [0xfe, 0xff, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()),
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes
            .iter()
            .map(|b| match b {
                0x80..=0x9e => ['•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚', '™', 'ﬁ', 'ﬂ', 'Ł', 'Œ', 'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž'][*b as usize - 0x80],
                0xa0 => '€',
                _ => *b as char,
            })
            .collect(),
    }
}
impl<'a> Device<'a> for Reader {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        use hayro::hayro_interpret::hayro_cmap::BfString;
        for g in run.glyphs() {
            let advance = match &**g {
                Glyph::Outline(o) => o.advance_width(),
                Glyph::Type3(t) => t.advance_width(),
            };
            let mut one = [0; 4];
            let text = match g.as_unicode() {
                Some(BfString::Char(c)) => c.encode_utf8(&mut one).to_owned(),
                Some(BfString::String(s)) => s,
                // Letters that the font does not name count by their code, as PDFium has them.
                None => {
                    let (code, by_shape) = match &**g {
                        Glyph::Outline(o) => (o.char_code(), self.of_shape(o)),
                        Glyph::Type3(t) => (t.char_code(), None),
                    };
                    by_shape.or(char::from_u32(code)).filter(|c| *c > ' ').map(String::from).unwrap_or_default()
                }
            };
            let text = plain(&text);
            let (t, advance) = (props.transform * g.transform(), advance.unwrap_or(500.0) as f64);
            if let Some(said) = &mut self.said {
                said.drawn.push((text, t, advance));
            } else if !text.is_empty() {
                self.letter(&text, t, advance);
            }
        }
    }
    fn begin_marked_content(&mut self, _: &[u8], about: Option<&Dict<'_>>) {
        self.marked += 1;
        if self.said.is_none() {
            let text = about.and_then(|d| d.get::<PdfString>("ActualText")).map(|t| text_of(t.as_ref())).unwrap_or_default();
            let text = plain(&text);
            self.said = (!text.is_empty()).then(|| Said { text, depth: self.marked, drawn: vec![] });
        }
    }
    fn end_marked_content(&mut self) {
        if self.said.as_ref().is_some_and(|s| s.depth == self.marked) {
            self.finish_said();
        }
        self.marked = self.marked.saturating_sub(1);
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::view::PdfView;
    use super::*;
    use crate::viewer::{Colors, Pointer, Viewer};
    use euklid_core::find::{Finder, Options};
    use euklid_paint::{Canvas, Color};

    /// Two pages: words set apart by moves and not by spaces, two columns, a link to the web, one to page 2 and one by name.
    fn sample() -> Arc<Document> {
        let page = "BT /F 12 Tf 72 720 Td (Hello) Tj 60 0 Td (wide) Tj -60 -20 Td [(ker) -20 (ned te) 10 (xt)] TJ ET BT /F 12 Tf 330 720 Td (Second) Tj 0 -14 Td (column) Tj ET";
        let second = "BT /F 12 Tf 72 700 Td (Hello again) Tj ET";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R /Names << /Dests << /Names [(there) [4 0 R /XYZ 0 700 0]] >> >> >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R /Resources << /Font << /F 7 0 R >> >> /Annots [8 0 R 9 0 R 10 0 R] >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R /Resources << /Font << /F 7 0 R >> >> >>".into(),
            format!("<< /Length {} >>\nstream\n{page}\nendstream", page.len()),
            format!("<< /Length {} >>\nstream\n{second}\nendstream", second.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [72 715 110 735] /A << /S /URI /URI (https://example.com/a) >> >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [330 715 380 735] /Dest [4 0 R /XYZ 0 396 0] >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [330 700 380 714] /A << /S /GoTo /D (there) >> >>".into(),
        ];
        file(objects.map(String::into_bytes).to_vec())
    }

    fn file(objects: Vec<Vec<u8>>) -> Arc<Document> {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n", i + 1).bytes().chain(o.iter().copied()).chain(*b"\nendobj\n"));
        }
        let start = pdf.len();
        let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        at.iter().for_each(|a| end += &format!("{a:010} 00000 n \n"));
        end += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", at.len() + 1);
        pdf.extend(end.bytes());
        Document::open(Arc::new(pdf)).unwrap()
    }

    /// One page of 100 by 100 points that draws `content`; what `more` adds starts as object 5.
    fn page(content: &str, resources: &str, page: &str, more: Vec<Vec<u8>>) -> Arc<Document> {
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Resources << {resources} >> {page} >>").into_bytes(),
            stream("", content.as_bytes()),
        ];
        objects.extend(more);
        file(objects)
    }
    fn stream(entries: &str, data: &[u8]) -> Vec<u8> {
        let head = format!("<< {entries} /Length {} >>\nstream\n", data.len());
        head.bytes().chain(data.iter().copied()).chain(*b"\nendstream").collect()
    }
    /// The colour of the page at a point, in points from its lower left corner.
    fn at(d: &Document, x: f32, y: f32) -> [u8; 3] {
        let p = d.paint(0, 3.0, 0, 0, 400, 400).unwrap();
        let i = (((100.0 - y) * 4.0) as usize * 400 + (x * 4.0) as usize) * 4;
        [p.data[i], p.data[i + 1], p.data[i + 2]]
    }

    #[test]
    fn a_highlight_leaves_its_text_readable() {
        // Black under a yellow mark that multiplies, inside a group that is not isolated.
        let mark = |group: &str| {
            let form = stream(
                &format!("/Type /XObject /Subtype /Form /BBox [100 100 0 0] /Group << /S /Transparency {group} >> /Resources << /ExtGState << /M << /BM /Multiply >> >> >>"),
                b"/M gs 1 1 0 rg 0 0 100 100 re f",
            );
            page("0 g 40 40 20 20 re f /X Do", "/XObject << /X 5 0 R >>", "", vec![form])
        };
        for group in ["", "/I false /K true"] {
            let d = mark(group);
            assert_eq!((at(&d, 50.0, 50.0), at(&d, 10.0, 10.0)), ([0, 0, 0], [255, 255, 0]), "{group}");
        }
    }

    /// Closed lines and flat boxes, as many programs draw the rules of a table, are as dark as plain lines.
    #[test]
    fn a_closed_line_is_as_dark_as_an_open_one() {
        let row = |d: &Document, y: f32| -> Vec<u8> { (-5..=5).map(|k| at(d, 50.0, y + k as f32 / 4.0)[0]).collect() };
        // Where a line lies on the pixels can change a shade by one.
        let same = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) < 3);
        for width in ["0", "0.3", "1.6"] {
            let d = page(
                &format!("{width} w 10 20.3 m 90 20.3 l S 10 40.3 m 90 40.3 l s 10 60.3 80 0 re S 10 80.3 m 90 80.3 l h 90 95 l S"),
                "",
                "",
                vec![],
            );
            let open = row(&d, 20.3);
            assert!(open.iter().any(|v| *v < 255), "{open:?}");
            for y in [40.3, 60.3, 80.3] {
                assert!(same(&row(&d, y), &open), "{width} at {y}: {:?}, not {open:?}", row(&d, y));
            }
            assert!((0..40).any(|k| at(&d, 85.0, 90.0 + k as f32 / 10.0)[0] < 255), "what goes on after a closed line");
        }
        let upright = page("0 w 20.3 10 m 20.3 90 l S 40.3 10 0 80 re S", "", "", vec![]);
        let column = |x: f32| -> Vec<u8> { (-5..=5).map(|k| at(&upright, x + k as f32 / 4.0, 50.0)[0]).collect() };
        assert!(same(&column(20.3), &column(40.3)));
    }

    /// Parts that say what they stand for are found and copied as that, letter by letter where they can be.
    #[test]
    fn words_that_a_part_says_it_stands_for() {
        let read = |content: &str| {
            let d = page(&format!("BT /F 10 Tf 5 50 Td {content} ET"), "/Font << /F 5 0 R >> /Properties << /P << /ActualText (named) >> >>", "", vec![
                b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
            ]);
            let w = d.words(0);
            let letters: Vec<_> = w.letters.iter().map(|l| (w.text[l.start as usize..l.end as usize].to_owned(), l.place[0])).collect();
            (w.text.clone(), letters)
        };
        let words = |content: &str| read(content).0;
        assert_eq!(words("(e) Tj /Span << /ActualText (ffi) >> BDC (#) Tj EMC (cient) Tj"), "efficient");
        assert_eq!(words("(a) Tj /Span /P BDC (xyzzy) Tj EMC (b) Tj"), "anamedb");
        assert_eq!(words("/Span << /ActualText <FEFF1EC71ECD> >> BDC (??) Tj EMC"), "ệọ");
        assert_eq!(words("/Span << /ActualText (soft\\223 end) >> BDC (soft- end) Tj EMC"), "softﬁ end");
        assert_eq!(words("/Span << /ActualText <FEFFFEFF0041009F> >> BDC (?) Tj EMC (\\237) Tj"), "A\u{178}", "no characters that only steer");
        // Parts within parts, one that never ends, and one with nothing to say.
        assert_eq!(words("/Span << /ActualText (one) >> BDC /Span << /ActualText (no) >> BDC (12) Tj EMC (3) Tj EMC (4) Tj"), "one4");
        assert_eq!(words("(a) Tj /Span << /ActualText (rest) >> BDC (bcd) Tj"), "arest");
        assert_eq!(words("EMC EMC /Span << /ActualText () >> BDC (kept) Tj EMC"), "kept");
        assert_eq!(words("/P << /ActualText (two words) >> BDC (two) Tj 0 -20 Td (words) Tj EMC"), "two\nwords", "the same words keep their lines");
        // Fewer letters than shapes, more, and none drawn at all.
        let (_, few) = read("/Span << /ActualText (AB) >> BDC (abcd) Tj EMC");
        assert_eq!(few.len(), 2);
        assert!(few[0].1 < few[1].1);
        assert_eq!(read("/Span << /ActualText (abcdef) >> BDC (xy) Tj EMC").1.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["abc", "def"]);
        assert_eq!(words("/Span << /ActualText (nothing) >> BDC EMC (x) Tj"), "x");
        // Read from right to left, drawn from left to right.
        let (text, hebrew) = read("/Span << /ActualText <FEFF05D005D105D2> >> BDC (abc) Tj EMC");
        assert_eq!(text, "אבג");
        assert!(hebrew[0].1 > hebrew[1].1 && hebrew[1].1 > hebrew[2].1, "{hebrew:?}");
    }

    #[test]
    fn marks_without_a_picture_are_drawn() {
        let marks = "/Annots [<< /Type /Annot /Subtype /Highlight /Rect [10 40 90 60] /C [1 1 0] /QuadPoints [10 60 90 60 10 40 90 40] >> \
            << /Type /Annot /Subtype /Square /Rect [10 70 30 90] /IC [0 0 1] /C [1 0 0] /BS << /W 4 >> >> \
            << /Type /Annot /Subtype /Underline /Rect [10 10 90 20] /C [0 1 0] >> \
            << /Type /Annot /Subtype /Ink /Rect [50 70 90 90] /C [1 0 0] /BS << /W 4 >> /InkList [[50 80 90 80]] >> \
            << /Type /Annot /Subtype /Text /Rect [70 25 70 25] /Contents (note) >> \
            << /Type /Annot /Subtype /FreeText /Rect [10 22 60 38] /C [0 1 1] /DA (/X 12 Tf 1 0 0 rg) /Contents (HHHH HHHH) >> \
            << /Type /Annot /Subtype /Square /Rect [40 70 45 90] /IC [0 0 1] /F 2 >>]";
        let d = page("0 g 40 45 20 10 re f", "", marks, vec![]);
        assert_eq!((at(&d, 20.0, 42.0), at(&d, 50.0, 50.0)), ([255, 255, 0], [0, 0, 0]));
        assert_eq!((at(&d, 20.0, 80.0), at(&d, 12.0, 80.0)), ([0, 0, 255], [255, 0, 0]));
        assert_eq!((at(&d, 50.0, 11.0), at(&d, 70.0, 80.0)), ([0, 255, 0], [255, 0, 0]));
        assert_eq!(at(&d, 42.0, 80.0), [255; 3], "a hidden one");
        assert_eq!((at(&d, 88.0, 44.0), at(&d, 71.0, 25.5)), ([255, 255, 0], [255; 3]), "the sign of a note");
        assert_eq!((at(&d, 57.0, 35.0), at(&d, 13.7, 30.0)), ([0, 255, 255], [255, 0, 0]), "a text without a picture");
        // One that must not turn with its page keeps its upper left corner and stands upright.
        let form = stream("/Type /XObject /Subtype /Form /BBox [0 0 10 20]", b"1 0 0 rg 0 0 10 20 re f");
        let d = page("", "", "/Rotate 90 /Annots [<< /Type /Annot /Subtype /Stamp /F 20 /Rect [40 30 50 50] /AP << /N 5 0 R >> >>]", vec![form]);
        let p = d.paint(0, 3.0, 0, 0, 400, 400).unwrap();
        // On the turned page x is what y was.
        let red = |x: usize, y: usize| p.data[(y * 400 + x) * 4..][..3] == [255, 0, 0];
        assert!(red(50 * 4 + 20, 40 * 4 + 40) && !red(50 * 4 - 20, 40 * 4 + 20) && !red(50 * 4 + 60, 40 * 4 + 20));
    }

    #[test]
    fn layers_for_paper_stay_away() {
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [5 0 R 6 0 R] /D << /OFF [6 0 R] >> >> >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Resources << /Properties << /A 5 0 R /B 6 0 R /C 7 0 R >> >> >>".to_vec(),
        ];
        objects.push(stream("", b"/OC /A BDC 0 0 20 20 re f EMC /OC /B BDC 30 0 20 20 re f EMC /OC /C BDC 60 0 20 20 re f EMC"));
        objects.push(b"<< /Type /OCG /Name (Print) /Usage << /View << /ViewState /OFF >> >> >>".to_vec());
        objects.push(b"<< /Type /OCG /Name (Off) >>".to_vec());
        objects.push(b"<< /Type /OCMD /VE [/And [/Not 5 0 R] [/Not 6 0 R]] >>".to_vec());
        let d = file(objects);
        assert_eq!([10.0, 40.0, 70.0].map(|x| at(&d, x, 10.0)[0]), [255, 255, 0]);
    }

    /// A font with the glyphs: nothing, nothing, a square of the whole height.
    fn squares(ordered: bool, format: u16) -> Vec<u8> {
        let glyph: Vec<u8> = [1i16, 0, 0, 1000, 1000, 3, 0].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<_>>().into_iter()
            .chain([1; 4]).chain([0i16, 0, 1000, 0, 0, 1000, 0, -1000].iter().flat_map(|v| v.to_be_bytes())).chain([0, 0]).collect();
        let n = glyph.len() as u32;
        // Out of order: the second one begins after the third.
        let (glyf, loca) = if ordered { (glyph, [0, 0, 0, n]) } else { ([glyph, vec![0; 4]].concat(), [n, n, 0, n]) };
        let words = |v: &[i32]| v.iter().flat_map(|v| (*v as i16).to_be_bytes()).collect::<Vec<u8>>();
        let mut head = words(&[1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000]);
        head.extend([0; 16]);
        head.extend(words(&[0, 0, 1000, 1000, 0, 8, 2, format as i32, 0]));
        let mut maxp = words(&[1, 0, 3, 4, 1]);
        maxp.extend([0; 22]);
        let tables: Vec<(&str, Vec<u8>)> = vec![
            ("glyf", glyf),
            ("head", head),
            ("hhea", words(&[1, 0, 1000, 0, 0, 1000, 0, 0, 1000, 1, 0, 0, 0, 0, 0, 0, 0, 3])),
            ("hmtx", words(&[1000, 0, 1000, 0, 1000, 0])),
            ("loca", loca.iter().flat_map(|v| v.to_be_bytes()).collect()),
            ("maxp", maxp),
        ];
        let mut out = [&[0, 1, 0, 0][..], &words(&[6, 64, 2, 32])].concat();
        let mut place = 12 + 16 * tables.len() as u32;
        for (tag, t) in &tables {
            out.extend(tag.bytes().chain([0; 4]).chain(place.to_be_bytes()).chain((t.len() as u32).to_be_bytes()));
            place += t.len().next_multiple_of(4) as u32;
        }
        for (_, mut t) in tables {
            t.resize(t.len().next_multiple_of(4), 0);
            out.extend(t);
        }
        out
    }

    #[test]
    fn fonts_with_a_wrong_table_of_glyphs() {
        for (ordered, format) in [(true, 1), (false, 1), (true, 256)] {
            let more = vec![
                b"<< /Type /Font /Subtype /Type0 /BaseFont /Q /Encoding /Identity-H /DescendantFonts [6 0 R] >>".to_vec(),
                b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Q /DW 1000 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 7 0 R >>".to_vec(),
                b"<< /Type /FontDescriptor /FontName /Q /Flags 4 /FontFile2 8 0 R >>".to_vec(),
                stream("", &squares(ordered, format)),
            ];
            let d = page("BT /F 40 Tf 10 10 Td <00010002> Tj ET", "/Font << /F 5 0 R >>", "", more);
            assert_eq!((at(&d, 30.0, 30.0), at(&d, 70.0, 30.0)), ([255; 3], [0; 3]), "{ordered} {format}");
        }
    }

    #[test]
    fn text_that_no_map_explains() {
        // A Type 3 font: its shapes have no names that say anything, so a letter counts by its code.
        let shape = stream("", b"1000 0 0 0 1000 1000 d1 0 0 1000 1000 re f");
        let font = "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1000 1000] /FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << /g1 6 0 R >> \
            /Encoding << /Type /Encoding /Differences [72 /g1 105 /g1] >> /FirstChar 72 /LastChar 105 /Widths [1000 WIDTHS 1000] /Resources << >> >>"
            .replace("WIDTHS", &"0 ".repeat(32));
        let d = page("BT /F 20 Tf 10 10 Td (Hi) Tj ET", "/Font << /F 5 0 R >>", "", vec![font.into_bytes(), shape]);
        assert_eq!(d.words(0).text, "Hi");
        // The same words drawn again beside themselves are there once.
        let twice = "BT /F 20 Tf 10 50 Td (Bold) Tj 0.4 0 Td (Bold) Tj -0.4 -20 Td (and on) Tj ET BT /F 20 Tf 10.3 50.2 Td (Bold) Tj ET";
        let d = page(twice, "/Font << /F << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >>", "", vec![]);
        assert_eq!(d.words(0).text, "Bold\nand on");
    }

    #[test]
    fn pages_of_every_size() {
        for (media, size) in [("[0 0 0 0]", (816.0, 1056.0)), ("[0 0 20000 100]", (20000.0 / 0.75, 100.0 / 0.75)), ("[100 200 0 0]", (100.0 / 0.75, 200.0 / 0.75))] {
            let objects = vec![
                b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
                format!("<< /Type /Page /Parent 2 0 R /MediaBox {media} /Resources << >> >>").into_bytes(),
            ];
            let d = file(objects);
            assert!((d.pages[0].0 - size.0).abs() < 1.0 && (d.pages[0].1 - size.1).abs() < 1.0, "{media}: {:?}", d.pages[0]);
        }
    }

    #[test]
    fn words_and_links() {
        let d = sample();
        assert_eq!(d.words(0).text, "Hello wide\nkerned text\nSecond\ncolumn");
        assert_eq!(d.words(1).text, "Hello again");
        let l = &d.words(0).letters[0];
        assert!((l.place[0] - 96.0).abs() < 0.1, "{l:?}");
        let targets: Vec<_> = d.words(0).links.iter().map(|l| l.1.clone()).collect();
        assert_eq!(targets[0], Target::Web("https://example.com/a".into()));
        assert_eq!(targets[1], Target::Page(1, 528.0));
        assert!(matches!(targets[2], Target::Page(1, y) if (y - 122.67).abs() < 0.1));
    }

    #[test]
    fn broken_files() {
        for b in [&b""[..], b"%PDF-1.4", b"not a pdf at all"] {
            assert!(Document::open(Arc::new(b.to_vec())).is_err());
        }
    }

    #[test]
    fn a_view() {
        let c = Color::rgb(1, 2, 3);
        let colors = Colors { surface: c, foreground: c, accent: c, error: c, light: c, dark: c, checker: (c, c), data: Default::default() };
        let mut v = PdfView::new(sample(), colors, Arc::new(|| {}));
        v.resize(840, 300, 1.0, 1.0);
        // The page is 816 wide and stands 12 from the edge at the size it has.
        let at = |x: f32, y: f32| (12.0 + x * 96.0 / 72.0, 12.0 + (792.0 - y) * 96.0 / 72.0);
        let ((x0, y0), (x1, y1)) = (at(73.0, 724.0), at(140.0, 704.0));
        v.press(x0, y0, 1);
        v.drag(x1, y1);
        assert_eq!(v.release(x1, y1), None);
        assert_eq!(v.selected_text().unwrap(), "Hello wide\nkerned text");
        v.press(x1, y1, 2);
        assert_eq!(v.selected_text().unwrap(), "text");
        assert_eq!(v.pointer(x0, y0), Pointer::Hand);
        v.press(x0, y0, 1);
        assert_eq!(v.release(x0, y0), Some(crate::Action::Link("https://example.com/a".into())));
        // The link to the second page goes there.
        let (x, y) = at(350.0, 725.0);
        v.press(x, y, 1);
        assert_eq!(v.release(x, y), None);
        assert_eq!(v.extent().y, 12.0 + 1056.0 + 10.0 + 528.0 - 12.0);
        // Both pages have the word.
        v.scroll_to(0.0, 0.0);
        v.find(Some(&Finder::new("hello", Options::default()).unwrap()));
        let mut px = vec![0; 840 * 300 * 4];
        for _ in 0..200 {
            v.paint(&mut Canvas::new(&mut px, 840, 300));
            if v.found().1 == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(v.found(), (0, 2));
        v.find_step(true);
        assert!(v.extent().y > 600.0);
        v.zoom(5.0, 400.0, 150.0);
        assert!(v.extent().width > 840.0);
        v.zoom_reset();
        assert_eq!(v.extent().width, 840.0);
        v.select_all();
        assert_eq!(v.selected_text().unwrap(), "Hello wide\nkerned text\nSecond\ncolumn\nHello again");
    }
}
