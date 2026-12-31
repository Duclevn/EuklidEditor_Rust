use super::*;

/// "text:class text:class" of every token, over all lines.
fn lex(id: &str, text: &str) -> Vec<(std::string::String, Class)> {
    let l = lexer(id).unwrap();
    let mut st = State::default();
    let mut toks = vec![];
    let mut out = vec![];
    for line in text.split('\n') {
        st = l.line(st, line.as_bytes(), &mut toks).next;
        let mut at = 0;
        for t in &toks {
            assert!(t.start >= at && t.end > t.start && t.end as usize <= line.len(), "{id}: {line:?} {toks:?}");
            at = t.end;
            out.push((std::string::String::from_utf8_lossy(&line.as_bytes()[t.start as usize..t.end as usize]).into_owned(), t.class));
        }
    }
    out
}

#[track_caller]
fn has(id: &str, text: &str, want: &[(&str, Class)]) {
    let got = lex(id, text);
    for (w, c) in want {
        assert!(got.iter().any(|(t, k)| t == w && k == c), "{id}: no {w:?} as {c:?} in {got:?}");
    }
}

use Class::*;

/// What 1.1.1 leaves plain or takes for something else, and why it has a colour here (docs/PARITY.md). That everything else
/// is as in 1.1.1 is for the samples in `tests/samples` to show (euklid-edit/tests/samples.rs).
#[test]
fn colours_the_original_does_not_have() {
    has("python", "return f'a {x} b'", &[("f'a {", String), ("x", Variable), ("} b'", String)]);
    has("json", "{ \"a:b\": \"see https://x.y \\n\" }", &[("\"a:b\"", Property), ("\"see https://x.y \\n\"", String)]);
    has("javascript", "/** a */ let x = `one ${a + 1}\ntwo`; this.#hidden = 10_000", &[
        ("/** a */", Comment), ("let", Keyword), ("`one ", String), ("1", Number), ("two`", String), ("10_000", Number),
    ]);
    has("csharp", "var t = \"\"\"x\ny\"\"\"; int", &[("\"\"\"x", String), ("y\"\"\"", String), ("int", Keyword)]);
    has("kotlin", "val s = \"\"\"a\n\"b\"\n\"\"\"; val", &[("\"b\"", String), ("val", Keyword)]);
    has("groovy", "def a = \'\'\'x\ny\'\'\'; return", &[("y\'\'\'", String), ("return", Keyword)]);
    has("rust", "let a = c\"x\";", &[("c\"x\"", String)]);
    has("html", "<my-thing odd=1><br/><style>\np { color: red }\n</style>", &[("><br/><style>", Tag), (" color", Property)]);
    has("xml", "<?xml version=\"1.0\"?>\n<!DOCTYPE a>\n<a b=\'1\'><![CDATA[<x>]]></a>", &[("<?", Meta), ("DOCTYPE", Meta), ("CDATA", Meta), ("<x>", String)]);
    has("toml", "[a.b]\nx = \"y\" # c\nz = [1,\n 2]\ns = \"\"\"\n[no]\n\"\"\"\n[c]", &[
        ("[a.b]", Heading), ("x", Property), ("\"y\"", String), ("# c", Comment), ("2", Number), ("[no]", String), ("[c]", Heading),
    ]);
}

#[test]
fn fences_name_their_language() {
    for (tag, id) in [("js", "javascript"), ("rust,ignore", "rust"), ("C++", "cpp"), (" sh ", "shellscript"), ("jsonc", "json")] {
        assert_eq!(lexer_for_tag(tag).map(|l| l.id()), Some(id), "{tag}");
    }
    assert!(lexer_for_tag("mermaid").is_none() && lexer_for_tag("").is_none());
}

/// Every language survives awkward input, and its states stay finite.
#[test]
fn no_panics() {
    let bits = ["\"", "'", "`", "\\", "/", "*", "#", "{", "}", "<", ">", "[", "]", "=", "-", ":", "$", "@", "%", "!", "|", "&", "(", ")", " ", "a", "é", "漢", "0", ".", "\t", "\n", "\u{1F600}", "'''", "\"\"\"", "<<EOF", "R\"", "r#\"", "```", "<script>", "<?php"];
    let mut x = 12345u32;
    for id in IDS {
        for _ in 0..300 {
            let mut t = std::string::String::new();
            for _ in 0..40 {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                t.push_str(bits[(x >> 16) as usize % bits.len()]);
            }
            lex(id, &t);
        }
    }
}

#[test]
fn speed() {
    let line = b"    const value = compute(index, \"some text\", 42) + other.field; // note";
    let l = lexer("javascript").unwrap();
    let mut v = vec![];
    let t = std::time::Instant::now();
    for _ in 0..100_000 {
        l.line(State::default(), line, &mut v);
    }
    println!("{:.0} MB/s", (line.len() * 100_000) as f64 / 1e6 / t.elapsed().as_secs_f64());
}
