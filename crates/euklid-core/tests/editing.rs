//! What 1.1.1 checks of closing brackets, its Markdown editing, text tools, Go Back, guessed indentation, formatting and the
//! comparison of lines (tests/test_auto_close.cpp, test_markdown_edit.cpp, test_text_tools.cpp, test_navigation_history.cpp,
//! test_indentation_guess.cpp, test_formatting.cpp and test_line_diff.cpp).
use euklid_core::auto_close::{self, closer_for, decide, handles, is_empty_pair};
use euklid_core::diff;
use euklid_core::encoding::{Format, Kind as Encoding};
use euklid_core::formatting::{self, format, kind_of};
use euklid_core::indentation::guess;
use euklid_core::markdown_edit::{display_width, ends_inside_fence, enter_at, format_table, shift_heading, toggle_task, Enter};
use euklid_core::navigation::{History, Location};
use euklid_core::text_tools::{convert, convert_all, Kind};
use std::time::{Duration, Instant};

/// Not a measure: only what no machine should need.
fn quick<R>(limit_ms: u64, f: impl FnOnce() -> R) -> R {
    let t = Instant::now();
    let r = f();
    assert!(t.elapsed() < Duration::from_millis(limit_ms), "{:?}", t.elapsed());
    r
}

#[test]
fn closing_brackets() {
    use auto_close::Action::{self, *};
    let is = |typed: char, before: &str, after: &str, selected: bool, want: Action| {
        assert_eq!(decide(typed, before.chars().last(), after.chars().next(), selected), want, "{typed} between {before:?} and {after:?}");
    };
    for (typed, before, after) in [('(', "", ""), ('(', " ", "\n"), ('{', "x", " "), ('[', "x", "\t"), ('(', "f", ")"), ('(', "f", ","), ('(', "f", ";"), ('"', " ", ""), ('"', "(", ")"), ('\'', "", ""), ('`', "\n", "\n")] {
        is(typed, before, after, false, InsertPair);
    }
    for (typed, before, after) in [
        ('(', "f", "x"),
        ('[', " ", "9"),
        ('{', " ", "\""),
        ('(', " ", "é"),
        ('\'', "n", "t"),
        ('"', "a", ""),
        ('"', "5", ""),
        ('"', "_", ""),
        ('"', "é", ""),
        ('"', "\\", ""),
        ('"', " ", "x"),
        ('"', "\"", ""),
        (')', "(", "]"),
        (')', "x", ""),
        ('a', "", ""),
        ('<', "", ""),
    ] {
        is(typed, before, after, false, None);
    }
    for (typed, before, after) in [('(', "f", "x"), ('{', "", ""), ('"', "a", ""), ('`', "a", "b")] {
        is(typed, before, after, true, Wrap);
    }
    is(')', "x", ")", true, None);
    for (typed, before, after) in [('"', "\"", "\""), ('\'', "a", "'"), (')', "(", ")"), (']', "x", "]"), ('}', "x", "}")] {
        is(typed, before, after, false, StepOver);
    }
    assert!("([{)]}\"'`".chars().all(handles) && !"<a ".chars().any(handles));
    for (a, b) in [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\''), ('`', '`')] {
        assert!(closer_for(a) == Some(b) && is_empty_pair(Some(a), Some(b)));
    }
    assert!(closer_for('a').is_none() && closer_for(')').is_none());
    assert!(![(Some('('), Some(']')), (Some('a'), Some('a')), (Option::None, Option::None), (Some(')'), Some('('))].iter().any(|p| is_empty_pair(p.0, p.1)));
}

#[test]
fn enter_in_markdown() {
    for (line, next) in [
        ("- one", "- "),
        ("  * nested", "  * "),
        ("+ plus", "+ "),
        ("-   wide gap", "-   "),
        ("1. one", "2. "),
        ("9) nine", "10) "),
        ("  3. nested", "  4. "),
        ("- [ ] todo", "- [ ] "),
        ("- [x] done", "- [ ] "),
        ("- [X] DONE", "- [ ] "),
        ("1. [x] numbered task", "2. [ ] "),
        ("> quote", "> "),
        (">tight", "> "),
        ("> > deep", "> > "),
        ("> - item in a quote", "> - "),
        ("- [link](x)", "- "),
    ] {
        assert_eq!(enter_at(line, false), Enter::Continue(next.into()), "{line:?}");
    }
    for line in ["- ", "  - ", "3. ", "- [ ] ", "> ", ">"] {
        assert_eq!(enter_at(line, false), Enter::EndList, "{line:?}");
    }
    for line in ["---", "* * *", "***", "# Heading", "plain text", "", "-item", "2024-01-01"] {
        assert_eq!(enter_at(line, false), Enter::None, "{line:?}");
    }
    assert_eq!(enter_at("- in a fence", true), Enter::None);
    for (text, inside) in [("```js\ncode", true), ("```\ncode\n```\n", false), ("~~~\n```\n", true), ("````\n```\n", true), ("``` a`b\ntext", false), ("text\n- item\n", false), ("", false), ("    ```\ncode", false)] {
        assert_eq!(ends_inside_fence(text), inside, "{text:?}");
    }
}

#[test]
fn tasks_and_headings() {
    for (line, then) in [
        ("- [ ] a", "- [x] a"),
        ("- [x] a", "- [ ] a"),
        ("- [X] a", "- [ ] a"),
        ("1. [ ] n", "1. [x] n"),
        ("- a", "- [ ] a"),
        ("  * a", "  * [ ] a"),
        ("3. a", "3. [ ] a"),
        ("text", "- [ ] text"),
        ("  text", "  - [ ] text"),
        ("> - a", "> - [ ] a"),
        ("", ""),
        ("   ", "   "),
        ("# Title", "# Title"),
        ("---", "---"),
        ("- [ ]", "- [x]"),
    ] {
        assert_eq!(toggle_task(line), then, "{line:?}");
    }
    assert_eq!(toggle_task(&toggle_task("- a")), "- [x] a");
    for (line, up, down) in [
        ("## T", "# T", "### T"),
        ("# T", "# T", "## T"),
        ("###### T", "##### T", "###### T"),
        ("#nospace", "#nospace", "#nospace"),
        ("  ## T", "  # T", "  ### T"),
        ("##", "#", "###"),
        ("## T ##", "# T ##", "### T ##"),
        ("text", "text", "text"),
        ("    ## T", "    ## T", "    ## T"),
    ] {
        assert_eq!((shift_heading(line, -1).as_str(), shift_heading(line, 1).as_str()), (up, down), "{line:?}");
    }
}

#[test]
fn tables() {
    for (t, w) in [("abc", 3), ("", 0), ("日本", 4), ("e\u{301}", 1), ("é", 1), ("😀", 2), ("a\u{200d}b", 2), ("한글", 4)] {
        assert_eq!(display_width(t), w, "{t}");
    }
    let of = |lines: &[&str], at: usize| format_table(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(), at);
    let made = |lines: &[&str], at: usize| of(lines, at).unwrap().lines;
    let t = of(&["| a | b |", "|---|:-:|", "| long cell | x |"], 2).unwrap();
    assert_eq!((t.first, t.last), (0, 2));
    assert_eq!(t.lines, ["| a         |  b  |", "| --------- | :-: |", "| long cell |  x  |"]);
    assert_eq!(made(&["a|b", "---:|:---", "1|2"], 0), ["|   a | b   |", "| --: | :-- |", "|   1 | 2   |"]);
    assert_eq!(made(&["|名前|x|", "|--|--|", "|日本語|yy|"], 1), ["| 名前   | x   |", "| ------ | --- |", "| 日本語 | yy  |"]);
    assert_eq!(made(&["  | a |", "  |---|", "  | b |"], 0), ["  | a   |", "  | --- |", "  | b   |"]);
    assert_eq!(made(&["| a | b |", "|---|---|", "| 1 |"], 0), ["| a   | b   |", "| --- | --- |", "| 1   |     |"]);
    assert!(!of(&["| a |", "|---|", "| 1 | 2 |"], 0).unwrap_err().is_empty(), "too many cells: it says so");
    assert_eq!(of(&["hello", "world"], 0), Err(String::new()));
    assert!(of(&["a | b", "no delimiter"], 0).is_err() && of(&["| a |", "", "|---|"], 0).is_err());
    assert!(of(&[], 0).is_err() && of(&["| a |"], 5).is_err());
    let lines = ["x | y", "| a |", "|---|", "| b |"];
    assert!(of(&lines, 0).is_err());
    let t = of(&lines, 3).unwrap();
    assert_eq!((t.first, t.last), (1, 3));
    assert_eq!(made(&["| a\\|b | c |", "|---|---|", "| 1 | 2 |"], 0), ["| a\\|b | c   |", "| ---- | --- |", "| 1    | 2   |"]);
    let once = made(&["| a | b |", "|---|---|", "| 1 | 2 |"], 0);
    assert_eq!(format_table(&once, 0).unwrap().lines, once);
}

#[test]
fn base64_and_addresses() {
    let ok = |k: Kind, a: &str, b: &str| assert_eq!(convert(k, a).as_deref(), Ok(b), "{a}");
    for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy"), ("é", "w6k="), ("😀", "8J+YgA==")] {
        ok(Kind::Base64Encode, a, b);
        ok(Kind::Base64Decode, b, a);
    }
    for (a, b) in [("Zg", "f"), ("Zm8", "fo"), ("Zm 9v\r\nYmFy\t", "foobar"), ("8J-YgA", "😀")] {
        ok(Kind::Base64Decode, a, b);
    }
    for bad in ["Zm9v!", "Z", "Zg=x", "Z===", "/w==", "é"] {
        assert!(!convert(Kind::Base64Decode, bad).unwrap_err().is_empty(), "{bad}");
    }
    for (a, b) in [("", ""), ("AZaz09-._~", "AZaz09-._~"), ("a b", "a%20b"), ("a+b/c?d=e&f", "a%2Bb%2Fc%3Fd%3De%26f"), ("é", "%C3%A9"), ("😀", "%F0%9F%98%80")] {
        ok(Kind::UrlEncode, a, b);
    }
    for (a, b) in [("a%20b+c", "a b+c"), ("%c3%a9%F0%9F%98%80", "é😀"), ("café %41", "café A"), ("😀%21", "😀!")] {
        ok(Kind::UrlDecode, a, b);
    }
    for bad in ["%", "%4", "%zz", "%FF", "%C3"] {
        assert!(convert(Kind::UrlDecode, bad).is_err(), "{bad}");
    }
    let big = "Hello, Wörld! 😀 你好 =/+?".repeat(40_000);
    quick(5000, || {
        ok(Kind::Base64Decode, &convert(Kind::Base64Encode, &big).unwrap(), &big);
        ok(Kind::UrlDecode, &convert(Kind::UrlEncode, &big).unwrap(), &big);
    });
    // All of them or none.
    let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(convert_all(Kind::Base64Decode, &list(&["Zm9v", "YmFy"])), Ok(list(&["foo", "bar"])));
    let (bad, why) = convert_all(Kind::Base64Decode, &list(&["Zm9v", "!!", "YmFy", "?"])).unwrap_err();
    assert!(bad == 2 && !why.is_empty());
    assert!(convert_all(Kind::UrlDecode, &list(&["a", "%"])).is_err());
    assert_eq!(Kind::UrlDecode.label(), "URL Decode");
}

#[test]
fn back_and_forward() {
    let at = |document: u64, line: usize| Location { document, line, column: 0 };
    let mut h = History::default();
    h.note_move(at(1, 0), at(1, 50));
    assert_eq!(h.go_back(at(1, 50)), Some(at(1, 0)));
    assert_eq!(h.go_forward(at(1, 0)), Some(at(1, 50)));
    assert!(!h.can_go_forward() && h.can_go_back());

    let mut h = History::default();
    h.note_move(at(1, 0), at(1, 5));
    assert_eq!(h.go_back(at(1, 5)), None);

    let mut h = History::default();
    h.note_move(at(1, 0), at(1, 50));
    h.note_move(at(1, 50), at(1, 100));
    assert_eq!((h.go_back(at(1, 100)), h.go_back(at(1, 50)), h.go_forward(at(1, 0))), (Some(at(1, 50)), Some(at(1, 0)), Some(at(1, 50))));
    h.note_move(at(1, 50), at(1, 200));
    assert!(!h.can_go_forward());
    assert_eq!(h.go_back(at(1, 200)), Some(at(1, 50)));

    let mut h = History::default();
    h.note_move(at(1, 3), at(2, 3));
    assert_eq!(h.go_back(at(2, 3)), Some(at(1, 3)));

    let mut h = History::default();
    h.note_move(at(1, 0), at(2, 0));
    h.note_move(at(2, 0), at(1, 100));
    h.remove_document(2);
    assert_eq!(h.go_back(at(1, 100)), Some(at(1, 0)));
    assert!(!h.can_go_back());

    let mut h = History::default();
    h.note_move(at(1, 0), at(1, 50));
    assert_eq!(h.go_back(at(1, 3)), None);

    let mut h = History::new(10, 3);
    for i in 0..5 {
        h.note_move(at(1, i * 100), at(1, i * 100 + 100));
    }
    let (mut now, mut steps) = (at(1, 500), 0);
    while let Some(to) = h.go_back(now) {
        (now, steps) = (to, steps + 1);
    }
    assert_eq!((steps, now), (3, at(1, 200)));
}

#[test]
fn indentation_of_a_file() {
    let spaces = |t: &str, width: usize| {
        let g = guess(t.as_bytes());
        assert!(g.confident && !g.tabs && g.width == width, "{width}: {g:?} of {t:?}");
    };
    let unsure = |t: &str| assert!(!guess(t.as_bytes()).confident, "{t:?}");
    spaces("int main() {\n    int a = 1;\n    if (a) {\n        a = 2;\n    }\n    return a;\n}\n", 4);
    spaces("{\n  \"a\": 1,\n  \"b\": {\n    \"c\": 2\n  }\n}\n", 2);
    spaces("a:\n  b:\n    c: 1\n    d: 2\n  e: 3\nf: 4\n", 2);
    spaces("def f():\n        x = 1\n        if x:\n                y = 2\n        return x\n", 8);
    spaces("a\n   b\n   c\n      d\n   e\n", 3);
    spaces("- a\n  - b\n    - c\n  - d\n- e\n", 2);
    unsure("if (x) {\r\n    y();\r\n    z();\r\n}\r\n");
    spaces("if (x) {\r\n    y();\r\n    z();\r\n    w();\r\n}\r\n", 4);
    spaces("a\rb\r    c\r    d\r    e\r", 4);
    let tabs = guess(b"a {\n\tb;\n\tc {\n\t\td;\n\t}\n}\n");
    assert!(tabs.confident && tabs.tabs && tabs.width == 0);
    unsure("a {\n\tb;\n\tc;\n}\n");
    assert!(guess(b"a {\n\tb;\n\tc;\n\td;\n    e;\n    f;\n}\n").tabs);
    spaces("a {\n    b;\n    c;\n    d;\n    e;\n\tf;\n}\n", 4);
    spaces("/*\n * one\n * two\n */\nint f() {\n    a;\n    b;\n    c;\n}\n", 4);
    spaces("f(a,\n  b,\n  c);\nint g() {\n    x;\n    y;\n    z;\n    w;\n}\n", 4);
    for t in ["", "no indentation\nat all\nhere\n", "a\n\n\n\n", "   \n\t\n  \n", "a\n b\n c\n d\n"] {
        unsure(t);
    }
    assert_eq!(guess(b"a\n    b\n    c\n    d\n").indented_lines, 3);
    spaces("a\n    b\na\n    c\na\n  d\na\n  e\n", 4);
    spaces("a\n    b\n  c\n    d\n  e\n    f\n", 2);
    let g = quick(200, || guess("  two\n".repeat(400_000).as_bytes()));
    assert!(g.confident && g.width == 2 && g.indented_lines <= 4000);
    unsure(&" ".repeat(4 << 20));
    unsure(&("x".repeat(600 * 1024) + "\n    a\n    b\n    c\n"));
}

fn bare(t: &str) -> String {
    t.chars().filter(|c| !" \t\r\n".contains(*c)).collect()
}
#[track_caller]
fn formats(kind: formatting::Kind, indent: &str, eol: &str, text: &str, want: &str) {
    let got = format(kind, text, indent, eol);
    assert_eq!(got.as_deref(), Ok(want));
    assert_eq!(format(kind, want, indent, eol).as_deref(), Ok(want), "a second time changes nothing");
    assert_eq!(bare(want), bare(text));
}
#[track_caller]
fn stops(kind: formatting::Kind, text: &str, message: &str, line: usize, column: usize) {
    let p = format(kind, text, "  ", "\n").unwrap_err();
    let before = &text[..p.at.unwrap()];
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    assert_eq!((p.message.as_str(), before.matches('\n').count() + 1, before[start..].chars().count() + 1), (message, line, column), "{text}");
}

#[test]
fn json() {
    let k = formatting::Kind::Json;
    let two = |a: &str, b: &str| formats(k, "  ", "\n", a, b);
    two(
        r#"{"b":1,"a":[1,2,{"x":null}],"e":{},"f":[]}"#,
        "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2,\n    {\n      \"x\": null\n    }\n  ],\n  \"e\": {},\n  \"f\": []\n}",
    );
    two("[1,2]\n", "[\n  1,\n  2\n]\n");
    two("[1,2]", "[\n  1,\n  2\n]");
    two("[1,2]\n\n\n", "[\n  1,\n  2\n]\n");
    formats(k, "\t", "\n", "[1,2]", "[\n\t1,\n\t2\n]");
    formats(k, "    ", "\r\n", "{\"a\":[1]}\r\n", "{\r\n    \"a\": [\r\n        1\r\n    ]\r\n}\r\n");
    two(
        "[1.0, 1E+5, -0, 0.10, 1e-7, \"\\u00e9\\n\\/\", \"é☃\", true, false, null]",
        "[\n  1.0,\n  1E+5,\n  -0,\n  0.10,\n  1e-7,\n  \"\\u00e9\\n\\/\",\n  \"é☃\",\n  true,\n  false,\n  null\n]",
    );
    two("{\"a\"  :   \"x   y\"  ,\"b\":[ ]}", "{\n  \"a\": \"x   y\",\n  \"b\": []\n}");
    two(
        "{ // lead\n\"a\":1, // trailing\n/* own */\n\"b\": /*inline*/ 2,}\n",
        "{ // lead\n  \"a\": 1, // trailing\n  /* own */\n  \"b\": /*inline*/ 2,\n}\n",
    );
    two("// header\n[1,\n// before two\n2]\n", "// header\n[\n  1,\n  // before two\n  2\n]\n");
    two("[1 // a\n,2]", "[\n  1 // a\n  ,\n  2\n]");
    two("{\"a\":/* multi\n   line */1}", "{\n  \"a\": /* multi\n   line */ 1\n}");
    two("[[],[[]],{\"a\":{}}]", "[\n  [],\n  [\n    []\n  ],\n  {\n    \"a\": {}\n  }\n]");
    two("[\n  { }\n]", "[\n  {}\n]");
    two("\"just a string\"", "\"just a string\"");
    for same in ["  \n \t\n", "", "// nothing\n/* here */\n"] {
        assert_eq!(format(k, same, "  ", "\n").as_deref(), Ok(same));
    }
    for (text, message, line, column) in [
        ("{\"a\":1 \"b\":2}", "Expected ',' or '}'", 1, 8),
        ("{\n  \"a\": 1\n  \"b\": 2\n}", "Expected ',' or '}'", 3, 3),
        ("{\"a\" 1}", "Expected ':'", 1, 6),
        ("[1,,2]", "Unexpected ','", 1, 4),
        ("[,1]", "Unexpected ','", 1, 2),
        ("{\"a\":}", "Expected a value", 1, 6),
        ("[1 2]", "Expected ',' or ']'", 1, 4),
        ("{\"a\":tru}", "Invalid value 'tru'", 1, 6),
        ("{\"a\":01}", "Invalid value '01'", 1, 6),
        ("{\"a\":1.}", "Invalid value '1.'", 1, 6),
        ("{a:1}", "Expected a string key or '}'", 1, 2),
        ("{\"a\":'x'}", "Unexpected character", 1, 6),
        ("[\"a\nb\"]", "Unterminated string", 1, 2),
        ("[\"\\x\"]", "Invalid escape sequence", 1, 4),
        ("[\"\\u12G4\"]", "Invalid escape sequence", 1, 7),
        ("{\"a\":1}}", "Unexpected '}'", 1, 8),
        ("{\"a\":1] ", "Expected '}'", 1, 7),
        ("{\"a\":[1,2}", "Expected ']'", 1, 10),
        ("{\"a\":1", "Unclosed '{'", 1, 7),
        ("{} {}", "Unexpected content after the end of the JSON value", 1, 4),
        ("[1] x", "Unexpected content after the end of the JSON value", 1, 5),
        ("/* open", "Unterminated comment", 1, 1),
        ("[1] /", "Unexpected character", 1, 5),
        ("{\"é\":1,\n\"b\" ?}", "Unexpected character", 2, 5),
    ] {
        stops(k, text, message, line, column);
    }
}

#[test]
fn xml() {
    let k = formatting::Kind::Xml;
    let two = |a: &str, b: &str| formats(k, "  ", "\n", a, b);
    two(
        "<?xml version=\"1.0\"?><root xmlns:x=\"urn:x\"><x:a id=\"1\"><b>t</b><c/></x:a><d></d></root>\n",
        "<?xml version=\"1.0\"?>\n<root xmlns:x=\"urn:x\">\n  <x:a id=\"1\">\n    <b>t</b>\n    <c/>\n  </x:a>\n  <d></d>\n</root>\n",
    );
    two("<doc><p>Hello <b>bold</b>  world</p><q/></doc>", "<doc>\n  <p>Hello <b>bold</b>  world</p>\n  <q/>\n</doc>");
    two("<a><pre xml:space=\"preserve\">  <x/>\n  y</pre><b/></a>", "<a>\n  <pre xml:space=\"preserve\">  <x/>\n  y</pre>\n  <b/>\n</a>");
    two(
        "<!DOCTYPE html [<!ENTITY e \"v>\">]><r><!--c--><?pi x?><t><![CDATA[<raw> & stuff]]></t></r>",
        "<!DOCTYPE html [<!ENTITY e \"v>\">]>\n<r>\n  <!--c-->\n  <?pi x?>\n  <t><![CDATA[<raw> & stuff]]></t>\n</r>",
    );
    two("<r a=\"1\"\n   b='2 > 3'>\n<t>a &amp; b &#x41; &lt;</t>\n</r>", "<r a=\"1\"\n   b='2 > 3'>\n  <t>a &amp; b &#x41; &lt;</t>\n</r>");
    two("<r>\r\n<a>1</a>\r\n</r>\r\n", "<r>\n  <a>1</a>\n</r>\n");
    two("<r><a>\n  </a><b> x </b></r>", "<r>\n  <a>\n  </a>\n  <b> x </b>\n</r>");
    two("<!-- top -->\n<r/>\n<!-- after -->", "<!-- top -->\n<r/>\n<!-- after -->");
    two("<r><!-- only a comment --></r>", "<r>\n  <!-- only a comment -->\n</r>");
    assert_eq!(format(k, "<a><b/></a>", "\t", "\r\n").as_deref(), Ok("<a>\r\n\t<b/>\r\n</a>"));
    for same in ["", "  \n"] {
        assert_eq!(format(k, same, "  ", "\n").as_deref(), Ok(same));
    }
    for (text, message, line, column) in [
        ("<a><b></a>", "Expected </b> but found </a>", 1, 7),
        ("<a>\n<b>", "Unclosed element <b>", 2, 1),
        ("<a/>text", "Text outside the root element", 1, 5),
        ("<a/><b/>", "Only one root element is allowed", 1, 5),
        ("<a><!-- c </a>", "Unterminated comment", 1, 4),
        ("<a x=\"1></a>", "Unterminated attribute value", 1, 6),
        ("<a><</a>", "Expected an element name", 1, 5),
        ("</a>", "Unexpected closing tag </a>", 1, 1),
        ("<a><![CDATA[x</a>", "Unterminated CDATA section", 1, 4),
        ("<a x=\"1\" <b/>", "Unterminated tag", 1, 1),
    ] {
        stops(k, text, message, line, column);
    }
}

#[test]
fn large_and_deep_documents() {
    use formatting::Kind::*;
    assert!(["json", "jsonc"].iter().all(|l| kind_of(l) == Some(Json)) && ["xml", "svg"].iter().all(|l| kind_of(l) == Some(Xml)));
    assert!(["cpp", "html", ""].iter().all(|l| kind_of(l).is_none()));
    let deep = |a: &str, mid: &str, b: &str, n: usize| a.repeat(n) + mid + &b.repeat(n);
    for (kind, text, indent) in [
        (Json, deep("[", "1", "]", 500), "    "),
        (Json, deep("{\"k\":", "null", "}", 500), "    "),
        (Json, deep("[", "", "]", 100_000), ""),
        (Xml, deep("<a>", "<b/>", "</a>", 500), "  "),
        (Xml, deep("<a>", "<b/>", "</a>", 100_000), ""),
    ] {
        let once = quick(10_000, || format(kind, &text, indent, "\n").unwrap());
        assert!(format(kind, &once, indent, "\n").unwrap() == once && bare(&once) == bare(&text));
    }
    let said = |r: Result<String, formatting::Problem>, what: &str| assert!(r.unwrap_err().message.contains(what), "{what}");
    said(format(Json, &deep("[", "", "]", 8000), "    ", "\n"), "too large");
    said(format(Xml, &deep("<a>", "<b/>", "</a>", 8000), "    ", "\n"), "too large");
    said(format(Json, &"[".repeat(8000), "    ", "\n"), "Unclosed");
    said(format(Json, &" ".repeat(formatting::MAX_BYTES + 1), "  ", "\n"), "16 MiB");
    let numbers = format!("[{}1]", "1,".repeat(formatting::MAX_BYTES / 2 - 2));
    assert!(format(Json, &numbers, "    ", "\r\n").unwrap().len() > numbers.len() * 3);
}

/// How many lines the longest common part has: the best there can be.
fn common(a: &[&str], b: &[&str]) -> usize {
    let mut t = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..a.len() {
        for j in 0..b.len() {
            t[i + 1][j + 1] = if a[i] == b[j] { t[i][j] + 1 } else { t[i][j + 1].max(t[i + 1][j]) };
        }
    }
    t[a.len()][b.len()]
}
fn equal(d: &diff::Difference) -> usize {
    d.blocks.iter().filter(|b| b.kind == diff::Kind::Equal).map(|b| b.left.len()).sum()
}
/// The blocks go through both texts from the first line to the last, and what is said to be equal is.
fn sound(d: &diff::Difference, a: &[&str], b: &[&str]) {
    let (mut l, mut r) = (0, 0);
    for k in &d.blocks {
        assert_eq!((k.left.start, k.right.start), (l, r));
        assert!(k.left.len() + k.right.len() > 0);
        assert!(k.kind != diff::Kind::Equal || a[k.left.clone()] == b[k.right.clone()]);
        (l, r) = (k.left.end, k.right.end);
    }
    assert_eq!((l, r), (a.len(), b.len()));
}

#[test]
fn comparing_lines() {
    use diff::Kind::*;
    let compare = |a: &[&str], b: &[&str]| diff::compare(a, b, false, None).unwrap();
    assert!(diff::split_lines("").is_empty());
    assert_eq!(diff::split_lines("a\nb\n"), ["a", "b"]);
    assert_eq!(diff::split_lines("a\r\nb\rc\nd"), ["a", "b", "c", "d"]);
    assert_eq!(diff::split_lines("a\n\nb"), ["a", "", "b"]);
    assert_eq!(["a\r\nb\r\n", "a\nb\r\n", "abc"].map(diff::line_ending_name), ["CRLF", "Mixed", "None"]);
    let (plain, marked) = (Format::new(Encoding::Utf8, false), Format::new(Encoding::Utf8, true));
    assert_eq!(diff::other_differences("a\nb\n", plain, "a\nb\n", plain), "");
    assert_eq!(diff::other_differences("a\r\nb\r\n", plain, "a\nb\n", plain), "line endings (CRLF vs LF)");
    assert_eq!(diff::other_differences("a\n", plain, "a\n", marked), "encoding (UTF-8 vs UTF-8 BOM)");
    assert!(diff::other_differences("a\nb\n", plain, "a\nb", plain).contains("only the left has one"));

    let t = ["one", "two", "three"];
    let kinds = |d: &diff::Difference| (d.count, d.removed, d.added, d.blocks.iter().map(|b| b.kind).collect::<Vec<_>>());
    assert_eq!(kinds(&compare(&t, &t)), (0, 0, 0, vec![Equal]));
    assert_eq!(kinds(&compare(&[], &[])), (0, 0, 0, vec![]));
    assert_eq!(kinds(&compare(&[], &t)), (1, 0, 3, vec![Added]));
    assert_eq!(kinds(&compare(&t, &[])), (1, 3, 0, vec![Removed]));
    let d = compare(&["a", "b", "c"], &["a", "X", "c"]);
    assert_eq!((d.count, &d.blocks[1]), (1, &diff::Block { kind: Changed, left: 1..2, right: 1..2 }));
    let d = compare(&["a", "c"], &["a", "b", "c"]);
    assert!(d.count == 1 && d.blocks[1].kind == Added && d.blocks[1].right.start == 1);
    assert_eq!(kinds(&compare(&["a", "b"], &["x", "y", "z"])), (1, 2, 3, vec![Changed]));
    let (a, b) = (["head", "m1", "m2", "mid", "tail"], ["head", "mid", "m1", "m2", "tail"]);
    let d = compare(&a, &b);
    sound(&d, &a, &b);
    assert!(d.count == 2 && equal(&d) == common(&a, &b));
    assert_eq!(compare(&["a  ", "b"], &["a", "b\t"]).count, 1);
    assert_eq!(diff::compare(&["a  ", "b"], &["a", "b\t"], true, None).unwrap().count, 0);
    assert_eq!(diff::compare(&[" a"], &["a"], true, None).unwrap().count, 1);

    let mut seed = 12345u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        seed / 65536 % n
    };
    let words = ["0", "1", "2", "3", "4", "5", "6", "7"];
    for round in 0..2000 {
        let text = |next: &mut dyn FnMut(u32) -> u32| (0..next(30)).map(|_| words[next(2 + round % 6) as usize]).collect::<Vec<_>>();
        let (a, b) = (text(&mut next), text(&mut next));
        let d = compare(&a, &b);
        sound(&d, &a, &b);
        assert_eq!(equal(&d), common(&a, &b), "the shortest difference");
        let (rows, starts) = diff::rows(&d);
        assert_eq!(starts.len(), d.count);
        assert!(rows.iter().filter_map(|r| r.left).eq(0..a.len()) && rows.iter().filter_map(|r| r.right).eq(0..b.len()));
        // The edits of a reload make the one text into the other.
        let (x, y) = (a.join("\n"), b.join("\n"));
        let (la, lb) = (diff::split_lines(&x), diff::split_lines(&y));
        let d = compare(&la, &lb);
        if let Some(e) = diff::as_edits(&x, &y, &la, &lb, &d.blocks) {
            assert_eq!(euklid_core::line_commands::apply(&x, &e), y);
        }
    }
}

#[test]
fn comparing_long_texts() {
    let a: Vec<String> = (0..100_000).map(|i| format!("line number {i} of the file")).collect();
    let mut b = a.clone();
    for i in 0..300 {
        b[i * 331 % 100_000] = format!("edited {i}");
    }
    for i in 0..100 {
        b.insert(i * 997, format!("inserted {i}"));
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (a.iter().map(|s| s.as_str()).collect(), b.iter().map(|s| s.as_str()).collect());
    let d = quick(3000, || diff::compare(&a, &b, false, None).unwrap());
    sound(&d, &a, &b);
    assert!(d.count >= 300);
    assert_eq!(diff::compare(&a, &a, false, None).unwrap().count, 0);
    // Two texts with nothing in common.
    let x: Vec<String> = (0..200_000).map(|i| format!("{}{}", if i < 100_000 { "a" } else { "b" }, i % 100_000)).collect();
    let x: Vec<&str> = x.iter().map(|s| s.as_str()).collect();
    assert_eq!(quick(5000, || diff::compare(&x[..100_000], &x[100_000..], false, None)).unwrap_err(), diff::Stopped::TooDifferent);
    let stop = std::sync::atomic::AtomicBool::new(true);
    assert!(diff::compare(&x[..100_000], &x[100_000..], false, Some(&stop)).is_err());
}
