//! Reads YAML, JSON and CSV files (their names on stdin) and writes what is in them, one JSON line for each file. Numbers are
//! written as `{"#": "1.50"}`. `tools/reference/yaml.mjs` compares it with js-yaml, which 1.1.1 reads them with.
use euklid_preview::delimited;
use euklid_preview::structured::{parse, Value, Written};
use euklid_preview::yaml::{load, Schema};
use serde_json::{json, Value as Json};
use std::io::BufRead;

fn told(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Number(n) => json!({ "#": n }),
        Value::Text(t) => json!(t),
        Value::List(l) => l.iter().map(told).collect(),
        // In order, and with every key that came twice.
        Value::Map(m) => json!({ "": m.iter().map(|(k, v)| json!([k, told(v)])).collect::<Vec<_>>() }),
    }
}

fn main() {
    for name in std::io::stdin().lock().lines().map_while(Result::ok).filter(|l| !l.is_empty()) {
        let text = String::from_utf8_lossy(&std::fs::read(&name).unwrap()).into_owned();
        if name.ends_with(".csv") || name.ends_with(".tsv") {
            let text = text.trim_start_matches('\u{feff}');
            let s = delimited::parse(text, delimited::separator_of(text), Default::default());
            println!("{}", json!({ "name": name, "separator": s.separator.to_string(), "rows": s.rows, "total": s.total }));
            continue;
        }
        let read = if name.ends_with(".json") {
            parse(text.trim_start_matches('\u{feff}'), Written::Json).map(|v| vec![v])
        } else {
            load(&text, Schema::Core).map(|l| l.into_iter().map(Value::ordered).collect())
        };
        println!("{}", match read {
            Ok(docs) => json!({ "name": name, "docs": docs.iter().map(told).collect::<Vec<_>>() }),
            Err(e) => json!({ "name": name, "error": e }),
        });
    }
}
