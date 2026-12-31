//! What something is made of, for Swagger 2.0 and OpenAPI 3.0.
use super::parts::{Look, Names};
use super::*;
use crate::openapi::sample::{shown, Sides};

/// So many values of a list stand there at once.
const SEVERAL: usize = 24;

impl Flow<'_> {
    pub(super) fn models(&mut self, doc: &Doc, x: f32, w: f32) {
        let k = self.shop.k;
        self.y += self.px(30.0);
        let (top, n) = (self.y, self.out.items.len());
        let open = self.is_open(MODELS, true);
        let grey = Color::rgb(0x60, 0x60, 0x60);
        let title = self.sans(16.0, 700, grey);
        self.say(if doc.is_two() { "Models" } else { "Schemas" }, title, x + k + self.px(10.0), top + k + self.px(10.0), None, Align::Start);
        self.chevron(x + w - k - self.px(40.0), top + k + self.px(12.0), if open { Way::Up } else { Way::Down }, grey);
        self.y = top + k + self.px(49.0);
        self.folds(Rect::new(x, top, w, self.y - top), MODELS, open);
        let all = doc.schemas();
        if open {
            self.fill(Rect::new(x, self.y, w, k), 0.0, INK.with_alpha(77));
            self.y += k + self.px(if all.len() > 1 { 20.0 } else { 5.0 });
            let look = Look { sides: Sides { read: true, write: true }, deep: 1 };
            for (i, (name, s)) in all.iter().enumerate() {
                if i > 0 {
                    self.y += self.px(if i == 1 { 20.0 } else { 15.0 });
                }
                let (mt, at) = (self.y, self.out.items.len());
                let mx = x + k + self.px(20.0);
                let mw = w - 2.0 * k - self.px(40.0);
                let id = sub(MODELS, name);
                self.out.anchors.push((mt, format!("schema-{name}")));
                let seen = openapi::start(&format!("/{}/{}", if doc.is_two() { "definitions" } else { "components/schemas" }, name.replace('~', "~0").replace('/', "~1")));
                if doc.is_new() {
                    self.schema(doc, s, &seen, Some(name), look, id, mx, mw);
                    continue;
                }
                let shut = !self.shop.is_open(id, false) && !self.shop.print;
                // While it is shut, what an `allOf` or a reference would bring is not looked at.
                let title = if shut { s.text("title") } else { None }.map(str::to_owned);
                let title = title.or_else(|| doc.open(s, &seen).v.text("title").filter(|_| !shut).map(str::to_owned)).unwrap_or_else(|| name.to_string());
                self.y += self.px(if shut { 19.0 } else { 21.5 });
                if shut {
                    // Its name alone, whatever it is.
                    let big = self.sans(16.0, 400, Color::rgb(0x50, 0x50, 0x50));
                    let (tw, h) = self.say(&title, big, mx + self.px(20.0), self.y, Some(mw - self.px(60.0)), Align::Start);
                    let d = self.px(20.0);
                    self.item(Rect::new(mx + self.px(20.0) + tw + self.px(12.8), self.y + (self.px(24.0) - d) / 2.0 + self.px(2.0), d, d), Shape::Tick { to: Way::Right, color: Color::BLACK });
                    self.folds(Rect::new(mx, mt, tw + self.px(60.0), h + self.px(38.0)), id, false);
                    self.y += h;
                } else {
                    self.model(doc, s, &seen, Names { own: Some(name), shown: Some(&title) }, 1, look, id, mx + self.px(20.0), mw - self.px(30.0));
                }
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
    pub(super) fn model(&mut self, doc: &Doc, s: &Value, seen: &Seen, names: Names, depth: usize, look: Look, id: u64, x: f32, w: f32) {
        let mut o = doc.open(s, seen);
        let round = o.circular().map(str::to_owned);
        if let Some(r) = &round {
            // It is inside itself: from here on it starts anew, and opens only when it is asked for.
            match doc.at(r) {
                Some(v) => {
                    let to = r.trim_start_matches('#');
                    let mut again = doc.open(v, &openapi::start(to));
                    again.at = Some(to.to_owned());
                    o = again;
                }
                None => {
                    let big = self.sans(16.0, 700, Color::rgb(0x50, 0x50, 0x50));
                    let (_, h) = self.say(r, big, x, self.y, Some(w), Align::Start);
                    self.y += h;
                    return;
                }
            }
        }
        let v = &*o.v;
        let from = o.name();
        let own = names.own.map(str::to_owned).or(from);
        let kind = match v.get("type") {
            Some(Value::Null) | None => "object".into(),
            Some(t) => t.scalar(),
        };
        let title = v.text("title").or(names.shown).map(str::to_owned).or(own.clone());
        let line = self.px(18.0);
        let mono = self.fixed(12.0, 600, INK);
        let brace = mono;
        let big = self.sans(16.0, 700, Color::rgb(0x50, 0x50, 0x50));
        // A plain value says what it is at once.
        let simple = kind != "object" && kind != "array";
        let first = depth <= look.deep && round.is_none();
        let open = simple || self.shop.opens(id, first, depth, round.is_some());
        let mut at = x;
        let top = self.y;
        let mut head = line;
        if let Some(t) = title.as_deref().filter(|t| !t.is_empty() && !(simple && depth > 1 && own.is_some())) {
            let (tw, h) = self.say(t, big, x, top, Some(w - self.px(60.0)), Align::Start);
            at += tw + self.px(4.8);
            head = h.max(self.px(24.0));
        }
        if simple {
            if at > x {
                self.y = top + head;
            }
            self.plain_model(doc, v, title.as_deref().filter(|_| depth > 1 && own.is_some()), &kind, x, w);
            return;
        }
        let d = self.px(20.0);
        self.item(Rect::new(at, top + (head - d) / 2.0, d, d), Shape::Tick { to: if open { Way::Down } else { Way::Right }, color: Color::BLACK });
        let after = at + d + self.px(4.0);
        self.folds(Rect::new(x, top, after - x + self.px(30.0), head), id, open);
        let text = top + (head - line) / 2.0 + if head > line { self.px(1.0) } else { 0.0 };
        let (from, to) = if kind == "object" { ("{", "}") } else { ("[", "]") };
        if !open {
            self.say(&format!("{from}...{to}"), brace, after, text, None, Align::Start);
            self.y = top + head;
        } else {
            self.say(from, brace, after, text, None, Align::Start);
            self.y = top + head;
            let left = x + self.px(24.0);
            let inner = w - self.px(24.0);
            if kind == "object" {
                self.members(doc, v, &o.seen, depth, look, id, left, inner);
            } else {
                let more: Vec<(&String, &Value)> = v.entries().iter().filter(|e| !matches!(e.0.as_str(), "type" | "items" | "description" | "externalDocs" | "$ref")).map(|e| (&e.0, &e.1)).collect();
                self.said(&more, true, left, inner);
                let about = doc.about(v);
                if !about.is_empty() {
                    self.words(&about, left, inner, Tone::MODEL);
                }
                self.outside(v, left, inner);
                if let Some(i) = v.get("items").filter(|i| i.is_map()) {
                    self.model(doc, i, &o.seen, Names::default(), depth + 1, look, sub(id, "[]"), left, inner);
                }
            }
            let (_, h) = self.say(to, brace, x, self.y, None, Align::Start);
            self.y += h;
        }
        if kind == "object" {
            let more: Vec<(&String, &Value)> = v.entries().iter().filter(|e| matches!(e.0.as_str(), "maxProperties" | "minProperties" | "nullable" | "example")).map(|e| (&e.0, &e.1)).collect();
            self.said(&more, true, x, w);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn members(&mut self, doc: &Doc, v: &Value, seen: &Seen, depth: usize, look: Look, id: u64, x: f32, w: f32) {
        let mono = self.fixed(12.0, 600, INK);
        let need = v.list("required");
        let all: Vec<(&String, &Value, openapi::Open)> = v
            .map("properties")
            .iter()
            .map(|(n, p)| (n, p, doc.open(p, seen)))
            .filter(|p| (!p.2.v.is("readOnly") || look.sides.read) && (!p.2.v.is("writeOnly") || look.sides.write))
            .collect();
        let wanted = |n: &str| need.iter().any(|r| matches!(r, Value::Text(t) if t == n));
        // The names take 164 pixels, as there, but no more than their share of a narrow page.
        let first = all.iter().map(|m| self.wide(m.0, mono) + if wanted(m.0) { self.px(8.0) } else { 0.0 }).fold(0.0, f32::max) + self.px(16.0);
        let first = first.max(self.px(164.0)).min(w * 0.4);
        let row = |f: &mut Self, name: &str, bold: bool, grey: bool| {
            let style = SpanStyle { weight: if bold { 700 } else { 600 }, color: if grey { Color::rgb(0x66, 0x66, 0x66) } else { INK }, ..mono };
            f.say(name, style, x, f.y, Some(first), Align::Start).1
        };
        let about = doc.about(v);
        if !about.is_empty() {
            let h = row(self, "description:", true, true);
            let y = self.y;
            self.words(&about, x + first, w - first, Tone::MODEL);
            self.y = self.y.max(y + h);
        }
        if let Some((d, url)) = v.get("externalDocs").and_then(|d| Some((d, d.text("url")?))) {
            let h = row(self, "externalDocs:", true, true);
            let (_, dh) = self.say(d.text("description").unwrap_or(url), mono, x + first, self.y, Some(w - first), Align::Start);
            self.y += h.max(dh);
        }
        if v.get("deprecated").is_some_and(Value::truthy) {
            let h = row(self, "deprecated:", false, true);
            self.say("true", mono, x + first, self.y, None, Align::Start);
            self.y += h;
        }
        for (n, p, o) in &all {
            let y = self.y;
            let gone = !doc.is_two() && o.v.is("deprecated");
            let mut r = Rich::plain(n);
            if wanted(n) {
                r.push("*", &[Mark::Color(Color::rgb(255, 0, 0))]);
            }
            let mut style = SpanStyle { weight: if wanted(n) { 700 } else { 600 }, ..mono };
            if gone {
                (style.strike, style.color) = (true, Color::rgb(0x6b, 0x6b, 0x6b));
            }
            let (_, h) = self.say_rich(&r, style, x, y, Some(first), Align::Start);
            self.model(doc, p, seen, Names::default(), depth + 1, look, sub(id, n), x + first, w - first);
            self.y = self.y.max(y + h);
        }
        if let Some(p) = v.get("additionalProperties").filter(|p| !p.entries().is_empty()) {
            let (y, h) = (self.y, row(self, "< * >:", false, false));
            self.model(doc, p, seen, Names::default(), depth + 1, look, sub(id, "<*>"), x + first, w - first);
            self.y = self.y.max(y + h);
        }
        if doc.is_two() {
            return;
        }
        for k in ["anyOf", "oneOf", "not"] {
            let Some(l) = v.get(k).filter(|l| l.truthy()) else { continue };
            let (y, h) = (self.y, row(self, &format!("{k} ->"), false, false));
            let one = std::slice::from_ref(l);
            for (i, s) in if let Value::List(l) = l { &l[..] } else { one }.iter().enumerate() {
                self.model(doc, s, seen, Names::default(), depth + 1, look, sub(id, &format!("{k}{i}")), x + first, w - first);
            }
            self.y = self.y.max(y + h);
        }
    }

    /// `name: value`, a line for each.
    fn said(&mut self, v: &[(&String, &Value)], pale: bool, x: f32, w: f32) {
        let color = if pale { Color::rgb(0x99, 0x99, 0x99) } else { Color::rgb(0x6b, 0x6b, 0x6b) };
        let style = SpanStyle { italic: true, ..self.fixed(12.0, 600, color) };
        for (n, t) in v {
            let t = if matches!(t, Value::Map(_) | Value::List(_)) { t.json(0) } else { shown(t) };
            let (_, h) = self.say(&format!("{n}: {t}"), style, x, self.y, Some(w), Align::Start);
            self.y += h;
        }
    }
    fn outside(&mut self, v: &Value, x: f32, w: f32) {
        if let Some((d, url)) = v.get("externalDocs").and_then(|d| Some((d, d.text("url")?))) {
            let style = self.fixed(12.0, 400, Color::rgb(0x66, 0x66, 0x66));
            let (_, h) = self.say(d.text("description").unwrap_or(url), style, x, self.y, Some(w), Align::Start);
            self.y += h;
        }
    }
    fn plain_model(&mut self, doc: &Doc, v: &Value, name: Option<&str>, kind: &str, x: f32, w: f32) {
        let mut r = Rich::default();
        if let Some(n) = name {
            r.push(n, &[Mark::Color(INK)]);
            r.push("  ", &[]);
        }
        r.push(kind, &[]);
        if let Some(f) = v.text("format") {
            r.push(&format!("(${f})"), &[Mark::Color(Color::rgb(0x60, 0x60, 0x60))]);
        }
        let (_, h) = self.say_rich(&r, self.fixed(12.0, 600, Color::rgb(0x55, 0x55, 0xaa)), x, self.y, Some(w), Align::Start);
        self.y += h;
        let more: Vec<(&String, &Value)> = v.entries().iter().filter(|e| !matches!(e.0.as_str(), "enum" | "type" | "format" | "description" | "externalDocs" | "$ref") && !e.0.starts_with("x-")).map(|e| (&e.0, &e.1)).collect();
        self.said(&more, false, x, w);
        let about = doc.about(v);
        if !about.is_empty() {
            self.words(&about, x, w, Tone::MODEL);
        }
        self.outside(v, x, w);
        let look = v.map("xml");
        if !look.is_empty() {
            let grey = SpanStyle { italic: true, ..self.fixed(12.0, 600, Color::rgb(0x6b, 0x6b, 0x6b)) };
            let all = look.iter().map(|(k, v)| format!("\n   {k}: {}", v.scalar())).collect::<String>();
            let (_, h) = self.say(&format!("xml:{all}"), grey, x, self.y, Some(w), Align::Start);
            self.y += h;
        }
        if let Some(Value::List(l)) = v.get("enum") {
            let style = self.fixed(12.0, 600, INK);
            let shown = l.iter().take(SEVERAL).map(Value::scalar).collect::<Vec<_>>().join(", ");
            let id = hash(&shown, hash(kind, l.len() as u64));
            let (_, h) = self.say("Enum:", style, x, self.y, None, Align::Start);
            self.y += h;
            let long = l.len() > SEVERAL;
            let all = !long || self.is_open(id, false);
            let text = if all { format!("[ {} ]", l.iter().map(Value::scalar).collect::<Vec<_>>().join(", ")) } else { format!("[ {shown}, … ] ({} values)", l.len()) };
            let (tw, h) = self.say(&text, style, x, self.y, Some(w), Align::Start);
            if long && !self.shop.print {
                self.folds(Rect::new(x, self.y, tw, h), id, all);
            }
            self.y += h;
        }
    }
}
