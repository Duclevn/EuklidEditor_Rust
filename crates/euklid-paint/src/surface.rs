//! A surface that keeps its pixels: only what differs from the last time is painted.
//!
//! The painter runs twice. First on a canvas that draws nothing and takes down, for each band of rows,
//! what would be drawn there. Then for real, but only where a band is not what it was. Bands go with the
//! text and not with the window, so a scrolled page keeps all that is still in sight.

use crate::{Canvas, Rect};
use std::ops::Range;

/// The height of a band in pixels.
pub(crate) const BAND: i64 = 16;

/// What is drawn in each band, as one number.
pub(crate) struct Bands {
    /// How far the content is scrolled.
    origin: i64,
    first: i64,
    sums: Vec<u64>,
}

fn fold(h: u64, v: u64) -> u64 {
    (h.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95)
}
pub(crate) fn sum(values: &[u64]) -> u64 {
    values.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| fold(h, *v))
}
fn sum_bytes(mut h: u64, b: &[u8]) -> u64 {
    let (words, rest) = b.as_chunks::<8>();
    for w in words {
        h = fold(h, u64::from_le_bytes(*w));
    }
    rest.iter().fold(h, |h, v| fold(h, *v as u64))
}

impl Bands {
    pub(crate) fn new(height: u32, origin: i64) -> Self {
        let first = origin.div_euclid(BAND);
        let last = (origin + height as i64 - 1).div_euclid(BAND);
        Self { origin, first, sums: vec![0; (last - first + 1).max(0) as usize] }
    }
    fn top(&self, i: usize) -> i64 {
        (self.first + i as i64) * BAND - self.origin
    }
    /// Takes down something drawn in the box, whose edges are already cut to what can be seen.
    /// `more` gets the top of each band and gives what else decides on the pixels there.
    pub(crate) fn note(&mut self, (x0, y0, x1, y1): (i32, i32, i32, i32), what: u64, mut more: impl FnMut(i64) -> u64) {
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let index = |y: i32| (y as i64 + self.origin).div_euclid(BAND) - self.first;
        let (a, b) = (index(y0).max(0) as usize, index(y1 - 1).max(0) as usize);
        for i in a..=b.min(self.sums.len().saturating_sub(1)) {
            let top = self.top(i);
            let (from, to) = ((y0 as i64 - top).max(0), (y1 as i64 - top).min(BAND));
            let place = (x0 as u32 as u64) << 32 | x1 as u32 as u64;
            let h = fold(fold(fold(self.sums[i], what), place), (from << 8 | to) as u64);
            self.sums[i] = fold(h, more(top));
        }
    }
    /// The same for a picture of its own pixels, whose top left corner is at `x`, `y`.
    pub(crate) fn note_image(&mut self, clip: (i32, i32, i32, i32), img: &[u8], w: u32, (x, y): (i32, i32)) {
        let stride = w as usize * 4;
        self.note(clip, sum(&[7, x as u64]), |top| {
            let from = (top.max(clip.1 as i64) - y as i64) as usize;
            let to = ((top + BAND).min(clip.3 as i64) - y as i64) as usize;
            let cut = ((clip.0 - x) as usize * 4, (clip.2 - x) as usize * 4);
            (from..to).fold(0, |h, r| sum_bytes(h, &img[r * stride + cut.0..r * stride + cut.1]))
        });
    }
    /// The same for a picture drawn at another size.
    pub(crate) fn note_scaled(&mut self, clip: (i32, i32, i32, i32), img: &[u8], (w, h): (u32, u32), r: Rect, smooth: bool) {
        let stride = w as usize * 4;
        let what = sum(&[8, smooth as u64, r.x.to_bits() as u64, r.w.to_bits() as u64, r.h.to_bits() as u64, w as u64, h as u64]);
        self.note(clip, what, |top| {
            let row = |y: i64| ((y as f32 - r.y) / r.h * h as f32).clamp(0.0, h as f32);
            let (from, to) = (row(top).floor() as usize, row(top + BAND).ceil() as usize);
            let rows = from.saturating_sub(2)..(to + 2).min(h as usize);
            sum_bytes(near(r.y, top), &img[rows.start * stride..rows.end * stride])
        });
    }
}

/// Where a height with a fraction stands in a band. The same place gives the same number on every scrolled page.
pub(crate) fn near(y: f32, top: i64) -> u64 {
    ((y as f64 - top as f64) * 64.0).round() as i64 as u64
}

#[derive(Default)]
pub struct Surface {
    width: u32,
    height: u32,
    data: Vec<u8>,
    bands: Option<Bands>,
}

impl Surface {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    /// The next painting starts from nothing.
    pub fn forget(&mut self) {
        self.bands = None;
    }

    fn resize(&mut self, width: u32, height: u32) {
        if (self.width, self.height) != (width, height) {
            (self.width, self.height) = (width, height);
            self.data.clear();
            self.data.resize(width as usize * height as usize * 4, 0);
            self.bands = None;
        }
    }

    /// Paints without looking at what was there.
    pub fn paint_all(&mut self, width: u32, height: u32, f: impl FnOnce(&mut Canvas)) -> Vec<Range<u32>> {
        self.resize(width, height);
        self.bands = None;
        f(&mut Canvas::new(&mut self.data, width, height));
        vec![0..height]
    }

    /// Paints what is not there yet. `scrolled` is how far the content is moved up, in whole pixels.
    /// Gives the rows whose pixels may have changed.
    pub fn paint(&mut self, width: u32, height: u32, scrolled: i64, mut f: impl FnMut(&mut Canvas)) -> Vec<Range<u32>> {
        self.resize(width, height);
        let new = {
            let mut c = Canvas::reading(width, height, scrolled);
            f(&mut c);
            c.into_bands()
        };
        let h = height as i64;
        let old = self.bands.take().filter(|o| (o.origin - scrolled).abs() < h);
        let Some(old) = old else {
            f(&mut Canvas::new(&mut self.data, width, height));
            self.bands = Some(new);
            return vec![0..height];
        };
        let up = scrolled - old.origin;
        if up != 0 {
            Canvas::new(&mut self.data, width, height).scroll_rows(-up as i32);
        }
        let mut parts: Vec<Range<u32>> = vec![];
        for (i, s) in new.sums.iter().enumerate() {
            let was = usize::try_from(new.first + i as i64 - old.first).ok().and_then(|n| old.sums.get(n));
            if was == Some(s) {
                continue;
            }
            let top = new.top(i);
            let (a, b) = (top.max(0) as u32, (top + BAND).min(h) as u32);
            match parts.last_mut() {
                // Two that nearly touch are quicker painted as one.
                Some(p) if a <= p.end + 2 * BAND as u32 => p.end = b,
                _ => parts.push(a..b),
            }
        }
        if parts.len() > 6 {
            parts = vec![parts[0].start..parts[parts.len() - 1].end];
        }
        for p in &parts {
            f(&mut Canvas::part(&mut self.data, width, height, p.clone()));
        }
        self.bands = Some(new);
        if up != 0 { vec![0..height] } else { parts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cells::CellStyle, with_text, Color};

    /// A page of everything a canvas can draw, moved up by `at`.
    fn page(c: &mut Canvas, at: i64, word: &str) {
        c.clear(Color::rgb(30, 34, 40));
        let y = |v: f32| v - at as f32;
        c.fill_rect(Rect::new(0.0, 0.0, 9.0, c.height() as f32), Color::rgb(50, 50, 60));
        c.fill_round_rect(Rect::new(20.0, y(10.0), 200.0, 900.0), 6.0, Color::WHITE.with_alpha(20));
        c.stroke_round_rect(Rect::new(20.0, y(10.0), 200.0, 900.0), 6.0, 1.5, Color::rgb(200, 90, 40));
        for i in 0..40 {
            let text = if i == 7 { word } else { "Chữ và dấu, một dòng" };
            with_text(|t| {
                for (n, g) in crate::cells::clusters(text) {
                    t.draw_cluster(c, g, 24.0 + n as f32 * 6.0, y(30.0 + i as f32 * 22.5), CellStyle::new(14.0), Color::rgb(220, 220, 90));
                }
            });
            c.line(24.0, y(34.0 + i as f32 * 22.5), 190.0, y(36.5 + i as f32 * 22.5), 1.3, Color::rgb(90, 200, 220));
        }
        let img: Vec<u8> = (0..40 * 50 * 4).map(|i| if i % 4 == 3 { 255 } else { (i / 7 % 251) as u8 }).collect();
        c.draw_image(&img, 40, 50, 230, y(100.0) as i32);
        c.draw_image_scaled(&img, 40, 50, Rect::new(230.0, y(300.0), 61.0, 77.0), true);
        c.set_clip(Some(Rect::new(230.0, y(420.0), 30.0, 40.0)));
        c.fill_round_rect(Rect::new(200.0, y(410.0), 80.0, 80.0), 20.0, Color::rgb(10, 200, 100));
        c.set_clip(None);
    }

    #[test]
    fn keeps_what_a_whole_painting_gives() {
        let (w, h) = (300, 211);
        let mut s = Surface::default();
        // Little steps, large ones, back, over the end and another word meanwhile.
        for (n, (at, word)) in [(0, "a"), (0, "b"), (3, "b"), (40, "b"), (39, "Một chữ khác"), (200, "x"), (189, "x"), (700, "x"), (0, "x"), (100, "y"), (100, "y")].into_iter().enumerate() {
            let rows = s.paint(w, h, at, |c| page(c, at, word));
            let mut whole = vec![0; (w * h * 4) as usize];
            page(&mut Canvas::new(&mut whole, w, h), at, word);
            // A picture that is stretched can round otherwise at another height, by one step of 255.
            let wrong: Vec<_> = whole.chunks(4).zip(s.data().chunks(4)).enumerate().filter(|(_, (a, b))| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 1)).map(|(i, (a, b))| (i % w as usize, i / w as usize, a[0], b[0])).collect();
            assert!(wrong.is_empty(), "step {n}, {rows:?}, {} wrong pixels (x, y, should, is): {:?}", wrong.len(), &wrong[..wrong.len().min(12)]);
            if n == 10 {
                assert!(rows.is_empty(), "nothing changed: {rows:?}");
            }
            if n == 1 {
                assert!(rows.iter().map(|r| r.len()).sum::<usize>() <= 64, "one word changed: {rows:?}");
            }
        }
    }

    #[test]
    fn a_new_size_starts_anew() {
        let mut s = Surface::default();
        for (w, h) in [(50, 40), (60, 40), (60, 1), (1, 70)] {
            s.paint(w, h, 5, |c| c.clear(Color::WHITE));
            assert_eq!(s.size(), (w, h));
            assert!(s.data().iter().all(|b| *b == 255));
        }
    }
}
