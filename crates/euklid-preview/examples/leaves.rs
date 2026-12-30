//! What a reader finds in documents, one JSON line for each: `cargo run -p euklid-preview --example leaves -- list-of-files`.
//! `tools/reference/markdown.py` compares it with what 1.1.1 shows. Each leaf is `[kind, text, [[mark, text], …]]`.
use euklid_preview::flow::{Align, Block, Inset, Kind, Mark, Rich};
use serde_json::{json, Value};

fn rich(r: &Rich) -> (String, Vec<Value>) {
    let mut text = String::new();
    let mut last = 0;
    for (at, i) in &r.insets {
        text += &r.text[last..*at];
        last = *at;
        match i {
            Inset::Math(m) => text += &format!("⟦math {}⟧", m.trim()),
            Inset::Image { alt, .. } => text += &format!("⟦image {alt}⟧"),
            Inset::Check(on) => text += if *on { "⟦x⟧" } else { "⟦ ⟧" },
        }
    }
    text += &r.text[last..];
    let mut marks = vec![];
    for (g, m) in &r.marks {
        let name = match m {
            Mark::Bold => "bold".into(),
            Mark::Italic => "italic".into(),
            Mark::Strike => "strike".into(),
            Mark::Code => "code".into(),
            Mark::Link(i) => format!("link {}", r.links[*i]),
            _ => continue,
        };
        marks.push(json!([name, r.text[g.clone()], g.start]));
    }
    (text, marks)
}

fn leaves(v: &[Block], out: &mut Vec<Value>) {
    for b in v {
        let mut put = |kind: String, r: &Rich| {
            let (t, m) = rich(r);
            out.push(json!([kind, t, m]));
        };
        match &b.kind {
            Kind::Paragraph(r, _) => put("p".into(), r),
            Kind::Heading(n, r, _) => put(format!("h{n}"), r),
            Kind::Definition(r, _) => put("term".into(), r),
            Kind::Details { summary, .. } => put("summary".into(), summary),
            Kind::Code { language, text } => put(format!("code {language}"), &Rich::plain(text)),
            Kind::Diagram { language, source } => put(format!("diagram {language}"), &Rich::plain(source)),
            Kind::Math(m) => put("math".into(), &Rich::plain(m)),
            Kind::Problem(m) => put("problem".into(), &Rich::plain(m)),
            Kind::Rule => put("rule".into(), &Rich::default()),
            Kind::Quote(_, Some(a)) => put("alert".into(), &Rich::plain(&a.title)),
            Kind::Quote(..) => put("quote".into(), &Rich::default()),
            Kind::Table(rows) => {
                for c in rows.iter().flatten() {
                    let align = match c.align {
                        Align::Start => "",
                        Align::Center => " center",
                        Align::End => " right",
                    };
                    let kind = format!("{}{align}", if c.head { "th" } else { "td" });
                    if c.blocks.is_empty() {
                        let (t, m) = rich(&c.rich);
                        out.push(json!([kind, t, m]));
                    } else {
                        out.push(json!([kind, "", []]));
                        leaves(&c.blocks, out);
                    }
                }
                continue;
            }
            Kind::List { start, items, .. } => {
                for (n, i) in items.iter().enumerate() {
                    let number = start.map(|s| format!(" {}", s + n as u64)).unwrap_or_default();
                    let task = i.task.map_or("", |t| if t { "⟦x⟧" } else { "⟦ ⟧" });
                    out.push(json!([format!("li{number}"), task, []]));
                    leaves(&i.blocks, out);
                }
                continue;
            }
            Kind::Group { .. } | Kind::Api(_) => {}
        }
        b.inside().into_iter().for_each(|v| leaves(v, out));
    }
}

fn main() {
    let list = std::fs::read_to_string(std::env::args().nth(1).expect("a list of files")).unwrap();
    let work = move || {
        for f in list.lines() {
            let Ok(bytes) = std::fs::read(f) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            let mut out = vec![];
            leaves(&euklid_preview::markdown::parse(&text), &mut out);
            println!("{}", json!({ "file": f, "leaves": out }));
        }
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap();
}
