//! Documents that other people wrote (`tools/collections.sh` fetches them), each against what its authors say it is.
//! Without them the tests pass and say so.
use euklid_preview::flow::{Align, Block, Kind, Mark, Rich};
use euklid_preview::structured::Value;
use euklid_preview::yaml::{self, Schema};
use euklid_preview::{html, markdown};
use std::path::PathBuf;

fn collection(name: &str) -> Option<PathBuf> {
    let d = std::env::var_os("EUKLID_COLLECTIONS").map(|d| PathBuf::from(d).join(name)).filter(|d| d.is_dir());
    if d.is_none() {
        println!("{name}: not here, see tools/collections.sh");
    }
    d
}

/// The figures of one collection, and no more failures than are known and named.
fn report(name: &str, all: usize, wrong: &[String], known: &[&str]) {
    let new: Vec<_> = wrong.iter().filter(|w| !known.iter().any(|k| w.starts_with(k))).collect();
    println!("{name}: {} of {all} as they should be, {} known not to be", all - wrong.len(), wrong.len() - new.len());
    let gone: Vec<_> = known.iter().filter(|k| !wrong.iter().any(|w| w.starts_with(**k))).collect();
    assert!(new.is_empty(), "{name}: {} wrong:\n{}", new.len(), new.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
    assert!(gone.is_empty(), "{name}: right now, take them from the list: {gone:?}");
}

// ---- YAML ----

fn same(a: &Value, b: &serde_json::Value) -> bool {
    use serde_json::Value as J;
    // The suite leaves the tags of a program's own out of its JSON; here they are part of the value.
    if let Value::Map(m) = a {
        if m.len() == 1 && m[0].0.starts_with('!') {
            return same(&m[0].1, b);
        }
    }
    if let (Value::Text(t), J::String(s)) = (a, b) {
        if t.starts_with('!') && !s.starts_with('!') {
            return t.split_once(' ').map_or("", |t| t.1) == s;
        }
    }
    match (a, b) {
        (Value::Null, J::Null) => true,
        (Value::Bool(a), J::Bool(b)) => a == b,
        (Value::Number(a), J::Number(b)) => a.parse::<f64>().ok() == b.as_f64() || a.strip_prefix("0x").and_then(|h| i64::from_str_radix(h, 16).ok()) == b.as_i64() || a.strip_prefix("0o").and_then(|h| i64::from_str_radix(h, 8).ok()) == b.as_i64(),
        (Value::Text(a), J::String(b)) => a == b,
        (Value::List(a), J::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Map(a), J::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w))),
        _ => false,
    }
}

#[test]
fn yaml_test_suite() {
    let Some(d) = collection("yaml-test-suite") else { return };
    let mut files: Vec<_> = std::fs::read_dir(d.join("src")).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    let (mut all, mut wrong) = (0, vec![]);
    for f in files {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        // The suite is written in YAML itself.
        let cases = yaml::load(&std::fs::read_to_string(&f).unwrap(), Schema::Words).unwrap().remove(0);
        let Value::List(cases) = cases else { panic!() };
        let mut before = Value::Map(vec![]);
        for (i, c) in cases.iter().enumerate() {
            let field = |k: &str| c.get(k).or_else(|| before.get(k)).map(|v| v.scalar());
            let Some(source) = field("yaml") else { continue };
            let source = source.replace('␣', " ").replace('—', "").replace('»', "\t").replace('↵', "").replace('←', "\r").replace('⇔', "\u{feff}");
            let source = source.strip_suffix("∎\n").or(source.strip_suffix('∎')).unwrap_or(&source).to_owned();
            let fails = c.get("fail").is_some();
            let json = c.get("json").or_else(|| before.get("json").filter(|_| !fails)).map(|v| v.scalar());
            let id = format!("{name}#{i} {}", field("name").unwrap_or_default());
            if i == 0 {
                before = c.clone();
            }
            all += 1;
            let ours = yaml::load(&source, Schema::Core);
            match (ours, fails, json) {
                (Err(_), true, _) => {}
                (Ok(_), true, _) => wrong.push(format!("{id}: read, though it is a mistake")),
                (Err(e), false, _) => wrong.push(format!("{id}: {e}")),
                (Ok(v), false, Some(json)) => {
                    let docs: Vec<serde_json::Value> = serde_json::Deserializer::from_str(&json).into_iter().filter_map(Result::ok).collect();
                    if v.len() != docs.len() || !v.iter().zip(&docs).all(|(a, b)| same(a, b)) {
                        wrong.push(format!("{id}: {v:?}\n      {json}"));
                    }
                }
                (Ok(_), false, None) => {}
            }
        }
    }
    assert!(all > 390, "{all}");
    // The parser's own: a list of only line breaks, `?` alone, `!` alone, and a word after `%YAML 1.1` without a space.
    report("yaml-test-suite", all, &wrong, &["JEF9#2", "SM9W#1", "UKK6#2", "ZYU8#2"]);
}

// ---- Markdown ----

/// The examples of a specification: Markdown, HTML and where it stands.
fn examples(text: &str) -> Vec<(String, String, usize, String)> {
    let mut out = vec![];
    let (mut state, mut a, mut b, mut start, mut kind) = (0, String::new(), String::new(), 0, String::new());
    for (n, l) in text.split_inclusive('\n').enumerate() {
        let bare = l.trim_end();
        match state {
            0 if bare.starts_with("```````````````````````````````` example") => {
                (state, start) = (1, n + 1);
                kind = bare.split_once("example").unwrap().1.trim().to_owned();
            }
            1 if bare == "." => state = 2,
            2 if bare == "````````````````````````````````" => {
                out.push((std::mem::take(&mut a).replace('→', "\t"), std::mem::take(&mut b).replace('→', "\t"), start, kind.clone()));
                state = 0;
            }
            1 => a += l,
            2 => b += l,
            _ => {}
        }
    }
    out
}

/// What a reader sees, one line per block, with the marks that the comparison is about.
fn seen(v: &[Block], depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    fn rich(r: &Rich) -> String {
        // Two parts of one kind side by side are one.
        let mut whole: Vec<(std::ops::Range<usize>, Mark)> = vec![];
        for (g, m) in &r.marks {
            let mut g = g.clone();
            whole.retain(|w| {
                let one = w.1 == *m && w.0.start <= g.end && g.start <= w.0.end;
                if one {
                    g = w.0.start.min(g.start)..w.0.end.max(g.end);
                }
                !one
            });
            whole.push((g, m.clone()));
        }
        let mut marks: Vec<String> = whole
            .iter()
            .filter(|(g, _)| !r.text[g.clone()].trim().is_empty())
            .filter_map(|(g, m)| {
                Some(match m {
                    Mark::Link(i) => format!("{g:?}>{}", r.links[*i]),
                    Mark::Bold | Mark::Italic | Mark::Code | Mark::Strike => format!("{g:?}{m:?}"),
                    _ => return None,
                })
            })
            .collect();
        marks.sort();
        marks.dedup();
        format!("{:?} {marks:?} {:?}", r.text, r.insets)
    }
    for b in v {
        let head = match &b.kind {
            Kind::Paragraph(r, a) => format!("p {a:?} {}", rich(r)),
            Kind::Heading(n, r, _) => format!("h{n} {}", rich(r)),
            Kind::Code { language, text } => format!("code {language:?} {text:?}"),
            Kind::Quote(_, a) => format!("quote {a:?}"),
            Kind::List { start, loose, items, .. } => format!("list {start:?} {loose} {:?}", items.iter().map(|i| i.task).collect::<Vec<_>>()),
            Kind::Table(rows) => format!("table {:?}", rows.iter().map(|r| r.iter().map(|c| (rich(&c.rich), if c.head && c.align == Align::Center { Align::Start } else { c.align }, c.head)).collect::<Vec<_>>()).collect::<Vec<_>>()),
            Kind::Details { summary, .. } => format!("details {}", rich(summary)),
            Kind::Definition(r, _) => format!("definition {}", rich(r)),
            k => format!("{k:?}"),
        };
        out.push_str(&format!("{pad}{head}\n"));
        for (i, v) in b.inside().into_iter().enumerate() {
            out.push_str(&format!("{pad} {i}:\n"));
            seen(v, depth + 1, out);
        }
    }
}
fn look(v: &[Block]) -> String {
    let mut s = String::new();
    seen(v, 0, &mut s);
    s
}

fn specification(name: &str, file: &str, known: &[&str], more_than: usize) {
    let Some(d) = collection(name) else { return };
    let all = examples(&std::fs::read_to_string(d.join(file)).unwrap());
    assert!(all.len() > more_than, "{}", all.len());
    let mut wrong = vec![];
    for (source, page, line, kind) in &all {
        if kind == "disabled" {
            continue;
        }
        let (ours, theirs) = (look(&markdown::parse(source)), look(&html::parse(page)));
        if ours != theirs {
            wrong.push(format!("{line}: {source:?}\n  is\n{ours}  should be\n{theirs}"));
        }
    }
    report(&format!("{name}/{file}"), all.len(), &wrong, known);
}

#[test]
fn commonmark() {
    // A bare address is a link here, as in Qt's view of 1.1.1 and on GitHub; `---` twice is an empty front matter; the
    // tags that would swallow text are words, as on GitHub.
    specification("commonmark-spec", "spec.txt", &["1600:", "8873:", "8936:", "8957:", "8964:", "2777:", "2796:", "2816:", "2839:", "2881:", "2902:"], 600);
}
#[test]
fn github_markdown() {
    specification("cmark-gfm", "test/spec.txt", &["1269:", "9093:", "9156:", "9177:", "9184:", "2424:", "2443:", "2466:", "2508:", "2529:"], 600);
    specification("cmark-gfm", "test/extensions.txt", &["541:", "640:"], 20);
    specification("cmark-gfm", "test/regression.txt", &["243:", "344:", "352:"], 10);
}

/// Everything that a reader could read, without spaces: the text of the blocks, code, formulas and sources of diagrams.
fn letters(v: &[Block], out: &mut String) {
    let mut add = |s: &str| out.extend(s.chars().filter(|c| !c.is_whitespace() && *c != '\u{200b}'));
    for b in v {
        for r in b.words() {
            let mut at = 0;
            for (i, x) in &r.insets {
                assert!(at <= *i, "{r:?}");
                add(&r.text[at..*i]);
                at = *i;
                if let euklid_preview::flow::Inset::Math(m) = x {
                    add(m);
                }
            }
            add(&r.text[at..]);
        }
        match &b.kind {
            Kind::Code { text, .. } | Kind::Diagram { source: text, .. } | Kind::Math(text) => add(text),
            _ => {}
        }
        for v in b.inside() {
            let mut s = String::new();
            letters(v, &mut s);
            add(&s);
        }
    }
}

/// Real documents: what the crates on this machine say about themselves. No word of one may be lost or move.
#[test]
fn every_word_of_real_documents_is_shown() {
    let Some(d) = std::env::var_os("EUKLID_READMES") else {
        return println!("documents: EUKLID_READMES names no folder with some");
    };
    let mut files = vec![];
    fn walk(d: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md") || x.eq_ignore_ascii_case("markdown")) {
                out.push(p);
            }
        }
    }
    walk(d.as_ref(), &mut files);
    files.sort();
    let mut o = comrak::Options::default();
    let e = &mut o.extension;
    (e.strikethrough, e.table, e.autolink, e.tasklist, e.footnotes, e.math_dollars, e.math_code) = (true, true, true, true, true, true, true);
    o.render.r#unsafe = true;
    let (mut all, mut wrong) = (0, vec![]);
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else { continue };
        // Front matter and call-outs are written in another way than the parser shows them.
        if text.starts_with("---") || ["[!", "!!!", ":::", "<title", "<style", "<script", "<iframe", "<textarea"].iter().any(|w| text.contains(w)) {
            continue;
        }
        all += 1;
        let page = scraper::Html::parse_document(&comrak::markdown_to_html(&text, &o));
        let mut want = String::new();
        for n in page.root_element().descendants() {
            if let Some(t) = n.value().as_text() {
                let hidden = n.ancestors().filter_map(scraper::ElementRef::wrap).any(|e| matches!(e.value().name(), "svg" | "video" | "audio" | "button" | "select" | "noscript" | "object" | "head"));
                if !hidden {
                    want.extend(t.chars().filter(|c| !c.is_whitespace() && *c != '\u{200b}'));
                }
            }
        }
        let mut have = String::new();
        letters(&markdown::parse(&text), &mut have);
        if have != want {
            let at = have.chars().zip(want.chars()).take_while(|(a, b)| a == b).count();
            let near = |s: &str| s.chars().skip(at.saturating_sub(20)).take(80).collect::<String>();
            wrong.push(format!("{}: at {at}\n   is     {:?}\n   should {:?}", f.display(), near(&have), near(&want)));
        }
    }
    report("documents", all, &wrong, &[]);
}
