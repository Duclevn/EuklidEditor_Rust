//! Text on a grid of equal cells: the editor and the terminal. A cluster (what a reader sees as
//! one letter) is shaped once, remembered, and painted at its cell; scripts that join their
//! letters (Arabic, Devanagari, Thai, ...) are shaped as whole runs.

use crate::text::TextEngine;
use crate::{Canvas, Color, FontKind, SpanStyle};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// How the text of a cell is set.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CellStyle {
    pub font: FontKind,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
}

impl CellStyle {
    pub fn new(size: f32) -> Self {
        Self { font: FontKind::Code, size, weight: 400, italic: false }
    }
    pub fn terminal(size: f32) -> Self {
        Self { font: FontKind::Terminal, ..Self::new(size) }
    }
}

/// The measures of the code font at one size, in pixels.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct CellMetrics {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

/// Scripts whose letters join, reorder or stack: a run of them is shaped as one piece.
pub fn is_complex(c: char) -> bool {
    matches!(c as u32,
        0x0590..=0x08FF | 0x0900..=0x0DFF | 0x0E00..=0x0EFF | 0x0F00..=0x0FFF | 0x1000..=0x109F | 0x1200..=0x137F
        | 0x1780..=0x17FF | 0x1800..=0x18AF | 0x1900..=0x1CFF | 0xA800..=0xABFF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

/// Cells a cluster takes: 0 for a lone mark, 2 for wide characters and emoji.
pub fn cluster_cells(cluster: &str) -> usize {
    let mut it = cluster.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => char_cells(c),
        (None, _) => 0,
        // An emoji sequence is one picture.
        _ => cluster.width().clamp(1, 2),
    }
}

pub fn char_cells(c: char) -> usize {
    if (c as u32) < 0x7f && c as u32 >= 0x20 {
        return 1;
    }
    UnicodeWidthChar::width(c).unwrap_or(1)
}

/// The visible stand-in of a control character.
pub fn control_picture(c: char) -> Option<char> {
    match c as u32 {
        n @ 0..=0x1f => char::from_u32(0x2400 + n),
        0x7f => Some('\u{2421}'),
        0x80..=0x9f => Some('\u{fffd}'),
        _ => None,
    }
}

/// Splits text into clusters, with runs of a complex script kept whole.
pub fn clusters(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut it = text.grapheme_indices(true).peekable();
    std::iter::from_fn(move || {
        let (at, g) = it.next()?;
        if !g.chars().next().is_some_and(is_complex) {
            return Some((at, g));
        }
        let mut end = at + g.len();
        while let Some(&(_, n)) = it.peek() {
            if !n.chars().next().is_some_and(is_complex) || end - at > 400 {
                break;
            }
            end += n.len();
            it.next();
        }
        Some((at, &text[at..end]))
    })
}

impl TextEngine {
    pub fn cell_metrics(&mut self, font: FontKind, size: f32) -> CellMetrics {
        let width = self.char_width(font, size, 400);
        let (ascent, descent) = self.line_metrics(font, size);
        CellMetrics { width, ascent, descent }
    }

    /// Paints one cluster with its left edge at `x` and its baseline at `baseline`.
    pub fn draw_cluster(&mut self, c: &mut Canvas, cluster: &str, x: f32, baseline: f32, style: CellStyle, color: Color) {
        if let Some(run) = self.shaped(cluster, style) {
            for r in run.iter() {
                self.draw_shaped(c, r, x, baseline, color);
            }
        }
    }

    /// The advance of a run of a complex script.
    pub fn cluster_width(&mut self, cluster: &str, style: CellStyle) -> f32 {
        self.shaped(cluster, style).map_or(0.0, |r| r.iter().map(|r| r.advance).sum())
    }

    /// Paints clusters that are one cell each: plain ASCII.
    pub fn draw_ascii(&mut self, c: &mut Canvas, text: &[u8], x: f32, baseline: f32, cell: f32, style: CellStyle, color: Color) {
        let mut b = [0u8; 1];
        for (i, &ch) in text.iter().enumerate() {
            if ch != b' ' {
                b[0] = ch;
                if let Ok(s) = std::str::from_utf8(&b) {
                    self.draw_cluster(c, s, x + i as f32 * cell, baseline, style, color);
                }
            }
        }
    }

    pub(crate) fn cell_span(style: CellStyle) -> SpanStyle {
        SpanStyle { italic: style.italic, ..SpanStyle::new(style.font, style.size, Color::BLACK).weight(style.weight) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::with_text;

    #[test]
    fn widths() {
        assert_eq!(cluster_cells("ế"), 1);
        assert_eq!(cluster_cells("e\u{302}\u{301}"), 1);
        assert_eq!(cluster_cells("漢"), 2);
        assert_eq!(cluster_cells("👩‍💻"), 2);
        assert_eq!(cluster_cells("\u{1b}"), 1);
        let v: Vec<_> = clusters("aعربي b").map(|x| x.1).collect();
        assert_eq!(v, ["a", "عربي", " ", "b"]);
    }

    #[test]
    fn paints_a_cluster_in_its_cell() {
        let mut px = vec![0u8; 40 * 30 * 4];
        let mut c = Canvas::new(&mut px, 40, 30);
        c.clear(Color::WHITE);
        with_text(|t| t.draw_cluster(&mut c, "ế", 10.0, 22.0, CellStyle::new(20.0), Color::BLACK));
        let ink: Vec<usize> = (0..40).filter(|x| (0..30).any(|y| px[(y * 40 + x) * 4] < 120)).collect();
        assert!(!ink.is_empty() && ink[0] >= 9 && *ink.last().unwrap() <= 23, "{ink:?}");
    }
}
