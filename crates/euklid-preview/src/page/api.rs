//! The documentation of an API, with the measures and colours of Swagger UI, which the original shows it with.
use super::*;
use crate::openapi::{self, Doc, Part, Seen};
use crate::structured::Value;

mod notes;
pub(super) use notes::Tone;
mod model;
mod parts;
mod schema;

const INK: Color = Color::rgb(0x3b, 0x41, 0x51);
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
        _ => Color::rgb(0x0d, 0x5a, 0xa7),
    }
}

/// The names under which the parts that open and close are known.
pub(super) fn tag_id(name: &str) -> u64 {
    hash(name, 0x7a61_6701)
}
pub(super) fn operation_id(tag: &str, method: &str, path: &str) -> u64 {
    hash(path, hash(method, hash(tag, 0x7a61_6702)))
}
const MODELS: u64 = 0x7a61_6703;
const WRONG: u64 = 0x7a61_6709;
const LOCKS: u64 = 0x7a61_6705;
/// The list that opens to choose from.
pub(super) fn list_of(id: u64) -> u64 {
    sub(id, "list")
}
fn sub(of: u64, name: &str) -> u64 {
    hash(name, of ^ 0x7a61_6704)
}

/// How many parts open and close, for "is there anything to open".
pub(super) fn folds(a: &Api) -> u64 {
    matches!(a, Api::Operation { .. } | Api::Models(_) | Api::Tag { .. }) as u64
}

/// The list of a field that is open: it lies over everything else.
pub(super) struct Menu {
    at: Rect,
    options: Vec<String>,
    id: u64,
    picked: usize,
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
    /// To another height; gives the one before.
    fn go(&mut self, y: f32) -> f32 {
        std::mem::replace(&mut self.y, y)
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
    fn words(&mut self, v: &[Block], x: f32, width: f32, tone: Tone) {
        let old = (self.x, self.width, self.room, self.color, self.face, self.weight, self.body, self.tone);
        (self.x, self.width, self.room) = (x, width, (x, width));
        (self.color, self.tone) = (INK, tone);
        (self.face, self.weight) = self.hand(tone);
        // On its light sheet whatever the theme of everything else is.
        let theme = self.shop.theme.clone();
        let grey = Color::rgb(0x6b, 0x6b, 0x6b);
        let line = Color::rgb(0xd0, 0xd1, 0xd4);
        let paper = theme.api_paper;
        self.shop.theme = Theme {
            foreground: INK,
            muted: grey,
            quote: grey,
            link: INK,
            code_background: Color::BLACK.with_alpha(13),
            border: line,
            rule: line,
            subtle: Color::BLACK.with_alpha(8),
            background: paper,
            paper,
            ..theme.clone()
        };
        self.description(v);
        self.shop.theme = theme;
        (self.x, self.width, self.room, self.color, self.face, self.weight, self.body, self.tone) = old;
    }

    pub(super) fn api(&mut self, a: &Api) {
        let k = self.shop.k;
        // Its measures go by the room there is, not by the measure of a text.
        let (rx, rw) = self.room;
        let all = rw.min(self.px(1460.0));
        let x = rx + (rw - all) / 2.0 + self.px(SIDE);
        let w = all - 2.0 * self.px(SIDE);
        let room = rw / k;
        if let Api::Operation { part, .. } = a {
            self.newer = !part.doc.is_two();
        }
        match a {
            Api::Wrong(v) => self.wrong(v, x, w),
            Api::Title(Part { doc, .. }) => {
                let empty = Value::Map(vec![]);
                let info = doc.root.get("info").unwrap_or(&empty);
                let name = &info.get("title").map(openapi::sample::shown).unwrap_or_default();
                let version = info.get("version").map(openapi::sample::shown).unwrap_or_default();
                let kind = doc.root.get("openapi").map_or("OAS 2.0".into(), |v| format!("OAS {}", v.scalar().splitn(3, '.').take(2).collect::<Vec<_>>().join(".")));
                let about = &doc.about(info);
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
                let based = doc.is_two() && (doc.root.text("host").is_some() || doc.root.text("basePath").is_some());
                if based {
                    let style = self.fixed(12.0, 300, INK);
                    let base = format!("[ Base URL: {}{} ]", doc.root.text("host").unwrap_or_default(), doc.root.text("basePath").unwrap_or_default());
                    let (_, h) = self.say(&base, style, x, self.y, Some(w), Align::Start);
                    self.y += h;
                }
                let line = self.sans(14.0, 400, INK);
                if let Some(s) = info.text("summary").filter(|_| doc.is_new()) {
                    self.y += self.px(14.0);
                    let (_, h) = self.say(s, line, x, self.y, Some(w), Align::Start);
                    self.y += h;
                }
                if !about.is_empty() {
                    self.y += self.px(20.0);
                    self.words(about, x, w, Tone::INFO);
                }
                let facts = self.facts(doc, info);
                if !facts.is_empty() {
                    self.y += self.px(if about.is_empty() { 20.0 } else { 16.0 });
                    for (i, f) in facts.iter().enumerate() {
                        if i > 0 {
                            self.y += self.px(if f.starts_with("Send email to ") { 3.0 } else { 8.0 });
                        }
                        let (_, h) = self.say(f, line, x, self.y, Some(w), Align::Start);
                        self.y += h;
                    }
                }
                self.y += self.px(50.0);
            }
            Api::Bar(Part { doc, .. }) => self.bar(doc, rx, rw, x, w),
            Api::Tag { name, about, more } => {
                let id = tag_id(name);
                let open = self.is_open(id, true);
                let top = self.y;
                let title = self.sans(24.0, 700, INK);
                let half = if about.is_empty() { w - self.px(72.0) } else { (w - self.px(72.0)) / 2.0 };
                let first = self.out.items.len();
                let (tw, th) = self.say(name, title, x + self.px(10.0), top + self.px(10.0), Some(half), Align::Start);
                let ends = self.out.items.len();
                let mut h = th;
                if !about.is_empty() {
                    let left = x + self.px(20.0) + tw;
                    // With the room of a paragraph around it.
                    let old = self.go(top + self.px(24.0));
                    let own = if more.is_empty() { x + w - self.px(62.0) - left } else { (x + w - self.px(62.0) - left) * 0.6 };
                    self.words(about, left, own, Tone::TAG);
                    h = h.max(self.y - top + self.px(4.0));
                    self.y = old;
                    // The name stands in the middle of its row.
                    for i in &mut self.out.items[first..ends] {
                        i.rect.y += (h - th) / 2.0;
                    }
                }
                if !more.is_empty() {
                    let small = self.sans(14.0, 400, INK);
                    let least = (w - self.px(72.0)) * 0.3;
                    let mw = self.wide(more, small).min(least);
                    let (_, mh) = self.say(more, small, x + w - self.px(56.0) - mw, top + self.px(10.0) + ((h - self.px(21.0)) / 2.0).max(0.0), Some(least), Align::Start);
                    h = h.max(mh);
                }
                let line = top + h + self.px(20.0);
                self.chevron(x + w - self.px(46.0), top + self.px(10.0) + h / 2.0 - self.px(11.7), if open { Way::Up } else { Way::Down }, Color::BLACK);
                self.fill(Rect::new(x, line, w, k), 0.0, INK.with_alpha(77));
                self.folds(Rect::new(x, top, w, line - top), id, open);
                self.y = line + k + self.px(5.0);
            }
            Api::Operation { tag, method, path, at, part } => {
                if tag != "webhooks" && !self.is_open(tag_id(tag), true) {
                    return;
                }
                let doc = part.doc.clone();
                let op = doc.operation(at);
                let id = operation_id(tag, method, path);
                self.operation(&doc, &op, &openapi::start(&format!("/{}", at.join("/"))), id, method, path, x, w, room);
                self.y += self.px(15.0);
            }
            Api::Webhooks => {
                let style = self.sans(24.0, 700, INK);
                self.y += self.px(20.0);
                let (_, h) = self.say("Webhooks", style, x, self.y, Some(w), Align::Start);
                self.y += h + self.px(20.0);
            }
            Api::Nothing => {
                let style = self.sans(18.72, 700, INK);
                let (_, h) = self.say("No operations defined in spec!", style, x, self.y - self.px(1.5), Some(w), Align::Start);
                self.y += h;
            }
            Api::Models(Part { doc, .. }) => self.models(&doc.clone(), x, w),
        }
        self.menus();
    }

    /// What is wrong in the document, over everything else.
    fn wrong(&mut self, v: &[(String, String)], x: f32, w: f32) {
        self.y += self.px(20.0);
        let (top, n, pad) = (self.y, self.out.items.len(), self.px(22.0));
        let open = !self.shop.told(WRONG) || self.shop.print;
        let red = Color::rgb(0xf9, 0x3e, 0x3e);
        let title = self.sans(20.0, 700, INK);
        self.say("Errors", title, x + pad, top + self.px(12.0), None, Align::Start);
        let bold = self.sans(14.0, 700, INK);
        let button = Rect::new(x + w - pad - self.px(78.0), top + self.px(12.0), self.px(78.0), self.px(30.0));
        if !self.shop.print {
            self.item(button, Shape::Edge { radius: self.px(4.0), width: self.px(2.0), color: Color::rgb(0x88, 0x88, 0x88) });
            let word = if open { "Hide" } else { "Show" };
            let left = (button.w - self.wide(word, bold)) / 2.0;
            self.say(word, bold, button.x + left, button.y + self.px(4.5), None, Align::Start);
            self.folds(button, WRONG, !open);
        }
        self.y = top + self.px(62.0);
        if open {
            let (small, line) = (self.fixed(11.0, 700, INK), self.fixed(16.0, 400, INK));
            let head = self.fixed(14.0, 700, INK);
            for (at, what) in v {
                let (hw, h) = self.say("Resolver error", head, x + pad, self.y, None, Align::Start);
                let (_, ah) = self.say(&format!("at {at}"), small, x + pad + hw + self.px(7.0), self.y + self.px(3.0), Some(w - 2.0 * pad - hw - self.px(7.0)), Align::Start);
                self.y += h.max(ah + self.px(3.0));
                let (_, h) = self.say(what, line, x + pad, self.y, Some(w - 2.0 * pad), Align::Start);
                self.y += h + self.px(9.0);
            }
            self.y += self.px(20.0);
        }
        let r = Rect::new(x, top, w, self.y - top);
        self.item(r, Shape::Edge { radius: self.px(4.0), width: self.px(2.0), color: red });
        self.out.items.insert(n, Item { rect: r, shape: Shape::Fill { radius: self.px(4.0), color: red.with_alpha(26) }, pane: None });
    }

    /// What stands under the description. 1.1.1 has links there; here the addresses are words.
    fn facts(&self, doc: &Doc, info: &Value) -> Vec<String> {
        let mut v = vec![];
        if let Some(t) = info.text("termsOfService") {
            v.push(format!("Terms of service: {t}"));
        }
        if let Some(c) = info.get("contact") {
            let name = c.get("name").map_or("the developer".into(), openapi::sample::shown);
            if let Some(url) = c.text("url") {
                v.push(format!("{name} - Website: {url}"));
            }
            if let Some(mail) = c.text("email") {
                v.push(format!("{} {name}: {mail}", if c.text("url").is_some() { "Send email to" } else { "Contact" }));
            }
        }
        if let Some(l) = info.get("license").filter(|l| !l.entries().is_empty()) {
            let name = l.get("name").map_or("License".into(), openapi::sample::shown);
            v.push([Some(name.as_str()), l.text("url")].into_iter().flatten().collect::<Vec<_>>().join(": "));
        }
        if let Some(d) = doc.root.get("externalDocs").filter(|d| d.text("url").is_some()) {
            v.push(openapi::more_words(d));
        }
        if let Some(d) = doc.root.text("jsonSchemaDialect").filter(|_| doc.is_new()) {
            v.push(format!("JSON Schema dialect: {d}"));
        }
        v
    }

    /// The band with the servers, or the schemes of Swagger 2.0, and what says who may use the API.
    fn bar(&mut self, doc: &Doc, rx: f32, rw: f32, x: f32, w: f32) {
        let k = self.shop.k;
        let band = self.y;
        let at = self.out.items.len();
        let schemes: Vec<String> = doc.root.list("schemes").iter().map(Value::scalar).collect();
        let servers = doc.root.list("servers");
        let label = self.sans(12.0, 700, INK);
        let old = doc.is_two() && !schemes.is_empty();
        self.y += self.px(if old { 15.0 } else { 33.0 });
        let right = if doc.has_locks() { self.px(160.0) } else { 0.0 };
        if old {
            self.say("Schemes", label, x, self.y, None, Align::Start);
            let upper: Vec<String> = schemes.iter().map(|s| s.to_uppercase()).collect();
            self.choice(&upper, sub(MODELS, "schemes"), x, self.y + self.px(18.0), 130.0, w - right, INK);
            self.y += self.px(48.0);
        } else if !doc.is_two() && !servers.is_empty() {
            self.say("Servers", label, x, self.y, None, Align::Start);
            let all: Vec<String> = servers.iter().map(|s| [s.text("url"), s.text("description")].into_iter().flatten().collect::<Vec<_>>().join(" - ")).collect();
            let id = sub(MODELS, "servers");
            self.choice(&all, id, x, self.y + self.px(20.0), 145.0, w - right, INK);
            self.y += self.px(50.0);
            let s = &servers[self.shop.picked(id).min(servers.len() - 1)];
            self.server(s, id, x, w - right);
        } else {
            self.y += self.px(20.0);
        }
        self.y += self.px(30.0);
        if doc.has_locks() {
            let green = Color::rgb(0x49, 0xcc, 0x90);
            let style = self.sans(14.0, 700, green);
            let tw = self.wide("Authorize", style);
            let r = Rect::new(x + w - self.px(25.0 + 62.0) - tw, band + (self.y - band) / 2.0 - self.px(17.5), tw + self.px(25.0 + 62.0), self.px(35.0));
            self.item(r, Shape::Edge { radius: self.px(4.0), width: self.px(2.0), color: green });
            self.say("Authorize", style, r.x + self.px(25.0), r.y + self.px(7.0), None, Align::Start);
            self.lock(r.right() - self.px(42.0), r.y + self.px(7.0), green);
            let shown = self.shop.told(LOCKS) && !self.shop.print;
            self.folds(r, LOCKS, shown);
            if shown {
                self.locks(doc, x, w);
            }
        }
        let r = Rect::new(rx, band, rw, self.y - band);
        let n = self.out.items.len();
        for (out, down, a) in [(k, k, 10), (0.0, 2.0 * k, 10), (0.0, k, 30)] {
            self.fill(Rect::new(r.x - out, r.y + k, r.w + 2.0 * out, r.h - k + down), 0.0, Color::BLACK.with_alpha(a));
        }
        self.fill(r, 0.0, Color::WHITE);
        self.out.items[at..].rotate_left(n - at);
        self.y += self.px(20.0);
    }
    /// The parts of a server's address that can be chosen.
    fn server(&mut self, s: &Value, id: u64, x: f32, w: f32) {
        let own = s.map("variables");
        if own.is_empty() {
            return;
        }
        let picked: Vec<(String, Vec<String>, String)> = own
            .iter()
            .map(|(n, v)| {
                let all: Vec<String> = v.list("enum").iter().map(Value::scalar).collect();
                let first = v.get("default").map(Value::scalar).unwrap_or_default();
                // The one that counts unless another is chosen comes first in the list of choices.
                let at = all.iter().position(|a| *a == first);
                let now = self.shop.picks.get(&sub(id, n)).copied().or(at).unwrap_or(0);
                let value = all.get(now).cloned().unwrap_or(first);
                (n.clone(), all, value)
            })
            .collect();
        let mut url = s.text("url").unwrap_or_default().to_owned();
        for (n, _, v) in &picked {
            url = url.replace(&format!("{{{n}}}"), v);
        }
        self.y += self.px(35.0);
        let line = self.sans(16.0, 400, INK);
        let (lw, _) = self.say("Computed URL:", line, x, self.y, None, Align::Start);
        let code = self.fixed(16.0, 400, INK);
        let (_, h) = self.say(&url, code, x + lw + self.px(20.0), self.y, Some(w - lw - self.px(20.0)), Align::Start);
        self.y += h + self.px(36.0);
        let bold = self.sans(16.0, 700, INK);
        let (_, h) = self.say("Server variables", bold, x, self.y, None, Align::Start);
        self.y += h + self.px(31.0);
        let first = picked.iter().map(|p| self.wide(&p.0, line)).fold(self.px(80.0), f32::max) + self.px(16.0);
        for (n, all, v) in &picked {
            let (_, h) = self.say(n, line, x, self.y + self.px(3.0), None, Align::Start);
            if all.is_empty() {
                let r = Rect::new(x + first, self.y, self.px(180.0).max(self.wide(v, line) + self.px(24.0)), self.px(32.0));
                self.input(r, v, false);
            } else {
                let at = all.iter().position(|a| a == v).unwrap_or(0);
                self.shop.picks.entry(sub(id, n)).or_insert(at);
                self.choice(all, sub(id, n), x + first, self.y, 0.0, w - first, INK);
            }
            self.y += h.max(self.px(32.0)) + self.px(10.0);
        }
    }
    /// Who may use the API, which 1.1.1 says in a window over the page.
    fn locks(&mut self, doc: &Doc, x: f32, w: f32) {
        let (bold, line) = (self.sans(16.0, 700, INK), self.sans(14.0, 400, INK));
        let code = self.fixed(14.0, 600, INK);
        for (i, (name, l)) in doc.locks().iter().enumerate() {
            if i > 0 {
                self.fill(Rect::new(x, self.y, w, self.shop.k), 0.0, INK.with_alpha(40));
            }
            self.y += self.px(15.0);
            let l = doc.follow(l).into_owned();
            let kind = l.text("type").unwrap_or_default();
            let mut facts: Vec<(&str, String)> = vec![];
            let said = match kind {
                "apiKey" => {
                    facts.push(("Name:", l.text("name").unwrap_or_default().into()));
                    facts.push(("In:", l.text("in").unwrap_or_default().into()));
                    "apiKey".into()
                }
                "basic" => "http, Basic".into(),
                "http" => match l.text("scheme").unwrap_or_default().to_lowercase().as_str() {
                    "basic" => "http, Basic".into(),
                    "bearer" => "http, Bearer".into(),
                    other => format!("http, {other}"),
                },
                "oauth2" => "OAuth2".into(),
                "openIdConnect" => {
                    facts.push(("OpenID Connect URL:", l.text("openIdConnectUrl").unwrap_or_default().into()));
                    "OpenID Connect".into()
                }
                other => other.to_owned(),
            };
            let (_, h) = self.say(&format!("{name} ({said})"), bold, x, self.y, Some(w), Align::Start);
            self.y += h + self.px(5.0);
            let about = doc.about(&l);
            if !about.is_empty() {
                self.words(&about, x, w, Tone::TAG);
                self.y += self.px(8.0);
            }
            let mut scopes: Vec<(String, String)> = vec![];
            let flows: Vec<(String, Value)> = if doc.is_two() { l.text("flow").map(|f| (f.to_owned(), l.clone())).into_iter().collect() } else { l.map("flows").to_vec() };
            for (n, f) in &flows {
                facts.push(("Flow:", n.clone()));
                for (k, t) in [("authorizationUrl", "Authorization URL:"), ("tokenUrl", "Token URL:"), ("refreshUrl", "Refresh URL:")] {
                    if let Some(u) = f.text(k) {
                        facts.push((t, u.into()));
                    }
                }
                for (n, about) in f.map("scopes") {
                    if !scopes.iter().any(|s| s.0 == *n) {
                        scopes.push((n.clone(), openapi::sample::shown(about)));
                    }
                }
            }
            for (n, t) in &facts {
                let (nw, _) = self.say(n, line, x, self.y, None, Align::Start);
                let (_, h) = self.say(t, code, x + nw + self.px(6.0), self.y, Some(w - nw - self.px(6.0)), Align::Start);
                self.y += h + self.px(4.0);
            }
            if !scopes.is_empty() {
                let (_, h) = self.say("Scopes:", self.sans(14.0, 700, INK), x, self.y + self.px(4.0), None, Align::Start);
                self.y += h + self.px(8.0);
            }
            for (n, about) in &scopes {
                let (_, h) = self.say(n, code, x + self.px(20.0), self.y, Some(w - self.px(20.0)), Align::Start);
                self.y += h;
                if !about.is_empty() {
                    let (_, h) = self.say(about, line, x + self.px(20.0), self.y, Some(w - self.px(20.0)), Align::Start);
                    self.y += h;
                }
                self.y += self.px(6.0);
            }
            self.y += self.px(15.0);
        }
    }
    /// A padlock in a square of 20.
    fn lock(&mut self, x: f32, y: f32, color: Color) {
        let d = self.px(20.0);
        self.item(Rect::new(x, y, d, d), Shape::Lock(color));
    }

    /// A place to press that opens or closes a part.
    fn folds(&mut self, r: Rect, id: u64, open: bool) {
        self.out.hot.push((r, Action::Fold(id)));
        self.out.open.push((id, open));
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
    /// How wide the fields of an operation are at least. In a narrow page they take the room that is there for them.
    fn least(&self, whole: f32) -> f32 {
        let k = self.shop.k;
        match self.room.1 / k {
            r if r <= 640.0 => whole / k,
            r if r <= 768.0 => 180.0,
            _ => 230.0,
        }
    }
    /// A field with one of several choices. Its list opens over the page. Gives which one is chosen, and how wide it is.
    #[allow(clippy::too_many_arguments)]
    fn choice(&mut self, options: &[String], id: u64, x: f32, y: f32, least: f32, most: f32, edge: Color) -> (usize, f32) {
        self.choice_within(options, id, x, y, least, most, edge, 2.0)
    }
    #[allow(clippy::too_many_arguments)]
    fn choice_within(&mut self, options: &[String], id: u64, x: f32, y: f32, least: f32, most: f32, edge: Color, line: f32) -> (usize, f32) {
        let style = self.sans(14.0, 700, INK);
        let now = self.shop.picked(id).min(options.len().saturating_sub(1));
        let widest = options.iter().map(|o| self.wide(o, style)).fold(0.0, f32::max);
        let w = (widest + self.px(54.0)).max(self.px(least)).min(most);
        let r = Rect::new(x, y, w, self.px(26.0 + 2.0 * line));
        self.fill(Rect::new(x, y + self.px(1.0), w, r.h), 4.0, Color::BLACK.with_alpha(40));
        self.fill(r, 4.0, Color::rgb(0xf7, 0xf7, 0xf7));
        self.item(r, Shape::Edge { radius: self.px(4.0), width: self.px(line), color: if edge == INK { Color::rgb(0x41, 0x44, 0x4e) } else { edge } });
        let text = options.get(now).map_or("", String::as_str);
        let room = w - self.px(50.0);
        let shown = self.short(text, style, room);
        self.say(&shown, style, x + self.px(10.0 + line), y + self.px(2.5 + line), None, Align::Start);
        let d = self.px(20.0);
        self.item(Rect::new(r.right() - self.px(30.0 + line), y + self.px(2.7 + line), d, d), Shape::Tick { to: Way::Down, color: Color::BLACK });
        if options.len() > 1 && !self.shop.print {
            let shown = self.shop.told(list_of(id));
            self.folds(r, list_of(id), shown);
            if shown {
                self.menus.push(Menu { at: r, options: options.to_vec(), id, picked: now });
            }
        }
        (now, w)
    }
    /// One of several values that is shown and can't be changed, as nothing is sent.
    fn value(&mut self, text: &str, widest: f32, x: f32, y: f32, most: f32) {
        let color = Color::rgb(166, 168, 171);
        let style = self.sans(14.0, 700, color);
        let r = Rect::new(x, y, (widest + self.px(54.0)).max(self.px(self.least(most))).min(most), self.px(28.0));
        self.fill(Rect::new(x, y + self.px(1.0), r.w, r.h), 4.0, Color::BLACK.with_alpha(24));
        self.fill(r, 4.0, Color::rgb(0xf6, 0xf9, 0xfb));
        self.item(r, Shape::Edge { radius: self.px(4.0), width: self.shop.k, color });
        let shown = self.short(text, style, r.w - self.px(50.0));
        self.say(&shown, style, x + self.px(11.0), y + self.px(3.5), None, Align::Start);
        let d = self.px(20.0);
        self.item(Rect::new(r.right() - self.px(31.0), y + self.px(3.7), d, d), Shape::Tick { to: Way::Down, color: Color::BLACK });
    }
    /// As much of a text as fits.
    fn short(&self, s: &str, style: SpanStyle, room: f32) -> String {
        if self.wide(s, style) <= room {
            return s.into();
        }
        let c: Vec<char> = s.chars().collect();
        let (mut a, mut b) = (0, c.len());
        while a < b {
            let m = (a + b).div_ceil(2);
            if self.wide(&(c[..m].iter().collect::<String>() + "…"), style) <= room { a = m } else { b = m - 1 }
        }
        c[..a].iter().collect::<String>() + "…"
    }
    fn menus(&mut self) {
        for m in std::mem::take(&mut self.menus) {
            let style = self.sans(14.0, 400, INK);
            let line = self.px(26.0);
            let r = Rect::new(m.at.x, m.at.bottom() + self.px(2.0), m.at.w, line * m.options.len() as f32 + self.px(8.0));
            // Presses beside it do not go to what lies under it.
            self.shadow(r, 4.0);
            self.fill(r, 4.0, Color::WHITE);
            self.item(r, Shape::Edge { radius: self.px(4.0), width: self.shop.k, color: Color::rgb(0x8a, 0x8d, 0x95) });
            for (i, o) in m.options.iter().enumerate() {
                let row = Rect::new(r.x + self.px(1.0), r.y + self.px(4.0) + line * i as f32, r.w - self.px(2.0), line);
                if i == m.picked {
                    self.fill(row, 0.0, Color::rgb(0xe3, 0xec, 0xf7));
                }
                let shown = self.short(o, style, row.w - self.px(20.0));
                self.say(&shown, style, row.x + self.px(11.0), row.y + self.px(2.5), None, Align::Start);
                self.out.hot.push((row, Action::Pick(m.id, i)));
            }
            self.y = self.y.max(r.bottom() + self.px(6.0));
        }
    }

    /// A path that is too long goes on in another line before one of its slashes.
    fn lines_of(&self, path: &str, style: SpanStyle, width: f32) -> String {
        let (mut out, mut line) = (String::with_capacity(path.len() + 4), String::new());
        for (i, part) in path.split('/').enumerate() {
            let part = if i > 0 { format!("/{part}") } else { part.to_owned() };
            if !line.is_empty() && self.wide(&format!("{line}{part}"), style) > width {
                out += &std::mem::take(&mut line);
                out.push('\n');
            }
            line += &part;
        }
        out + &line
    }

    #[allow(clippy::too_many_arguments)]
    fn operation(&mut self, doc: &Doc, op: &Value, seen: &Seen, id: u64, method: &str, path: &str, x: f32, w: f32, room: f32) {
        let k = self.shop.k;
        let gone = op.is("deprecated");
        let about = &op.get("summary").map(openapi::sample::shown).unwrap_or_default();
        // As on any page, lines and gaps in a text are one space.
        let about = &about.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        let locks = op.list("security");
        let locked = !locks.is_empty() && !(locks.len() == 1 && locks[0].entries().is_empty());
        // One who may do without a key is let in already.
        let free = locks.iter().any(|l| l.entries().is_empty());
        let open = self.is_open(id, false);
        let color = if gone { Color::rgb(0xeb, 0xeb, 0xeb) } else { method_color(method) };
        let (top, at) = (self.y, self.out.items.len());
        let small = room <= 768.0;
        let name = self.sans(if small { 12.0 } else { 14.0 }, 700, Color::WHITE);
        let mut way = self.fixed(if small { 12.0 } else { 16.0 }, 600, INK);
        way.strike = gone;
        let words = self.sans(13.0, 400, INK);
        let left = x + k + self.px(5.0 + 80.0 + 10.0);
        let text = w - 2.0 * k - self.px(10.0 + 80.0 + 20.0 + 32.0 + if locked { 30.0 } else { 0.0 });
        let (pw, dw) = (self.wide(path, way), self.wide(about, words));
        let path = &self.lines_of(path, way, text);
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
        if locked {
            self.lock(x + w - k - self.px(5.0 + 6.0 + 20.0 + 30.0), middle - self.px(10.0), Color::BLACK.with_alpha(if free { 255 } else { 102 }));
        }
        self.y = top + 2.0 * k + self.px(10.0) + inner;
        self.folds(Rect::new(x, top, w, self.y - top), id, open);
        if open {
            self.fill(Rect::new(x, self.y - k, w, k), 0.0, color);
            self.inside(doc, op, seen, id, x + k, w - 2.0 * k, room, color);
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
        if gone {
            // All of it is pale.
            self.fill(r, 4.0, paper.with_alpha(102));
        }
    }

}
