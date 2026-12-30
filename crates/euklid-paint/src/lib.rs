//! Software drawing for the surfaces Slint has no widget for: the code editor, the terminal and
//! the document previews. Everything is painted into a premultiplied RGBA buffer that Slint shows
//! as an image. No GPU, no browser.

mod canvas;
pub mod cells;
mod color;
mod surface;
mod text;

pub use canvas::{Canvas, Rect};
pub use color::Color;
pub use surface::Surface;
pub use euklid_glyph::{as_page, AsPage};
pub use parley;
pub use text::{SIGN_FONTS, 
    draw_layout, with_page_text, with_text, Align, FontKind, FontSettings, Inline, Layout, Span, SpanStyle, TextEngine,
};
pub use tiny_skia;
