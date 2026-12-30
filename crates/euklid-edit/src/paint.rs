use crate::brackets::Pair;
use crate::layout::LineLayout;
use crate::view::{DiffMark, View};
use crate::ChangeKind;
use euklid_core::line_commands::TextView;
use euklid_paint::cells::{clusters, control_picture, CellStyle};
use euklid_paint::tiny_skia::{PathBuilder, Stroke};
use euklid_paint::{with_text, Canvas, Color, Rect};
use euklid_syntax::{Class, Token};
use std::rc::Rc;

/// The colours of an editor, from the theme file's `editor`, `syntax` and `diff` parts.
#[derive(Clone, Debug)]
pub struct EditorTheme {
    pub background: Color,
    pub foreground: Color,
    pub gutter: Color,
    pub line_number: Color,
    pub line_number_active: Color,
    pub current_line: Color,
    pub selection: Color,
    pub caret: Color,
    pub indent_guide: Color,
    pub fold_marker: Color,
    pub whitespace: Color,
    pub ruler: Color,
    pub bookmark: Color,
    pub accent: Color,
    pub error: Color,
    pub added: Color,
    pub changed: Color,
    pub removed: Color,
    pub added_line: Color,
    pub changed_line: Color,
    pub removed_line: Color,
    pub gap_line: Color,
    pub syntax: [Color; Class::COUNT],
}

impl Default for EditorTheme {
    fn default() -> Self {
        let g = |v| Color::rgb(v, v, v);
        Self {
            background: g(255),
            foreground: g(20),
            gutter: g(250),
            line_number: g(140),
            line_number_active: g(60),
            current_line: g(244),
            selection: Color::rgb(190, 215, 250),
            caret: g(0),
            indent_guide: g(220),
            fold_marker: g(120),
            whitespace: g(190),
            ruler: g(220),
            bookmark: Color::rgb(30, 120, 200),
            accent: Color::rgb(200, 120, 0),
            error: Color::rgb(200, 0, 0),
            added: Color::rgb(0, 150, 0),
            changed: Color::rgb(200, 150, 0),
            removed: Color::rgb(200, 0, 0),
            added_line: Color::rgb(225, 245, 225),
            changed_line: Color::rgb(250, 240, 210),
            removed_line: Color::rgb(250, 225, 225),
            gap_line: g(238),
            syntax: [g(20); Class::COUNT],
        }
    }
}

impl View {
    /// Paints the whole view, carets excepted.
    pub fn paint(&mut self, c: &mut Canvas) {
        self.sync();
        let theme = self.theme.clone();
        c.set_clip(None);
        c.clear(theme.background);
        let gutter = self.gutter();
        let gw = gutter.width();
        let h = self.height as f32;
        if theme.gutter != theme.background {
            c.fill_rect(Rect::new(0.0, 0.0, gw, h), theme.gutter);
        }
        let tx = self.text_x();
        let cw = self.cell.width;
        let lh = self.line_height;
        let style = self.cell_style();
        let doc = self.doc.clone();
        let (caret_line, line_count) = {
            let d = doc.borrow();
            (d.buffer().line_at(self.main_selection().caret), d.buffer().line_count())
        };
        let brackets = self.brackets();
        let occurrence = self.occurrence_word();
        let text_clip = Rect::new(gw, 0.0, self.width as f32 - gw, h);

        for &r in &self.options.rulers {
            let x = (tx + r as f32 * cw - self.scroll_x).round();
            if x > gw {
                c.fill_rect(Rect::new(x, 0.0, self.px(1.0).max(1.0), h), theme.ruler);
            }
        }

        let first_row = (self.scroll_y / lh as f64) as usize;
        let (mut line, mut sub) = self.rows.line_at(first_row);
        // Rows are 22.5 pixels high at 125 %, say: each begins and ends on a whole one.
        let mut at = (self.rows.row_of(line) as f64 * lh as f64 - self.scroll_y) as f32;
        at += sub as f32 * lh;
        let mut toks: Vec<Token> = vec![];
        let bottom = self.rows.line_at(first_row + (h / lh) as usize + 1).0;
        doc.borrow_mut().lex_to(bottom + 1, crate::document::SLICE);
        while at < h && line < line_count {
            if self.rows.of(line) == 0 {
                line += 1;
                continue;
            }
            // Letters can stand out into the rows around theirs.
            let rows = self.rows.of(line) - sub;
            if !(line == caret_line && self.preedit.is_some()) && !c.wants(at - lh, at + (rows + 1) as f32 * lh) {
                (0..rows).for_each(|_| at += lh);
                line += 1;
                sub = 0;
                continue;
            }
            let start = doc.borrow().buffer().line_start(line);
            let end = doc.borrow().buffer().line_end(line);
            let mut layout = self.line(line);
            self.widest = self.widest.max(layout.cells.min(1e7));
            doc.borrow_mut().tokens(line, &layout.text, &mut toks);
            // The text being composed is painted as if it were in the line already.
            let mut compose = None;
            if let (Some((t, _)), true) = (self.preedit.clone(), line == caret_line) {
                let at = self.main_selection().caret - start;
                let text = format!("{}{}{}", &layout.text[..at], t, &layout.text[at..]);
                let n = t.len() as u32;
                for k in &mut toks {
                    if k.start as usize >= at {
                        k.start += n;
                    }
                    if k.end as usize > at {
                        k.end += n;
                    }
                }
                layout = LineLayout::new(text, self.indentation().0, style, cw);
                compose = Some((at, at + t.len()));
            }
            let mut starts = vec![0u32];
            if self.options.word_wrap {
                starts.extend(layout.wraps(self.cells_across()));
            }
            let active = line == caret_line;
            let y = at.round();
            let rh = (at + lh).round() - y;
            if let Some(d) = &self.diff {
                let color = match d.marks.get(line) {
                    Some(DiffMark::Added) => Some(theme.added_line),
                    Some(DiffMark::Removed) => Some(theme.removed_line),
                    Some(DiffMark::Changed) => Some(theme.changed_line),
                    Some(DiffMark::Gap) => Some(theme.gap_line),
                    _ => None,
                };
                if let Some(color) = color {
                    let x = gw + self.px(6.0);
                    c.fill_rect(Rect::new(x, y, self.width as f32 - x, rh), color);
                }
            }
            if sub == 0 {
                self.paint_gutter(c, line, (y, rh), active && self.diff.is_none(), gutter, &theme);
            }
            if active && self.focused && self.diff.is_none() {
                let top = (at - sub as f32 * lh).round();
                let tall = (at + (starts.len() - sub) as f32 * lh).round() - top;
                c.fill_rect(Rect::new(tx.round(), top.max(0.0), self.width as f32 - tx.round(), tall - (top.max(0.0) - top)), theme.current_line);
                for &r in &self.options.rulers {
                    let x = (tx + r as f32 * cw - self.scroll_x).round();
                    if x > gw {
                        c.fill_rect(Rect::new(x, top, self.px(1.0).max(1.0), tall), theme.ruler);
                    }
                }
            }
            c.set_clip(Some(text_clip));
            for r in sub..starts.len() {
                let y = at.round();
                let rh = (at + lh).round() - y;
                if y >= h {
                    break;
                }
                let a = starts[r] as usize;
                let b = starts.get(r + 1).map_or(layout.text.len(), |&n| n as usize);
                let last = r + 1 == starts.len();
                let x0 = tx - self.scroll_x - layout.x_of(a) * cw;
                let row = Row { layout: &layout, a, b, x0, y, h: rh, start, end, last, line };
                self.paint_row_back(c, &row, brackets, occurrence.as_deref(), &theme);
                if r == 0 {
                    self.paint_guides(c, &row, brackets, &theme);
                }
                self.paint_text(c, &row, &toks, brackets, style, &theme);
                self.paint_current_match(c, &row, &theme);
                if let Some((p, q)) = compose {
                    let (p, q) = (p.clamp(a, b), q.clamp(a, b));
                    if q > p {
                        let (xa, xb) = (x0 + layout.x_of(p) * cw, x0 + layout.x_of(q) * cw);
                        c.fill_rect(Rect::new(xa, y + self.ascent + self.px(2.0), xb - xa, self.px(1.0).max(1.0)), theme.foreground);
                    }
                }
                if last && self.is_folded(line) {
                    // What is folded away, as a little box.
                    let x = x0 + layout.cells * cw + cw;
                    let r = Rect::new(x.round(), y + lh * 0.25, cw * 3.0, lh * 0.5);
                    c.stroke_round_rect(r, self.px(3.0), self.px(1.0), theme.fold_marker);
                    for i in 0..3 {
                        c.fill_rect(Rect::new((x + cw * (0.65 + i as f32 * 0.75)).round(), (y + lh * 0.5).round() - 1.0, self.px(2.0), self.px(2.0)), theme.fold_marker);
                    }
                }
                at += lh;
            }
            c.set_clip(None);
            line += 1;
            sub = 0;
        }
    }

    fn paint_gutter(&self, c: &mut Canvas, line: usize, (y, lh): (f32, f32), active: bool, g: crate::view::Gutter, theme: &EditorTheme) {
        let style = self.number_style();
        let number = match &self.diff {
            Some(d) => d.numbers.get(line).copied().unwrap_or(0) as usize,
            None => line + 1,
        };
        if number == 0 {
            return;
        }
        let number = number.to_string();
        let color = if active { theme.line_number_active } else { theme.line_number };
        with_text(|t| {
            let w = t.char_width(euklid_paint::FontKind::Code, style.size, 400);
            t.draw_ascii(c, number.as_bytes(), g.numbers - self.px(3.0) - w * number.len() as f32, y + self.ascent, w, style, color);
        });
        let d = self.doc.borrow();
        if g.bookmarks > 0.0 && d.has_bookmark(line) {
            let s = self.px(12.0);
            let (x, t) = (g.numbers + (g.bookmarks - s) / 2.0, y + (lh - s) / 2.0);
            let mut p = PathBuilder::new();
            p.move_to(x + s * 0.25, t + s * 0.12);
            p.line_to(x + s * 0.75, t + s * 0.12);
            p.line_to(x + s * 0.75, t + s * 0.88);
            p.line_to(x + s * 0.5, t + s * 0.68);
            p.line_to(x + s * 0.25, t + s * 0.88);
            p.close();
            if let Some(p) = p.finish() {
                c.fill_path(&p, theme.bookmark);
            }
        }
        let folded = self.is_folded(line);
        if folded || (self.gutter_hover && d.fold_end(line).is_some()) {
            let s = self.scale;
            let (x, t) = (g.numbers + g.bookmarks + (g.folds - 10.0 * s) / 2.0, y + (lh - 10.0 * s) / 2.0);
            let pts = if folded { [(3.5, 2.0), (6.5, 5.0), (3.5, 8.0)] } else { [(2.0, 3.5), (5.0, 6.5), (8.0, 3.5)] };
            let mut p = PathBuilder::new();
            p.move_to(x + pts[0].0 * s, t + pts[0].1 * s);
            p.line_to(x + pts[1].0 * s, t + pts[1].1 * s);
            p.line_to(x + pts[2].0 * s, t + pts[2].1 * s);
            if let Some(p) = p.finish() {
                c.stroke_path(&p, theme.fold_marker, &Stroke { width: 1.25 * s, ..Default::default() });
            }
        }
        let mark = match self.diff.as_ref().and_then(|d| d.marks.get(line)) {
            Some(DiffMark::Added) => Some(ChangeKind::Added),
            Some(DiffMark::Removed) => Some(ChangeKind::Removed),
            Some(DiffMark::Changed) => Some(ChangeKind::Changed),
            _ => d.change_mark(line),
        };
        if let Some(k) = mark {
            let color = match k {
                ChangeKind::Added => theme.added,
                ChangeKind::Changed => theme.changed,
                ChangeKind::Removed => theme.removed,
            };
            c.fill_rect(Rect::new(g.width() - g.changes, y, g.changes, lh), color);
        }
    }

    /// A whole word that is selected: its other places are marked.
    fn occurrence_word(&self) -> Option<String> {
        let s = self.main_selection();
        if self.sels.len() != 1 || s.end() - s.start() < 2 || s.end() - s.start() > 120 {
            return None;
        }
        let d = self.doc.borrow();
        let b = d.buffer();
        if b.line_at(s.start()) != b.line_at(s.end()) || crate::view::word_at(b, b.next_char(s.start())) != (s.start(), s.end()) {
            return None;
        }
        let t = b.text(s.start(), s.end());
        t.chars().all(|c| c.is_alphanumeric() || c == '_').then_some(t)
    }

    fn paint_row_back(&self, c: &mut Canvas, r: &Row, brackets: Option<Pair>, word: Option<&str>, theme: &EditorTheme) {
        let (cw, lh) = (self.cell.width, r.h);
        let x = |at: usize| r.x0 + r.layout.x_of(at) * cw;
        let mark = |c: &mut Canvas, a: usize, b: usize, (inside, edge): (u8, u8)| {
            let rect = Rect::new(x(a), r.y + self.px(1.0), x(b) - x(a), lh - self.px(2.0));
            c.fill_round_rect(rect, self.px(2.0), Color { a: inside, ..theme.accent });
            c.stroke_round_rect(rect, self.px(2.0), 1.0, Color { a: edge, ..theme.accent });
        };
        if let Some(w) = word {
            let text = &r.layout.text;
            let own = self.main_selection().start();
            for (i, m) in text.match_indices(w) {
                let ok = |ch: Option<char>| !ch.is_some_and(|c| c.is_alphanumeric() || c == '_');
                if i >= r.a && i < r.b && r.start + i != own && ok(text[..i].chars().next_back()) && ok(text[i + m.len()..].chars().next()) {
                    mark(c, i, i + m.len(), (28, 90));
                }
            }
        }
        if let Some(s) = self.scope.as_ref().filter(|s| s.start < r.start + r.b && s.end > r.start + r.a) {
            let (a, b) = (x(s.start.saturating_sub(r.start).clamp(r.a, r.b)), x(s.end.saturating_sub(r.start).clamp(r.a, r.b)));
            c.fill_rect(Rect::new(a, r.y, b - a, lh), Color { a: 28, ..theme.accent });
        }
        if !self.highlights.is_empty() {
            let from = self.highlights.partition_point(|h| h.end <= r.start + r.a);
            for h in &self.highlights[from..] {
                if h.start > r.start + r.b {
                    break;
                }
                let (a, b) = (h.start.saturating_sub(r.start).clamp(r.a, r.b), h.end.saturating_sub(r.start).clamp(r.a, r.b));
                if b > a {
                    mark(c, a, b, (60, 150));
                }
            }
        }
        for s in &self.sels {
            if s.is_empty() || s.start() > r.start + r.b || s.end() < r.start + r.a {
                continue;
            }
            let a = s.start().max(r.start + r.a) - r.start;
            let b = s.end().min(r.start + r.b) - r.start;
            let (xa, mut xb) = (x(a), x(b));
            if s.end() > r.end && r.last && s.start() <= r.end {
                xb += cw; // the line break
            }
            if xb > xa {
                c.fill_rect(Rect::new(xa.round(), r.y, xb.round() - xa.round(), lh), theme.selection);
            }
        }
        if let Some(Pair { at, other: Some(other), .. }) = brackets {
            for p in [at, other] {
                if p >= r.start + r.a && p < r.start + r.b {
                    let i = p - r.start;
                    c.fill_rect(Rect::new(x(i), r.y, cw, lh), theme.selection);
                }
            }
        }
    }

    /// Thin lines down the levels of indentation; a blank line takes them from its neighbours.
    fn paint_guides(&mut self, c: &mut Canvas, r: &Row, brackets: Option<Pair>, theme: &EditorTheme) {
        let unit = self.indentation().0;
        let cells = |l: &LineLayout| {
            let t = l.text.trim_start_matches([' ', '\t']);
            (!t.is_empty()).then(|| l.x_of(l.text.len() - t.len()) as usize)
        };
        let own = cells(r.layout);
        let depth = own.unwrap_or_else(|| {
            let count = self.doc.borrow().buffer().line_count();
            let up = (r.line.saturating_sub(40)..r.line).rev().find_map(|l| cells(&self.line(l))).unwrap_or(0);
            let down = (r.line + 1..(r.line + 40).min(count)).find_map(|l| cells(&self.line(l))).unwrap_or(0);
            up.max(down)
        });
        // The one between two brackets stands out.
        let lit = brackets.filter(|b| b.spans(r.start, r.end)).and_then(|b| b.guide);
        let mut k = unit;
        while k < depth {
            let x = (r.x0 + k as f32 * self.cell.width).round();
            let color = if lit == Some(k) { theme.accent } else { theme.indent_guide };
            if lit == Some(k) {
                c.fill_rect(Rect::new(x, r.y, 1.0, r.h), theme.selection);
            }
            let mut y = r.y;
            // Dotted, on every other pixel, as Scintilla draws them.
            while y < r.y + r.h {
                if (y as i64 + self.scroll_y as i64) % 2 == 0 {
                    c.fill_rect(Rect::new(x, y, 1.0, 1.0), color);
                }
                y += 1.0;
            }
            k += unit;
        }
    }

    fn paint_text(&self, c: &mut Canvas, r: &Row, toks: &[Token], brackets: Option<Pair>, style: CellStyle, theme: &EditorTheme) {
        let cw = self.cell.width;
        let l = r.layout;
        let base = r.y + self.ascent;
        // Only what is on screen.
        let left = (-r.x0 - cw * 40.0) / cw;
        let right = (self.width as f32 - r.x0) / cw + 1.0;
        let mut a = l.byte_under(left.max(0.0)).max(r.a);
        let b = if l.cells <= right { r.b } else { l.byte_under(right).min(r.b) };
        while !l.text.is_char_boundary(a) {
            a -= 1;
        }
        if a >= b {
            self.paint_marks(c, r, a, b, theme);
            return;
        }
        let mut k = toks.partition_point(|t| t.end as usize <= a);
        let mut at = a;
        let bracket = |p: usize| match brackets {
            Some(b) if r.start + p == b.at || Some(r.start + p) == b.other => Some(if b.other.is_some() { theme.accent } else { theme.error }),
            _ => None,
        };
        let marked = brackets.map_or([None; 2], |b| [b.at.checked_sub(r.start), b.other.and_then(|o| o.checked_sub(r.start))]);
        with_text(|t| {
            while at < b {
                let (end, class) = match toks.get(k) {
                    Some(tok) if (tok.start as usize) <= at => (tok.end as usize, tok.class),
                    Some(tok) => (tok.start as usize, Class::Text),
                    None => (b, Class::Text),
                };
                let mut end = end.min(b);
                while !l.text.is_char_boundary(end) {
                    end += 1;
                }
                let color = theme.syntax[class as usize];
                if l.is_ascii() {
                    t.draw_ascii(c, &l.text.as_bytes()[at..end], r.x0 + at as f32 * cw, base, cw, style, color);
                    for p in marked.into_iter().flatten().filter(|p| (at..end).contains(p)) {
                        t.draw_ascii(c, &l.text.as_bytes()[p..p + 1], r.x0 + p as f32 * cw, base, cw, style, bracket(p).unwrap_or(color));
                    }
                } else {
                    for (o, g) in clusters(&l.text[at..end]) {
                        let first = g.chars().next().unwrap_or(' ');
                        if first == ' ' || first == '\t' {
                            continue;
                        }
                        let x = r.x0 + l.x_of(at + o) * cw;
                        if let Some(p) = control_picture(first) {
                            let mut buf = [0u8; 4];
                            t.draw_cluster(c, p.encode_utf8(&mut buf), x, base, style, theme.whitespace);
                            continue;
                        }
                        t.draw_cluster(c, g, x, base, style, bracket(at + o).unwrap_or(color));
                    }
                }
                at = end;
                if toks.get(k).is_some_and(|t| t.end as usize <= at) {
                    k += 1;
                }
            }
        });
        self.paint_marks(c, r, a, b, theme);
    }

    /// Spaces as dots, tabs as arrows, and the kind of line break, when they are to be seen.
    /// The found place that is also the selection: over the text, because the selection would cover it.
    fn paint_current_match(&self, c: &mut Canvas, r: &Row, theme: &EditorTheme) {
        let s = self.main_selection();
        let (from, to) = (s.start(), s.end());
        if from == to || from > r.start + r.b || to < r.start + r.a || self.highlights.binary_search_by_key(&(from, to), |h| (h.start, h.end)).is_err() {
            return;
        }
        let x = |at: usize| (r.x0 + r.layout.x_of(at.saturating_sub(r.start).clamp(r.a, r.b)) * self.cell.width).round();
        let rect = Rect::new(x(from), r.y + self.px(1.0), x(to) - x(from), r.h - self.px(1.0));
        if rect.w > 0.0 {
            c.fill_rect(rect, Color { a: 60, ..theme.accent });
            c.stroke_rect(rect, self.px(1.0).round().max(1.0), theme.accent);
        }
    }

    fn paint_marks(&self, c: &mut Canvas, r: &Row, a: usize, b: usize, theme: &EditorTheme) {
        let cw = self.cell.width;
        let mid = (r.y + r.h * 0.55).round();
        if self.options.show_whitespace {
            for (i, ch) in r.layout.text.as_bytes()[a..b].iter().enumerate() {
                let x = r.x0 + r.layout.x_of(a + i) * cw;
                match ch {
                    b' ' => {
                        let s = self.px(1.5).max(1.0);
                        c.fill_rect(Rect::new((x + cw / 2.0 - s / 2.0).round(), mid, s, s), theme.whitespace);
                    }
                    b'\t' => {
                        let e = r.x0 + r.layout.x_of(a + i + 1) * cw - self.px(3.0);
                        let s = self.px(3.0);
                        c.line(x + self.px(2.0), mid + 0.5, e, mid + 0.5, self.scale, theme.whitespace);
                        c.line(e - s, mid + 0.5 - s, e, mid + 0.5, self.scale, theme.whitespace);
                        c.line(e - s, mid + 0.5 + s, e, mid + 0.5, self.scale, theme.whitespace);
                    }
                    _ => {}
                }
            }
        }
        if self.options.show_line_endings && r.last {
            let d = self.doc.borrow();
            let name = match (d.buffer().byte(r.end), d.buffer().byte(r.end + 1)) {
                (Some(b'\r'), Some(b'\n')) => "CRLF",
                (Some(b'\r'), _) => "CR",
                (Some(b'\n'), _) => "LF",
                _ => return,
            };
            let small = CellStyle::new(self.cell_style().size * 0.7);
            let x = r.x0 + r.layout.cells * cw + self.px(3.0);
            with_text(|t| {
                let w = t.char_width(euklid_paint::FontKind::Code, small.size, 400);
                c.stroke_round_rect(Rect::new(x, r.y + r.h * 0.2, w * name.len() as f32 + self.px(4.0), r.h * 0.6), self.px(2.0), 1.0, theme.whitespace);
                t.draw_ascii(c, name.as_bytes(), x + self.px(2.0), r.y + r.h * 0.68, w, small, theme.whitespace);
            });
        }
    }
}

/// One row on screen: bytes `a..b` of a line whose text begins at `start` in the document.
struct Row<'a> {
    layout: &'a Rc<LineLayout>,
    a: usize,
    b: usize,
    /// Where the line's first cell would be.
    x0: f32,
    y: f32,
    h: f32,
    start: usize,
    end: usize,
    last: bool,
    line: usize,
}
