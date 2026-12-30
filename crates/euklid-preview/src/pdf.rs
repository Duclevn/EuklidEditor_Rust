//! PDF pages as pictures.
use crate::draw::Picture;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use std::sync::Arc;

pub struct Document {
    pdf: Pdf,
    /// In CSS pixels.
    pub pages: Vec<(f32, f32)>,
}

impl Document {
    pub fn open(bytes: Arc<Vec<u8>>) -> Result<Arc<Self>, String> {
        let load = || Pdf::new(bytes);
        let pdf = std::panic::catch_unwind(std::panic::AssertUnwindSafe(load)).map_err(|_| "This PDF could not be read.".to_owned())?.map_err(|e| match e {
            LoadPdfError::Decryption(_) => "This PDF is protected with a password.".to_owned(),
            _ => "This PDF is damaged and could not be read.".to_owned(),
        })?;
        let pages: Vec<_> = pdf.pages().iter().map(|p| p.render_dimensions()).map(|(w, h)| (w * 96.0 / 72.0, h * 96.0 / 72.0)).collect();
        if pages.is_empty() {
            return Err("This PDF has no pages.".into());
        }
        Ok(Arc::new(Self { pdf, pages }))
    }

    /// A page `width` pixels wide. Slow; meant for a thread of its own.
    pub fn paint(&self, page: usize, width: u32) -> Option<Picture> {
        let p = self.pdf.pages().get(page)?;
        let (w, h) = p.render_dimensions();
        let scale = (width as f32 / w).min((crate::image::MAX_PIXELS as f32 / (w * h).max(1.0)).sqrt());
        let draw = || {
            render(p, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE })
        };
        let map = std::panic::catch_unwind(std::panic::AssertUnwindSafe(draw)).ok()?;
        let (width, height) = (map.width() as u32, map.height() as u32);
        Some(Picture { width, height, data: Arc::new(map.data_as_u8_slice().to_vec()) })
    }
}
