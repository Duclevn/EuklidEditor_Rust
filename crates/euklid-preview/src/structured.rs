//! Values, from JSON or YAML.
use crate::flow::{Block, Kind};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Hash)]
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
                Ok(Value::Number(decimal(v)))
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
    pub fn ordered(self) -> Value {
        match self {
            Value::Map(m) => Value::Map(m.into_iter().map(|(k, x)| (k, x.ordered())).collect()).ordered_once(),
            Value::List(l) => Value::List(l.into_iter().map(Value::ordered).collect()),
            v => v,
        }
    }
    /// The same for the names of this object alone.
    pub fn ordered_once(mut self) -> Value {
        let number = |k: &str| k.parse::<u32>().ok().filter(|n| *n < u32::MAX && n.to_string() == k);
        if let Value::Map(v) = &mut self {
            if v.iter().any(|(k, _)| number(k).is_some()) {
                v.sort_by_key(|(k, _)| number(k).map_or((1, 0), |n| (0, n)));
            }
        }
        self
    }
    pub fn is_map(&self) -> bool {
        matches!(self, Value::Map(_))
    }
    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Map(m) => m,
            _ => &[],
        }
    }
    /// Whether JavaScript takes it for true.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null | Value::Bool(false) => false,
            Value::Text(t) => !t.is_empty(),
            Value::Number(n) => n.parse::<f64>().is_ok_and(|n| n != 0.0),
            _ => true,
        }
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Value::Text(s)) if !s.is_empty() => Some(s),
            _ => None,
        }
    }
    pub fn is(&self, key: &str) -> bool {
        self.get(key) == Some(&Value::Bool(true))
    }
    pub fn map(&self, key: &str) -> &[(String, Value)] {
        match self.get(key) {
            Some(Value::Map(m)) => m,
            _ => &[],
        }
    }
    pub fn list(&self, key: &str) -> &[Value] {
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
    pub fn json(&self, level: usize) -> String {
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
    /// As JSON in one line.
    pub fn compact(&self) -> String {
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default();
        match self {
            Value::Text(s) => quote(s),
            Value::List(v) => format!("[{}]", v.iter().map(Value::compact).collect::<Vec<_>>().join(",")),
            Value::Map(v) => format!("{{{}}}", v.iter().map(|(k, x)| format!("{}:{}", quote(k), x.compact())).collect::<Vec<_>>().join(",")),
            _ => self.scalar(),
        }
    }
}

/// As JavaScript writes a number.
fn decimal(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&v.abs()) {
        return v.to_string();
    }
    let s = format!("{v:e}");
    if s.contains("e-") { s } else { s.replace('e', "e+") }
}

/// What the name of a file says it is. YAML takes most of what looks like JSON, but no other tool would.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Written {
    Json,
    Yaml,
}
impl Written {
    pub fn language(self) -> &'static str {
        match self {
            Written::Json => "json",
            Written::Yaml => "yaml",
        }
    }
}

pub fn parse(text: &str, written: Written) -> Result<Value, String> {
    if written == Written::Json || text.trim_start().starts_with(['{', '[']) {
        match serde_json::from_str(text) {
            Ok(v) => return Ok(v),
            Err(e) if written == Written::Json => return Err(format!("This is not valid JSON: {e}.")),
            Err(_) => {}
        }
    }
    let mut all = crate::yaml::load(text, crate::yaml::Schema::Core)?;
    Ok(if all.len() > 1 { Value::List(all) } else { all.pop().unwrap_or(Value::Null) })
}

pub(crate) fn problem(text: &str, written: Written, message: String) -> Vec<Block> {
    vec![Block::new(Kind::Problem(message)), Block::new(Kind::Code { language: written.language().into(), text: text.into() })]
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_as_javascript_writes_them() {
        let v = parse("[1.0, 1e2, 1e21, 1.5e-7, -0.0, 0.000001, 12345678901234567890, 123.456, -2.5E+30]", Written::Json).unwrap();
        // Whole numbers keep every digit; JavaScript rounds from 9007199254740993 on.
        assert_eq!(v.compact(), "[1,100,1e+21,1.5e-7,0,0.000001,12345678901234567890,123.456,-2.5e+30]");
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
}
