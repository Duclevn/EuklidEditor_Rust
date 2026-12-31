//! Diagrams, formulas and pictures as pixels.
use euklid_paint::{Color, FontKind};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use usvg::fontdb::Database;

/// Pixels ready to paint, alpha premultiplied.
#[derive(Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub data: Arc<Vec<u8>>,
}

/// A drawing that can be painted at any size.
#[derive(Clone)]
pub struct Drawing {
    tree: Arc<usvg::Tree>,
    /// In CSS pixels.
    pub width: f32,
    pub height: f32,
    /// Whether there is text in HTML in it, which is not drawn and has nothing in its place.
    pub lacks_text: bool,
}

/// The system's fonts. For letters that the chosen font lacks it takes the nearest one of the same weight and
/// slant; the engine's own way is the first in the list, which may be a bold italic one.
struct Fonts {
    /// They are looked up when the first text needs one.
    all: LazyLock<Arc<Database>, Box<dyn FnOnce() -> Arc<Database> + Send + Sync>>,
    /// The families that the drawing itself brings; their faces stand after those of the system.
    brought: Vec<String>,
    own: usvg::FontdbResolver,
    found: std::sync::Mutex<std::collections::HashMap<(usvg::FontKey, char), Option<usvg::FontKey>>>,
}

/// The fonts of the system, listed once.
pub(crate) static INSTALLED: LazyLock<Arc<Database>> = LazyLock::new(|| {
    let mut all = Database::new();
    all.load_system_fonts();
    Arc::new(all)
});

impl Fonts {
    fn system() -> Self {
        Self { all: LazyLock::new(Box::new(|| INSTALLED.clone())), brought: vec![], own: usvg::FontdbResolver::new(|| INSTALLED.clone()), found: Default::default() }
    }
    /// The same with fonts that a file has in itself.
    fn with(faces: Vec<crate::svg_style::Face>) -> Self {
        use usvg::fontdb::{FaceInfo, Language, Source, ID, Stretch, Style, Weight};
        let mut all = Database::clone(&INSTALLED);
        let mut brought = vec![];
        for f in faces {
            // A font is data that somebody wrote; one that breaks its reader is a font that is not there.
            let Ok(data) = std::panic::catch_unwind(|| blitz_dom::decode_font_bytes(&f.data).into_owned()) else { continue };
            if skrifa::FontRef::new(&data).is_err() {
                continue;
            }
            // The file says what it is called and which one it is; the names in a font for the web are often taken out.
            all.push_face_info(FaceInfo {
                id: ID::dummy(),
                source: Source::Binary(Arc::new(data)),
                index: 0,
                families: vec![(f.family.clone(), Language::English_UnitedStates)],
                post_script_name: String::new(),
                style: if f.italic { Style::Italic } else { Style::Normal },
                weight: Weight(f.weight),
                stretch: Stretch::Normal,
                monospaced: false,
            });
            brought.push(f.family);
        }
        let all = Arc::new(all);
        let same = all.clone();
        Self { all: LazyLock::new(Box::new(|| all)), brought, own: usvg::FontdbResolver::new(|| same), found: Default::default() }
    }
    fn own_family(&self, name: &str) -> Option<&str> {
        self.brought.iter().map(String::as_str).find(|n| n.eq_ignore_ascii_case(name.trim()))
    }
    fn has(&self, id: usvg::fontdb::ID, c: char) -> bool {
        use skrifa::MetadataProvider;
        let look = |data: &[u8], index| skrifa::FontRef::from_index(data, index).ok().and_then(|f| f.charmap().map(c));
        self.all.with_face_data(id, look).flatten().is_some()
    }
    fn nearest(&self, c: char, used: &[usvg::FontKey]) -> Option<usvg::FontKey> {
        // Those that go with an interface font, then whatever there is.
        const LIKED: [&str; 9] =
            ["Segoe UI", "Noto Sans", "Microsoft YaHei UI", "Yu Gothic UI", "Malgun Gothic", "Arial", "DejaVu Sans", "Segoe UI Symbol", "Segoe UI Emoji"];
        let base = self.all.faces().nth(used.first()?.0 as usize)?;
        let mut near: Vec<_> = self.all.faces().enumerate().filter(|(i, _)| !used.contains(&usvg::FontKey(*i as u64))).collect();
        near.sort_by_cached_key(|(_, f)| {
            let liked = LIKED.iter().position(|n| f.families.iter().any(|g| g.0 == *n)).unwrap_or(LIKED.len());
            (f.style != base.style, f.weight.0.abs_diff(base.weight.0), f.stretch != base.stretch, f.monospaced != base.monospaced, liked)
        });
        near.into_iter().find(|(_, f)| self.has(f.id, c)).map(|(i, _)| usvg::FontKey(i as u64))
    }
}

/// The installed family for a name as a browser finds it: in any case, and with the stand-ins it has for the old names.
fn family(name: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    static NAMES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
        let names = INSTALLED.faces().flat_map(|f| f.families.iter().map(|n| n.0.clone()));
        names.map(|n| (n.to_lowercase(), n)).collect()
    });
    let name = name.trim().to_lowercase();
    let stands_in: &[&str] = match name.as_str() {
        "helvetica" | "arial" => &["arial", "liberation sans", "nimbus sans"],
        "times" | "times new roman" => &["times new roman", "liberation serif", "nimbus roman"],
        "courier" | "courier new" => &["courier new", "liberation mono", "nimbus mono ps"],
        "consolas" => &["consolas", "liberation mono"],
        "system-ui" | "-apple-system" | "blinkmacsystemfont" => &["segoe ui", "noto sans", "dejavu sans"],
        _ => &[],
    };
    NAMES.get(&name).or_else(|| stands_in.iter().find_map(|n| NAMES.get(*n))).map(|n| n.as_str())
}

impl usvg::FontResolver for Fonts {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        use usvg::{fontdb, FontFamily as F};
        let known = |n: &str, or: fontdb::Family<'static>| family(n).map_or(or, fontdb::Family::Name);
        let mut names: Vec<_> = font
            .families()
            .iter()
            .filter_map(|f| {
                Some(match f {
                    F::Serif => known("times new roman", fontdb::Family::Serif),
                    F::SansSerif => known("arial", fontdb::Family::SansSerif),
                    F::Monospace => known("consolas", fontdb::Family::Monospace),
                    F::Cursive => fontdb::Family::Cursive,
                    F::Fantasy => fontdb::Family::Fantasy,
                    F::Named(n) => match n.trim().to_ascii_lowercase().as_str() {
                        "serif" => known("times new roman", fontdb::Family::Serif),
                        "sans-serif" => known("arial", fontdb::Family::SansSerif),
                        "monospace" => known("consolas", fontdb::Family::Monospace),
                        _ => fontdb::Family::Name(self.own_family(n).or_else(|| family(n))?),
                    },
                })
            })
            .collect();
        names.push(known("times new roman", fontdb::Family::Serif));
        let q = fontdb::Query { families: &names, weight: fontdb::Weight(font.weight()), stretch: font.stretch().into(), style: font.style().into() };
        let id = self.all.query(&q)?;
        self.all.faces().position(|f| f.id == id).map(|i| usvg::FontKey(i as u64))
    }
    fn select_fallback(&self, c: char, font: &usvg::Font, used: &[usvg::FontKey]) -> Option<usvg::FontKey> {
        // A large font comes in pieces, each with some of its letters.
        if !self.brought.is_empty() {
            let named = |f: &str| font.families().iter().any(|n| matches!(n, usvg::FontFamily::Named(n) if n.trim().eq_ignore_ascii_case(f)));
            let pieces = self.all.faces().enumerate().skip(INSTALLED.len()).filter(|(_, f)| f.families.iter().any(|f| named(&f.0)));
            let piece = pieces.map(|(i, f)| (usvg::FontKey(i as u64), f.id)).find(|(k, id)| !used.contains(k) && self.has(*id, c));
            if let Some((key, _)) = piece {
                return Some(key);
            }
        }
        let key = (*used.first()?, c);
        let known = self.found.lock().ok()?.get(&key).copied();
        let found = known.unwrap_or_else(|| self.nearest(c, &used[..1]));
        self.found.lock().ok()?.insert(key, found);
        // One that was tried for another letter and lacks this one is no answer.
        found.filter(|k| !used.contains(k))
    }
    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        self.own.load(key)
    }
}

/// No picture is larger than this on a side.
const MAX_SIDE: f32 = 16_000.0;
const MAX_PIXELS: f32 = 64.0 * 1024.0 * 1024.0;

/// The time to lay out one text grows with the square of its length.
const MAX_TEXT: usize = 20_000;

/// The characters of the longest text element.
fn longest_text(svg: &str) -> Option<usize> {
    let parts = svg.split("<text").skip(1).map(|t| t.split_once("</text>").map_or(t, |t| t.0));
    parts.filter(|t| t.len() > MAX_TEXT).map(|t| t.split('<').map(|p| p.split_once('>').map_or(0, |p| p.1.chars().count())).sum()).max()
}

impl Drawing {
    pub fn new(svg: &str) -> Result<Self, String> {
        static FONTS: LazyLock<Fonts> = LazyLock::new(Fonts::system);
        Self::with_fonts(svg, &FONTS)
    }
    fn with_fonts(svg: &str, fonts: &Fonts) -> Result<Self, String> {
        if let Some(n) = longest_text(svg).filter(|n| *n > MAX_TEXT) {
            return Err(format!("A line of {n} characters is too long to draw."));
        }
        // Pictures inside the text only: a name of a file or a share is not followed.
        let image_href = usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() };
        let res = usvg::Resolvers { font: fonts, image_href };
        let options = usvg::Options { font_size: 16.0, ..Default::default() };
        let tree = usvg::Tree::from_str(svg, &options, &res).map_err(|e| e.to_string())?;
        let s = tree.size();
        Ok(Self { width: s.width(), height: s.height(), tree: Arc::new(tree), lacks_text: false })
    }
    /// A drawing that somebody wrote, with whatever a browser understands in it.
    pub fn of_file(svg: &str) -> Result<Self, String> {
        let faces = if svg.contains("@font-face") { crate::svg_style::faces(svg) } else { vec![] };
        let own = (!faces.is_empty()).then(|| Fonts::with(faces));
        let new = |svg: &str| own.as_ref().map_or_else(|| Self::new(svg), |f| Self::with_fonts(svg, f));
        match crate::svg_style::settled(svg) {
            Some(plain) => new(&plain).map(|d| Self { lacks_text: plain.contains("<foreignObject") && crate::svg_style::lacks_text(&plain), ..d }),
            None => new(svg),
        }
    }
    pub fn tree(&self) -> &usvg::Tree {
        &self.tree
    }
    /// The same for copies of one drawing.
    pub fn id(&self) -> usize {
        Arc::as_ptr(&self.tree) as usize
    }
    pub fn paint(&self, scale: f32) -> Option<Picture> {
        let scale = scale.min(MAX_SIDE / self.width.max(self.height)).min((MAX_PIXELS / (self.width * self.height).max(1.0)).sqrt());
        let (w, h) = ((self.width * scale).ceil().max(1.0) as u32, (self.height * scale).ceil().max(1.0) as u32);
        let mut p = Pixmap::new(w, h)?;
        resvg::render(&self.tree, Transform::from_scale(scale, scale), &mut p.as_mut());
        Some(Picture { width: w, height: h, data: Arc::new(p.take()) })
    }
    /// The part at `x`, `y`, `width`, `height` of it drawn at `scale`.
    pub fn paint_part(&self, scale: f32, [x, y, w, h]: [i64; 4]) -> Option<Picture> {
        let (w, h) = (u32::try_from(w).ok()?, u32::try_from(h).ok()?);
        let mut p = Pixmap::new(w, h)?;
        resvg::render(&self.tree, Transform::from_row(scale, 0.0, 0.0, scale, -x as f32, -y as f32), &mut p.as_mut());
        Some(Picture { width: w, height: h, data: Arc::new(p.take()) })
    }
}

/// The colours a diagram takes from the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagramColors {
    pub background: Color,
    pub text: Color,
    pub fill: Color,
    pub stroke: Color,
    pub accent: Color,
    pub line: Color,
}

/// PlantUML asks for `sans-serif` and `monospace`, and a browser on Windows gives it these.
const PLAIN_SANS: &str = "Arial, 'Liberation Sans', 'Noto Sans', 'DejaVu Sans', sans-serif";
const MONO: &str = "Consolas, 'DejaVu Sans Mono', monospace";

fn measure(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
    let mono = family.to_lowercase().contains("mono") || family.to_lowercase().contains("courier");
    width(text, if mono { FontKind::Code } else { FontKind::Sans }, size, if bold { 700 } else { 400 }, italic)
}
/// The engines ask for the same words again and again.
fn width(text: &str, kind: FontKind, size: f64, weight: u16, italic: bool) -> f64 {
    use euklid_paint::{with_page_text, SpanStyle};
    type Key = (String, FontKind, u64, u16, bool);
    thread_local!(static SEEN: std::cell::RefCell<std::collections::HashMap<Key, f64>> = Default::default());
    if text.is_empty() {
        return 0.0;
    }
    let key = (text.to_owned(), kind, size.to_bits(), weight, italic);
    if let Some(w) = SEEN.with_borrow(|s| s.get(&key).copied()) {
        return w;
    }
    let style = SpanStyle { weight, italic, ..SpanStyle::new(kind, size as f32, Color::BLACK) };
    let w = with_page_text(|t| t.line(text, &[], style).full_width()) as f64;
    SEEN.with_borrow_mut(|s| s.insert(key, w));
    w
}

/// PlantUML's drawing as a reader of SVG understands it: colours by name have no `#`,
/// and the text is set in the fonts it was measured with, not stretched to a length.
fn tidy(svg: &str) -> String {
    use regex::{Captures, Regex};
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r##"([":])#([A-Za-z]+)([";])"##).unwrap());
    static LENGTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#" (?:lengthAdjust|textLength)="[^"]*""#).unwrap());
    let s = NAME.replace_all(svg, |c: &Captures| {
        let n = &c[2];
        if matches!(n.len(), 3 | 6 | 8) && n.bytes().all(|b| b.is_ascii_hexdigit()) { c[0].to_owned() } else { format!("{}{}{}", &c[1], n.to_lowercase(), &c[3]) }
    });
    LENGTH.replace_all(&s, "").replace("font-family=\"sans-serif\"", &format!("font-family=\"{PLAIN_SANS}\"")).replace("font-family=\"monospace\"", &format!("font-family=\"{MONO}\""))
}

/// Without the indentation that all lines share: `---` counts only at the start of a line.
fn level(source: &str) -> String {
    let source = source.trim_start_matches('\u{feff}').trim_start_matches(['\r', '\n']);
    let own = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    if own(source) == 0 {
        return source.to_owned();
    }
    let shared = source.lines().filter(|l| !l.trim().is_empty()).map(own).min().unwrap_or(0);
    source.lines().map(|l| l.get(shared..).unwrap_or("")).collect::<Vec<_>>().join("\n")
}

const GRAPHS: [&str; 6] = ["graph", "flowchart", "stateDiagram", "classDiagram", "erDiagram", "requirementDiagram"];

/// A diagram may ask for a layout engine that is a part of its own (`elk`). The original's Mermaid came without them and took
/// its usual one, and so does this.
fn known_layout(source: &str) -> String {
    use regex::{Captures, Regex};
    static LAYOUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m)(^|[\s,{"'])(layout|defaultRenderer)(["']?\s*:\s*["']?)([\w.-]+)"#).unwrap());
    static ELK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(\s*)flowchart-elk\b").unwrap());
    let graph = source.lines().map(str::trim_start).any(|l| GRAPHS.iter().any(|k| l.starts_with(k)));
    let source = ELK.replace(source, "${1}flowchart");
    LAYOUT
        .replace_all(&source, |c: &Captures| match &c[4] {
            "dagre" | "swimlane" | "dagre-wrapper" | "dagre-d3" => c[0].to_owned(),
            _ if graph => format!("{}{}{}dagre", &c[1], &c[2], &c[3]),
            other => format!("{}other-{}{}{other}", &c[1], &c[2], &c[3]),
        })
        .into_owned()
}

/// Boxes and what stands behind a label are as large as the letters that will be drawn.
struct Letters;

impl merman_render::environment::LineTextMeasurer for Letters {
    fn measure_line(&self, text: &str, style: &merman_render::text::TextStyle) -> Option<merman_render::environment::LineTextMetrics> {
        let weight = match style.font_weight.as_deref().map(str::trim) {
            Some("bold" | "bolder") => 700,
            Some(w) => w.parse().unwrap_or(400),
            None => 400,
        };
        // Sequence diagrams and some others measure with a family that ends in `;`. A browser refuses such a style, so the
        // room is that of the letters of the page, whatever is drawn in it.
        let family = style.font_family.as_deref().unwrap_or(TREBUCHET);
        let family = if family.trim_end().ends_with(';') { PAGE } else { family };
        let font = FontKind::list(&drawn_with(family));
        let (ascent, descent) = heights(font, style.font_size);
        let mut m = merman_render::environment::LineTextMetrics::from_width(width(text, font, style.font_size, weight, style.font_style.as_deref() == Some("italic")));
        (m.ascent, m.descent) = (Some(ascent), Some(descent));
        Some(m)
    }
}

impl merman_render::text::TextMeasurer for Letters {
    fn measure(&self, text: &str, style: &merman_render::text::TextStyle) -> merman_render::text::TextMetrics {
        use merman_render::environment::LineTextMeasurer;
        let lines = || text.lines().filter_map(|l| self.measure_line(l, style));
        merman_render::text::TextMetrics {
            width: lines().map(|m| m.width).fold(0.0, f64::max),
            height: lines().map(|m| m.ascent.unwrap_or(0.0) + m.descent.unwrap_or(0.0)).sum(),
            line_count: lines().count().max(1),
        }
    }
}

/// Mermaid's own list.
const TREBUCHET: &str = "\"trebuchet ms\", verdana, arial, sans-serif";

/// The letters of the bare page that Mermaid stood in: those of a browser that is told nothing.
const PAGE: &str = "'Times New Roman', 'Liberation Serif', 'Noto Serif', 'DejaVu Serif', serif";

/// A list of families as a browser reads it: what it takes for `sans-serif` is written out.
fn drawn_with(families: &str) -> String {
    families.replace("sans-serif", PLAIN_SANS).replace("monospace", MONO)
}

/// Above and below the line letters stand on. A browser counts both in whole pixels.
fn heights(font: FontKind, size: f64) -> (f64, f64) {
    let (up, down) = euklid_paint::with_page_text(|t| t.letter_heights(font, size as f32));
    (up.round() as f64, down.round() as f64)
}

/// The engine for these colours. They are the host's own settings, as in the original: what a diagram asks for itself
/// (a look, a theme, a direction) comes over them.
fn mermaid(c: &DiagramColors, graph: bool) -> Result<merman::Renderer, String> {
    static BUILT: Mutex<Vec<(DiagramColors, bool, merman::Renderer)>> = Mutex::new(Vec::new());
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((.., r)) = built.iter().find(|b| b.0 == *c && b.1 == graph) {
        return Ok(r.clone());
    }
    let (fill, text) = (c.fill.to_hex(), c.text.to_hex());
    let variables = serde_json::json!({
        "primaryColor": fill, "primaryBorderColor": c.accent.to_hex(), "lineColor": c.line.to_hex(),
        "primaryTextColor": text, "textColor": text, "mainBkg": fill, "secondBkg": fill, "tertiaryColor": fill,
        "clusterBkg": fill, "clusterBorder": c.stroke.to_hex(), "edgeLabelBackground": fill,
    });
    let mut config = serde_json::json!({ "theme": "base", "htmlLabels": false, "themeVariables": variables });
    // Graphs are laid out as Mermaid does it; other kinds have ways of their own and refuse a named one.
    if graph {
        config["layout"] = "dagre".into();
    }
    let whole = merman::Renderer::builder()
        .with_output_profile(merman::render::SvgOutputProfile::MermaidV12Parity)
        .with_site_config(merman::MermaidConfig::from_value(config))
        .with_line_text_measurer(Letters);
    let whole = whole.build().map_err(|e| e.to_string())?;
    if built.len() > 7 {
        built.remove(0);
    }
    built.push((c.clone(), graph, whole.clone()));
    Ok(whole)
}

fn mermaid_svg(source: &str, colors: &DiagramColors) -> Result<String, String> {
    let source = known_layout(&level(source));
    let graph = source.lines().map(str::trim).any(|l| GRAPHS.iter().any(|k| l.starts_with(k)));
    let drawn = mermaid(colors, graph)?.render_svg(&source).map_err(|e| e.to_string())?;
    Ok(plain(&drawn_with(&without_pages(&under_actors(&signs(drawn.svg()))))))
}

/// Mermaid leaves 30 pixels more under the last row of actors in its new look, for their shadows. The engine does not.
fn under_actors(svg: &str) -> std::borrow::Cow<'_, str> {
    use regex::{Captures, Regex};
    static BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(<svg\b[^>]*? viewBox="(?:\S+ ){3})([\d.]+)("[^>]* aria-roledescription="sequence")"#).unwrap());
    if !svg.contains(r#"data-look="neo""#) {
        return svg.into();
    }
    BOX.replace(svg, |c: &Captures| format!("{}{}{}", &c[1], c[2].parse::<f64>().unwrap_or(0.0) + 30.0, &c[3]))
}

/// Mermaid takes `#38;` and `#amp;` out of a source under names of its own and puts the signs back at the end. The engine
/// forgets some.
fn signs(svg: &str) -> std::borrow::Cow<'_, str> {
    use regex::{Captures, Regex};
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new("ﬂ°(°?)([A-Za-z0-9]{1,32})¶ß").unwrap());
    NAME.replace_all(svg, |c: &Captures| {
        let sign = match c[1].is_empty() {
            false => c[2].parse().ok().and_then(char::from_u32).map(String::from),
            true => entities::ENTITIES.iter().find(|e| e.entity.trim_matches(['&', ';']) == &c[2]).map(|e| e.characters.to_owned()),
        };
        let sign = sign.unwrap_or_else(|| format!("&{};", &c[2]));
        sign.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    })
}

/// Words that stand in the drawing as a piece of a web page, as letters of the drawing itself: no reader of SVG that is not
/// a browser shows the others.
fn without_pages(svg: &str) -> std::borrow::Cow<'_, str> {
    use regex::{Captures, Regex};
    static EITHER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<switch[^>]*>\s*(<foreignObject.*?</foreignObject>)(.*?)</switch>").unwrap());
    static FORMULA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<svg\b[^>]*?viewBox="[^"]*"[^>]*>.*</svg>"#).unwrap());
    if !svg.contains("<foreignObject") {
        return svg.into();
    }
    // Both ways of saying it are there; the one for readers like this comes second. A formula has only its source there.
    let svg = EITHER.replace_all(svg, |c: &Captures| {
        let number = |name: &str| c[1].split_once(&format!(" {name}=\"")).and_then(|r| r.1.split_once('"')).and_then(|v| v.0.trim_end_matches("px").parse::<f64>().ok());
        let place = (number("x").unwrap_or(0.0), number("y").unwrap_or(0.0), number("width"), number("height"));
        match (FORMULA.find(&c[1]), place) {
            (Some(f), (x, y, Some(w), Some(h))) => {
                let inner = f.as_str().replacen("<svg", "<svg preserveAspectRatio=\"xMidYMid\"", 1);
                let inner = Regex::new(r#"^(<svg\b[^>]*?) width="[^"]*" height="[^"]*""#).map(|r| r.replace(&inner, "$1").into_owned()).unwrap_or(inner);
                inner.replacen("<svg", &format!("<svg x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\""), 1)
            }
            _ => c[2].to_owned(),
        }
    });
    if !svg.contains("<foreignObject") {
        return svg.into_owned().into();
    }
    merman_render::svg::foreign_object_label_fallback_svg_text(&svg, &Letters).into()
}

/// The original keeps no paint that is a reference and no filter: shapes of the new look have neither edge nor shadow.
fn plain(svg: &str) -> String {
    use regex::Regex;
    static EDGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"stroke:\s*url\([^)]*\)").unwrap());
    // Its edges were kept where a shape says its own colour as an attribute, as the lines of the sketching library do.
    static OWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<path d="[^"]*" stroke="(#[0-9A-Fa-f]{3,8}|(?:rgb|hsl)a?\([^)"]*\))"[^>]*?/?>"#).unwrap());
    static FILTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([;{\s])filter:[^;}"<>]*;?"#).unwrap());
    let svg = EDGE.replace_all(svg, "stroke:none");
    let svg = OWN.replace_all(&svg, |c: &regex::Captures| {
        let tag = c[0].replace(" style=\"\"", "");
        if tag.contains(" style=") { tag } else { tag.replacen("<path ", &format!("<path style=\"stroke:{}\" ", &c[1]), 1) }
    });
    FILTER.replace_all(&svg, "$1").into_owned()
}

/// Runs the engine for a language. Slow; meant for a thread of its own with a large stack.
pub fn diagram(language: &str, source: &str, colors: &DiagramColors) -> Result<Drawing, String> {
    Drawing::new(&diagram_svg(language, source, colors)?)
}

/// How long a document waits for one diagram.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(20);
/// Threads whose diagram had no end yet. They cannot be stopped, so there are never many.
static STUCK: AtomicUsize = AtomicUsize::new(0);

/// The same on a thread of its own with the stack it needs, and with an end: a source that keeps the engine busy for ever
/// costs its own picture and not the ones after it.
pub fn diagram_in_time(language: &str, source: &str, colors: &DiagramColors) -> Result<Drawing, String> {
    if STUCK.load(Ordering::Relaxed) >= 4 {
        return Err("Other diagrams are still being drawn and take too long.".into());
    }
    let (say, hear) = std::sync::mpsc::sync_channel(1);
    // Whoever comes second, the end of the work or the end of the patience, knows of the other.
    let over = Arc::new(AtomicBool::new(false));
    let (l, s, c, ends) = (language.to_owned(), source.to_owned(), colors.clone(), over.clone());
    let run = move || {
        let _ = say.send(diagram(&l, &s, &c));
        if ends.swap(true, Ordering::SeqCst) {
            STUCK.fetch_sub(1, Ordering::Relaxed);
        }
    };
    std::thread::Builder::new().name("diagram".into()).stack_size(64 << 20).spawn(run).map_err(|e| e.to_string())?;
    hear.recv_timeout(PATIENCE).unwrap_or_else(|_| {
        STUCK.fetch_add(1, Ordering::Relaxed);
        if over.swap(true, Ordering::SeqCst) {
            STUCK.fetch_sub(1, Ordering::Relaxed);
        }
        Err("The diagram took more than 20 seconds to draw, so it was given up.".into())
    })
}

/// The same as text, as the engine wrote it.
pub fn diagram_svg(language: &str, source: &str, colors: &DiagramColors) -> Result<String, String> {
    std::panic::catch_unwind(|| match language {
        "svg" => Ok(source.to_owned()),
        "mermaid" => mermaid_svg(source, colors),
        _ => {
            let text = if source.contains("@start") { source.to_owned() } else { format!("@startuml\n{source}\n@enduml\n") };
            plantuml_core::klimt::font::set_measure(measure);
            plantuml_core::render(&text).map(|s| tidy(&s)).map_err(|e| e.to_string())
        }
    })
    .map_err(|_| "The diagram could not be drawn: the engine stopped.".to_owned())?
}

/// A formula, painted.
#[derive(Clone)]
pub struct Formula {
    pub picture: Picture,
    /// From the top of the picture to the line the text stands on.
    pub baseline: f32,
}

/// A browser's serif, which 1.1.1 falls back to for letters that the fonts of TeX lack: Vietnamese, Cyrillic, Chinese.
const SERIF: &str = "'Times New Roman', 'Liberation Serif', 'Noto Serif', 'DejaVu Serif', serif";

/// One letter in that font, 100 units to the em, its foot at (100, 200).
fn letter(c: char, bold: bool, italic: bool, color: Color) -> Option<Drawing> {
    let c = match c {
        '<' => "&lt;".to_owned(),
        '&' => "&amp;".to_owned(),
        c => c.to_string(),
    };
    let weight = if bold { "bold" } else { "normal" };
    let slant = if italic { "italic" } else { "normal" };
    Drawing::new(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><text x="100" y="200" font-family="{SERIF}" font-size="100" font-weight="{weight}" font-style="{slant}" fill="{}">{c}</text></svg>"#,
        color.to_hex()
    ))
    .ok()
}

/// Width, height and depth of such a letter, in em.
fn letter_size(c: char, bold: bool, italic: bool) -> (f64, f64, f64) {
    type Known = std::collections::HashMap<(char, bool, bool), (f64, f64, f64)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
    if let Some(s) = KNOWN.lock().ok().and_then(|k| k.get(&(c, bold, italic)).copied()) {
        return s;
    }
    let mut size = (0.5, 0.7, 0.0);
    if let Some(d) = letter(c, bold, italic, Color::BLACK) {
        fn text(g: &usvg::Group) -> Option<&usvg::Text> {
            g.children().iter().find_map(|n| match n {
                usvg::Node::Text(t) => Some(&**t),
                usvg::Node::Group(g) => text(g),
                _ => None,
            })
        }
        if let Some(t) = text(d.tree().root()) {
            // The box of the text is as wide as the letter moves on; that of its outline as high as its ink.
            let (top, bottom) = t.flattened().abs_bounding_box().map_or((130.0, 200.0), |b| (b.top(), b.bottom()));
            size = (f64::from(t.bounding_box().width()) / 100.0, f64::from(200.0 - top) / 100.0, f64::from((bottom - 200.0).max(0.0)) / 100.0);
        }
    }
    if let Ok(mut k) = KNOWN.lock() {
        k.insert((c, bold, italic), size);
    }
    size
}

/// The signs and lines of a formula, in em.
pub fn formula_items(source: &str, display: bool, color: Color) -> Result<ratex_types::DisplayList, String> {
    use ratex_types::{Color as C, MathStyle};
    // Thin spaces that were typed as signs; the fonts of formulas have none.
    let source = if source.contains(['\u{2009}', '\u{202f}']) { source.replace(['\u{2009}', '\u{202f}'], "\\,{}").into() } else { std::borrow::Cow::from(source) };
    let ast = ratex_parser::parse(&source).map_err(|e| e.to_string())?;
    let c = |v: u8| v as f32 / 255.0;
    let options = ratex_layout::LayoutOptions {
        style: if display { MathStyle::Display } else { MathStyle::Text },
        color: C { r: c(color.r), g: c(color.g), b: c(color.b), a: 1.0 },
        ..Default::default()
    };
    Ok(ratex_layout::to_display_list(&ratex_layout::layout_measured(&ast, &options, letter_size)))
}

/// Longer ones were no formulas to 1.1.1 either.
const MAX_FORMULA: usize = 8192;

pub fn formula(source: &str, display: bool, size: f32, color: Color) -> Result<Formula, String> {
    use ratex_types::{Color as C, DisplayItem};
    if source.len() > MAX_FORMULA && source.chars().count() > MAX_FORMULA {
        return Err(format!("A formula of {} characters is too long to draw.", source.chars().count()));
    }
    let mut list = formula_items(source, display, color)?;
    // KaTeX sets formulas 1.21 times as large as the text.
    let size = size * 1.21;
    let pad = 1.0;
    let mut others = vec![];
    list.items.retain(|i| match i {
        DisplayItem::GlyphPath { x, y, scale, font, char_code, color } => {
            let (bold, italic) = match font.as_str() {
                "CJK-Regular" => (false, false),
                "CJK-Fallback" => (true, false),
                "Emoji-Fallback" => (false, true),
                _ => return true,
            };
            others.push((*x, *y, *scale, char::from_u32(*char_code).unwrap_or('?'), bold, italic, *color));
            false
        }
        _ => true,
    });
    let png = ratex_render::render_to_png(
        &list,
        &ratex_render::RenderOptions { font_size: size, padding: pad, background_color: C { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }, ..Default::default() },
    )?;
    let mut p = Pixmap::decode_png(&png).map_err(|e| e.to_string())?;
    let mut drawn = std::collections::HashMap::new();
    for (x, y, scale, c, bold, italic, color) in others {
        let part = |v: f32| (v * 255.0).round() as u8;
        let color = Color::rgb(part(color.r), part(color.g), part(color.b));
        if let Some(d) = drawn.entry((c, bold, italic, color.to_hex())).or_insert_with(|| letter(c, bold, italic, color)) {
            let k = size * scale as f32 / 100.0;
            let at = Transform::from_row(k, 0.0, 0.0, k, x as f32 * size + pad - 100.0 * k, y as f32 * size + pad - 200.0 * k);
            resvg::render(&d.tree, at, &mut p.as_mut());
        }
    }
    Ok(Formula {
        baseline: list.height as f32 * size + pad,
        picture: Picture { width: p.width(), height: p.height(), data: Arc::new(p.take()) },
    })
}
