//! The Markdown in the documentation of an API, set as Swagger UI's page sets it: as a browser does, but for tables and
//! code.
use super::*;

const HEADS: [(f32, f32); 6] = [(32.0, 0.67), (24.0, 0.83), (18.72, 1.0), (16.0, 1.33), (13.28, 1.67), (10.72, 2.33)];

impl Flow<'_> {
    /// The room over and under a block, in pixels of the page.
    fn margin(&self, b: &Block, tight: bool) -> f32 {
        match &b.kind {
            Kind::Heading(n, ..) => HEADS[*n as usize - 1].0 * HEADS[*n as usize - 1].1,
            Kind::List { .. } | Kind::Paragraph(..) if tight => 0.0,
            Kind::Table(_) => 0.0,
            Kind::Rule => 7.0,
            _ => self.body,
        }
    }
    /// Blocks under each other. `list` is how many lists they are in, `tight` whether the last of them has no empty
    /// lines in it.
    pub(super) fn notes(&mut self, v: &[Block], list: usize, tight: bool) {
        for (i, b) in v.iter().enumerate() {
            if i > 0 {
                self.y += self.px(self.margin(&v[i - 1], tight).max(self.margin(b, tight)));
            }
            self.note(b, list);
        }
    }
    fn note(&mut self, b: &Block, list: usize) {
        let (x, w) = (self.x, self.width);
        // A narrow page has no room for everything that is moved in.
        let step = self.px(40.0).min(w * 0.2);
        match &b.kind {
            Kind::Heading(n, r, a) => {
                let base = self.base(HEADS[*n as usize - 1].0 * BASE / self.body).weight(700);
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
                    if i > 0 && *loose {
                        self.y += self.px(self.body);
                    }
                    let base = self.base(BASE);
                    let line = base.size * 1.5;
                    match (item.task, start) {
                        (Some(on), _) => {
                            let d = self.px(13.0);
                            self.item(Rect::new(self.x - self.px(20.0), self.y + (line - d) / 2.0, d, d), Shape::Check(on));
                        }
                        (_, Some(s)) => {
                            let own = format!("{}.", s + i as u64);
                            let nw = self.wide(&own, base);
                            self.own_words(&own, base, self.x - nw - self.px(4.0), self.y);
                        }
                        _ => {
                            let d = self.px(5.0);
                            let r = Rect::new(self.x - self.px(15.0) - d / 2.0, self.y + (line - d) / 2.0, d, d);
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
        let n = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let gap = self.px(10.0);
        let style = |f: &Self, c: &Cell| if c.head { f.sans(12.0, 700, INK) } else { f.base(BASE) };
        // Each as wide as its longest word at least, and then by how much it has to say.
        let (mut least, mut most) = (vec![0.0f32; n], vec![0.0f32; n]);
        for (i, c) in rows.iter().flat_map(|r| r.iter().enumerate()) {
            let s = style(self, c);
            for line in c.rich.text.lines().take(50) {
                most[i] = most[i].max(self.wide(&line.chars().take(400).collect::<String>(), s) + gap);
                for word in line.split_whitespace().take(100) {
                    least[i] = least[i].max(self.wide(&word.chars().take(60).collect::<String>(), s) + gap);
                }
            }
        }
        let (all, need) = (most.iter().sum::<f32>().max(1.0), least.iter().sum::<f32>().max(1.0));
        let wide: Vec<f32> = if all <= w {
            most.iter().map(|m| m + (w - all) * m / all).collect()
        } else if need < w {
            let spare: f32 = most.iter().zip(&least).map(|(m, l)| m - l).sum::<f32>().max(1.0);
            most.iter().zip(&least).map(|(m, l)| l + (w - need) * (m - l) / spare).collect()
        } else {
            least.iter().map(|l| l * w / need).collect()
        };
        for r in rows {
            let head = r.iter().any(|c| c.head);
            let pad = self.px(if head { 12.0 } else { 10.0 });
            let top = self.y + pad;
            let (mut at, mut bottom) = (x, top);
            for (c, cw) in r.iter().zip(&wide) {
                (self.x, self.width, self.y) = (at, (cw - gap).max(self.px(8.0)), top);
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
