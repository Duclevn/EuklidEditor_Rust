use anyrender::{AntiAliasing, GlyphPixelSnap, PaintScene};
use blitz_dom::{BaseDocument, NodeId, node::TextBrush};
use kurbo::{Affine, Rect};
use parley::{Affinity, Cursor, GlyphRun, Layout, Line, PositionedLayoutItem, Selection};
use peniko::Fill;
use std::sync::Arc;

use crate::color::Color;
use crate::text_decorations::{
    DecorationRunGeometry, DecorationStackEntry, LineDecoration, ResolvedDecoration,
    ResolvedTextShadow, WinAscentCache, draw_line_text_shadows, flush_line_decorations,
    resolve_decoration_entry,
};
use crate::{FONT_EMBOLDEN_ENABLED, SELECTION_COLOR};

/// Per glyph run values recorded while walking a line, so the line can be painted in
/// passes (shadows beneath, then glyphs) without re-resolving styles.
pub(crate) struct RunRecord {
    pub(crate) fill_color: Color,
    pub(crate) shadows: Option<Arc<[ResolvedTextShadow]>>,
    /// Euklid Editor: how far `position: relative` moves it.
    pub(crate) shift: kurbo::Vec2,
}

/// Euklid Editor: how far `position: relative` moves the text of an inline element, by itself and by those around it.
pub(crate) fn moved(doc: &BaseDocument, id: NodeId, root: NodeId, scale: f64) -> kurbo::Vec2 {
    use style::computed_values::position::T as Position;
    use style::values::{computed::{CSSPixelLength, position::Inset}, generics::position::GenericInset};
    let mut shift = kurbo::Vec2::ZERO;
    let mut at = Some(id).filter(|id| *id != root);
    while let Some(node) = at.and_then(|id| doc.get_node(id)) {
        if let Some(style) = node.primary_styles()
            && style.get_box().position == Position::Relative
        {
            let p = style.get_position();
            let px = |i: &Inset| match i {
                GenericInset::LengthPercentage(l) => Some(l.resolve(CSSPixelLength::new(0.0)).px() as f64),
                _ => None,
            };
            let one = |a: &Inset, b: &Inset| px(a).or_else(|| px(b).map(|b| -b)).unwrap_or(0.0);
            shift += kurbo::Vec2::new(one(&p.left, &p.right), one(&p.top, &p.bottom)) * scale;
        }
        at = node.parent.filter(|id| *id != root);
    }
    shift
}

/// Reusable scratch storage for drawing text across all inline formatting contexts in a
/// document. The vectors are cleared between uses without releasing their allocations.
#[derive(Default)]
pub(crate) struct DrawTextContext {
    stack: Vec<DecorationStackEntry>,
    path_scratch: Vec<NodeId>,
    deco_boxes: Vec<LineDecoration>,
    run_records: Vec<RunRecord>,
    win_ascent_ratios: WinAscentCache,
}

#[derive(Clone, Copy)]
pub(crate) struct TextPaintOptions {
    pub scale: f64,
    pub brush_override: Option<Color>,
    pub hint: bool,
}

pub(crate) fn stroke_text<'a>(
    scene: &mut impl PaintScene,
    lines: impl Iterator<Item = Line<'a, TextBrush>>,
    doc: &BaseDocument,
    transform: Affine,
    options: TextPaintOptions,
    inline_root_id: NodeId,
    context: &mut DrawTextContext,
) {
    let TextPaintOptions {
        scale,
        brush_override,
        hint,
    } = options;
    let DrawTextContext {
        stack,
        path_scratch,
        deco_boxes,
        run_records,
        win_ascent_ratios,
    } = context;
    stack.clear();
    path_scratch.clear();
    deco_boxes.clear();
    run_records.clear();

    // Persistent stack mirroring the ancestor path (inline root -> current run's
    // node) as we walk the runs. The `text-decoration-*` properties are *not*
    // inherited; instead a decoration set on an ancestor is propagated to the
    // descendant text it wraps. Rather than re-resolving styles for the whole
    // ancestor chain on every run, we cache each node's resolved values here and,
    // for each run, only resolve styles for the nodes newly descended into (popping
    // as we ascend). `path_scratch` is a reusable buffer for the run's node path.
    let mut last_moved = (None, kurbo::Vec2::ZERO);
    for line in lines {
        // Decorations accumulated for this line, keyed by decorating box, so each box is
        // painted once (spanning all its runs) using its own font — matching Firefox, which
        // draws one decoration per box rather than one stepped segment per differently-sized
        // run. Clearing preserves the allocation for the next line and inline context.
        deco_boxes.clear();
        run_records.clear();
        let mut line_has_shadows = false;
        // The underline of the text an input method is composing on this line, spanning its runs.
        let mut composing: Option<LineDecoration> = None;

        // Pass 1: resolve styles for every glyph run on the line (recording the values
        // needed to paint it) and accumulate decorations. Painting is deferred so text
        // shadows can be drawn beneath *all* of the line's text and decorations.
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            // Euklid Editor: the edge of an inline box is no text.
            if glyph_run.style().brush.edge != 0 {
                run_records.push(RunRecord { fill_color: Color::TRANSPARENT, shadows: None, shift: Default::default() });
                continue;
            }
            let run = glyph_run.run();
            let font = run.font();
            let font_size = run.font_size();
            let metrics = run.font_metrics();
            let style = glyph_run.style();

            let css_font_size = font_size as f64 / scale;

            // Reconcile the stack with this run's ancestor path. Build the path
            // (inline root -> run node), keep the shared prefix already on the stack,
            // pop the rest, and resolve styles only for the newly-descended nodes.
            path_scratch.clear();
            let mut walk_id = Some(style.brush.id);
            while let Some(node_id) = walk_id {
                path_scratch.push(node_id);
                if node_id == inline_root_id {
                    break;
                }
                walk_id = doc.get_node(node_id).and_then(|node| node.parent);
            }
            path_scratch.reverse();

            let shared = stack
                .iter()
                .zip(path_scratch.iter())
                .take_while(|(entry, node_id)| entry.node_id == **node_id)
                .count();
            stack.truncate(shared);
            for &node_id in &path_scratch[shared..] {
                let entry = resolve_decoration_entry(doc, node_id, stack.last(), scale);
                stack.push(entry);
            }

            // The glyph colour and `text-shadow` come from the run's own node (the stack
            // top): both inherit, so the innermost inline element already carries the
            // right values. Shadows are not part of a `background-clip: text` mask, so
            // they are dropped when the brush is overridden.
            let (fill_color, shadows) = stack
                .last()
                .map(|e| (e.fill_color, e.text_shadows.clone()))
                .unwrap_or((Color::BLACK, None));
            let fill_color = brush_override.unwrap_or(fill_color);
            let shadows = shadows.filter(|_| brush_override.is_none());
            line_has_shadows |= shadows.is_some();
            // Runs of one element stand together, so the walk is not made twice for most of them.
            if last_moved.0 != Some(style.brush.id) {
                last_moved = (Some(style.brush.id), moved(doc, style.brush.id, inline_root_id, scale));
            }
            run_records.push(RunRecord {
                fill_color,
                shadows,
                shift: last_moved.1,
            });

            // Accumulate this run's contribution to each decorating box on its ancestor
            // path. The decoration is drawn once per box after the whole line has been
            // walked (see `flush_line_decorations`), so mixed font sizes within a box
            // produce a single straight line rather than one stepped segment per run.
            let geometry = DecorationRunGeometry {
                baseline: glyph_run.baseline(),
                ascent: metrics.ascent,
                descent: metrics.descent,
                underline_offset: metrics.underline_offset,
                underline_size: metrics.underline_size,
                strikethrough_size: metrics.strikethrough_size,
                font: font.clone(),
                font_size,
                css_font_size,
            };
            let run_node_id = style.brush.id;
            let run_x0 = glyph_run.offset() as f64;
            let run_x1 = run_x0 + glyph_run.advance() as f64;

            for entry in stack.iter() {
                if entry.decoration.is_none() {
                    continue;
                }
                let idx = match deco_boxes.iter().position(|d| d.node_id == entry.node_id) {
                    Some(idx) => idx,
                    None => {
                        deco_boxes.push(LineDecoration {
                            node_id: entry.node_id,
                            deco: entry.decoration.clone().unwrap(),
                            min_x: f64::INFINITY,
                            max_x: f64::NEG_INFINITY,
                            own: None,
                            first: None,
                        });
                        deco_boxes.len() - 1
                    }
                };
                let acc = &mut deco_boxes[idx];
                acc.min_x = acc.min_x.min(run_x0);
                acc.max_x = acc.max_x.max(run_x1);
                if acc.first.is_none() {
                    acc.first = Some(geometry.clone());
                }
                // A run whose innermost node is the box itself is the box's own text, so
                // its font is the one Firefox positions and sizes the decoration with.
                if entry.node_id == run_node_id {
                    acc.own = Some(geometry.clone());
                }
            }

            // A text input's editor underlines the text an input method is composing.
            if style.underline.is_some() {
                let acc = composing.get_or_insert_with(|| LineDecoration {
                    node_id: run_node_id,
                    deco: ResolvedDecoration::composition_underline(fill_color),
                    min_x: f64::INFINITY,
                    max_x: f64::NEG_INFINITY,
                    own: None,
                    first: None,
                });
                acc.min_x = acc.min_x.min(run_x0);
                acc.max_x = acc.max_x.max(run_x1);
                acc.first.get_or_insert(geometry);
            }
        }

        // Pass 2: text shadows, beneath all of the line's text and decorations.
        if line_has_shadows {
            draw_line_text_shadows(
                scene,
                &line,
                run_records,
                deco_boxes,
                win_ascent_ratios,
                transform,
                options,
                inline_root_id,
            );
        }

        // Pass 3: the glyphs themselves.
        for (glyph_run, record) in glyph_runs(&line).zip(run_records.iter()) {
            draw_glyph_run(scene, &glyph_run, record.fill_color, transform.pre_translate(record.shift), hint);
        }

        // Pass 4: decorations, on top of the glyphs.
        for boxes in deco_boxes.chunks(1).rev() {
            flush_line_decorations(
                scene,
                transform.pre_translate(moved(doc, boxes[0].node_id, inline_root_id, scale)),
                options,
                boxes,
                win_ascent_ratios,
                inline_root_id,
                line.metrics().baseline,
                None,
            );
        }
        if let Some(composing) = composing {
            flush_line_decorations(
                scene,
                transform,
                options,
                std::slice::from_ref(&composing),
                win_ascent_ratios,
                inline_root_id,
                line.metrics().baseline,
                None,
            );
        }
    }
}

/// The glyph runs of a line, in order (matching the order of the recorded `RunRecord`s).
pub(crate) fn glyph_runs<'a, 'b>(
    line: &'b Line<'a, TextBrush>,
) -> impl Iterator<Item = GlyphRun<'a, TextBrush>> + 'b {
    line.items().filter_map(|item| match item {
        PositionedLayoutItem::GlyphRun(glyph_run) => Some(glyph_run),
        PositionedLayoutItem::InlineBox(_) => None,
    })
}

/// Draw a glyph run's glyphs in a single colour.
pub(crate) fn draw_glyph_run(
    scene: &mut impl PaintScene,
    glyph_run: &GlyphRun<'_, TextBrush>,
    color: Color,
    transform: Affine,
    hint: bool,
) {
    let run = glyph_run.run();
    let font_size = run.font_size();
    // Zero-size text is invisible, but hinting can give its glyphs ink. Fully
    // transparent text is skipped too: backends draw color (emoji) glyphs opaque.
    if font_size <= 0.0 || color.components[3] <= 0.0 {
        return;
    }
    let glyph_xform = run
        .synthesis()
        .skew()
        .map(|angle| Affine::skew(-angle.to_radians().tan() as f64, 0.0));

    let embolden = if FONT_EMBOLDEN_ENABLED {
        font_embolden(font_size as f64, color, transform)
    } else if made_bold(glyph_run) {
        // Euklid Editor: a family without bold letters gets them made, as much as a browser makes them (Skia).
        let part = (1.0 / 24.0) + ((font_size as f64 - 9.0) / 27.0).clamp(0.0, 1.0) * (1.0 / 32.0 - 1.0 / 24.0);
        let more = font_size as f64 * part / 2.0;
        kurbo::Vec2::new(more, more)
    } else {
        kurbo::Vec2::default()
    };

    let pixel_snap = if !hint {
        GlyphPixelSnap::None
    } else if FONT_EMBOLDEN_ENABLED {
        GlyphPixelSnap::Baseline
    } else {
        GlyphPixelSnap::Hinted
    };

    let normalized_coords: &[i16] = bytemuck::cast_slice(run.normalized_coords());
    scene.draw_glyphs(
        run.font(),
        font_size,
        pixel_snap,
        normalized_coords,
        embolden,
        Fill::NonZero,
        &anyrender::Paint::from(color),
        1.0,
        transform,
        glyph_xform,
        glyph_run.positioned_glyphs().map(|glyph| anyrender::Glyph {
            id: glyph.id as _,
            x: glyph.x,
            y: glyph.y,
        }),
        AntiAliasing::Enabled,
    );
}

/// Euklid Editor: where a line is cut, and the `…` that stands there.
pub(crate) struct LineEnd {
    pub x: f32,
    y: f32,
    font: peniko::FontData,
    size: f32,
    glyph: u32,
}

/// Euklid Editor: where `line` ends so that `…` fits within `wide`: after its last letter that fits. Nothing where the
/// whole line fits, unless `more` lines follow that are not shown.
pub(crate) fn line_end(line: &Line<'_, TextBrush>, wide: f32, more: bool) -> Option<LineEnd> {
    use skrifa::MetadataProvider as _;
    let mut runs = glyph_runs(line).filter(|r| r.style().brush.edge == 0);
    let first = runs.next()?;
    let ends = line.items().map(|i| match i {
        PositionedLayoutItem::GlyphRun(r) => r.offset() + r.advance(),
        PositionedLayoutItem::InlineBox(b) => b.x + b.width,
    });
    let end = ends.fold(0.0, f32::max) - line.metrics().hanging_advance;
    if !more && end <= wide + 0.5 {
        return None;
    }
    let (font, size) = (first.run().font().clone(), first.run().font_size());
    let f = skrifa::FontRef::from_index(font.data.data(), font.index).ok()?;
    let glyph = f.charmap().map('…')?;
    let own = f.glyph_metrics(skrifa::instance::Size::new(size), skrifa::instance::LocationRef::default()).advance_width(glyph)?;
    let limit = wide - own;
    let mut x = 0.0f32;
    for item in line.items() {
        match item {
            PositionedLayoutItem::GlyphRun(r) => {
                let mut at = r.offset();
                for g in r.glyphs() {
                    at += g.advance;
                    if at <= limit {
                        x = x.max(at);
                    } else if x == 0.0 {
                        x = at.min(wide);
                    }
                }
            }
            PositionedLayoutItem::InlineBox(b) if b.x + b.width <= limit => x = x.max(b.x + b.width),
            PositionedLayoutItem::InlineBox(_) => {}
        }
    }
    Some(LineEnd { x: x.min(end.max(0.0)), y: first.baseline(), font, size, glyph: glyph.to_u32() })
}

pub(crate) fn draw_line_end(scene: &mut impl PaintScene, end: &LineEnd, color: Color, transform: Affine) {
    scene.draw_glyphs(
        &end.font,
        end.size,
        GlyphPixelSnap::Hinted,
        &[],
        kurbo::Vec2::default(),
        Fill::NonZero,
        &anyrender::Paint::from(color),
        1.0,
        transform,
        None,
        std::iter::once(anyrender::Glyph { id: end.glyph, x: end.x, y: end.y }),
        AntiAliasing::Enabled,
    );
}

/// The layout-space box covered by a glyph run: its advance horizontally and the font's
/// ascent/descent vertically.
pub(crate) fn glyph_run_rect(glyph_run: &GlyphRun<'_, TextBrush>) -> Rect {
    let metrics = glyph_run.run().font_metrics();
    let x0 = glyph_run.offset() as f64;
    let x1 = x0 + glyph_run.advance() as f64;
    let baseline = glyph_run.baseline() as f64;
    let y0 = baseline - metrics.ascent as f64;
    let y1 = baseline + metrics.descent as f64;
    Rect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
}

/// Draw selection highlight rectangles for the given byte range in a layout.
/// Uses Parley's Selection type for accurate geometry calculation.
pub(crate) fn draw_text_selection(
    scene: &mut impl PaintScene,
    layout: &Layout<TextBrush>,
    transform: Affine,
    selection_start: usize,
    selection_end: usize,
) {
    let anchor = Cursor::from_byte_index(layout, selection_start, Affinity::Downstream);
    let focus = Cursor::from_byte_index(layout, selection_end, Affinity::Downstream);
    let selection = Selection::new(anchor, focus);

    selection.geometry_with(layout, |rect, _line_idx| {
        let rect = kurbo::Rect::new(rect.x0, rect.y0, rect.x1, rect.y1);
        scene.fill(
            Fill::NonZero,
            transform,
            SELECTION_COLOR,
            None,
            &rect,
            AntiAliasing::Enabled,
        );
    });
}

/// Approximates macOS font smoothing (stem dilation). CoreGraphics dilates each side by an amount
/// in device pixels that grows with the device ppem up to 0.3px (fitted to Safari's ink at 9-72px
/// and 1x-3x scale), and keeps dilating at large sizes, so there is no ppem cutoff. glifo applies
/// the embolden in user units, so the device amounts are divided by the transform's scale.
fn font_embolden(font_size: f64, color: Color, transform: Affine) -> kurbo::Vec2 {
    const MAX_DEVICE_EMBOLDEN: f64 = 0.3;
    let [a, b, c, d, _, _] = transform.as_coeffs();
    let (scale_x, scale_y) = (a.hypot(b), c.hypot(d));
    let device_ppem = font_size * (a * d - b * c).abs().sqrt();
    if scale_x == 0.0 || scale_y == 0.0 || !device_ppem.is_finite() {
        return kurbo::Vec2::default();
    }
    let fs = device_ppem * embolden_scale(color);
    kurbo::Vec2::new(
        (0.0121 * fs).min(MAX_DEVICE_EMBOLDEN) / scale_x,
        (0.015125 * fs).min(MAX_DEVICE_EMBOLDEN) / scale_y,
    )
}

/// Scales Pathfinder's stem-darkening factors by the text's relative luminance. CoreText
/// dilates light text more than dark text; the points are fitted to Safari's ink for text
/// colours from black to white on black and white backgrounds.
fn embolden_scale(color: Color) -> f64 {
    const POINTS: [(f64, f64); 4] = [(0.1, 0.5), (0.125, 0.72), (0.35, 0.72), (1.0, 1.3)];
    let lum = color.discard_alpha().relative_luminance() as f64;
    let mut prev = POINTS[0];
    if lum <= prev.0 {
        return prev.1;
    }
    for point in &POINTS[1..] {
        if lum <= point.0 {
            return prev.1 + (point.1 - prev.1) * (lum - prev.0) / (point.0 - prev.0);
        }
        prev = *point;
    }
    prev.1
}

/// Euklid Editor: as in a browser, letters asked for with a weight of 600 or more are made bold where the font has less.
/// The font's list says so only from 200 above the font's own weight on.
fn made_bold(glyph_run: &GlyphRun<'_, TextBrush>) -> bool {
    let run = glyph_run.run();
    run.synthesis().embolden() || (glyph_run.style().brush.bold && {
        use skrifa::MetadataProvider as _;
        let font = run.font();
        skrifa::FontRef::from_index(font.data.data(), font.index).is_ok_and(|f| {
            f.axes().get_by_tag(skrifa::Tag::new(b"wght")).is_none() && f.attributes().weight.value() < 600.0
        })
    })
}
