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

#[test]
fn c_family() {
    has("cpp", "#include <a.h>\nint x = 0xFF; // hi\n/* a\nb */ return \"s\\\"t\"; 'c'", &[
        ("#include <a.h>", Meta), ("int", Keyword), ("0xFF", Number), ("// hi", Comment), ("/* a", Comment), ("b */", Comment),
        ("return", Keyword), ("\"s\\\"t\"", String), ("'c'", String),
    ]);
    has("cpp", "auto s = R\"x(a\n)\" b\n)x\"; int", &[("R\"x(a", String), (")\" b", String), (")x\"", String), ("int", Keyword)]);
    has("javascript", "const r = /a[/]b/g; x = a / b;\nlet t = `one\ntwo`; let", &[("/a[/]b/g", String), ("two`", String), ("let", Keyword)]);
    has("rust", "fn f<'a>(x: &'a str) { println!(\"{}\", 'x'); let r = r#\"a\"b\"#; /* a /* b */ c */ }", &[
        ("fn", Keyword), ("'a", Type), ("println!", Meta), ("'x'", String), ("r#\"a\"b\"#", String), ("/* a /* b */ c */", Comment),
    ]);
    has("csharp", "var s = @\"a\\\"; var t = \"\"\"x\ny\"\"\"; int", &[("@\"a\\\"", String), ("y\"\"\"", String), ("int", Keyword)]);
}

#[test]
fn scripts() {
    has("python", "@dec\ndef foo(x):  # c\n    \"\"\"doc\n    end\"\"\"\n    return f'{x}'\nclass Bar: pass", &[
        ("foo", Function), ("def", Keyword), ("# c", Comment), ("\"\"\"doc", String), ("    end\"\"\"", String), ("Bar", Type), ("f'{x}'", String),
    ]);
    has("shellscript", "echo \"a $HOME ${x:-1}\" # c\ncat <<EOF\nif\nEOF\nif true; then", &[
        ("$HOME", Variable), ("${x:-1}", Variable), ("# c", Comment), ("<<EOF", String), ("if", String), ("EOF", String), ("if", Keyword),
    ]);
    has("powershell", "$x = Get-ChildItem -Path 'a' <# b\n c #> if ($x -eq 1) { }", &[("$x", Variable), ("-eq", Operator), (" c #>", Comment), ("if", Keyword)]);
    has("lua", "--[[ a\nb ]] local s = [==[ x ]] ]==] -- c", &[("--[[ a", Comment), ("local", Keyword), ("[==[ x ]] ]==]", String), ("-- c", Comment)]);
    has("sql", "SELECT 'it''s' FROM t -- c", &[("SELECT", Keyword), ("'it''s'", String), ("-- c", Comment)]);
}

#[test]
fn markup_and_data() {
    has("html", "<!DOCTYPE html>\n<div class=\"a\">&amp;<!-- c\n--></div><script>let a = 1;</script><style>p { color: red }</style>", &[
        ("<div", Tag), ("class", Attribute), ("\"a\"", String), ("&amp;", Link), ("-->", Comment), ("let", Keyword), ("1", Number), ("color", Property), ("red", Constant),
    ]);
    has("php", "<p><?php $a = \"x\"; echo $a; ?></p>", &[("<?php", Meta), ("echo", Keyword), ("?>", Meta), ("</p>", Tag)]);
    has("xml", "<?xml version=\"1.0\"?>\n<a b='1'><![CDATA[<x>]]></a>", &[("<a", Tag), ("b", Attribute), ("<![CDATA[<x>]]>", String), ("</a>", Tag)]);
    has("json", "{ \"a\": [1.5e3, true, \"b\"], // c\n x }", &[("\"a\"", Property), ("1.5e3", Number), ("true", Boolean), ("\"b\"", String), ("// c", Comment), ("x", Error)]);
    has("yaml", "a: 1\nb: |\n  text: x\n\nc: \"q # r\" # n\n- d: yes\ne: { f: 1 }\ng: *h\n# i", &[("a", Property), ("1", Number), ("  text: x", String), ("# n", Comment), ("- d", Property), ("yes", Keyword), ("e", Property), ("*h", Link), ("# i", Comment)]);
    has("css", "a.b:hover { color: #fff; margin: -1px } /* c */ @media x { }", &[("a", Tag), (".b:hover", Type), ("margin", Property), ("color", Property), ("#fff", Constant), ("/* c */", Comment), ("@media", Meta)]);
    has("toml", "[a.b]\nx = \"y\" # c\nz = [1,\n 2]\n[c]", &[("[a.b]", Heading), ("x", Property), ("\"y\"", String), ("# c", Comment), ("2", Number), ("[c]", Heading)]);
    has("ini", "; c\n[s]\nk=v", &[("; c", Comment), ("[s]", Heading), ("k", Property)]);
}

#[test]
fn markdown_and_fences() {
    has("markdown", "---\ntitle: x\n---\n# Hi\n- a **b** `c` [d](e)\n```js\nlet x = 1; /* a\nlet */\n```\n> q\n---", &[
        ("title: x", Meta), ("#", Heading), ("**b**", Keyword), ("`c`", String), ("[d](e)", Link), ("let x = 1; /* a", String), ("let */", String), ("---", Operator),
    ]);
}

#[test]
fn folds() {
    let net = |id: &str, t: &str| {
        let l = lexer(id).unwrap();
        let mut st = State::default();
        let mut v = vec![];
        t.split('\n').map(|x| { let i = l.line(st, x.as_bytes(), &mut v); st = i.next; i.fold }).collect::<Vec<_>>()
    };
    assert_eq!(net("cpp", "#if A\nint f() {\n // {\n \"{\";\n}\n#endif"), [1, 1, 0, 0, -1, -1]);
    assert_eq!(net("html", "<div>\n<br>\n<p>a</p>\n</div>"), [1, 0, 0, -1]);
    assert_eq!(net("json", "{\"a\": [\n1]}"), [2, -2]);
    assert_eq!(net("markdown", "# a\nx\n### b"), [1, 0, 3]);
}

/// Every language survives awkward input, and its states stay finite.
#[test]
fn no_panics() {
    let ids = ["assembly", "batch", "csharp", "cpp", "cmake", "coffeescript", "css", "d", "dart", "diff", "dockerfile", "fortran", "fortran77", "go", "groovy", "html", "ini", "java", "javascript", "json", "kotlin", "less", "lua", "makefile", "markdown", "pascal", "perl", "php", "po", "powershell", "properties", "python", "ruby", "rust", "scala", "scss", "shellscript", "sql", "svg", "swift", "tcl", "tex", "toml", "typescript", "verilog", "vhdl", "xml", "yaml"];
    let bits = ["\"", "'", "`", "\\", "/", "*", "#", "{", "}", "<", ">", "[", "]", "=", "-", ":", "$", "@", "%", "!", "|", "&", "(", ")", " ", "a", "é", "漢", "0", ".", "\t", "\n", "\u{1F600}", "'''", "\"\"\"", "<<EOF", "R\"", "r#\"", "```", "<script>", "<?php"];
    let mut x = 12345u32;
    for id in ids {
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
