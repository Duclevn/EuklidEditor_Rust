//! Values that fit a schema, as Swagger UI 5.34 makes them up (`json-schema-5-samples` and, for OpenAPI 3.1,
//! `json-schema-2020-12-samples`; Apache-2.0).
use super::{Doc, Open, Seen};
use crate::structured::Value;
use std::borrow::Cow;
use std::cell::Cell;

/// Members that only one side sees stay away from the other.
#[derive(Clone, Copy, Default)]
pub struct Sides {
    pub read: bool,
    pub write: bool,
}

/// An example as text, and whether it was cut because there would be no end to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Example {
    pub text: String,
    pub json: bool,
    pub cut: bool,
}

/// So many values make one example at most.
const MOST: usize = 20_000;
const LONGEST: usize = 10_000;

/// The example of a body: made up from its schema, or the one that the document gives.
pub fn example(doc: &Doc, schema: Option<(&Value, &Seen)>, media: &str, sides: Sides, given: Option<&Value>) -> Option<Example> {
    let m = Maker { doc, sides, left: Cell::new(MOST) };
    let none = Value::Map(vec![]);
    if schema.is_none() && given.is_none() {
        return None;
    }
    let text = if media.contains("xml") {
        match given {
            // XML that the document has written out is shown as it is, and not as a text within more XML.
            Some(Value::Text(t)) if t.trim_start().starts_with('<') => t.clone(),
            given => m.root(schema, given)?,
        }
    } else {
        let (s, seen) = schema.unwrap_or((&none, &None));
        let v = m.json(s, seen, given)?;
        let is_map = matches!(v, Value::Map(_) | Value::List(_) | Value::Null);
        if media.contains("yaml") || media.contains("yml") {
            // The page reads an example that is a text as YAML first.
            match &v {
                Value::Text(t) => yaml(&crate::yaml::load(t, crate::yaml::Schema::Core).ok().and_then(|mut v| v.pop()).unwrap_or(v)),
                v => yaml(v),
            }
        } else if is_map || media.contains("json") && matches!(v, Value::Text(_)) {
            v.json(0)
        } else {
            shown(&v)
        }
    };
    let json = serde_json::from_str::<serde::de::IgnoredAny>(&text).is_ok();
    Some(Example { text, json, cut: m.left.get() == 0 })
}

/// A value for a field of a form.
pub fn value(doc: &Doc, schema: &Value, seen: &Seen, sides: Sides) -> Option<Value> {
    Maker { doc, sides, left: Cell::new(MOST) }.json(schema, seen, None)
}

/// A schema joined with the first that it can be one of.
pub fn first_choice(doc: &Doc, s: &Value, seen: &Seen) -> Value {
    let m = Maker { doc, sides: Sides::default(), left: Cell::new(MOST) };
    match s.list("oneOf").first().or(s.list("anyOf").first()) {
        Some(f) => m.merge(s, &doc.open(f, seen).v),
        None => s.clone(),
    }
}
/// The type that decides what a field looks like.
pub fn kind(doc: &Doc, s: &Value) -> String {
    match s.get("type") {
        Some(Value::List(l)) if doc.is_new() => fold_type(l),
        Some(t) if t.truthy() => t.scalar(),
        _ => "string".into(),
    }
}

/// A value as JavaScript writes it where it wants a text.
pub fn shown(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        v => v.scalar(),
    }
}

struct Maker<'d> {
    doc: &'d Doc,
    sides: Sides,
    left: Cell<usize>,
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(Value::truthy)
}
fn number(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.parse().ok(),
        _ => None,
    }
}
fn count(v: Option<&Value>) -> Option<usize> {
    number(v).filter(|n| *n >= 0.0).map(|n| n as usize)
}
struct Ready<'a> {
    s: Cow<'a, Value>,
    seen: Seen,
    /// It gives its own example.
    own: bool,
    kind: String,
}

impl Maker<'_> {
    fn spend(&self) -> bool {
        self.left.set(self.left.get().saturating_sub(1));
        self.left.get() > 0
    }
    /// Whether a member is left out on this side.
    fn hides(&self, o: &Open) -> bool {
        o.v.is("deprecated") || self.other_side(&o.v)
    }
    fn other_side(&self, v: &Value) -> bool {
        v.is("readOnly") && !self.sides.read || v.is("writeOnly") && !self.sides.write
    }

    fn ready<'a>(&'a self, schema: &'a Value, seen: &Seen, given: bool) -> (Ready<'a>, Option<String>) {
        let o = self.doc.open(schema, seen);
        let (mut s, mut seen, at) = (o.v, o.seen, o.at);
        let own = |s: &Value| s.get("example").is_some() || s.get("default").is_some() || self.doc.is_new() && !s.list("examples").is_empty();
        let mut own_value = given || own(&s);
        if !own_value {
            let first = s.list("oneOf").first().or(s.list("anyOf").first()).cloned();
            if let Some(f) = first {
                let add = self.doc.open(&f, &seen);
                let more = self.merge(&s, &add.v);
                own_value = self.doc.is_new() && own(&more) || add.v.get("example").is_some();
                seen = Seen::clone(&add.seen);
                s = Cow::Owned(more);
            }
        }
        let has = |k: &str| s.get(k).is_some();
        let mut kind = match s.get("type") {
            Some(Value::List(l)) if self.doc.is_new() => fold_type(l),
            Some(Value::List(l)) => l.iter().map(Value::scalar).collect::<Vec<_>>().join(","),
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        };
        if kind.is_empty() {
            if self.doc.is_new() {
                kind = infer(&s);
            } else if truthy(s.get("properties")) || truthy(s.get("additionalProperties")) || has("maxProperties") || has("minProperties") {
                kind = "object".into();
            } else if truthy(s.get("items")) || has("minItems") || has("maxItems") {
                kind = "array".into();
            } else if ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum"].iter().any(|k| has(k)) {
                kind = "number".into();
            } else if !own_value && !has("enum") {
                kind = "string".into();
            }
        }
        (Ready { s, seen, own: own_value, kind }, at)
    }

    /// The members of one schema with those of another.
    fn merge(&self, to: &Value, from: &Value) -> Value {
        if self.doc.is_new() {
            return self.merge_new(to, from);
        }
        let mut v = match to {
            Value::Map(m) => m.clone(),
            _ => vec![],
        };
        let set = |v: &mut Vec<(String, Value)>, k: &str, x: Value| match v.iter_mut().find(|e| e.0 == k) {
            Some(e) => e.1 = x,
            None => v.push((k.to_owned(), x)),
        };
        for k in ["example", "default", "enum", "xml", "type", "maxProperties", "minProperties", "minItems", "maxItems", "minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "minLength", "maxLength"] {
            if let (None, Some(x)) = (v.iter().find(|e| e.0 == k), from.get(k)) {
                v.push((k.to_owned(), x.clone()));
            }
        }
        if let Some(Value::List(need)) = from.get("required") {
            let mut all = match v.iter().find(|e| e.0 == "required") {
                Some((_, Value::List(l))) => l.clone(),
                _ => vec![],
            };
            for n in need {
                if !all.contains(n) {
                    all.push(n.clone());
                }
            }
            set(&mut v, "required", Value::List(all));
        }
        if truthy(from.get("properties")) {
            let mut all = match v.iter().find(|e| e.0 == "properties") {
                Some((_, Value::Map(m))) => m.clone(),
                _ => vec![],
            };
            for (n, x) in from.map("properties") {
                if self.hides(&self.doc.open(x, &None)) || all.iter().any(|e| e.0 == *n) {
                    continue;
                }
                all.push((n.clone(), x.clone()));
            }
            set(&mut v, "properties", Value::Map(all));
        }
        if let Some(items) = from.get("items").filter(|i| truthy(Some(i))) {
            let own = v.iter().find(|e| e.0 == "items").map(|e| e.1.clone());
            let merged = match own {
                Some(o) => self.merge(&self.doc.open(&o, &None).v, &self.doc.open(items, &None).v),
                None => items.clone(),
            };
            set(&mut v, "items", merged);
        }
        Value::Map(v)
    }

    /// The same for OpenAPI 3.1: everything that only one of the two has, and what both have inside each other.
    fn merge_new(&self, to: &Value, from: &Value) -> Value {
        let (Value::Map(a), Value::Map(b)) = (to, from) else {
            return if matches!(to, Value::Bool(_)) { to.clone() } else if matches!(from, Value::Bool(_)) { from.clone() } else { Value::Map(vec![]) };
        };
        let mut v = b.clone();
        for (k, x) in a {
            match v.iter_mut().find(|e| e.0 == *k) {
                Some(e) => e.1 = x.clone(),
                None => v.push((k.clone(), x.clone())),
            }
        }
        for (k, x) in &mut v {
            let (Some(own), Some(other)) = (to.get(k), from.get(k)) else { continue };
            match (k.as_str(), own, other) {
                ("required", Value::List(a), Value::List(b)) => *x = Value::List(a.iter().chain(b.iter().filter(|n| !a.contains(n))).cloned().collect()),
                ("properties", Value::Map(a), Value::Map(b)) => {
                    let mut all: Vec<(String, Value)> = vec![];
                    for n in b.iter().chain(a.iter().filter(|p| !b.iter().any(|q| q.0 == p.0))).map(|p| &p.0) {
                        let find = |m: &[(String, Value)]| m.iter().find(|p| p.0 == *n).map(|p| p.1.clone());
                        let one = match (find(a), find(b)) {
                            (_, Some(b)) if self.other_side(&self.doc.open(&b, &None).v) => continue,
                            (Some(a), Some(b)) => self.merge_new(&self.doc.open(&a, &None).v, &self.doc.open(&b, &None).v),
                            (a, b) => a.or(b).unwrap_or(Value::Null),
                        };
                        all.push((n.clone(), one));
                    }
                    *x = Value::Map(all);
                }
                ("items" | "contains" | "contentSchema", a, b) => *x = self.merge_new(&self.doc.open(a, &None).v, &self.doc.open(b, &None).v),
                _ => {}
            }
        }
        Value::Map(v)
    }

    fn fit(&self, r: &Value, v: &mut Vec<Value>) {
        if let Some(most) = count(r.get("maxItems")) {
            v.truncate(most);
        }
        if let Some(least) = count(r.get("minItems")) {
            let (n, mut i) = (v.len(), 0);
            while v.len() < least && n > 0 && self.spend() {
                v.push(v[i % n].clone());
                i += 1;
            }
        }
        if self.doc.is_new() && r.is("uniqueItems") {
            let mut before: Vec<Value> = vec![];
            v.retain(|x| {
                let again = !matches!(x, Value::Map(_) | Value::List(_)) && before.contains(x);
                before.push(x.clone());
                !again
            });
        }
    }

    fn given(&self, r: &Ready, given: Option<&Value>) -> Value {
        let own = if self.doc.is_new() { r.s.list("examples").first().or(r.s.get("default")).or(r.s.get("example")) } else { r.s.get("example").or(r.s.get("default")) };
        given.or(own).cloned().unwrap_or(Value::Null)
    }

    /// Whether one more member fits, where there may be only so many.
    fn room(r: &Value, name: &str, added: usize, there: &dyn Fn(&str) -> bool) -> bool {
        let Some(most) = count(r.get("maxProperties")) else { return true };
        if added >= most {
            return false;
        }
        let need = r.list("required");
        if need.iter().any(|n| matches!(n, Value::Text(t) if t == name)) {
            return true;
        }
        let missing = need.iter().filter(|n| !there(&n.scalar())).count();
        most > added + missing
    }

    fn json(&self, schema: &Value, seen: &Seen, given: Option<&Value>) -> Option<Value> {
        if !self.spend() {
            return None;
        }
        let (r, at) = self.ready(schema, seen, given.is_some());
        let s = &*r.s;
        if r.own {
            return Some(match self.given(&r, given) {
                Value::Number(n) if r.kind == "string" => Value::Text(n),
                Value::Text(t) if r.kind != "string" => serde_json::from_str::<Value>(&t).map(Value::ordered).unwrap_or(Value::Text(t)),
                v => v,
            });
        }
        match r.kind.as_str() {
            "object" => {
                let mut out: Vec<(String, Value)> = vec![];
                let mut added = 0;
                let mapping = s.get("discriminator").map(|d| (d.text("propertyName").unwrap_or_default(), d.map("mapping"))).filter(|m| !m.1.is_empty());
                for (name, member) in s.map("properties") {
                    if self.hides(&self.doc.open(member, &r.seen)) || !Self::room(s, name, added, &|n| out.iter().any(|o| o.0 == n)) {
                        continue;
                    }
                    added += 1;
                    let named = mapping.as_ref().filter(|m| m.0 == name).zip(at.as_deref()).map(|(m, at)| m.1.iter().find(|p| format!("#{at}").contains(&p.1.scalar())).map(|p| Value::Text(p.0.clone())));
                    let v = match named {
                        Some(v) => v,
                        None => self.json(member, &r.seen, None),
                    };
                    if let Some(v) = v {
                        out.push((name.clone(), v));
                    }
                }
                let most = count(s.get("maxProperties"));
                let full = |added: usize| most.is_some_and(|m| added >= m);
                match s.get("additionalProperties").filter(|a| truthy(Some(a)) && !full(added)) {
                    Some(Value::Bool(_)) => out.push(("additionalProp1".into(), Value::Map(vec![]))),
                    Some(more) => {
                        let v = self.json(more, &r.seen, None);
                        let name = self.doc.open(more, &r.seen).v.text("x-additionalPropertiesName").unwrap_or("additionalProp").to_owned();
                        let n = count(s.get("minProperties")).filter(|m| added < *m).map_or(3, |m| m - added);
                        for i in 1..=n {
                            if full(added) || !self.spend() {
                                break;
                            }
                            if let Some(v) = &v {
                                out.push((format!("{name}{i}"), v.clone()));
                            }
                            added += 1;
                        }
                    }
                    None => {}
                }
                Some(Value::Map(out).ordered_once())
            }
            "array" => {
                let mut v = vec![];
                if let Some(c) = s.get("contains").filter(|c| self.doc.is_new() && matches!(c, Value::Map(_))) {
                    let one = self.json(c, &r.seen, None).unwrap_or(Value::Null);
                    let n = count(s.get("minContains")).unwrap_or(1).max(1);
                    v.extend(std::iter::repeat_n(one, n).take_while(|_| self.spend()));
                }
                let Some(items) = s.get("items").filter(|i| truthy(Some(i))) else {
                    return self.doc.is_new().then_some(Value::List(v));
                };
                let i = self.doc.open(items, &r.seen);
                let one_of = [i.v.list("anyOf"), i.v.list("oneOf")].into_iter().find(|l| !l.is_empty());
                let made: Vec<Value> = match one_of {
                    Some(l) => l
                        .iter()
                        .map(|x| {
                            let x = self.doc.open(x, &i.seen);
                            let both = self.merge(&x.v, &i.v);
                            self.json(&both, &x.seen, None).unwrap_or(Value::Null)
                        })
                        .collect(),
                    None => vec![self.json(items, &r.seen, None).unwrap_or(Value::Null)],
                };
                v.extend(made);
                self.fit(s, &mut v);
                Some(Value::List(v))
            }
            _ => self.simple(s, &r.kind),
        }
    }

    fn simple(&self, s: &Value, kind: &str) -> Option<Value> {
        if let Some(c) = s.get("const").filter(|_| self.doc.is_new()) {
            return Some(c.clone());
        }
        if let Some(Value::List(l)) = s.get("enum") {
            return l.first().cloned();
        }
        if self.doc.is_new() {
            return Some(self.newer(s, kind));
        }
        let format = s.text("format").unwrap_or_default();
        let text = |t: &str| Value::Text(t.to_owned());
        let v = match (kind, format) {
            ("file", _) => return None,
            ("string", "email") => text("user@example.com"),
            ("string", "date-time") => Value::Text(now()),
            ("string", "date") => text(&now()[..10]),
            ("string", "time") => text(&now()[11..]),
            ("string", "uuid") => text("3fa85f64-5717-4562-b3fc-2c963f66afa6"),
            ("string", "hostname") => text("example.com"),
            ("string", "ipv4") => text("198.51.100.42"),
            ("string", "ipv6") => text("2001:0db8:5b96:0000:0000:426f:8e17:642a"),
            ("string", _) => Value::Text(s.text("pattern").map_or("string".into(), fitting)),
            ("number" | "integer", _) => Value::Number("0".into()),
            ("boolean", _) => Value::Bool(true),
            _ => Value::Text(format!("Unknown Type: {}", s.get("type").map(Value::scalar).unwrap_or("undefined".into()))),
        };
        Some(match v {
            Value::Number(n) => {
                let mut n = n;
                let bound = |k: &str, open: &str, by: f64| {
                    let v = number(s.get(k))?;
                    Some(js_number(if s.is(open) { v + by } else { v }))
                };
                if let Some(m) = bound("minimum", "exclusiveMinimum", 1.0) {
                    n = m;
                }
                if let Some(m) = bound("maximum", "exclusiveMaximum", -1.0) {
                    n = m;
                }
                Value::Number(n)
            }
            Value::Text(t) => {
                Value::Text(as_long(s, &t))
            }
            v => v,
        })
    }

    /// A plain value for OpenAPI 3.1, which knows more formats.
    fn newer(&self, s: &Value, kind: &str) -> Value {
        let format = s.text("format").unwrap_or_default();
        let start = if matches!(format, "float" | "double") { 0.1 } else { 0.0 };
        match kind {
            "null" => Value::Null,
            "boolean" => Value::Bool(true),
            "number" | "integer" => Value::Number(js_number(within(s, start))),
            "string" => {
                let made = if let Some(p) = s.text("pattern") {
                    as_long(s, &fitting(p))
                } else if !format.is_empty() {
                    by_format(format)
                } else if let (Some(inner), Some(_)) = (s.get("contentSchema"), s.text("contentMediaType")) {
                    match self.json(inner, &Seen::None, None) {
                        Some(v @ (Value::Map(_) | Value::List(_) | Value::Null)) => v.compact(),
                        Some(v) => as_long(s, &v.scalar()),
                        None => String::new(),
                    }
                } else if let Some(m) = s.text("contentMediaType") {
                    of_media(m).into()
                } else {
                    as_long(s, "string")
                };
                Value::Text(encoded(&made, s.text("contentEncoding").unwrap_or_default()))
            }
            kind => Value::Text(format!("Unknown Type: {kind}")),
        }
    }

    // ---- XML ----

    /// The whole document of an example.
    fn root(&self, schema: Option<(&Value, &Seen)>, given: Option<&Value>) -> Option<String> {
        let mut name = None;
        if let Some((s, seen)) = schema {
            let o = self.doc.open(s, seen);
            if o.v.get("xml").and_then(|x| x.text("name")).is_none() {
                match &o.at {
                    Some(at) => name = at.rsplit('/').next().map(super::unescape),
                    None if ["type", "items", "properties", "additionalProperties"].iter().any(|k| truthy(o.v.get(k))) => {
                        return Some("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- XML example cannot be generated; root element name is undefined -->".into());
                    }
                    None => {}
                }
            }
        }
        let v = self.xml(schema, given, None, name.as_deref())?;
        if let Value::Text(t) = v {
            return Some(t);
        }
        let mut out = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".to_owned();
        match &v {
            Value::List(l) => l.iter().enumerate().for_each(|(i, x)| write(x, 0, i + 1 == l.len(), &mut out)),
            v => write(v, 0, true, &mut out),
        }
        Some(out)
    }

    /// An element: an object whose one member is its name with what is in it. A list where there are several.
    fn xml(&self, schema: Option<(&Value, &Seen)>, given: Option<&Value>, look: Option<&Value>, name: Option<&str>) -> Option<Value> {
        if !self.spend() {
            return None;
        }
        let empty = Value::Map(vec![]);
        let none = Seen::None;
        let (s, seen) = schema.unwrap_or((&empty, &none));
        let (r, _) = self.ready(s, seen, given.is_some());
        let s = &*r.s;
        let look = s.get("xml").or(look).unwrap_or(&empty);
        let own_name = look.text("name").or(name);
        let prefix = look.text("prefix");
        let shown_as = format!("{}{}", prefix.map(|p| format!("{p}:")).unwrap_or_default(), own_name.unwrap_or("notagname"));
        let mut attributes: Vec<(String, Value)> = vec![];
        if let Some(n) = look.text("namespace") {
            attributes.push((prefix.map_or("xmlns".into(), |p| format!("xmlns:{p}")), Value::Text(n.into())));
        }
        let wrapped = look.is("wrapped");
        let element = |v: Value| Some(Value::Map(vec![(shown_as.clone(), v)]));
        let with = |a: Vec<(String, Value)>| Value::Map(vec![("_attr".into(), Value::Map(a))]);
        let mut kind = r.kind.clone();
        let mut inside: Vec<Value> = vec![];
        let add = |inside: &mut Vec<Value>, x: Option<Value>| match x {
            Some(Value::List(l)) => inside.extend(l),
            Some(v) => inside.push(v),
            None => {}
        };
        if r.own {
            let v = self.given(&r, given);
            if schema.is_none() {
                kind = match &v {
                    Value::List(_) => "array",
                    Value::Map(_) => "object",
                    _ => "",
                }
                .into();
            }
            match (kind.as_str(), v) {
                ("array" | "object", Value::Text(t)) => return Some(Value::Text(t)),
                ("array", v) => {
                    let l = match v {
                        Value::List(l) => l,
                        v => vec![v],
                    };
                    let items = s.get("items").filter(|i| truthy(Some(i)));
                    let mut all: Vec<Value> = l.iter().filter_map(|x| self.xml(items.map(|i| (i, &r.seen)), Some(x), items.is_some().then_some(look), own_name.filter(|_| items.is_some()))).collect();
                    self.fit(s, &mut all);
                    if !wrapped {
                        return Some(Value::List(all));
                    }
                    if !attributes.is_empty() {
                        all.push(with(attributes));
                    }
                    return element(Value::List(all));
                }
                ("object", Value::Map(m)) => {
                    let mut added = 0;
                    for (n, x) in &m {
                        let member = s.map("properties").iter().find(|p| p.0 == *n).map(|p| &p.1);
                        if let Some(o) = member.map(|p| self.doc.open(p, &r.seen)) {
                            if self.other_side(&o.v) {
                                continue;
                            }
                            if let Some(l) = o.v.get("xml").filter(|x| x.is("attribute")) {
                                attributes.push((l.text("name").unwrap_or(n).to_owned(), x.clone()));
                                continue;
                            }
                        }
                        if !Self::room(s, n, added, &|_| true) {
                            continue;
                        }
                        added += 1;
                        let bare = Value::Map(vec![]);
                        let more = s.get("additionalProperties") != Some(&Value::Bool(false)) && schema.is_some();
                        let as_schema = member.or(more.then_some(&bare)).map(|p| (p, &r.seen));
                        add(&mut inside, self.xml(as_schema, Some(x), None, as_schema.is_some().then_some(n)));
                    }
                    if !attributes.is_empty() {
                        inside.push(with(attributes));
                    }
                    return element(Value::List(inside));
                }
                (_, v) => return element(if attributes.is_empty() { v } else { Value::List(vec![with(attributes), v]) }),
            }
        }
        match kind.as_str() {
            "object" => {
                let mut added = 0;
                for (n, member) in s.map("properties") {
                    let o = self.doc.open(member, &r.seen);
                    if self.hides(&o) {
                        continue;
                    }
                    if let Some(l) = o.v.get("xml").filter(|x| x.is("attribute")) {
                        let v = o.v.get("example").or(o.v.get("default")).or(o.v.list("enum").first()).cloned().or_else(|| self.simple(&o.v, &o.v.get("type").map(Value::scalar).unwrap_or_default()));
                        attributes.push((l.text("name").unwrap_or(n).to_owned(), v.unwrap_or(Value::Null)));
                        continue;
                    }
                    let x = self.xml(Some((member, &r.seen)), None, None, Some(n));
                    if !Self::room(s, n, added, &|_| true) {
                        continue;
                    }
                    added += 1;
                    add(&mut inside, x);
                }
                if !attributes.is_empty() {
                    inside.push(with(attributes));
                }
                let most = count(s.get("maxProperties"));
                let full = |added: usize| most.is_some_and(|m| added >= m);
                match s.get("additionalProperties").filter(|a| truthy(Some(a)) && !full(added)) {
                    Some(Value::Bool(_)) => inside.push(Value::Map(vec![("additionalProp".into(), Value::Text("Anything can be here".into()))])),
                    Some(more) => {
                        let x = self.xml(Some((more, &r.seen)), None, None, None);
                        let o = self.doc.open(more, &r.seen);
                        if o.v.get("xml").and_then(|x| x.text("name")).is_some_and(|n| n != "notagname") {
                            add(&mut inside, x);
                        } else {
                            let v = x.as_ref().and_then(|x| x.get("notagname")).cloned();
                            let name = o.v.text("x-additionalPropertiesName").unwrap_or("additionalProp");
                            let n = count(s.get("minProperties")).filter(|m| added < *m).map_or(3, |m| m - added);
                            for i in 1..=n {
                                if full(added) || !self.spend() {
                                    break;
                                }
                                inside.push(Value::Map(vec![(format!("{name}{i}"), v.clone().unwrap_or(Value::Null))]));
                                added += 1;
                            }
                        }
                    }
                    None => {}
                }
                element(Value::List(inside))
            }
            "array" => {
                let items = s.get("items").filter(|i| truthy(Some(i)))?;
                let i = self.doc.open(items, &r.seen);
                let own_look = i.v.get("xml").unwrap_or(look);
                let one_of = [i.v.list("anyOf"), i.v.list("oneOf")].into_iter().find(|l| !l.is_empty());
                let mut all = vec![];
                match one_of {
                    Some(l) => {
                        for x in l {
                            let x = self.doc.open(x, &i.seen);
                            let own = x.v.get("xml").is_some();
                            let both = self.merge(&x.v, &i.v);
                            let v = self.xml(Some((&both, &x.seen)), None, Some(own_look), own_name.filter(|_| !own));
                            all.extend(v);
                        }
                    }
                    None if wrapped => all.extend(self.xml(Some((items, &r.seen)), None, Some(own_look), own_name)),
                    None => return self.xml(Some((items, &r.seen)), None, Some(own_look), own_name),
                }
                self.fit(s, &mut all);
                if !wrapped {
                    return Some(Value::List(all));
                }
                if !attributes.is_empty() {
                    all.push(with(attributes));
                }
                element(Value::List(all))
            }
            kind => {
                let v = self.simple(s, kind)?;
                element(if attributes.is_empty() { v } else { Value::List(vec![with(attributes), v]) })
            }
        }
    }
}

fn escape(v: &Value) -> String {
    v.scalar().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// An element, a tab deeper for each level.
fn write(v: &Value, level: usize, last: bool, out: &mut String) {
    let Value::Map(m) = v else {
        out.push_str(&escape(v));
        return;
    };
    let Some((name, v)) = m.first() else { return };
    let mut attributes: Vec<String> = vec![];
    let mut text: Option<String> = None;
    let mut inside: Vec<&Value> = vec![];
    let mut lines = false;
    match v {
        Value::List(l) => {
            lines = true;
            for x in l {
                match x {
                    Value::Map(m) if m.first().is_some_and(|m| m.0 == "_attr") => attributes.extend(m[0].1.entries().iter().map(|(k, v)| format!("{k}=\"{}\"", escape(v)))),
                    Value::Map(_) => inside.push(x),
                    Value::List(_) | Value::Null => {}
                    x => {
                        text = Some(escape(x));
                        lines = false;
                    }
                }
            }
        }
        Value::Map(_) | Value::Null => {}
        v => text = Some(escape(v)),
    }
    let pad = "\t".repeat(level);
    out.push_str(&format!("{pad}<{name}{}", attributes.iter().map(|a| format!(" {a}")).collect::<String>()));
    let end = if last { "" } else { "\n" };
    if !lines && text.is_none() {
        out.push_str("/>");
        out.push('\n');
        return;
    }
    out.push('>');
    if lines {
        out.push('\n');
        inside.iter().for_each(|x| write(x, level + 1, false, out));
        out.push_str(&pad);
    } else {
        out.push_str(&text.unwrap_or_default());
    }
    out.push_str(&format!("</{name}>{end}"));
}

// ---- Texts ----

/// A text cut or drawn out to the length that its schema asks for.
fn as_long(s: &Value, t: &str) -> String {
    let mut c: Vec<char> = t.chars().collect();
    if let Some(most) = count(s.get("maxLength")) {
        c.truncate(most);
    }
    if let Some(least) = count(s.get("minLength")) {
        let mut i = 0;
        while c.len() < least.min(LONGEST) && !c.is_empty() {
            c.push(c[i % c.len()]);
            i += 1;
        }
    }
    c.into_iter().collect()
}

/// The number between the bounds that is nearest to the start.
fn within(s: &Value, start: f64) -> f64 {
    let step = if start == 0.0 { 1.0 } else { f64::EPSILON };
    let most = |a: Option<f64>, b: Option<f64>, f: fn(f64, f64) -> f64| match (a, b) {
        (Some(a), Some(b)) => Some(f(a, b)),
        (a, b) => a.or(b),
    };
    let low = most(number(s.get("minimum")), number(s.get("exclusiveMinimum")).map(|n| n + step), f64::max);
    let high = most(number(s.get("maximum")), number(s.get("exclusiveMaximum")).map(|n| n - step), f64::min);
    // Zero is no bound to JavaScript's "or".
    let some = |n: Option<f64>| n.filter(|n| *n != 0.0);
    let crossed = low.unwrap_or(0.0) > high.unwrap_or(0.0) && start != 0.0;
    let n = if crossed { start } else { some(low).or(some(high)).unwrap_or(start) };
    match number(s.get("multipleOf")).filter(|m| *m > 0.0) {
        Some(m) if n % m != 0.0 => n + m - n % m,
        _ => n,
    }
}

fn by_format(f: &str) -> String {
    match f {
        "date-time" => return now(),
        "date" => return now()[..10].into(),
        "time" => return now()[11..].into(),
        "int32" | "int64" => "0",
        "float" | "double" => "0.1",
        "email" => "user@example.com",
        "idn-email" => "실례@example.com",
        "hostname" => "example.com",
        "idn-hostname" => "실례.com",
        "ipv4" => "198.51.100.42",
        "ipv6" => "2001:0db8:5b96:0000:0000:426f:8e17:642a",
        "uri" => "https://example.com/",
        "uri-reference" => "path/index.html",
        "iri" => "https://실례.com/",
        "iri-reference" => "path/실례.html",
        "uuid" => "3fa85f64-5717-4562-b3fc-2c963f66afa6",
        "uri-template" => "https://example.com/dictionary/{term:1}/{term}",
        "json-pointer" => "/a/b/c",
        "relative-json-pointer" => "1/0",
        "duration" => "P3D",
        "password" => "********",
        "regex" => "^[a-z]+$",
        _ => "string",
    }
    .into()
}

fn of_media(m: &str) -> &'static str {
    match m.split(';').next().unwrap_or(m) {
        "text/css" => ".selector { border: 1px solid red }",
        "text/csv" => "value1,value2,value3",
        "text/html" | "application/xhtml+xml" => "<p>content</p>",
        "text/calendar" => "BEGIN:VCALENDAR",
        "text/javascript" => "console.dir('Hello world!');",
        "text/xml" => "<person age=\"30\">John Doe</person>",
        "application/json" => "{\"key\":\"value\"}",
        "application/ld+json" => "{\"name\": \"John Doe\"}",
        // Swagger UI shows random bytes for pictures, sounds and the like.
        _ => "string",
    }
}

fn encoded(t: &str, how: &str) -> String {
    let bits = |letters: &[u8], each: u32, full: usize| {
        let mut out = String::new();
        let (mut held, mut n) = (0u32, 0);
        for b in t.bytes() {
            held = (held & 0xff) << 8 | b as u32;
            n += 8;
            while n >= each {
                n -= each;
                out.push(letters[(held >> n & ((1 << each) - 1)) as usize] as char);
            }
        }
        if n > 0 {
            out.push(letters[(held << (each - n) & ((1 << each) - 1)) as usize] as char);
        }
        while full > 0 && !out.len().is_multiple_of(full) {
            out.push('=');
        }
        out
    };
    match how {
        "base64" => bits(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", 6, 4),
        "base64url" => bits(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_", 6, 0),
        "base32" => bits(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", 5, 8),
        "base16" => bits(b"0123456789abcdef", 4, 0),
        _ => t.into(),
    }
}

/// A text that a pattern lets through: as few letters as it takes, each the first one that fits.
pub fn fitting(pattern: &str) -> String {
    use regex_syntax::hir::{Hir, HirKind};
    fn put(h: &Hir, room: &mut usize, out: &mut String) {
        if out.len() > LONGEST || *room == 0 {
            return;
        }
        *room -= 1;
        match h.kind() {
            HirKind::Empty | HirKind::Look(_) => {}
            HirKind::Literal(l) => out.push_str(&String::from_utf8_lossy(&l.0)),
            HirKind::Class(c) => {
                let first = match c {
                    regex_syntax::hir::Class::Unicode(u) => u.ranges().iter().flat_map(|r| [r.start().max(' '), r.end()].into_iter().filter(|c| *c >= r.start() && *c <= r.end() && *c >= ' ')).next(),
                    regex_syntax::hir::Class::Bytes(b) => b.ranges().first().map(|r| r.start() as char),
                };
                // A letter or a digit says more than the first sign of all.
                let has = |x: char| match c {
                    regex_syntax::hir::Class::Unicode(u) => u.ranges().iter().any(|r| r.start() <= x && x <= r.end()),
                    regex_syntax::hir::Class::Bytes(b) => b.ranges().iter().any(|r| (r.start() as char) <= x && x <= r.end() as char),
                };
                out.extend(['0', 'a', 'A'].into_iter().find(|x| has(*x)).or(first));
            }
            HirKind::Repetition(r) => {
                let n = if r.min == 0 && r.max != Some(0) && matches!(r.sub.kind(), HirKind::Class(_)) && out.is_empty() { 1 } else { r.min };
                for _ in 0..n.min(100) {
                    put(&r.sub, room, out);
                }
            }
            HirKind::Capture(c) => put(&c.sub, room, out),
            HirKind::Concat(v) => v.iter().for_each(|h| put(h, room, out)),
            HirKind::Alternation(v) => {
                if let Some(h) = v.first() {
                    put(h, room, out);
                }
            }
        }
    }
    let Ok(h) = regex_syntax::ParserBuilder::new().nest_limit(60).build().parse(pattern) else { return "string".into() };
    let mut out = String::new();
    put(&h, &mut 10_000, &mut out);
    out
}

/// The time as `2026-01-31T09:30:00.000Z`.
fn now() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let (days, s) = ((t.as_secs() / 86_400) as i64, t.as_secs() % 86_400);
    // Days to a date, after Howard Hinnant.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", s / 3600, s / 60 % 60, s % 60, t.subsec_millis())
}

/// A number as JavaScript writes it.
pub fn js_number(n: f64) -> String {
    let a = n.abs();
    if n == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&a) {
        return n.to_string();
    }
    let s = format!("{n:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

/// The one of several types that says the most.
fn fold_type(l: &[Value]) -> String {
    let all: Vec<String> = l.iter().map(Value::scalar).collect();
    ["array", "object"].into_iter().find(|t| all.iter().any(|a| a == t)).map(str::to_owned).or_else(|| all.iter().find(|a| *a != "null").or(all.first()).cloned()).unwrap_or_default()
}

/// The type that the words of a schema belong to.
fn infer(s: &Value) -> String {
    let kinds: [(&str, &[&str]); 4] = [
        ("array", &["items", "prefixItems", "contains", "maxContains", "minContains", "maxItems", "minItems", "uniqueItems", "unevaluatedItems"]),
        ("object", &["properties", "additionalProperties", "patternProperties", "propertyNames", "minProperties", "maxProperties", "required", "dependentSchemas", "dependentRequired", "unevaluatedProperties"]),
        ("string", &["pattern", "format", "minLength", "maxLength", "contentEncoding", "contentMediaType", "contentSchema"]),
        ("number", &["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf"]),
    ];
    for (k, words) in kinds {
        if words.iter().any(|w| s.get(w).is_some()) {
            return k.into();
        }
    }
    let of = |v: &Value| match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.contains(['.', 'e']) => "number",
        Value::Number(_) => "integer",
        Value::Text(_) => "string",
        Value::List(_) => "array",
        Value::Map(_) => "object",
    };
    s.get("const").or(s.list("enum").first()).map_or("string", of).into()
}

/// A value as js-yaml writes it.
fn yaml(v: &Value) -> String {
    fn scalar(v: &Value) -> String {
        let Value::Text(t) = v else { return v.scalar() };
        let plain = !t.is_empty()
            && t.trim() == t
            && !t.contains(['\n', '#', ':']) | (t.contains(':') && !t.contains(": ") && !t.ends_with(':') && !t.contains(" #") && !t.contains('\n'))
            && !t.starts_with(['-', '?', '[', ']', '{', '}', ',', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`', '='])
            && !matches!(crate::yaml::load(t, crate::yaml::Schema::Core).ok().and_then(|mut v| v.pop()), Some(Value::Null | Value::Bool(_) | Value::Number(_)))
            // Dates are times to a reader of YAML.
            && !(t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' && t[..4].bytes().all(|b| b.is_ascii_digit()));
        if plain {
            t.clone()
        } else if t.contains('\n') {
            serde_json::to_string(t).unwrap_or_default()
        } else {
            format!("'{}'", t.replace('\'', "''"))
        }
    }
    fn put(v: &Value, level: usize, out: &mut String) {
        let pad = "  ".repeat(level);
        match v {
            Value::Map(m) => {
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 {
                        out.push('\n');
                        out.push_str(&pad);
                    }
                    out.push_str(&scalar(&Value::Text(k.clone())));
                    out.push(':');
                    match x {
                        Value::Map(m) if !m.is_empty() => {
                            out.push('\n');
                            out.push_str(&"  ".repeat(level + 1));
                            put(x, level + 1, out);
                        }
                        Value::List(l) if !l.is_empty() => {
                            out.push('\n');
                            out.push_str(&"  ".repeat(level + 1));
                            put(x, level + 1, out);
                        }
                        x => {
                            out.push(' ');
                            put(x, level, out);
                        }
                    }
                }
                if m.is_empty() {
                    out.push_str("{}");
                }
            }
            Value::List(l) => {
                for (i, x) in l.iter().enumerate() {
                    if i > 0 {
                        out.push('\n');
                        out.push_str(&pad);
                    }
                    out.push_str("- ");
                    put(x, level + 1, out);
                }
                if l.is_empty() {
                    out.push_str("[]");
                }
            }
            v => out.push_str(&scalar(v)),
        }
    }
    let mut out = String::new();
    put(v, 0, &mut out);
    out
}
