//! Diagrams, formulas and pictures as pixels.
use euklid_paint::Color;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use std::sync::Arc;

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

/// No picture is larger than this on a side.
const MAX_SIDE: f32 = 16_000.0;
const MAX_PIXELS: f32 = 64.0 * 1024.0 * 1024.0;

impl Drawing {
    pub fn new(svg: &str) -> Result<Self, String> {
        // System fonts are found once per thread.
        thread_local!(static FONTS: usvg::FontdbResolver = usvg::FontdbResolver::system());
        let tree = FONTS.with(|fonts| {
            let res = usvg::Resolvers { font: fonts, ..Default::default() };
            usvg::Tree::from_str(svg, &Default::default(), &res).map_err(|e| e.to_string())
        })?;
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

fn measure(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> (f64, f64, f64) {
    use euklid_paint::{with_page_text, FontKind, SpanStyle};
    type Key = (String, bool, u64, bool, bool);
    thread_local!(static SEEN: std::cell::RefCell<std::collections::HashMap<Key, (f64, f64, f64)>> = Default::default());
    let mono = family.to_lowercase().contains("mono") || family.to_lowercase().contains("courier");
    let key = (text.to_owned(), mono, size.to_bits(), bold, italic);
    if let Some(m) = SEEN.with_borrow(|s| s.get(&key).copied()) {
        return m;
    }
    let kind = if mono { FontKind::Code } else { FontKind::Sans };
    let m = with_page_text(|t| {
        let style = SpanStyle { weight: if bold { 700 } else { 400 }, italic, ..SpanStyle::new(kind, size as f32, Color::BLACK) };
        let width = if text.is_empty() { 0.0 } else { t.line(text, &[], style).full_width() };
        // The engine's layouts count on the height of Java's own font.
        (width as f64, 0.928 * size, 0.236 * size)
    });
    SEEN.with_borrow_mut(|s| s.insert(key, m));
    m
}

/// PlantUML's drawing as a reader of SVG understands it: colours by name have no `#`,
/// and the text is set in the fonts it was measured with, not stretched to a length.
fn tidy(svg: &str) -> String {
    use std::sync::LazyLock;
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

static MERMAID: std::sync::LazyLock<merman::Renderer> = std::sync::LazyLock::new(|| {
    let whole = merman::Renderer::builder().with_output_profile(merman::render::SvgOutputProfile::MermaidV12Parity);
    whole.build().unwrap_or_else(|_| merman::Renderer::new())
});

/// The original keeps no paint that is a reference and no filter: shapes of the new look have neither edge nor shadow.
fn plain(svg: &str) -> String {
    use std::sync::LazyLock;
    use regex::Regex;
    static EDGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"stroke:\s*url\([^)]*\)").unwrap());
    static FILTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([;{\s])filter:[^;}]*;").unwrap());
    FILTER.replace_all(&EDGE.replace_all(svg, "stroke:none"), "$1").into_owned()
}

/// Runs the engine for a language. Slow; meant for a thread of its own with a large stack.
pub fn diagram(language: &str, source: &str, colors: &DiagramColors) -> Result<Drawing, String> {
    let svg = std::panic::catch_unwind(|| match language {
        "svg" => Ok(source.to_owned()),
        "mermaid" => MERMAID.render_svg(&with_theme(source, colors)).map(|o| plain(&o.svg().replace("sans-serif", SANS))).map_err(|e| e.to_string()),
        _ => {
            let text = if source.contains("@start") { source.to_owned() } else { format!("@startuml\n{source}\n@enduml\n") };
            plantuml_little::font_metrics::set_measure(measure);
            plantuml_little::convert(&text).map(|s| tidy(&s)).map_err(|e| e.to_string())
        }
    })
    .map_err(|_| "The diagram could not be drawn: the engine stopped.".to_owned())??;
    Drawing::new(&svg)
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
