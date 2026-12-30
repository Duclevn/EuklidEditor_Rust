//! Letters as the original draws them. On Windows the system's own rasterizer (DirectWrite) makes
//! the coverage of every glyph, three values per pixel, in the way Qt asks for it (the window and
//! the editor) or the way a browser does (the preview and the terminal). Elsewhere, and where the
//! user turned ClearType off, [`render`] gives nothing and the caller's own rasterizer draws.

pub use linebender_resource_handle::Blob;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

#[cfg(windows)]
mod directwrite;

/// Whose text this is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Look {
    /// Qt at 100 %: letters stand on whole pixels.
    Whole,
    /// Qt on a display with a scale.
    Scaled,
    /// A browser's page.
    Page,
}

pub struct Request<'a> {
    pub font: &'a Blob<u8>,
    pub index: u32,
    pub glyph: u16,
    /// Pixels per em.
    pub size: f32,
    /// How far right of its pixel the glyph begins, 0 to 1.
    pub shift: f32,
    pub bold: bool,
    /// Degrees that a slanted letter leans, for a font without an italic.
    pub skew: f32,
    /// The place in a variable font, normalized.
    pub coords: &'a [i16],
    pub look: Look,
}

/// The coverage of a glyph: red, green and blue for each pixel.
#[derive(Clone)]
pub struct Lcd {
    pub left: i32,
    /// From the baseline up to the first line.
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// `None` when the system does not draw this glyph; an empty one has no pixels.
pub fn render(r: &Request) -> Option<Lcd> {
    #[cfg(windows)]
    return directwrite::render(r);
    #[cfg(not(windows))]
    {
        let _ = r;
        None
    }
}

static SCALE: AtomicU32 = AtomicU32::new(0);

/// Tells how the window is scaled, before its text is laid out.
pub fn set_scale(scale: f32) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

/// How Qt draws the text of a window at the scale it has now.
pub fn window_look() -> Look {
    let s = f32::from_bits(SCALE.load(Ordering::Relaxed));
    if s == 0.0 || s == 1.0 { Look::Whole } else { Look::Scaled }
}

thread_local!(static PAGE: Cell<bool> = const { Cell::new(false) });

/// While it lives, text on this thread is laid out as in a browser.
pub struct AsPage(bool);
pub fn as_page() -> AsPage {
    AsPage(PAGE.replace(true))
}
impl Drop for AsPage {
    fn drop(&mut self) {
        PAGE.set(self.0);
    }
}
pub fn look() -> Look {
    if PAGE.get() { Look::Page } else { window_look() }
}

/// Whether the glyphs of the window stand on whole pixels.
pub fn on_whole_pixels() -> bool {
    #[cfg(windows)]
    return window_look() == Look::Whole && directwrite::on();
    #[cfg(not(windows))]
    false
}

/// The advance that takes the place of the font's own: whole pixels where Qt uses them.
/// `own` is the shaped advance, in pixels, with its kerning.
pub fn advance(font: &Blob<u8>, index: u32, glyph: u32, size: f32, coords: &[i16], own: f32) -> f32 {
    #[cfg(windows)]
    if look() == Look::Whole && own != 0.0 {
        if let Some((design, whole)) = directwrite::advances(font, index, glyph, size, coords) {
            return (own - design + whole).round();
        }
    }
    let _ = (font, index, glyph, size, coords);
    own
}

// ---- Blending ----

/// Mixes colors in linear light, as Qt does with ClearType's coverage.
pub struct Linear {
    to: [u16; 256],
    from: Vec<u8>,
}

impl Linear {
    fn new(gamma: f32) -> Self {
        let to = std::array::from_fn(|i| ((i as f32 / 255.0).powf(gamma) * 4080.0).round() as u16);
        let from = (0..=4080).map(|i| ((i as f32 / 4080.0).powf(1.0 / gamma) * 255.0).round() as u8).collect();
        Self { to, from }
    }
    pub fn over(&self, dst: [u8; 3], color: [u8; 3], alpha: u8, cover: [u8; 3]) -> [u8; 3] {
        std::array::from_fn(|i| {
            let m = cover[i] as u32 * alpha as u32;
            match m {
                0 => dst[i],
                65025 => color[i],
                _ => {
                    let (d, s) = (self.to[dst[i] as usize] as u32, self.to[color[i] as usize] as u32);
                    self.from[((d * (65025 - m) + s * m) / 65025) as usize]
                }
            }
        })
    }
}

/// The blending of Qt's text.
pub fn linear() -> &'static Linear {
    static L: OnceLock<Linear> = OnceLock::new();
    L.get_or_init(|| {
        #[cfg(windows)]
        let gamma = directwrite::smoothing_contrast();
        #[cfg(not(windows))]
        let gamma = 1.4;
        Linear::new(gamma)
    })
}

const CONTRAST: f32 = 0.5;
const GAMMA: f32 = 1.8;

/// The coverage a browser uses for text of this color: thin light letters and thin dark ones
/// come out equally strong. One table each for red, green and blue.
pub fn page_tables(color: [u8; 3]) -> [&'static [u8; 256]; 3] {
    static T: OnceLock<Vec<[u8; 256]>> = OnceLock::new();
    let t = T.get_or_init(|| {
        (0..8u32)
            .map(|k| {
                // Eight strengths of a color are told apart.
                let src = ((k << 5) | (k << 2) | (k >> 1)) as f32 / 255.0;
                let dst = 1.0 - src;
                let (lin_src, lin_dst) = (src.powf(GAMMA), dst.powf(GAMMA));
                let contrast = CONTRAST * lin_dst;
                std::array::from_fn(|i| {
                    let raw = i as f32 / 255.0;
                    let a = raw + (1.0 - raw) * contrast * raw;
                    let r = if (dst - src).abs() < 1.0 / 256.0 {
                        a
                    } else {
                        ((lin_src * a + lin_dst * (1.0 - a)).powf(1.0 / GAMMA) - dst) / (src - dst)
                    };
                    (r * 255.0 + 0.5) as u8
                })
            })
            .collect()
    });
    color.map(|c| &t[c as usize >> 5])
}

/// Puts a covered pixel of `color` over an opaque one.
pub fn over_page(dst: [u8; 3], color: [u8; 3], alpha: u8, cover: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| {
        let m = (cover[i] as u32 * alpha as u32 + 127) / 255;
        ((color[i] as u32 * m + dst[i] as u32 * (255 - m) + 127) / 255) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending_keeps_its_ends() {
        let l = linear();
        assert_eq!(l.over([10, 20, 30], [200, 210, 220], 255, [0, 0, 0]), [10, 20, 30]);
        assert_eq!(l.over([10, 20, 30], [200, 210, 220], 255, [255, 255, 255]), [200, 210, 220]);
        let half = l.over([48, 56, 65], [216, 222, 233], 255, [128, 0, 255]);
        assert!(half[0] > 132 && half[0] < 216 && half[1] == 56 && half[2] == 233);
        for t in page_tables([255, 128, 0]) {
            assert_eq!((t[0], t[255]), (0, 255));
            assert!(t.windows(2).all(|w| w[0] <= w[1]));
        }
    }
}
