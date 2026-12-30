//! No word of a document is lost, however its HTML is put together.
use euklid_preview::flow::{Block, Kind, Rich};
use euklid_preview::{html, markdown};

/// Everything that a reader finds in the blocks, in order.
fn words(v: &[Block], out: &mut String) {
    let put = |r: &Rich, out: &mut String| {
        out.push_str(&r.text);
        out.push(' ');
    };
    for b in v {
        match &b.kind {
            Kind::Code { text, .. } | Kind::Diagram { source: text, .. } | Kind::Math(text) | Kind::Problem(text) => {
                out.push_str(text);
                out.push(' ');
            }
            Kind::Table(rows) => {
                // Cell by cell, since a cell with blocks holds its words twice.
                for c in rows.iter().flatten() {
                    if c.blocks.is_empty() {
                        put(&c.rich, out);
                    } else {
                        words(&c.blocks, out);
                    }
                }
                continue;
            }
            _ => b.words().into_iter().for_each(|r| put(r, out)),
        }
        b.inside().into_iter().for_each(|v| words(v, out));
    }
}
fn read(v: &[Block]) -> String {
    let mut out = String::new();
    words(v, &mut out);
    out
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}

const TAGS: [&str; 74] = [
    "p", "div", "span", "b", "i", "u", "s", "em", "strong", "a", "code", "kbd", "sup", "sub", "mark", "small", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "dl", "dt",
    "dd", "blockquote", "pre", "table", "tr", "td", "th", "tbody", "thead", "tfoot", "caption", "details", "summary", "section", "article", "main", "header", "footer", "nav", "aside",
    "center", "figure", "figcaption", "address", "form", "fieldset", "legend", "label", "button", "q", "abbr", "time", "bdi", "ruby", "rt", "x-own", "T", "menu", "hgroup", "del", "ins",
    "cite", "dfn", "var", "samp", "tt", "font",
];

/// Elements in elements with a word of its own at each place, now and then without the end of one.
fn tree(d: &mut Dice, depth: usize, n: &mut usize, sloppy: bool, out: &mut String) {
    for _ in 0..1 + d.roll(3) {
        if d.roll(3) > 0 || depth == 0 {
            *n += 1;
            out.push_str(&format!(" w{n}w "));
        }
        if depth > 0 {
            let t = TAGS[d.roll(TAGS.len())];
            out.push_str(&format!("<{t}>"));
            tree(d, depth - 1, n, sloppy, out);
            if !sloppy || d.roll(6) > 0 {
                out.push_str(&format!("</{t}>"));
            }
            if d.roll(8) == 0 {
                out.push_str("<br><hr>\n\n");
            }
        }
    }
}

fn missing(text: &str, n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("w{i}w")).filter(|w| text.matches(w.as_str()).count() != 1).collect()
}

#[test]
fn no_word_of_html_is_lost_or_doubled() {
    let more: u64 = std::env::var("EUKLID_MORE_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(4000);
    for seed in 1..=more {
        let (mut d, mut n, mut source) = (Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)), 0, String::new());
        tree(&mut d, 1 + (seed % 5) as usize, &mut n, seed % 2 == 0, &mut source);
        for (what, text) in [("HTML", read(&html::parse(&source))), ("Markdown", read(&markdown::parse(&source)))] {
            let gone = missing(&text, n);
            assert!(gone.is_empty(), "seed {seed}, {what}: {gone:?} not there once\n{source}\n-- read as --\n{text}");
        }
    }
}

#[test]
fn what_looks_like_a_tag_swallows_nothing() {
    for t in ["Object", "object", "template", "noscript", "canvas", "video", "audio", "select", "svg", "script", "style", "title", "textarea", "iframe", "xmp", "plaintext", "noembed", "noframes", "T", "table", "body", "html", "head", "frameset", "math"] {
        for source in [format!("a `Vec` of <{t}> is one\n\n## after\n\nlast"), format!("<{t}>\n\n## after\n\nlast"), format!("- <{t}> x\n- after\n\nlast"), format!("one </{t}> after <{t}> last")] {
            let text = read(&markdown::parse(&source));
            assert!(text.contains("after") && text.contains("last"), "<{t}> in {source:?} gives {text:?}");
        }
    }
}

#[test]
fn a_tag_that_ends_itself_does_not_go_deeper() {
    let source = "<csr-read-only-do-not-edit/>\n\ntext\n\n".repeat(300) + "- a\n  - b\n";
    let v = markdown::parse(&source);
    let Kind::List { items, .. } = &v.last().unwrap().kind else { panic!("{:?}", v.last()) };
    assert!(matches!(items[0].blocks.last().unwrap().kind, Kind::List { .. }), "the list in the list");
}

#[test]
fn sloppy_html_keeps_its_form() {
    let v = html::parse("<ul><li>a</li><ul><li>b</li></ul></ul>");
    let Kind::List { items, .. } = &v[0].kind else { panic!("{v:?}") };
    assert!(items.len() == 1 && matches!(items[0].blocks[1].kind, Kind::List { .. }), "{v:?}");
    let v = html::parse("<table><caption>Name</caption><tr><td><li>a</li><li>b</li></td></tr></table>");
    assert_eq!(read(&v), "Name a b ");
    let Kind::Table(rows) = &v[1].kind else { panic!("{v:?}") };
    let Kind::List { items, .. } = &rows[0][0].blocks[0].kind else { panic!("{v:?}") };
    assert_eq!(items.len(), 2);
    let v = html::parse("<dl><div><dt>a</dt><dt>b</dt><dd>c</dd></div><dt>d</dt></dl>");
    assert_eq!(read(&v), "a b c d ");
    let v = html::parse("<pre>a<br>b</pre>");
    assert!(matches!(&v[0].kind, Kind::Code { text, .. } if text == "a\nb"), "{v:?}");
}
