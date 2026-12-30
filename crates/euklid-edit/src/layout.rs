//! Where the letters of a line stand, and which rows its lines take on screen.

use euklid_paint::cells::{char_cells, cluster_cells, clusters, control_picture, is_complex, CellStyle};
use euklid_paint::with_text;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

/// A line's text and the cell each letter starts at.
pub struct LineLayout {
    pub text: String,
    /// `None`: plain ASCII, one cell a byte.
    stops: Option<Vec<(u32, f32)>>,
    /// Width in cells.
    pub cells: f32,
}

/// In cells. A letter that another font has to lend is as wide as it is there.
fn width(cluster: &str, first: char, style: CellStyle, cell: f32, own: f32) -> f32 {
    let cells = cluster_cells(cluster) as f32;
    if cells == 0.0 || control_picture(first).is_some() {
        return cells;
    }
    let w = with_text(|t| t.cluster_width(cluster, style));
    if w <= 0.0 || (w - cells * own).abs() < 0.04 * own { cells } else { w / cell }
}

impl LineLayout {
    pub fn new(text: String, tab: usize, style: CellStyle, cell: f32) -> Rc<Self> {
        if text.bytes().all(|b| (0x20..0x7f).contains(&b)) {
            let cells = text.len() as f32;
            return Rc::new(Self { text, stops: None, cells });
        }
        let mut stops = Vec::with_capacity(text.len());
        let mut x = 0f32;
        // The cell of the font itself; the one given may be rounded.
        let own = with_text(|t| t.cell_metrics(style.font, style.size).width);
        for (at, c) in clusters(&text) {
            let first = c.chars().next().unwrap_or(' ');
            if first == '\t' {
                stops.push((at as u32, x));
                let t = tab.max(1) as f32;
                x = ((x / t).floor() + 1.0) * t;
            } else if is_complex(first) {
                let w = with_text(|t| t.cluster_width(c, style)) / cell;
                let n = c.graphemes(true).count().max(1) as f32;
                for (i, (o, _)) in c.grapheme_indices(true).enumerate() {
                    stops.push(((at + o) as u32, x + w * i as f32 / n));
                }
                x += w;
            } else {
                stops.push((at as u32, x));
                x += width(c, first, style, cell, own);
            }
        }
        Rc::new(Self { text, stops: Some(stops), cells: x })
    }
    pub fn is_ascii(&self) -> bool {
        self.stops.is_none()
    }
    /// The cell where the byte `at` of the line starts.
    pub fn x_of(&self, at: usize) -> f32 {
        match &self.stops {
            None => at.min(self.text.len()) as f32,
            Some(_) if at >= self.text.len() => self.cells,
            Some(s) => {
                let i = s.partition_point(|&(b, _)| b as usize <= at);
                if i == 0 { 0.0 } else { s[i - 1].1 }
            }
        }
    }
    /// The place a click at cell `x` means: before or after the letter there, whichever is nearer.
    pub fn byte_near(&self, x: f32) -> usize {
        match &self.stops {
            None => (x.max(0.0) + 0.5) as usize,
            Some(s) => {
                let i = s.partition_point(|&(_, p)| p <= x);
                if i == 0 {
                    return 0;
                }
                let (b, p) = s[i - 1];
                let (nb, np) = s.get(i).copied().unwrap_or((self.text.len() as u32, self.cells));
                (if x - p > (np - p) / 2.0 { nb } else { b }) as usize
            }
        }
        .min(self.text.len())
    }
    /// The letter under cell `x`, for what is painted from there on.
    pub fn byte_under(&self, x: f32) -> usize {
        match &self.stops {
            None => (x.max(0.0) as usize).min(self.text.len()),
            Some(s) => s.get(s.partition_point(|&(_, p)| p <= x).max(1) - 1).map_or(0, |s| s.0 as usize),
        }
    }

    /// The bytes where the line goes on on a new row when only `width` cells fit.
    pub fn wraps(&self, width: usize) -> Vec<u32> {
        let width = width.max(4) as f32;
        let mut out = vec![];
        if self.cells <= width {
            return out;
        }
        let mut start = 0.0; // cell where the row starts
        let mut row = 0; // byte
        let mut space = None; // byte after the last white space, and its cell
        // `after`: the byte after a letter a row may end with.
        let mut visit = |at: usize, x: f32, w: f32, blank: bool, after: Option<usize>| {
            if !blank && x + w - start > width && at > row {
                let (b, p) = match space {
                    Some((b, p)) if b > row => (b, p),
                    _ => (at, x),
                };
                out.push(b as u32);
                row = b;
                start = p;
            }
            if let Some(a) = after {
                space = Some((a, x + w));
            }
        };
        match &self.stops {
            None => {
                for (i, b) in self.text.bytes().enumerate() {
                    visit(i, i as f32, 1.0, b == b' ', (b == b' ').then_some(i + 1));
                }
            }
            Some(s) => {
                for (i, &(b, x)) in s.iter().enumerate() {
                    let (nb, nx) = s.get(i + 1).copied().unwrap_or((self.text.len() as u32, self.cells));
                    let c = self.text[b as usize..].chars().next().unwrap_or(' ');
                    let blank = c == ' ' || c == '\t';
                    // Rows may also end after a wide letter (Chinese, Japanese, emoji).
                    visit(b as usize, x, nx - x, blank, (blank || char_cells(c) == 2).then_some(nb as usize));
                }
            }
        }
        out
    }
}

/// How many rows each line takes: 0 when folded away, more than 1 when wrapped.
#[derive(Default)]
pub struct Rows {
    /// Empty while every line takes one row.
    pub rows: Vec<u32>,
    /// Rows before each block of lines.
    sums: Vec<u64>,
    lines: usize,
}

const BLOCK: usize = 256;

impl Rows {
    pub fn plain(lines: usize) -> Self {
        Self { lines, ..Default::default() }
    }
    pub fn set_plain(&mut self, lines: usize) {
        *self = Self::plain(lines);
    }
    pub fn is_plain(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn rebuild(&mut self, from_line: usize) {
        self.lines = self.rows.len();
        let b = (from_line / BLOCK).min(self.sums.len().saturating_sub(1));
        self.sums.truncate(b + 1);
        if self.sums.is_empty() {
            self.sums.push(0);
        }
        let b = self.sums.len() - 1;
        let mut sum = self.sums[b];
        for c in self.rows[(b * BLOCK).min(self.rows.len())..].chunks(BLOCK) {
            sum += c.iter().map(|&r| r as u64).sum::<u64>();
            self.sums.push(sum);
        }
    }
    pub fn total(&self) -> usize {
        if self.is_plain() { self.lines } else { *self.sums.last().unwrap_or(&0) as usize }
    }
    pub fn of(&self, line: usize) -> usize {
        if self.is_plain() { 1 } else { self.rows.get(line).copied().unwrap_or(0) as usize }
    }
    /// The first row of a line.
    pub fn row_of(&self, line: usize) -> usize {
        if self.is_plain() {
            return line.min(self.lines);
        }
        let line = line.min(self.rows.len());
        let b = line / BLOCK;
        self.sums[b] as usize + self.rows[b * BLOCK..line].iter().map(|&r| r as usize).sum::<usize>()
    }
    /// The line shown on a row, and which of its rows that is.
    pub fn line_at(&self, row: usize) -> (usize, usize) {
        if self.is_plain() {
            return (row.min(self.lines.saturating_sub(1)), 0);
        }
        let row = row.min(self.total().saturating_sub(1));
        let b = self.sums.partition_point(|&s| s as usize <= row).max(1) - 1;
        let mut left = row - self.sums[b] as usize;
        for (i, &r) in self.rows[b * BLOCK..].iter().enumerate() {
            if left < r as usize {
                return (b * BLOCK + i, left);
            }
            left -= r as usize;
        }
        (self.rows.len().saturating_sub(1), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(t: &str) -> Rc<LineLayout> {
        LineLayout::new(t.into(), 4, CellStyle::new(14.0), 8.0)
    }

    #[test]
    fn positions() {
        let a = l("abc");
        assert_eq!((a.x_of(2), a.byte_near(1.6), a.byte_near(9.0), a.byte_under(1.9)), (2.0, 2, 3, 1));
        let t = l("a\tế漢x");
        assert_eq!(t.x_of(1), 1.0);
        assert_eq!(t.x_of(2), 4.0);
        assert_eq!(t.x_of(5), 5.0);
        // Chinese comes from another font: a square of the size of the letters.
        assert!((t.x_of(8) - 6.75).abs() < 0.1 && (t.cells - 7.75).abs() < 0.1, "{} {}", t.x_of(8), t.cells);
        assert_eq!((t.byte_near(5.4), t.byte_near(6.2)), (5, 8));
        assert_eq!(l("e\u{302}\u{301}x").x_of(5), 1.0);
    }

    #[test]
    fn wrapping() {
        assert_eq!(l("aaa bbb ccc").wraps(8), [8]);
        assert_eq!(l("aaaaaaaaaaaa").wraps(5), [5, 10]);
        assert_eq!(l("aaaa bbbb").wraps(4), [5]);
        assert_eq!(l("việt nam có").wraps(8), [11]);
        assert_eq!(l("漢漢漢漢").wraps(5), [6]);
    }

    #[test]
    fn rows() {
        let rows = (0..1000).map(|i| if i % 3 == 0 { 0 } else { (i % 3) as u32 }).collect();
        let mut r = Rows { rows, ..Default::default() };
        r.rebuild(0);
        assert_eq!(r.total(), 999);
        for row in 0..999 {
            let (line, sub) = r.line_at(row);
            assert_eq!(r.row_of(line) + sub, row);
            assert!(sub < r.of(line));
        }
        r.rows[700] = 5;
        let t = r.total();
        r.rebuild(700);
        assert_eq!(r.total(), t + 5 - (700 % 3));
    }
}
