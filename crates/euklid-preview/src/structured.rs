//! YAML as a tree, OpenAPI as documentation, CSV as a table.
use crate::flow::{Align, Block, Cell, Kind, Mark, Rich};
use euklid_paint::Color;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::fmt;

/// The original's limits.
const MAX_NODES: usize = 20_000;
const MAX_DEPTH: usize = 100;
const MAX_ROWS: usize = 10_000;
const MAX_COLUMNS: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Value;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a value")
            }
            fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
                Ok(Value::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
                Ok(Value::Number(v.to_string()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
                Ok(Value::Number(v.to_string()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
                Ok(Value::Number(v.to_string()))
            }
            fn visit_str<E>(self, v: &str) -> Result<Value, E> {
                Ok(Value::Text(v.into()))
            }
            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_none<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
                Value::deserialize(d)
            }
            fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
                Value::deserialize(d)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
                let mut v = vec![];
                while let Some(x) = a.next_element()? {
                    v.push(x);
                }
                Ok(Value::List(v))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
                let mut v = vec![];
                while let Some((k, x)) = a.next_entry::<Value, Value>()? {
                    v.push((k.scalar(), x));
                }
                Ok(Value::Map(v))
            }
        }
        d.deserialize_any(V)
    }
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Value::Text(s)) if !s.is_empty() => Some(s),
            _ => None,
        }
    }
    fn is(&self, key: &str) -> bool {
        self.get(key) == Some(&Value::Bool(true))
    }
    fn map(&self, key: &str) -> &[(String, Value)] {
        match self.get(key) {
            Some(Value::Map(m)) => m,
            _ => &[],
        }
    }
    fn list(&self, key: &str) -> &[Value] {
        match self.get(key) {
            Some(Value::List(l)) => l,
            _ => &[],
        }
    }
    fn scalar(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) | Value::Text(n) => n.clone(),
            Value::List(_) | Value::Map(_) => self.json(0),
        }
    }
    /// As JSON, two spaces a level.
    fn json(&self, level: usize) -> String {
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let pad = "  ".repeat(level + 1);
        let end = "  ".repeat(level);
        match self {
            Value::Text(s) => quote(s),
            Value::List(v) if v.is_empty() => "[]".into(),
            Value::Map(v) if v.is_empty() => "{}".into(),
            Value::List(v) => format!("[\n{}\n{end}]", v.iter().map(|x| format!("{pad}{}", x.json(level + 1))).collect::<Vec<_>>().join(",\n")),
            Value::Map(v) => format!("{{\n{}\n{end}}}", v.iter().map(|(k, x)| format!("{pad}{}: {}", quote(k), x.json(level + 1))).collect::<Vec<_>>().join(",\n")),
            _ => self.scalar(),
        }
    }
}

fn parse(text: &str) -> Result<Value, String> {
    if text.trim_start().starts_with(['{', '[']) {
        if let Ok(v) = serde_json::from_str(text) {
            return Ok(v);
        }
    }
    let first = serde_yaml_ng::Deserializer::from_str(text).next().ok_or("The document is empty.")?;
    Value::deserialize(first).map_err(|e| e.to_string())
}

fn problem(text: &str, message: String) -> Vec<Block> {
    vec![Block::new(Kind::Problem(message)), Block::new(Kind::Code { language: "yaml".into(), text: text.into() })]
}
fn para(r: Rich) -> Block {
    Block::new(Kind::Paragraph(r, Align::Start))
}
fn group(blocks: Vec<Block>, gap: f32, indent: f32) -> Block {
    Block::new(Kind::Group { blocks, gap, indent, frame: None })
}

// ---- YAML ----

pub fn yaml(text: &str) -> Vec<Block> {
    let v = match parse(text) {
        Ok(v) => v,
        Err(e) => return problem(text, e),
    };
    let mut nodes = 0;
    let mut out = vec![];
    match &v {
        // One block for each key at the top, so that a long file is laid out a part at a time.
        Value::Map(m) => out.extend(m.iter().map(|(k, x)| group(vec![node(Some(k), x, false, &step("$", k, false), 1, &mut nodes)], 2.0, 0.0))),
        Value::List(l) => out.extend(l.iter().enumerate().map(|(i, x)| (i.to_string(), x)).map(|(i, x)| group(vec![node(Some(&i), x, true, &step("$", &i, true), 1, &mut nodes)], 2.0, 0.0))),
        _ => out.push(node(None, &v, false, "$", 0, &mut nodes)),
    }
    if nodes > MAX_NODES {
        out.push(Block::new(Kind::Problem("The tree stops here: the document has more than 20,000 values.".into())));
    }
    out
}

fn key(r: &mut Rich, k: Option<&str>, index: bool) {
    if let Some(k) = k {
        r.push(&if index { format!("[{k}]") } else { k.to_owned() }, &[Mark::Mono, if index { Mark::Muted } else { Mark::Bold }]);
        r.push(": ", &[Mark::Mono]);
    }
}

/// The JSONPath of a value in the one at `path`.
fn step(path: &str, key: &str, index: bool) -> String {
    let mut c = key.chars();
    let word = c.next().is_some_and(|c| c.is_ascii_alphabetic() || "_$".contains(c)) && c.all(|c| c.is_ascii_alphanumeric() || "_$".contains(c));
    match index {
        true => format!("{path}[{key}]"),
        false if word => format!("{path}.{key}"),
        false => format!("{path}[{}]", serde_json::to_string(key).unwrap_or_default()),
    }
}
/// The value at a path that the tree gave, as text: a word as it is, the rest as JSON.
pub fn value_at(text: &str, path: &str) -> Option<String> {
    fn walk(v: &Value, at: &str, path: &str) -> Option<String> {
        if at == path {
            return Some(match v {
                Value::Text(s) => s.clone(),
                v => v.json(0),
            });
        }
        let inside = |p: String, v: &Value| path.starts_with(&p).then(|| walk(v, &p, path)).flatten();
        match v {
            Value::Map(m) => m.iter().find_map(|(k, v)| inside(step(at, k, false), v)),
            Value::List(l) => l.iter().enumerate().find_map(|(i, v)| inside(step(at, &i.to_string(), true), v)),
            _ => None,
        }
    }
    walk(&parse(text).ok()?, "$", path)
}

fn node(k: Option<&str>, v: &Value, index: bool, path: &str, depth: usize, nodes: &mut usize) -> Block {
    *nodes += 1;
    let mut r = Rich::default();
    if *nodes > MAX_NODES || depth > MAX_DEPTH {
        r.push("…", &[Mark::Muted]);
        return para(r);
    }
    key(&mut r, k, index);
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let (open, close, badge, children): (_, _, _, Vec<(String, &Value)>) = match v {
        Value::Map(m) if !m.is_empty() => ("{", "}", count(m.len(), "prop"), m.iter().map(|(k, v)| (k.clone(), v)).collect()),
        Value::List(l) if !l.is_empty() => ("[", "]", count(l.len(), "item"), l.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect()),
        _ => {
            match v {
                Value::Text(s) => r.push(&format!("\"{s}\""), &[Mark::Mono, Mark::Color(STRING)]),
                Value::Number(s) => r.push(s, &[Mark::Mono, Mark::Color(NUMBER)]),
                v => r.push(&v.json(0), &[Mark::Mono, Mark::Color(WORD)]),
            }
            // Under the text of a summary, past the triangle.
            return Block { id: path.to_owned(), ..group(vec![para(r)], 0.0, 16.0) };
        }
    };
    let list = matches!(v, Value::List(_));
    r.push(&format!("{open}{close} "), &[Mark::Mono]);
    r.push(&badge, &[Mark::Muted, Mark::Small]);
    if !list {
        let mut names: Vec<&str> = children.iter().take(4).map(|c| c.0.as_str()).collect();
        if children.len() > 4 {
            names.push("…");
        }
        r.push(&format!("  {}", names.join(", ")), &[Mark::Muted, Mark::Small]);
    }
    let mut inside = vec![];
    for (k, v) in children {
        inside.push(node(Some(&k), v, list, &step(path, &k, list), depth + 1, nodes));
        if *nodes > MAX_NODES {
            break;
        }
    }
    Block { id: path.to_owned(), ..Block::new(Kind::Details { open: depth < 2, summary: r, blocks: vec![group(inside, 2.0, 16.0)] }) }
}

const STRING: Color = Color { r: 0x4C, g: 0x8C, b: 0x4A, a: 255 };
const NUMBER: Color = Color { r: 0x3A, g: 0x7C, b: 0xC8, a: 255 };
const WORD: Color = Color { r: 0xA8, g: 0x5C, b: 0xB8, a: 255 };

// ---- CSV and TSV ----

pub fn table(text: &str, separator: u8) -> Vec<Block> {
    let mut reader = csv::ReaderBuilder::new().delimiter(separator).has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut rows: Vec<Vec<Cell>> = vec![];
    let (mut more, mut wide, mut columns) = (false, false, 0);
    for r in reader.records() {
        let r = match r {
            Ok(r) => r,
            Err(e) => return vec![Block::new(Kind::Problem(e.to_string()))],
        };
        if rows.len() > MAX_ROWS {
            more = true;
            break;
        }
        wide |= r.len() > MAX_COLUMNS;
        columns = columns.max(r.len().min(MAX_COLUMNS));
        let head = rows.is_empty();
        rows.push(r.iter().take(MAX_COLUMNS).map(|c| Cell { rich: Rich::plain(c), head, columns: 1, rows: 1, ..Default::default() }).collect());
    }
    if rows.is_empty() {
        return vec![Block::new(Kind::Problem("The table is empty.".into()))];
    }
    for r in &mut rows {
        while r.len() < columns {
            r.push(Cell { columns: 1, rows: 1, head: false, ..Default::default() });
        }
    }
    let mut about = Rich::default();
    about.push(&format!("{} rows, {columns} columns", rows.len() - 1), &[Mark::Muted]);
    let mut out = vec![para(about)];
    if more || wide {
        out.push(Block::new(Kind::Problem("Only the first 10,000 rows and 100 columns are shown.".into())));
    }
    // A long table in parts, each with the heading; one part is laid out at a time.
    let head = rows.remove(0);
    if rows.is_empty() {
        out.push(Block::new(Kind::Table(vec![head.clone()])));
    }
    for part in rows.chunks(500) {
        out.push(Block::new(Kind::Table(std::iter::once(head.clone()).chain(part.iter().cloned()).collect())));
    }
    out
}

// ---- OpenAPI ----

const METHODS: [(&str, Color); 8] = [
    ("get", Color { r: 0x2F, g: 0x7F, b: 0xD6, a: 255 }),
    ("put", Color { r: 0xC0, g: 0x76, b: 0x10, a: 255 }),
    ("post", Color { r: 0x2C, g: 0x94, b: 0x5E, a: 255 }),
    ("delete", Color { r: 0xD0, g: 0x3A, b: 0x3A, a: 255 }),
    ("patch", Color { r: 0x22, g: 0x94, b: 0x86, a: 255 }),
    ("head", Color { r: 0x8A, g: 0x3F, b: 0xD0, a: 255 }),
    ("options", Color { r: 0x2A, g: 0x68, b: 0xA8, a: 255 }),
    ("trace", Color { r: 0x70, g: 0x70, b: 0x70, a: 255 }),
];

/// The documentation of an API. Nothing is requested, and references outside the document are refused.
pub fn openapi(text: &str) -> Vec<Block> {
    let doc = match parse(text) {
        Ok(v) => v,
        Err(e) => return problem(text, e),
    };
    if let Some(r) = outside(&doc, "$") {
        return problem(text, format!("OpenAPI references are not allowed: {r}: only references within the document are."));
    }
    let empty = Value::Map(vec![]);
    let info = doc.get("info").unwrap_or(&empty);
    let mut out = vec![];
    let mut title = Rich::plain(info.text("title").unwrap_or("API documentation"));
    if let Some(v) = info.get("version") {
        title.push(&format!("  {}", v.scalar()), &[Mark::Muted, Mark::Scale(0.6)]);
    }
    let kind = doc.get("openapi").map(|v| format!("  OAS {}", v.scalar())).unwrap_or("  Swagger 2.0".into());
    title.push(&kind, &[Mark::Muted, Mark::Scale(0.5)]);
    out.push(Block { id: "api".into(), ..Block::new(Kind::Heading(1, title, Align::Start)) });
    if let Some(d) = info.text("description") {
        out.extend(crate::markdown::parse(d).into_iter().map(unlined));
    }
    let mut about = vec![];
    for (name, v) in [("Contact", info.get("contact")), ("Licence", info.get("license"))] {
        if let Some(v) = v {
            let what: Vec<&str> = ["name", "email", "url"].iter().filter_map(|k| v.text(k)).collect();
            about.push(fact(name, &what.join(", ")));
        }
    }
    for s in doc.list("servers") {
        about.push(fact("Server", &[s.text("url"), s.text("description")].into_iter().flatten().collect::<Vec<_>>().join(", ")));
    }
    if let Some(h) = doc.text("host") {
        about.push(fact("Server", &format!("{h}{}", doc.text("basePath").unwrap_or_default())));
    }
    if !about.is_empty() {
        out.push(group(about, 4.0, 0.0));
    }

    // Operations stand under their first tag, the tags in the document's order.
    let mut tags: Vec<(String, Option<String>, Vec<Block>)> =
        doc.list("tags").iter().filter_map(|t| Some((t.text("name")?.to_owned(), t.text("description").map(str::to_owned), vec![]))).collect();
    for (path, item) in doc.map("paths") {
        let Value::Map(ops) = item else { continue };
        for (m, op) in ops {
            let Some((_, color)) = METHODS.iter().find(|(n, _)| m.eq_ignore_ascii_case(n)) else { continue };
            let tag = match op.list("tags").first() {
                Some(Value::Text(t)) => t.as_str(),
                _ => "default",
            };
            let at = tags.iter().position(|t| t.0 == tag).unwrap_or_else(|| {
                tags.push((tag.to_owned(), None, vec![]));
                tags.len() - 1
            });
            tags[at].2.push(operation(&doc, path, m, op, item, *color));
        }
    }
    for (name, about, ops) in tags {
        if ops.is_empty() {
            continue;
        }
        out.push(Block::new(Kind::Heading(2, Rich::plain(&name), Align::Start)));
        if let Some(a) = about {
            out.extend(crate::markdown::parse(&a).into_iter().map(unlined));
        }
        out.extend(ops);
    }
    let schemas = if doc.get("definitions").is_some() { doc.map("definitions") } else { doc.get("components").map_or(&[][..], |c| c.map("schemas")) };
    if !schemas.is_empty() {
        out.push(Block::new(Kind::Heading(2, Rich::plain("Schemas"), Align::Start)));
        for (name, s) in schemas {
            let mut r = Rich::default();
            r.push(name, &[Mark::Bold, Mark::Mono]);
            r.push(&format!("  {}", type_name(s)), &[Mark::Muted, Mark::Small]);
            let mut inside = vec![];
            if let Some(d) = s.text("description") {
                inside.extend(crate::markdown::parse(d).into_iter().map(unlined));
            }
            inside.extend(schema(&doc, s, 0));
            let d = Block::new(Kind::Details { open: false, summary: r, blocks: inside });
            out.push(Block { id: format!("schema-{name}"), ..Block::new(Kind::Group { blocks: vec![d], gap: 4.0, indent: 0.0, frame: Some(Color { r: 0x88, g: 0x90, b: 0x9C, a: 255 }) }) });
        }
    }
    out
}

/// Lines inside a description are not lines of the document.
fn unlined(mut b: Block) -> Block {
    fn strip(b: &mut Block) {
        b.line = None;
        match &mut b.kind {
            Kind::Quote(v, _) | Kind::Definition(_, v) | Kind::Details { blocks: v, .. } | Kind::Group { blocks: v, .. } => v.iter_mut().for_each(strip),
            Kind::List { items, .. } => items.iter_mut().flat_map(|i| &mut i.blocks).for_each(strip),
            _ => {}
        }
    }
    strip(&mut b);
    b
}

fn fact(name: &str, value: &str) -> Block {
    let mut r = Rich::default();
    r.push(name, &[Mark::Bold]);
    r.push(&format!("  {value}"), &[]);
    para(r)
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

/// What a reference points to; the value itself when it is none.
fn resolve<'a>(doc: &'a Value, mut v: &'a Value) -> &'a Value {
    for _ in 0..16 {
        let Some(r) = v.text("$ref").and_then(|r| r.strip_prefix("#/")) else { break };
        let mut at = doc;
        for part in r.split('/') {
            let part = part.replace("~1", "/").replace("~0", "~");
            match at.get(&part) {
                Some(x) => at = x,
                None => return v,
            }
        }
        v = at;
    }
    v
}

fn type_name(s: &Value) -> String {
    if let Some(r) = s.text("$ref") {
        return r.rsplit('/').next().unwrap_or(r).to_owned();
    }
    for (k, word) in [("oneOf", " or "), ("anyOf", " or "), ("allOf", " and ")] {
        let l = s.list(k);
        if !l.is_empty() {
            return l.iter().map(type_name).collect::<Vec<_>>().join(word);
        }
    }
    let t = match s.get("type") {
        Some(Value::Text(t)) => t.clone(),
        Some(Value::List(l)) => l.iter().map(Value::scalar).collect::<Vec<_>>().join(" or "),
        _ if s.get("properties").is_some() => "object".into(),
        _ => "any".into(),
    };
    match (t.as_str(), s.get("items"), s.text("format")) {
        ("array", Some(i), _) => format!("array of {}", type_name(i)),
        (_, _, Some(f)) => format!("{t} ({f})"),
        _ => t,
    }
}

/// The rules beside the type: enum, default, limits.
fn rules(s: &Value) -> String {
    let mut v = vec![];
    let e = s.list("enum");
    if !e.is_empty() {
        v.push(format!("one of {}", e.iter().map(Value::scalar).collect::<Vec<_>>().join(", ")));
    }
    for (k, name) in [("default", "default"), ("minimum", "min"), ("maximum", "max"), ("minLength", "min length"), ("maxLength", "max length"), ("minItems", "min items"), ("maxItems", "max items"), ("pattern", "pattern"), ("example", "example")] {
        if let Some(x) = s.get(k).filter(|x| !matches!(x, Value::Map(_) | Value::List(_))) {
            v.push(format!("{name} {}", x.scalar()));
        }
    }
    for (k, name) in [("nullable", "can be null"), ("readOnly", "read only"), ("writeOnly", "write only"), ("deprecated", "deprecated")] {
        if s.is(k) {
            v.push(name.into());
        }
    }
    v.join(" · ")
}

fn cell(r: Rich, head: bool) -> Cell {
    Cell { rich: r, head, columns: 1, rows: 1, ..Default::default() }
}
fn heads(names: &[&str]) -> Vec<Cell> {
    names.iter().map(|n| cell(Rich::plain(n), true)).collect()
}

fn name_cell(name: &str, required: bool, under: &str) -> Cell {
    let mut r = Rich::default();
    r.push(name, &[Mark::Mono, Mark::Bold]);
    if required {
        r.push(" *", &[Mark::Color(METHODS[3].1), Mark::Bold]);
    }
    if !under.is_empty() {
        r.push(&format!("\n{under}"), &[Mark::Muted, Mark::Small]);
    }
    cell(r, false)
}
fn about_cell(doc: &Value, v: &Value, s: &Value) -> Cell {
    let mut r = Rich::plain(v.text("description").or(s.text("description")).or(resolve(doc, s).text("description")).unwrap_or_default().trim());
    let l = rules(resolve(doc, s));
    if !l.is_empty() {
        let gap = if r.text.is_empty() { "" } else { "\n" };
        r.push(&format!("{gap}{l}"), &[Mark::Muted, Mark::Small]);
    }
    cell(r, false)
}

/// The members of a schema as a table; those of the objects inside follow, two levels deep.
fn schema(doc: &Value, s: &Value, depth: usize) -> Vec<Block> {
    let mut props: Vec<(&str, &Value, bool)> = vec![];
    fn collect<'a>(doc: &'a Value, s: &'a Value, depth: usize, out: &mut Vec<(&'a str, &'a Value, bool)>) {
        let s = resolve(doc, s);
        if depth > 8 {
            return;
        }
        for part in s.list("allOf") {
            collect(doc, part, depth + 1, out);
        }
        let required = s.list("required");
        for (k, v) in s.map("properties") {
            if !out.iter().any(|p| p.0 == k) {
                out.push((k, v, required.iter().any(|r| matches!(r, Value::Text(t) if t == k))));
            }
        }
    }
    collect(doc, s, 0, &mut props);
    let mut out = vec![];
    if props.is_empty() {
        let l = rules(resolve(doc, s));
        if !l.is_empty() {
            let mut r = Rich::default();
            r.push(&l, &[Mark::Muted]);
            out.push(para(r));
        }
        let inner = resolve(doc, s);
        if let Some(i) = inner.get("items").filter(|_| depth < 3) {
            out.extend(schema(doc, i, depth + 1));
        }
        return out;
    }
    let mut rows = vec![heads(&["Name", "Type", "Description"])];
    let mut inside = vec![];
    for (name, v, required) in props {
        rows.push(vec![name_cell(name, required, ""), cell(Rich::plain(&type_name(v)), false), about_cell(doc, v, v)]);
        let target = resolve(doc, v);
        let target = target.get("items").map_or(target, |i| resolve(doc, i));
        if depth < 2 && (target.get("properties").is_some() || target.get("allOf").is_some()) {
            let mut r = Rich::default();
            r.push(name, &[Mark::Mono]);
            r.push(&format!("  {}", type_name(v)), &[Mark::Muted, Mark::Small]);
            inside.push(Block::new(Kind::Details { open: false, summary: r, blocks: schema(doc, target, depth + 1) }));
        }
    }
    out.push(Block::new(Kind::Table(rows)));
    out.extend(inside);
    out
}

/// A value that fits a schema, as an example.
fn example(doc: &Value, s: &Value, depth: usize) -> Value {
    let s = resolve(doc, s);
    if let Some(e) = s.get("example").or(s.get("default")).or(s.list("examples").first()).or(s.list("enum").first()) {
        return e.clone();
    }
    if depth > 6 {
        return Value::Map(vec![]);
    }
    for k in ["oneOf", "anyOf"] {
        if let Some(x) = s.list(k).first() {
            return example(doc, x, depth + 1);
        }
    }
    let mut members = vec![];
    for part in s.list("allOf") {
        if let Value::Map(m) = example(doc, part, depth + 1) {
            members.extend(m);
        }
    }
    members.extend(s.map("properties").iter().map(|(k, v)| (k.clone(), example(doc, v, depth + 1))));
    if !members.is_empty() {
        return Value::Map(members);
    }
    let kind = match s.get("type") {
        Some(Value::List(l)) => l.first().map(Value::scalar).unwrap_or_default(),
        Some(t) => t.scalar(),
        None => String::new(),
    };
    match kind.as_str() {
        "array" => Value::List(s.get("items").map(|i| example(doc, i, depth + 1)).into_iter().collect()),
        "integer" | "number" => Value::Number("0".into()),
        "boolean" => Value::Bool(true),
        "string" => Value::Text(
            match s.text("format") {
                Some("date") => "2026-01-31",
                Some("date-time") => "2026-01-31T09:30:00Z",
                Some("uuid") => "3fa85f64-5717-4562-b3fc-2c963f66afa6",
                Some("email") => "user@example.com",
                Some("uri") => "https://example.com",
                _ => "string",
            }
            .into(),
        ),
        _ => Value::Map(vec![]),
    }
}

fn label(t: &str) -> Block {
    let mut r = Rich::default();
    r.push(t, &[Mark::Bold]);
    para(r)
}

/// The media types of a body or an answer, each with an example.
fn content(doc: &Value, v: &Value, out: &mut Vec<Block>) {
    for (media, m) in v.map("content") {
        let mut r = Rich::default();
        r.push(media, &[Mark::Mono]);
        if let Some(s) = m.get("schema") {
            r.push(&format!("  {}", type_name(s)), &[Mark::Muted]);
        }
        out.push(para(r));
        let given = m.get("example").cloned().or_else(|| m.map("examples").first().and_then(|e| resolve(doc, &e.1).get("value").cloned()));
        let shown = given.or_else(|| m.get("schema").map(|s| example(doc, s, 0)));
        if let Some(e) = shown {
            out.push(Block::new(Kind::Code { language: "json".into(), text: e.json(0) }));
        }
        if let Some(s) = m.get("schema") {
            out.extend(schema(doc, s, 1));
        }
    }
}

fn operation(doc: &Value, path: &str, method: &str, op: &Value, item: &Value, color: Color) -> Block {
    let mut r = Rich::default();
    r.push(&method.to_uppercase(), &[Mark::Bold, Mark::Mono, Mark::Color(color)]);
    r.push("  ", &[]);
    let gone = op.is("deprecated");
    let mut marks = vec![Mark::Bold, Mark::Mono];
    if gone {
        marks.extend([Mark::Strike, Mark::Muted]);
    }
    r.push(path, &marks);
    if let Some(s) = op.text("summary") {
        r.push(&format!("  {s}"), &[Mark::Muted]);
    }
    let mut v = vec![];
    if gone {
        v.push(Block::new(Kind::Problem("Deprecated.".into())));
    }
    if let Some(d) = op.text("description") {
        v.extend(crate::markdown::parse(d).into_iter().map(unlined));
    }
    let mut params: Vec<&Value> = op.list("parameters").iter().map(|p| resolve(doc, p)).collect();
    for p in item.list("parameters").iter().map(|p| resolve(doc, p)) {
        if !params.iter().any(|q| q.get("name") == p.get("name") && q.get("in") == p.get("in")) {
            params.push(p);
        }
    }
    let (body, params): (Vec<&Value>, Vec<&Value>) = params.into_iter().partition(|p| p.text("in") == Some("body"));
    if !params.is_empty() {
        v.push(label("Parameters"));
        let mut rows = vec![heads(&["Name", "Type", "Description"])];
        for p in params {
            let s = p.get("schema").unwrap_or(p);
            rows.push(vec![name_cell(p.text("name").unwrap_or("?"), p.is("required"), &format!("in {}", p.text("in").unwrap_or("?"))), cell(Rich::plain(&type_name(s)), false), about_cell(doc, p, s)]);
        }
        v.push(Block::new(Kind::Table(rows)));
    }
    if let Some(b) = op.get("requestBody").map(|b| resolve(doc, b)) {
        v.push(label(if b.is("required") { "Request body, required" } else { "Request body" }));
        if let Some(d) = b.text("description") {
            v.push(para(Rich::plain(d)));
        }
        content(doc, b, &mut v);
    }
    for b in body {
        v.push(label("Request body"));
        if let Some(s) = b.get("schema") {
            v.push(Block::new(Kind::Code { language: "json".into(), text: example(doc, s, 0).json(0) }));
            v.extend(schema(doc, s, 1));
        }
    }
    let answers = op.map("responses");
    if !answers.is_empty() {
        v.push(label("Responses"));
        for (code, a) in answers {
            let a = resolve(doc, a);
            let mut r = Rich::default();
            r.push(code, &[Mark::Bold, Mark::Mono]);
            r.push(&format!("  {}", a.text("description").unwrap_or_default().trim()), &[]);
            let mut inside = vec![];
            content(doc, a, &mut inside);
            if let Some(s) = a.get("schema") {
                inside.push(Block::new(Kind::Code { language: "json".into(), text: example(doc, s, 0).json(0) }));
                inside.extend(schema(doc, s, 1));
            }
            v.push(if inside.is_empty() { group(vec![para(r)], 0.0, 16.0) } else { Block::new(Kind::Details { open: code.starts_with('2'), summary: r, blocks: inside }) });
        }
    }
    let d = Block::new(Kind::Details { open: false, summary: r, blocks: v });
    Block::new(Kind::Group { blocks: vec![d], gap: 8.0, indent: 0.0, frame: Some(color) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(v: &[Block]) -> String {
        let mut s = String::new();
        for b in v {
            match &b.kind {
                Kind::Paragraph(r, _) | Kind::Heading(_, r, _) => s.push_str(&r.text),
                Kind::Problem(t) | Kind::Code { text: t, .. } => s.push_str(t),
                Kind::Table(rows) => rows.iter().flatten().for_each(|c| {
                    s.push_str(&c.rich.text);
                    s.push('|')
                }),
                Kind::Details { summary, blocks, .. } => {
                    s.push_str(&summary.text);
                    s.push('\n');
                    s.push_str(&words(blocks));
                }
                Kind::Group { blocks, .. } => s.push_str(&words(blocks)),
                _ => {}
            }
            s.push('\n');
        }
        s
    }

    #[test]
    fn paths() {
        let t = "a:\n  b-c: [1, {d: x}]\nab: 2\n";
        assert_eq!(value_at(t, r#"$.a["b-c"][1].d"#).as_deref(), Some("x"));
        assert_eq!(value_at(t, r#"$.a["b-c"][1]"#).as_deref(), Some("{\n  \"d\": \"x\"\n}"));
        assert_eq!(value_at(t, "$.ab").as_deref(), Some("2"));
        assert_eq!(value_at(t, "$.b"), None);
    }
    #[test]
    fn yaml_tree() {
        let v = yaml("name: Euklid\nport: 8080\nitems:\n  - a\n  - on: yes\nempty: {}\n");
        assert_eq!(v.len(), 4);
        let w = words(&v);
        assert!(w.contains("name: \"Euklid\"") && w.contains("port: 8080") && w.contains("items: [] 2 items") && w.contains("[0]: \"a\"") && w.contains("empty: {}"), "{w}");
        assert!(matches!(yaml("a: [1")[0].kind, Kind::Problem(_)));
    }

    #[test]
    fn csv_table() {
        let v = table("a,b\n1,\"x, y\"\n2\n", b',');
        let w = words(&v);
        assert!(w.contains("2 rows, 2 columns") && w.contains("a|b|1|x, y|2||"), "{w}");
    }

    #[test]
    fn api() {
        let t = "openapi: 3.0.3\ninfo: {title: Shop, version: 1.2.0}\ntags: [{name: pets}]\npaths:\n  /pets/{id}:\n    get:\n      tags: [pets]\n      summary: One pet\n      parameters: [{name: id, in: path, required: true, schema: {type: integer, format: int64}}]\n      responses:\n        '200':\n          description: Found\n          content: {application/json: {schema: {$ref: '#/components/schemas/Pet'}}}\ncomponents:\n  schemas:\n    Pet:\n      type: object\n      required: [name]\n      properties:\n        name: {type: string, example: Rex}\n        parent: {$ref: '#/components/schemas/Pet'}\n";
        let w = words(&openapi(t));
        for part in ["Shop  1.2.0", "GET  /pets/{id}  One pet", "id *\nin path|integer (int64)|", "200  Found", "\"name\": \"Rex\"", "Schemas", "parent|Pet|"] {
            assert!(w.contains(part), "{part} is missing in\n{w}");
        }
        let w = words(&openapi("openapi: 3.0.0\npaths: {a: {$ref: 'http://x/y'}}"));
        assert!(w.contains("not allowed"));
    }
}
