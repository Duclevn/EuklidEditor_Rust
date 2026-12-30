//! Drop-in replacement for the parts of `graphviz-anywhere` that `plantuml-little` uses.
//!
//! The published crate links a prebuilt C Graphviz. This one has the same types and calls the
//! pure-Rust `oxidot` layout engine, so the editor ships no C library and cross-compiles freely.

/// Errors of the Graphviz API. Variants the pure-Rust engine cannot produce are left out.
#[derive(Debug, thiserror::Error)]
pub enum GraphvizError {
    #[error("invalid DOT input: {0}")]
    InvalidDot(String),
    #[error("layout computation failed")]
    LayoutFailed,
    #[error("invalid output format")]
    InvalidFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine { Dot, Neato, Fdp, Sfdp, Circo, Twopi, Osage, Patchwork }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format { Svg, Png, Pdf, Ps, Json, DotOutput, Xdot, Plain }

#[derive(Debug, Default)]
pub struct GraphvizContext;

impl GraphvizContext {
    pub fn new() -> Result<Self, GraphvizError> { Ok(Self) }

    /// Lays out `dot` and returns SVG. Every engine is served by the layered `dot` layout.
    pub fn render(&self, dot: &str, _engine: Engine, format: Format) -> Result<Vec<u8>, GraphvizError> {
        if format != Format::Svg { return Err(GraphvizError::InvalidFormat); }
        // A bug in the layout of one odd diagram must not take the editor down.
        match std::panic::catch_unwind(|| oxidot::render_svg(dot)) {
            Ok(Ok(svg)) => Ok(svg.into_bytes()),
            Ok(Err(e)) => Err(GraphvizError::InvalidDot(format!("{e:?}"))),
            Err(_) => Err(GraphvizError::LayoutFailed),
        }
    }

    pub fn render_to_string(&self, dot: &str, engine: Engine, format: Format) -> Result<String, GraphvizError> {
        self.render(dot, engine, format).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    pub fn version() -> String { "14.1.5".into() }
}
