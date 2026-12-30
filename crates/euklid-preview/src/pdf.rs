//! PDF files: their pages as pictures, their text and their links.
use crate::draw::Picture;
use hayro::hayro_interpret::hayro_syntax::object::{Array, Dict, Name, Object, ObjectIdentifier, Rect as PdfRect, String as PdfString};
use hayro::hayro_interpret::kurbo::{Affine, BezPath, Point, Rect as BRect};
use hayro::hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, RectExt, SoftMask, TransformExt};
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{self, Pixmap, RenderContext};
use hayro::{render_into, RenderCache, RenderSettings};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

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
}

impl Document {
    pub fn open(bytes: Arc<Vec<u8>>) -> Result<Arc<Self>, String> {
        let load = || Pdf::new(bytes);
        let pdf = catch_unwind(AssertUnwindSafe(load)).map_err(|_| "This PDF could not be read.".to_owned())?.map_err(|e| match e {
            LoadPdfError::Decryption(_) => "This PDF is protected with a password, so it is not shown.".to_owned(),
            _ => "This PDF is damaged and could not be read.".to_owned(),
        })?;
        let size = |(w, h): (f32, f32)| {
            // A page without a usable size is laid out as US Letter.
            let fine = (1.0..14_400.0).contains(&w) && (1.0..14_400.0).contains(&h);
            let (w, h) = if fine { (w, h) } else { (612.0, 792.0) };
            (w * PX as f32, h * PX as f32)
        };
        let pages: Vec<_> = pdf.pages().iter().map(|p| size(p.render_dimensions())).collect();
        if pages.is_empty() {
            return Err("This PDF has no pages.".into());
        }
        if pages.len() > MAX_PAGES {
            return Err(format!("This PDF has more than {MAX_PAGES} pages, so it is not shown."));
        }
        let words = (0..pages.len()).map(|_| OnceLock::new()).collect();
        Ok(Arc::new(Self { pdf, pages, words, read: AtomicUsize::new(0), reading: AtomicBool::new(false), numbers: OnceLock::new() }))
    }

    /// The part of a page `w` × `h` pixels large at `x`, `y`, when the page is shown `scale` pixels to the CSS pixel.
    /// Slow; meant for a thread of its own.
    pub fn paint(&self, page: usize, scale: f32, x: u32, y: u32, w: u32, h: u32) -> Option<Picture> {
        let p = self.pdf.pages().get(page)?;
        let (w, h) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);
        let t = Affine::translate((-(x as f64), -(y as f64))) * Affine::scale(scale as f64 * PX) * p.initial_transform(true).to_kurbo();
        let draw = || {
            let mut c = RenderContext::new(w, h);
            render_into(p, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &mut c, t);
            c.flush();
            let mut map = Pixmap::new(w, h);
            let start = vello_cpu::RasterizerSettings { target_init: vello_cpu::TargetInit::Clear(WHITE), ..Default::default() };
            c.render_with(&mut map, &mut vello_cpu::Resources::default(), start);
            map
        };
        let map = catch_unwind(AssertUnwindSafe(draw)).ok()?;
        Some(Picture { width: w as u32, height: h as u32, data: Arc::new(map.data_as_u8_slice().to_vec()) })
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
        let t = Affine::scale(PX) * p.initial_transform(true).to_kurbo();
        let (w, h) = self.pages[page];
        let cache = InterpreterCache::new();
        let mut c = Context::new(t, BRect::new(0.0, 0.0, w as f64, h as f64), &cache, p.xref(), InterpreterSettings::default());
        let mut d = Reader { out: Words::default(), last: None, size: (w as f64, h as f64) };
        interpret_page(p, &mut c, &mut d);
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
            let at = Affine::scale(PX) * p.initial_transform(true).to_kurbo() * Point::new(0.0, v as f64);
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
        if let Some(l) = self.last {
            let d = start - l.end;
            let (ahead, off) = (d.dot(along), d.cross(along).abs());
            let big = size.max(l.size);
            // A letter drawn twice, a little to the side, is a bold one.
            if l.char == first && (start - l.start).hypot() < 0.12 * size {
                return;
            }
            let ends = self.out.text.ends_with(char::is_whitespace);
            if off > 0.6 * big || ahead < -1.2 * big {
                while self.out.text.ends_with(' ') {
                    self.out.text.pop();
                    let n = self.out.text.len() as u32;
                    self.out.letters.pop_if(|l| l.end > n);
                }
                self.out.text.push('\n');
            } else if ahead > 0.18 * size && !ends && !text.starts_with(char::is_whitespace) {
                self.out.text.push(' ');
            }
        }
        let corners = [(0.0, -220.0), (0.0, 880.0), (advance, -220.0), (advance, 880.0)].map(|p| t * Point::from(p));
        let least = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::MAX, f64::min) as f32;
        let most = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::MIN, f64::max) as f32;
        let from = self.out.text.len() as u32;
        self.out.text.push_str(text);
        self.out.letters.push(Letter { place: [least(|p| p.x), least(|p| p.y), most(|p| p.x), most(|p| p.y)], start: from, end: self.out.text.len() as u32 });
        self.last = Some(Last { end, start, size, char: first });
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
                None => continue,
            };
            let text = text.replace(['\r', '\n', '\t', '\u{a0}'], " ").replace(['\0', '\u{ad}'], "");
            if !text.is_empty() {
                self.letter(&text, props.transform * g.transform(), advance.unwrap_or(500.0) as f64);
            }
        }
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
        let mut pdf = "%PDF-1.4\n".to_owned();
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(pdf.len());
            pdf += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let start = pdf.len();
        pdf += &format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        at.iter().for_each(|a| pdf += &format!("{a:010} 00000 n \n"));
        pdf += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", at.len() + 1);
        Document::open(Arc::new(pdf.into_bytes())).unwrap()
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
        let colors = Colors { surface: c, foreground: c, accent: c, error: c, light: c, dark: c, checker: (c, c) };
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
