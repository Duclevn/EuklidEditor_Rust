//! The Markdown in the documentation of an API, set as Swagger UI's page sets it: as a browser does, but for tables and
//! code.
use super::*;

/// The size of a heading, against that of the letters around the text, and the room above and below, against its own.
const HEADS: [(f32, f32); 6] = [(2.0, 0.67), (1.5, 0.83), (1.17, 1.0), (1.0, 1.33), (0.83, 1.67), (0.67, 2.33)];

/// The sizes of letters in a description. The page's rules give each place its own.
#[derive(Clone, Copy)]
pub(in crate::page) struct Tone {
    /// Of paragraphs.
    text: f32,
    /// Of lists and tables.
    list: f32,
    /// Of what is around the text: headings and most margins go by it.
    around: f32,
    /// Headings of the fourth and of the fifth level where the page has a rule for them: size, room above and below.
    small: [Option<(f32, f32, f32)>; 2],
    /// In letters of one width, bold.
    fixed: bool,
    /// The first and the last paragraph keep the room outside of them, for which the caller leaves a line's height.
    apart: bool,
}
const fn tone(text: f32, list: f32, around: f32, small: [Option<(f32, f32, f32)>; 2], apart: bool) -> Tone {
    Tone { text, list, around, small, fixed: false, apart }
}
const FOURTH: [Option<(f32, f32, f32)>; 2] = [Some((12.0, 0.0, 5.0)), None];
const BOTH: [Option<(f32, f32, f32)>; 2] = [Some((12.0, 10.0, 5.0)); 2];
impl Tone {
    pub(in crate::page) const INFO: Tone = tone(14.0, 14.0, 16.0, [None; 2], true);
    pub(in crate::page) const TAG: Tone = tone(14.0, 14.0, 14.0, [None; 2], true);
    /// What stands in an operation outside of its tables.
    pub(in crate::page) const OPERATION: Tone = tone(14.0, 12.0, 12.0, FOURTH, true);
    pub(in crate::page) const FORM: Tone = tone(14.0, 12.0, 12.0, FOURTH, false);
    pub(in crate::page) const EXAMPLE: Tone = tone(14.0, 14.0, 14.0, FOURTH, true);
    pub(in crate::page) const PARAMETER: Tone = tone(16.0, 16.0, 16.0, [None; 2], false);
    pub(in crate::page) const RESPONSE: Tone = tone(16.0, 16.0, 16.0, BOTH, false);
    pub(in crate::page) const HEADER: Tone = Tone { fixed: true, ..tone(12.0, 12.0, 12.0, BOTH, false) };
    pub(in crate::page) const MODEL: Tone = tone(12.0, 12.0, 12.0, [Some((16.0, 0.0, 5.0)), Some((16.0, 0.0, 10.0))], false);
}

/// The columns of a table, as a browser shares its width: by how much each has to say, but none under its longest word.
pub(super) fn columns(least: &[f32], most: &[f32], w: f32) -> Vec<f32> {
    let (all, need) = (most.iter().sum::<f32>().max(1.0), least.iter().sum::<f32>().max(1.0));
    if all <= w {
        most.iter().map(|m| m + (w - all) * m / all).collect()
    } else if need < w {
        let spare: f32 = most.iter().zip(least).map(|(m, l)| m - l).sum::<f32>().max(1.0);
        most.iter().zip(least).map(|(m, l)| l + (w - need) * (m - l) / spare).collect()
    } else {
        least.iter().map(|l| l * w / need).collect()
    }
}

impl Flow<'_> {
    /// How wide a description is at least, and at most.
    pub(super) fn extent(&self, v: &[Block]) -> (f32, f32) {
        let mut own = (0.0f32, 0.0f32);
        let mut take = |a: (f32, f32), more: f32| own = (own.0.max(a.0 + more), own.1.max(a.1 + more));
        for b in v {
            match &b.kind {
                Kind::Paragraph(r, _) | Kind::Heading(_, r, _) => {
                    let style = self.base(BASE);
                    for line in r.text.lines().take(50) {
                        let word = line.split_whitespace().take(100).map(|w| self.wide(&w.chars().take(60).collect::<String>(), style));
                        take((word.fold(0.0, f32::max), self.wide(&line.chars().take(400).collect::<String>(), style)), 0.0);
                    }
                }
                Kind::List { items, .. } => items.iter().for_each(|i| take(self.extent(&i.blocks), self.px(40.0))),
                Kind::Quote(v, _) => take(self.extent(v), self.px(80.0)),
                _ => {}
            }
        }
        own
    }
    /// The room over and under a block, in pixels of the page.
    fn margins(&self, b: &Block, tight: bool) -> (f32, f32) {
        let t = self.tone;
        let same = |v: f32| (v, v);
        match &b.kind {
            Kind::Heading(n @ (4 | 5), ..) if t.small[*n as usize - 4].is_some() => t.small[*n as usize - 4].map_or((0.0, 0.0), |s| (s.1, s.2)),
            Kind::Heading(n, ..) => same(t.around * HEADS[*n as usize - 1].0 * HEADS[*n as usize - 1].1),
            Kind::List { .. } | Kind::Paragraph(..) if tight => same(0.0),
            Kind::Table(_) => same(0.0),
            Kind::Rule => same(t.around / 2.0),
            Kind::List { loose, .. } if !loose || !t.apart => same(t.around),
            Kind::List { .. } | Kind::Quote(..) => same(t.around.max(t.text)),
            Kind::Code { .. } => same(t.list),
            _ => same(t.text),
        }
    }
    /// The letters of a description, and how heavy they are.
    pub(super) fn hand(&self, tone: Tone) -> (FontKind, u16) {
        if tone.fixed { (FontKind::Fixed, 600) } else { (FontKind::Sans, 400) }
    }
    /// A description from its first line on.
    pub(super) fn description(&mut self, v: &[Block]) {
        let (Some(first), Some(last)) = (v.first(), v.last()) else { return };
        let text = self.tone.text;
        // The callers leave the room of a paragraph.
        let (own, given) = (self.margins(first, false).0, self.margins(last, false).1);
        let is_text = |b: &Block| matches!(b.kind, Kind::Paragraph(..));
        if self.tone.apart {
            self.y += self.px(own - text);
        } else if !is_text(first) {
            self.y += self.px(own);
        }
        self.notes(v, 0, false);
        if self.tone.apart {
            self.y += self.px(given - text);
        } else if !is_text(last) {
            self.y += self.px(given);
        }
    }
    /// Blocks under each other. `list` is how many lists they are in, `tight` whether the last of them has no empty
    /// lines in it.
    pub(super) fn notes(&mut self, v: &[Block], list: usize, tight: bool) {
        for (i, b) in v.iter().enumerate() {
            if i > 0 {
                self.y += self.px(self.margins(&v[i - 1], tight).1.max(self.margins(b, tight).0));
            }
            self.body = if tight { self.tone.list } else { self.tone.text };
            self.note(b, list);
        }
    }
    fn note(&mut self, b: &Block, list: usize) {
        let (x, w) = (self.x, self.width);
        // A narrow page has no room for everything that is moved in.
        let step = self.px(40.0).min(w * 0.2);
        match &b.kind {
            Kind::Heading(n, r, a) => {
                let t = self.tone;
                let size = match n {
                    4 | 5 => t.small[*n as usize - 4].map(|s| s.0),
                    _ => None,
                };
                let size = size.unwrap_or(t.around * HEADS[*n as usize - 1].0);
                let base = if t.fixed && *n < 4 { self.fixed(size, 700, INK) } else { self.sans(size, 700, INK) };
                let (_, h) = self.text(r, base, x, Some(w), *a, 1.5);
                self.y += h;
            }
            Kind::Rule => {
                self.fill(Rect::new(x, self.y, w, 2.0 * self.shop.k), 0.0, Color::rgb(0x9a, 0x9a, 0x9a));
                self.y += 2.0 * self.shop.k;
            }
            Kind::Quote(v, None) => {
                (self.x, self.width) = (x + step, w - 2.0 * step);
                self.notes(v, 0, false);
                (self.x, self.width) = (x, w);
            }
            Kind::Code { text, .. } => {
                let mut r = Rich::default();
                r.push(text.trim_end_matches('\n'), &[]);
                let style = self.fixed(14.0, 600, Color::rgb(0x90, 0x12, 0xfe));
                let (at, pad) = (self.out.items.len(), self.px(5.0));
                let (_, h) = self.say_rich(&r, style, x + pad, self.y, Some(w - 2.0 * pad), Align::Start);
                self.out.items.insert(at, Item { rect: Rect::new(x, self.y, w, h), shape: Shape::Fill { radius: self.px(4.0), color: self.shop.theme.code_background }, pane: self.pane });
                self.y += h;
            }
            Kind::List { start, items, loose, .. } => {
                (self.x, self.width) = (x + step, w - step);
                for (i, item) in items.iter().enumerate() {
                    // In the cells of a table the first paragraph has no room around it.
                    if i > 0 && *loose && (self.tone.apart || items[i - 1].blocks.len() > 1) {
                        self.y += self.px(self.tone.text);
                    }
                    self.body = self.tone.list;
                    let base = self.base(BASE);
                    let line = base.size * 1.5;
                    // Beside letters of another size it stands on their line.
                    let down = if *loose { self.px(self.tone.text - self.tone.list) } else { 0.0 };
                    match (item.task, start) {
                        (Some(on), _) => {
                            let d = self.px(13.0);
                            self.item(Rect::new(self.x - self.px(20.0), self.y + (line - d) / 2.0, d, d), Shape::Check(on));
                        }
                        (_, Some(s)) => {
                            let own = format!("{}.", s + i as u64);
                            let nw = self.wide(&own, base);
                            self.own_words(&own, base, self.x - nw - self.px(4.0), self.y + down);
                        }
                        _ => {
                            let d = self.px(5.0);
                            let r = Rect::new(self.x - self.px(15.0) - d / 2.0, self.y + down + (line - d) / 2.0, d, d);
                            let shape = if list == 1 { Shape::Edge { radius: d / 2.0, width: self.shop.k, color: INK } } else { Shape::Fill { radius: if list == 0 { d / 2.0 } else { 0.0 }, color: INK } };
                            self.item(r, shape);
                        }
                    }
                    let top = self.y;
                    self.notes(&item.blocks, list + 1, !loose);
                    self.y = self.y.max(top + line);
                }
                (self.x, self.width) = (x, w);
            }
            Kind::Table(rows) if !rows.is_empty() && rows.iter().flatten().all(|c| c.columns == 1 && c.rows == 1) => self.sheet_of(rows),
            // Whatever else HTML brings.
            _ => self.block(b),
        }
    }
    /// A table: its heads over a line, the rows without any.
    fn sheet_of(&mut self, rows: &[Vec<Cell>]) {
        let (x, w, body) = (self.x, self.width, self.body);
        self.body = self.tone.list;
        let n = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let style = |f: &Self, c: &Cell| if c.head { f.sans(12.0, 700, INK) } else { f.base(BASE) };
        // Each as wide as its longest word at least, and then by how much it has to say.
        let (mut least, mut most) = (vec![0.0f32; n], vec![0.0f32; n]);
        // The first has room for six letters.
        (least[0], most[0]) = (self.px(6.0 * self.tone.list), self.px(6.0 * self.tone.list));
        for (i, c) in rows.iter().flat_map(|r| r.iter().enumerate()) {
            let s = style(self, c);
            for line in c.rich.text.lines().take(50) {
                most[i] = most[i].max(self.wide(&line.chars().take(400).collect::<String>(), s));
                for word in line.split_whitespace().take(100) {
                    least[i] = least[i].max(self.wide(&word.chars().take(60).collect::<String>(), s));
                }
            }
        }
        let wide = columns(&least, &most, w);
        for r in rows {
            let head = r.iter().any(|c| c.head);
            let pad = self.px(if head { 12.0 } else { 10.0 });
            let top = self.y + pad;
            let (mut at, mut bottom) = (x, top);
            for (c, cw) in r.iter().zip(&wide) {
                (self.x, self.width, self.y) = (at, (cw + 0.5).max(self.px(8.0)), top);
                if c.blocks.is_empty() || self.nest >= 4 {
                    let (_, h) = self.text(&c.rich, style(self, c), at, Some(self.width), Align::Start, 1.5);
                    self.y += h;
                } else {
                    self.nest += 1;
                    self.notes(&c.blocks, 0, false);
                    self.nest -= 1;
                }
                bottom = bottom.max(self.y);
                at += cw;
            }
            self.y = bottom + pad;
            if head {
                self.fill(Rect::new(x, self.y, w, self.shop.k), 0.0, INK.with_alpha(100));
                self.y += self.shop.k;
            }
        }
        (self.x, self.width, self.body) = (x, w, body);
    }
}
