//! Diagrams, formulas and pictures as pixels.
use euklid_paint::{Color, FontKind};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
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
}

/// The system's fonts. For letters that the chosen font lacks it takes the nearest one of the same weight and
/// slant; the engine's own way is the first in the list, which may be a bold italic one.
struct Fonts {
    /// They are looked up when the first text needs one.
    all: Arc<LazyLock<Arc<Database>>>,
    own: usvg::FontdbResolver,
    found: std::sync::Mutex<std::collections::HashMap<(usvg::FontKey, char), Option<usvg::FontKey>>>,
}

impl Fonts {
    fn system() -> Self {
        let all = Arc::new(LazyLock::new((|| {
            let mut all = Database::new();
            all.load_system_fonts();
            Arc::new(all)
        }) as fn() -> _));
        let same = all.clone();
        Self { all, own: usvg::FontdbResolver::new(move || Arc::clone(&**same)), found: Default::default() }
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

impl usvg::FontResolver for Fonts {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        self.own.select_font(font)
    }
    fn select_fallback(&self, c: char, _: &usvg::Font, used: &[usvg::FontKey]) -> Option<usvg::FontKey> {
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

impl Drawing {
    pub fn new(svg: &str) -> Result<Self, String> {
        static FONTS: LazyLock<Fonts> = LazyLock::new(Fonts::system);
        // Pictures inside the text only: a name of a file or a share is not followed.
        let image_href = usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() };
        let res = usvg::Resolvers { font: &*FONTS, image_href };
        let tree = usvg::Tree::from_str(svg, &Default::default(), &res).map_err(|e| e.to_string())?;
        let s = tree.size();
        Ok(Self { width: s.width(), height: s.height(), tree: Arc::new(tree) })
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

const SANS: &str = "'Segoe UI', 'Noto Sans', 'DejaVu Sans', sans-serif";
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

/// The theme's colours as the first directive, where the diagram's own come after it.
fn with_theme(source: &str, c: &DiagramColors) -> String {
    let (fill, text) = (c.fill.to_hex(), c.text.to_hex());
    let variables = serde_json::json!({
        "primaryColor": fill, "primaryBorderColor": c.accent.to_hex(), "lineColor": c.line.to_hex(),
        "primaryTextColor": text, "textColor": text, "mainBkg": fill, "secondBkg": fill, "tertiaryColor": fill,
        "clusterBkg": fill, "clusterBorder": c.stroke.to_hex(), "edgeLabelBackground": fill,
    });
    let mut init = serde_json::json!({ "theme": "base", "look": "neo", "htmlLabels": false, "themeVariables": variables });
    // Graphs are laid out as Mermaid does it; other kinds have ways of their own and refuse a named one.
    let kind = source.lines().map(str::trim).find(|l| ["graph", "flowchart", "stateDiagram", "classDiagram", "erDiagram", "requirementDiagram"].iter().any(|k| l.starts_with(k)));
    if kind.is_some() && !source.contains("layout") {
        init["layout"] = "dagre".into();
    }
    let directive = format!("%%{{init: {init}}}%%\n");
    // Front matter stays first.
    let text = source.trim_start();
    let at = text.strip_prefix("---").and_then(|r| r.find("\n---")).and_then(|n| text[n + 7..].find('\n').map(|m| n + 7 + m + 1)).unwrap_or(0);
    format!("{}{directive}{}", &text[..at], &text[at..])
}

static MERMAID: LazyLock<merman::Renderer> = LazyLock::new(|| {
    let whole = merman::Renderer::builder().with_output_profile(merman::render::SvgOutputProfile::MermaidV12Parity);
    // Boxes and what stands behind a label are as wide as the letters that will be drawn.
    let whole = whole.with_line_width_measurer(|text, style| {
        let weight = match style.font_weight.as_deref().map(str::trim) {
            Some("bold" | "bolder") => 700,
            Some(w) => w.parse().unwrap_or(400),
            None => 400,
        };
        let mono = style.font_family.as_deref().is_some_and(|f| f.contains("mono"));
        Some(width(text, if mono { FontKind::Code } else { FontKind::Ui }, style.font_size, weight, style.font_style.as_deref() == Some("italic")))
    });
    whole.build().unwrap_or_else(|_| merman::Renderer::new())
});

/// The original keeps no paint that is a reference and no filter: shapes of the new look have neither edge nor shadow.
fn plain(svg: &str) -> String {
    use regex::Regex;
    static EDGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"stroke:\s*url\([^)]*\)").unwrap());
    static FILTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([;{\s])filter:[^;}]*;").unwrap());
    FILTER.replace_all(&EDGE.replace_all(svg, "stroke:none"), "$1").into_owned()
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
        "mermaid" => MERMAID.render_svg(&with_theme(source, colors)).map(|o| plain(&o.svg().replace("sans-serif", SANS))).map_err(|e| e.to_string()),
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

pub fn formula(source: &str, display: bool, size: f32, color: Color) -> Result<Formula, String> {
    use ratex_types::{Color as C, MathStyle};
    let ast = ratex_parser::parse(source).map_err(|e| e.to_string())?;
    let c = |v: u8| v as f32 / 255.0;
    let options = ratex_layout::LayoutOptions {
        style: if display { MathStyle::Display } else { MathStyle::Text },
        color: C { r: c(color.r), g: c(color.g), b: c(color.b), a: 1.0 },
        ..Default::default()
    };
    let list = ratex_layout::to_display_list(&ratex_layout::layout(&ast, &options));
    // KaTeX sets formulas 1.21 times as large as the text.
    let size = size * 1.21;
    let pad = 1.0;
    let png = ratex_render::render_to_png(
        &list,
        &ratex_render::RenderOptions { font_size: size, padding: pad, background_color: C { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }, ..Default::default() },
    )?;
    let p = Pixmap::decode_png(&png).map_err(|e| e.to_string())?;
    Ok(Formula {
        baseline: list.height as f32 * size + pad,
        picture: Picture { width: p.width(), height: p.height(), data: Arc::new(p.take()) },
    })
}
