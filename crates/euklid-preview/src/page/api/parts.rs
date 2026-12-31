//! What stands in an operation: its parameters, what is sent and what comes back.
use super::*;
use super::notes::columns;
use crate::openapi::sample::{self, Example, Sides};

/// The model of something, as deep as it opens by itself, and the members that count on its side.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub sides: Sides,
    pub deep: usize,
}

/// What a parameter can be given.
enum Field {
    Text { value: String, hint: String },
    Choice(Vec<String>, String),
    /// Several of these.
    Choices(Vec<String>, Vec<String>),
    Lines(Vec<String>),
    File,
    Area(String),
}

const DIM: Color = Color::rgb(0x88, 0x88, 0x88);

impl Flow<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn inside(&mut self, doc: &Doc, op: &Value, seen: &Seen, id: u64, x: f32, w: f32, room: f32, color: Color) {
        let pad = self.px(20.0);
        let small = self.sans(12.0, 700, INK);
        if op.is("deprecated") {
            self.y += self.px(15.0);
            let (_, h) = self.say("Warning: Deprecated", small, x + pad, self.y, None, Align::Start);
            self.y += h + self.px(5.0);
        }
        let about = doc.about(op);
        if !about.is_empty() {
            self.y += self.px(if op.is("deprecated") { 44.0 } else { 29.0 });
            self.words(&about, x + pad, w - 2.0 * pad, Tone::OPERATION);
            self.y += self.px(34.0);
        }
        if let Some((d, url)) = op.get("externalDocs").and_then(|d| Some((d, d.text("url")?))) {
            self.y += self.px(if about.is_empty() { 15.0 } else { 30.0 });
            let (_, h) = self.say("Find more details", small, x + pad, self.y, None, Align::Start);
            self.y += h + self.px(5.0);
            let own = doc.about(d);
            if !own.is_empty() {
                self.y += self.px(24.0);
                self.words(&own, x + pad, w - 2.0 * pad, Tone::OPERATION);
                self.y += self.px(14.0);
            }
            let style = self.sans(12.0, 400, INK);
            let (_, h) = self.say(url, style, x + pad, self.y, Some(w - 2.0 * pad), Align::Start);
            self.y += h + self.px(20.0);
        }
        let back = op.map("callbacks");
        let tab = sub(id, "callbacks");
        let called = !doc.is_two() && !back.is_empty() && self.shop.told(tab) && !self.shop.print;
        self.head(x, w, &["Parameters", "Callbacks"][..if back.is_empty() || doc.is_two() { 1 } else { 2 }], called as usize, tab, color);
        if called {
            self.y += self.px(15.0);
            for (name, c) in back {
                let title = self.sans(18.0, 700, INK);
                let (_, h) = self.say(name, title, x + pad, self.y, Some(w - 2.0 * pad), Align::Start);
                self.y += h + self.px(12.0);
                let c = doc.open(c, seen);
                for (path, item) in c.v.entries() {
                    let item = doc.open(item, &c.seen);
                    for (method, o) in item.v.entries().iter().filter(|o| openapi::is_method(&o.0) && o.1.is_map()) {
                        let own = sub(sub(id, name), &format!("{method} {path}"));
                        self.operation(doc, o, &item.seen, own, method, path, x + pad, w - 2.0 * pad, room - 80.0);
                        self.y += self.px(15.0);
                    }
                }
            }
            self.y += self.px(10.0);
        } else {
            self.params(doc, op, seen, id, x, w);
            if let Some(b) = op.get("requestBody").filter(|b| !doc.is_two() && b.truthy()) {
                let b = doc.open(b, seen);
                self.sent(doc, &b.v, &b.seen, sub(id, "body"), x, w);
            }
        }
        self.y += self.px(if !doc.is_two() && op.get("requestBody").is_some() { 0.0 } else { 40.0 });
        self.answers(doc, op, seen, id, x, w);
    }

    /// A band with a title, or with several to change between. Gives the height at which something can stand at its right.
    fn head(&mut self, x: f32, w: f32, titles: &[&str], now: usize, id: u64, color: Color) -> f32 {
        let band = Rect::new(x, self.y, w, self.px(50.0));
        self.fill(Rect::new(x, band.bottom(), w, self.px(2.0)), 0.0, Color::BLACK.with_alpha(16));
        self.fill(band, 0.0, Color::WHITE.with_alpha(204));
        let style = self.sans(14.0, 700, INK);
        let mut at = x + self.px(20.0);
        for (i, t) in titles.iter().enumerate() {
            let tw = self.wide(t, style);
            self.say(t, style, at, self.y + self.px(15.0), None, Align::Start);
            if *t == "Parameters" && now == 0 && self.newer || i > 0 && now == i {
                let line = tw * 1.2;
                self.fill(Rect::new(at + (tw - line) / 2.0, band.bottom() - self.px(6.0), line, self.px(4.0)), 0.0, color);
            }
            if titles.len() > 1 && now != i {
                self.folds(Rect::new(at - self.px(10.0), self.y, tw + self.px(20.0), band.h), id, now == 1);
            }
            at += tw + self.px(if i == 0 { 40.0 } else { 80.0 });
        }
        self.y = band.bottom();
        band.y + self.px(10.0)
    }

    fn params(&mut self, doc: &Doc, op: &Value, seen: &Seen, id: u64, x: f32, w: f32) {
        let pad = self.px(20.0);
        // Together by where they stand, the places as they turn up.
        let mut all: Vec<(String, Vec<openapi::Open>)> = vec![];
        for p in op.list("parameters").iter().filter(|p| p.is_map()) {
            let p = doc.open(p, seen);
            let place = p.v.get("in").map_or("undefined".into(), Value::scalar);
            match all.iter_mut().find(|a| a.0 == place) {
                Some(a) => a.1.push(p),
                None => all.push((place, vec![p])),
            }
        }
        if all.is_empty() {
            let style = self.sans(14.0, 400, INK);
            self.y += self.px(15.0);
            let (_, h) = self.say("No parameters", style, x + pad, self.y, None, Align::Start);
            self.y += h + self.px(20.0);
            return;
        }
        self.y += pad;
        let (bx, bw) = (x + pad, w - 2.0 * pad);
        let v: Vec<(String, openapi::Open)> = all.into_iter().flat_map(|(n, v)| v.into_iter().map(move |p| (n.clone(), p))).collect();
        let rows: Vec<Row> = v.iter().map(|(place, p)| Row::of(doc, place, p)).collect();
        let first = self.names(&rows, 96.0, bw);
        self.heads(&[("Name", bx, 12.0), ("Description", bx + first, 12.0)], bx, bw);
        for (r, (place, p)) in rows.iter().zip(&v) {
            let top = self.y + self.px(10.0);
            let bottom = self.name(r, bx, top, first);
            self.y = top;
            let own = sub(sub(id, place), &r.name);
            let (dx, dw) = (bx + first, bw - first);
            let mut first = r.about.is_empty();
            self.words(&r.about, dx, dw, Tone::PARAMETER);
            if r.about.len() > 1 && r.facts.is_empty() && matches!(r.about.last(), Some(Block { kind: Kind::Paragraph(..), .. })) {
                self.y += self.px(16.0);
            }
            for (n, t) in &r.facts {
                if !std::mem::take(&mut first) {
                    self.y += self.px(16.0);
                }
                let mut line = Rich::default();
                line.push(n, &[Mark::Italic]);
                line.push(&format!(" : {t}"), &[]);
                let (_, h) = self.say_rich(&line, self.sans(16.0, 400, INK), dx, self.y, Some(dw), Align::Start);
                self.y += h;
            }
            if !r.facts.is_empty() && !(r.about.is_empty() && r.facts.len() == 1) {
                self.y += self.px(16.0);
            }
            self.given(doc, op, place, p, own, dx, dw);
            self.y = self.y.max(bottom + self.px(10.0));
        }
        self.y += pad;
    }
    /// How much room the names of a table take.
    fn names(&self, v: &[Row], least: f32, w: f32) -> f32 {
        let style = self.fixed(12.0, 600, INK);
        let name = self.sans(16.0, 400, INK);
        let widest = v.iter().map(|r| {
            let more = if r.required { self.px(73.0) } else { 0.0 };
            (self.wide(&r.name, SpanStyle { weight: if r.required { 700 } else { 400 }, ..name }) + more).max(self.wide(&format!("{}{}", r.kind, r.format), style))
        });
        widest.fold(self.px(least), f32::max).min(w * 0.5)
    }
    fn name(&mut self, r: &Row, x: f32, y: f32, first: f32) -> f32 {
        let mut y = y;
        let color = if r.gone { INK.with_alpha(128) } else { INK };
        let style = SpanStyle { weight: if r.required { 700 } else { 400 }, ..self.sans(16.0, 400, color) };
        let (nw, h) = if r.name.is_empty() { (0.0, -self.px(5.0)) } else { self.say(&r.name, style, x, y, Some(first), Align::Start) };
        if r.required {
            let red = self.sans(16.0, 700, Color::rgb(255, 0, 0));
            let (sw, _) = self.say("*", red, x + nw + self.px(4.0), y, None, Align::Start);
            let small = self.sans(10.0, 700, Color::rgb(255, 0, 0).with_alpha(153));
            self.own_words("required", small, x + nw + sw + self.px(9.0), y - self.px(1.0));
        }
        y += h + self.px(5.0);
        let mut kind = Rich::plain(&r.kind);
        kind.push(&r.format, &[Mark::Color(Color::rgb(0x60, 0x60, 0x60))]);
        let style = self.fixed(12.0, 600, INK);
        if !kind.text.is_empty() {
            let (_, h) = self.say_rich(&kind, style, x, y, Some(first), Align::Start);
            y += h + self.px(5.0);
        }
        let mut lean = self.fixed(12.0, 600, Color::rgb(0x80, 0x80, 0x80));
        lean.italic = true;
        if r.gone {
            let red = SpanStyle { color: Color::rgb(255, 0, 0), ..lean };
            let (_, h) = self.say("deprecated", red, x, y, None, Align::Start);
            y += h;
        }
        if !r.place.is_empty() {
            let (_, h) = self.say(&format!("({})", r.place), lean, x, y, None, Align::Start);
            y += h;
        }
        y
    }
    /// Words that are a picture there: they are seen and not selected.
    pub(super) fn own_words(&mut self, s: &str, style: SpanStyle, x: f32, y: f32) {
        let l = Rc::new(self.shape(&Rich::plain(s), style, None, Align::Start, 1.5));
        let at = self.out.text.len();
        self.item(Rect::new(x, y, l.width(), l.height()), Shape::Text { layout: l, range: at..at, own: Some(s.into()) });
    }

    /// What a parameter takes: its examples, a field with the value it would start with, or a tree.
    #[allow(clippy::too_many_arguments)]
    fn given(&mut self, doc: &Doc, op: &Value, place: &str, p: &openapi::Open, id: u64, x: f32, w: f32) {
        let empty = Value::Map(vec![]);
        if doc.is_two() && place == "body" {
            let body = p.v.get("schema").unwrap_or(&empty);
            let media: Vec<String> = op.list("consumes").iter().map(Value::scalar).collect();
            let media = if media.is_empty() { vec!["application/json".into()] } else { media };
            let pick = sub(id, "media");
            let now = &media[self.shop.picked(pick).min(media.len() - 1)];
            let xml = now.to_lowercase().contains("xml");
            let e = sample::example(doc, Some((body, &p.seen)), if xml { "xml" } else { "" }, Sides { read: false, write: true }, None);
            let look = Look { sides: Sides { read: false, write: true }, deep: 2 };
            self.y += self.px(4.0);
            let shown = self.sample(doc, e.as_ref(), p.v.get("schema").map(|s| (s, &p.seen)), look, id, x, w);
            if shown {
                self.y += self.px(8.0);
                let style = self.sans(12.0, 700, INK);
                self.say("Parameter content type", style, x, self.y, None, Align::Start);
                self.choice_within(&media, pick, x, self.y + self.px(21.0), self.least(w), w, INK, 1.0);
                self.y += self.px(51.0 + 11.0);
            }
            return;
        }
        let (schema, media) = schema_of(doc, &p.v);
        let schema = schema.unwrap_or(&empty);
        let o = doc.open(schema, &p.seen);
        let joined = if doc.is_two() { o.v.clone() } else { std::borrow::Cow::Owned(sample::first_choice(doc, &o.v, &o.seen)) };
        let kind = sample::kind(doc, &joined);
        let items = joined.get("items").map(|i| doc.open(i, &o.seen));
        let item_kind = items.as_ref().map_or("string".into(), |i| sample::kind(doc, &i.v));
        let tree = kind == "object" || item_kind == "object";
        // The examples that it can start with.
        let examples: Vec<(String, Value)> = if doc.is_two() { vec![] } else { p.v.map("examples").iter().map(|(n, e)| (n.clone(), doc.follow(e).into_owned())).collect() };
        let content = media.and_then(|m| p.v.get("content").and_then(|c| c.get(m)));
        let own = content.and_then(|c| c.get("example")).or(p.v.get("example")).or(joined.get("example")).or(joined.get("default")).or(p.v.get("default"));
        let mut chosen = None;
        if !examples.is_empty() {
            // It starts with the example that has the value the parameter starts with. A value that none of them has is
            // one more to pick.
            let pick = sub(id, "examples");
            let same = own.map(|v| examples.iter().position(|(_, e)| e.get("value").is_some_and(|x| x == v || sample::shown(x) == sample::shown(v))));
            let mut names = names(&examples);
            let more = same == Some(None);
            if more {
                names.insert(0, "[Modified value]".into());
            }
            self.shop.picks.entry(pick).or_insert(same.flatten().unwrap_or(0));
            self.y += self.px(10.0);
            let now = self.examples(&names, pick, true, x, w);
            chosen = if more { now.checked_sub(1) } else { Some(now) }.and_then(|i| examples.get(i)).map(|e| &e.1);
            self.y += self.px(10.0);
        }
        let sides = Sides { read: false, write: true };
        let start: Option<Value> = if doc.is_two() {
            p.v.get("x-example").or(joined.get("default")).cloned()
        } else {
            chosen.and_then(|e| e.get("value")).or(own).cloned()
        };
        let made = || sample::value(doc, &joined, &o.seen, sides).filter(|_| examples.is_empty());
        let plain = |v: &Value| match v {
            Value::List(_) | Value::Map(_) => v.json(0),
            v => sample::shown(v),
        };
        let list = |v: Value| match v {
            Value::List(l) => l,
            Value::Text(t) => match serde_json::from_str::<Value>(&t) {
                Ok(Value::List(l)) => l,
                _ => vec![],
            },
            _ => vec![],
        };
        let need = p.v.is("required");
        let option = |o: &Value| o.scalar();
        let format = joined.text("format").is_some();
        let several = matches!(schema.get("type"), Some(Value::List(l)) if l.len() > 1);
        let field = match kind.as_str() {
            "object" => Field::Area(start.or_else(made).map(|v| plain(&v)).unwrap_or_default()),
            "array" if several => Field::Area(start.map(|v| plain(&v)).unwrap_or_default()),
            "array" if !format => {
                let v = start.map(list).or_else(|| (item_kind == "object").then(made).flatten().map(list)).unwrap_or_default();
                let v: Vec<String> = v.iter().map(plain).collect();
                match items.as_ref().map(|i| i.v.list("enum")).filter(|e| !e.is_empty()) {
                    Some(e) => Field::Choices((!need).then(|| "--".into()).into_iter().chain(e.iter().map(option)).collect(), v),
                    None => Field::Lines(v),
                }
            }
            "boolean" if !format => {
                let mut all: Vec<String> = joined.list("enum").iter().map(option).collect();
                let own = !all.is_empty();
                if !own {
                    all = vec!["true".into(), "false".into()];
                }
                if !own || !need {
                    all.insert(0, "--".into());
                }
                Field::Choice(all, start.map(|v| plain(&v)).unwrap_or_default())
            }
            "file" => Field::File,
            _ => match joined.list("enum") {
                [] => Field::Text { value: start.map(|v| plain(&v)).unwrap_or_default(), hint: p.v.get("name").map(Value::scalar).unwrap_or_default() },
                e => Field::Choice((!need).then(|| "--".into()).into_iter().chain(e.iter().map(option)).collect(), start.map(|v| plain(&v)).unwrap_or_default()),
            },
        };
        if tree {
            let look = Look { sides: Sides::default(), deep: 2 };
            self.tabs(true, id, x, |f, as_tree| {
                if as_tree {
                    f.tree(doc, schema, &p.seen, look, sub(id, "model"), x, w);
                } else {
                    f.field(&field, x, w);
                }
            });
        } else {
            self.field(&field, x, w);
        }
        if let Some(e) = chosen {
            self.example_words(doc, e, Tone::PARAMETER, x, w);
        }
    }

    /// Fields are shown and not filled in: 1.1.1 sends nothing either.
    fn field(&mut self, f: &Field, x: f32, w: f32) {
        if !matches!(f, Field::Choice(..)) {
            self.y += self.px(5.0);
        }
        let most = w.min(self.px(340.0));
        match f {
            Field::Text { value, hint } => {
                self.input(Rect::new(x, self.y, most, self.px(36.0)), if value.is_empty() { hint } else { value }, value.is_empty());
                self.y += self.px(36.0);
            }
            Field::File => {
                self.input(Rect::new(x, self.y, most, self.px(36.0)), "Choose File   No file chosen", true);
                self.y += self.px(36.0);
            }
            Field::Choice(all, value) => {
                let bold = self.sans(14.0, 700, INK);
                let widest = all.iter().map(|a| self.wide(a, bold)).fold(0.0, f32::max);
                let text = all.iter().find(|a| *a == value && !value.is_empty()).or(all.first()).map_or("", String::as_str);
                self.value(text, widest, x, self.y, w);
                self.y += self.px(28.0);
                return;
            }
            Field::Choices(all, picked) => {
                let style = self.sans(14.0, 700, DIM);
                let line = self.px(20.0);
                let bw = (all.iter().map(|a| self.wide(a, style)).fold(0.0, f32::max) + self.px(30.0)).max(self.px(180.0)).min(w);
                let r = Rect::new(x, self.y, bw, line * all.len() as f32 + self.px(10.0));
                self.fill(r, 4.0, Color::rgb(0xfa, 0xfa, 0xfa));
                self.item(r, Shape::Edge { radius: self.px(4.0), width: self.shop.k, color: DIM });
                for (i, a) in all.iter().enumerate() {
                    let y = r.y + self.px(5.0) + line * i as f32;
                    if picked.contains(a) {
                        self.fill(Rect::new(x + self.px(5.0), y, bw - self.px(10.0), line), 0.0, Color::rgb(0xce, 0xce, 0xce));
                    }
                    let shown = self.short(a, style, bw - self.px(16.0));
                    self.say(&shown, style, x + self.px(8.0), y - self.px(0.5), None, Align::Start);
                }
                self.y = r.bottom();
            }
            Field::Lines(v) => {
                for (i, t) in v.iter().enumerate() {
                    if i > 0 {
                        self.y += self.px(5.0);
                    }
                    self.input(Rect::new(x, self.y, most, self.px(36.0)), t, false);
                    self.y += self.px(36.0);
                }
            }
            Field::Area(t) => {
                let e = Example { text: t.clone(), json: false, cut: false };
                self.sheet(&e, x, w, true);
            }
        }
        self.y += self.px(5.0);
    }
    pub(super) fn input(&mut self, r: Rect, text: &str, hint: bool) {
        self.fill(r, 4.0, Color::rgb(0xfa, 0xfa, 0xfa));
        self.item(r, Shape::Edge { radius: self.px(4.0), width: self.shop.k, color: Color::rgb(0xd9, 0xd9, 0xd9) });
        let style = self.sans(16.0, 400, if hint { Color::rgb(0x75, 0x75, 0x75) } else { DIM });
        let shown = self.short(&text.replace('\n', ""), style, r.w - self.px(22.0));
        self.say(&shown, style, r.x + self.px(11.0), r.y + (r.h - self.px(24.0)) / 2.0, None, Align::Start);
    }

    /// Which of several examples is shown.
    fn examples(&mut self, names: &[String], id: u64, label: bool, x: f32, w: f32) -> usize {
        let mut least = self.least(0.0);
        if label {
            let style = self.sans(14.4, 700, INK);
            let (lw, _) = self.say("Examples:", style, x, self.y - self.px(3.0), None, Align::Start);
            // Under the words, and as wide as both would be side by side.
            let bold = self.sans(14.0, 700, INK);
            let own = names.iter().map(|n| self.wide(n, bold)).fold(0.0, f32::max) / self.shop.k + 54.0;
            least = lw / self.shop.k + 8.0 + own.max(least);
            self.y += self.px(19.0);
        }
        let (now, _) = self.choice(names, id, x, self.y, least, w, INK);
        self.y += self.px(if label { 39.0 } else { 32.0 });
        now
    }
    /// What an example says of itself.
    fn example_words(&mut self, doc: &Doc, e: &Value, tone: Tone, x: f32, w: f32) {
        let bold = self.sans(14.0, 700, INK);
        let about = doc.about(e);
        if !about.is_empty() {
            self.y += self.px(18.0);
            let (_, h) = self.say("Example Description", bold, x, self.y, None, Align::Start);
            self.y += h + self.px(15.0);
            self.words(&about, x, w, tone);
        }
    }

    // ---- What is sent ----

    fn sent(&mut self, doc: &Doc, b: &Value, seen: &Seen, id: u64, x: f32, w: f32) {
        let pad = self.px(20.0);
        let content = b.map("content");
        let media: Vec<String> = content.iter().map(|c| c.0.clone()).collect();
        let y = self.head(x, w, &[""], 9, 0, INK);
        // In bold where there has to be one.
        let title = self.sans(14.0, if b.is("required") { 700 } else { 400 }, INK);
        self.say("Request body", title, x + pad, y + self.px(5.0), None, Align::Start);
        let bold = self.sans(14.0, 700, INK);
        let mut tw = self.wide("Request body", title);
        if b.is("required") {
            let red = self.sans(10.0, 700, Color::rgb(0xff, 0, 0).with_alpha(153));
            self.own_words("required", red, x + pad + tw + self.px(5.0), y + self.px(3.0));
            tw += self.px(5.0) + self.wide("required", red);
        }
        let pick = sub(id, "media");
        let mut now = 0;
        if !media.is_empty() {
            let widest = media.iter().map(|m| self.wide(m, bold)).fold(0.0, f32::max);
            let cw = (widest + self.px(54.0)).max(self.px(self.least(0.0))).min(w - 3.0 * pad - tw);
            now = self.choice(&media, pick, x + w - pad - cw, y, self.least(0.0), cw, INK).0;
        }
        self.y += self.px(14.0);
        let (x, w) = (x + pad, w - 2.0 * pad);
        let nothing = (String::new(), Value::Map(vec![]));
        let (media, m) = content.get(now).unwrap_or(&nothing);
        let m = doc.open(m, seen);
        let schema = m.v.get("schema");
        let own = schema.map(|s| doc.open(s, &m.seen));
        let about = doc.about(b);
        let is_file = |s: &Value| sample::kind(doc, s) == "string" && matches!(s.text("format"), Some("binary" | "byte")) || doc.is_new() && s.text("contentMediaType").is_some_and(|t| t != "application/json") && s.text("contentEncoding").is_none();
        if media == "application/octet-stream" || own.as_ref().is_some_and(|o| is_file(&o.v)) || ["image/", "audio/", "video/"].iter().any(|t| media.starts_with(t)) {
            let mut r = Rich::plain("Example values are not available for ");
            r.push(media, &[Mark::Mono]);
            r.push(" media types.", &[]);
            let style = SpanStyle { italic: true, ..self.sans(12.0, 400, INK) };
            let (_, h) = self.say_rich(&r, style, x, self.y, Some(w), Align::Start);
            self.y += h + self.px(61.0);
            return;
        }
        if m.v.entries().is_empty() {
            self.y += self.px(60.0);
            return;
        }
        let form = media == "application/x-www-form-urlencoded" || media.starts_with("multipart/");
        let form = own.as_ref().filter(|o| form && sample::kind(doc, &o.v) == "object" && !o.v.map("properties").is_empty());
        let (x, w) = if form.is_some() { (x + pad, w - 2.0 * pad) } else { (x, w) };
        if !about.is_empty() {
            self.y += self.px(if form.is_some() { 36.0 } else { 18.0 });
            self.words(&about, x, w, Tone::OPERATION);
            self.y += self.px(14.0);
        }
        if let Some(o) = form {
            let need = o.v.list("required");
            let rows: Vec<Row> = o
                .v
                .map("properties")
                .iter()
                .map(|(n, p)| (n, doc.open(p, &o.seen)))
                .filter(|p| !p.1.v.is("readOnly"))
                .map(|(n, p)| {
                    let v = sample::first_choice(doc, &p.v, &p.seen);
                    Row {
                        name: n.clone(),
                        required: need.iter().any(|r| r.scalar() == *n),
                        gone: v.is("deprecated"),
                        kind: openapi::type_label(doc, &v, &p.seen, 0),
                        format: v.text("format").map(|f| format!("(${f})")).unwrap_or_default(),
                        place: String::new(),
                        about: doc.about(&v),
                        facts: vec![],
                    }
                })
                .collect();
            let first = self.names(&rows, 72.0, w);
            self.y += self.px(if about.is_empty() { 20.0 } else { 1.0 });
            for r in &rows {
                let top = self.y + self.px(10.0);
                let bottom = self.name(r, x, top, first);
                self.y = top;
                self.words(&r.about, x + first, w - first, Tone::FORM);
                self.y = self.y.max(bottom) + self.px(10.0);
            }
            self.y += self.px(80.0);
            return;
        }
        let examples: Vec<(String, Value)> = m.v.map("examples").iter().map(|(n, e)| (n.clone(), doc.follow(e).into_owned())).collect();
        let mut chosen = None;
        if !examples.is_empty() {
            self.y += self.px(4.0);
            chosen = examples.get(self.examples(&names(&examples), sub(pick, "examples"), true, x, w)).map(|e| &e.1);
        }
        let given = if m.v.get("examples").is_some() { chosen.and_then(|e| e.get("value")) } else { m.v.get("example") };
        let sides = Sides { read: false, write: true };
        let e = sample::example(doc, schema.map(|s| (s, &m.seen)), media, sides, given).unwrap_or_default();
        self.in_body = true;
        self.sample(doc, Some(&e), schema.map(|s| (s, &m.seen)), Look { sides, deep: 2 }, id, x, w);
        self.in_body = false;
        if let Some(e) = chosen {
            self.example_words(doc, e, Tone::EXAMPLE, x, w);
            self.y += self.px(if doc.about(e).is_empty() { 0.0 } else { 14.0 });
        }
        self.y += self.px(60.0);
    }

    // ---- What comes back ----

    fn answers(&mut self, doc: &Doc, op: &Value, seen: &Seen, id: u64, x: f32, w: f32) {
        let pad = self.px(20.0);
        let all: Vec<(&String, openapi::Open)> = op.map("responses").iter().filter(|r| !r.0.starts_with("x-")).map(|(c, r)| (c, doc.open(r, seen))).collect();
        if all.is_empty() {
            return;
        }
        let y = self.head(x, w, &["Responses"], 9, 0, INK);
        let mut media = String::new();
        if doc.is_two() {
            let made: Vec<String> = op.list("produces").iter().map(Value::scalar).collect();
            let made = if made.is_empty() { vec!["application/json".into()] } else { made };
            let bold = self.sans(14.0, 700, INK);
            let widest = made.iter().map(|m| self.wide(m, bold)).fold(0.0, f32::max);
            let small = self.sans(12.0, 700, INK);
            let label = self.wide("Response content type", small);
            let cw = (widest + self.px(54.0)).max(self.px(self.least(0.0))).min(w - 4.0 * pad - label - self.wide("Responses", bold));
            self.say("Response content type", small, x + w - pad - cw - label - self.px(10.0), y + self.px(6.0), None, Align::Start);
            let now = self.choice(&made, sub(id, "produces"), x + w - pad - cw, y, self.least(0.0), cw, INK).0;
            media = made[now].clone();
        }
        self.y += pad;
        let (bx, bw) = (x + pad, w - 2.0 * pad);
        let first = self.px(84.0);
        let any = all.iter().any(|a| !a.1.v.map("links").is_empty());
        // As much as they need, and no more than a third.
        let mono = self.fixed(14.0, 400, INK);
        let widest = all.iter().flat_map(|a| a.1.v.map("links")).map(|(n, l)| {
            let l = doc.follow(l);
            let said = l.text("description").map_or(0.0, |d| self.wide(d, self.sans(14.0, 400, INK)));
            link_words(&l).lines().chain([n.as_str()]).map(|t| self.wide(t, mono)).fold(said, f32::max)
        });
        let links = if any { widest.fold(self.px(56.0), f32::max).ceil().min(bw * 0.35).min(self.px(420.0)) } else { self.px(56.0) };
        let mut heads = vec![("Code", bx, 14.0), ("Description", bx + first, 12.0)];
        if !doc.is_two() {
            heads.push(("Links", bx + bw - links, 14.0));
        }
        self.heads(&heads, bx, bw);
        let inner = if doc.is_two() { bw - first } else { bw - first - links - self.px(28.0) };
        // The one that says what a browser asks for.
        let has = |r: &Value| r.get("content").is_some_and(Value::is_map);
        let leads = all.iter().position(|a| a.0.starts_with('2') && has(&a.1.v)).or_else(|| all.iter().position(|a| a.0 == "default" && has(&a.1.v)));
        for (i, (code, r)) in all.iter().enumerate() {
            let style = self.sans(14.0, 400, INK);
            self.y += self.px(10.0);
            let top = self.y;
            let (_, h) = self.say(code, style, bx, top, Some(first - self.px(6.0)), Align::Start);
            // Without words, the line of the links is what gives the row its height.
            let mut bottom = top + if !doc.is_two() && doc.about(&r.v).is_empty() { h.max(self.px(24.0)) } else { h };
            self.answer(doc, &r.v, &r.seen, &media, !doc.is_two() && leads == Some(i), sub(sub(id, "answers"), code), bx + first, inner);
            if !doc.is_two() {
                let end = self.go(top);
                self.links(doc, &r.v, bx + bw - links, links);
                bottom = bottom.max(self.y);
                self.y = end;
            }
            self.y = self.y.max(bottom + self.px(10.0));
        }
        self.y += pad;
    }
    fn links(&mut self, doc: &Doc, r: &Value, x: f32, w: f32) {
        let style = self.sans(14.0, 400, INK);
        if !r.get("links").is_some_and(Value::is_map) {
            let none = SpanStyle { italic: true, ..style };
            let (_, h) = self.say("No links", none, x, self.y, None, Align::Start);
            self.y += h;
            return;
        }
        for (name, l) in r.map("links") {
            let l = doc.follow(l).into_owned();
            let code = self.fixed(14.0, 700, INK);
            let (_, h) = self.say(name, code, x, self.y, Some(w), Align::Start);
            self.y += h + self.px(14.0);
            let about = doc.about(&l);
            if !about.is_empty() {
                self.words(&about, x, w, Tone::OPERATION);
                self.y += self.px(14.0);
            }
            let (_, h) = self.say(&link_words(&l), self.fixed(14.0, 400, INK), x, self.y, Some(w), Align::Start);
            self.y += h + self.px(18.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn answer(&mut self, doc: &Doc, r: &Value, seen: &Seen, media: &str, leads: bool, id: u64, x: f32, w: f32) {
        let about = doc.about(r);
        if !about.is_empty() {
            self.words(&about, x, w, Tone::RESPONSE);
        }
        let sides = Sides { read: true, write: doc.is_two() };
        let look = Look { sides: Sides { read: true, write: false }, deep: 2 };
        if doc.is_two() {
            let schema = r.get("schema").map(|s| (s, seen));
            let given = r.get("examples").and_then(|e| e.get(media)).filter(|v| v.truthy());
            let e = sample::example(doc, schema, media, sides, given);
            if e.is_some() || schema.is_some() {
                self.y += self.px(4.0);
                self.sample(doc, e.as_ref(), schema, look, id, x, w);
            }
        } else if let Some(content) = r.get("content").filter(|c| c.is_map()) {
            let all: Vec<String> = content.entries().iter().map(|c| c.0.clone()).collect();
            let small = self.sans(11.2, 400, INK);
            self.y += self.px(16.0);
            let (_, h) = self.say("Media type", small, x, self.y, None, Align::Start);
            let pick = sub(id, "media");
            let top = self.y;
            // JSON where there is a choice, whatever stands first.
            self.shop.picked_or(pick, all.iter().position(|m| m == "application/json").unwrap_or(0));
            let edge = if leads { Color::rgb(0, 0x80, 0) } else { INK };
            let (now, cw) = if all.is_empty() { (0, 0.0) } else { self.choice(&all, pick, x, top + h + self.px(2.0), self.least(0.0), w, edge) };
            let empty = Value::Map(vec![]);
            let m = doc.open(content.entries().get(now).map_or(&empty, |c| &c.1), seen);
            let examples: Vec<(String, Value)> = m.v.map("examples").iter().map(|(n, e)| (n.clone(), doc.follow(e).into_owned())).collect();
            self.y = top + h + self.px(35.0);
            if leads {
                let mut r = Rich::plain("Controls ");
                r.push("Accept", &[Mark::Mono]);
                r.push(" header.", &[]);
                let green = SpanStyle { color: Color::rgb(0, 0x80, 0), ..small };
                let (_, h) = self.say_rich(&r, green, x, self.y + self.px(2.0), None, Align::Start);
                self.y += h + self.px(2.0);
            } else {
                self.y -= self.px(5.0);
            }
            let mut chosen = None;
            if !examples.is_empty() {
                let left = x + cw + self.px(14.0);
                // Beside the media type, or under it where there is no room.
                let bold = self.sans(14.0, 700, INK);
                let widest = names(&examples).iter().map(|n| self.wide(n, bold)).fold(0.0, f32::max) + self.px(54.0);
                let beside = left + widest.max(self.px(self.least(0.0))) <= x + w;
                let (ex, ey) = if beside { (left, top) } else { (x, self.y + self.px(8.0)) };
                self.say("Examples", small, ex, ey, None, Align::Start);
                let end = self.go(ey + h + self.px(2.0));
                chosen = examples.get(self.examples(&names(&examples), sub(pick, "examples"), false, ex, x + w - ex)).map(|e| &e.1);
                self.y = self.y.max(end);
            }
            let given = match chosen {
                Some(e) => e.get("value").or(examples[0].1.get("value")),
                None => m.v.get("example"),
            };
            let schema = m.v.get("schema").filter(|s| s.is_map() || doc.is_new() && matches!(s, Value::Bool(_))).map(|s| (s, &m.seen));
            let e = sample::example(doc, schema, &all.get(now).cloned().unwrap_or_default(), sides, given);
            if e.is_some() || schema.is_some() {
                self.y += self.px(6.0);
                self.sample(doc, e.as_ref(), schema, look, sub(id, all.get(now).map_or("", String::as_str)), x, w);
            }
            if let Some(e) = chosen {
                self.example_words(doc, e, Tone::RESPONSE, x, w);
            }
        }
        let headers = r.map("headers");
        if !headers.is_empty() {
            self.headers(doc, headers, seen, x, w);
        }
    }
    fn headers(&mut self, doc: &Doc, v: &[(String, Value)], seen: &Seen, x: f32, w: f32) {
        self.y += self.px(10.0);
        let bold = self.sans(12.0, 700, INK);
        let (_, h) = self.say("Headers:", bold, x, self.y, None, Align::Start);
        self.y += h + self.px(5.0);
        let line = self.fixed(12.0, 600, INK);
        let grey = SpanStyle { italic: true, color: Color::rgb(0x6b, 0x6b, 0x6b), ..line };
        let rows: Vec<_> = v
            .iter()
            .filter(|h| h.1.is_map())
            .map(|(n, h)| {
                let o = doc.open(h, seen);
                let s = o.v.get("schema").map(|s| doc.open(s, &o.seen));
                let from = s.as_ref().map_or(&*o.v, |s| &*s.v);
                let t = from.get("type").map(|t| match t {
                    Value::List(l) => l.iter().map(Value::scalar).collect::<Vec<_>>().join(""),
                    t => t.scalar(),
                });
                let e = s.as_ref().and_then(|s| s.v.get("example")).filter(|e| e.truthy());
                let e = e.map(|e| format!("Example: {}", if e.is_map() { e.json(0) } else { sample::shown(e) }));
                (n, doc.about(&o.v), t.unwrap_or_default(), e)
            })
            .collect();
        let head = |f: &Self, s: &str| f.wide(s, bold);
        let mut least = [self.px(72.0), head(self, "Description"), head(self, "Type")];
        let mut most = least;
        let old = (self.face, self.weight, self.body);
        ((self.face, self.weight), self.body) = (self.hand(Tone::HEADER), 12.0);
        for (n, about, t, e) in &rows {
            let word = |f: &Self, s: &str, by: &[char]| s.split_inclusive(by).map(|w| f.wide(w.trim_end(), line)).fold(0.0, f32::max);
            let (a, t) = (self.extent(about), self.wide(t, line));
            let (e, ew) = e.as_ref().map_or((0.0, 0.0), |e| (self.wide(e, grey), word(self, e, &[' ', '-'])));
            for (i, (l, m)) in [(word(self, n, &['-']), self.wide(n, line)), a, (t.max(ew), t.max(e))].into_iter().enumerate() {
                (least[i], most[i]) = (least[i].max(l), most[i].max(m));
            }
        }
        (self.face, self.weight, self.body) = old;
        let c = columns(&least, &most, w);
        self.heads(&[("Name", x, 12.0), ("Description", x + c[0], 12.0), ("Type", x + c[0] + c[1], 12.0)], x, w);
        // Each cell stands in the middle of its row; all but the names have their room above alone.
        let (pad, room) = (self.px(10.0), self.px(0.5));
        for (n, about, t, e) in &rows {
            let (top, at) = (self.y, self.out.items.len());
            let (_, nh) = self.say(n, line, x, top + pad, Some(c[0] + room), Align::Start);
            let second = self.out.items.len();
            self.y = top + pad;
            self.words(about, x + c[0], c[1] + room, Tone::HEADER);
            let ah = self.y - top - pad;
            let third = self.out.items.len();
            let (_, mut th) = self.say(t, line, x + c[0] + c[1], top + pad, Some(c[2] + room), Align::Start);
            if let Some(e) = e {
                th += self.say(e, grey, x + c[0] + c[1], top + pad + th, Some(c[2] + room), Align::Start).1;
            }
            let h = (nh + 2.0 * pad).max(ah + pad).max(th + pad);
            for (range, own) in [(at..second, nh + pad), (second..third, ah), (third..self.out.items.len(), th)] {
                for i in &mut self.out.items[range] {
                    i.rect.y += (h - pad - own) / 2.0;
                }
            }
            self.y = top + h;
        }
    }

    pub(super) fn heads(&mut self, v: &[(&str, f32, f32)], x: f32, w: f32) {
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

    // ---- Examples and schemas ----

    /// The example of a body, or what it is made of; the two names over it change between them.
    #[allow(clippy::too_many_arguments)]
    fn sample(&mut self, doc: &Doc, e: Option<&Example>, schema: Option<(&Value, &Seen)>, look: Look, id: u64, x: f32, w: f32) -> bool {
        let none = Example { text: "(no example available)".into(), ..Default::default() };
        self.tabs(schema.is_some(), id, x, |f, tree| match schema.filter(|_| tree) {
            Some((s, seen)) => f.tree(doc, s, seen, look, sub(id, "model"), x, w),
            None => f.sheet(e.unwrap_or(&none), x, w, false),
        })
    }
    /// True when the example is shown.
    fn tabs(&mut self, both: bool, id: u64, x: f32, inside: impl FnOnce(&mut Self, bool)) -> bool {
        let schema = both && !self.shop.print && self.shop.folds.get(&id).copied().unwrap_or(self.shop.schemas);
        self.y += self.px(12.0);
        let new = self.newer;
        let mut at = x;
        for (i, (t, of)) in [("Example Value", false), (if new { "Schema" } else { "Model" }, true)].into_iter().take(1 + both as usize).enumerate() {
            if i > 0 {
                let k = self.shop.k;
                self.fill(Rect::new(at + self.px(6.0), self.y + k, k, self.px(18.0)), 0.0, Color::BLACK.with_alpha(51));
                at += self.px(13.0);
            }
            let style = self.sans(12.0, if of == schema { 700 } else { 400 }, INK);
            let (tw, h) = self.say(t, style, at, self.y, None, Align::Start);
            if of != schema {
                self.folds(Rect::new(at, self.y, tw, h), id, schema);
            }
            at += tw;
        }
        self.y += self.px(18.0 + if self.in_body { 12.0 } else { 16.0 });
        inside(self, schema);
        !schema
    }
    #[allow(clippy::too_many_arguments)]
    fn tree(&mut self, doc: &Doc, s: &Value, seen: &Seen, look: Look, id: u64, x: f32, w: f32) {
        let (top, n) = (self.y, self.out.items.len());
        let pad = self.px(10.0);
        if doc.is_new() {
            self.schema(doc, s, seen, None, look, id, x, w);
            return;
        }
        self.y += pad;
        self.model(doc, s, seen, Names::default(), 1, look, id, x + pad, w - 2.0 * pad);
        self.y += pad;
        self.out.items.insert(n, Item { rect: Rect::new(x, top, w, self.y - top), shape: Shape::Fill { radius: self.px(4.0), color: Color::BLACK.with_alpha(26) }, pane: None });
    }

    /// A dark sheet with code on it. One that is long scrolls in itself.
    pub(super) fn sheet(&mut self, e: &Example, x: f32, w: f32, field: bool) {
        let pad = self.px(if field { 10.0 } else { 6.0 });
        let style = SpanStyle { anywhere: !field, ..self.fixed(12.0, if field { 600 } else { 700 }, Color::WHITE) };
        let text = stops(&e.text);
        let mut r = Rich::plain(&text);
        if e.json {
            json_marks(&text, &mut r);
        } else if text.starts_with('<') {
            xml_marks(&text, &mut r);
        }
        let l = self.shape(&r, style, Some(w - 2.0 * pad), Align::Start, 1.5);
        let whole = l.height() + 2.0 * pad;
        let h = if self.shop.print || field { whole } else { whole.min(self.px(400.0)) }.max(self.px(if field { 60.0 } else { 72.0 }));
        let sheet = Rect::new(x, self.y, w, h);
        self.fill(sheet, 4.0, if field { Color::rgb(0x41, 0x44, 0x4e) } else { Color::rgb(0x33, 0x33, 0x33) });
        let around = self.pane;
        if whole > h {
            self.pane = Some(self.out.panes.len());
            self.out.panes.push(Pane { rect: sheet, content: w, offset: 0.0, tall: whole, down: 0.0 });
        }
        self.say_rich(&r, style, x + pad, self.y + pad, Some(w - 2.0 * pad), Align::Start);
        self.pane = around;
        if !self.shop.print && !field {
            self.out.hot.push((Rect::new(x + w - self.px(34.0), self.y + h - self.px(34.0), self.px(28.0), self.px(28.0)), Action::Copy(e.text.clone())));
        }
        self.y += h;
        if e.cut {
            let note = SpanStyle { italic: true, ..self.sans(12.0, 400, INK) };
            let (_, h) = self.say("This example is not complete: all of it would be too large.", note, x, self.y + self.px(4.0), Some(w), Align::Start);
            self.y += h + self.px(4.0);
        }
    }
}

/// The names that a schema goes by.
#[derive(Clone, Copy, Default)]
pub(super) struct Names<'a> {
    pub own: Option<&'a str>,
    pub shown: Option<&'a str>,
}

struct Row {
    name: String,
    required: bool,
    gone: bool,
    kind: String,
    format: String,
    place: String,
    about: Vec<Block>,
    facts: Vec<(String, String)>,
}
impl Row {
    fn of(doc: &Doc, place: &str, p: &openapi::Open) -> Row {
        let empty = Value::Map(vec![]);
        let schema = schema_of(doc, &p.v).0.unwrap_or(&empty);
        let o = doc.open(schema, &p.seen);
        let v = if doc.is_two() { o.v.clone().into_owned() } else { sample::first_choice(doc, &o.v, &o.seen) };
        let items = v.get("items").map(|i| doc.open(i, &o.seen));
        let mut facts = vec![];
        let from = items.as_ref().map_or(&v, |i| &*i.v).list("enum");
        if !from.is_empty() {
            facts.push(("Available values".to_owned(), from.iter().map(Value::scalar).collect::<Vec<_>>().join(", ")));
        }
        let said = |v: &Value| if matches!(v, Value::Map(_) | Value::List(_)) { v.compact() } else { v.scalar() };
        if place != "body" || !doc.is_two() || p.v.get("default").is_some() || v.get("default").is_some() {
            if let Some(d) = v.get("default").or(p.v.get("default")) {
                facts.push(("Default value".into(), said(d)));
            }
        }
        if let Some(e) = p.v.get("example").or(p.v.get("x-example")) {
            facts.push(("Example".into(), said(e)));
        }
        Row {
            name: p.v.get("name").map(sample::shown).unwrap_or_default(),
            required: p.v.is("required"),
            gone: !doc.is_two() && p.v.is("deprecated"),
            kind: openapi::type_label(doc, &v, &o.seen, 0),
            format: v.text("format").map(|f| format!("(${f})")).unwrap_or_default(),
            place: place.into(),
            about: doc.about(&p.v),
            facts,
        }
    }
}

/// The schema of a parameter, and the media type it stands under.
fn schema_of<'a>(doc: &Doc, p: &'a Value) -> (Option<&'a Value>, Option<&'a str>) {
    if doc.is_two() {
        return (if p.text("in") == Some("body") { p.get("schema") } else { Some(p) }, None);
    }
    match p.map("content").first() {
        Some((m, c)) => (c.get("schema"), Some(m)),
        None => (p.get("schema"), None),
    }
}

/// A tab goes to the next eighth column, as on the page.
fn stops(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains('\t') {
        return s.into();
    }
    let mut out = String::with_capacity(s.len() * 2);
    let mut column = 0;
    for c in s.chars() {
        match c {
            '\t' => {
                let n = 8 - column % 8;
                out.extend(std::iter::repeat_n(' ', n));
                column += n;
            }
            c => {
                column = if c == '\n' { 0 } else { column + 1 };
                out.push(c);
            }
        }
    }
    out.into()
}

/// The colours of XML: its head, remarks, tags with their values, signs by name.
fn xml_marks(s: &str, r: &mut Rich) {
    let mut paint = |from: usize, to: usize, c: Color| r.marks.push((from..to, Mark::Color(c)));
    let mut at = 0;
    while let Some(n) = s[at..].find(['<', '&']) {
        let from = at + n;
        let rest = &s[from..];
        let end = |by: &str| rest.find(by).map_or(s.len(), |e| from + e + by.len());
        at = if rest.starts_with("<!--") {
            let to = end("-->");
            paint(from, to, Color::rgb(0x88, 0x88, 0x88));
            to
        } else if rest.starts_with("<?") {
            let to = end("?>");
            paint(from, to, Color::rgb(0xfc, 0x9b, 0x9b));
            to
        } else if rest.starts_with('<') {
            let to = end(">");
            paint(from, to, Color::rgb(0x62, 0xc8, 0xf3));
            let mut q = from;
            while let Some(a) = s[q..to].find('"').map(|a| q + a) {
                let b = s[a + 1..to].find('"').map_or(to, |b| a + b + 2);
                paint(a, b, Color::rgb(0xa2, 0xfc, 0xa2));
                q = b;
            }
            to
        } else {
            let long = rest.find(';').filter(|&e| e < 10 && !rest[..e].contains(char::is_whitespace)).map_or(1, |e| e + 1);
            if long > 1 {
                paint(from, from + long, Color::rgb(0xd3, 0x63, 0x63));
            }
            from + long
        };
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

fn link_words(l: &Value) -> String {
    let to = l.text("operationId").or(l.text("operationRef")).unwrap_or("undefined");
    format!("Operation `{to}`\n\nParameters {}", l.get("parameters").map_or("{}".into(), |p| p.json(0)))
}
fn names(examples: &[(String, Value)]) -> Vec<String> {
    examples.iter().map(|(n, e)| e.text("summary").unwrap_or(n).to_owned()).collect()
}
