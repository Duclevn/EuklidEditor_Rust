//! A document as a PDF on A4 paper: the page's own layout, cut into sheets between its lines. Text stays text,
//! diagrams stay drawings, links work, and the headings are the PDF's outline.
use super::*;
use krilla::action::{Action as PdfAction, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::{Destination, XyzDestination};
use krilla::geom::{Path as PdfPath, PathBuilder as PdfPathBuilder, Point, Rect as PdfRect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Stroke as PdfStroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};
use resvg::usvg;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Millimetres in points.
const MM: f32 = 72.0 / 25.4;
const PAPER: (f32, f32) = (210.0 * MM, 297.0 * MM);
const MARGIN: f32 = 18.0 * MM;
/// From the bottom of the paper to the line the page number stands on.
const FOOTER: f32 = 10.0 * MM;
/// A CSS pixel of the layout in points: text of 16 pixels is 10.5 points on paper.
const UNIT: f32 = 10.5 / 16.0;
/// The layout is made this much larger, so that formulas and pictures are sharp.
const DETAIL: f32 = 4.0;

pub struct Request {
    pub blocks: Vec<Block>,
    pub theme: Theme,
    pub folder: Option<PathBuf>,
    pub title: String,
}

/// The PDF and how many pages it has. `None` when it was called off.
pub fn export(r: Request, stop: &AtomicBool) -> Result<Option<(Vec<u8>, usize)>, String> {
    let _page = euklid_paint::as_page();
    let mut page = Page::new(r.theme, || {});
    page.shop.print = true;
    page.set_folder(r.folder);
    page.set_blocks(r.blocks);
    let content = (PAPER.0 - 2.0 * MARGIN, PAPER.1 - 2.0 * MARGIN);
    let px = DETAIL / UNIT;
    page.resize((content.0 * px).floor() as u32, 1000, DETAIL);
    // Everything is laid out, and the diagrams are drawn.
    while page.work(Duration::from_millis(200)) || page.is_waiting() {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let cuts = page.cuts(content.1 * px);
    let pages = cuts.len() - 1;
    let sheet_of = |y: f32| cuts[1..].partition_point(|c| *c <= y).min(pages - 1);
    let place = |y: f32| {
        let n = sheet_of(y);
        XyzDestination::new(n, Point::from_xy(MARGIN, MARGIN + (y - cuts[n]) / px - 6.0))
    };
    let mut doc = krilla::Document::new();
    let mut fonts = HashMap::new();
    for n in 0..pages {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let (from, to) = (cuts[n], cuts[n + 1]);
        let mut sheet = doc.start_page_with(PageSettings::new(Size::from_wh(PAPER.0, PAPER.1).ok_or("paper")?));
        let mut links = vec![];
        {
            let mut s = sheet.surface();
            // A little room at the sides for what stands out of the text, like the panel behind code.
            let clip = rect_path(MARGIN - 6.0, MARGIN - 0.8, content.0 + 12.0, (to - from) / px + 1.6);
            if let Some(clip) = &clip {
                s.push_clip_path(clip, &FillRule::NonZero);
            }
            s.push_transform(&Transform::from_row(1.0 / px, 0.0, 0.0, 1.0 / px, MARGIN, MARGIN - from / px));
            for slot in &page.slots {
                if slot.y + slot.height < from || slot.y > to {
                    continue;
                }
                let Some(l) = &slot.laid else { continue };
                let mut pen = Pen { s: &mut s, fonts: &mut fonts, theme: &page.shop.theme, k: DETAIL };
                for i in &l.items {
                    let r = Rect::new(i.rect.x, i.rect.y + slot.y, i.rect.w, i.rect.h);
                    if r.bottom() >= from && r.y < to - 1.0 {
                        pen.item(&i.shape, r, &l.text, (from, to));
                    }
                }
                links.extend(slot_links(l, slot.y, (from, to)));
            }
            s.pop();
            if clip.is_some() {
                s.pop();
            }
            let number = format!("{} / {pages}", n + 1);
            let style = SpanStyle::new(FontKind::Ui, 8.5, page.shop.theme.muted);
            let l = with_text(|t| t.line(&number, &[], style));
            let base = l.lines().next().map_or(8.0, |l| l.metrics().baseline);
            let mut pen = Pen { s: &mut s, fonts: &mut fonts, theme: &page.shop.theme, k: 1.0 };
            pen.text(&l, (PAPER.0 - l.width()) / 2.0, PAPER.1 - FOOTER - base, &number, (0.0, PAPER.1));
        }
        for (r, link) in links {
            let target = if let Some(id) = link.strip_prefix('#') {
                match page.anchor(id) {
                    Some(y) => Target::Destination(Destination::Xyz(place(y))),
                    None => continue,
                }
            } else if ["https://", "http://", "mailto:"].iter().any(|p| link.starts_with(p)) {
                Target::Action(PdfAction::Link(LinkAction::new(link)))
            } else {
                // A file beside the document isn't beside the PDF.
                continue;
            };
            let at = |x: f32| MARGIN + x / px;
            if let Some(r) = PdfRect::from_ltrb(at(r.x), at(r.y - from), at(r.right()), at(r.bottom() - from)) {
                sheet.add_annotation(Annotation::new_link(LinkAnnotation::new(r, target), None));
            }
        }
    }
    if let Some(o) = page.outline(place) {
        doc.set_outline(o);
    }
    doc.set_metadata(Metadata::new().title(r.title).creator("Euklid Editor".into()));
    let bytes = doc.finish().map_err(|e| format!("The PDF could not be written: {e:?}"))?;
    Ok(Some((bytes, pages)))
}

/// Where the links of a block are on a sheet.
fn slot_links(l: &Laid, top: f32, (from, to): (f32, f32)) -> Vec<(Rect, String)> {
    let mut out = vec![];
    for i in &l.items {
        let Shape::Text { layout, range, .. } = &i.shape else { continue };
        let mut places = Boxes::new(layout);
        for (g, link) in &l.links {
            let g = g.start.max(range.start)..g.end.min(range.end);
            if g.start < g.end {
                for b in places.of(g.start - range.start..g.end - range.start) {
                    out.push((Rect::new(i.rect.x + b.x, i.rect.y + top + b.y, b.w, b.h), link.clone()));
                }
            }
        }
    }
    for (r, a) in &l.hot {
        if let Action::Link(link) = a {
            out.push((Rect::new(r.x, r.y + top, r.w, r.h), link.clone()));
        }
    }
    out.retain(|(r, _)| r.y >= from - 1.0 && r.bottom() <= to + 1.0);
    out
}

impl Page {
    fn anchor(&self, id: &str) -> Option<f32> {
        self.slots.iter().find_map(|s| s.laid.as_ref()?.anchors.iter().find(|a| a.1 == id).map(|a| a.0 + s.y))
    }

    fn outline(&self, place: impl Fn(f32) -> XyzDestination) -> Option<Outline> {
        let heads: Vec<(u8, &str, f32)> = self
            .slots
            .iter()
            .filter_map(|s| match &s.block.kind {
                Kind::Heading(n, r, _) if !r.text.trim().is_empty() => Some((*n, r.text.trim(), s.y)),
                _ => None,
            })
            .collect();
        fn children(heads: &[(u8, &str, f32)], place: &impl Fn(f32) -> XyzDestination) -> Vec<OutlineNode> {
            let mut out = vec![];
            let mut i = 0;
            while i < heads.len() {
                let end = heads[i + 1..].iter().position(|h| h.0 <= heads[i].0).map_or(heads.len(), |p| i + 1 + p);
                let mut node = OutlineNode::new(heads[i].1.into(), place(heads[i].2));
                children(&heads[i + 1..end], place).into_iter().for_each(|c| node.push_child(c));
                out.push(node);
                i = end;
            }
            out
        }
        let mut o = Outline::new();
        children(&heads, &place).into_iter().for_each(|c| o.push_child(c));
        (!heads.is_empty()).then_some(o)
    }

    /// Where the document is cut: 0, the end of each sheet, the end. A cut goes between lines, never through a line
    /// or a picture that fits on a sheet, and a heading stays with what follows it.
    fn cuts(&self, sheet: f32) -> Vec<f32> {
        let mut whole: Vec<(f32, f32)> = vec![];
        let mut heading: Option<f32> = None;
        for s in &self.slots {
            let Some(l) = &s.laid else { continue };
            let mut first: Option<f32> = None;
            if matches!(s.block.kind, Kind::Diagram { .. }) {
                whole.push((s.y, s.y + s.height));
            }
            for i in &l.items {
                let top = s.y + i.rect.y;
                match &i.shape {
                    Shape::Text { layout, .. } => {
                        for line in layout.lines() {
                            let m = line.metrics();
                            let b = (top + m.block_min_coord, top + m.block_max_coord);
                            first = Some(first.map_or(b.1, |f: f32| f.min(b.1)));
                            whole.push(b);
                        }
                    }
                    // A cell of a table, unless it is a long one.
                    Shape::Edge { radius, .. } if *radius == 0.0 && i.rect.h < sheet * 0.3 => whole.push((top, top + i.rect.h - 2.0 * self.shop.k)),
                    Shape::Fill { .. } | Shape::Edge { .. } => {}
                    _ => {
                        let b = (top, top + i.rect.h);
                        first = Some(first.map_or(b.1, |f: f32| f.min(b.1)));
                        whole.push(b);
                    }
                }
            }
            if let (Some(h), Some(f)) = (heading, first) {
                whole.push((h, f));
            }
            heading = match s.block.kind {
                Kind::Heading(..) => Some(heading.unwrap_or(s.y)),
                _ => None,
            };
            if let (Kind::Code { language, .. }, Some(_)) = (&s.block.kind, first) {
                // The name of the language stays with the first line.
                if !language.is_empty() {
                    whole.push((s.y, s.y + self.shop.px(30.0 + 16.0 + 24.0)));
                }
            }
        }
        whole.retain(|b| b.1 - b.0 < sheet * 0.95);
        whole.sort_by(|a, b| a.0.total_cmp(&b.0));
        let end = self.slots.last().map_or(0.0, |s| s.y + s.height);
        let start = self.slots.first().map_or(0.0, |s| s.y);
        let mut cuts = vec![start];
        loop {
            let from = *cuts.last().unwrap();
            if from + sheet >= end {
                cuts.push(end.max(from + 1.0));
                return cuts;
            }
            let mut cut = from + sheet;
            // Each move up can meet another box; boxes begin before the cut, so walk down the sorted list.
            let mut i = whole.partition_point(|b| b.0 < cut);
            while i > 0 {
                i -= 1;
                let b = whole[i];
                if b.1 > cut + 0.5 && b.0 < cut {
                    cut = b.0;
                }
                if b.0 < from - sheet {
                    break;
                }
            }
            if cut < from + sheet * 0.1 {
                cut = from + sheet;
            }
            cuts.push(cut);
        }
    }
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<PdfPath> {
    let mut p = PdfPathBuilder::new();
    p.push_rect(PdfRect::from_xywh(x, y, w, h)?);
    p.finish()
}
fn round_path(r: Rect, radius: f32) -> Option<PdfPath> {
    let d = radius.min(r.w / 2.0).min(r.h / 2.0);
    if d <= 0.0 {
        return rect_path(r.x, r.y, r.w, r.h);
    }
    // How far a curve's handles are from its corner, for a quarter of a circle.
    let c = d * 0.4477;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let mut p = PdfPathBuilder::new();
    p.move_to(x0 + d, y0);
    p.line_to(x1 - d, y0);
    p.cubic_to(x1 - c, y0, x1, y0 + c, x1, y0 + d);
    p.line_to(x1, y1 - d);
    p.cubic_to(x1, y1 - c, x1 - c, y1, x1 - d, y1);
    p.line_to(x0 + d, y1);
    p.cubic_to(x0 + c, y1, x0, y1 - c, x0, y1 - d);
    p.line_to(x0, y0 + d);
    p.cubic_to(x0, y0 + c, x0 + c, y0, x0 + d, y0);
    p.close();
    p.finish()
}
fn opacity(v: f32) -> NormalizedF32 {
    NormalizedF32::new(v.clamp(0.0, 1.0)).unwrap_or(NormalizedF32::ONE)
}
fn fill(c: Color) -> Fill {
    Fill { paint: rgb::Color::new(c.r, c.g, c.b).into(), opacity: opacity(c.a as f32 / 255.0), rule: FillRule::NonZero }
}
fn stroke(c: Color, width: f32) -> PdfStroke {
    PdfStroke { paint: rgb::Color::new(c.r, c.g, c.b).into(), width, opacity: opacity(c.a as f32 / 255.0), ..Default::default() }
}

type FontKey = (u64, u32, Vec<(u32, u32)>);

struct Pen<'a, 'b> {
    s: &'a mut Surface<'b>,
    fonts: &'a mut HashMap<FontKey, Option<Font>>,
    theme: &'a Theme,
    k: f32,
}

impl Pen<'_, '_> {
    fn path(&mut self, p: Option<PdfPath>, f: Option<Fill>, s: Option<PdfStroke>) {
        if let Some(p) = p {
            self.s.set_fill(f);
            self.s.set_stroke(s);
            self.s.draw_path(&p);
        }
    }

    fn item(&mut self, shape: &Shape, r: Rect, text: &str, view: (f32, f32)) {
        let k = self.k;
        match shape {
            Shape::Fill { radius, color } => self.path(round_path(Rect::new(r.x, r.y, r.w, r.h.max(1.0)), *radius), Some(fill(*color)), None),
            // Neighbouring cells share a line.
            Shape::Edge { radius, width, color } => self.path(round_path(if *radius == 0.0 { r.inset(width / 2.0) } else { r }, *radius), None, Some(stroke(*color, *width))),
            Shape::Text { layout, range, own } => self.text(layout, r.x, r.y, own.as_deref().unwrap_or(&text[range.clone()]), view),
            Shape::Picture(p) => self.picture(p, r),
            Shape::Diagram(d) => self.drawing(d, r),
            // A PDF isn't exported to a PDF.
            Shape::Check(on) | Shape::Box(on) => {
                let b = Rect::new(r.x, r.y, (14.0 * k).min(r.w), (14.0 * k).min(r.h));
                if *on {
                    self.path(round_path(b, 3.0 * k), Some(fill(self.theme.accent)), None);
                    let mut p = PdfPathBuilder::new();
                    p.move_to(b.x + b.w * 0.24, b.y + b.h * 0.52);
                    p.line_to(b.x + b.w * 0.43, b.y + b.h * 0.71);
                    p.line_to(b.x + b.w * 0.77, b.y + b.h * 0.3);
                    self.path(p.finish(), None, Some(stroke(self.theme.background, 1.8 * k)));
                } else {
                    self.path(round_path(b, 3.0 * k), None, Some(stroke(self.theme.muted, k)));
                }
            }
            // Only the documentation of an API has them, and it is not printed.
            Shape::Chevron { .. } | Shape::Tick { .. } | Shape::Lock(_) => {}
            Shape::Triangle { open, color } => {
                let mut p = PdfPathBuilder::new();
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
                self.path(p.finish(), Some(fill(*color)), None);
            }
        }
    }

    fn font(&mut self, r: &parley::layout::Run<'_, Color>) -> Option<Font> {
        let f = r.font();
        let syn = r.synthesis();
        let vars: Vec<(Tag, f32)> = syn.variation_settings().iter().map(|(t, v)| (Tag::new(&t.to_be_bytes()), *v)).collect();
        let key = (f.data.id(), f.index, syn.variation_settings().iter().map(|(t, v)| (u32::from_be_bytes(t.to_be_bytes()), v.to_bits())).collect());
        self.fonts
            .entry(key)
            .or_insert_with(|| {
                let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(f.data.clone());
                Font::new_variable(data.into(), f.index, &vars)
            })
            .clone()
    }

    /// The lines of a text that stand between `from` and `to`.
    fn text(&mut self, l: &Layout, x: f32, y: f32, text: &str, (from, to): (f32, f32)) {
        for line in l.lines() {
            let m = line.metrics();
            let middle = y + (m.block_min_coord + m.block_max_coord) / 2.0;
            if middle < from || middle > to {
                continue;
            }
            // The runs of one shaping are cut where the style changes; their glyphs go on from one cut to the next.
            let mut used = (usize::MAX, 0);
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(g) = item else { continue };
                let run = g.run();
                if used.0 != run.index() {
                    used = (run.index(), 0);
                }
                let size = run.font_size();
                let (style, count) = (g.style(), g.glyphs().count());
                let ranges: Vec<Range<usize>> = run.visual_clusters().flat_map(|c| c.glyphs().map(move |_| c.text_range()).collect::<Vec<_>>()).skip(used.1).take(count).collect();
                used.1 += count;
                let baseline = y + g.baseline();
                let Some(font) = self.font(run) else { continue };
                let glyphs: Vec<KrillaGlyph> = g
                    .glyphs()
                    .zip(ranges)
                    .map(|(q, r)| KrillaGlyph {
                        glyph_id: GlyphId::new(q.id),
                        text_range: if r.end <= text.len() { r } else { 0..0 },
                        x_advance: q.advance / size,
                        x_offset: q.x / size,
                        y_offset: -q.y / size,
                        y_advance: 0.0,
                        location: None,
                    })
                    .collect();
                let syn = run.synthesis();
                self.s.set_fill(Some(fill(style.brush)));
                self.s.set_stroke(syn.embolden().then(|| stroke(style.brush, size / 28.0)));
                let start = Point::from_xy(x + g.offset(), baseline);
                let skew = syn.skew().unwrap_or(0.0);
                if skew != 0.0 {
                    let t = skew.to_radians().tan();
                    // Leans about the baseline.
                    self.s.push_transform(&Transform::from_row(1.0, 0.0, -t, 1.0, t * baseline, 0.0));
                }
                self.s.draw_glyphs(start, &glyphs, font, text, size, false);
                if skew != 0.0 {
                    self.s.pop();
                }
                let fm = run.font_metrics();
                for (d, off, wide) in [(&style.underline, fm.underline_offset, fm.underline_size), (&style.strikethrough, fm.strikethrough_offset, fm.strikethrough_size)] {
                    if let Some(d) = d {
                        let p = rect_path(x + g.offset(), baseline - d.offset.unwrap_or(off), g.advance(), d.size.unwrap_or(wide).max(0.5));
                        self.path(p, Some(fill(d.brush)), None);
                    }
                }
            }
        }
    }

    fn picture(&mut self, p: &Picture, r: Rect) {
        let mut data = p.data.as_ref().clone();
        for q in data.as_chunks_mut::<4>().0.iter_mut().filter(|q| q[3] != 0 && q[3] != 255) {
            let a = q[3] as u32;
            q[..3].iter_mut().for_each(|c| *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8);
        }
        let Some(size) = Size::from_wh(r.w, r.h) else { return };
        self.s.push_transform(&Transform::from_translate(r.x, r.y));
        self.s.draw_image(Image::from_rgba8(data, p.width, p.height), size);
        self.s.pop();
    }

    fn drawing(&mut self, d: &Drawing, r: Rect) {
        // What a PDF has no simple form for is painted instead.
        if !is_plain(d.tree().root()) {
            if let Some(p) = d.paint(r.w / d.width) {
                self.picture(&p, r);
            }
            return;
        }
        self.s.push_transform(&Transform::from_row(r.w / d.width, 0.0, 0.0, r.h / d.height, r.x, r.y));
        self.group(d.tree().root(), 1.0);
        self.s.pop();
    }

    fn group(&mut self, g: &usvg::Group, over: f32) {
        let over = over * g.opacity().get();
        for n in g.children() {
            match n {
                usvg::Node::Group(g) => self.group(g, over),
                usvg::Node::Text(t) => self.group(t.flattened(), over),
                usvg::Node::Path(p) if p.is_visible() => self.svg_path(p, over),
                _ => {}
            }
        }
    }

    fn svg_path(&mut self, p: &usvg::Path, over: f32) {
        use resvg::tiny_skia::PathSegment as S;
        let mut b = PdfPathBuilder::new();
        for s in p.data().segments() {
            match s {
                S::MoveTo(a) => b.move_to(a.x, a.y),
                S::LineTo(a) => b.line_to(a.x, a.y),
                S::QuadTo(a, c) => b.quad_to(a.x, a.y, c.x, c.y),
                S::CubicTo(a, c, d) => b.cubic_to(a.x, a.y, c.x, c.y, d.x, d.y),
                S::Close => b.close(),
            }
        }
        let color = |p: &usvg::Paint| match p {
            usvg::Paint::Color(c) => Some(Color::rgb(c.red, c.green, c.blue)),
            _ => None,
        };
        let f = p.fill().and_then(|f| {
            let rule = if f.rule() == usvg::FillRule::EvenOdd { FillRule::EvenOdd } else { FillRule::NonZero };
            Some(Fill { opacity: opacity(f.opacity().get() * over), rule, ..fill(color(f.paint())?) })
        });
        let s = p.stroke().and_then(|s| {
            Some(PdfStroke {
                opacity: opacity(s.opacity().get() * over),
                miter_limit: s.miterlimit().get(),
                line_cap: match s.linecap() {
                    usvg::LineCap::Butt => LineCap::Butt,
                    usvg::LineCap::Round => LineCap::Round,
                    usvg::LineCap::Square => LineCap::Square,
                },
                line_join: match s.linejoin() {
                    usvg::LineJoin::Round => LineJoin::Round,
                    usvg::LineJoin::Bevel => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                },
                dash: s.dasharray().map(|a| StrokeDash { array: a.to_vec(), offset: s.dashoffset() }),
                ..stroke(color(s.paint())?, s.width().get())
            })
        });
        if f.is_none() && s.is_none() {
            return;
        }
        let t = p.abs_transform();
        self.s.push_transform(&Transform::from_row(t.sx, t.ky, t.kx, t.sy, t.tx, t.ty));
        self.path(b.finish(), f, s);
        self.s.pop();
    }
}

/// Whether a drawing is only shapes and letters in plain colours.
fn is_plain(g: &usvg::Group) -> bool {
    let plain = |p: Option<&usvg::Paint>| p.is_none_or(|p| matches!(p, usvg::Paint::Color(_)));
    g.clip_path().is_none()
        && g.mask().is_none()
        && g.filters().is_empty()
        && g.blend_mode() == usvg::BlendMode::Normal
        && (g.opacity().get() == 1.0 || g.children().len() == 1)
        && g.children().iter().all(|n| match n {
            usvg::Node::Group(g) => is_plain(g),
            usvg::Node::Text(t) => is_plain(t.flattened()),
            usvg::Node::Path(p) => plain(p.fill().map(|f| f.paint())) && plain(p.stroke().map(|s| s.paint())),
            usvg::Node::Image(_) => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> (Vec<u8>, usize) {
        let r = Request { blocks: crate::markdown::parse(text), theme: Theme::plain(), folder: None, title: "Báo cáo".into() };
        export(r, &AtomicBool::new(false)).unwrap().unwrap()
    }

    #[test]
    fn a_short_and_a_long_document() {
        let (pdf, pages) = run("# Quý 4\n\nXin chào **thế giới**, `code` và [trang](https://example.com).\n\n| a | b |\n|--|--|\n| 1 | 2 |\n");
        assert_eq!(pages, 1);
        assert!(pdf.starts_with(b"%PDF-"));
        let d = crate::pdf::Document::open(Arc::new(pdf)).unwrap();
        assert!((d.pages[0].0 - 793.7).abs() < 0.5 && (d.pages[0].1 - 1122.5).abs() < 0.5);
        let long: String = (0..400).map(|i| format!("## Part {i}\n\nSome words here.\n\n")).collect();
        let (pdf, pages) = run(&long);
        assert!(pages > 15, "{pages}");
        assert_eq!(crate::pdf::Document::open(Arc::new(pdf)).unwrap().pages.len(), pages);
    }

    #[test]
    fn what_is_seen_and_selected_leads_to_its_lines() {
        let text = "# Head\n\nOne *two*.\n\n- a\n- b\n- c\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n\nLast words.\n";
        let mut p = Page::new(Theme::plain(), || {});
        p.set_blocks(crate::markdown::parse(text));
        p.resize(500, 2000, 1.0);
        while p.work(Duration::from_secs(1)) {}
        assert_eq!(p.source_lines(), Some((0, usize::MAX, false)));
        let lines: Vec<&str> = text.lines().collect();
        // Each word on its own, by the place where it is drawn.
        for (word, first, last) in [("Head", 0, 1), ("One", 2, 3), ("b", 5, 5), ("Last", 13, usize::MAX)] {
            let place = p.slots.iter().enumerate().find_map(|(i, s)| {
                let l = s.laid.as_ref()?;
                let at = l.text.split_inclusive('\n').scan(0, |n, t| {
                    *n += t.len();
                    Some((*n - t.len(), t.trim_end()))
                }).find(|t| t.1.starts_with(word))?.0;
                Some((i, at))
            });
            let (block, at) = place.unwrap_or_else(|| panic!("no {word}"));
            p.selection = Some((Place { block, at }, Place { block, at: at + word.len() }));
            assert_eq!(p.source_lines(), Some((first, last, true)), "{word}: {:?}", lines[first]);
        }
    }

    /// The quick way to where words stand says what parley says, in both directions and beside pictures.
    #[test]
    fn boxes_of_many_ranges() {
        let text = "Một `đoạn` **dài** với שלום `עולם` and العربية مرحبا `x` ![none](gone.png) end of the first line and more, \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} fi ffi e\u{301}, ".repeat(6) + "broken\\\nhere `code`  \nand $x^2$ again";
        let mut p = Page::new(Theme::plain(), || {});
        p.set_blocks(crate::markdown::parse(&text));
        p.resize(420, 2000, 1.0);
        while p.work(Duration::from_secs(1)) {}
        let mut checked = 0;
        for it in p.slots.iter().flat_map(|s| &s.laid.as_ref().unwrap().items) {
            let Shape::Text { layout, range, .. } = &it.shape else { continue };
            let words = &p.slots[0].laid.as_ref().unwrap().text[range.clone()];
            let mut quick = Boxes::new(layout);
            for a in 0..range.len() {
                for b in [a, a + 1, a + 2, a + 7, a + 60, range.len()] {
                    let g = a..b.min(range.len());
                    if !words.is_char_boundary(g.start) || !words.is_char_boundary(g.end) {
                        continue;
                    }
                    // Parley finds nothing for a single letter at the edge of a word that is read from the right.
                    let right = |c: char| ('\u{590}'..'\u{700}').contains(&c);
                    if words[g.clone()].contains(right) || words[g.end..].starts_with(right) {
                        let letters: f32 = words[g.clone()].char_indices().flat_map(|(n, c)| quick.of(g.start + n..g.start + n + c.len_utf8())).map(|b| b.w).sum();
                        let whole: f32 = quick.of(g.clone()).iter().map(|b| b.w).sum();
                        assert!(g.len() > 40 || (letters - whole).abs() < 0.1, "{:?}: {letters} {whole}", &words[g]);
                        continue;
                    }
                    let (one, two) = (boxes(layout, g.clone()), quick.of(g.clone()));
                    let near = |a: &Rect, b: &Rect| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs() < 0.05;
                    assert!(one.len() == two.len() && one.iter().zip(&two).all(|(a, b)| near(a, b)), "{g:?} {:?}: {one:?} {two:?}", &words[g.clone()]);
                    checked += 1;
                }
            }
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn cuts_never_go_through_a_line() {
        let mut p = Page::new(Theme::plain(), || {});
        p.shop.print = true;
        let text: String = (0..60).map(|i| format!("### Head {i}\n\n{}\n\n```rust\nlet a = {i};\nlet b = 2;\n```\n\n", "words and words ".repeat(i))).collect();
        p.set_blocks(crate::markdown::parse(&text));
        p.resize(3000, 1000, DETAIL);
        while p.work(Duration::from_secs(1)) {}
        let sheet = 4000.0;
        let cuts = p.cuts(sheet);
        for w in cuts.windows(2) {
            assert!(w[1] > w[0] && w[1] - w[0] <= sheet + 0.5);
        }
        for s in &p.slots {
            for i in &s.laid.as_ref().unwrap().items {
                let Shape::Text { layout, .. } = &i.shape else { continue };
                for l in layout.lines() {
                    let (a, b) = (s.y + i.rect.y + l.metrics().block_min_coord, s.y + i.rect.y + l.metrics().block_max_coord);
                    assert!(!cuts.iter().any(|c| *c > a + 1.0 && *c < b - 1.0));
                }
            }
            // No heading ends a sheet.
            if matches!(s.block.kind, Kind::Heading(..)) {
                assert!(!cuts[1..cuts.len() - 1].iter().any(|c| *c >= s.y + s.height && *c < s.y + s.height + 60.0));
            }
        }
    }
}
