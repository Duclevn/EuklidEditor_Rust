//! Values, from JSON or YAML, and the documentation of an API that they hold.
use crate::flow::{Block, Kind, Answer, Api, ApiPart, Model, Param, Sample};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::collections::HashMap;
use std::fmt;

/// The original's limits.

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
                let mut v: Vec<(String, Value)> = vec![];
                let mut places: HashMap<String, usize> = HashMap::new();
                while let Some((k, x)) = a.next_entry::<Value, Value>()? {
                    let k = k.scalar();
                    // Of two with the same name the last one counts.
                    match places.get(&k) {
                        Some(&i) => v[i].1 = x,
                        None => {
                            places.insert(k.clone(), v.len());
                            v.push((k, x));
                        }
                    }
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
    /// Objects in the order that JavaScript goes through them: names that are numbers first, the smallest before.
    fn ordered(self) -> Value {
        let number = |k: &str| k.parse::<u32>().ok().filter(|n| *n < u32::MAX && n.to_string() == k);
        match self {
            Value::Map(m) => {
                let mut v: Vec<_> = m.into_iter().map(|(k, x)| (k, x.ordered())).collect();
                if v.iter().any(|(k, _)| number(k).is_some()) {
                    v.sort_by_key(|(k, _)| number(k).map_or((1, 0), |n| (0, n)));
                }
                Value::Map(v)
            }
            Value::List(l) => Value::List(l.into_iter().map(Value::ordered).collect()),
            v => v,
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
    pub fn scalar(&self) -> String {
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

pub(crate) fn parse(text: &str) -> Result<Value, String> {
    if text.trim_start().starts_with(['{', '[']) {
        if let Ok(v) = serde_json::from_str(text) {
            return Ok(v);
        }
    }
    let mut all = crate::yaml::load(text, crate::yaml::Schema::Core)?;
    Ok(if all.len() > 1 { Value::List(all) } else { all.pop().unwrap_or(Value::Null) })
}

fn problem(text: &str, message: String) -> Vec<Block> {
    vec![Block::new(Kind::Problem(message)), Block::new(Kind::Code { language: "yaml".into(), text: text.into() })]
}

/// The JSONPath of a value in the one at `path`.
pub(crate) fn step(path: &str, key: &str, index: bool) -> String {
    let mut c = key.chars();
    let word = c.next().is_some_and(|c| c.is_ascii_alphabetic() || "_$".contains(c)) && c.all(|c| c.is_ascii_alphanumeric() || "_$".contains(c));
    match index {
        true => format!("{path}[{key}]"),
        false if word => format!("{path}.{key}"),
        false => format!("{path}[{}]", serde_json::to_string(key).unwrap_or_default()),
    }
}
// ---- OpenAPI ----

const METHODS: [&str; 8] = ["get", "put", "post", "delete", "options", "head", "patch", "trace"];

/// The documentation of an API. Nothing is requested, and references outside the document are refused.
pub fn openapi(text: &str) -> Vec<Block> {
    let doc = match parse(text) {
        Ok(v) => v.ordered(),
        Err(e) => return problem(text, e),
    };
    if let Some(r) = outside(&doc, "$") {
        return problem(text, format!("OpenAPI references are not allowed: {r}: only references within the document are."));
    }
    let empty = Value::Map(vec![]);
    let info = doc.get("info").unwrap_or(&empty);
    let api = |a| Block::new(Kind::Api(a));
    let mut facts = vec![];
    if let Some(u) = info.text("termsOfService") {
        facts.push(format!("Terms of service: {u}"));
    }
    if let Some(c) = info.get("contact") {
        let what: Vec<&str> = ["name", "url", "email"].iter().filter_map(|k| c.text(k)).collect();
        facts.push(format!("Contact {}", what.join(", ")));
    }
    if let Some(l) = info.get("license") {
        facts.push(["name", "url"].iter().filter_map(|k| l.text(k)).collect::<Vec<_>>().join(", "));
    }
    let short = |v: String| v.splitn(3, '.').take(2).collect::<Vec<_>>().join(".");
    let mut out = vec![Block {
        id: "api".into(),
        ..api(Api::Title {
            name: info.text("title").unwrap_or("API documentation").into(),
            version: info.get("version").map(Value::scalar).unwrap_or_default(),
            kind: doc.get("openapi").map(|v| format!("OAS {}", short(v.scalar()))).unwrap_or("OAS 2.0".into()),
            about: about(info),
            facts,
        })
    }];
    let mut servers: Vec<String> = doc.list("servers").iter().map(|s| [s.text("url"), s.text("description")].into_iter().flatten().collect::<Vec<_>>().join(" - ")).collect();
    if let Some(h) = doc.text("host") {
        servers.push(format!("{h}{}", doc.text("basePath").unwrap_or_default()));
    }
    if !servers.is_empty() {
        out.push(api(Api::Servers(servers)));
    }

    // Operations stand under their first tag, the tags in the document's order.
    let mut tags: Vec<(String, Option<String>, Vec<Block>)> =
        doc.list("tags").iter().filter_map(|t| Some((t.text("name")?.to_owned(), t.text("description").map(str::to_owned), vec![]))).collect();
    for (path, item) in doc.map("paths") {
        let item = resolve(&doc, item);
        let Value::Map(ops) = item else { continue };
        for (m, op) in ops {
            if !METHODS.iter().any(|n| m.eq_ignore_ascii_case(n)) {
                continue;
            }
            let tag = match op.list("tags").first() {
                Some(Value::Text(t)) => t.as_str(),
                _ => "default",
            };
            let at = tags.iter().position(|t| t.0 == tag).unwrap_or_else(|| {
                tags.push((tag.to_owned(), None, vec![]));
                tags.len() - 1
            });
            let o = operation(&doc, tag, path, &m.to_lowercase(), op, item);
            tags[at].2.push(api(o));
        }
    }
    for (name, about, ops) in tags {
        if ops.is_empty() {
            continue;
        }
        let about = about.map(|a| crate::markdown::parse(&a).iter().map(plain_text).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        out.push(Block { id: format!("tag-{name}"), ..api(Api::Tag { name, about }) });
        out.extend(ops);
    }
    if !out.iter().any(|b| matches!(b.kind, Kind::Api(Api::Operation { .. }))) {
        out.push(api(Api::Nothing));
    }
    let schemas = if doc.get("definitions").is_some() { doc.map("definitions") } else { doc.get("components").map_or(&[][..], |c| c.map("schemas")) };
    if !schemas.is_empty() {
        out.push(Block { id: "schemas".into(), ..api(Api::Models(schemas.iter().map(|(n, s)| (n.clone(), model(&doc, s, n, &mut vec![n.clone()]))).collect())) });
    }
    out
}

fn plain_text(b: &Block) -> String {
    match &b.kind {
        Kind::Paragraph(r, _) | Kind::Heading(_, r, _) => r.text.clone(),
        _ => String::new(),
    }
}
/// The description of a part, as Markdown.
fn about(v: &Value) -> Vec<Block> {
    v.text("description").map(|d| crate::markdown::parse(d).into_iter().map(unlined).collect()).unwrap_or_default()
}
fn about_text(v: &Value) -> String {
    v.text("description").unwrap_or_default().trim().into()
}

/// Lines inside a description are not lines of the document.
fn unlined(mut b: Block) -> Block {
    b.set_lines(&|_| None);
    b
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

/// The kind of a value in a few words, as beside a parameter: `integer($int64)`, `array[string]`.
fn kind_of(doc: &Value, s: &Value) -> String {
    let s = resolve(doc, s);
    let t = type_name(s);
    match (s.get("items"), s.text("format")) {
        (Some(i), _) if t.starts_with("array") => format!("array[{}]", kind_of(doc, i)),
        (_, Some(f)) if s.get("type").is_some() => format!("{}(${f})", s.get("type").map(Value::scalar).unwrap_or_default()),
        _ => t,
    }
}

/// What a schema says of its values, name by name.
fn facts(s: &Value) -> Vec<(String, String)> {
    let mut v = vec![];
    for (k, x) in match s { Value::Map(m) => &m[..], _ => &[] } {
        if matches!(k.as_str(), "type" | "format" | "description" | "properties" | "items" | "required" | "$ref" | "allOf" | "oneOf" | "anyOf" | "enum" | "xml" | "in" | "name" | "schema") {
            continue;
        }
        if !matches!(x, Value::Map(_) | Value::List(_)) {
            v.push((k.clone(), x.scalar()));
        }
    }
    let e = s.list("enum");
    if !e.is_empty() {
        v.push(("Enum".into(), format!("[ {} ]", e.iter().map(Value::scalar).collect::<Vec<_>>().join(", "))));
    }
    v
}

/// The tree of a schema. A name that is being explained already is only named.
fn model(doc: &Value, s: &Value, name: &str, within: &mut Vec<String>) -> Model {
    if let Some(r) = s.text("$ref") {
        let short = r.rsplit('/').next().unwrap_or(r).to_owned();
        if within.contains(&short) || within.len() > 8 {
            return Model::Simple { name: String::new(), about: String::new(), kind: short, format: String::new(), facts: vec![] };
        }
        within.push(short.clone());
        let m = model(doc, resolve(doc, s), &short, within);
        within.pop();
        return m;
    }
    let name = s.text("title").unwrap_or(name).to_owned();
    for (k, word) in [("oneOf", "oneOf"), ("anyOf", "anyOf")] {
        let l = s.list(k);
        if !l.is_empty() {
            return Model::Choice { name, word: word.into(), of: l.iter().map(|x| model(doc, x, "", within)).collect() };
        }
    }
    let mut members = vec![];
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
    collect(doc, s, 0, &mut members);
    let kind = type_name(s);
    if !members.is_empty() || kind == "object" {
        return Model::Object { name, about: about_text(s), members: members.into_iter().map(|(n, v, need)| (n.to_owned(), need, model(doc, v, "", within))).collect() };
    }
    if let Some(i) = s.get("items") {
        return Model::List { name, about: about_text(s), of: Box::new(model(doc, i, "", within)), facts: facts(s) };
    }
    Model::Simple { name, about: about_text(s), kind: s.get("type").map(Value::scalar).unwrap_or(kind), format: s.text("format").unwrap_or_default().into(), facts: facts(s) }
}

/// The first media type of a body or an answer, with an example and what it is made of.
fn sample(doc: &Value, v: &Value) -> (String, Sample) {
    let one = |media: &str, m: &Value| {
        let given = m.get("example").cloned().or_else(|| m.map("examples").first().and_then(|e| resolve(doc, &e.1).get("value").cloned()));
        let shown = given.or_else(|| m.get("schema").map(|s| example(doc, s, 0)));
        let text = shown.map(|e| match e {
            Value::Text(t) if !media.contains("json") => t,
            e => e.json(0),
        });
        Sample { example: text, language: if media.contains("json") || media.is_empty() { "json" } else { "" }.into(), model: m.get("schema").map(|s| model(doc, s, "", &mut vec![])) }
    };
    match v.map("content").first() {
        Some((media, m)) => (media.clone(), one(media, m)),
        // Swagger 2.0 has the schema at hand.
        None if v.get("schema").is_some() => (String::new(), one("", v)),
        None => Default::default(),
    }
}

fn operation(doc: &Value, tag: &str, path: &str, method: &str, op: &Value, item: &Value) -> Api {
    let mut parts = vec![];
    let gone = op.is("deprecated");
    if gone {
        parts.push(ApiPart::Gone);
    }
    let words = about(op);
    if !words.is_empty() {
        parts.push(ApiPart::Words(words));
    }
    let mut params: Vec<&Value> = op.list("parameters").iter().map(|p| resolve(doc, p)).collect();
    for p in item.list("parameters").iter().map(|p| resolve(doc, p)) {
        if !params.iter().any(|q| q.get("name") == p.get("name") && q.get("in") == p.get("in")) {
            params.push(p);
        }
    }
    let (body, params): (Vec<&Value>, Vec<&Value>) = params.into_iter().partition(|p| p.text("in") == Some("body"));
    parts.push(ApiPart::Head { title: "Parameters".into(), required: false, choice: String::new() });
    parts.push(ApiPart::Params(params.into_iter().map(|p| {
        let s = p.get("schema").unwrap_or(p);
        let own = resolve(doc, s);
        let mut said = vec![];
        let e = own.list("enum");
        if !e.is_empty() {
            said.push(("Available values".to_owned(), e.iter().map(Value::scalar).collect::<Vec<_>>().join(", ")));
        }
        for (k, n) in [("default", "Default value"), ("example", "Example"), ("minimum", "minimum"), ("maximum", "maximum"), ("minLength", "minLength"), ("maxLength", "maxLength"), ("pattern", "pattern")] {
            if let Some(x) = p.get(k).or(own.get(k)).filter(|x| !matches!(x, Value::Map(_) | Value::List(_))) {
                said.push((n.to_owned(), x.scalar()));
            }
        }
        Param { name: p.text("name").unwrap_or("?").into(), required: p.is("required"), gone: p.is("deprecated"), kind: kind_of(doc, s), place: p.text("in").unwrap_or("?").into(), about: about(p), facts: said }
    }).collect()));
    if let Some(b) = op.get("requestBody").map(|b| resolve(doc, b)) {
        let (media, s) = sample(doc, b);
        parts.push(ApiPart::Head { title: "Request body".into(), required: b.is("required"), choice: media });
        parts.push(ApiPart::Body(about(b), s));
    }
    for b in body {
        parts.push(ApiPart::Head { title: "Request body".into(), required: b.is("required"), choice: String::new() });
        parts.push(ApiPart::Body(about(b), sample(doc, b).1));
    }
    let answers = op.map("responses");
    if !answers.is_empty() {
        parts.push(ApiPart::Head { title: "Responses".into(), required: false, choice: String::new() });
        parts.push(ApiPart::Answers(answers.iter().map(|(code, a)| {
            let a = resolve(doc, a);
            let (media, sample) = sample(doc, a);
            Answer { code: code.clone(), about: about(a), media, sample }
        }).collect()));
    }
    Api::Operation { tag: tag.into(), method: method.into(), path: path.into(), about: op.text("summary").unwrap_or_default().into(), gone, parts }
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
    fn objects_are_as_javascript_has_them() {
        let v: Value = serde_json::from_str(r#"{"b": 1, "404": 2, "a": 3, "200": 4, "b": 5, "01": 6, "default": 7}"#).unwrap();
        let Value::Map(m) = &v else { panic!() };
        let all: Vec<_> = m.iter().map(|(k, v)| format!("{k}={}", v.scalar())).collect();
        // The last of two counts, at the place of the first.
        assert_eq!(all, ["b=5", "404=2", "a=3", "200=4", "01=6", "default=7"]);
        let Value::Map(m) = v.ordered() else { panic!() };
        assert_eq!(m.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["200", "404", "b", "a", "01", "default"]);
    }

    #[test]
    fn api() {
        let t = "openapi: 3.0.3\ninfo: {title: Shop, version: 1.2.0}\ntags: [{name: pets}]\npaths:\n  /pets/{id}:\n    get:\n      tags: [pets]\n      summary: One pet\n      parameters: [{name: id, in: path, required: true, schema: {type: integer, format: int64}}]\n      responses:\n        '200':\n          description: Found\n          content: {application/json: {schema: {$ref: '#/components/schemas/Pet'}}}\ncomponents:\n  schemas:\n    Pet:\n      type: object\n      required: [name]\n      properties:\n        name: {type: string, example: Rex}\n        parent: {$ref: '#/components/schemas/Pet'}\n";
        let v = openapi(t);
        let Kind::Api(Api::Title { name, version, kind, .. }) = &v[0].kind else { panic!() };
        assert_eq!((name.as_str(), version.as_str(), kind.as_str()), ("Shop", "1.2.0", "OAS 3.0"));
        assert!(matches!(&v[1].kind, Kind::Api(Api::Tag { name, .. }) if name == "pets"));
        let Kind::Api(Api::Operation { method, path, about, parts, .. }) = &v[2].kind else { panic!() };
        assert_eq!((method.as_str(), path.as_str(), about.as_str()), ("get", "/pets/{id}", "One pet"));
        let ApiPart::Params(p) = &parts[1] else { panic!() };
        assert_eq!((p[0].name.as_str(), p[0].required, p[0].kind.as_str(), p[0].place.as_str()), ("id", true, "integer($int64)", "path"));
        let ApiPart::Answers(a) = &parts[3] else { panic!() };
        assert_eq!((a[0].code.as_str(), a[0].media.as_str()), ("200", "application/json"));
        assert!(a[0].sample.example.as_deref().unwrap().contains("\"name\": \"Rex\""));
        let Kind::Api(Api::Models(m)) = &v[3].kind else { panic!() };
        // A pet's parent is a pet: named, and not explained again.
        let Model::Object { members, .. } = &m[0].1 else { panic!() };
        assert!(members[0].1 && matches!(&members[1].2, Model::Simple { kind, .. } if kind == "Pet"));
        let w = words(&openapi("openapi: 3.0.0\npaths: {a: {$ref: 'http://x/y'}}"));
        assert!(w.contains("not allowed"));
    }
}
