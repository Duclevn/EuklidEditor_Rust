//! A painted surface as Slint shows it: strips of rows, of which only those that changed are handed over anew.

use crate::Strip;
use euklid_paint::{Canvas, Surface};
use slint::{Image, Model, ModelRc, SharedPixelBuffer, VecModel};
use std::ops::Range;
use std::rc::Rc;

/// The height of a strip in pixels.
const STRIP: u32 = 64;

pub struct Board {
    surface: Surface,
    strips: Rc<VecModel<Strip>>,
    shown: ModelRc<Strip>,
    size: (u32, u32),
}

impl Default for Board {
    fn default() -> Self {
        let strips = Rc::new(VecModel::default());
        Self { surface: Surface::default(), shown: strips.clone().into(), strips, size: (0, 0) }
    }
}

impl Board {
    /// Paints what differs from the last time. `scrolled` is how far the content is moved up, in pixels.
    pub fn paint(&mut self, w: u32, h: u32, scrolled: f64, f: impl FnMut(&mut Canvas)) -> ModelRc<Strip> {
        let rows = self.surface.paint(w, h, scrolled.round() as i64, f);
        self.hand_over(&rows)
    }
    /// Paints all of it.
    pub fn paint_all(&mut self, w: u32, h: u32, f: impl FnOnce(&mut Canvas)) -> ModelRc<Strip> {
        let rows = self.surface.paint_all(w, h, f);
        self.hand_over(&rows)
    }

    fn hand_over(&mut self, rows: &[Range<u32>]) -> ModelRc<Strip> {
        let (w, h) = self.surface.size();
        let strip = |n: u32| {
            let (top, end) = (n * STRIP, ((n + 1) * STRIP).min(h));
            let part = &self.surface.data()[(top * w * 4) as usize..(end * w * 4) as usize];
            let picture = Image::from_rgba8_premultiplied(SharedPixelBuffer::clone_from_slice(part, w, end - top));
            Strip { top: top as i32, picture }
        };
        let count = h.div_ceil(STRIP);
        if self.size != (w, h) {
            self.size = (w, h);
            self.strips.set_vec((0..count).map(strip).collect::<Vec<_>>());
        } else {
            let mut next = 0;
            for r in rows.iter().filter(|r| !r.is_empty()) {
                for n in (r.start / STRIP).max(next)..=(r.end - 1) / STRIP {
                    self.strips.set_row_data(n as usize, strip(n));
                    next = n + 1;
                }
            }
        }
        self.shown.clone()
    }
}
