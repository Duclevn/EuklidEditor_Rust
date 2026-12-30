//! Pictures: PNG, JPEG, GIF, BMP, WebP, TIFF, ICO.
use crate::draw::Picture;
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use std::sync::Arc;

const BROKEN: &str = "This image could not be decoded, so it is not previewed.";
pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;

fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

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

/// Whether more than one picture is in it; only the first is shown.
pub fn is_animated(bytes: &[u8]) -> bool {
    let c = || Cursor::new(bytes);
    match image::guess_format(bytes) {
        Ok(ImageFormat::Gif) => GifDecoder::new(c()).is_ok_and(|d| d.into_frames().take(2).filter(|f| f.is_ok()).count() > 1),
        Ok(ImageFormat::Png) => PngDecoder::new(c()).is_ok_and(|d| d.is_apng().unwrap_or(false)),
        Ok(ImageFormat::WebP) => WebPDecoder::new(c()).is_ok_and(|d| d.has_animation()),
        _ => false,
    }
}

pub fn decode(bytes: &[u8]) -> Result<Picture, String> {
    let size = size(bytes).ok_or(BROKEN)?;
    if size.0 as u64 * size.1 as u64 > MAX_PIXELS {
        return Err(format!("This image has {} × {} pixels, more than can be previewed.", size.0, size.1));
    }
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| BROKEN)?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    r.limits(limits);
    let mut d = r.into_decoder().map_err(|_| BROKEN)?;
    // Cameras lay pictures on their side and say so.
    let turned = d.orientation().ok();
    let mut i = DynamicImage::from_decoder(d).map_err(|_| BROKEN)?;
    if let Some(t) = turned {
        i.apply_orientation(t);
    }
    Ok(premultiplied(i))
}
