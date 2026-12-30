use crate::terminal::{MarkKind, Terminal};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{Color as Ansi, CursorShape, NamedColor};
use euklid_paint::cells::CellStyle;
use euklid_paint::{with_page_text, Canvas, Color, Rect};
use std::collections::HashMap;

/// The colours of the terminal: a scheme or the theme's own.
#[derive(Clone, Debug, PartialEq)]
pub struct TermTheme {
    pub background: Color,
    pub foreground: Color,
    pub cursor: Color,
    pub selection: Color,
    pub ansi: [Color; 16],
    pub accent: Color,
    pub success: Color,
    pub failure: Color,
}

impl Default for TermTheme {
    fn default() -> Self {
        let c = |s: &str| Color::hex(s).unwrap();
        Self {
            background: c("#0C0C0C"),
            foreground: c("#CCCCCC"),
            cursor: c("#FFFFFF"),
            selection: c("#44475A"),
            ansi: [
                "#0C0C0C", "#C50F1F", "#13A10E", "#C19C00", "#0037DA", "#881798", "#3A96DD", "#CCCCCC", "#767676", "#E74856", "#16C60C",
                "#F9F1A5", "#3B78FF", "#B4009E", "#61D6D6", "#F2F2F2",
            ]
            .map(c),
            accent: c("#F9AE58"),
            success: c("#13A10E"),
            failure: c("#E74856"),
        }
    }
}

impl TermTheme {
    /// A colour by its number in the emulator's table.
    pub fn index(&self, i: usize) -> Color {
        match i {
            0..=15 => self.ansi[i],
            16..=231 => {
                let n = i - 16;
                let v = |x: usize| if x == 0 { 0 } else { (55 + x * 40) as u8 };
                Color::rgb(v(n / 36), v(n / 6 % 6), v(n % 6))
            }
            232..=255 => {
                let v = (8 + (i - 232) * 10) as u8;
                Color::rgb(v, v, v)
            }
            256 | 267 => self.foreground,
            257 => self.background,
            258 => self.cursor,
            259..=266 => self.ansi[i - 259].mix(self.background, 0.35),
            268 => self.foreground.mix(self.background, 0.35),
            _ => self.foreground,
        }
    }
}

fn luminance(c: Color) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// Text is never fainter than 4.5:1 against what is behind it, as in the original.
fn readable(fg: Color, bg: Color) -> Color {
    if contrast(fg, bg) >= 4.5 {
        return fg;
    }
    let toward = if luminance(bg) < 0.18 { Color::WHITE } else { Color::BLACK };
    (1..=10).map(|i| fg.mix(toward, i as f32 / 10.0)).find(|&c| contrast(c, bg) >= 4.5).unwrap_or(toward)
}

impl Terminal {
    pub fn paint(&mut self, c: &mut Canvas) {
        let theme = self.theme.clone();
        c.set_clip(None);
        c.clear(theme.background);
        let (left, pad) = self.inset();
        let (cw, ch) = (self.cell_w, self.cell_h);
        // Cells begin on whole pixels, so that boxes and blocks join without gaps.
        let edge = move |col: usize| (left + col as f32 * cw).round();
        let cells_at = move |a: usize, b: usize, y: f32, h: f32| Rect::new(edge(a), y, edge(b) - edge(a), h);
        let grid = self.term.grid();
        let offset = grid.display_offset() as i32;
        let columns = grid.columns();
        let mode = *self.term.mode();
        let selection = self.term.selection.as_ref().and_then(|s| s.to_range(&self.term));
        let base = self.style();
        // The glyph stands in the middle of the taller line.
        let ascent = ((ch - self.cell.ascent - self.cell.descent) / 2.0 + self.cell.ascent).round();
        let colors = self.term.colors();
        let color_of = |a: Ansi| -> Color {
            let i = match a {
                Ansi::Spec(r) => return Color::rgb(r.r, r.g, r.b),
                Ansi::Indexed(i) => i as usize,
                Ansi::Named(n) => n as usize,
            };
            colors[i].map_or_else(|| theme.index(i), |r| Color::rgb(r.r, r.g, r.b))
        };
        let mut lifted: HashMap<(Color, Color), Color> = HashMap::new();
        let cursor = grid.cursor.point;
        let cursor_shown = mode.contains(TermMode::SHOW_CURSOR) && !self.blink_off;
        let shape = if self.focused { self.cursor_shape() } else { CursorShape::HollowBlock };
        for row in 0..grid.screen_lines() {
            let line = Line(row as i32 - offset);
            let y = pad + row as f32 * ch;
            if !c.wants(y - ch, y + 2.0 * ch) {
                continue;
            }
            let cells = &grid[line];
            let look = |col: usize, cell: &Cell| -> (Color, Color) {
                let mut fg_ansi = cell.fg;
                if cell.flags.contains(Flags::BOLD) {
                    // Bold text in the bright colours.
                    fg_ansi = match fg_ansi {
                        Ansi::Named(n) if (n as usize) < 8 => Ansi::Indexed(n as u8 + 8),
                        Ansi::Indexed(i) if i < 8 => Ansi::Indexed(i + 8),
                        x => x,
                    };
                }
                let (mut fg, mut bg) = (color_of(fg_ansi), color_of(cell.bg));
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags.contains(Flags::DIM) {
                    fg = fg.mix(bg, 0.4);
                }
                if selection.as_ref().is_some_and(|s| s.contains(Point::new(line, Column(col)))) {
                    bg = theme.selection;
                }
                (fg, bg)
            };
            // Backgrounds first, in runs.
            let mut run = (0usize, theme.background);
            for col in 0..=columns {
                let bg = if col < columns { look(col, &cells[Column(col)]).1 } else { theme.background };
                if col == columns || bg != run.1 {
                    if run.1 != theme.background {
                        c.fill_rect(cells_at(run.0, col, y, ch), run.1);
                    }
                    run = (col, bg);
                }
            }
            for (i, m) in self.matches.iter().enumerate() {
                if m.start().line <= line && m.end().line >= line {
                    let a = if m.start().line == line { m.start().column.0 } else { 0 };
                    let b = if m.end().line == line { m.end().column.0 } else { columns - 1 };
                    let r = cells_at(a, b + 1, y, ch);
                    let col = theme.accent;
                    c.fill_rect(r, Color { a: if i == self.current_match { 140 } else { 60 }, ..col });
                }
            }
            with_page_text(|t| {
                for col in 0..columns {
                    let cell = &cells[Column(col)];
                    if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                        continue;
                    }
                    let plain = cell.c == ' ' || cell.c == '\t' || cell.flags.contains(Flags::HIDDEN);
                    let under = cell.flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT) || cell.hyperlink().is_some();
                    if plain && !under {
                        continue;
                    }
                    let (fg, mut bg) = look(col, cell);
                    let x = left + col as f32 * cw;
                    let wide = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
                    let cell_box = cells_at(col, col + wide, y, ch);
                    let on_cursor = cursor_shown && shape == CursorShape::Block && cursor == Point::new(line, Column(col));
                    let mut fg = fg;
                    if on_cursor {
                        bg = theme.cursor;
                        fg = theme.background;
                        c.fill_rect(cell_box, bg);
                    }
                    let fg = *lifted.entry((fg, bg)).or_insert_with(|| readable(fg, bg));
                    if !plain && !drawing(c, cell.c, cells_at(col, col + 1, y, ch), fg, self.scale) {
                        let style = CellStyle { weight: if cell.flags.contains(Flags::BOLD) { 700 } else { 400 }, italic: cell.flags.contains(Flags::ITALIC), ..base };
                        let mut b = [0u8; 4];
                        match cell.zerowidth() {
                            None => t.draw_cluster(c, cell.c.encode_utf8(&mut b), x, y + ascent, style, fg),
                            Some(z) => {
                                let s: String = std::iter::once(cell.c).chain(z.iter().copied()).collect();
                                t.draw_cluster(c, &s, x, y + ascent, style, fg);
                            }
                        }
                    }
                    if under {
                        let color = cell.underline_color().map_or(fg, color_of);
                        underline(c, cell, cell_box.x, y + ascent, cell_box.w, color, self.scale);
                    }
                }
            });
            if let Some(m) = &self.hover {
                if m.start().line <= line && m.end().line >= line {
                    let a = if m.start().line == line { m.start().column.0 } else { 0 };
                    let b = if m.end().line == line { m.end().column.0 } else { columns - 1 };
                    let s = self.scale.round().max(1.0);
                    c.fill_rect(cells_at(a, b + 1, y + ascent + 2.0 * s, s), theme.foreground);
                }
            }
        }
        // How the command under each prompt ended, as a bar at the left edge.
        for m in &self.marks {
            let row = self.line_of(m.line).0 + offset;
            if row >= 0 && (row as usize) < grid.screen_lines() && m.kind != MarkKind::Open {
                let col = if m.kind == MarkKind::Success { theme.success } else { theme.failure };
                let w = (3.0 * self.scale).round();
                c.fill_rect(Rect::new(w * 0.5, pad + row as f32 * ch + ch * 0.15, w, ch * 0.7), col);
            }
        }
        let row = cursor.line.0 + offset;
        if row < 0 || row as usize >= grid.screen_lines() {
            return;
        }
        let (x, y) = (edge(cursor.column.0), pad + row as f32 * ch);
        if !self.preedit.is_empty() {
            let mut px = x;
            with_page_text(|t| {
                for (_, g) in euklid_paint::cells::clusters(&self.preedit) {
                    let w = euklid_paint::cells::cluster_cells(g).max(1) as f32 * cw;
                    c.fill_rect(Rect::new(px, y, w, ch), theme.selection);
                    t.draw_cluster(c, g, px, y + ascent, base, theme.foreground);
                    c.fill_rect(Rect::new(px, y + ascent + 2.0, w, self.scale.round().max(1.0)), theme.foreground);
                    px += w;
                }
            });
            return;
        }
        if !cursor_shown {
            return;
        }
        let s = self.scale.round().max(1.0);
        let wide = grid[cursor].flags.contains(Flags::WIDE_CHAR);
        let w = edge(cursor.column.0 + if wide { 2 } else { 1 }) - x;
        match shape {
            CursorShape::Block => {
                if grid[cursor].c == ' ' || grid[cursor].flags.contains(Flags::HIDDEN) {
                    c.fill_rect(Rect::new(x, y, w, ch), theme.cursor);
                }
            }
            CursorShape::Beam => c.fill_rect(Rect::new(x, y, 2.0 * s, ch), theme.cursor),
            CursorShape::Underline => c.fill_rect(Rect::new(x, y + ch - 2.0 * s, w, 2.0 * s), theme.cursor),
            CursorShape::HollowBlock => c.stroke_rect(Rect::new(x, y, w, ch), s, theme.cursor),
            CursorShape::Hidden => {}
        }
    }

    /// The box of the cursor, where an input method shows its window.
    pub fn cursor_rect(&self) -> Rect {
        let g = self.term.grid();
        let p = g.cursor.point;
        let (left, pad) = self.inset();
        Rect::new(left + p.column.0 as f32 * self.cell_w, pad + (p.line.0 + g.display_offset() as i32) as f32 * self.cell_h, self.cell_w, self.cell_h)
    }
    pub fn line_height(&self) -> f32 {
        self.cell_h
    }
    pub fn foreground(&self) -> Color {
        let i = NamedColor::Foreground as usize;
        self.term.colors()[i].map_or(self.theme.foreground, |r| Color::rgb(r.r, r.g, r.b))
    }
    pub fn background(&self) -> Color {
        let i = NamedColor::Background as usize;
        self.term.colors()[i].map_or(self.theme.background, |r| Color::rgb(r.r, r.g, r.b))
    }
}

fn underline(c: &mut Canvas, cell: &Cell, x: f32, base: f32, w: f32, color: Color, scale: f32) {
    let s = scale.round().max(1.0);
    let y = (base + 2.0 * s).round();
    let f = cell.flags;
    if f.contains(Flags::STRIKEOUT) {
        c.fill_rect(Rect::new(x, (base - 4.0 * scale).round(), w, s), color);
    }
    if f.contains(Flags::DOUBLE_UNDERLINE) {
        c.fill_rect(Rect::new(x, y - s, w, s), color);
        c.fill_rect(Rect::new(x, y + s, w, s), color);
    } else if f.contains(Flags::UNDERCURL) {
        let mut i = 0.0;
        while i < w {
            let up = ((x + i) / (2.0 * s)) as i64 % 2 == 0;
            c.fill_rect(Rect::new(x + i, if up { y } else { y + s }, s, s), color);
            i += s;
        }
    } else if f.intersects(Flags::DOTTED_UNDERLINE | Flags::DASHED_UNDERLINE) {
        let on = if f.contains(Flags::DOTTED_UNDERLINE) { s } else { 3.0 * s };
        let mut i = 0.0;
        while i < w {
            c.fill_rect(Rect::new(x + i, y, on.min(w - i), s), color);
            i += on * 2.0;
        }
    } else if f.contains(Flags::UNDERLINE) {
        c.fill_rect(Rect::new(x, y, w, s), color);
    } else if cell.hyperlink().is_some() {
        // A link: faint dots until the mouse is on it.
        let mut i = 0.0;
        while i < w {
            c.fill_rect(Rect::new(x + i, y, s, s), Color { a: 140, ..color });
            i += 3.0 * s;
        }
    }
}

/// Boxes, blocks, shades and Powerline shapes are drawn, so that they join up whatever the font.
fn drawing(c: &mut Canvas, ch: char, r: Rect, color: Color, scale: f32) -> bool {
    use euklid_paint::tiny_skia::{PathBuilder, Stroke};
    let n = ch as u32;
    let thin = (scale * 1.0).round().max(1.0);
    let thick = thin * 2.0;
    let (cx, cy) = ((r.x + r.w / 2.0 - thin / 2.0).round(), (r.y + r.h / 2.0 - thin / 2.0).round());
    // Left, right, up, down: 0 none, 1 light, 2 heavy, 3 double.
    let arms = |c: &mut Canvas, a: [u8; 4]| {
        let width = |k: u8| if k == 2 { thick } else { thin };
        let gap = (thin * 1.5).round().max(thin + 1.0);
        let dv = a[2] == 3 || a[3] == 3;
        let dh = a[0] == 3 || a[1] == 3;
        for (i, &k) in a.iter().enumerate() {
            if k == 0 {
                continue;
            }
            let w = width(k);
            let offs: &[f32] = if k == 3 { &[-1.0, 1.0] } else { &[0.0] };
            for &o in offs {
                let d = o * gap;
                // Each arm reaches the middle, or the double line it meets.
                let meet = if i < 2 { if dv { gap } else { 0.0 } } else if dh { gap } else { 0.0 };
                match i {
                    0 => c.fill_rect(Rect::new(r.x, cy + d, cx + thin + meet - r.x, w), color),
                    1 => c.fill_rect(Rect::new(cx - meet, cy + d, r.right() - cx + meet, w), color),
                    2 => c.fill_rect(Rect::new(cx + d, r.y, w, cy + thin + meet - r.y), color),
                    _ => c.fill_rect(Rect::new(cx + d, cy - meet, w, r.bottom() - cy + meet), color),
                }
            }
        }
    };
    match n {
        0x2500..=0x254B | 0x2550..=0x256C | 0x2574..=0x257F => {
            if (0x2504..=0x250B).contains(&n) {
                // Dashed lines.
                let parts = if n < 0x2508 { 3.0 } else { 4.0 };
                let w = if n % 2 == 1 { thick } else { thin };
                let across = n % 4 < 2;
                let len = if across { r.w } else { r.h } / parts;
                for i in 0..parts as i32 {
                    let o = (i as f32 * len + len * 0.2).round();
                    let l = (len * 0.6).round();
                    c.fill_rect(if across { Rect::new(r.x + o, cy, l, w) } else { Rect::new(cx, r.y + o, w, l) }, color);
                }
                return true;
            }
            let Some(a) = box_arms(n) else { return false };
            arms(c, a);
        }
        0x256D..=0x2570 => {
            let mut p = PathBuilder::new();
            let (mx, my) = (cx + thin / 2.0, cy + thin / 2.0);
            let rad = (r.w / 2.0).min(r.h / 2.0);
            let (dx, dy) = match n {
                0x256D => (1.0, 1.0),
                0x256E => (-1.0, 1.0),
                0x256F => (-1.0, -1.0),
                _ => (1.0, -1.0),
            };
            p.move_to(if dx > 0.0 { r.right() } else { r.x }, my);
            p.line_to(mx + dx * rad, my);
            p.quad_to(mx, my, mx, my + dy * rad);
            p.line_to(mx, if dy > 0.0 { r.bottom() } else { r.y });
            if let Some(p) = p.finish() {
                c.stroke_path(&p, color, &Stroke { width: thin, ..Default::default() });
            }
        }
        0x2571..=0x2573 => {
            if n != 0x2572 {
                c.line(r.right(), r.y, r.x, r.bottom(), thin, color);
            }
            if n != 0x2571 {
                c.line(r.x, r.y, r.right(), r.bottom(), thin, color);
            }
        }
        0x2580 => c.fill_rect(Rect::new(r.x, r.y, r.w, (r.h / 2.0).round()), color),
        0x2581..=0x2588 => {
            let h = (r.h * (n - 0x2580) as f32 / 8.0).round();
            c.fill_rect(Rect::new(r.x, r.bottom() - h, r.w, h), color);
        }
        0x2589..=0x258F => c.fill_rect(Rect::new(r.x, r.y, (r.w * (0x2590 - n) as f32 / 8.0).round(), r.h), color),
        0x2590 => c.fill_rect(Rect::new(r.x + (r.w / 2.0).round(), r.y, r.w - (r.w / 2.0).round(), r.h), color),
        0x2591..=0x2593 => c.fill_rect(r, Color { a: [64, 128, 192][n as usize - 0x2591], ..color }),
        0x2594 => c.fill_rect(Rect::new(r.x, r.y, r.w, (r.h / 8.0).round()), color),
        0x2595 => c.fill_rect(Rect::new(r.right() - (r.w / 8.0).round(), r.y, (r.w / 8.0).round(), r.h), color),
        0x2596..=0x259F => {
            // Quarters: upper left 1, upper right 2, lower left 4, lower right 8.
            let q = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][n as usize - 0x2596];
            let (hw, hh) = ((r.w / 2.0).round(), (r.h / 2.0).round());
            for (bit, x, y, w, h) in [(1, 0.0, 0.0, hw, hh), (2, hw, 0.0, r.w - hw, hh), (4, 0.0, hh, hw, r.h - hh), (8, hw, hh, r.w - hw, r.h - hh)] {
                if q & bit != 0 {
                    c.fill_rect(Rect::new(r.x + x, r.y + y, w, h), color);
                }
            }
        }
        0xE0B0..=0xE0B3 => {
            let mut p = PathBuilder::new();
            let (a, b) = if n < 0xE0B2 { (r.x, r.right()) } else { (r.right(), r.x) };
            p.move_to(a, r.y);
            p.line_to(b, r.y + r.h / 2.0);
            p.line_to(a, r.bottom());
            if n.is_multiple_of(2) {
                p.close();
            }
            if let Some(p) = p.finish() {
                if n.is_multiple_of(2) { c.fill_path(&p, color) } else { c.stroke_path(&p, color, &Stroke { width: thin, ..Default::default() }) }
            }
        }
        _ => return false,
    }
    true
}

/// The arms (left, right, up, down) of the box-drawing characters: 1 light, 2 heavy, 3 double.
fn box_arms(n: u32) -> Option<[u8; 4]> {
    Some(match n {
        0x2500 => [1, 1, 0, 0],
        0x2501 => [2, 2, 0, 0],
        0x2502 => [0, 0, 1, 1],
        0x2503 => [0, 0, 2, 2],
        // Corners: horizontal weight in bit 0, vertical in bit 1.
        0x250C..=0x251B => {
            let k = (n - 0x250C) % 4;
            let (h, v) = (1 + (k & 1) as u8, 1 + (k >> 1) as u8);
            match (n - 0x250C) / 4 {
                0 => [0, h, 0, v],
                1 => [h, 0, 0, v],
                2 => [0, h, v, 0],
                _ => [h, 0, v, 0],
            }
        }
        0x251C..=0x252B => {
            let (h, u, d) = [(1, 1, 1), (2, 1, 1), (1, 2, 1), (1, 1, 2), (1, 2, 2), (2, 2, 1), (2, 1, 2), (2, 2, 2)][(n - 0x251C) as usize % 8];
            if n < 0x2524 { [0, h, u, d] } else { [h, 0, u, d] }
        }
        0x252C..=0x253B => {
            let (l, r, v) = [(1, 1, 1), (2, 1, 1), (1, 2, 1), (2, 2, 1), (1, 1, 2), (2, 1, 2), (1, 2, 2), (2, 2, 2)][(n - 0x252C) as usize % 8];
            if n < 0x2534 { [l, r, 0, v] } else { [l, r, v, 0] }
        }
        0x253C..=0x254B => [
            [1, 1, 1, 1], [2, 1, 1, 1], [1, 2, 1, 1], [2, 2, 1, 1], [1, 1, 2, 1], [1, 1, 1, 2], [1, 1, 2, 2], [2, 1, 2, 1],
            [1, 2, 2, 1], [2, 1, 1, 2], [1, 2, 1, 2], [2, 2, 2, 1], [2, 2, 1, 2], [2, 1, 2, 2], [1, 2, 2, 2], [2, 2, 2, 2],
        ][(n - 0x253C) as usize],
        0x2550 => [3, 3, 0, 0],
        0x2551 => [0, 0, 3, 3],
        0x2552..=0x255D => {
            let (h, v) = [(3, 1), (1, 3), (3, 3)][(n - 0x2552) as usize % 3];
            match (n - 0x2552) / 3 {
                0 => [0, h, 0, v],
                1 => [h, 0, 0, v],
                2 => [0, h, v, 0],
                _ => [h, 0, v, 0],
            }
        }
        0x255E..=0x256C => {
            let (h, v) = [(3, 1), (1, 3), (3, 3)][(n - 0x255E) as usize % 3];
            match (n - 0x255E) / 3 {
                0 => [0, h, v, v],
                1 => [h, 0, v, v],
                2 => [h, h, 0, v],
                3 => [h, h, v, 0],
                _ => [h, h, v, v],
            }
        }
        0x2574 => [1, 0, 0, 0],
        0x2575 => [0, 0, 1, 0],
        0x2576 => [0, 1, 0, 0],
        0x2577 => [0, 0, 0, 1],
        0x2578 => [2, 0, 0, 0],
        0x2579 => [0, 0, 2, 0],
        0x257A => [0, 2, 0, 0],
        0x257B => [0, 0, 0, 2],
        0x257C => [1, 2, 0, 0],
        0x257D => [0, 0, 1, 2],
        0x257E => [2, 1, 0, 0],
        0x257F => [0, 0, 2, 1],
        _ => return None,
    })
}
