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
}

impl<'a> Canvas<'a> {
    pub fn new(data: &'a mut [u8], width: u32, height: u32) -> Self {
        assert_eq!(data.len(), width as usize * height as usize * 4);
        Self { data, width, height, clip: (0, 0, width as i32, height as i32) }
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Restricts drawing to `r` until the next call; `None` lifts the restriction.
    pub fn set_clip(&mut self, r: Option<Rect>) {
        self.clip = match r {
            None => (0, 0, self.width as i32, self.height as i32),
            Some(r) => (
                (r.x.round() as i32).clamp(0, self.width as i32),
                (r.y.round() as i32).clamp(0, self.height as i32),
                (r.right().round() as i32).clamp(0, self.width as i32),
                (r.bottom().round() as i32).clamp(0, self.height as i32),
            ),
        };
    }

    pub fn clip_rect(&self) -> Rect {
        let c = self.clip;
        Rect::new(c.0 as f32, c.1 as f32, (c.2 - c.0) as f32, (c.3 - c.1) as f32)
    }

    /// Replaces every pixel, ignoring the clip.
    pub fn clear(&mut self, c: Color) {
        let p = c.premul();
        for px in self.data.as_chunks_mut::<4>().0 {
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

    fn with_pixmap(&mut self, bounds: Rect, f: impl FnOnce(&mut PixmapMut, Option<&tiny_skia::Mask>)) {
        let full = self.clip == (0, 0, self.width as i32, self.height as i32);
        let clip = self.clip_rect();
        if !bounds.intersects(&clip) {
            return;
        }
        let inside = bounds.x >= clip.x && bounds.y >= clip.y && bounds.right() <= clip.right() && bounds.bottom() <= clip.bottom();
        let mask = if full || inside {
            None
        } else {
            let mut m = tiny_skia::Mask::new(self.width, self.height).unwrap();
            if let Some(r) = tiny_skia::Rect::from_xywh(clip.x, clip.y, clip.w.max(0.01), clip.h.max(0.01)) {
                m.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, false, Transform::identity());
            }
            Some(m)
        };
        if let Some(mut pm) = PixmapMut::from_bytes(self.data, self.width, self.height) {
            f(&mut pm, mask.as_ref());
        }
    }

    pub fn fill_path(&mut self, path: &Path, c: Color) {
        self.fill_path_rule(path, c, FillRule::Winding);
    }

    pub fn fill_path_rule(&mut self, path: &Path, c: Color, rule: FillRule) {
        let b = path.bounds();
        let mut paint = Paint::default();
        paint.set_color(c.skia());
        paint.anti_alias = true;
        self.with_pixmap(Rect::new(b.x(), b.y(), b.width().max(0.1), b.height().max(0.1)), |pm, m| {
            pm.fill_path(path, &paint, rule, Transform::identity(), m)
        });
    }

    pub fn stroke_path(&mut self, path: &Path, c: Color, stroke: &Stroke) {
        let b = path.bounds();
        let mut paint = Paint::default();
        paint.set_color(c.skia());
        paint.anti_alias = true;
        let w = stroke.width;
        self.with_pixmap(Rect::new(b.x() - w, b.y() - w, b.width() + 2.0 * w, b.height() + 2.0 * w), |pm, m| {
            pm.stroke_path(path, &paint, stroke, Transform::identity(), m)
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
        if let Some(p) = round_rect(r, radius) {
            self.fill_path(&p, c);
        }
    }

    pub fn stroke_round_rect(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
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
        if x0 >= x1 {
            return;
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
        let Some(src) = tiny_skia::PixmapRef::from_bytes(img, w, h) else { return };
        let paint = tiny_skia::PixmapPaint {
            quality: if smooth { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest },
            ..Default::default()
        };
        let t = Transform::from_row(r.w / w as f32, 0.0, 0.0, r.h / h as f32, r.x, r.y);
        self.with_pixmap(r, |pm, m| pm.draw_pixmap(0, 0, src, &paint, t, m));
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
