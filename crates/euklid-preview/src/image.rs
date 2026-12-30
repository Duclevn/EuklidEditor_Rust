//! Pictures: PNG, JPEG, GIF, BMP, WebP, TIFF, ICO.
use crate::draw::Picture;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::io::Cursor;
use std::sync::Arc;

pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;

pub fn premultiplied(i: DynamicImage) -> Picture {
    let i = i.into_rgba8();
    let (width, height) = i.dimensions();
    let mut data = i.into_raw();
    for p in data.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a < 255 {
            for v in &mut p[..3] {
                *v = ((*v as u32 * a + 127) / 255) as u8;
            }
        }
    }
    Picture { width, height, data: Arc::new(data) }
}

pub fn decode(bytes: &[u8]) -> Result<Picture, String> {
    let size = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?.into_dimensions().map_err(|e| e.to_string())?;
    if size.0 as u64 * size.1 as u64 > MAX_PIXELS {
        return Err(format!("The picture has {} × {} pixels, more than can be shown.", size.0, size.1));
    }
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    r.limits(limits);
    let mut d = r.into_decoder().map_err(|e| e.to_string())?;
    // Cameras lay pictures on their side and say so.
    let turned = d.orientation().ok();
    let mut i = DynamicImage::from_decoder(d).map_err(|e| e.to_string())?;
    if let Some(t) = turned {
        i.apply_orientation(t);
    }
    Ok(premultiplied(i))
}
