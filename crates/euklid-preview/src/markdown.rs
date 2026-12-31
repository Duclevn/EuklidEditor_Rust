//! GitHub's Markdown, with maths, call-outs, footnotes and front matter.
//!
//! The original has two views: Qt's own for plain documents and a browser page (markdown-it) for those with diagrams or
//! formulas. This one reads what either of them reads.
use crate::flow::*;
use crate::structured::Value;
use crate::yaml::{self, Schema};
use comrak::options::Options;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub fn parse(source: &str) -> Vec<Block> {
    let mut o = Options::default();
    let e = &mut o.extension;
    e.strikethrough = true;
    e.table = true;
    e.autolink = true;
    e.tasklist = true;
    e.footnotes = true;
    e.math_dollars = true;
    e.math_code = true;
    e.header_id_prefix = Some(String::new());
    // Only for the call-outs, which are given this form here.
    e.block_directive = true;
    o.render.r#unsafe = true;
    o.render.sourcepos = true;
    let mut out = vec![];
    let (matter, mut body) = split_front_matter(source);
    match matter.map(front_matter) {
        Some(Some(m)) => out.extend(m),
        // Two rules with words between them.
        Some(None) => body = source,
        None => {}
    }
    let before = source[..source.len() - body.len()].matches('\n').count();
    let (text, lines) = call_outs(body);
    let mut blocks = crate::html::parse(&html(&text, &o));
    for b in &mut blocks {
        b.set_lines(&|l| Some(lines.get(l).or(lines.last()).map_or(l, |l| *l) + before));
    }
    out.extend(blocks);
    out
}

/// The short texts of another format, like the descriptions of an API: plain CommonMark with tables. With `loose` a
/// line ends where it ends in the source, and `~~this~~` is struck out.
pub fn notes(source: &str, loose: bool) -> Vec<Block> {
    let mut o = Options::default();
    o.extension.table = true;
    o.extension.strikethrough = loose;
    o.render.hardbreaks = loose;
    o.render.r#unsafe = true;
    crate::html::parse(&html(source, &o))
}

fn html(text: &str, o: &Options) -> String {
    use comrak::nodes::NodeValue;
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, text, o);
    let lines: Vec<&str> = text.split('\n').collect();
    for n in root.descendants().collect::<Vec<_>>() {
        let from_to = matches!(n.data().value, NodeValue::Strikethrough(_)) && {
            let at = n.data().sourcepos.start;
            let line = lines.get(at.line.saturating_sub(1)).unwrap_or(&"");
            is_range(line, at.column.saturating_sub(1))
        };
        if from_to {
            let tilde = || arena.alloc(NodeValue::Text("~".into()).into());
            n.insert_before(tilde());
            for c in n.children().collect::<Vec<_>>() {
                n.insert_before(c);
            }
            n.insert_before(tilde());
            n.detach();
        }
    }
    // From the end, so that it is known of each tag whether something closes it.
    let mut closed = vec![];
    for n in root.descendants().collect::<Vec<_>>().into_iter().rev() {
        match &mut n.data_mut().value {
            NodeValue::HtmlInline(t) => harmless(t, &mut closed),
            NodeValue::HtmlBlock(b) => harmless(&mut b.literal, &mut closed),
            _ => {}
        }
    }
    let mut out = String::new();
    let _ = comrak::format_html(root, o, &mut out);
    out
}

/// `10~15 %` is no beginning of words that are struck out, though another `~` follows later: one tilde between two letters
/// or digits means "to", in Japanese, Korean and Vietnamese above all. `at` is the place of the tilde.
fn is_range(line: &str, at: usize) -> bool {
    let (Some(before), Some(after)) = (line.get(..at), line.get(at + 1..)) else { return false };
    line[at..].starts_with('~') && before.ends_with(char::is_alphanumeric) && after.starts_with(char::is_alphanumeric)
}

/// `<title>`, `<xmp>` and their like are words, as on GitHub: one that is not closed would swallow all that follows.
/// So are those that a reader never sees the inside of, `<script>` or `<object>`, when nothing closes them:
/// `object #<Object>` is a sentence.
fn harmless(html: &mut String, closed: &mut Vec<&'static str>) {
    const WORDS: [&str; 7] = ["frameset", "title", "textarea", "xmp", "noembed", "noframes", "plaintext"];
    const HIDE: [&str; 11] = ["script", "style", "iframe", "object", "template", "noscript", "canvas", "video", "audio", "select", "svg"];
    let mut end = html.len();
    while let Some(at) = html[..end].rfind('<') {
        end = at;
        let rest = &html[at + 1..];
        let closes = rest.starts_with('/');
        let name = rest.strip_prefix('/').unwrap_or(rest);
        let name = &name[..name.bytes().take_while(u8::is_ascii_alphanumeric).count()];
        let is = |t: &&&str| name.eq_ignore_ascii_case(t);
        let word = WORDS.iter().find(is).is_some() || HIDE.iter().find(is).is_some_and(|t| {
            if closes && !closed.contains(t) {
                closed.push(t);
            }
            !closed.contains(t)
        });
        if word {
            html.replace_range(at..at + 1, "&lt;");
        }
    }
}

// ---- Front matter ----

/// The YAML between `---` at the very top and `---` or `...`, and what follows. Without an end it is no front matter.
pub fn split_front_matter(source: &str) -> (Option<&str>, &str) {
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    let first = text.split_inclusive('\n').next().unwrap_or("");
    if !first.ends_with('\n') || first.strip_prefix("---").is_none_or(|r| !r.trim_matches([' ', '\t', '\r', '\n']).is_empty()) {
        return (None, source);
    }
    let rest = &text[first.len()..];
    let mut at = 0;
    for l in rest.split_inclusive('\n') {
        if at > 1 << 20 {
            break;
        }
        // The last line of a document may close it too.
        if matches!(l.trim_end_matches(['\n', '\r', ' ', '\t']), "---" | "...") {
            return (Some(&rest[..at]), &rest[at + l.len()..]);
        }
        at += l.len();
    }
    (None, source)
}

/// More of one kind than this ends with `…`.
const MAX_ITEMS: usize = 100;
const MAX_DEPTH: usize = 8;

/// `None` when it is no list of names and values: the document only begins with a rule.
fn front_matter(text: &str) -> Option<Vec<Block>> {
    let first = text.lines().map(str::trim_end).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("a:");
    let named = first.split_once(':').is_some_and(|(k, v)| !k.starts_with([' ', '\t', '-', '*', '>', '[', '|', '`']) && k.len() < 100 && (v.is_empty() || v.starts_with([' ', '\t'])));
    let value = match yaml::load(text, Schema::Words) {
        Ok(mut v) => v.pop().unwrap_or(Value::Null),
        Err(_) if !named => return None,
        Err(e) => {
            let code = Kind::Code { language: "yaml".into(), text: text.trim_end().into() };
            return Some(vec![Block::new(Kind::Problem(format!("Front matter could not be parsed. {e}"))), Block::new(code)]);
        }
    };
    let mut b = match value {
        Value::Null => return Some(vec![]),
        Value::Map(m) => {
            let rows = few(m.len(), |i| (m[i].0.clone(), Some(&m[i].1)), || ("…".into(), None));
            table(rows.into_iter().map(|(k, v)| vec![name(&k, Align::Center), v.map_or_else(dots, |v| cell(v, 0, Align::Start))]).collect())
        }
        _ => return None,
    };
    b.line = Some(0);
    Some(vec![b])
}
fn few<T>(n: usize, item: impl Fn(usize) -> T, more: impl Fn() -> T) -> Vec<T> {
    let shown = if n > MAX_ITEMS { MAX_ITEMS - 1 } else { n };
    (0..shown).map(item).chain((n > MAX_ITEMS).then(more)).collect()
}
fn table(rows: Vec<Vec<Cell>>) -> Block {
    Block::new(Kind::Table(rows))
}
fn name(k: &str, align: Align) -> Cell {
    let mut rich = Rich::default();
    rich.push(k, &[Mark::Semibold]);
    Cell { rich, head: true, align, columns: 1, rows: 1, ..Default::default() }
}
fn quiet(t: &str, align: Align) -> Cell {
    let mut rich = Rich::default();
    rich.push(t, &[Mark::Muted, Mark::Italic]);
    Cell { rich, align, columns: 1, rows: 1, ..Default::default() }
}
fn dots() -> Cell {
    quiet("…", Align::Start)
}
/// A value in a cell: a list is a row of cells, a map a table with its names over the values.
fn cell(v: &Value, depth: usize, align: Align) -> Cell {
    let inside = |rows: Vec<Vec<Cell>>| {
        let mut rich = Rich::default();
        for c in rows.iter().flatten() {
            rich.push(&c.rich.text, &[]);
            rich.push("  ", &[]);
        }
        Cell { rich, blocks: vec![table(rows)], align, columns: 1, rows: 1, head: false }
    };
    match v {
        Value::Null => quiet("null", align),
        Value::List(_) | Value::Map(_) if depth >= MAX_DEPTH => quiet("…", align),
        Value::List(l) if l.is_empty() => quiet("[]", align),
        Value::Map(m) if m.is_empty() => quiet("{}", align),
        Value::List(l) => inside(vec![few(l.len(), |i| cell(&l[i], depth + 1, Align::Center), || quiet("…", Align::Center))]),
        Value::Map(m) => inside(vec![
            few(m.len(), |i| name(&m[i].0, Align::Center), || name("…", Align::Center)),
            few(m.len(), |i| cell(&m[i].1, depth + 1, Align::Center), || quiet("…", Align::Center)),
        ]),
        v => Cell { rich: Rich::plain(&v.scalar()), align, columns: 1, rows: 1, ..Default::default() },
    }
}

// ---- Call-outs ----

const KINDS: [&str; 8] = ["note", "tip", "info", "important", "success", "warning", "caution", "danger"];
/// Before the kind and the title, in what the parser is given; no document writes this.
pub const CALL_OUT: &str = "euklid-call-out-";
/// Longer than what a document writes itself.
const FENCE: &str = ":::::::::::::::";

pub fn alert_of(words: &str) -> Alert {
    let (kind, title) = words.split_once(' ').unwrap_or((words, ""));
    let title = if title.trim().is_empty() {
        let mut c = kind.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    } else {
        title.trim().to_owned()
    };
    let tone = match kind {
        "tip" | "success" => Tone::Good,
        "warning" | "caution" => Tone::Careful,
        "danger" => Tone::Danger,
        _ => Tone::Note,
    };
    Alert { tone, title }
}

fn kind_of(raw: &str) -> &'static str {
    KINDS.into_iter().find(|k| raw.eq_ignore_ascii_case(k)).unwrap_or("note")
}
fn title_of(raw: &str) -> &str {
    let t = raw.trim();
    ['"', '\''].into_iter().find_map(|q| t.strip_prefix(q)?.strip_suffix(q)).unwrap_or(t)
}
fn word_len(s: &str) -> usize {
    s.bytes().take_while(|b| b.is_ascii_alphabetic() || *b == b'-').count()
}
fn split_indent(l: &str) -> (&str, &str) {
    l.split_at(l.len() - l.trim_start_matches([' ', '\t']).len())
}

/// The three ways of writing a call-out as one that the parser knows: `> [!NOTE]` (GitHub), `!!! note "Title"` (MkDocs) and
/// `::: note Title`. Comes with the line of `source` for each line of the result.
fn call_outs(source: &str) -> (String, Vec<usize>) {
    let lines: Vec<(usize, String)> = source.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned()).enumerate().collect();
    let some = |l: &String| l.contains(":::") || l.contains("!!!") || l.contains("[!");
    if !lines.iter().any(|l| some(&l.1)) {
        return (source.to_owned(), (0..lines.len()).collect());
    }
    let mut out = vec![];
    rewrite(&lines, &mut out, 0);
    let numbers = out.iter().map(|l| l.0).collect();
    (out.into_iter().map(|l| l.1).collect::<Vec<_>>().join("\n"), numbers)
}

fn rewrite(lines: &[(usize, String)], out: &mut Vec<(usize, String)>, depth: usize) {
    let mut code: Option<(u8, usize)> = None;
    // The indentation and the colons of each `:::` that is open.
    let mut open: Vec<(String, usize)> = vec![];
    let fence = |depth: usize| &FENCE[..FENCE.len() - depth.min(8)];
    let mut i = 0;
    while i < lines.len() {
        let (n, line) = &lines[i];
        let (indent, rest) = split_indent(line);
        let mark = rest.bytes().next().filter(|b| matches!(b, b'`' | b'~'));
        let run = mark.map_or(0, |m| rest.bytes().take_while(|b| *b == m).count());
        if let Some((m, len)) = code {
            if mark == Some(m) && run >= len && rest[run..].trim().is_empty() {
                code = None;
            }
        } else if run >= 3 && !(mark == Some(b'`') && rest[run..].contains('`')) {
            code = mark.map(|m| (m, run));
        } else if depth < 8 {
            if let Some((body, kind, next)) = github(lines, i) {
                let f = fence(depth);
                out.push((*n, format!("{indent}{f} {CALL_OUT}{kind}")));
                rewrite(&body, out, depth + 1);
                out.push((lines[next - 1].0, format!("{indent}{f}")));
                i = next;
                continue;
            }
            if let Some((body, head, next)) = mkdocs(lines, i) {
                let f = fence(depth);
                out.push((*n, format!("{indent}{f} {CALL_OUT}{head}")));
                rewrite(&body, out, depth + 1);
                out.push((lines[next - 1].0, format!("{indent}{f}")));
                i = next;
                continue;
            }
            let colons = rest.bytes().take_while(|b| *b == b':').count();
            if colons >= 3 {
                let info = rest[colons..].trim();
                let w = word_len(info);
                let f = fence(depth + open.len());
                if KINDS.iter().any(|k| info[..w].eq_ignore_ascii_case(k)) && (info.len() == w || info[w..].starts_with([' ', '\t'])) && depth + open.len() < 8 {
                    out.push((*n, format!("{indent}{f} {CALL_OUT}{} {}", kind_of(&info[..w]), title_of(&info[w..]))));
                    open.push((indent.to_owned(), colons));
                } else if info.is_empty() && open.last().is_some_and(|o| colons >= o.1) {
                    let (indent, _) = open.pop().unwrap();
                    out.push((*n, format!("{indent}{}", fence(depth + open.len()))));
                } else if indent.len() < 4 {
                    // Not ours: words, as they stand.
                    out.push((*n, format!("{indent}\\{rest}")));
                } else {
                    out.push((*n, line.clone()));
                }
                i += 1;
                continue;
            }
        }
        out.push((*n, line.clone()));
        i += 1;
    }
}

type Found = (Vec<(usize, String)>, String, usize);

fn github(lines: &[(usize, String)], i: usize) -> Option<Found> {
    let (indent, rest) = split_indent(&lines[i].1);
    let r = rest.strip_prefix('>')?.trim_start_matches([' ', '\t']).strip_prefix("[!")?;
    let w = word_len(r);
    let first = r[w..].strip_prefix(']').filter(|_| w > 0)?.trim();
    let kind = kind_of(&r[..w]).to_owned();
    let mut body = vec![];
    if !first.is_empty() {
        body.push((lines[i].0, first.to_owned()));
    }
    let mut next = i + 1;
    while let Some((n, l)) = lines.get(next) {
        let Some(l) = l.strip_prefix(indent).and_then(|l| l.strip_prefix('>')) else { break };
        body.push((*n, format!("{indent}{}", l.strip_prefix(' ').unwrap_or(l))));
        next += 1;
    }
    while body.last().is_some_and(|l| l.1.trim().is_empty()) {
        body.pop();
    }
    if let Some(f) = body.first_mut().filter(|_| !first.is_empty()) {
        f.1.insert_str(0, indent);
    }
    Some((body, kind, next))
}

fn mkdocs(lines: &[(usize, String)], i: usize) -> Option<Found> {
    let (indent, rest) = split_indent(&lines[i].1);
    let r = rest.strip_prefix("!!!").filter(|r| r.starts_with([' ', '\t']))?.trim();
    let w = word_len(r);
    if w == 0 || !(r.len() == w || r[w..].starts_with([' ', '\t'])) {
        return None;
    }
    let mut body = vec![];
    let (mut next, mut any) = (i + 1, false);
    while let Some((n, l)) = lines.get(next) {
        if l.trim().is_empty() {
            body.push((*n, String::new()));
        } else {
            let Some(l) = l.strip_prefix(indent).and_then(|l| l.strip_prefix("    ").or(l.strip_prefix('\t'))) else { break };
            any = true;
            body.push((*n, format!("{indent}{l}")));
        }
        next += 1;
    }
    if !any {
        return None;
    }
    while body.last().is_some_and(|l| l.1.is_empty()) {
        body.pop();
        next -= 1;
    }
    Some((body, format!("{} {}", kind_of(&r[..w]), title_of(&r[w..])), next))
}

// ---- Names of headings ----

/// A heading as the original names it in a link: letters without their marks, everything else a dash.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.nfkd().filter(|c| !is_combining_mark(*c)) {
        if c.is_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.extend(c.to_lowercase());
        } else {
            dash = true;
        }
    }
    if out.is_empty() { "section".into() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds of blocks and their words, the way they lie in each other.
    fn shape(v: &[Block]) -> String {
        v.iter()
            .map(|b| {
                let words = b.words().iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("|");
                let inside = b.inside().into_iter().map(shape).collect::<Vec<_>>().join("/");
                let head = match &b.kind {
                    Kind::Paragraph(..) => "p".into(),
                    Kind::Heading(n, ..) => format!("h{n}"),
                    Kind::Code { language, text } => format!("code {language} {text:?}"),
                    Kind::Quote(_, None) => "quote".into(),
                    Kind::Quote(_, Some(a)) => format!("{:?} {:?}", a.tone, a.title),
                    Kind::List { items, .. } => format!("list {:?}", items.iter().map(|i| i.task).collect::<Vec<_>>()),
                    Kind::Table(_) => "table".into(),
                    Kind::Math(m) => format!("math {m:?}"),
                    Kind::Diagram { language, .. } => language.clone(),
                    Kind::Problem(t) => format!("problem {t:?}"),
                    Kind::Rule => "rule".into(),
                    k => format!("{k:?}"),
                };
                format!("{head}({words}{}{inside})", if inside.is_empty() { "" } else { ": " })
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    fn is(source: &str, want: &str) {
        assert_eq!(shape(&parse(source)), want, "{source}");
    }

    #[test]
    fn github_markdown() {
        let v = parse("# Tiêu đề 1\n\nSome $x^2$ and `$y$` ~~z~~[^1].\n\n$$\na\n$$\n\n```mermaid\ngraph TD\n```\n\n- [x] done\n- [ ] not\n\n|a|b|\n|-|:-:|\n|1|2|\n\n[^1]: note\n");
        let Kind::Heading(1, h, _) = &v[0].kind else { panic!("{:?}", v[0]) };
        assert_eq!((h.text.as_str(), v[0].id.as_str(), v[0].line), ("Tiêu đề 1", "tiêu-đề-1", Some(0)));
        let Kind::Paragraph(p, _) = &v[1].kind else { panic!("{:?}", v[1]) };
        assert_eq!(p.insets, [(5, Inset::Math("x^2".into()))]);
        assert!(matches!(&v[2].kind, Kind::Math(m) if m.trim() == "a"), "{:?}", v[2]);
        assert!(matches!(&v[3].kind, Kind::Diagram { .. }));
        assert!(matches!(&v[4].kind, Kind::List { items, .. } if items[0].task == Some(true) && items[1].task == Some(false)));
        let Kind::Table(t) = &v[5].kind else { panic!("{:?}", v[5]) };
        assert_eq!((t[1][1].align, v[5].line), (Align::Center, Some(15)));
        assert!(v.len() > 6);
    }

    #[test]
    fn front_matter_is_a_table() {
        let v = parse("---\ntitle: Ví dụ <script>\nversion: 1.10\ntags:\n  - offline\n  - markdown\noptions:\n  math: true\n  themes: [light, dark]\nnone:\n---\n# Heading");
        assert_eq!(
            shape(&v),
            "table(title|Ví dụ <script>|version|1.10|tags|options|none|: table(offline|markdown)/table(math|themes|true: table(light|dark))) h1(Heading)"
        );
        assert_eq!((v[0].line, v[1].line), (Some(0), Some(11)));
        // As many as fit, then dots.
        let many: String = (0..101).map(|i| format!("field{i}: value{i}\n")).collect();
        let v = parse(&format!("---\n{many}---\nBody"));
        let Kind::Table(rows) = &v[0].kind else { panic!() };
        assert_eq!((rows.len(), rows[99][0].rich.text.as_str(), rows[99][1].rich.text.as_str()), (100, "…", "…"));
        // What is no front matter stays words.
        is("---\nFoo\n---\nBar", "rule() h2(Foo) p(Bar)");
        is("---\n# Heading: x\n\nWords.\n\n---\n", "rule() h1(Heading: x) p(Words.) rule()");
        is("---\ntitle: never closed\n", "rule() p(title: never closed)");
        is("----\na: 1\n----\n", "rule() h2(a: 1)");
        is("---\n---\n# Title\n", "h1(Title)");
        is("---\r\na: 1\r\n...\r\nBody\r\n", "table(a|1) p(Body)");
        is("\u{feff}---\na: 1\n---\nBody", "table(a|1) p(Body)");
        // A mistake is told, with the lines it is in, and the rest is still shown.
        let v = parse("---\nvalue: [broken\n---\n# Still here");
        assert!(matches!(&v[0].kind, Kind::Problem(t) if t.starts_with("Front matter could not be parsed. Line ")), "{v:?}");
        assert!(matches!(&v[1].kind, Kind::Code { text, .. } if text == "value: [broken"));
        assert!(matches!(&v[2].kind, Kind::Heading(1, ..)));
    }

    #[test]
    fn call_outs_of_three_kinds() {
        is(
            "> [!WARNING] Be careful\n> The body is retained.\n\n!!! tip \"A hint\"\n    Use it offline.\n\n    - one\n\n::: danger Custom title\nStill *text*.\n:::\nAfter.",
            "Careful \"Warning\"(: p(Be careful The body is retained.)) Good \"A hint\"(: p(Use it offline.) list [None](: p(one))) Danger \"Custom title\"(: p(Still text.)) p(After.)",
        );
        is("> [!NOTE]\n> ```md\n> > [!TIP]\n> ```\n> > [!TIP]\n> > in it\n", "Note \"Note\"(: code md \"> [!TIP]\"() Good \"Tip\"(: p(in it)))");
        // Inside code nothing is a call-out.
        is("```md\n> [!NOTE]\n> x\n::: tip\n```\n", "code md \"> [!NOTE]\\n> x\\n::: tip\"()");
        is(
            ":::note\nBefore.\n\n```text\nliteral ::: text\n:::\n```\n\n~~~text\n:::\n~~~\n\nAfter.\n:::\n\n:::tip\nSecond.\n:::",
            "Note \"Note\"(: p(Before.) code text \"literal ::: text\\n:::\"() code text \":::\"() p(After.)) Good \"Tip\"(: p(Second.))",
        );
        is(":::: info Outer\n::: success\nInner\n:::\nRest\n::::\n", "Note \"Outer\"(: Good \"Success\"(: p(Inner)) p(Rest))");
        // Others' marks are words.
        is("::: details More\nx\n:::\n", "p(::: details More x :::)");
        is("!!! note\nnot indented", "p(!!! note not indented)");
        is("- item\n  > [!CAUTION]\n  > hot\n- next", "list [None, None](: p(item) Careful \"Caution\"(: p(hot))/p(next))");
        is("> [!note]\n> a\n\n> plain\n", "Note \"Note\"(: p(a)) quote(: p(plain))");
        // The lines of the source stay known.
        let v = parse("> [!NOTE]\n> a\n\n# H\n\n!!! tip\n    b\n\nend\n");
        assert_eq!(v.iter().map(|b| b.line).collect::<Vec<_>>(), [Some(0), Some(3), Some(5), Some(8)]);
        assert_eq!(v[2].inside()[0][0].line, Some(6));
        // Never closed, or closed without a beginning.
        is("::: warning\nall of it", "Careful \"Warning\"(: p(all of it))");
        is(":::\nx", "p(::: x)");
    }

    #[test]
    fn formulas_and_money() {
        for t in ["It costs $5 and $7 today.", "Cost: $5 and $10.", "Between $5, $6 and $7.50 per item.", "Between $a+b$5 and more."] {
            is(t, &format!("p({t})"));
        }
        let v = parse("The set $x$ costs 5 dollars and $y$ more. [a $a$ b](https://example.com)");
        assert_eq!(v[0].words()[0].insets.iter().map(|i| i.1.clone()).collect::<Vec<_>>(), ["x", "y", "a"].map(|s| Inset::Math(s.into())));
        is("```math\n\\frac{1}{2}\n```", "math \"\\\\frac{1}{2}\"()");
    }

    #[test]
    fn what_would_run_or_swallow_is_words() {
        // What 1.1.1 shows of these three; what nothing closes takes the rest of the document with it there.
        is("a <script>alert(1)</script> b\n\nc", "p(a b) p(c)");
        is("<style>p{}</style>\n\nc", "p(c)");
        is("<div onclick=x>a</div>\n\n<iframe src=x>in</iframe>\n\nc", "p(a) p(c)");
        is("a <script> b\n\nc", "p(a <script> b) p(c)");
        is("a <style> b\n\nc", "p(a <style> b) p(c)");
        is("<title>\n\nstill here", "p(<title>) p(still here)");
    }

    #[test]
    fn a_tilde_between_two_numbers_means_to() {
        is("10~15 % hoặc 20~30 %, ~bỏ~, a~~b~~c", "p(10~15 % hoặc 20~30 %, bỏ, abc)");
        let marks = |t: &str| match &parse(t)[0].kind {
            Kind::Paragraph(r, _) => r.marks.len(),
            _ => panic!(),
        };
        assert_eq!((marks("10~15 % hoặc 20~30 %"), marks("~bỏ~, a~~b~~c"), marks("**10~15** và 20~30")), (0, 2, 1));
    }

    #[test]
    fn names_of_headings() {
        for (t, s) in [("Install *now*", "install-now"), ("Cài đặt nhanh", "cai-đat-nhanh"), ("日本語", "日本語"), ("!!!", "section"), ("C++ & Rust", "c-rust"), ("ﬁ Å", "fi-a")] {
            assert_eq!(slug(t), s);
        }
    }

    #[test]
    fn blocks_in_the_cells_of_a_table() {
        is("<table><tr><td>\n\n```rust\nfn a() {}\n```\n\n</td><td><ul><li>x</ul></td><td>a<br>b</td></tr></table>", "table(a\nb: code rust \"fn a() {}\"()/list [None](: p(x)))");
    }
}
