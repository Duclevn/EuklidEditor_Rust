//! The documentation of an API, with the measures and colours of Swagger UI, which the original shows it with.
use super::*;

const INK: Color = Color::rgb(0x3b, 0x41, 0x51);
const GREY: Color = Color::rgb(0x6b, 0x6b, 0x6b);
/// Beside everything, inside the page.
const SIDE: f32 = 20.0;

pub(super) fn method_color(method: &str) -> Color {
    match method {
        "get" => Color::rgb(0x61, 0xaf, 0xfe),
        "post" => Color::rgb(0x49, 0xcc, 0x90),
        "put" => Color::rgb(0xfc, 0xa1, 0x30),
        "delete" => Color::rgb(0xf9, 0x3e, 0x3e),
        "patch" => Color::rgb(0x50, 0xe3, 0xc2),
        "head" => Color::rgb(0x90, 0x12, 0xfe),
        "options" => Color::rgb(0x0d, 0x5a, 0xa7),
        _ => Color::rgb(0x0d, 0x5a, 0xa7),
    }
}

/// The names under which the parts that open and close are known.
pub(super) fn tag_id(name: &str) -> u64 {
    hash(name, 0x7a61_6701)
}
pub(super) fn operation_id(method: &str, path: &str) -> u64 {
    hash(path, hash(method, 0x7a61_6702))
}
pub(super) const MODELS_ID: u64 = 0x7a61_6703;
fn model_id(of: u64, name: &str) -> u64 {
    hash(name, of ^ 0x7a61_6704)
}

/// Whether the part with this name is open when nobody has touched it.
pub(super) fn open_at_first(a: &Api, id: u64) -> Option<bool> {
    match a {
        Api::Tag { name, .. } => (tag_id(name) == id).then_some(true),
        Api::Operation { method, path, parts, .. } => {
            let own = operation_id(method, path);
            if own == id {
                return Some(false);
            }
            parts.iter().enumerate().find_map(|(i, p)| match p {
                ApiPart::Body(_, s) => in_sample(s, own ^ i as u64, id),
                ApiPart::Answers(v) => v.iter().find_map(|a| in_sample(&a.sample, model_id(own, &a.code), id)),
                _ => None,
            })
        }
        Api::Models(v) => (id == MODELS_ID).then_some(true).or_else(|| v.iter().find_map(|(n, m)| in_model(m, model_id(MODELS_ID, n), 0, id, true))),
        _ => None,
    }
}
fn in_sample(s: &Sample, of: u64, id: u64) -> Option<bool> {
    (of == id).then_some(false).or_else(|| in_model(s.model.as_ref()?, model_id(of, "model"), 0, id, false))
}
fn in_model(m: &Model, own: u64, depth: usize, id: u64, listed: bool) -> Option<bool> {
    if own == id {
        return Some(!listed && depth < 2);
    }
    match m {
        Model::Object { members, .. } => members.iter().find_map(|(n, _, m)| in_model(m, model_id(own, n), depth + 1, id, false)),
        Model::List { of, .. } => in_model(of, model_id(own, "[]"), depth + 1, id, false),
        Model::Choice { of, .. } => of.iter().enumerate().find_map(|(i, m)| in_model(m, model_id(own, &i.to_string()), depth + 1, id, false)),
        Model::Simple { .. } => None,
    }
}
/// How many parts open and close, for "is there anything to open".
pub(super) fn folds(a: &Api) -> u64 {
    matches!(a, Api::Operation { .. } | Api::Models(_) | Api::Tag { .. }) as u64
}

impl Flow<'_> {
    fn sans(&self, size: f32, weight: u16, color: Color) -> SpanStyle {
        let mut s = SpanStyle::new(FontKind::Sans, self.px(size), color);
        s.weight = weight;
        s
    }
    fn fixed(&self, size: f32, weight: u16, color: Color) -> SpanStyle {
        SpanStyle { font: FontKind::Fixed, ..self.sans(size, weight, color) }
    }
    /// A text at a place, in lines one and a half times as high as the letters. Gives its size.
    fn say(&mut self, s: &str, style: SpanStyle, x: f32, y: f32, width: Option<f32>, align: Align) -> (f32, f32) {
        self.say_rich(&Rich::plain(s), style, x, y, width, align)
    }
    fn say_rich(&mut self, r: &Rich, style: SpanStyle, x: f32, y: f32, width: Option<f32>, align: Align) -> (f32, f32) {
        let old = std::mem::replace(&mut self.y, y);
        let size = self.text(r, style, x, width, align, 1.5);
        self.y = old;
        size
    }
    fn wide(&self, s: &str, style: SpanStyle) -> f32 {
        with_text(|t| t.line(s, &[], style).full_width())
    }
    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        self.item(r, Shape::Fill { radius: self.px(radius), color });
    }
    fn chevron(&mut self, x: f32, y: f32, to: Way, color: Color) {
        let d = self.px(20.0);
        self.item(Rect::new(x, y, d, d), Shape::Chevron { to, color });
    }
    /// Descriptions: Markdown, in the documentation's own letters.
    fn words(&mut self, v: &[Block], x: f32, width: f32, size: f32) {
        let old = (self.x, self.width, self.room, self.color, self.face, self.body);
        (self.x, self.width, self.room) = (x, width, (x, width));
        (self.color, self.face, self.body) = (INK, FontKind::Sans, size);
        self.blocks(v, self.px(size));
        (self.x, self.width, self.room, self.color, self.face, self.body) = old;
    }

    pub(super) fn api(&mut self, a: &Api) {
        let k = self.shop.k;
        // Its measures go by the room there is, not by the measure of a text.
        let (rx, rw) = self.room;
        let all = rw.min(self.px(1460.0));
        let x = rx + (rw - all) / 2.0 + self.px(SIDE);
        let w = all - 2.0 * self.px(SIDE);
        let room = rw / k;
        match a {
            Api::Title { name, version, kind, about, facts } => {
                self.y += self.px(50.0);
                let title = self.sans(36.0, 700, INK);
                let line = self.px(54.0);
                let (tw, th) = self.say(name, title, x, self.y, Some(w), Align::Start);
                // The pills stand beside the last line, or under it.
                let rows = (th / line).round().max(1.0);
                let mut at = x + if rows > 1.0 { self.last_line_width(name, title, w) } else { tw };
                self.y += (rows - 1.0) * line;
                for (text, color) in [(format!(" {version} "), Color::rgb(0x7d, 0x84, 0x92)), (kind.clone(), Color::rgb(0x89, 0xbf, 0x04))] {
                    if text.trim().is_empty() {
                        continue;
                    }
                    let style = self.sans(14.0, 700, Color::WHITE);
                    let pw = self.wide(&text, style) + self.px(8.0);
                    if at + self.px(5.0) + pw > x + w {
                        self.y += line;
                        at = x;
                    }
                    at += self.px(5.0);
                    let pill = Rect::new(at, self.y + self.px(4.0), pw, self.px(25.0));
                    self.fill(pill, 12.5, color);
                    self.say(&text, style, at + self.px(4.0), pill.y + self.px(2.0), None, Align::Start);
                    at += pw;
                }
                self.y += line;
                if !about.is_empty() {
                    self.y += self.px(20.0);
                    self.words(about, x, w, 14.0);
                }
                if !facts.is_empty() {
                    self.y += self.px(if about.is_empty() { 20.0 } else { 14.0 });
                    for f in facts {
                        let style = self.sans(14.0, 400, INK);
                        let (_, h) = self.say(f, style, x, self.y, Some(w), Align::Start);
                        self.y += h + self.px(5.0);
                    }
                }
                self.y += self.px(50.0);
            }
            Api::Servers(list) => {
                let band = Rect::new(rx, self.y, rw, self.px(114.0));
                self.shadow(band, 0.0);
                self.fill(band, 0.0, Color::WHITE);
                let label = self.sans(12.0, 700, INK);
                self.say("Servers", label, x, band.y + self.px(33.0), None, Align::Start);
                let text = list.join(", ");
                self.choice(&text, x, band.y + self.px(54.0), 145.0, w);
                self.y = band.bottom() + self.px(20.0);
            }
            Api::Tag { name, about } => {
                let id = tag_id(name);
                let open = self.is_open(id, true);
                let top = self.y;
                let title = self.sans(24.0, 700, INK);
                let half = if about.is_empty() { w - self.px(72.0) } else { (w - self.px(72.0)) / 2.0 };
                let (tw, th) = self.say(name, title, x + self.px(10.0), top + self.px(10.0), Some(half), Align::Start);
                let mut h = th;
                if !about.is_empty() {
                    let small = self.sans(14.0, 400, INK);
                    let left = x + self.px(20.0) + tw;
                    let (_, ah) = self.say(about, small, left, top + self.px(10.0) + ((th - self.px(21.0)) / 2.0).max(0.0), Some(x + w - self.px(62.0) - left), Align::Start);
                    h = h.max(ah);
                }
                let line = top + h + self.px(20.0);
                self.chevron(x + w - self.px(46.0), top + self.px(10.0) + h / 2.0 - self.px(11.7), if open { Way::Up } else { Way::Down }, Color::BLACK);
                self.fill(Rect::new(x, line, w, k), 0.0, INK.with_alpha(77));
                self.out.hot.push((Rect::new(x, top, w, line - top), Action::Fold(id)));
                self.y = line + k + self.px(5.0);
            }
            Api::Operation { tag, method, path, about, gone, parts } => {
                if !self.is_open(tag_id(tag), true) {
                    return;
                }
                self.operation(method, path, about, *gone, parts, x, w, room);
                self.y += self.px(15.0);
            }
            Api::Nothing => {
                let style = self.sans(18.72, 700, INK);
                let (_, h) = self.say("No operations defined in spec!", style, x, self.y - self.px(1.5), Some(w), Align::Start);
                self.y += h;
            }
            Api::Models(v) => self.models(v, x, w),
        }
    }

    fn is_open(&self, id: u64, unless_told: bool) -> bool {
        self.shop.print || self.shop.is_open(id, unless_told)
    }
    fn last_line_width(&mut self, s: &str, style: SpanStyle, width: f32) -> f32 {
        let l = self.shape(&Rich::plain(s), style, Some(width), Align::Start, 1.5);
        l.lines().last().map_or(0.0, |l| l.metrics().advance)
    }
    /// A soft edge around a sheet.
    fn shadow(&mut self, r: Rect, radius: f32) {
        for (d, a) in [(2.0, 5), (1.0, 14)] {
            let d = self.px(d);
            self.item(Rect::new(r.x - d, r.y - d, r.w + 2.0 * d, r.h + 2.0 * d), Shape::Fill { radius: self.px(radius) + d, color: Color::BLACK.with_alpha(a) });
        }
    }
    /// A field with one of several choices. There is nothing to choose here: it says which one is shown.
    fn choice(&mut self, text: &str, x: f32, y: f32, least: f32, most: f32) -> f32 {
        let style = self.sans(14.0, 700, INK);
        let w = (self.wide(text, style) + self.px(54.0)).max(self.px(least)).min(most);
        let r = Rect::new(x, y, w, self.px(30.0));
        self.fill(Rect::new(x, y + self.px(1.0), w, r.h), 4.0, Color::BLACK.with_alpha(40));
        self.fill(r, 4.0, Color::rgb(0xf7, 0xf7, 0xf7));
        self.item(r, Shape::Edge { radius: self.px(4.0), width: self.px(2.0), color: Color::rgb(0x41, 0x44, 0x4e) });
        self.say(text, style, x + self.px(12.0), y + self.px(4.5), None, Align::Start);
        let d = self.px(20.0);
        self.item(Rect::new(r.right() - self.px(32.0), y + self.px(4.7), d, d), Shape::Tick { open: true, color: Color::BLACK });
        w
    }

    #[allow(clippy::too_many_arguments)]
    fn operation(&mut self, method: &str, path: &str, about: &str, gone: bool, parts: &[ApiPart], x: f32, w: f32, room: f32) {
        let k = self.shop.k;
        let id = operation_id(method, path);
        let open = self.is_open(id, false);
        let color = if gone { Color::rgb(0xeb, 0xeb, 0xeb) } else { method_color(method) };
        let (top, at) = (self.y, self.out.items.len());
        let small = room <= 768.0;
        let name = self.sans(if small { 12.0 } else { 14.0 }, 700, Color::WHITE);
        let mut way = self.fixed(if small { 12.0 } else { 16.0 }, 600, if gone { INK.with_alpha(153) } else { INK });
        way.strike = gone;
        let words = self.sans(13.0, 400, INK);
        let left = x + k + self.px(5.0 + 80.0 + 10.0);
        let text = w - 2.0 * k - self.px(10.0 + 80.0 + 20.0 + 32.0);
        let (pw, dw) = (self.wide(path, way), self.wide(about, words));
        let column = room <= 550.0 || pw + self.px(10.0) + dw > text;
        let size = |f: &mut Self, s: &str, style| if s.is_empty() { 0.0 } else { f.shape(&Rich::plain(s), style, Some(text), Align::Start, 1.5).height() };
        let (ph, dh) = (size(self, path, way), size(self, about, words));
        let tall = if column { ph + dh } else { ph.max(dh) };
        let mh = name.size * 1.5 + self.px(12.0);
        let inner = tall.max(mh);
        let middle = top + k + self.px(5.0) + inner / 2.0;
        let sheet = Rect::new(x + k + self.px(5.0), middle - mh / 2.0, self.px(80.0), mh);
        self.fill(sheet, 3.0, color);
        self.say(&method.to_uppercase(), name, sheet.x, sheet.y + self.px(6.0), Some(sheet.w), Align::Center);
        let first = middle - tall / 2.0;
        if column {
            self.say(path, way, left, first, Some(text), Align::Start);
            if !about.is_empty() {
                self.say(about, words, left, first + ph, Some(text), Align::Start);
            }
        } else {
            self.say(path, way, left, middle - ph / 2.0, Some(text), Align::Start);
            if !about.is_empty() {
                self.say(about, words, left + pw + self.px(10.0), middle - dh / 2.0, None, Align::Start);
            }
        }
        self.chevron(x + w - k - self.px(5.0 + 6.0 + 20.0), middle - self.px(12.7), if open { Way::Up } else { Way::Down }, Color::BLACK);
        self.y = top + 2.0 * k + self.px(10.0) + inner;
        self.out.hot.push((Rect::new(x, top, w, self.y - top), Action::Fold(id)));
        if open {
            self.fill(Rect::new(x, self.y - k, w, k), 0.0, color);
            for (i, p) in parts.iter().enumerate() {
                self.part(p, id ^ i as u64, id, x + k, w - 2.0 * k, color);
            }
            self.y += k;
        }
        // The sheet goes under all of it.
        let r = Rect::new(x, top, w, self.y - top);
        let n = self.out.items.len();
        self.shadow(r, 4.0);
        let paper = if self.shop.theme.is_dark() { self.shop.theme.api_paper } else { self.shop.theme.background };
        self.fill(r, 4.0, paper.mix(color, 0.1));
        self.item(r, Shape::Edge { radius: self.px(4.0), width: k, color });
        self.out.items[at..].rotate_left(n - at);
    }

    fn part(&mut self, p: &ApiPart, id: u64, own: u64, x: f32, w: f32, color: Color) {
        let pad = self.px(20.0);
        match p {
            ApiPart::Words(v) => {
                self.y += self.px(15.0);
                self.words(v, x + pad, w - 2.0 * pad, 14.0);
                self.y += self.px(20.0);
            }
            ApiPart::Gone => {
                let style = self.sans(12.0, 700, INK);
                self.y += self.px(15.0);
                let (_, h) = self.say("Warning: Deprecated", style, x + pad, self.y, None, Align::Start);
                self.y += h + self.px(5.0);
            }
            ApiPart::Head { title, required, choice } => {
                let style = self.sans(14.0, 700, INK);
                let tw = self.wide(title, style);
                let band = Rect::new(x, self.y, w, self.px(50.0));
                self.fill(Rect::new(x, band.bottom(), w, self.px(2.0)), 0.0, Color::BLACK.with_alpha(16));
                self.fill(band, 0.0, Color::WHITE.with_alpha(204));
                let ty = self.y + self.px(15.0);
                self.say(title, style, x + pad, ty, None, Align::Start);
                if title == "Parameters" {
                    let line = tw * 1.2;
                    self.fill(Rect::new(x + pad + (tw - line) / 2.0, band.bottom() - self.px(6.0), line, self.px(4.0)), 0.0, color);
                }
                if *required {
                    let red = self.sans(10.0, 700, Color::rgb(0xff, 0x00, 0x00).with_alpha(153));
                    self.say("required", red, x + pad + tw + self.px(5.0), ty - self.px(2.0), None, Align::Start);
                }
                if !choice.is_empty() {
                    let style = self.sans(14.0, 700, INK);
                    let cw = (self.wide(choice, style) + self.px(54.0)).min(w - 3.0 * pad - tw);
                    self.choice(choice, x + w - pad - cw, band.y + self.px(10.0), 0.0, cw);
                }
                self.y = band.bottom();
            }
            ApiPart::Params(v) if v.is_empty() => {
                let style = self.sans(14.0, 400, INK);
                self.y += self.px(15.0);
                let (_, h) = self.say("No parameters", style, x + pad, self.y, None, Align::Start);
                self.y += h + self.px(20.0);
            }
            ApiPart::Params(v) => {
                self.y += pad;
                let (bx, bw) = (x + pad, w - 2.0 * pad);
                let style = self.fixed(12.0, 600, INK);
                let name = self.sans(16.0, 400, INK);
                let need = v.iter().map(|p| {
                    let more = if p.required { self.px(60.0) } else { 0.0 };
                    (self.wide(&p.name, SpanStyle { weight: if p.required { 700 } else { 400 }, ..name }) + more).max(self.wide(&p.kind, style))
                }).fold(self.px(84.0), f32::max) + self.px(12.0);
                let first = need.min(bw * 0.5);
                self.heads(&[("Name", bx, 12.0), ("Description", bx + first, 12.0)], bx, bw);
                for p in v {
                    let top = self.y + self.px(10.0);
                    let mut y = top;
                    let color = if p.gone { INK.with_alpha(128) } else { INK };
                    let mut own = SpanStyle { weight: if p.required { 700 } else { 400 }, color, ..name };
                    own.strike = p.gone;
                    let (nw, h) = self.say(&p.name, own, bx, y, Some(first - self.px(12.0)), Align::Start);
                    if p.required {
                        let red = self.sans(16.0, 700, Color::rgb(255, 0, 0));
                        let (sw, _) = self.say("*", red, bx + nw + self.px(4.0), y, None, Align::Start);
                        let small = self.sans(10.0, 700, Color::rgb(255, 0, 0).with_alpha(153));
                        self.say("required", small, bx + nw + sw + self.px(9.0), y - self.px(1.0), None, Align::Start);
                    }
                    y += h + self.px(5.0);
                    let (_, h) = self.say(&p.kind, style, bx, y, Some(first - self.px(12.0)), Align::Start);
                    y += h + self.px(5.0);
                    let mut lean = self.fixed(12.0, 600, Color::rgb(0x80, 0x80, 0x80));
                    lean.italic = true;
                    let (_, h) = self.say(&format!("({})", p.place), lean, bx, y, None, Align::Start);
                    y += h;
                    let old = std::mem::replace(&mut self.y, top);
                    let (dx, dw) = (bx + first, bw - first);
                    if !p.about.is_empty() {
                        self.words(&p.about, dx, dw, 14.0);
                        self.y += self.px(6.0);
                    }
                    for (n, t) in &p.facts {
                        let mut r = Rich::default();
                        r.push(n, &[Mark::Italic]);
                        r.push(&format!(" : {t}"), &[]);
                        let (_, h) = self.say_rich(&r, self.sans(14.0, 400, INK), dx, self.y, Some(dw), Align::Start);
                        self.y += h + self.px(6.0);
                    }
                    let _ = old;
                    self.y = self.y.max(y) + self.px(10.0);
                }
                self.y += pad;
            }
            ApiPart::Body(about, sample) => {
                self.y += self.px(14.0);
                if !about.is_empty() {
                    self.words(about, x + pad, w - 2.0 * pad, 14.0);
                    self.y += self.px(14.0);
                }
                self.sample(sample, id, x + pad, w - 2.0 * pad);
                self.y += self.px(60.0);
            }
            ApiPart::Answers(v) => {
                self.y += pad;
                let (bx, bw) = (x + pad, w - 2.0 * pad);
                let first = self.px(84.0);
                let links = self.px(56.0);
                self.heads(&[("Code", bx, 14.0), ("Description", bx + first, 12.0), ("Links", bx + bw - links, 14.0)], bx, bw);
                let (all, bw) = (bw, bw - links - self.px(28.0));
                for a in v {
                    let style = self.sans(14.0, 400, INK);
                    self.y += self.px(10.0);
                    let top = self.y;
                    let (_, h) = self.say(&a.code, style, bx, top, None, Align::Start);
                    let none = SpanStyle { italic: true, ..style };
                    self.say("No links", none, bx + all - links, top, None, Align::Start);
                    if !a.about.is_empty() {
                        self.words(&a.about, bx + first, bw - first, 16.0);
                    }
                    if !a.media.is_empty() {
                        self.y += self.px(14.0);
                        let small = self.sans(9.8, 400, INK);
                        let (_, h) = self.say("Media type", small, bx + first, self.y, None, Align::Start);
                        self.y += h + self.px(2.0);
                        self.choice(&a.media, bx + first, self.y, 180.0, bw - first);
                        self.y += self.px(34.0);
                    }
                    self.sample(&a.sample, model_id(own, &a.code), bx + first, bw - first);
                    self.y = self.y.max(top + h + self.px(10.0));
                }
                self.y += pad;
            }
        }
    }
    fn heads(&mut self, v: &[(&str, f32, f32)], x: f32, w: f32) {
        self.y += self.px(12.0);
        let line = v.iter().map(|h| self.px(h.2 * 1.5)).fold(0.0, f32::max);
        for &(t, at, size) in v {
            let style = self.sans(size, 700, INK);
            self.say(t, style, at, self.y + (line - self.px(size * 1.5)) / 2.0, None, Align::Start);
        }
        self.y += line + self.px(12.0);
        self.fill(Rect::new(x, self.y, w, self.shop.k), 0.0, INK.with_alpha(100));
        self.y += self.shop.k;
    }

    /// The example of a body, or what it is made of; the two names over it change between them.
    fn sample(&mut self, s: &Sample, id: u64, x: f32, w: f32) {
        let k = self.shop.k;
        if s.example.is_none() && s.model.is_none() {
            return;
        }
        let schema = s.model.is_some() && (s.example.is_none() || self.is_open(id, false) && !self.shop.print);
        self.y += self.px(12.0);
        let style = |f: &Self, on: bool| f.sans(12.0, if on { 700 } else { 400 }, INK);
        let mut at = x;
        let mut tabs = vec![];
        if s.example.is_some() {
            tabs.push(("Example Value", false));
        }
        if s.model.is_some() {
            tabs.push(("Schema", true));
        }
        for (i, (t, of)) in tabs.iter().enumerate() {
            if i > 0 {
                self.fill(Rect::new(at + self.px(6.0), self.y + k, k, self.px(18.0)), 0.0, Color::BLACK.with_alpha(51));
                at += self.px(13.0);
            }
            let st = style(self, *of == schema);
            let (tw, h) = self.say(t, st, at, self.y, None, Align::Start);
            if *of != schema {
                self.out.hot.push((Rect::new(at, self.y, tw, h), Action::Fold(id)));
            }
            at += tw;
        }
        self.y += self.px(18.0 + 13.0);
        if schema {
            let (top, n) = (self.y, self.out.items.len());
            let pad = self.px(10.0);
            self.y += pad;
            if let Some(m) = &s.model {
                self.model(m, model_id(id, "model"), 0, x + pad, w - 2.0 * pad, None);
            }
            self.y += pad;
            self.out.items.insert(n, Item { rect: Rect::new(x, top, w, self.y - top), shape: Shape::Fill { radius: self.px(4.0), color: Color::BLACK.with_alpha(26) }, pane: None });
        } else if let Some(e) = &s.example {
            let pad = self.px(6.0);
            let style = self.fixed(12.0, 700, Color::WHITE);
            let mut r = Rich::plain(e);
            if s.language == "json" {
                json_marks(e, &mut r);
            }
            let l = self.shape(&r, style, Some(w - 2.0 * pad), Align::Start, 1.5);
            let h = (l.height() + 2.0 * pad).max(self.px(72.0));
            self.fill(Rect::new(x, self.y, w, h), 4.0, Color::rgb(0x33, 0x33, 0x33));
            self.say_rich(&r, style, x + pad, self.y + pad, Some(w - 2.0 * pad), Align::Start);
            if !self.shop.print {
                self.out.hot.push((Rect::new(x + w - self.px(34.0), self.y + h - self.px(34.0), self.px(28.0), self.px(28.0)), Action::Copy(e.clone())));
            }
            self.y += h;
        }
    }

    fn models(&mut self, v: &[(String, Model)], x: f32, w: f32) {
        let k = self.shop.k;
        self.y += self.px(30.0);
        let (top, n) = (self.y, self.out.items.len());
        let open = self.is_open(MODELS_ID, true);
        let grey = Color::rgb(0x60, 0x60, 0x60);
        let title = self.sans(16.0, 700, grey);
        self.say("Schemas", title, x + k + self.px(10.0), top + k + self.px(10.0), None, Align::Start);
        self.chevron(x + w - k - self.px(40.0), top + k + self.px(12.0), if open { Way::Up } else { Way::Down }, grey);
        self.y = top + k + self.px(49.0);
        self.out.hot.push((Rect::new(x, top, w, self.y - top), Action::Fold(MODELS_ID)));
        if open {
            self.fill(Rect::new(x, self.y, w, k), 0.0, INK.with_alpha(77));
            self.y += k + self.px(if v.len() > 1 { 20.0 } else { 5.0 });
            for (i, (name, m)) in v.iter().enumerate() {
                if i > 0 {
                    self.y += self.px(if i == 1 { 20.0 } else { 15.0 });
                }
                let (mt, at) = (self.y, self.out.items.len());
                let mx = x + k + self.px(20.0);
                let mw = w - 2.0 * k - self.px(40.0);
                let id = model_id(MODELS_ID, name);
                self.y += self.px(if self.is_open(id, false) { 21.5 } else { 19.0 });
                self.out.anchors.push((mt, format!("schema-{name}")));
                self.model(m, id, 0, mx + self.px(20.0), mw - self.px(30.0), Some(name));
                self.y = (self.y + self.px(19.0)).max(mt + self.px(71.0));
                self.out.items.insert(at, Item { rect: Rect::new(mx, mt, mw, self.y - mt), shape: Shape::Fill { radius: self.px(4.0), color: Color::BLACK.with_alpha(13) }, pane: None });
            }
            self.y += self.px(20.0);
        }
        self.y += k;
        self.out.items.insert(n, Item { rect: Rect::new(x, top, w, self.y - top), shape: Shape::Edge { radius: self.px(4.0), width: k, color: INK.with_alpha(77) }, pane: None });
        self.y += self.px(36.0);
    }

    /// A schema as a tree: a name that opens it, then its members.
    #[allow(clippy::too_many_arguments)]
    fn model(&mut self, m: &Model, id: u64, depth: usize, x: f32, w: f32, listed: Option<&str>) {
        let line = self.px(18.0);
        let mono = self.fixed(12.0, 600, INK);
        let big = self.sans(16.0, 400, Color::rgb(0x50, 0x50, 0x50));
        let (own, about) = match m {
            Model::Object { name, about, .. } | Model::List { name, about, .. } | Model::Simple { name, about, .. } => (name.as_str(), about.as_str()),
            Model::Choice { name, .. } => (name.as_str(), ""),
        };
        let name = listed.unwrap_or(own);
        let open = self.is_open(id, listed.is_none() && depth < 2);
        // The name, if it has one, and the arrow that opens it.
        let folds = !matches!(m, Model::Simple { .. });
        let mut at = x;
        let top = self.y;
        let head = if listed.is_some() || depth == 0 && !name.is_empty() { self.px(24.0) } else { line };
        if !name.is_empty() && (folds || listed.is_some()) {
            let style = if head > line { SpanStyle { weight: if open { 700 } else { 400 }, ..big } } else { mono };
            let (nw, _) = self.say(name, style, at, top, None, Align::Start);
            // The arrow of a shut one stands further off.
            at += nw + self.px(if listed.is_some() && !open { 13.0 } else { 2.0 });
        }
        if !folds {
            if listed.is_some() {
                let place = at + self.px(6.0);
                self.simple(m, place, w - (place - x), top + self.px(3.0));
                self.y = self.y.max(top + head);
            } else {
                self.simple(m, x, w, top);
            }
            return;
        }
        let d = self.px(20.0);
        self.item(Rect::new(at, top + (head - d) / 2.0, d, d), Shape::Tick { open, color: Color::BLACK });
        let after = at + d + self.px(4.0);
        self.out.hot.push((Rect::new(x, top, after - x, head), Action::Fold(id)));
        let text = top + (head - line) / 2.0 + if head > line { self.px(1.0) } else { 0.0 };
        let brace = SpanStyle { weight: 400, ..mono };
        match m {
            Model::Object { members, .. } => {
                if !open {
                    if listed.is_none() {
                        self.say("{...}", brace, after, text, None, Align::Start);
                    }
                    self.y = top + head;
                    return;
                }
                self.say("{", brace, after, text, None, Align::Start);
                self.y = top + head;
                let left = x + self.px(24.0);
                if !about.is_empty() {
                    let grey = self.sans(12.0, 400, Color::rgb(0x66, 0x66, 0x66));
                    let (_, h) = self.say(about, grey, left, self.y, Some(w - self.px(24.0)), Align::Start);
                    self.y += h;
                }
                // The names take 174 pixels, as there, but no more than their share of a narrow page.
                let first = members.iter().map(|(n, need, _)| self.wide(n, mono) + if *need { self.px(8.0) } else { 0.0 }).fold(0.0, f32::max) + self.px(16.0);
                let first = first.max(self.px(164.0)).min(w * 0.4);
                for (n, need, m) in members {
                    let y = self.y;
                    let mut r = Rich::plain(n);
                    if *need {
                        r.push("*", &[Mark::Color(Color::rgb(255, 0, 0))]);
                    }
                    let (_, h) = self.say_rich(&r, SpanStyle { weight: if *need { 700 } else { 600 }, ..mono }, left, y, Some(first), Align::Start);
                    self.model(m, model_id(id, n), depth + 1, left + first, w - self.px(24.0) - first, None);
                    self.y = self.y.max(y + h);
                }
                let (_, h) = self.say("}", brace, x, self.y, None, Align::Start);
                self.y += h;
            }
            Model::List { of, facts, .. } => {
                if !open {
                    self.say("[...]", brace, after, text, None, Align::Start);
                    self.y = top + head;
                    return;
                }
                let (bw, _) = self.say("[", brace, after, text, None, Align::Start);
                let _ = bw;
                self.y = top + head;
                let left = x + self.px(24.0);
                if !about.is_empty() {
                    let grey = self.sans(12.0, 400, Color::rgb(0x66, 0x66, 0x66));
                    let (_, h) = self.say(about, grey, left, self.y, Some(w - self.px(24.0)), Align::Start);
                    self.y += h;
                }
                self.facts(facts, left, w - self.px(24.0));
                self.model(of, model_id(id, "[]"), depth + 1, left, w - self.px(24.0), None);
                let (_, h) = self.say("]", brace, x, self.y, None, Align::Start);
                self.y += h;
            }
            Model::Choice { word, of, .. } => {
                self.say(&format!("{word} ->"), mono, after, text, None, Align::Start);
                self.y = top + head;
                if open {
                    for (i, m) in of.iter().enumerate() {
                        self.model(m, model_id(id, &i.to_string()), depth + 1, x + self.px(24.0), w - self.px(24.0), None);
                    }
                }
            }
            Model::Simple { .. } => {}
        }
    }
    fn simple(&mut self, m: &Model, x: f32, w: f32, y: f32) {
        let Model::Simple { about, kind, format, facts, .. } = m else { return };
        let blue = self.fixed(12.0, 600, Color::rgb(0x55, 0x55, 0xaa));
        let mut r = Rich::plain(kind);
        if !format.is_empty() {
            r.push(&format!("(${format})"), &[Mark::Color(Color::rgb(0x60, 0x60, 0x60))]);
        }
        let (_, h) = self.say_rich(&r, blue, x, y, Some(w), Align::Start);
        self.y = y + h;
        self.facts(facts, x, w);
        if !about.is_empty() {
            let style = self.sans(12.0, 400, INK);
            let (_, h) = self.say(about, style, x, self.y, Some(w), Align::Start);
            self.y += h;
        }
    }
    fn facts(&mut self, v: &[(String, String)], x: f32, w: f32) {
        let mut style = self.fixed(12.0, 600, GREY);
        style.italic = true;
        for (n, t) in v {
            let (_, h) = self.say(&format!("{n}: {t}"), style, x, self.y, Some(w), Align::Start);
            self.y += h;
        }
    }
}

/// The colours of an example: words, numbers, names.
fn json_marks(s: &str, r: &mut Rich) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let from = i;
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                let name = b.get(i) == Some(&b':');
                r.marks.push((from..i, Mark::Color(if name { Color::rgb(0xa5, 0x46, 0x22) } else { Color::rgb(0xa2, 0xfc, 0xa2) })));
            }
            b'-' | b'0'..=b'9' => {
                while i < b.len() && matches!(b[i], b'-' | b'+' | b'.' | b'0'..=b'9' | b'e' | b'E') {
                    i += 1;
                }
                r.marks.push((from..i, Mark::Color(Color::rgb(0xd3, 0x63, 0x63))));
            }
            b'a'..=b'z' => {
                while i < b.len() && b[i].is_ascii_lowercase() {
                    i += 1;
                }
                r.marks.push((from..i, Mark::Color(Color::rgb(0xfc, 0xc2, 0x8c))));
            }
            _ => i += 1,
        }
    }
}
