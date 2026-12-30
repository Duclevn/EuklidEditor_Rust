use crate::surface::{near, sum, Bands};
use crate::Color;
use euklid_glyph::Look;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, PixmapMut, Stroke, Transform};

/// A rectangle in device pixels.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, (self.w - 2.0 * d).max(0.0), (self.h - 2.0 * d).max(0.0))
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

/// A view of a premultiplied RGBA8 buffer with a clip rectangle.
pub struct Canvas<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
    clip: (i32, i32, i32, i32),
    /// The clip as it was asked for.
    asked: (i32, i32, i32, i32),
    /// No drawing goes beyond this, whatever the clip.
    limit: (i32, i32, i32, i32),
    /// A canvas that only takes down what would be drawn.
    reads: Option<Bands>,
}

impl<'a> Canvas<'a> {
    pub fn new(data: &'a mut [u8], width: u32, height: u32) -> Self {
        assert_eq!(data.len(), width as usize * height as usize * 4);
        let all = (0, 0, width as i32, height as i32);
        Self { data, width, height, clip: all, asked: all, limit: all, reads: None }
    }
    /// The canvas for some rows alone.
    pub(crate) fn part(data: &'a mut [u8], width: u32, height: u32, rows: std::ops::Range<u32>) -> Self {
        let mut c = Self::new(data, width, height);
        c.limit = (0, rows.start as i32, width as i32, rows.end as i32);
        c.clip = c.limit;
        c
    }
    pub(crate) fn reading(width: u32, height: u32, scrolled: i64) -> Self {
        let all = (0, 0, width as i32, height as i32);
        Self { data: &mut [], width, height, clip: all, asked: all, limit: all, reads: Some(Bands::new(height, scrolled)) }
    }
    pub(crate) fn into_bands(self) -> Bands {
        self.reads.expect("a canvas that reads")
    }
    /// Whether anything between two heights can be seen: a painter may leave the rest out.
    pub fn wants(&self, top: f32, bottom: f32) -> bool {
        bottom > self.limit.1 as f32 && top < self.limit.3 as f32
    }
    /// The part of a box that is not cut off.
    fn cut(&self, r: Rect) -> (i32, i32, i32, i32) {
        let c = self.clip;
        ((r.x.floor() as i32).max(c.0), (r.y.floor() as i32).max(c.1), (r.right().ceil() as i32).min(c.2), (r.bottom().ceil() as i32).min(c.3))
    }
    /// A glyph, known by a number of its own. True when that is all there is to do.
    pub(crate) fn read_glyph(&mut self, id: u64, (w, h): (u32, u32), (x, y): (i32, i32), c: Color) -> bool {
        let c4 = self.clip;
        let Some(b) = &mut self.reads else { return false };
        let clip = (x.max(c4.0), y.max(c4.1), (x + w as i32).min(c4.2), (y + h as i32).min(c4.3));
        b.note(clip, sum(&[1, id, c.bits(), x as u64]), |top| (y as i64 - top) as u64);
        true
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Restricts drawing to `r` until the next call; `None` lifts the restriction.
    pub fn set_clip(&mut self, r: Option<Rect>) {
        let (w, h) = (self.width as i32, self.height as i32);
        let l = self.limit;
        self.asked = r.map_or((0, 0, w, h), |r| {
            ((r.x.round() as i32).clamp(0, w), (r.y.round() as i32).clamp(0, h), (r.right().round() as i32).clamp(0, w), (r.bottom().round() as i32).clamp(0, h))
        });
        let a = self.asked;
        self.clip = (a.0, a.1.clamp(l.1, l.3), a.2, a.3.clamp(l.1, l.3));
    }

    pub fn clip_rect(&self) -> Rect {
        let c = self.clip;
        Rect::new(c.0 as f32, c.1 as f32, (c.2 - c.0) as f32, (c.3 - c.1) as f32)
    }

    /// Replaces every pixel, ignoring the clip.
    pub fn clear(&mut self, c: Color) {
        let l = self.limit;
        if let Some(b) = &mut self.reads {
            return b.note(l, sum(&[2, c.bits()]), |_| 0);
        }
        let p = c.premul();
        let stride = self.width as usize * 4;
        for px in self.data[l.1 as usize * stride..l.3 as usize * stride].as_chunks_mut::<4>().0 {
            px.copy_from_slice(&p);
        }
    }

    /// Fills whole pixels: edges are rounded, not blended, so adjoining rectangles never show a seam.
    pub fn fill_rect(&mut self, r: Rect, c: Color) {
        if c.a == 0 {
            return;
        }
        let x0 = (r.x.round() as i32).max(self.clip.0);
        let y0 = (r.y.round() as i32).max(self.clip.1);
        let x1 = (r.right().round() as i32).min(self.clip.2);
        let y1 = (r.bottom().round() as i32).min(self.clip.3);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        if let Some(b) = &mut self.reads {
            return b.note((x0, y0, x1, y1), sum(&[3, c.bits()]), |_| 0);
        }
        let p = c.premul();
        for y in y0..y1 {
            let a = (y as usize * self.width as usize + x0 as usize) * 4;
            let b = a + (x1 - x0) as usize * 4;
            let row = &mut self.data[a..b];
            if c.a == 255 {
                for px in row.as_chunks_mut::<4>().0 {
                    px.copy_from_slice(&p);
                }
            } else {
                for px in row.as_chunks_mut::<4>().0 {
                    over(px, p);
                }
            }
        }
    }

    pub fn stroke_rect(&mut self, r: Rect, w: f32, c: Color) {
        self.fill_rect(Rect::new(r.x, r.y, r.w, w), c);
        self.fill_rect(Rect::new(r.x, r.bottom() - w, r.w, w), c);
        self.fill_rect(Rect::new(r.x, r.y, w, r.h), c);
        self.fill_rect(Rect::new(r.right() - w, r.y, w, r.h), c);
    }

    /// Draws on the rows that the shape covers; the transform takes the canvas' heights to theirs.
    fn with_pixmap(&mut self, bounds: Rect, f: impl FnOnce(&mut PixmapMut, Transform, Option<&tiny_skia::Mask>)) {
        let seen = self.clip_rect();
        if !bounds.intersects(&seen) || seen.w < 1.0 || seen.h < 1.0 {
            return;
        }
        // A shape cut at the edge of its pixmap comes out a little different there, and so does one under a mask. So
        // where only some rows are painted, the shape is drawn whole and the rows around them are put back.
        let limit = (self.limit.1 as usize, self.limit.3 as usize);
        let (top, end) = if bounds.y >= limit.0 as f32 && bounds.bottom() <= limit.1 as f32 {
            limit
        } else {
            let h = self.height as f32;
            (((bounds.y.floor() - 2.0).clamp(0.0, h) as usize).min(limit.0), ((bounds.bottom().ceil() + 2.0).clamp(0.0, h) as usize).max(limit.1))
        };
        let shift = Transform::from_translate(0.0, -(top as f32));
        let line = self.width as usize;
        let rows = (end - top) as u32;
        let c = self.asked;
        let inside = bounds.x >= c.0 as f32 && bounds.y >= c.1 as f32 && bounds.right() <= c.2 as f32 && bounds.bottom() <= c.3 as f32;
        let mask = (!inside && c != (0, 0, self.width as i32, self.height as i32)).then(|| {
            let mut m = tiny_skia::Mask::new(self.width, rows).unwrap();
            for y in (c.1 as usize).max(top)..(c.3 as usize).min(end) {
                m.data_mut()[(y - top) * line + c.0 as usize..(y - top) * line + c.2 as usize].fill(255);
            }
            m
        });
        let stride = line * 4;
        let around = [top..limit.0, limit.1..end].map(|r| (r.start, self.data[r.start * stride..r.end * stride].to_vec()));
        if let Some(mut pm) = PixmapMut::from_bytes(&mut self.data[top * stride..end * stride], self.width, rows) {
            f(&mut pm, shift, mask.as_ref());
        }
        for (at, old) in around {
            self.data[at * stride..at * stride + old.len()].copy_from_slice(&old);
        }
    }

    /// Takes a path down. True when that is all there is to do.
    fn read_path(&mut self, path: &Path, c: Color, how: u64, width: f32) -> bool {
        if self.reads.is_none() {
            return false;
        }
        let b = path.bounds();
        let w = width + 1.0;
        let clip = self.cut(Rect::new(b.x() - w, b.y() - w, b.width() + 2.0 * w, b.height() + 2.0 * w));
        let mut h = sum(&[4, c.bits(), how, width.to_bits() as u64, path.verbs().len() as u64]);
        for v in path.verbs() {
            h = sum(&[h, *v as u64]);
        }
        for p in path.points() {
            h = sum(&[h, p.x.to_bits() as u64, near(p.y - b.y(), 0)]);
        }
        if let Some(bands) = &mut self.reads {
            bands.note(clip, h, |top| near(b.y(), top));
        }
        true
    }
    /// The same for a box with round corners: between them it is alike everywhere.
    fn read_round(&mut self, r: Rect, radius: f32, width: f32, c: Color) -> bool {
        if self.reads.is_none() {
            return false;
        }
        let clip = self.cut(Rect::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0));
        let what = sum(&[5, c.bits(), width.to_bits() as u64, radius.to_bits() as u64, r.x.to_bits() as u64, r.w.to_bits() as u64]);
        let turn = radius + width + 2.0;
        if let Some(bands) = &mut self.reads {
            bands.note(clip, what, |top| {
                let (a, b) = (top as f32, (top + crate::surface::BAND) as f32);
                let upper = if a < r.y + turn { near(r.y, top) } else { u64::MAX };
                let lower = if b > r.bottom() - turn { near(r.bottom(), top) } else { u64::MAX };
                sum(&[upper, lower])
            });
        }
        true
    }

    pub fn fill_path(&mut self, path: &Path, c: Color) {
        self.fill_path_rule(path, c, FillRule::Winding);
    }

    pub fn fill_path_rule(&mut self, path: &Path, c: Color, rule: FillRule) {
        if self.read_path(path, c, (rule == FillRule::EvenOdd) as u64, 0.0) {
            return;
        }
        let b = path.bounds();
        let mut paint = Paint::default();
        paint.set_color(c.skia());
        paint.anti_alias = true;
        self.with_pixmap(Rect::new(b.x(), b.y(), b.width().max(0.1), b.height().max(0.1)), |pm, t, m| {
            pm.fill_path(path, &paint, rule, t, m)
        });
    }

    pub fn stroke_path(&mut self, path: &Path, c: Color, stroke: &Stroke) {
        let how = sum(&[9, stroke.line_cap as u64, stroke.line_join as u64, stroke.dash.is_some() as u64]);
        // The corner of two lines can stand out by some widths.
        if self.read_path(path, c, how, stroke.width * stroke.miter_limit.max(1.0) / 2.0) {
            return;
        }
        let b = path.bounds();
        let mut paint = Paint::default();
        paint.set_color(c.skia());
        paint.anti_alias = true;
        let w = stroke.width;
        self.with_pixmap(Rect::new(b.x() - w, b.y() - w, b.width() + 2.0 * w, b.height() + 2.0 * w), |pm, t, m| {
            pm.stroke_path(path, &paint, stroke, t, m)
        });
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(p) = pb.finish() {
            self.stroke_path(&p, c, &Stroke { width, ..Default::default() });
        }
    }

    pub fn fill_round_rect(&mut self, r: Rect, radius: f32, c: Color) {
        if self.read_round(r, radius, 0.0, c) {
            return;
        }
        if let Some(p) = round_rect(r, radius) {
            self.fill_path(&p, c);
        }
    }

    /// Paints over what stands outside the round corners of `r`.
    pub fn round_off(&mut self, r: Rect, radius: f32, c: Color) {
        let k = radius * 0.4477;
        for (x, y, dx, dy) in [(r.x, r.y, 1.0, 1.0), (r.right(), r.y, -1.0, 1.0), (r.x, r.bottom(), 1.0, -1.0), (r.right(), r.bottom(), -1.0, -1.0)] {
            let mut b = PathBuilder::new();
            b.move_to(x, y);
            b.line_to(x + dx * radius, y);
            b.cubic_to(x + dx * k, y, x, y + dy * k, x, y + dy * radius);
            b.close();
            if let Some(p) = b.finish() {
                self.fill_path(&p, c);
            }
        }
    }

    pub fn stroke_round_rect(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        if self.read_round(r, radius, width, c) {
            return;
        }
        if let Some(p) = round_rect(r.inset(width / 2.0), radius) {
            self.stroke_path(&p, c, &Stroke { width, ..Default::default() });
        }
    }

    /// Draws a premultiplied RGBA image at whole-pixel (x, y).
    pub fn draw_image(&mut self, img: &[u8], w: u32, h: u32, x: i32, y: i32) {
        debug_assert_eq!(img.len(), w as usize * h as usize * 4);
        let x0 = x.max(self.clip.0);
        let x1 = (x + w as i32).min(self.clip.2);
        let y0 = y.max(self.clip.1);
        let y1 = (y + h as i32).min(self.clip.3);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        if let Some(b) = &mut self.reads {
            return b.note_image((x0, y0, x1, y1), img, w, (x, y));
        }
        for py in y0..y1 {
            let s = ((py - y) as usize * w as usize + (x0 - x) as usize) * 4;
            let d = (py as usize * self.width as usize + x0 as usize) * 4;
            let n = (x1 - x0) as usize * 4;
            for (dst, src) in self.data[d..d + n].as_chunks_mut::<4>().0.iter_mut().zip(img[s..s + n].as_chunks::<4>().0) {
                match src[3] {
                    0 => {}
                    255 => dst.copy_from_slice(src),
                    _ => over(dst, [src[0], src[1], src[2], src[3]]),
                }
            }
        }
    }

    /// Draws an image scaled into `r`.
    pub fn draw_image_scaled(&mut self, img: &[u8], w: u32, h: u32, r: Rect, smooth: bool) {
        if (r.w - w as f32).abs() < 0.5 && (r.h - h as f32).abs() < 0.5 {
            return self.draw_image(img, w, h, r.x.round() as i32, r.y.round() as i32);
        }
        let clip = self.cut(r);
        if let Some(b) = &mut self.reads {
            return b.note_scaled(clip, img, (w, h), r, smooth);
        }
        let Some(src) = tiny_skia::PixmapRef::from_bytes(img, w, h) else { return };
        let paint = tiny_skia::PixmapPaint {
            quality: if smooth { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest },
            ..Default::default()
        };
        let t = Transform::from_row(r.w / w as f32, 0.0, 0.0, r.h / h as f32, r.x, r.y);
        self.with_pixmap(r, |pm, shift, m| pm.draw_pixmap(0, 0, src, &paint, t.post_concat(shift), m));
    }

    /// Blends an 8-bit coverage mask in one color.
    pub(crate) fn draw_mask(&mut self, mask: &[u8], w: u32, h: u32, x: i32, y: i32, c: Color) {
        let x0 = x.max(self.clip.0);
        let x1 = (x + w as i32).min(self.clip.2);
        let y0 = y.max(self.clip.1);
        let y1 = (y + h as i32).min(self.clip.3);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for py in y0..y1 {
            let s = (py - y) as usize * w as usize + (x0 - x) as usize;
            let d = (py as usize * self.width as usize + x0 as usize) * 4;
            let n = (x1 - x0) as usize;
            for (dst, &m) in self.data[d..d + n * 4].as_chunks_mut::<4>().0.iter_mut().zip(&mask[s..s + n]) {
                if m == 0 {
                    continue;
                }
                let a = (m as u32 * c.a as u32 + 127) / 255;
                let ia = 255 - a;
                let b = |cc: u8, dc: u8| ((cc as u32 * a + dc as u32 * ia + 127) / 255) as u8;
                dst[0] = b(c.r, dst[0]);
                dst[1] = b(c.g, dst[1]);
                dst[2] = b(c.b, dst[2]);
                dst[3] = (a + (dst[3] as u32 * ia + 127) / 255) as u8;
            }
        }
    }

    /// Blends a glyph with coverage of its own for red, green and blue.
    pub(crate) fn draw_lcd(&mut self, cover: &[u8], w: u32, h: u32, x: i32, y: i32, c: Color, look: Look) {
        let x0 = x.max(self.clip.0);
        let x1 = (x + w as i32).min(self.clip.2);
        let y0 = y.max(self.clip.1);
        let y1 = (y + h as i32).min(self.clip.3);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let ink = [c.r, c.g, c.b];
        let tables = (look == Look::Page).then(|| euklid_glyph::page_tables(ink));
        let linear = euklid_glyph::linear();
        for py in y0..y1 {
            let s = ((py - y) as usize * w as usize + (x0 - x) as usize) * 3;
            let d = (py as usize * self.width as usize + x0 as usize) * 4;
            let n = (x1 - x0) as usize;
            for (dst, m) in self.data[d..d + n * 4].as_chunks_mut::<4>().0.iter_mut().zip(cover[s..s + n * 3].as_chunks::<3>().0) {
                if *m == [0; 3] {
                    continue;
                }
                let m = match &tables {
                    Some(t) => [t[0][m[0] as usize], t[1][m[1] as usize], t[2][m[2] as usize]],
                    None => *m,
                };
                let under = [dst[0], dst[1], dst[2]];
                if dst[3] == 255 {
                    let p = if tables.is_some() { euklid_glyph::over_page(under, ink, c.a, m) } else { linear.over(under, ink, c.a, m) };
                    dst[..3].copy_from_slice(&p);
                } else {
                    // Colored edges need to know what is under them.
                    let a = (m.iter().map(|&v| v as u32).sum::<u32>() / 3 * c.a as u32 + 127) / 255;
                    let ia = 255 - a;
                    for i in 0..3 {
                        dst[i] = ((ink[i] as u32 * a + under[i] as u32 * ia + 127) / 255) as u8;
                    }
                    dst[3] = (a + (dst[3] as u32 * ia + 127) / 255) as u8;
                }
            }
        }
    }

    /// Moves the rows of the whole canvas by `dy` pixels (scrolling); uncovered rows keep old pixels.
    pub fn scroll_rows(&mut self, dy: i32) {
        let stride = self.width as usize * 4;
        let n = dy.unsigned_abs() as usize;
        if n == 0 || n >= self.height as usize {
            return;
        }
        let total = self.data.len();
        if dy < 0 {
            self.data.copy_within(n * stride.., 0);
        } else {
            self.data.copy_within(..total - n * stride, n * stride);
        }
    }
}

fn over(dst: &mut [u8], p: [u8; 4]) {
    let ia = 255 - p[3] as u32;
    for i in 0..4 {
        dst[i] = (p[i] as u32 + (dst[i] as u32 * ia + 127) / 255).min(255) as u8;
    }
}

fn round_rect(r: Rect, radius: f32) -> Option<Path> {
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let k = rad * 0.552_284_8;
    let (l, t, ri, b) = (r.x, r.y, r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + rad, t);
    p.line_to(ri - rad, t);
    p.cubic_to(ri - rad + k, t, ri, t + rad - k, ri, t + rad);
    p.line_to(ri, b - rad);
    p.cubic_to(ri, b - rad + k, ri - rad + k, b, ri - rad, b);
    p.line_to(l + rad, b);
    p.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
    p.line_to(l, t + rad);
    p.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    p.close();
    p.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_respects_clip_and_blends() {
        let mut d = vec![0u8; 4 * 4 * 4];
        let mut c = Canvas::new(&mut d, 4, 4);
        c.clear(Color::BLACK);
        c.set_clip(Some(Rect::new(1.0, 1.0, 2.0, 2.0)));
        c.fill_rect(Rect::new(0.0, 0.0, 4.0, 4.0), Color::WHITE.with_alpha(128));
        assert_eq!(&d[0..4], &[0, 0, 0, 255]);
        let i = (4 + 1) * 4;
        assert_eq!(&d[i..i + 4], &[128, 128, 128, 255]);
    }

    #[test]
    fn hex_colors() {
        assert_eq!(Color::hex("#F9AE58"), Some(Color::rgb(0xF9, 0xAE, 0x58)));
        assert_eq!(Color::hex("#fff"), Some(Color::WHITE));
        assert_eq!(Color::hex("F9AE58"), None);
        assert_eq!(Color::hex("#é1"), None);
    }

    #[test]
    fn scroll_moves_rows() {
        let mut d = vec![0u8; 3 * 4];
        let mut c = Canvas::new(&mut d, 1, 3);
        c.fill_rect(Rect::new(0.0, 2.0, 1.0, 1.0), Color::WHITE);
        c.scroll_rows(-1);
        assert_eq!(d[4..8], [255; 4]);
    }
}
