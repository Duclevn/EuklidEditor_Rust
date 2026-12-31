//! What something is made of, for OpenAPI 3.1: the view of JSON Schema 2020-12.
use super::parts::Look;
use super::*;
use crate::openapi::Open;

const PALE: Color = Color::rgb(0x6b, 0x6b, 0x6b);
const KIND: Color = Color::rgb(0x55, 0x55, 0xaa);
/// So far to the right stands what is inside.
const STEP: f32 = 21.0;

/// How far in a part is, and whether all of what is around it was opened at once.
#[derive(Clone, Copy)]
struct At {
    level: usize,
    all: bool,
}

/// The letters of a name.
#[derive(Clone, Copy, PartialEq)]
enum Name {
    Big,
    Member,
    Word,
    Said,
}

struct Bit {
    text: String,
    style: SpanStyle,
    badge: Option<Color>,
    /// What a press on it opens or closes.
    press: Option<(u64, bool)>,
}

impl Flow<'_> {
    /// One that stands by itself: in the list of schemas, by its name there, or in place of an example.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn schema(&mut self, doc: &Doc, s: &Value, seen: &Seen, name: Option<&str>, look: Look, id: u64, x: f32, w: f32) {
        let o = doc.open(s, seen);
        let (top, n) = (self.y, self.out.items.len());
        // In the list of schemas one that is shut has the name that stands in it, and not that of a part of it.
        let shut = name.is_some() && !self.shop.opens(id, false, 1, false);
        let title = if shut { s.get("title") } else { o.v.get("title") }.map(Value::scalar);
        let own = match name {
            Some(n) => title.unwrap_or_else(|| n.to_owned()),
            None => o.name().or(title).unwrap_or_default(),
        };
        let (pad, left) = if name.is_some() { (12.0, 20.0) } else { (10.0, 10.0) };
        self.y += self.px(pad);
        let shut = if name.is_some() { 0 } else { look.deep };
        self.node(doc, &o, &own, Name::Big, false, &[], At { level: 0, all: false }, Look { deep: shut, ..look }, id, x + self.px(left), w - 2.0 * self.px(left));
        self.y += self.px(pad);
        self.out.items.insert(n, Item { rect: Rect::new(x, top, w, self.y - top), shape: Shape::Fill { radius: self.px(4.0), color: Color::BLACK.with_alpha(if name.is_some() { 13 } else { 26 }) }, pane: None });
    }

    fn letters(&self, n: Name) -> SpanStyle {
        match n {
            Name::Big => self.sans(16.0, 700, Color::rgb(0x50, 0x50, 0x50)),
            Name::Member => self.fixed(12.0, 700, INK),
            Name::Word => self.sans(12.0, 700, INK),
            Name::Said => SpanStyle { italic: true, ..self.sans(12.0, 700, PALE) },
        }
    }
    fn kind_bit(&self, t: String) -> Bit {
        Bit { text: t, style: self.fixed(12.0, 700, KIND), badge: None, press: None }
    }
    /// The words of a line one after the other, over several lines where they do not fit.
    fn bits(&mut self, v: Vec<Bit>, x: f32, from: f32, w: f32) {
        let line = self.px(22.0);
        let mut at = from;
        for b in v {
            let pad = if b.badge.is_some() { self.px(3.0) } else { 0.0 };
            let most = w - 2.0 * pad;
            let mut bw = self.wide(&b.text, b.style).min(most);
            if at > x && at + bw + 2.0 * pad > x + w {
                self.y += line;
                at = x;
            }
            let l = Rc::new(self.shape(&Rich::plain(&b.text), b.style, Some(most), Align::Start, 1.5));
            bw = bw.max(l.width().min(most));
            let h = l.height();
            let r = Rect::new(at, self.y + (line - self.px(b.style.size / self.shop.k * 1.5)) / 2.0, bw + 2.0 * pad, h);
            match b.badge {
                Some(c) if c == b.style.color => self.dashes(r, c),
                Some(c) => self.fill(r, 4.0, c),
                None => {}
            }
            self.say(&b.text, b.style, at + pad, r.y, Some(most), Align::Start);
            if let Some((id, open)) = b.press.filter(|_| !self.shop.print) {
                self.folds(r, id, open);
            }
            if h > line {
                self.y += h - line;
            }
            at += r.w + self.px(10.0);
        }
        self.y += line;
    }
    /// A dashed line around something.
    fn dashes(&mut self, r: Rect, c: Color) {
        let (dash, k) = (self.px(3.0), self.shop.k);
        let mut at = dash;
        while at < r.w - dash {
            for y in [r.y, r.bottom() - k] {
                self.fill(Rect::new(r.x + at, y, dash, k), 0.0, c);
            }
            at += 1.7 * dash;
        }
        let mut at = dash;
        while at < r.h - dash {
            for x in [r.x, r.right() - k] {
                self.fill(Rect::new(x, r.y + at, k, dash), 0.0, c);
            }
            at += 1.7 * dash;
        }
    }
    /// A name with an arrow, and what stands behind it. True when it is open; `all` is then whether everything in it is.
    #[allow(clippy::too_many_arguments)]
    fn fold_head(&mut self, name: &str, letters: Name, need: bool, at: At, deep: usize, id: u64, x: f32, w: f32, rest: Vec<Bit>) -> (bool, bool) {
        let every = sub(id, "all");
        let all = at.all || self.shop.told(every);
        let first = all || at.level < deep;
        let open = self.shop.opens(id, first, at.level + 1, false);
        let style = self.letters(letters);
        let mut from = x;
        let top = self.y;
        if !name.is_empty() {
            let mut r = Rich::plain(name);
            if need {
                r.push("*", &[Mark::Color(Color::rgb(255, 0, 0))]);
            }
            let tall = self.px(style.size / self.shop.k * 1.5);
            let (nw, h) = self.say_rich(&r, style, x, top + (self.px(22.0) - tall) / 2.0, Some(w - self.px(100.0)), Align::Start);
            from += nw + self.px(1.0);
            self.y = top + (h - tall).max(0.0);
        }
        let d = self.px(18.0);
        self.item(Rect::new(from, self.y + self.px(2.0), d, d), Shape::Tick { to: if open { Way::Up } else { Way::Right }, color: Color::BLACK });
        self.folds(Rect::new(x, top, from + d - x, self.y + self.px(22.0) - top), id, open);
        from += d + self.px(11.0);
        let grey = self.sans(12.0, 400, Color::rgb(0xaf, 0xae, 0xae));
        // To open all of it, or to shut it with one press.
        let press = if open { (id, true) } else { (every, false) };
        let mut v = vec![Bit { text: if open { "Collapse all" } else { "Expand all" }.into(), style: grey, badge: None, press: Some(press) }];
        v.extend(rest);
        self.bits(v, x, from, w);
        (open, all)
    }
    /// The dashed line beside what is inside something that is open.
    fn beside(&mut self, x: f32, from: f32) {
        let (dash, k) = (self.px(3.0), self.shop.k);
        let mut y = from;
        while y < self.y {
            self.fill(Rect::new(x, y, k, dash.min(self.y - y)), 0.0, Color::BLACK.with_alpha(36));
            y += 2.0 * dash;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn node(&mut self, doc: &Doc, o: &Open, name: &str, letters: Name, need: bool, after: &[String], at: At, look: Look, id: u64, x: f32, w: f32) {
        let v = &*o.v;
        let mut rest = vec![];
        let red = self.fixed(12.0, 400, Color::rgb(255, 0, 0));
        let grey = self.fixed(12.0, 400, Color::rgb(0x80, 0x80, 0x80));
        for (k, t, style) in [("deprecated", "deprecated", red), ("readOnly", "read-only", grey), ("writeOnly", "write-only", grey)] {
            if v.is(k) {
                rest.push(Bit { text: t.into(), style, badge: None, press: None });
            }
        }
        rest.push(self.kind_bit(openapi::type_label(doc, v, &o.seen, 0)));
        for (of, t) in openapi::demands(v) {
            let back = if of == "string" { Color::rgb(0xd6, 0x9e, 0x2e) } else { Color::rgb(0x80, 0x5a, 0xd5) };
            rest.push(Bit { text: t, style: self.fixed(12.0, 600, Color::WHITE), badge: Some(back), press: None });
        }
        if !opens(v) && after.is_empty() {
            let mut r = Rich::plain(name);
            if need {
                r.push("*", &[Mark::Color(Color::rgb(255, 0, 0))]);
            }
            let style = self.letters(letters);
            let mut from = x;
            if !name.is_empty() {
                let tall = self.px(style.size / self.shop.k * 1.5);
                let (nw, h) = self.say_rich(&r, style, x, self.y + (self.px(22.0) - tall) / 2.0, Some(w * 0.6), Align::Start);
                from += nw + self.px(10.0);
                self.y += (h - tall).max(0.0);
            }
            self.bits(rest, x, from, w);
            return;
        }
        let (open, all) = self.fold_head(name, letters, need, at, look.deep, id, x, w, rest);
        if !open {
            return;
        }
        let top = self.y;
        let (ix, iw) = (x + self.px(STEP), w - self.px(STEP));
        let inner = At { level: at.level + 1, all };
        let about = doc.about(v);
        if !about.is_empty() {
            self.y += self.px(3.0);
            let old = self.color;
            self.words(&about, x + self.px(2.0), iw, Tone::MODEL);
            self.color = old;
            self.y += self.px(3.0);
        }
        let below = |f: &mut Self| f.y += f.px(4.0);
        let part = |f: &mut Self, s: &Value, name: &str, letters: Name, need: bool, after: &[String], key: &str| {
            below(f);
            let inside = doc.open(s, &o.seen);
            f.node(doc, &inside, name, letters, need, after, inner, look, sub(id, key), ix, iw);
        };
        let needed = v.list("required");
        for (n, p) in v.map("properties") {
            let sides = doc.open(p, &o.seen);
            if sides.v.is("readOnly") && !look.sides.read || sides.v.is("writeOnly") && !look.sides.write {
                continue;
            }
            let after: Vec<String> = v.map("dependentRequired").iter().filter(|d| matches!(&d.1, Value::List(l) if l.iter().any(|x| x.scalar() == *n))).map(|d| d.0.clone()).collect();
            part(self, p, n, Name::Member, needed.iter().any(|r| r.scalar() == *n), &after, &format!("properties/{n}"));
        }
        for (n, p) in v.map("patternProperties") {
            part(self, p, &format!("/{n}/"), Name::Member, false, &[], &format!("patternProperties/{n}"));
        }
        let word = |f: &mut Self, name: &str, says: &str| {
            below(f);
            let style = f.letters(Name::Word);
            let (nw, _) = f.say(name, style, ix, f.y + f.px(2.0), None, Align::Start);
            let b = f.kind_bit(says.into());
            f.bits(vec![b], ix, ix + nw + f.px(10.0), iw);
        };
        for (k, n) in [("additionalProperties", "Additional properties"), ("unevaluatedProperties", "Unevaluated properties"), ("propertyNames", "Property names")] {
            match v.get(k) {
                None => {}
                Some(Value::Bool(b)) if k == "additionalProperties" => word(self, n, if *b { "allowed" } else { "forbidden" }),
                Some(p) => part(self, p, n, Name::Word, false, &[], k),
            }
        }
        let several = |f: &mut Self, k: &str, name: &str| {
            let l = v.list(k);
            if l.is_empty() {
                return;
            }
            below(f);
            let own = sub(id, k);
            let kind = openapi::type_label(doc, &Value::Map(vec![(k.into(), Value::List(l.to_vec()))]), &o.seen, 0);
            let bit = f.kind_bit(kind);
            let (open, all) = f.fold_head(name, Name::Word, false, inner, look.deep, own, ix, iw, vec![bit]);
            if open {
                let top = f.y;
                for (i, p) in l.iter().enumerate() {
                    f.y += f.px(4.0);
                    let p = doc.open(p, &o.seen);
                    let title = p.v.get("title").or(p.v.get("$anchor")).or(p.v.get("$id")).map(Value::scalar).unwrap_or_default();
                    f.node(doc, &p, format!("#{i} {title}").trim_end(), Name::Member, false, &[], At { level: inner.level + 1, all }, look, sub(own, &i.to_string()), ix + f.px(STEP), iw - f.px(STEP));
                }
                f.beside(ix, top);
            }
        };
        several(self, "allOf", "All of");
        several(self, "anyOf", "Any of");
        several(self, "oneOf", "One of");
        for (k, n) in [("not", "Not"), ("if", "If"), ("then", "Then"), ("else", "Else")] {
            if let Some(p) = v.get(k) {
                part(self, p, n, Name::Word, false, &[], k);
            }
        }
        self.listed(doc, o, "dependentSchemas", "Dependent schemas", Name::Word, inner, look, id, ix, iw);
        several(self, "prefixItems", "Prefix items");
        for (k, n) in [("items", "Items"), ("unevaluatedItems", "Unevaluated items"), ("contains", "Contains"), ("contentSchema", "Content schema")] {
            if let Some(p) = v.get(k) {
                part(self, p, n, Name::Word, false, &[], k);
            }
        }
        if let Some(e @ Value::List(_)) = v.get("enum") {
            self.shown(e, "Enum", Name::Word, inner, look.deep, sub(id, "enum"), ix, iw);
        }
        if let Some(c) = v.get("const") {
            self.shown(c, "Const", Name::Word, inner, look.deep, sub(id, "const"), ix, iw);
        }
        if !after.is_empty() {
            below(self);
            let style = self.letters(Name::Word);
            let (nw, _) = self.say("Required when defined", style, ix, self.y + self.px(2.0), None, Align::Start);
            let red = self.fixed(12.0, 600, Color::rgb(255, 0, 0));
            let v = after.iter().map(|a| Bit { text: a.clone(), style: red, badge: Some(red.color), press: None }).collect();
            self.bits(v, ix, ix + nw + self.px(10.0), iw);
        }
        if let Some(d) = v.get("default") {
            self.shown(d, "Default", Name::Word, inner, look.deep, sub(id, "default"), ix, iw);
        }
        if !v.list("examples").is_empty() {
            self.shown(&v.get("examples").cloned().unwrap_or(Value::Null), "Examples", Name::Word, inner, look.deep, sub(id, "examples"), ix, iw);
        }
        self.group(v, "discriminator", "Discriminator", inner, look, id, ix, iw);
        self.group(v, "xml", "XML", inner, look, id, ix, iw);
        self.group(v, "externalDocs", "External documentation", inner, look, id, ix, iw);
        if let Some(e) = v.get("example") {
            self.shown(e, "Example", Name::Said, inner, look.deep, sub(id, "example"), ix, iw);
        }
        for k in ["$schema", "$id", "$anchor", "$dynamicAnchor", "$ref"] {
            if let Some(t) = v.text(k) {
                self.shown(&Value::Text(t.into()), k, Name::Said, inner, look.deep, 0, ix, iw);
            }
        }
        self.listed(doc, o, "$defs", "$defs", Name::Said, inner, look, id, ix, iw);
        for k in ["$dynamicRef", "$comment"] {
            if let Some(t) = v.text(k) {
                self.shown(&Value::Text(t.into()), k, Name::Said, inner, look.deep, 0, ix, iw);
            }
        }
        self.beside(x, top);
    }

    /// Schemas with names of their own.
    #[allow(clippy::too_many_arguments)]
    fn listed(&mut self, doc: &Doc, o: &Open, key: &str, name: &str, letters: Name, at: At, look: Look, id: u64, x: f32, w: f32) {
        let l = o.v.map(key);
        if l.is_empty() {
            return;
        }
        self.y += self.px(4.0);
        let own = sub(id, key);
        let bit = self.kind_bit("object".into());
        let (open, all) = self.fold_head(name, letters, false, at, look.deep, own, x, w, vec![bit]);
        if open {
            let top = self.y;
            for (n, s) in l {
                self.y += self.px(4.0);
                let s = doc.open(s, &o.seen);
                self.node(doc, &s, n, Name::Member, false, &[], At { level: at.level + 1, all }, look, sub(own, n), x + self.px(STEP), w - self.px(STEP));
            }
            self.beside(x, top);
        }
    }

    /// What OpenAPI adds to a schema: a few names with their values.
    #[allow(clippy::too_many_arguments)]
    fn group(&mut self, v: &Value, key: &str, name: &str, at: At, look: Look, id: u64, x: f32, w: f32) {
        let own: &[(String, Value)] = v.map(key);
        if own.is_empty() {
            return;
        }
        let mut lines: Vec<(String, String)> = vec![];
        let mut rest = vec![];
        let grey = self.fixed(12.0, 400, Color::rgb(0x80, 0x80, 0x80));
        let get = |k: &str| own.iter().find(|e| e.0 == k).map(|e| e.1.scalar());
        match key {
            "discriminator" => {
                rest.extend(get("propertyName").map(|t| Bit { text: t, style: grey, badge: None, press: None }));
                lines.extend(v.get(key).map(|d| d.map("mapping")).unwrap_or_default().iter().map(|(k, t)| (k.clone(), t.scalar())));
            }
            "xml" => {
                for k in ["attribute", "wrapped"] {
                    if get(k).as_deref() == Some("true") {
                        rest.push(Bit { text: k.into(), style: grey, badge: None, press: None });
                    }
                }
                lines.extend(["name", "namespace", "prefix"].iter().filter_map(|k| Some((k.to_string(), get(k)?))));
            }
            _ => lines.extend(["description", "url"].iter().filter_map(|k| Some((k.to_string(), get(k)?)))),
        }
        rest.push(self.kind_bit("object".into()));
        self.y += self.px(4.0);
        if lines.is_empty() {
            let style = self.letters(Name::Said);
            let (nw, _) = self.say(name, style, x, self.y + self.px(2.0), None, Align::Start);
            self.bits(rest, x, x + nw + self.px(10.0), w);
            return;
        }
        let (open, _) = self.fold_head(name, Name::Said, false, at, look.deep, sub(id, key), x, w, rest);
        if open {
            let top = self.y;
            for (k, t) in lines {
                if k == "description" {
                    let style = self.sans(12.0, 400, PALE);
                    let (_, h) = self.say(&t, style, x + self.px(2.0), self.y + self.px(2.0), Some(w), Align::Start);
                    self.y += h + self.px(4.0);
                } else {
                    self.pair(&k, &t, Name::Said, x + self.px(STEP), w - self.px(STEP));
                }
            }
            self.beside(x, top);
        }
    }
    fn pair(&mut self, name: &str, value: &str, letters: Name, x: f32, w: f32) {
        self.y += self.px(4.0);
        let mut r = Rich::plain(name);
        let from = r.text.len();
        r.push(&format!("={value}"), &[]);
        let mut style = self.letters(letters);
        style.weight = 400;
        r.marks.push((0..from, Mark::Bold));
        let (_, h) = self.say_rich(&r, style, x, self.y + self.px(2.0), Some(w), Align::Start);
        self.y += h + self.px(4.0);
    }
    /// A value that opens like a tree.
    #[allow(clippy::too_many_arguments)]
    fn shown(&mut self, v: &Value, name: &str, letters: Name, at: At, deep: usize, id: u64, x: f32, w: f32) {
        let (kind, inside): (&str, Vec<(String, &Value)>) = match v {
            Value::List(l) => ("array", l.iter().enumerate().map(|(i, v)| (format!("#{i}"), v)).collect()),
            Value::Map(m) => ("object", m.iter().map(|(k, v)| (k.clone(), v)).collect()),
            v => return self.pair(name, &v.compact(), letters, x, w),
        };
        self.y += self.px(4.0);
        if inside.is_empty() {
            let style = self.letters(letters);
            let (nw, _) = self.say(name, style, x, self.y + self.px(2.0), None, Align::Start);
            let bit = self.kind_bit(format!("empty {kind}"));
            self.bits(vec![bit], x, x + nw + self.px(10.0), w);
            return;
        }
        let bit = self.kind_bit(kind.into());
        let (open, all) = self.fold_head(name, letters, false, at, deep, id, x, w, vec![bit]);
        if open {
            let top = self.y;
            for (n, v) in inside {
                self.shown(v, &n, letters, At { level: at.level + 1, all }, deep, sub(id, &n), x + self.px(STEP), w - self.px(STEP));
            }
            self.beside(x, top);
        }
    }
}

/// Whether there is more to a schema than its first line says.
fn opens(v: &Value) -> bool {
    const FULL: [&str; 22] = [
        "$schema", "$vocabulary", "$id", "$anchor", "$dynamicAnchor", "$ref", "$dynamicRef", "$defs", "$comment", "allOf", "anyOf", "oneOf", "dependentSchemas", "prefixItems", "properties", "patternProperties", "description", "enum", "examples",
        "xml", "discriminator", "externalDocs",
    ];
    const THERE: [&str; 14] =
        ["not", "if", "then", "else", "items", "contains", "additionalProperties", "propertyNames", "unevaluatedItems", "unevaluatedProperties", "const", "contentSchema", "default", "example"];
    FULL.iter().any(|k| v.get(k).is_some_and(Value::truthy)) || THERE.iter().any(|k| v.get(k).is_some())
}
