//! The documentation of an API: what Swagger UI 5.34, which 1.1.1 shows it with, makes of a document (Apache-2.0).
//!
//! References are followed when something is shown, not before: documents point in circles, and most of a long one is
//! never opened. Nothing is requested, and references outside the document are refused.
pub mod sample;

use crate::flow::{Block, Kind};
use crate::structured::{self, Value, Written};
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    Two,
    Three,
    /// OpenAPI 3.1 and 3.2: schemas are those of JSON Schema 2020-12.
    New,
}

pub struct Doc {
    pub root: Value,
    pub version: Version,
}

/// A part of a document, with a mark that changes when what it shows may have changed.
#[derive(Clone)]
pub struct Part {
    pub doc: Arc<Doc>,
    mark: u64,
}
impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        self.mark == other.mark
    }
}
impl fmt::Debug for Part {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:x}", self.mark)
    }
}

/// The parts, in the places where Swagger UI has them.
#[derive(Clone, Debug, PartialEq)]
pub enum Api {
    /// What is wrong in the document, each with where it is.
    Wrong(Vec<(String, String)>),
    Title(Part),
    /// The band with the servers and the locks.
    Bar(Part),
    Tag { name: String, about: Vec<Block>, more: String },
    /// `at` is the way to it in the document.
    Operation { tag: String, method: String, path: String, at: Vec<String>, part: Part },
    /// It names no operation.
    Nothing,
    Webhooks,
    Models(Part),
}

/// The references that were followed on the way to a place.
pub type Seen = Option<Rc<Link>>;
#[derive(Debug)]
pub struct Link {
    to: String,
    up: Seen,
}
/// Whether a reference leads back to where it comes from. Up to OpenAPI 3.0 one into a part that was followed counts
/// too, as there.
fn within(seen: &Seen, to: &str, new: bool) -> bool {
    let inside = |a: &str, b: &str| a == b || !new && a.strip_prefix(b).is_some_and(|r| r.is_empty() || r.starts_with('/'));
    let mut at = seen;
    while let Some(l) = at {
        if inside(&l.to, to) || inside(to, &l.to) {
            return true;
        }
        at = &l.up;
    }
    false
}
fn along(seen: &Seen, to: &str) -> Seen {
    Some(Rc::new(Link { to: to.into(), up: seen.clone() }))
}
pub fn start(at: &str) -> Seen {
    along(&None, at)
}

/// In a part of an `allOf`, what each reference in it has behind it is written after it: once the parts are one, the way
/// to a member is that of its own part and not that of the others.
fn note_way(v: &mut Value, seen: &Seen) {
    match v {
        Value::Map(m) => {
            for (k, x) in m {
                match x {
                    Value::Text(r) if k == "$ref" => {
                        if r.starts_with('#') && !r.contains('\0') {
                            let mut at = seen;
                            r.push('\0');
                            while let Some(l) = at {
                                r.push_str(&l.to);
                                r.push('\0');
                                at = &l.up;
                            }
                        }
                    }
                    _ if matches!(k.as_str(), "example" | "examples" | "default" | "enum") && !x.is_map() => {}
                    x => note_way(x, seen),
                }
            }
        }
        Value::List(l) => l.iter_mut().for_each(|x| note_way(x, seen)),
        _ => {}
    }
}
/// A reference and the way to it, where that was noted.
fn way<'r>(r: &'r str, seen: &Seen) -> (&'r str, Seen) {
    let r = r.trim_start_matches('#');
    match r.split_once('\0') {
        None => (r, seen.clone()),
        Some((to, way)) => (to, way.split_terminator('\0').rev().fold(None, |seen, to| along(&seen, to))),
    }
}

/// A value with its references followed and the parts of its `allOf` in one.
pub struct Open<'a> {
    pub v: Cow<'a, Value>,
    pub seen: Seen,
    /// What the reference was, `/components/schemas/Pet`.
    pub at: Option<String>,
}
impl Open<'_> {
    /// The name under which the document lists a schema.
    pub fn name(&self) -> Option<String> {
        self.at.as_deref().and_then(schema_name)
    }
    /// It would go round in circles from here on.
    pub fn circular(&self) -> Option<&str> {
        self.v.text("$ref").map(|r| r.split('\0').next().unwrap_or(r))
    }
}

pub fn schema_name(at: &str) -> Option<String> {
    let at = at.trim_start_matches('#');
    at.strip_prefix("/definitions/").or_else(|| at.strip_prefix("/components/schemas/")).map(unescape)
}
/// A step of a pointer as its name.
pub fn unescape(s: &str) -> String {
    let s = s.replace("~1", "/").replace("~0", "~");
    if s.contains('%') { euklid_core::terminal::links::percent_decode(&s) } else { s }
}

impl Doc {
    pub fn is_new(&self) -> bool {
        self.version == Version::New
    }
    pub fn is_two(&self) -> bool {
        self.version == Version::Two
    }
    pub fn at(&self, pointer: &str) -> Option<&Value> {
        let mut at = &self.root;
        for step in pointer.trim_start_matches(['#', '/']).split('/').filter(|s| !s.is_empty()) {
            let name = step.replace("~1", "/").replace("~0", "~");
            at = match at {
                Value::List(l) => l.get(name.parse::<usize>().ok()?)?,
                _ => at.get(&name).or_else(|| at.get(&unescape(step)))?,
            };
        }
        Some(at)
    }

    pub fn open<'a>(&'a self, v: &'a Value, seen: &Seen) -> Open<'a> {
        let (mut v, mut seen, mut at) = (v, seen.clone(), None);
        while let Some(Value::Text(r)) = v.get("$ref") {
            let (to, behind) = way(r, &seen);
            seen = behind;
            if within(&seen, to, self.is_new()) {
                return Open { v: Cow::Borrowed(v), seen, at };
            }
            let Some(x) = self.at(to) else {
                // Without the reference that leads nowhere.
                let rest = v.entries().iter().filter(|e| e.0 != "$ref").cloned().collect();
                return Open { v: Cow::Owned(Value::Map(rest)), seen, at };
            };
            seen = along(&seen, to);
            at = Some(to.to_owned());
            if self.is_new() && v.entries().len() > 1 {
                // From OpenAPI 3.1 on, what stands beside a reference counts too.
                let mut both = x.entries().to_vec();
                for (k, y) in v.entries().iter().filter(|e| e.0 != "$ref") {
                    match both.iter_mut().find(|e| e.0 == *k) {
                        Some(e) => e.1 = y.clone(),
                        None => both.push((k.clone(), y.clone())),
                    }
                }
                let v = Value::Map(both);
                let (v, seen) = if v.get("$ref").is_some() || v.get("allOf").is_some() {
                    let Open { v, seen, .. } = self.open(&v, &seen);
                    (v.into_owned(), seen)
                } else {
                    (v, seen)
                };
                return Open { v: Cow::Owned(v), seen, at };
            }
            v = x;
        }
        if !matches!(v.get("allOf"), Some(Value::List(_))) {
            return Open { v: Cow::Borrowed(v), seen, at };
        }
        let mut all = Value::Map(vec![]);
        self.gather(v, &mut seen, &mut all, 0);
        Open { v: Cow::Owned(all), seen, at }
    }
    /// The parts of an `allOf` into one, and then what stands beside it.
    fn gather(&self, v: &Value, seen: &mut Seen, all: &mut Value, depth: usize) {
        let own: Vec<(String, Value)> = v.entries().iter().filter(|e| e.0 != "allOf").cloned().collect();
        let before = seen.clone();
        for part in v.list("allOf") {
            if depth > 32 {
                break;
            }
            let mut part = part;
            let mut own = before.clone();
            while let Some(Value::Text(r)) = part.get("$ref") {
                let (to, behind) = way(r, &own);
                let Some(x) = self.at(to).filter(|_| !within(&behind, to, self.is_new())) else { break };
                own = along(&behind, to);
                *seen = along(seen, to);
                part = x;
            }
            if part.text("$ref").is_some() {
                // Back to itself, or to nothing: there is no more to add.
                continue;
            }
            if part.get("allOf").is_some() {
                let mut inner = Value::Map(vec![]);
                self.gather(part, &mut own.clone(), &mut inner, depth + 1);
                blend(all, &inner);
            } else {
                let mut part = part.clone();
                note_way(&mut part, &own);
                blend(all, &part);
            }
        }
        for k in ["example", "examples"] {
            if own.iter().any(|e| e.0 == k && !matches!(e.1, Value::Null)) {
                if let Value::Map(m) = all {
                    m.retain(|e| e.0 != k);
                }
            }
        }
        let mut own = Value::Map(own);
        note_way(&mut own, &before);
        blend(all, &own);
    }

    pub fn follow<'a>(&'a self, v: &'a Value) -> Cow<'a, Value> {
        self.open(v, &None).v
    }
    /// The references that lead nowhere, with the place where each is.
    fn lost(&self) -> Vec<(String, String)> {
        fn look<'v>(doc: &Doc, v: &'v Value, at: &mut Vec<&'v str>, known: &mut HashMap<&'v str, bool>, out: &mut Vec<(String, String)>) {
            match v {
                Value::Map(m) => {
                    for (k, x) in m {
                        // What stands in an example is a value and no part of the document.
                        let value = matches!(k.as_str(), "example" | "examples" | "x-example" | "default" | "enum" | "value") && !at.last().is_some_and(|l| matches!(*l, "properties" | "schemas" | "definitions"));
                        match x {
                            Value::Text(r) if k == "$ref" && r.starts_with('#') => {
                                if !*known.entry(r).or_insert_with(|| doc.at(r).is_some()) && out.len() < 100 {
                                    out.push((format!("{}.$ref", at.join(".")), format!("Could not resolve reference: Could not resolve pointer: {} does not exist in document", r.trim_start_matches('#'))));
                                }
                            }
                            _ if value || k.starts_with("x-") => {}
                            x => {
                                at.push(k);
                                look(doc, x, at, known, out);
                                at.pop();
                            }
                        }
                    }
                }
                Value::List(l) => {
                    for x in l {
                        at.push("[]");
                        look(doc, x, at, known, out);
                        at.pop();
                    }
                }
                _ => {}
            }
        }
        let mut out = vec![];
        look(self, &self.root, &mut vec![], &mut HashMap::new(), &mut out);
        out
    }
    /// The schemas that the document names.
    pub fn schemas(&self) -> &[(String, Value)] {
        if self.is_two() { self.root.map("definitions") } else { self.root.get("components").map_or(&[], |c| c.map("schemas")) }
    }
    pub fn locks(&self) -> &[(String, Value)] {
        if self.is_two() { self.root.map("securityDefinitions") } else { self.root.get("components").map_or(&[], |c| c.map("securitySchemes")) }
    }
    pub fn has_locks(&self) -> bool {
        if self.is_two() { self.root.get("securityDefinitions").is_some() } else { self.root.get("components").is_some_and(|c| c.get("securitySchemes").is_some()) }
    }
    fn walk(&self, at: &[String]) -> Option<&Value> {
        at.iter().try_fold(&self.root, |v, k| v.get(k))
    }

    /// An operation with what it takes over from its path and from the whole document.
    pub fn operation(&self, at: &[String]) -> Value {
        let own = self.walk(at).unwrap_or(&Value::Null);
        let Value::Map(mut m) = self.follow(own).into_owned() else { return Value::Map(vec![]) };
        let item = self.walk(&at[..at.len() - 1]).map(|i| self.follow(i));
        for k in ["consumes", "produces", "security"] {
            if !matches!(m.iter().find(|e| e.0 == k), Some((_, Value::List(_)))) {
                if let Some(x) = self.root.get(k) {
                    m.retain(|e| e.0 != k);
                    m.push((k.into(), x.clone()));
                }
            }
        }
        let shared = item.as_ref().map_or(&[][..], |i| i.list("parameters"));
        let Some((_, Value::List(own))) = m.iter_mut().find(|e| e.0 == "parameters") else {
            if !shared.is_empty() {
                m.push(("parameters".into(), Value::List(shared.to_vec())));
            }
            return Value::Map(m);
        };
        for p in shared {
            // As there, a name is enough to be the same.
            let same = |q: &Value| ["name", "$ref"].iter().any(|k| p.text(k).is_some() && p.text(k) == q.text(k)) || p.is_map() != q.is_map();
            if !own.iter().any(same) {
                own.push(p.clone());
            }
        }
        Value::Map(m)
    }
}

/// Members of `from` into `to`: objects are joined, lists put one after the other, anything else is taken over.
fn blend(to: &mut Value, from: &Value) {
    match (to, from) {
        (Value::Map(a), Value::Map(b)) => {
            for (k, x) in b {
                match a.iter_mut().find(|e| e.0 == *k) {
                    Some(e) if k == "enum" => match (&mut e.1, x) {
                        (Value::List(a), Value::List(b)) => b.iter().for_each(|x| {
                            if !a.contains(x) {
                                a.push(x.clone());
                            }
                        }),
                        (e, x) => blend(e, x),
                    },
                    Some(e) => blend(&mut e.1, x),
                    None => a.push((k.clone(), x.clone())),
                }
            }
        }
        (Value::List(a), Value::List(b)) => a.extend(b.iter().cloned()),
        (a, b) => *a = b.clone(),
    }
}

/// `array<string>`, as beside a parameter.
pub fn type_label(doc: &Doc, s: &Value, seen: &Seen, depth: usize) -> String {
    let o = doc.open(s, seen);
    let v = &*o.v;
    if depth > 20 {
        return "any".into();
    }
    if doc.is_new() {
        return new_label(doc, v, &o.seen, depth);
    }
    if let Some(i) = v.get("items") {
        let inner = if matches!(i, Value::Map(_)) { type_label(doc, i, &o.seen, depth + 1) } else { "any".into() };
        return format!("array<{}>", if inner.is_empty() { "any" } else { &inner });
    }
    match v.get("type") {
        Some(t) => t.scalar(),
        None => String::new(),
    }
}
fn new_label(doc: &Doc, v: &Value, seen: &Seen, depth: usize) -> String {
    match v {
        Value::Bool(true) => return "any".into(),
        Value::Bool(false) => return "never".into(),
        Value::Map(_) => {}
        _ => return "any".into(),
    }
    if v.get("$ref").is_some() {
        return "any".into();
    }
    let of = |x: &Value| type_label(doc, x, seen, depth + 1);
    let array = || match (v.get("prefixItems"), v.get("items")) {
        (Some(Value::List(l)), i) => format!("array<[{}], {}>", l.iter().map(of).collect::<Vec<_>>().join(", "), i.map_or("any".into(), of)),
        (_, Some(i)) => format!("array<{}>", of(i)),
        _ => "array<any>".into(),
    };
    let has = |k: &[&str]| k.iter().any(|k| v.get(k).is_some());
    let guess = || {
        let t = if has(&["prefixItems", "items", "contains"]) {
            return Some(array());
        } else if has(&["properties", "additionalProperties", "patternProperties"]) {
            "object"
        } else if matches!(v.text("format"), Some("int32" | "int64")) {
            "integer"
        } else if matches!(v.text("format"), Some("float" | "double")) {
            "number"
        } else if has(&["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf"]) {
            "number | integer"
        } else if has(&["pattern", "format", "minLength", "maxLength", "contentEncoding", "contentMediaType"]) {
            "string"
        } else {
            match v.get("const")? {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(n) if n.contains(['.', 'e']) => "number",
                Value::Number(_) => "integer",
                Value::Text(_) => "string",
                Value::List(_) => "array<any>",
                Value::Map(_) => "object",
            }
        };
        Some(t.to_owned())
    };
    if v.get("not").is_some_and(|n| n.truthy() && of(n) == "any") {
        return "never".into();
    }
    let named = |t: &str| if t == "array" { array() } else { t.to_owned() };
    let own = match v.get("type") {
        Some(Value::List(l)) => Some(l.iter().map(|t| named(&t.scalar())).collect::<Vec<_>>().join(" | ")),
        Some(Value::Text(t)) if matches!(t.as_str(), "null" | "boolean" | "object" | "array" | "number" | "integer" | "string") => Some(named(t)),
        _ => guess(),
    };
    let several = |k: &str, by: &str| match v.get(k) {
        Some(Value::List(l)) => Some(format!("({})", l.iter().map(of).collect::<Vec<_>>().join(by))),
        _ => None,
    };
    let all: Vec<String> = [own, several("oneOf", " | "), several("anyOf", " | "), several("allOf", " & ")].into_iter().flatten().filter(|s| !s.is_empty()).collect();
    if all.is_empty() { "any".into() } else { all.join(" | ") }
}

/// What a schema demands of its values, in the short words of JSON Schema 2020-12's own view.
pub fn demands(s: &Value) -> Vec<(&'static str, String)> {
    let n = |k: &str| match s.get(k) {
        Some(Value::Number(n)) => n.parse::<f64>().ok().map(|f| (f, sample::js_number(f))),
        _ => None,
    };
    let mut v: Vec<(&'static str, String)> = vec![];
    if let Some((m, t)) = n("multipleOf").filter(|m| m.0 > 0.0 && m.0 != 1.0) {
        v.push(("number", match t.split_once('.') {
            Some((_, d)) if !t.contains('e') => {
                let by = 10f64.powi(d.len() as i32);
                format!("multiple of {}/{}", sample::js_number((m * by).round()), sample::js_number(by))
            }
            _ => format!("multiple of {t}"),
        }));
    }
    let (low, high, over, under) = (n("minimum"), n("maximum"), n("exclusiveMinimum"), n("exclusiveMaximum"));
    let opens = over.as_ref().is_some_and(|o| low.as_ref().is_none_or(|l| l.0 < o.0));
    let shuts = under.as_ref().is_some_and(|u| high.as_ref().is_none_or(|h| h.0 > u.0));
    let first = if opens { over } else { low }.map(|f| f.1);
    let last = if shuts { under } else { high }.map(|f| f.1);
    match (first, last) {
        (Some(a), Some(b)) => v.push(("number", format!("{}{a}, {b}{}", if opens { "(" } else { "[" }, if shuts { ")" } else { "]" }))),
        (Some(a), None) => v.push(("number", format!("{} {a}", if opens { ">" } else { "≥" }))),
        (None, Some(b)) => v.push(("number", format!("{} {b}", if shuts { "<" } else { "≤" }))),
        _ => {}
    }
    let range = |what: &str, a: &str, b: &str| match (n(a), n(b)) {
        (Some(a), Some(b)) if a.0 == b.0 => Some(format!("{} {what}", a.1)),
        (Some(a), Some(b)) => Some(format!("[{}, {}] {what}", a.1, b.1)),
        (Some(a), None) => Some(format!("≥ {} {what}", a.1)),
        (None, Some(b)) => Some(format!("≤ {} {what}", b.1)),
        _ => None,
    };
    if let Some(f) = s.text("format") {
        v.push(("string", f.into()));
    }
    v.extend(range("characters", "minLength", "maxLength").map(|t| ("string", t)));
    if let Some(p) = s.text("pattern") {
        v.push(("string", format!("matches {p}")));
    }
    if let Some(p) = s.text("contentMediaType") {
        v.push(("string", format!("media type: {p}")));
    }
    if let Some(p) = s.text("contentEncoding") {
        v.push(("string", format!("encoding: {p}")));
    }
    let unique = s.is("uniqueItems");
    match range(if unique { "unique items" } else { "items" }, "minItems", "maxItems") {
        Some(t) => v.push(("array", t)),
        None if unique => v.push(("array", "unique".into())),
        None => {}
    }
    v.extend(range("contained items", "minContains", "maxContains").map(|t| ("array", t)));
    v.extend(range("properties", "minProperties", "maxProperties").map(|t| ("object", t)));
    v
}

/// Where there is more to read: 1.1.1 leaves out what is at an address on the web, here its words and the address are shown.
pub fn more_words(docs: &Value) -> String {
    [docs.text("description"), docs.text("url")].into_iter().flatten().collect::<Vec<_>>().join(": ")
}

/// Markdown of a part. Links and pictures are words only: 1.1.1 lets an API's documentation lead nowhere.
pub fn words(s: &str, loose: bool) -> Vec<Block> {
    crate::markdown::notes(s, loose).into_iter().map(|mut b| {
        b.set_lines(&|_| None);
        b.without_links();
        b
    }).collect()
}
impl Doc {
    pub fn about(&self, v: &Value) -> Vec<Block> {
        v.text("description").map(|d| words(d, self.is_two())).unwrap_or_default()
    }
}

const METHODS: [&str; 9] = ["get", "put", "post", "delete", "options", "head", "patch", "trace", "query"];

pub fn is_method(m: &str) -> bool {
    METHODS.contains(&m)
}

fn mark(v: &impl Hash, all: u64) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    all.hash(&mut h);
    h.finish()
}

/// Whether the version key holds what the standard asks for: `swagger: 2.0` without quotes is a number.
pub fn is_api(v: &Value) -> bool {
    matches!(v.get("openapi"), Some(Value::Text(_))) || matches!(v.get("swagger"), Some(Value::Text(s)) if s == "2.0")
}

/// The documentation of an API as blocks. `None` when it is a document of another kind.
pub fn blocks(text: &str, written: Written) -> Option<Vec<Block>> {
    Some(match structured::parse(text, written) {
        Ok(v) if !is_api(&v) => return None,
        Ok(v) => match outside(&v, "$") {
            Some(r) => structured::problem(text, written, format!("OpenAPI references are not allowed: {r}: only same-document fragment references are allowed")),
            None => blocks_of(v),
        },
        Err(e) => structured::problem(text, written, e),
    })
}
pub fn blocks_of(root: Value) -> Vec<Block> {
    let root = root.ordered();
    let version = match root.get("openapi").map(Value::scalar) {
        Some(v) if v.starts_with("3.0") => Version::Three,
        Some(_) => Version::New,
        None => Version::Two,
    };
    // Everything but the paths can show up in any of them.
    let all = mark(&root.entries().iter().filter(|e| e.0 != "paths" && e.0 != "webhooks").collect::<Vec<_>>(), 0);
    let doc = Arc::new(Doc { root, version });
    let part = |mark| Part { doc: doc.clone(), mark };
    let api = |a| Block::new(Kind::Api(a));
    let lost = doc.lost();
    let mut out = vec![];
    if !lost.is_empty() {
        out.push(api(Api::Wrong(lost)));
    }
    out.push(Block { id: "api".into(), ..api(Api::Title(part(all))) });
    let has = |k: &str| !doc.root.list(k).is_empty();
    if !doc.is_two() && has("servers") || doc.is_two() && has("schemes") || doc.has_locks() {
        out.push(api(Api::Bar(part(all))));
    }

    // Under its tags, one after the other as the document names them, and then as they turn up.
    let mut tags: Vec<(String, Vec<Block>)> = vec![];
    for t in doc.root.list("tags") {
        if let Some(n) = t.get("name").map(Value::scalar).filter(|n| !tags.iter().any(|t| t.0 == *n)) {
            tags.push((n, vec![]));
        }
    }
    let of = |tag: &str, method: &str, path: &str, at: Vec<String>, op: &Value, item: &Value| {
        let shared = item.list("parameters");
        let mark = mark(&(op, shared, &at), all);
        api(Api::Operation { tag: tag.into(), method: method.into(), path: path.into(), at, part: part(mark) })
    };
    let steps = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for (path, item) in doc.root.map("paths") {
        let from = item.text("$ref").and_then(|r| doc.at(r));
        // A path that is a reference: its operations are shown where they stand.
        let (item, base) = match (from, item.text("$ref")) {
            (Some(i), Some(r)) => (i, r.trim_start_matches(['#', '/']).split('/').map(unescape).collect::<Vec<_>>()),
            _ => (item, steps(&["paths", path])),
        };
        let more = item.map("additionalOperations").iter().filter(|o| !METHODS.contains(&o.0.to_lowercase().as_str())).map(|o| (o, true));
        for ((method, op), extra) in item.entries().iter().filter(|o| METHODS.contains(&o.0.as_str())).map(|o| (o, false)).chain(more) {
            if !op.is_map() {
                continue;
            }
            let mut at = base.clone();
            if extra {
                at.push("additionalOperations".into());
            }
            at.push(method.clone());
            let mut own: Vec<String> = vec![];
            for t in op.list("tags").iter().map(Value::scalar) {
                if !own.contains(&t) {
                    own.push(t);
                }
            }
            if own.is_empty() {
                own.push("default".into());
            }
            for tag in own {
                let block = of(&tag, method, path, at.clone(), op, item);
                match tags.iter_mut().find(|t| t.0 == tag) {
                    Some(t) => t.1.push(block),
                    None => tags.push((tag, vec![block])),
                }
            }
        }
    }
    let any = !tags.is_empty();
    for (name, ops) in tags {
        let own = doc.root.list("tags").iter().find(|t| t.get("name").map(Value::scalar).as_ref() == Some(&name));
        let docs = own.and_then(|t| t.get("externalDocs"));
        let more = docs.map(more_words).unwrap_or_default();
        out.push(Block { id: format!("tag-{name}"), ..api(Api::Tag { about: own.map(|o| doc.about(o)).unwrap_or_default(), more, name }) });
        out.extend(ops);
    }
    if !any {
        out.push(api(Api::Nothing));
    }
    if doc.is_new() && !doc.root.map("webhooks").is_empty() {
        out.push(api(Api::Webhooks));
        for (name, item) in doc.root.map("webhooks") {
            let (item, base) = match item.text("$ref").and_then(|r| Some((doc.at(r)?, r))) {
                Some((i, r)) => (i, r.trim_start_matches(['#', '/']).split('/').map(unescape).collect::<Vec<_>>()),
                None => (item, steps(&["webhooks", name])),
            };
            for (method, op) in item.entries().iter().filter(|o| METHODS.contains(&o.0.as_str()) && o.1.is_map()) {
                let at = base.iter().cloned().chain([method.clone()]).collect();
                out.push(of("webhooks", method, name, at, op, item));
            }
        }
    }
    if !doc.schemas().is_empty() {
        out.push(Block { id: "schemas".into(), ..api(Api::Models(part(all))) });
    }
    out
}

fn outside(v: &Value, at: &str) -> Option<String> {
    match v {
        Value::Map(m) => m.iter().find_map(|(k, x)| match x {
            Value::Text(s) if k == "$ref" => {
                let l = s.to_lowercase();
                (!s.starts_with('#') || s.contains('\\') || l.starts_with("#http:") || l.starts_with("#https:") || l.starts_with("#//")).then(|| format!("{at}.$ref"))
            }
            _ => outside(x, &format!("{at}.{k}")),
        }),
        Value::List(l) => l.iter().enumerate().find_map(|(i, x)| outside(x, &format!("{at}[{i}]"))),
        _ => None,
    }
}
