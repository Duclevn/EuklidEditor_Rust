use crate::FillRule;
use crate::color::ColorSpace;
use crate::context::Context;
use crate::convert::{convert_line_cap, convert_line_join};
use crate::device::Device;
use crate::interpret::path::{
    close_path, end_path, fill_path, fill_path_impl, fill_stroke_path, stroke_path,
};
use crate::interpret::state::handle_gs;
use crate::interpret::text::TextRenderingMode;
use crate::pattern::{Pattern, ShadingPattern};
use crate::shading::Shading;
use crate::util::RectExt;
use crate::x_object::{FormXObject, ImageXObject, XObject};
use bitflags::bitflags;
use hayro_syntax::content::TypedIter;
use hayro_syntax::content::ops::TypedInstruction;
use hayro_syntax::object::dict::keys::{ANNOTS, AP, AS, F, N, OC, RECT};
use hayro_syntax::object::{Array, Dict, Name, Object, Rect, Stream, dict_or_stream};
use hayro_syntax::page::{Page, Resources};
use kurbo::{Affine, Point, Shape};
use rustc_hash::FxHashMap;
use smallvec::smallvec;
use std::sync::Arc;

pub(crate) mod path;
pub(crate) mod stack;
pub(crate) mod state;
pub(crate) mod text;

const ANNOTATION_HIDDEN: u32 = 1 << 1;
const ANNOTATION_NO_VIEW: u32 = 1 << 5;
const ANNOTATION_NO_ROTATE: u32 = 1 << 4;

pub use state::ActiveTransferFunction;

pub use hayro_font::{CMapResolverFn, FontResolverFn};
/// A callback function for resolving warnings during interpretation.
pub type WarningSinkFn = Arc<dyn Fn(InterpreterWarning) + Send + Sync>;

#[derive(Clone)]
/// Settings that should be applied during the interpretation process.
pub struct InterpreterSettings {
    /// Resolves fonts that aren't embedded in the PDF, including the standard 14 fonts.
    pub font_resolver: FontResolverFn,
    /// Resolves cmaps that aren't embedded in the PDF.
    pub cmap_resolver: CMapResolverFn,
    /// Receives the warnings emitted during interpretation.
    pub warning_sink: WarningSinkFn,
    /// Which parts of a page should be rendered.
    pub render_content: RenderContent,
}

impl Default for InterpreterSettings {
    fn default() -> Self {
        Self {
            #[cfg(not(feature = "embed-fonts"))]
            font_resolver: Arc::new(|_| None),
            #[cfg(feature = "embed-fonts")]
            font_resolver: Arc::new(|query| match query {
                crate::font::FontQuery::Standard(s) => Some(s.get_font_data()),
                crate::font::FontQuery::Fallback(f) => Some(f.pick_standard_font().get_font_data()),
            }),
            #[cfg(feature = "embed-cmaps")]
            cmap_resolver: Arc::new(hayro_cmap::load_embedded),
            #[cfg(not(feature = "embed-cmaps"))]
            cmap_resolver: Arc::new(|_| None),
            warning_sink: Arc::new(|_| {}),
            render_content: RenderContent::all(),
        }
    }
}

bitflags! {
    /// The parts of a page that should be rendered.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct RenderContent: u8 {
        /// The content stream of the page.
        const PAGE = 1 << 0;
        /// The annotations of the page.
        const ANNOTATIONS = 1 << 1;
    }
}

#[derive(Copy, Clone, Debug)]
/// Warnings that can occur while interpreting a PDF file.
#[non_exhaustive]
pub enum InterpreterWarning {
    /// A font could not be loaded.
    UnsupportedFont,
    /// An image failed to decode.
    ImageDecodeFailure,
    /// The normal appearance of an annotation could not be loaded.
    UnresolvedAnnotationAppearance,
}

/// Interpret the page and render it into the device.
pub fn interpret_page<'a>(
    page: &Page<'a>,
    context: &mut Context<'a>,
    device: &mut impl Device<'a>,
) {
    let resources = page.resources();
    let render_content = context.settings.render_content;

    if render_content.contains(RenderContent::PAGE) {
        interpret(page.typed_operations(), resources, context, device);
    }

    if render_content.contains(RenderContent::ANNOTATIONS)
        && let Some(annot_arr) = page.raw().get::<Array<'_>>(ANNOTS)
    {
        for annot in annot_arr.filter_iter::<Dict<'_>>() {
            interpret_annotation(&annot, resources, context, device);
        }
    }
}

fn interpret_annotation<'a>(
    annot: &Dict<'a>,
    resources: &Resources<'a>,
    context: &mut Context<'a>,
    device: &mut impl Device<'a>,
) {
    let flags = annot.get::<u32>(F).unwrap_or(0);

    if flags & (ANNOTATION_HIDDEN | ANNOTATION_NO_VIEW) != 0 {
        return;
    }

    if let Some(apx) = appearance_stream(annot).and_then(|o| FormXObject::new(&o)) {
        let Some(rect) = annot.get::<Rect>(RECT) else {
            return;
        };

        let annot_rect = rect.to_kurbo();
        let transformed_rect = (apx.matrix
            * kurbo::Rect::new(
                apx.bbox[0] as f64,
                apx.bbox[1] as f64,
                apx.bbox[2] as f64,
                apx.bbox[3] as f64,
            )
            .to_path(0.1))
        .bounding_box();

        let sx = annot_rect.width() / transformed_rect.width();
        let sy = annot_rect.height() / transformed_rect.height();
        let affine = Affine::new([
            sx,
            0.0,
            0.0,
            sy,
            annot_rect.x0 - sx * transformed_rect.x0,
            annot_rect.y0 - sy * transformed_rect.y0,
        ]);

        context.save_state();
        // Euklid Editor: such a mark stays upright on a page that is shown turned; its upper left corner stays where it is.
        if flags & ANNOTATION_NO_ROTATE != 0 {
            let [a, b, ..] = context.ctm().as_coeffs();
            let turned = b.atan2(a);
            context.pre_concat_affine(Affine::rotate_about(turned, Point::new(annot_rect.x0, annot_rect.y1)));
        }
        context.pre_concat_affine(affine);
        context.push_root_transform();

        apx.draw(resources, context, device);
        context.pop_root_transform();
        context.restore_state(device);
    } else if draw_plain_annotation(annot, resources, context, device) {
    } else if annot.get::<Dict<'_>>(AP).is_some() {
        (context.settings.warning_sink)(InterpreterWarning::UnresolvedAnnotationAppearance);
    }
}

/// Euklid Editor: marks that bring no picture of their own are drawn as PDFium draws them.
fn draw_plain_annotation<'a>(
    annot: &Dict<'a>,
    resources: &Resources<'a>,
    context: &mut Context<'a>,
    device: &mut impl Device<'a>,
) -> bool {
    use std::fmt::Write;
    let Some(kind) = annot.get::<Name<'_>>(b"Subtype") else {
        return false;
    };
    let kind = kind.as_str().to_owned();
    let numbers = |key: &[u8]| annot.get::<Array<'_>>(key).map(|a| a.filter_iter::<f32>().collect::<Vec<_>>());
    let color = |key: &[u8], fill: bool| -> Option<String> {
        let v = numbers(key)?;
        let op = match (v.len(), fill) {
            (1, true) => "g",
            (1, false) => "G",
            (3, true) => "rg",
            (3, false) => "RG",
            (4, true) => "k",
            (4, false) => "K",
            _ => return None,
        };
        let v: Vec<String> = v.iter().map(|n| n.to_string()).collect();
        Some(format!("{} {op}\n", v.join(" ")))
    };
    let width = annot
        .get::<Dict<'_>>(b"BS")
        .and_then(|b| b.get::<f32>(b"W"))
        .or_else(|| numbers(b"Border").and_then(|b| b.get(2).copied()))
        .unwrap_or(1.0);
    let bounds = |p: &[f32]| {
        let (x, y) = ([p[0], p[2], p[4], p[6]], [p[1], p[3], p[5], p[7]]);
        let least = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
        let most = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
        (least(x), least(y), most(x), most(y))
    };
    let quads: Vec<(f32, f32, f32, f32)> = match numbers(b"QuadPoints") {
        Some(v) if v.len() >= 8 => v.chunks_exact(8).map(bounds).collect(),
        _ => annot.get::<Rect>(RECT).map(|r| (r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32)).into_iter().collect(),
    };
    let mut ops = String::new();
    match kind.as_str() {
        "Highlight" => {
            ops += &color(b"C", true).unwrap_or_else(|| "1 1 0 rg\n".into());
            for (x0, y0, x1, y1) in quads {
                let _ = writeln!(ops, "{x0} {y0} {} {} re f", x1 - x0, y1 - y0);
            }
        }
        "Underline" | "StrikeOut" => {
            ops += &color(b"C", false).unwrap_or_else(|| "0 G\n".into());
            for (x0, y0, x1, y1) in quads {
                let y = if kind == "Underline" { y0 + 1.0 } else { (y0 + y1) / 2.0 };
                let _ = writeln!(ops, "1 w {x0} {y} m {x1} {y} l S");
            }
        }
        "Squiggly" => {
            ops += &color(b"C", false).unwrap_or_else(|| "0 G\n".into());
            for (x0, y0, x1, _) in quads {
                let _ = write!(ops, "1 w {x0} {} m ", y0 + 1.0);
                let (mut x, mut up) = (x0 + 2.0, true);
                while x < x1 {
                    let _ = write!(ops, "{x} {} l ", if up { y0 + 3.0 } else { y0 + 1.0 });
                    x += 2.0;
                    up = !up;
                }
                ops += "S\n";
            }
        }
        "Square" | "Circle" => {
            let Some(r) = annot.get::<Rect>(RECT) else {
                return false;
            };
            let (fill, line) = (color(b"IC", true), color(b"C", false).unwrap_or_else(|| "0 G\n".into()));
            let d = width / 2.0;
            let (x0, y0, x1, y1) = (r.x0 as f32 + d, r.y0 as f32 + d, r.x1 as f32 - d, r.y1 as f32 - d);
            let end = match (fill.is_some(), width > 0.0) {
                (true, true) => "B",
                (true, false) => "f",
                (false, true) => "S",
                (false, false) => "n",
            };
            ops += &fill.unwrap_or_default();
            let _ = writeln!(ops, "{line}{width} w");
            if kind == "Square" {
                let _ = writeln!(ops, "{x0} {y0} {} {} re {end}", x1 - x0, y1 - y0);
            } else {
                let (cx, cy, k) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.552_284_8);
                let (dx, dy) = ((x1 - x0) / 2.0 * k, (y1 - y0) / 2.0 * k);
                let _ = writeln!(
                    ops,
                    "{x0} {cy} m {x0} {} {} {y1} {cx} {y1} c {} {y1} {x1} {} {x1} {cy} c {x1} {} {} {y0} {cx} {y0} c {} {y0} {x0} {} {x0} {cy} c {end}",
                    cy + dy, cx - dx, cx + dx, cy + dy, cy - dy, cx + dx, cx - dx, cy - dy
                );
            }
        }
        "Ink" => {
            if width <= 0.0 {
                return false;
            }
            let _ = writeln!(ops, "{}{width} w", color(b"C", false).unwrap_or_else(|| "0 G\n".into()));
            let Some(all) = annot.get::<Array<'_>>(b"InkList") else {
                return false;
            };
            for l in all.filter_iter::<Array<'_>>() {
                let v: Vec<f32> = l.filter_iter::<f32>().collect();
                for (i, p) in v.chunks_exact(2).enumerate() {
                    let _ = write!(ops, "{} {} {} ", p[0], p[1], if i == 0 { "m" } else { "l" });
                }
                ops += "S\n";
            }
        }
        // A note: the sign for one, at its lower left corner.
        "Text" => {
            let Some(r) = annot.get::<Rect>(RECT) else {
                return false;
            };
            let (x0, y0) = (r.x0 as f32 + 0.5, r.y0 as f32 + 4.5);
            let (x1, y1) = (x0 + 19.0, y0 + 15.0);
            let _ = writeln!(
                ops,
                "1 1 0 rg 0 G 1 w {x0} {y0} m {x0} {y1} l {x1} {y1} l {x1} {y0} l {} {y0} l {} {} l {} {y0} l h B",
                x0 + 12.0, x0 + 8.0, y0 - 4.0, x0 + 4.0
            );
            for i in 1..4 {
                let y = y1 - 15.0 / 4.0 * i as f32;
                let _ = writeln!(ops, "{} {y} m {} {y} l S", x0 + 2.0, x1 - 2.0);
            }
        }
        "FreeText" => {
            let Some(r) = annot.get::<Rect>(RECT) else {
                return false;
            };
            let (x, y, w, h) = (r.x0 as f32, r.y0 as f32, r.width() as f32, r.height() as f32);
            let given = annot.get::<hayro_syntax::object::String<'_>>(b"DA").map(|d| String::from_utf8_lossy(d.as_bytes()).into_owned()).unwrap_or_default();
            let words: Vec<&str> = given.split_whitespace().collect();
            let size = words.iter().position(|w| *w == "Tf").and_then(|i| words.get(i.checked_sub(1)?)?.parse::<f32>().ok()).filter(|s| *s > 0.0).unwrap_or(12.0).min(500.0);
            // Of the colour nothing but numbers is taken.
            let ink = words.iter().rposition(|w| matches!(*w, "g" | "rg" | "k")).and_then(|i| {
                let n = match words[i] { "g" => 1, "rg" => 3, _ => 4 };
                let v = words.get(i.checked_sub(n)?..i)?;
                v.iter().all(|v| v.parse::<f32>().is_ok()).then(|| format!("{} {}", v.join(" "), words[i]))
            });
            if let Some(c) = color(b"C", true) {
                let _ = writeln!(ops, "{c}{x} {y} {w} {h} re f");
            }
            let _ = writeln!(ops, "0 G 1 w {} {} {} {} re S", x + 0.5, y + 0.5, w - 1.0, h - 1.0);
            let _ = writeln!(ops, "{x} {y} {w} {h} re W n BT {} /Helv {size} Tf {} TL {} {} Td", ink.unwrap_or_else(|| "0 g".into()), size * 1.2, x + 2.0, y + h - 1.0 - size);
            let text = annot.get::<hayro_syntax::object::String<'_>>(b"Contents").map(|t| words_of(t.as_bytes())).unwrap_or_default();
            if text.chars().any(|c| c as u32 > 255) {
                // Helvetica has no letters for it; the reader is told that something is missing.
                (context.settings.warning_sink)(InterpreterWarning::UnresolvedAnnotationAppearance);
            }
            // As many lines as there is room for.
            for l in broken(&text, (w - 4.0) / size * 1000.0).into_iter().take((h / size / 1.2) as usize + 1) {
                ops += "<";
                for c in l.chars() {
                    let _ = write!(ops, "{:02x}", if (c as u32) < 256 { c as u32 } else { 0x3f });
                }
                ops += "> Tj T*\n";
            }
            ops += "ET\n";
        }
        _ => return false,
    }
    // The letters of a text that says nothing about its own.
    let own;
    let resources = if kind == "FreeText" {
        const HELVETICA: &[u8] = b"<< /Font << /Helv << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >>";
        own = Resources::new(<Dict<'_> as hayro_syntax::object::FromBytes<'_>>::from_bytes(HELVETICA).unwrap_or_default());
        &own
    } else {
        resources
    };
    context.save_state();
    context.push_root_transform();
    let alpha = annot.get::<f32>(b"CA").unwrap_or(1.0).clamp(0.0, 1.0);
    context.fill_paint_mut().alpha = alpha;
    context.stroke_paint_mut().alpha = alpha;
    if kind == "Highlight" {
        context.compositing_mut().blend_mode = crate::BlendMode::Multiply;
    }
    interpret(TypedIter::new(ops.as_bytes()), resources, context, device);
    context.pop_root_transform();
    context.restore_state(device);
    true
}

/// Euklid Editor: a text string of PDF.
fn words_of(b: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    match b {
        [0xfe, 0xff, r @ ..] => wide(r, u16::from_be_bytes),
        [0xff, 0xfe, r @ ..] => wide(r, u16::from_le_bytes),
        [0xef, 0xbb, 0xbf, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        _ => b.iter().map(|c| *c as char).collect(),
    }
}

/// Euklid Editor: a text in lines no wider than `most` thousandths of its size, in Helvetica.
fn broken(text: &str, most: f32) -> Vec<String> {
    #[rustfmt::skip]
    const WIDE: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556,
        556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
        667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556,
        556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    ];
    let wide = |s: &str| s.chars().map(|c| *WIDE.get((c as usize).wrapping_sub(32)).unwrap_or(&556) as f32).sum::<f32>();
    let mut out = vec![];
    for l in text.replace("\r\n", "\n").split(['\n', '\r']) {
        let (mut line, mut at) = (String::new(), 0.0);
        for w in l.split_inclusive(' ') {
            if !line.is_empty() && at + wide(w.trim_end()) > most {
                out.push(core::mem::take(&mut line));
                at = 0.0;
            }
            line += w;
            at += wide(w);
        }
        out.push(line);
    }
    out
}

fn appearance_stream<'a>(annot: &Dict<'a>) -> Option<Stream<'a>> {
    match annot.get::<Dict<'_>>(AP)?.get::<Object<'_>>(N)? {
        Object::Stream(stream) => Some(stream),
        Object::Dict(states) => annot
            .get::<Name<'_>>(AS)
            .and_then(|state| states.get::<Stream<'_>>(state))
            .or_else(|| states.get::<Stream<'_>>(b"Off")),
        _ => None,
    }
}

/// Interpret the instructions from `ops` and render them into the device.
pub fn interpret<'a>(
    mut ops: TypedIter<'_>,
    resources: &Resources<'a>,
    context: &mut Context<'a>,
    device: &mut impl Device<'a>,
) {
    let num_states = context.num_states();
    let mut font_dict_cache = FxHashMap::<Name<'a>, Dict<'a>>::default();

    context.save_state();

    while let Some(op) = ops.next() {
        match op {
            TypedInstruction::SaveState(_) => context.save_state(),
            TypedInstruction::StrokeColorDeviceRgb(s) => {
                context.stroke_paint_mut().color_space = ColorSpace::device_rgb();
                context.stroke_paint_mut().color =
                    smallvec![s.0.as_f32(), s.1.as_f32(), s.2.as_f32()];
                context.stroke_paint_mut().pattern = None;
            }
            TypedInstruction::StrokeColorDeviceGray(s) => {
                context.stroke_paint_mut().color_space = ColorSpace::device_gray();
                context.stroke_paint_mut().color = smallvec![s.0.as_f32()];
                context.stroke_paint_mut().pattern = None;
            }
            TypedInstruction::StrokeColorCmyk(s) => {
                context.stroke_paint_mut().color_space = ColorSpace::device_cmyk();
                context.stroke_paint_mut().color =
                    smallvec![s.0.as_f32(), s.1.as_f32(), s.2.as_f32(), s.3.as_f32()];
                context.stroke_paint_mut().pattern = None;
            }
            TypedInstruction::LineWidth(w) => {
                context.stroke_props_mut().line_width = w.0.as_f32();
            }
            TypedInstruction::LineCap(c) => {
                context.stroke_props_mut().line_cap = convert_line_cap(c);
            }
            TypedInstruction::LineJoin(j) => {
                context.stroke_props_mut().line_join = convert_line_join(j);
            }
            TypedInstruction::MiterLimit(l) => {
                context.stroke_props_mut().miter_limit = l.0.as_f32();
            }
            TypedInstruction::Transform(t) => {
                context.pre_concat_transform(t);
            }
            TypedInstruction::RectPath(r) => {
                let rect = kurbo::Rect::new(
                    r.0.as_f64(),
                    r.1.as_f64(),
                    r.0.as_f64() + r.2.as_f64(),
                    r.1.as_f64() + r.3.as_f64(),
                );
                context.path_mut().extend(rect.path_elements(0.1));

                let p = Point::new(r.0.as_f64(), r.1.as_f64());
                *(context.last_point_mut()) = p;
                *(context.sub_path_start_mut()) = p;
            }
            TypedInstruction::MoveTo(m) => {
                let p = Point::new(m.0.as_f64(), m.1.as_f64());
                *(context.last_point_mut()) = p;
                *(context.sub_path_start_mut()) = p;
                context.path_mut().move_to(p);
            }
            TypedInstruction::FillPathEvenOdd(_) => {
                fill_path(context, device, FillRule::EvenOdd);
            }
            TypedInstruction::FillPathNonZero(_) => {
                fill_path(context, device, FillRule::NonZero);
            }
            TypedInstruction::FillPathNonZeroCompatibility(_) => {
                fill_path(context, device, FillRule::NonZero);
            }
            TypedInstruction::FillAndStrokeEvenOdd(_) => {
                fill_stroke_path(context, device, FillRule::EvenOdd);
            }
            TypedInstruction::FillAndStrokeNonZero(_) => {
                fill_stroke_path(context, device, FillRule::NonZero);
            }
            TypedInstruction::CloseAndStrokePath(_) => {
                close_path(context);
                stroke_path(context, device);
            }
            TypedInstruction::CloseFillAndStrokeEvenOdd(_) => {
                close_path(context);
                fill_stroke_path(context, device, FillRule::EvenOdd);
            }
            TypedInstruction::CloseFillAndStrokeNonZero(_) => {
                close_path(context);
                fill_stroke_path(context, device, FillRule::NonZero);
            }
            TypedInstruction::NonStrokeColorDeviceGray(s) => {
                context.fill_paint_mut().color_space = ColorSpace::device_gray();
                context.fill_paint_mut().color = smallvec![s.0.as_f32()];
                context.fill_paint_mut().pattern = None;
            }
            TypedInstruction::NonStrokeColorDeviceRgb(s) => {
                context.fill_paint_mut().color_space = ColorSpace::device_rgb();
                context.fill_paint_mut().color =
                    smallvec![s.0.as_f32(), s.1.as_f32(), s.2.as_f32()];
                context.fill_paint_mut().pattern = None;
            }
            TypedInstruction::NonStrokeColorCmyk(s) => {
                context.fill_paint_mut().color_space = ColorSpace::device_cmyk();
                context.fill_paint_mut().color =
                    smallvec![s.0.as_f32(), s.1.as_f32(), s.2.as_f32(), s.3.as_f32()];
                context.fill_paint_mut().pattern = None;
            }
            TypedInstruction::LineTo(m) => {
                if !context.path().elements().is_empty() {
                    let last_point = *context.last_point();
                    let mut p = Point::new(m.0.as_f64(), m.1.as_f64());
                    *(context.last_point_mut()) = p;
                    if last_point == p {
                        // Add a small delta so that zero width lines can still have a round stroke.
                        p.x += 0.0001;
                    }

                    context.path_mut().line_to(p);
                }
            }
            TypedInstruction::CubicTo(c) => {
                if !context.path().elements().is_empty() {
                    let p1 = Point::new(c.0.as_f64(), c.1.as_f64());
                    let p2 = Point::new(c.2.as_f64(), c.3.as_f64());
                    let p3 = Point::new(c.4.as_f64(), c.5.as_f64());

                    *(context.last_point_mut()) = p3;

                    context.path_mut().curve_to(p1, p2, p3);
                }
            }
            TypedInstruction::CubicStartTo(c) => {
                if !context.path().elements().is_empty() {
                    let p1 = *context.last_point();
                    let p2 = Point::new(c.0.as_f64(), c.1.as_f64());
                    let p3 = Point::new(c.2.as_f64(), c.3.as_f64());

                    *(context.last_point_mut()) = p3;

                    context.path_mut().curve_to(p1, p2, p3);
                }
            }
            TypedInstruction::CubicEndTo(c) => {
                if !context.path().elements().is_empty() {
                    let p2 = Point::new(c.0.as_f64(), c.1.as_f64());
                    let p3 = Point::new(c.2.as_f64(), c.3.as_f64());

                    *(context.last_point_mut()) = p3;

                    context.path_mut().curve_to(p2, p3, p3);
                }
            }
            TypedInstruction::ClosePath(_) => {
                close_path(context);
            }
            TypedInstruction::SetGraphicsState(gs) => {
                if let Some(gs) = resources.get_ext_g_state(gs.0) {
                    handle_gs(&gs, context, resources);
                }
            }
            TypedInstruction::StrokePath(_) => {
                stroke_path(context, device);
            }
            TypedInstruction::EndPath(_) => end_path(context, device),
            TypedInstruction::NonStrokeColor(c) => {
                let paint = context.fill_paint_mut();
                paint.color = c.0.into_iter().map(|n| n.as_f32()).collect();
                paint.pattern = None;
            }
            TypedInstruction::StrokeColor(c) => {
                let paint = context.stroke_paint_mut();
                paint.color = c.0.into_iter().map(|n| n.as_f32()).collect();
                paint.pattern = None;
            }
            TypedInstruction::ClipNonZero(_) => {
                *(context.clip_mut()) = Some(FillRule::NonZero);
            }
            TypedInstruction::ClipEvenOdd(_) => {
                *(context.clip_mut()) = Some(FillRule::EvenOdd);
            }
            TypedInstruction::RestoreState(_) => {
                // An unmatched `Q` must not restore the state saved on entry to this stream.
                if context.num_states() > num_states + 1 {
                    context.restore_state(device);
                }
            }
            TypedInstruction::FlatnessTolerance(_) => {}
            TypedInstruction::ColorSpaceStroke(c) => {
                let cs = if let Some(named) = ColorSpace::new_from_name(c.0) {
                    named
                } else {
                    context
                        .get_color_space(resources, c.0)
                        .unwrap_or(ColorSpace::device_gray())
                };

                if !cs.is_pattern() {
                    context.stroke_paint_mut().pattern = None;
                }
                context.stroke_paint_mut().color = cs.initial_color();
                context.stroke_paint_mut().color_space = cs;
            }
            TypedInstruction::ColorSpaceNonStroke(c) => {
                let cs = if let Some(named) = ColorSpace::new_from_name(c.0) {
                    named
                } else {
                    context
                        .get_color_space(resources, c.0)
                        .unwrap_or(ColorSpace::device_gray())
                };

                if !cs.is_pattern() {
                    context.fill_paint_mut().pattern = None;
                }
                context.fill_paint_mut().color = cs.initial_color();
                context.fill_paint_mut().color_space = cs;
            }
            TypedInstruction::DashPattern(p) => {
                context.stroke_props_mut().dash_offset = p.1.as_f32();
                // kurbo apparently cannot properly deal with offsets that are exactly 0.
                context.stroke_props_mut().dash_array =
                    p.0.iter::<f32>()
                        .map(|n| if n == 0.0 { 0.01 } else { n })
                        .collect();
            }
            TypedInstruction::RenderingIntent(_) => {}
            TypedInstruction::NonStrokeColorNamed(n) => {
                context.fill_paint_mut().color = n.0.into_iter().map(|n| n.as_f32()).collect();
                context.fill_paint_mut().pattern = n.1.and_then(|name| {
                    resources
                        .get_pattern(name)
                        .and_then(|d| Pattern::new(d, context, context.fill_paint()))
                });
            }
            TypedInstruction::StrokeColorNamed(n) => {
                context.stroke_paint_mut().color = n.0.into_iter().map(|n| n.as_f32()).collect();
                context.stroke_paint_mut().pattern = n.1.and_then(|name| {
                    resources
                        .get_pattern(name)
                        .and_then(|d| Pattern::new(d, context, context.stroke_paint()))
                });
            }
            TypedInstruction::BeginMarkedContentWithProperties(bdc) => {
                let properties = bdc
                    .1
                    .clone()
                    .into_name()
                    .and_then(|name| resources.properties.get::<Dict<'_>>(name))
                    .or_else(|| dict_or_stream(bdc.1).map(|(props, _)| props.clone()));

                let oc = bdc
                    .1
                    .clone()
                    .into_name()
                    .and_then(|name| {
                        let r = resources.properties.get_ref(name.as_ref())?;
                        let d = resources
                            .properties
                            .get::<Dict<'_>>(name)
                            .unwrap_or_default();
                        Some((d, r))
                    })
                    .or_else(|| {
                        let (props, _) = dict_or_stream(bdc.1)?;
                        let r = props.get_ref(OC)?;
                        let d = props.get::<Dict<'_>>(OC).unwrap_or_default();
                        Some((d, r))
                    });

                if let Some((dict, oc_ref)) = oc {
                    context.ocg_state.begin_ocg(&dict, oc_ref.into());
                } else {
                    context.ocg_state.begin_marked_content();
                }

                device.begin_marked_content(bdc.0, properties.as_ref());
            }
            TypedInstruction::MarkedContentPointWithProperties(_) => {}
            TypedInstruction::EndMarkedContent(_) => {
                context.ocg_state.end_marked_content();
                device.end_marked_content();
            }
            TypedInstruction::MarkedContentPoint(_) => {}
            TypedInstruction::BeginMarkedContent(bmc) => {
                context.ocg_state.begin_marked_content();
                device.begin_marked_content(bmc.0, None);
            }
            TypedInstruction::BeginText(_) => {
                context.text_state_mut().text_matrix = Affine::IDENTITY;
                context.text_state_mut().text_line_matrix = Affine::IDENTITY;
            }
            TypedInstruction::SetTextMatrix(m) => {
                let m = Affine::new([
                    m.0.as_f64(),
                    m.1.as_f64(),
                    m.2.as_f64(),
                    m.3.as_f64(),
                    m.4.as_f64(),
                    m.5.as_f64(),
                ]);
                context.text_state_mut().text_line_matrix = m;
                context.text_state_mut().text_matrix = m;
            }
            TypedInstruction::EndText(_) => {
                let has_outline = context.text_state().clip_paths.segments().next().is_some();

                if has_outline {
                    let clip_path = context.ctm() * context.text_state().clip_paths.clone();

                    context.push_clip_path(clip_path, FillRule::NonZero, device);
                }

                context.text_state_mut().clip_paths.truncate(0);
            }
            TypedInstruction::TextFont(t) => {
                let name = t.0;

                let font = if let Some(font_dict) = font_dict_cache.get(name).cloned() {
                    context.resolve_font(&font_dict)
                } else if let Some(font_dict) = resources.get_font(name) {
                    font_dict_cache.insert(name.clone(), font_dict.clone());
                    context.resolve_font(&font_dict)
                } else {
                    context.fallback_font()
                };

                context.text_state_mut().font_size = t.1.as_f32();
                context.text_state_mut().font = font;
            }
            TypedInstruction::ShowText(s) => {
                if context.text_state().font.is_none() {
                    context.text_state_mut().font = context.fallback_font();
                }

                text::show_text_string(context, device, resources, s.0);
            }
            TypedInstruction::ShowTexts(s) => {
                if context.text_state().font.is_none() {
                    context.text_state_mut().font = context.fallback_font();
                }

                text::begin_glyph_run(context);
                for obj in s.0.iter::<Object<'_>>() {
                    match obj {
                        Object::Number(num) => {
                            text::apply_glyph_run_adjustment(context, num.as_f32());
                        }
                        Object::String(text) => {
                            text::append_text_string(context, resources, &text);
                        }
                        _ => {}
                    }
                }
                text::show_glyph_run(context, device);
            }
            TypedInstruction::HorizontalScaling(h) => {
                context.text_state_mut().horizontal_scaling = h.0.as_f32();
            }
            TypedInstruction::TextLeading(tl) => {
                context.text_state_mut().leading = tl.0.as_f32();
            }
            TypedInstruction::CharacterSpacing(c) => {
                context.text_state_mut().char_space = c.0.as_f32();
            }
            TypedInstruction::WordSpacing(w) => {
                context.text_state_mut().word_space = w.0.as_f32();
            }
            TypedInstruction::NextLine(n) => {
                let (tx, ty) = (n.0.as_f64(), n.1.as_f64());
                text::next_line(context, tx, ty);
            }
            TypedInstruction::NextLineUsingLeading(_) => {
                text::next_line(context, 0.0, -context.text_state().leading as f64);
            }
            TypedInstruction::NextLineAndShowText(n) => {
                text::next_line(context, 0.0, -context.text_state().leading as f64);
                text::show_text_string(context, device, resources, n.0);
            }
            TypedInstruction::TextRenderingMode(r) => {
                let mode = match r.0.as_i64() {
                    0 => TextRenderingMode::Fill,
                    1 => TextRenderingMode::Stroke,
                    2 => TextRenderingMode::FillStroke,
                    3 => TextRenderingMode::Invisible,
                    4 => TextRenderingMode::FillAndClip,
                    5 => TextRenderingMode::StrokeAndClip,
                    6 => TextRenderingMode::FillAndStrokeAndClip,
                    7 => TextRenderingMode::Clip,
                    _ => TextRenderingMode::Fill,
                };

                context.text_state_mut().render_mode = mode;
            }
            TypedInstruction::NextLineAndSetLeading(n) => {
                let (tx, ty) = (n.0.as_f64(), n.1.as_f64());
                context.text_state_mut().leading = -ty as f32;
                text::next_line(context, tx, ty);
            }
            TypedInstruction::ShapeGlyph(_) => {}
            TypedInstruction::XObject(x) => {
                let cache = context.interpreter_cache.object_cache.clone();
                let warning_sink = context.settings.warning_sink.clone();
                let transfer_function = context.compositing().transfer_function.clone();
                if let Some(x_object) = resources.get_x_object(x.0).and_then(|s| {
                    XObject::new(
                        &s,
                        |name| context.get_color_space(resources, name),
                        &warning_sink,
                        &cache,
                        transfer_function.clone(),
                    )
                }) {
                    x_object.draw(resources, context, device);
                }
            }
            TypedInstruction::InlineImage(i) => {
                let warning_sink = context.settings.warning_sink.clone();
                let transfer_function = context.compositing().transfer_function.clone();
                let cache = context.interpreter_cache.object_cache.clone();
                if let Some(x_object) = ImageXObject::new(
                    i.0,
                    |name| context.get_color_space(resources, name),
                    &warning_sink,
                    &cache,
                    transfer_function,
                ) {
                    x_object.draw(context, device);
                }
            }
            TypedInstruction::TextRise(t) => {
                context.text_state_mut().rise = t.0.as_f32();
            }
            TypedInstruction::Shading(s) => {
                if !context.ocg_state.is_visible() {
                    continue;
                }

                let transfer_function = context.compositing().transfer_function.clone();

                if let Some(mut shading) = resources.get_shading(s.0).and_then(|o| {
                    let (dict, stream) = dict_or_stream(&o)?;
                    Shading::new(dict, stream, &context.interpreter_cache.object_cache)
                }) {
                    shading.background = None;

                    let mut bbox = context.bbox();
                    if let Some(bounds) = shading.mesh_bounds {
                        // Snapped outwards so the sampled texture stays aligned with device pixels.
                        let bounds = context.ctm().transform_rect_bbox(bounds);
                        bbox = bbox.intersect(bounds.expand().inflate(1.0, 1.0));
                    }

                    context.save_state();
                    context.push_root_transform();
                    let paint = context.fill_paint_mut();
                    paint.pattern = Some(Pattern::Shading(ShadingPattern {
                        shading: Arc::new(shading),
                        matrix: Affine::IDENTITY,
                        opacity: 1.0,
                        transfer_function: transfer_function.clone(),
                    }));
                    paint.color_space = ColorSpace::pattern();

                    let bbox = bbox.to_path(0.1);
                    let inverted_bbox = context.ctm().inverse() * bbox;
                    fill_path_impl(context, device, FillRule::NonZero, Some(&inverted_bbox));

                    context.pop_root_transform();
                    context.restore_state(device);
                }
            }
            TypedInstruction::BeginCompatibility(_) => {}
            TypedInstruction::EndCompatibility(_) => {}
            TypedInstruction::ColorGlyph(_) => {}
            TypedInstruction::ShowTextWithParameters(t) => {
                context.text_state_mut().word_space = t.0.as_f32();
                context.text_state_mut().char_space = t.1.as_f32();
                text::next_line(context, 0.0, -context.text_state().leading as f64);
                text::show_text_string(context, device, resources, t.2);
            }
            _ => {}
        }
    }

    // A pending path, including `W`/`W*`, can't continue past its content stream.
    context.path_mut().truncate(0);
    *(context.clip_mut()) = None;

    while context.num_states() > num_states {
        context.restore_state(device);
    }
}
