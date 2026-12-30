//! GitHub's Markdown, with maths, alerts, footnotes and front matter.
use crate::flow::*;
use comrak::options::Options;

pub fn parse(source: &str) -> Vec<Block> {
    let mut o = Options::default();
    let e = &mut o.extension;
    e.strikethrough = true;
    e.table = true;
    e.autolink = true;
    e.tasklist = true;
    e.footnotes = true;
    e.alerts = true;
    e.math_dollars = true;
    e.math_code = true;
    e.header_id_prefix = Some(String::new());
    e.front_matter_delimiter = Some("---".into());
    o.parse.relaxed_autolinks = false;
    o.render.r#unsafe = true;
    o.render.sourcepos = true;
    let mut out = vec![];
    if let Some(f) = front_matter(source) {
        out.push(f);
    }
    out.extend(crate::html::parse(&comrak::markdown_to_html(source, &o)));
    out
}

/// The `key: value` lines at the top, as a table. Deeper YAML is shown as it is written.
fn front_matter(source: &str) -> Option<Block> {
    let rest = source.strip_prefix("---\n").or_else(|| source.strip_prefix("---\r\n"))?;
    let end = rest.find("\n---")?;
    let text = &rest[..end];
    let mut rows = vec![];
    for l in text.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')) {
        match l.split_once(':') {
            Some((k, v)) if !l.starts_with([' ', '\t', '-']) => rows.push((k.trim().to_owned(), v.trim().trim_matches(['"', '\'']).to_owned())),
            _ => {
                let (_, v) = rows.last_mut()?;
                if !v.is_empty() {
                    v.push('\n');
                }
                v.push_str(l.trim());
            }
        }
    }
    let cell = |t: &str, head| {
        let mut rich = Rich::default();
        rich.push(t, if head { &[Mark::Bold] } else { &[] });
        Cell { rich, head, align: Align::Start, columns: 1, rows: 1 }
    };
    let rows: Vec<Vec<Cell>> = rows.iter().map(|(k, v)| vec![cell(k, true), cell(v, false)]).collect();
    (!rows.is_empty()).then(|| Block { kind: Kind::Table(rows), line: Some(0), id: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_markdown() {
        let v = parse("---\ntitle: \"A\"\ntags:\n  - x\n  - y\n---\n# Tiêu đề 1\n\nSome $x^2$ and `$y$` ~~z~~[^1].\n\n> [!WARNING]\n> Careful\n\n$$\na\n$$\n\n```mermaid\ngraph TD\n```\n\n- [x] done\n- [ ] not\n\n|a|b|\n|-|:-:|\n|1|2|\n\n[^1]: note\n");
        let Kind::Table(t) = &v[0].kind else { panic!("{:?}", v[0]) };
        assert_eq!(t[1][1].rich.text, "- x\n- y");
        let Kind::Heading(1, h, _) = &v[1].kind else { panic!("{:?}", v[1]) };
        assert_eq!((h.text.as_str(), v[1].id.as_str(), v[1].line), ("Tiêu đề 1", "tiêu-đề-1", Some(6)));
        let Kind::Paragraph(p, _) = &v[2].kind else { panic!("{:?}", v[2]) };
        assert_eq!(p.insets, [(5, Inset::Math("x^2".into()))]);
        assert!(matches!(&v[3].kind, Kind::Quote(b, Some(Alert::Warning)) if b.len() == 1), "{:?}", v[3]);
        assert!(matches!(&v[4].kind, Kind::Math(m) if m.trim() == "a"), "{:?}", v[4]);
        assert!(matches!(&v[5].kind, Kind::Diagram { .. }));
        assert!(matches!(&v[6].kind, Kind::List { items, .. } if items[0].task == Some(true) && items[1].task == Some(false)));
        let Kind::Table(t) = &v[7].kind else { panic!("{:?}", v[7]) };
        assert_eq!(t[1][1].align, Align::Center);
        assert!(v.len() > 8);
    }
}
