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

/// Runs the engine for a language. Slow; meant for a thread of its own with a large stack.
pub fn diagram(language: &str, source: &str, _colors: &DiagramColors) -> Result<Drawing, String> {
    let svg = std::panic::catch_unwind(|| match language {
        "mermaid" => merman::Renderer::new().render_svg(source).map(|o| o.svg().to_string()).map_err(|e| e.to_string()),
        _ => {
            let text = if source.contains("@start") { source.to_owned() } else { format!("@startuml\n{source}\n@enduml\n") };
            plantuml_little::convert(&text).map_err(|e| e.to_string())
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
