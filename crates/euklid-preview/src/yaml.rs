//! YAML 1.2 into values, by its core schema (`yes` is a word, `012` a number), as the original read it.
use crate::structured::Value;
use saphyr_parser::{Event, Marker, Parser, ScalarStyle, Tag};
use std::collections::HashMap;

/// Values within values; more is a mistake or an attack.
const MAX_DEPTH: usize = 128;
/// An alias repeats what it stands for: nine lines can ask for thousands of millions of values.
const MAX_REPEATED: usize = 200_000;

/// How plain words are read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Schema {
    Core,
    /// Every word stays as it is written.
    Words,
}

/// Something that is still open, and the size of what it holds.
struct Open {
    value: Value,
    /// The key that waits for its value.
    key: Option<String>,
    /// Where each key stands: the last one of a name counts.
    places: HashMap<String, usize>,
    anchor: usize,
    tag: Option<String>,
    size: usize,
}

/// Every document in a text.
pub fn load(text: &str, schema: Schema) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    let mut open: Vec<Open> = vec![];
    let mut anchors: HashMap<usize, (Value, usize)> = HashMap::new();
    let mut repeated = 0;
    for e in Parser::new_from_str(text.strip_prefix('\u{feff}').unwrap_or(text)) {
        let (event, span) = e.map_err(|e| at(e.marker(), &plain(e.info())))?;
        let (value, anchor, size) = match event {
            Event::DocumentStart(_) => {
                anchors.clear();
                continue;
            }
            Event::DocumentEnd | Event::StreamStart | Event::StreamEnd | Event::Nothing => continue,
            Event::Alias(id) => {
                let (v, size) = anchors.get(&id).cloned().ok_or_else(|| at(&span.start, "this alias stands for something it is part of"))?;
                repeated += size;
                if repeated > MAX_REPEATED {
                    return Err(at(&span.start, "the aliases of this document repeat too many values"));
                }
                (v, 0, size)
            }
            Event::Scalar(s, style, anchor, tag) => (scalar(&s, style, tag.as_deref(), schema), anchor, 1),
            Event::SequenceStart(anchor, tag) | Event::MappingStart(anchor, tag) if open.len() >= MAX_DEPTH => {
                let _ = (anchor, tag);
                return Err(at(&span.start, &format!("values within values, more than {MAX_DEPTH} deep")));
            }
            Event::SequenceStart(anchor, tag) => {
                open.push(Open { value: Value::List(vec![]), key: None, places: HashMap::new(), anchor, tag: own_tag(tag.as_deref()), size: 1 });
                continue;
            }
            Event::MappingStart(anchor, tag) => {
                open.push(Open { value: Value::Map(vec![]), key: None, places: HashMap::new(), anchor, tag: own_tag(tag.as_deref()), size: 1 });
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(o) = open.pop() else { continue };
                // A tag of a program's own, such as `!Sub` of CloudFormation, is part of what the text says.
                (match o.tag {
                    Some(t) => Value::Map(vec![(t, o.value)]),
                    None => o.value,
                }, o.anchor, o.size)
            }
        };
        if anchor > 0 {
            anchors.insert(anchor, (value.clone(), size));
        }
        let Some(o) = open.last_mut() else {
            out.push(value);
            continue;
        };
        o.size += size;
        match (&mut o.value, o.key.take()) {
            (Value::List(l), _) => l.push(value),
            (Value::Map(m), Some(k)) => match o.places.get(&k) {
                Some(&i) => m[i].1 = value,
                None => {
                    o.places.insert(k.clone(), m.len());
                    m.push((k, value));
                }
            },
            (_, _) => o.key = Some(value.scalar()),
        }
    }
    Ok(out)
}

fn at(m: &Marker, what: &str) -> String {
    format!("Line {}, column {}: {what}", m.line(), m.col() + 1)
}
fn plain(info: &str) -> String {
    info.trim().to_owned()
}

/// A tag that is not one of YAML's own, as the text writes it.
fn own_tag(t: Option<&Tag>) -> Option<String> {
    let whole = t.map(|t| format!("{}{}", t.handle, t.suffix))?;
    (whole != "!" && !whole.starts_with(YAML)).then(|| if whole.starts_with('!') { whole } else { format!("!<{whole}>") })
}
const YAML: &str = "tag:yaml.org,2002:";

fn scalar(s: &str, style: ScalarStyle, tag: Option<&Tag>, schema: Schema) -> Value {
    let text = |s: &str| Value::Text(s.to_owned());
    if let Some(own) = own_tag(tag) {
        return Value::Text(if s.is_empty() { own } else { format!("{own} {s}") });
    }
    match tag.map(|t| format!("{}{}", t.handle, t.suffix)) {
        Some(t) if t.strip_prefix(YAML).is_some_and(|t| matches!(t, "null" | "bool" | "int" | "float")) => word(s),
        Some(_) => text(s),
        None if style == ScalarStyle::Plain && schema == Schema::Core => word(s),
        None => text(s),
    }
}

/// A plain word by the core schema. Numbers stay as they are written.
fn word(s: &str) -> Value {
    match s {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    // More than any number can be is a word there: a colour like 95e666.
    let endless = || s.contains(['e', 'E']) && s.parse::<f64>().is_ok_and(f64::is_infinite);
    if is_number(s) && !endless() { Value::Number(s.to_owned()) } else { Value::Text(s.to_owned()) }
}
fn is_number(s: &str) -> bool {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let all = |s: &str, is: fn(char) -> bool| !s.is_empty() && s.chars().all(is);
    if let Some(v) = s.strip_prefix("0o") {
        return all(v, |c| matches!(c, '0'..='7'));
    }
    if let Some(v) = s.strip_prefix("0x") {
        return all(v, |c| c.is_ascii_hexdigit());
    }
    let v = s.strip_prefix(['-', '+']).unwrap_or(s);
    if matches!(v, ".inf" | ".Inf" | ".INF") || matches!(s, ".nan" | ".NaN" | ".NAN") {
        return true;
    }
    let whole = digits(v);
    let v = &v[whole..];
    let (part, v) = match v.strip_prefix('.') {
        Some(r) => (digits(r), &r[digits(r)..]),
        None => (0, v),
    };
    if whole + part == 0 {
        return false;
    }
    match v.strip_prefix(['e', 'E']) {
        Some(r) => all(r.strip_prefix(['-', '+']).unwrap_or(r), |c| c.is_ascii_digit()),
        None => v.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(s: &str) -> Value {
        load(s, Schema::Core).unwrap().remove(0)
    }
    fn get(s: &str, k: &str) -> Value {
        one(s).get(k).unwrap().clone()
    }

    #[test]
    fn words_and_numbers() {
        for n in ["1", "-1", "+12", "012", "0o14", "0xFf", "1.10", "1.", ".5", "-1e3", "6.02E+23", ".inf", "-.INF", ".nan", "12345678901234567890"] {
            assert_eq!(get(&format!("a: {n}"), "a"), Value::Number(n.into()), "{n}");
        }
        for n in ["95e666", "-1E999"] {
            assert_eq!(get(&format!("a: {n}"), "a"), Value::Text(n.into()), "{n}");
        }
        for w in ["yes", "No", "on", "1_000", "1:30", "2026-12-30", "0b11", "e3", ".", "-", "1.2.3", "+.nan", "Tiếng Việt", "1e", "0x"] {
            let text = if w == "-" { "'-'" } else { w };
            assert_eq!(get(&format!("a: {text}"), "a"), Value::Text(w.into()), "{w}");
        }
        assert_eq!(get("a:", "a"), Value::Null);
        assert_eq!(get("a: '1'", "a"), Value::Text("1".into()));
        assert_eq!(get("a: !!str 1", "a"), Value::Text("1".into()));
        assert_eq!(get("a: True", "a"), Value::Bool(true));
        let words = load("a: 1.10\nb: true\nc: ~\n", Schema::Words).unwrap().remove(0);
        assert_eq!(words, Value::Map(vec![("a".into(), Value::Text("1.10".into())), ("b".into(), Value::Text("true".into())), ("c".into(), Value::Text("~".into()))]));
    }

    #[test]
    fn documents_anchors_and_tags() {
        assert_eq!(load("a: 1\n---\nb: 2\n", Schema::Core).unwrap().len(), 2);
        assert!(load("# only a comment\n", Schema::Core).unwrap().is_empty());
        assert!(load("", Schema::Core).unwrap().is_empty());
        assert_eq!(one("x: &a {b: 1}\ny: *a\n").get("y").unwrap().get("b"), Some(&Value::Number("1".into())));
        assert_eq!(get("a: 1\na: 2\n", "a"), Value::Number("2".into()));
        assert_eq!(get("a: !Ref Bucket", "a"), Value::Text("!Ref Bucket".into()));
        assert_eq!(one("a: !Sub [x]").get("a").unwrap().get("!Sub"), Some(&Value::List(vec![Value::Text("x".into())])));
    }

    #[test]
    fn mistakes_have_a_place() {
        let e = load("a: 1\nb: [1, 2\nc: 3\n", Schema::Core).unwrap_err();
        assert!(e.starts_with("Line "), "{e}");
        for bad in ["a: *nothing\n", "a: &x [*x]\n", "a: b: c\n", "- a\nb: 1\n"] {
            assert!(load(bad, Schema::Core).is_err(), "{bad:?}");
        }
        // The laughs: ten lists of ten aliases of the list before.
        let mut s = String::from("a0: &a0 [x]\n");
        for i in 1..12 {
            s += &format!("a{i}: &a{i} [{}]\n", vec![format!("*a{}", i - 1); 10].join(", "));
        }
        assert!(load(&s, Schema::Core).unwrap_err().contains("repeat"));
        assert!(load(&"[".repeat(100_000), Schema::Core).is_err());
        assert!(load(&"- ".repeat(100_000), Schema::Core).is_err());
    }
}
