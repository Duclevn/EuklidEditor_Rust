use crate::cells::CellStyle;
use euklid_glyph::Look;
use crate::{Canvas, Color, Rect};
use parley::{
    Alignment, AlignmentOptions, BaselineShift, AlignmentBaseline, FontContext, FontFamily, FontStyle, FontWeight, InlineBox,
    InlineBoxKind, LayoutContext, LineHeight, OverflowWrap, PositionedLayoutItem, StyleProperty, TextWrapMode, VerticalAlign, WordBreak,
};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use swash::scale::{image::Content, Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Format, Transform, Vector};
use swash::FontRef;

pub type Layout = parley::Layout<Color>;

/// Which font family a run uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum FontKind {
    #[default]
    Ui,
    Code,
    Serif,
    Terminal,
    /// What a browser takes where a page asks for no more than `sans-serif`.
    Sans,
    /// The same for `monospace`.
    Fixed,
    /// A list of families of a document's own, see [`FontKind::list`].
    List(&'static str),
}

impl FontKind {
    /// The first installed family of a CSS list. A name is kept for as long as the program runs, so only so many are taken.
    pub fn list(families: &str) -> Self {
        static KNOWN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = known.iter().find(|k| **k == families) {
            return Self::List(k);
        }
        if known.len() >= 64 || families.len() > 400 {
            return Self::Sans;
        }
        known.push(Box::leak(families.to_owned().into_boxed_str()));
        Self::List(known[known.len() - 1])
    }
}

/// The families behind [`FontKind`]; CSS lists, first installed wins.
#[derive(Clone, Debug)]
pub struct FontSettings {
    pub ui: String,
    pub code: String,
    pub serif: String,
    pub terminal: String,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            ui: "'Segoe UI', 'Noto Sans', 'DejaVu Sans', system-ui, sans-serif".into(),
            // The chain of the original's ui/CodeFont.h.
            code: CODE_FONTS.into(),
            serif: "'Cambria', 'Noto Serif', serif".into(),
            terminal: "'Cascadia Mono', Consolas, monospace".into(),
        }
    }
}

/// A sign that is a colored picture by itself, or is asked to be one, comes from these, also when the font of the text has a
/// plain drawing of it. So browsers do.
const EMOJI_FONTS: &str = "'Segoe UI Emoji', 'Apple Color Emoji', 'Noto Color Emoji'";

fn emoji(text: &str) -> Vec<std::ops::Range<usize>> {
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthChar;
    let own = |c: char| matches!(c, '\u{231a}'..='\u{2b55}' | '\u{1f000}'..='\u{1faff}') && c.width() == Some(2) || matches!(c, '\u{1f1e6}'..='\u{1f1ff}');
    if !text.chars().any(|c| c == '\u{fe0f}' || own(c)) {
        return vec![];
    }
    text.grapheme_indices(true)
        .filter(|(_, g)| !g.contains('\u{fe0e}') && (g.contains('\u{fe0f}') || g.chars().next().is_some_and(own)))
        .map(|(i, g)| i..i + g.len())
        .collect()
}

/// Fonts of signs, asked before a Chinese one is, whose signs are twice as wide.
pub const SIGN_FONTS: [&str; 9] = ["Segoe UI Symbol", "Segoe UI Emoji", "Cambria Math", "Segoe UI Historic", "DejaVu Sans", "Noto Sans Symbols", "Noto Sans Symbols2", "Noto Sans Math", "Noto Color Emoji"];

/// A sign like a ticked box belongs to no script, so the system is asked for a font of the letters around it, and that one need
/// not have it. The fonts of the Chinese script are asked last for every text: the ones of signs go in front of them. `$fontique`
/// is the version of the crate that the collection is of.
#[macro_export]
macro_rules! signs_have_a_font {
    ($fontique:path, $collection:expr) => {{
        use $fontique as f;
        let c = $collection;
        let key = || f::FallbackKey::new(f::Script::from_bytes(*b"Hani"), None);
        let han: Vec<_> = c.fallback_families(key()).collect();
        let signs: Vec<_> = $crate::SIGN_FONTS.iter().filter_map(|n| c.family_id(n)).filter(|i| !han.contains(i)).collect();
        c.set_fallbacks(key(), signs.into_iter().chain(han));
    }};
}

const PAGE_CODE_FONTS: &str = "'Cascadia Code', 'JetBrains Mono', Consolas, Menlo, 'DejaVu Sans Mono', 'Liberation Mono', monospace";
const SANS_FONTS: &str = "Arial, 'Liberation Sans', 'Noto Sans', 'DejaVu Sans', sans-serif";
const FIXED_FONTS: &str = "Consolas, 'Courier New', 'DejaVu Sans Mono', 'Liberation Mono', monospace";
const CODE_FONTS: &str = "Consolas, Menlo, 'JetBrains Mono', 'Cascadia Mono', 'Cascadia Code', 'DejaVu Sans Mono', 'Liberation Mono', monospace";

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpanStyle {
    pub font: FontKind,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub color: Color,
    pub underline: bool,
    pub strike: bool,
    /// Raise the run (superscript), in pixels; negative lowers it.
    pub raise: f32,
    /// Room after each letter, in pixels.
    pub after: f32,
    /// A line may end between any two letters. Counts for the whole text.
    pub anywhere: bool,
}

impl SpanStyle {
    pub fn new(font: FontKind, size: f32, color: Color) -> Self {
        Self { font, size, weight: 400, italic: false, color, underline: false, strike: false, raise: 0.0, after: 0.0, anywhere: false }
    }
    pub fn bold(self) -> Self {
        Self { weight: 700, ..self }
    }
    pub fn weight(self, weight: u16) -> Self {
        Self { weight, ..self }
    }
}

#[derive(Clone, Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub style: SpanStyle,
}

/// A box in the flow of a paragraph: a formula or an image.
#[derive(Clone, Copy, Debug)]
pub struct Inline {
    pub id: u64,
    pub index: usize,
    pub width: f32,
    pub height: f32,
    /// Distance from the top of the box to the text baseline.
    pub baseline: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct GlyphKey {
    font: u64,
    index: u32,
    glyph: u16,
    size: u32,
    sub: u8,
    bold: bool,
    skew: i8,
    coords: u64,
    color: u32,
    look: Look,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Mask,
    /// Coverage for red, green and blue.
    Lcd,
    Picture,
}

struct Glyph {
    /// No other glyph of this run of the program has it.
    id: u64,
    left: i32,
    top: i32,
    w: u32,
    h: u32,
    kind: Kind,
    data: Vec<u8>,
}

/// Fonts, shaping and the glyph cache. One per thread; see [`with_text`].
pub struct TextEngine {
    pub fonts: FontContext,
    ctx: LayoutContext<Color>,
    scale: ScaleContext,
    glyphs: HashMap<GlyphKey, Option<Rc<Glyph>>>,
    glyph_bytes: usize,
    settings: FontSettings,
    advances: HashMap<(FontKind, u32, u16, Look), f32>,
    shaped: HashMap<(u64, u32, u16, bool, FontKind), Option<Rc<Vec<Shaped>>>>,
}

/// A shaped cluster: glyphs of one font, placed from the pen position on the baseline.
pub(crate) struct Shaped {
    font: parley::FontData,
    key: GlyphKey,
    coords: Vec<i16>,
    glyphs: Vec<(u16, f32, f32)>,
    pub(crate) advance: f32,
}

thread_local! {
    static ENGINE: RefCell<Option<TextEngine>> = const { RefCell::new(None) };
}

/// Runs `f` with this thread's text engine. Not re-entrant.
pub fn with_text<R>(f: impl FnOnce(&mut TextEngine) -> R) -> R {
    ENGINE.with(|e| f(e.borrow_mut().get_or_insert_with(TextEngine::new)))
}

/// Parley counts the styles of a text in 16 bits; an emoji takes two of its own from the stretch around it.
const MOST_STYLES: usize = 30_000;

impl TextEngine {
    fn new() -> Self {
        let mut fonts = FontContext::new();
        crate::signs_have_a_font!(parley::fontique, &mut fonts.collection);
        Self {
            fonts,
            ctx: LayoutContext::new(),
            scale: ScaleContext::new(),
            glyphs: HashMap::new(),
            glyph_bytes: 0,
            settings: FontSettings::default(),
            advances: HashMap::new(),
            shaped: HashMap::new(),
        }
    }

    pub(crate) fn shaped(&mut self, text: &str, style: CellStyle) -> Option<Rc<Vec<Shaped>>> {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in text.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        let key = (h, style.size.to_bits(), style.weight, style.italic, style.font);
        if let Some(r) = self.shaped.get(&key) {
            return r.clone();
        }
        if self.shaped.len() > 60_000 {
            self.shaped.clear();
        }
        let l = self.line(text, &[], Self::cell_span(style));
        let mut out = vec![];
        if let Some(line) = l.get(0) {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let r = run.run();
                let coords: Vec<i16> = r.normalized_coords().iter().map(|c| c.to_bits()).collect();
                let key = run_key(r, &coords);
                let glyphs = run.positioned_glyphs().map(|g| (g.id as u16, g.x, g.y - run.baseline())).collect();
                out.push(Shaped { font: r.font().clone(), key, coords, glyphs, advance: run.advance() });
            }
        }
        let out = (!out.is_empty()).then(|| Rc::new(out));
        self.shaped.insert(key, out.clone());
        out
    }

    pub(crate) fn draw_shaped(&mut self, c: &mut Canvas, r: &Shaped, x: f32, baseline: f32, color: Color) {
        let baseline = baseline.round();
        let look = euklid_glyph::look();
        for &(id, gx, gy) in &r.glyphs {
            let (px, sub) = place(x + gx, look);
            let key = GlyphKey { glyph: id, sub, look, ..r.key };
            let Some(gl) = self.glyph(&r.font, key, &r.coords, color) else { continue };
            let (ix, iy) = (px as i32 + gl.left, (baseline + gy).round() as i32 - gl.top);
            gl.paint(c, ix, iy, color, look);
        }
    }

    /// `family` is a name the user chose, tried before the built-in chain. Empty restores the chain.
    pub fn set_code_family(&mut self, family: &str) {
        let clean: String = family.chars().filter(|c| !matches!(c, '\'' | '"' | '\\' | ',')).collect();
        self.settings.code = if clean.trim().is_empty() { CODE_FONTS.into() } else { format!("'{}', {CODE_FONTS}", clean.trim()) };
        self.advances.clear();
        self.shaped.clear();
    }

    /// The families the user named for the terminal, in order.
    pub fn set_terminal_families(&mut self, list: &str) {
        let names = list.split(',').map(|n| n.chars().filter(|c| !matches!(c, '\'' | '"' | '\\')).collect::<String>());
        let names = names.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty() && n != "monospace").map(|n| format!("'{n}', "));
        self.settings.terminal = names.chain(["monospace".to_owned()]).collect();
        self.advances.clear();
        self.shaped.clear();
    }

    pub fn settings(&self) -> &FontSettings {
        &self.settings
    }

    pub fn family_names(&mut self) -> Vec<String> {
        let mut v: Vec<String> = self.fonts.collection.family_names().map(str::to_owned).collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    /// Whether every one of a few letters of the family has the same width.
    pub fn is_fixed_pitch(&mut self, family: &str) -> bool {
        let old = std::mem::replace(&mut self.settings.code, format!("'{}'", family.replace('\'', "")));
        let s = SpanStyle::new(FontKind::Code, 32.0, Color::BLACK);
        let w: Vec<f32> = ["i", "M", "."].iter().map(|t| self.line(t, &[], s).width()).collect();
        self.settings.code = old;
        w[0] > 0.0 && (w[0] - w[1]).abs() < 0.01 && (w[0] - w[2]).abs() < 0.01
    }

    fn family(&self, k: FontKind) -> FontFamily<'static> {
        FontFamily::Source(Cow::Owned(match k {
            FontKind::Ui => self.settings.ui.clone(),
            // A page's own list, not the editor's font.
            FontKind::Code if euklid_glyph::look() == Look::Page => PAGE_CODE_FONTS.into(),
            FontKind::Code => self.settings.code.clone(),
            FontKind::Sans => SANS_FONTS.into(),
            FontKind::Fixed => FIXED_FONTS.into(),
            FontKind::Serif => self.settings.serif.clone(),
            FontKind::Terminal => self.settings.terminal.clone(),
            FontKind::List(families) => families.into(),
        }))
    }

    /// Lays out a paragraph. `width` wraps it; `line_height` is a multiple of the font size (0 = the font's own).
    #[allow(clippy::too_many_arguments)]
    pub fn paragraph(
        &mut self,
        text: &str,
        base: SpanStyle,
        spans: &[Span],
        boxes: &[Inline],
        width: Option<f32>,
        align: Align,
        line_height: f32,
    ) -> Layout {
        let base_family = self.family(base.font);
        let families: Vec<Option<FontFamily<'static>>> =
            spans.iter().map(|s| (s.style.font != base.font).then(|| self.family(s.style.font))).collect();
        // One after the other, as they mostly are, they need not all be asked for each picture.
        let in_order = spans.windows(2).all(|w| w[0].range.end <= w[1].range.start);
        let around = |at: usize| match in_order {
            true => spans.get(spans.partition_point(|s| s.range.end <= at)).filter(|s| s.range.contains(&at)),
            false => spans.iter().rev().find(|s| s.range.contains(&at)),
        };
        let pictures: Vec<_> = emoji(text)
            .into_iter()
            .take(MOST_STYLES / 2)
            .filter_map(|r| {
                let around = around(r.start).map_or(base.font, |s| s.style.font);
                let FontFamily::Source(list) = self.family(around) else { return None };
                Some((r, FontFamily::Source(format!("{EMOJI_FONTS}, {list}").into())))
            })
            .collect();
        let mut b = self.ctx.ranged_builder(&mut self.fonts, text, 1.0, false);
        b.push_default(StyleProperty::FontFamily(base_family));
        // Code reads letter by letter: `->` stays two of them.
        let no_ligatures = || StyleProperty::FontFeatures(parley::FontFeatures::Source("\"liga\" 0, \"calt\" 0".into()));
        if base.font == FontKind::Code && euklid_glyph::look() != Look::Page || base.font == FontKind::Terminal {
            b.push_default(no_ligatures());
        }
        b.push_default(StyleProperty::FontSize(base.size));
        b.push_default(StyleProperty::Brush(base.color));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(base.weight as f32)));
        if base.italic {
            b.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        if base.underline {
            b.push_default(StyleProperty::Underline(true));
        }
        if base.strike {
            b.push_default(StyleProperty::Strikethrough(true));
        }
        if base.anywhere {
            b.push_default(StyleProperty::WordBreak(WordBreak::BreakAll));
        }
        if line_height > 0.0 {
            b.push_default(LineHeight::FontSizeRelative(line_height));
        }
        match width {
            Some(w) if w.is_finite() => b.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere)),
            // Endless: to ask how narrow the text may get before a word breaks.
            Some(_) => {}
            None => b.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap)),
        }
        let width = width.filter(|w| w.is_finite());
        for (s, fam) in spans.iter().zip(families).take(MOST_STYLES) {
            let r = s.range.start.min(text.len())..s.range.end.min(text.len());
            if r.is_empty() {
                continue;
            }
            let st = &s.style;
            if let Some(f) = fam {
                b.push(StyleProperty::FontFamily(f), r.clone());
                if st.font == FontKind::Code && euklid_glyph::look() != Look::Page {
                    b.push(no_ligatures(), r.clone());
                }
            }
            if st.size != base.size {
                b.push(StyleProperty::FontSize(st.size), r.clone());
            }
            if st.color != base.color {
                b.push(StyleProperty::Brush(st.color), r.clone());
            }
            if st.weight != base.weight {
                b.push(StyleProperty::FontWeight(FontWeight::new(st.weight as f32)), r.clone());
            }
            if st.italic != base.italic {
                b.push(StyleProperty::FontStyle(if st.italic { FontStyle::Italic } else { FontStyle::Normal }), r.clone());
            }
            if st.underline != base.underline {
                b.push(StyleProperty::Underline(st.underline), r.clone());
            }
            if st.strike != base.strike {
                b.push(StyleProperty::Strikethrough(st.strike), r.clone());
            }
            if st.after != 0.0 {
                b.push(StyleProperty::LetterSpacing(st.after), r.clone());
            }
            if st.raise != 0.0 {
                let v = VerticalAlign::new(AlignmentBaseline::Baseline, BaselineShift::Length(st.raise));
                b.push(StyleProperty::VerticalAlign(v), r);
            }
        }
        for (r, f) in pictures {
            b.push(StyleProperty::FontFamily(f), r);
        }
        for i in boxes {
            b.push_inline_box(InlineBox {
                id: i.id,
                kind: InlineBoxKind::InFlow,
                index: i.index,
                width: i.width,
                height: i.height,
                baseline: Some(i.baseline),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        let mut l = b.build(text);
        l.break_all_lines(width);
        l.align(
            match align {
                Align::Start => Alignment::Start,
                Align::Center => Alignment::Center,
                Align::End => Alignment::End,
            },
            AlignmentOptions::default(),
        );
        l
    }

    /// Lays out one line that never wraps.
    pub fn line(&mut self, text: &str, spans: &[Span], base: SpanStyle) -> Layout {
        self.paragraph(text, base, spans, &[], None, Align::Start, 0.0)
    }

    /// Advance of a digit: the column width of a fixed-pitch font.
    pub fn char_width(&mut self, font: FontKind, size: f32, weight: u16) -> f32 {
        let key = (font, size.to_bits(), weight, euklid_glyph::look());
        if let Some(&w) = self.advances.get(&key) {
            return w;
        }
        let l = self.line("0000000000", &[], SpanStyle::new(font, size, Color::BLACK).weight(weight));
        let w = l.full_width() / 10.0;
        self.advances.insert(key, w);
        w
    }

    /// How far the letters of the font reach above and below the line they stand on, without the gap between two lines.
    pub fn letter_heights(&mut self, font: FontKind, size: f32) -> (f32, f32) {
        let l = self.line("Ag", &[], SpanStyle::new(font, size, Color::BLACK));
        let run = l.lines().flat_map(|l| l.runs()).next();
        run.map(|r| (r.font_metrics().ascent, r.font_metrics().descent)).unwrap_or((size * 0.9, size * 0.2))
    }

    /// Ascent and descent of the font's own line.
    pub fn line_metrics(&mut self, font: FontKind, size: f32) -> (f32, f32) {
        let l = self.line("Ag", &[], SpanStyle::new(font, size, Color::BLACK));
        let line = l.get(0).unwrap();
        let m = line.metrics();
        (m.baseline - m.block_min_coord, m.block_max_coord - m.baseline)
    }

    fn glyph(&mut self, font: &parley::FontData, key: GlyphKey, coords: &[i16], color: Color) -> Option<Rc<Glyph>> {
        if let Some(g) = self.glyphs.get(&key) {
            return g.clone();
        }
        if self.glyph_bytes > 24 << 20 {
            self.glyphs.clear();
            self.glyph_bytes = 0;
        }
        let out = (|| {
            let fref = FontRef::from_index(font.data.as_ref(), font.index as usize)?;
            let size = f32::from_bits(key.size);
            let pictures = [b"COLR", b"CBDT", b"sbix"].iter().any(|t| fref.table(swash::tag_from_bytes(t)).is_some());
            if !pictures {
                let request = euklid_glyph::Request {
                    font: &font.data,
                    index: font.index,
                    glyph: key.glyph,
                    size,
                    shift: key.sub as f32 / 4.0,
                    bold: key.bold,
                    skew: key.skew as f32,
                    coords,
                    look: key.look,
                };
                if let Some(g) = euklid_glyph::render(&request) {
                    return (!g.data.is_empty()).then(|| Rc::new(Glyph { id: glyph_id(), left: g.left, top: g.top, w: g.width, h: g.height, kind: Kind::Lcd, data: g.data }));
                }
            }
            let mut scaler = self.scale.builder(fref).size(size).hint(false).normalized_coords(coords.iter().copied()).build();
            let mut r = Render::new(&[
                Source::ColorOutline(0),
                Source::ColorBitmap(StrikeWith::BestFit),
                Source::Outline,
            ]);
            r.format(Format::Alpha).offset(Vector::new(key.sub as f32 / 4.0, 0.0));
            if key.bold {
                r.embolden(size / 28.0);
            }
            if key.skew != 0 {
                r.transform(Some(Transform::skew(swash::zeno::Angle::from_degrees(key.skew as f32), swash::zeno::Angle::ZERO)));
            }
            r.default_color([color.r, color.g, color.b, 255]);
            let img = r.render(&mut scaler, key.glyph)?;
            if img.placement.width == 0 || img.placement.height == 0 {
                return None;
            }
            let is_color = matches!(img.content, Content::Color);
            let mut data = img.data;
            if is_color {
                for p in data.as_chunks_mut::<4>().0 {
                    let a = p[3] as u32;
                    for c in &mut p[..3] {
                        *c = ((*c as u32 * a + 127) / 255) as u8;
                    }
                }
            }
            Some(Rc::new(Glyph {
                id: glyph_id(),
                left: img.placement.left,
                top: img.placement.top,
                w: img.placement.width,
                h: img.placement.height,
                kind: if is_color { Kind::Picture } else { Kind::Mask },
                data,
            }))
        })();
        self.glyph_bytes += out.as_ref().map_or(0, |g| g.data.len()) + 64;
        self.glyphs.insert(key, out.clone());
        out
    }

    /// Paints `layout` with its top-left corner at (x, y). `tint` replaces every color (selected text).
    pub fn draw(&mut self, c: &mut Canvas, layout: &Layout, x: f32, y: f32, tint: Option<Color>) {
        let clip = c.clip_rect();
        for line in layout.lines() {
            let m = *line.metrics();
            if y + m.block_max_coord + 8.0 < clip.y {
                continue;
            }
            if y + m.block_min_coord - 8.0 > clip.bottom() {
                break;
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                if x + run.offset() > clip.right() || x + run.offset() + run.advance() + 4.0 < clip.x {
                    continue;
                }
                self.draw_run(c, &run, x, y, tint, clip);
            }
        }
    }

    fn draw_run(&mut self, c: &mut Canvas, run: &parley::GlyphRun<'_, Color>, x: f32, y: f32, tint: Option<Color>, clip: Rect) {
        let style = run.style();
        let color = tint.unwrap_or(style.brush);
        let r = run.run();
        let font = r.font();
        let coords: Vec<i16> = r.normalized_coords().iter().map(|c| c.to_bits()).collect();
        let base = run_key(r, &coords);
        let look = euklid_glyph::look();
        let baseline = (y + run.baseline()).round();
        for g in run.positioned_glyphs() {
            let gx = x + g.x;
            if gx > clip.right() || gx + g.advance + r.font_size() < clip.x {
                continue;
            }
            let (px, sub) = place(gx, look);
            let key = GlyphKey { glyph: g.id as u16, sub, look, ..base };
            let Some(gl) = self.glyph(font, key, &coords, color) else { continue };
            let gy = baseline + (g.y - run.baseline());
            let (ix, iy) = (px as i32 + gl.left, gy.round() as i32 - gl.top);
            gl.paint(c, ix, iy, color, look);
        }
        let fm = r.font_metrics();
        let bar = |off: f32, size: f32| {
            Rect::new(x + run.offset(), (baseline - off).round(), run.advance(), size.round().max(1.0))
        };
        if let Some(d) = &style.underline {
            c.fill_rect(bar(d.offset.unwrap_or(fm.underline_offset), d.size.unwrap_or(fm.underline_size)), tint.unwrap_or(d.brush));
        }
        if let Some(d) = &style.strikethrough {
            c.fill_rect(bar(d.offset.unwrap_or(fm.strikethrough_offset), d.size.unwrap_or(fm.strikethrough_size)), tint.unwrap_or(d.brush));
        }
    }
}

fn run_key(r: &parley::layout::Run<'_, Color>, coords: &[i16]) -> GlyphKey {
    let syn = r.synthesis();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for v in coords {
        h = (h ^ *v as u16 as u64).wrapping_mul(0x100_0000_01b3);
    }
    GlyphKey {
        font: r.font().data.id(),
        index: r.font().index,
        glyph: 0,
        size: r.font_size().to_bits(),
        sub: 0,
        bold: syn.embolden() || made_bold(r),
        skew: syn.skew().unwrap_or(0.0) as i8,
        coords: h,
        color: 0,
        look: Look::Page,
    }
}

/// As in a browser, letters asked for with a weight of 600 or more are made bold where the font has less. The font's list
/// says so only from 200 above the font's own weight on.
fn made_bold(r: &parley::layout::Run<'_, Color>) -> bool {
    use swash::{tag_from_bytes, FontRef};
    r.font_attrs().weight.value() >= 600.0
        && FontRef::from_index(r.font().data.data(), r.font().index as usize)
            .is_some_and(|f| f.variations().find_by_tag(tag_from_bytes(b"wght")).is_none() && f.attributes().weight().0 < 600)
}

/// The pixel that a glyph begins in, and how many quarters of it are to its left.
fn place(x: f32, look: Look) -> (f32, u8) {
    if look == Look::Whole && euklid_glyph::on_whole_pixels() {
        return (x.round(), 0);
    }
    let quart = (x * 4.0).round();
    let px = (quart / 4.0).floor();
    (px, (quart - px * 4.0) as u8)
}

fn glyph_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // The look is told in the lowest bits.
    NEXT.fetch_add(4, std::sync::atomic::Ordering::Relaxed)
}

impl Glyph {
    fn paint(&self, c: &mut Canvas, x: i32, y: i32, color: Color, look: Look) {
        let color = if matches!(self.kind, Kind::Picture) { Color::BLACK } else { color };
        if c.read_glyph(self.id ^ look as u64, (self.w, self.h), (x, y), color) {
            return;
        }
        match self.kind {
            Kind::Picture => c.draw_image(&self.data, self.w, self.h, x, y),
            Kind::Mask => c.draw_mask(&self.data, self.w, self.h, x, y, color),
            Kind::Lcd => c.draw_lcd(&self.data, self.w, self.h, x, y, color, look),
        }
    }
}

/// This thread's engine for text that the original shows in a browser: the previews and the terminal.
pub fn with_page_text<R>(f: impl FnOnce(&mut TextEngine) -> R) -> R {
    let _page = euklid_glyph::as_page();
    with_text(f)
}

/// Shorthand for [`TextEngine::draw`] on this thread's engine.
pub fn draw_layout(c: &mut Canvas, layout: &Layout, x: f32, y: f32) {
    with_text(|t| t.draw(c, layout, x, y, None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_font_is_fixed_pitch_and_vietnamese_has_glyphs() {
        with_text(|t| {
            let st = SpanStyle::new(FontKind::Code, 16.0, Color::BLACK);
            let cw = t.char_width(FontKind::Code, 16.0, 400);
            assert!(cw > 5.0);
            let l = t.line("Tiếng Việt có dấu", &[], st);
            assert!((l.full_width() - 17.0 * cw).abs() < 0.5, "{} vs {}", l.full_width(), 17.0 * cw);
            // Decomposed marks stay on their letter.
            let d = t.line("Tie\u{302}\u{301}ng", &[], st);
            assert!((d.full_width() - 5.0 * cw).abs() < 0.5, "{} vs {}", d.full_width(), 5.0 * cw);
        });
    }

    #[test]
    fn signs_have_a_font() {
        with_text(|t| {
            for kind in [FontKind::Ui, FontKind::Code, FontKind::Terminal] {
                for sign in "☐☑✓✔✗✕★☆▶▸◀■□●○◆→⇒➜⟶⌘⏎⇧⚠ℹ∀∑√≤≠∞∫½ⁿ①♠♪☎✉✂⏱⚡❤".chars() {
                    let l = t.line(&format!("a {sign} b"), &[], SpanStyle::new(kind, 16.0, Color::BLACK));
                    let line = l.get(0).unwrap();
                    let missing = line.runs().flat_map(|r| r.visual_clusters().flat_map(|c| c.glyphs().collect::<Vec<_>>())).any(|g| g.id == 0);
                    assert!(!missing, "{sign} in {kind:?}");
                }
            }
        });
    }

    #[test]
    fn paints_text() {
        let mut px = vec![0u8; 100 * 30 * 4];
        let mut c = Canvas::new(&mut px, 100, 30);
        c.clear(Color::WHITE);
        let l = with_text(|t| t.line("Đỏ", &[], SpanStyle::new(FontKind::Ui, 20.0, Color::rgb(200, 0, 0))));
        draw_layout(&mut c, &l, 2.0, 2.0);
        assert!(px.chunks(4).any(|p| p[0] > 180 && p[1] < 60));
    }

    #[test]
    fn wraps_and_places_inline_boxes() {
        with_text(|t| {
            let st = SpanStyle::new(FontKind::Ui, 16.0, Color::BLACK);
            let b = Inline { id: 7, index: 4, width: 30.0, height: 20.0, baseline: 15.0 };
            let l = t.paragraph("one two three four five six", st, &[], &[b], Some(100.0), Align::Start, 1.5);
            assert!(l.len() > 1);
            let found = l.lines().flat_map(|l| l.items().collect::<Vec<_>>()).any(|i| matches!(i, PositionedLayoutItem::InlineBox(b) if b.id == 7));
            assert!(found);
        });
    }
}
