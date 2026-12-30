//! HTML that stands inside an SVG (`foreignObject`), as draw.io, Mermaid and Figma write their labels and colours: laid out as a
//! page is, and written back as plain shapes, so that the drawing engine, which knows no HTML, draws them with the rest.
use crate::site::Paper;
use anyrender::{AntiAliasing, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode, NonUniformRoundedRect, NormalizedCoord, Paint, PaintRef, PaintScene, RenderContext};
use euklid_paint::Color;
use kurbo::{Affine, BezPath, PathEl, Shape, Stroke, Vec2};
use peniko::color::{ColorSpaceTag, Srgb};
use peniko::{BlendMode, Extend, Fill, FontData, Gradient, GradientKind, StyleRef};
use skrifa::MetadataProvider;
use std::cell::Cell;
use std::fmt::Write;
use std::sync::Arc;
use std::time::Duration;

/// More shapes than this are no label.
const MOST: usize = 24 << 20;
const PATIENCE: Duration = Duration::from_secs(10);

/// One of them: its size, and where its shapes go.
pub struct Place {
    pub size: (f32, f32),
}

/// The shapes of each place in a page that holds an element with `data-euklid-box` for each. `None` when it cannot be laid out.
pub fn drawn(page: String, view: (f32, f32), places: Vec<Place>) -> Option<Vec<String>> {
    thread_local! {
        static DEEP: Cell<bool> = const { Cell::new(false) };
    }
    // An SVG in HTML in an SVG is drawn, and with that it is enough.
    if DEEP.get() {
        return None;
    }
    let (say, hear) = std::sync::mpsc::sync_channel(1);
    let run = move || {
        DEEP.set(true);
        let all = std::panic::catch_unwind(|| shapes(&page, view, &places)).unwrap_or(None);
        let _ = say.send(all);
    };
    std::thread::Builder::new().name("labels".into()).stack_size(64 << 20).spawn(run).ok()?;
    hear.recv_timeout(PATIENCE).ok()?
}

fn shapes(page: &str, view: (f32, f32), places: &[Place]) -> Option<Vec<String>> {
    let mut own = String::from(
        "[data-euklid-way] { display: block !important; position: static !important; transform: none !important; translate: none !important; scale: none !important; rotate: none !important; opacity: 1 !important; filter: none !important; float: none !important; }
        [data-euklid-box] { display: block !important; position: absolute !important; left: 0 !important; top: 0 !important; z-index: 0 !important; margin: 0 !important; padding: 0 !important; border: none !important; overflow: hidden; transform: none !important; translate: none !important; scale: none !important; rotate: none !important; opacity: 1 !important; filter: none !important; box-sizing: border-box !important; }",
    );
    for (i, p) in places.iter().enumerate() {
        let _ = write!(own, "[data-euklid-box='{i}'] {{ width: {}px !important; height: {}px !important; }}", p.size.0, p.size.1);
    }
    let paper = Paper { ground: Color::rgb(255, 255, 255), text: Color::rgb(0, 0, 0) };
    let mut d = crate::site::inside_a_drawing(page, (view.0.clamp(1.0, 8000.0) as u32, view.1.clamp(1.0, 8000.0) as u32), paper, &own)?;
    let mut nodes = vec![None; places.len()];
    let mut open = vec![d.root_element().id];
    while let Some(id) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        let number = n.element_data().and_then(|e| e.attrs().iter().find(|a| &*a.name.local == "data-euklid-box").and_then(|a| a.value.parse::<usize>().ok()));
        match number.and_then(|i| nodes.get_mut(i)) {
            Some(place) => *place = Some(id),
            None => open.extend(n.children.iter().copied()),
        }
    }
    let mut left = MOST;
    let mut all = vec![];
    for (i, id) in nodes.into_iter().enumerate() {
        let mut p = Pen { number: i, ..Default::default() };
        if let Some(id) = id {
            blitz_paint::paint_element(&mut p, &mut d, id);
        }
        while !p.open.is_empty() {
            p.pop_layer();
        }
        left = left.checked_sub(p.out.len())?;
        all.push(p.out);
    }
    Some(all)
}

/// Writes what is painted as SVG.
#[derive(Default)]
struct Pen {
    out: String,
    number: usize,
    names: usize,
    open: Vec<()>,
}

fn matrix(t: Affine) -> String {
    let c = t.as_coeffs().map(|c| ((c * 1e6).round() / 1e6).to_string());
    format!("matrix({})", c.join(" "))
}
fn path(shape: impl Iterator<Item = PathEl>) -> String {
    let r = |v: f64| (v * 1000.0).round() / 1000.0;
    let mut d = String::new();
    for e in shape {
        let _ = match e {
            PathEl::MoveTo(p) => write!(d, "M{} {}", r(p.x), r(p.y)),
            PathEl::LineTo(p) => write!(d, "L{} {}", r(p.x), r(p.y)),
            PathEl::QuadTo(a, p) => write!(d, "Q{} {} {} {}", r(a.x), r(a.y), r(p.x), r(p.y)),
            PathEl::CurveTo(a, b, p) => write!(d, "C{} {} {} {} {} {}", r(a.x), r(a.y), r(b.x), r(b.y), r(p.x), r(p.y)),
            PathEl::ClosePath => write!(d, "Z"),
        };
    }
    d
}
fn color(c: peniko::Color) -> (String, f32) {
    let c = c.to_rgba8();
    (format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b), f32::from(c.a) / 255.0)
}

impl Pen {
    fn name(&mut self) -> String {
        self.names += 1;
        format!("euklid-{}-{}", self.number, self.names)
    }
    /// The value of `fill` or `stroke` for a paint, `None` when SVG has no such paint.
    fn paint(&mut self, p: &PaintRef, moved: Option<Affine>) -> Option<(String, f32)> {
        match p {
            Paint::Solid(c) => Some(color(*c)),
            Paint::Gradient(g) => self.gradient(g, moved.unwrap_or_default()).map(|n| (format!("url(#{n})"), 1.0)),
            _ => None,
        }
    }
    fn gradient(&mut self, g: &Gradient, moved: Affine) -> Option<String> {
        let (tag, at) = match g.kind {
            GradientKind::Linear(l) => ("linearGradient", format!("x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"", l.start.x, l.start.y, l.end.x, l.end.y)),
            GradientKind::Radial(r) => (
                "radialGradient",
                format!("cx=\"{}\" cy=\"{}\" r=\"{}\" fx=\"{}\" fy=\"{}\" fr=\"{}\"", r.end_center.x, r.end_center.y, r.end_radius, r.start_center.x, r.start_center.y, r.start_radius),
            ),
            GradientKind::Sweep(_) => return None,
        };
        if g.interpolation_cs != ColorSpaceTag::Srgb {
            return None;
        }
        let name = self.name();
        let spread = match g.extend {
            Extend::Pad => "pad",
            Extend::Repeat => "repeat",
            Extend::Reflect => "reflect",
        };
        let _ = write!(self.out, "<{tag} id=\"{name}\" gradientUnits=\"userSpaceOnUse\" spreadMethod=\"{spread}\" gradientTransform=\"{}\" {at}>", matrix(moved));
        for s in g.stops.iter() {
            let (c, a) = color(s.color.to_alpha_color::<Srgb>());
            let _ = write!(self.out, "<stop offset=\"{}\" stop-color=\"{c}\" stop-opacity=\"{a}\"/>", s.offset);
        }
        let _ = write!(self.out, "</{tag}>");
        Some(name)
    }
    /// What has no form in SVG, as a picture of the part `over` (before `t`), twice as fine as it shows.
    fn picture(&mut self, over: kurbo::Rect, t: Affine, draw: impl FnOnce(&mut <anyrender_vello_cpu::VelloCpuImageRenderer as anyrender::ImageRenderer>::ScenePainter<'_>, Affine)) {
        let (w, h) = (over.width(), over.height());
        if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) || self.out.len() > MOST {
            return;
        }
        let k = (1024.0 / w.max(h)).min(2.0);
        let (pw, ph) = ((w * k).ceil().max(1.0) as u32, (h * k).ceil().max(1.0) as u32);
        let to = Affine::scale(k) * Affine::translate((-over.x0, -over.y0));
        let mut data = anyrender::render_to_buffer::<anyrender_vello_cpu::VelloCpuImageRenderer, _>(|s| draw(s, to), pw, ph);
        for p in data.chunks_exact_mut(4) {
            let a = u32::from(p[3]);
            if a > 0 && a < 255 {
                p[..3].iter_mut().for_each(|c| *c = (u32::from(*c) * 255 / a).min(255) as u8);
            }
        }
        let mut png = std::io::Cursor::new(vec![]);
        if image::RgbaImage::from_raw(pw, ph, data).is_none_or(|i| i.write_to(&mut png, image::ImageFormat::Png).is_err()) {
            return;
        }
        let _ = write!(
            self.out,
            "<image transform=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,{}\"/>",
            matrix(t),
            over.x0,
            over.y0,
            f64::from(pw) / k,
            f64::from(ph) / k,
            euklid_core::text_tools::base64_encode_bytes(&png.into_inner())
        );
    }
    fn clip(&mut self, fill: Fill, t: Affine, clip: &impl Shape) -> String {
        let name = self.name();
        let rule = if fill == Fill::EvenOdd { " clip-rule=\"evenodd\"" } else { "" };
        let _ = write!(self.out, "<clipPath id=\"{name}\"><path transform=\"{}\"{rule} d=\"{}\"/></clipPath>", matrix(t), path(clip.path_elements(0.01)));
        name
    }
}

impl RenderContext for Pen {}
impl PaintScene for Pen {
    fn reset(&mut self) {}

    fn push_layer(&mut self, fill: Fill, blend: impl Into<BlendMode>, alpha: f32, t: Affine, clip: &impl Shape, _: Option<Arc<Filter>>, _: Option<Arc<Filter>>) {
        let name = self.clip(fill, t, clip);
        let mix = format!("{:?}", blend.into().mix);
        let mut kebab = String::new();
        for c in mix.chars() {
            if c.is_uppercase() && !kebab.is_empty() {
                kebab.push('-');
            }
            kebab.push(c.to_ascii_lowercase());
        }
        let mix = if matches!(&*kebab, "normal" | "clip") { String::new() } else { format!(" style=\"mix-blend-mode:{kebab}\"") };
        let _ = write!(self.out, "<g clip-path=\"url(#{name})\" opacity=\"{alpha}\"{mix}>");
        self.open.push(());
    }
    fn push_clip_layer(&mut self, fill: Fill, t: Affine, clip: &impl Shape) {
        let name = self.clip(fill, t, clip);
        let _ = write!(self.out, "<g clip-path=\"url(#{name})\">");
        self.open.push(());
    }
    fn push_mask_layer(&mut self, _: Fill, _: MaskMode, _: Affine, _: &impl Shape) {
        // The shape of the mask would cover what it is to cut.
        self.out.push_str("<g display=\"none\">");
        self.open.push(());
    }
    fn pop_layer(&mut self) {
        if self.open.pop().is_some() {
            self.out.push_str("</g>");
        }
    }

    fn stroke<'a>(&mut self, style: &Stroke, t: Affine, brush: impl Into<PaintRef<'a>>, moved: Option<Affine>, shape: &impl Shape, aa: AntiAliasing) {
        let brush = brush.into();
        match self.paint(&brush, moved) {
            Some((c, a)) => {
                let d = path(shape.path_elements(0.01));
                let join = format!("{:?}", style.join).to_ascii_lowercase();
                let cap = format!("{:?}", style.start_cap).to_ascii_lowercase();
                let dash: Vec<String> = style.dash_pattern.iter().map(|d| d.to_string()).collect();
                let dash = if dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{}\" stroke-dashoffset=\"{}\"", dash.join(" "), style.dash_offset) };
                let _ = write!(
                    self.out,
                    "<path transform=\"{}\" fill=\"none\" stroke=\"{c}\" stroke-opacity=\"{a}\" stroke-width=\"{}\" stroke-linejoin=\"{join}\" stroke-linecap=\"{cap}\" stroke-miterlimit=\"{}\"{dash} d=\"{d}\"/>",
                    matrix(t),
                    style.width,
                    style.miter_limit
                );
            }
            None => self.picture(shape.bounding_box().inflate(style.width, style.width), t, |s, to| s.stroke(style, to, brush, moved, shape, aa)),
        }
    }

    fn fill<'a>(&mut self, style: Fill, t: Affine, brush: impl Into<PaintRef<'a>>, moved: Option<Affine>, shape: &impl Shape, aa: AntiAliasing) {
        let brush = brush.into();
        match self.paint(&brush, moved) {
            Some((_, a)) if a == 0.0 => {}
            Some((c, a)) => {
                let rule = if style == Fill::EvenOdd { " fill-rule=\"evenodd\"" } else { "" };
                let _ = write!(self.out, "<path transform=\"{}\" fill=\"{c}\" fill-opacity=\"{a}\"{rule} d=\"{}\"/>", matrix(t), path(shape.path_elements(0.01)));
            }
            None => self.picture(shape.bounding_box(), t, |s, to| s.fill(style, to, brush, moved, shape, aa)),
        }
    }

    fn draw_glyphs<'a, 's: 'a>(
        &'s mut self,
        font: &'a FontData,
        size: f32,
        snap: GlyphPixelSnap,
        coords: &'a [NormalizedCoord],
        embolden: Vec2,
        style: impl Into<StyleRef<'a>>,
        brush: impl Into<PaintRef<'a>>,
        alpha: f32,
        t: Affine,
        own: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        aa: AntiAliasing,
    ) {
        let Ok(f) = skrifa::FontRef::from_index(font.data.data(), font.index) else { return };
        let (outlines, colored, strikes) = (f.outline_glyphs(), f.color_glyphs(), f.bitmap_strikes());
        let at: Vec<_> = coords.iter().map(|c| skrifa::instance::NormalizedCoord::from_bits(*c)).collect();
        let place = skrifa::instance::LocationRef::new(&at);
        let mut all = BezPath::new();
        let mut signs: Vec<Glyph> = vec![];
        for g in glyphs {
            let id = skrifa::GlyphId::new(g.id);
            let outline = outlines.get(id);
            if colored.get(id).is_some() || (outline.is_none() && strikes.glyph_for_size(skrifa::instance::Size::new(size), id).is_some()) {
                signs.push(g);
                continue;
            }
            let Some(outline) = outline else { continue };
            let mut p = Outline(BezPath::new());
            let how = skrifa::outline::DrawSettings::unhinted(skrifa::instance::Size::new(size), place);
            if outline.draw(how, &mut p).is_ok() {
                // Up is up in a font.
                p.0.apply_affine(Affine::translate((f64::from(g.x), f64::from(g.y))) * own.unwrap_or_default() * Affine::FLIP_Y);
                all.extend(p.0);
            }
        }
        let (brush, style) = (brush.into(), style.into());
        if !signs.is_empty() {
            let far = f64::from(size) * 1.4;
            let over = signs.iter().map(|g| kurbo::Rect::new(f64::from(g.x), f64::from(g.y) - far, f64::from(g.x) + far * 1.2, f64::from(g.y) + far * 0.5)).reduce(|a, b| a.union(b)).unwrap_or_default();
            let ink = brush.clone();
            self.picture(over, t, |s, to| s.draw_glyphs(font, size, snap, coords, embolden, style, ink, alpha, to, own, signs.iter().copied(), aa));
        }
        if all.elements().is_empty() {
            return;
        }
        match style {
            StyleRef::Fill(fill) => {
                PaintScene::fill(self, fill, t, brush.clone(), None, &all, aa);
                if embolden != Vec2::ZERO {
                    self.stroke(&Stroke::new(embolden.x.abs().max(embolden.y.abs())), t, brush, None, &all, aa);
                }
            }
            StyleRef::Stroke(s) => self.stroke(s, t, brush, None, &all, aa),
        }
    }

    fn draw_box_shadow(&mut self, t: Affine, shape: &NonUniformRoundedRect, offset: Vec2, spread: f64, blur: f64, c: peniko::Color, kind: BoxShadowKind) {
        let over = shape.bounding_box().inflate(spread.abs() + blur * 3.0 + offset.x.abs() + 1.0, spread.abs() + blur * 3.0 + offset.y.abs() + 1.0);
        self.picture(over, t, |s, to| s.draw_box_shadow(to, shape, offset, spread, blur, c, kind));
    }
}

struct Outline(BezPath);
impl skrifa::outline::OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x, y));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to((a, b), (x, y));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.curve_to((a, b), (c, d), (x, y));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}
