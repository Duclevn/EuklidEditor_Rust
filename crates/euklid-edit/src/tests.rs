use crate::*;
use euklid_core::languages;
use euklid_core::line_commands::{LineTool, TextView};
use euklid_paint::Canvas;
use std::rc::Rc;

/// `|` marks carets and `[` ... `]` selections (the caret at the end) in the given text.
fn view(text: &str) -> View {
    let (mut clean, mut sels, mut open) = (String::new(), vec![], None);
    for c in text.chars() {
        match c {
            '|' => sels.push(Selection::caret(clean.len())),
            '«' => open = Some(clean.len()),
            '»' => sels.push(Selection::new(open.take().unwrap(), clean.len())),
            c => clean.push(c),
        }
    }
    let mut v = View::new(Document::new(&clean).shared(), Options::default(), Rc::new(EditorTheme::default()));
    v.resize(800, 600, 1.0);
    if !sels.is_empty() {
        v.set_selections(sels, 0);
    }
    v
}
fn lang(v: View, id: &str) -> View {
    v.document().borrow_mut().set_language(languages::by_id(id).unwrap());
    v
}
fn show(v: &View) -> String {
    let mut t = v.document().borrow().text();
    let mut marks: Vec<(usize, char)> = vec![];
    for s in v.selections() {
        if s.is_empty() {
            marks.push((s.caret, '|'));
        } else {
            marks.push((s.start(), '«'));
            marks.push((s.end(), '»'));
        }
    }
    marks.sort();
    for (p, c) in marks.into_iter().rev() {
        t.insert(p, c);
    }
    t
}
#[track_caller]
fn check(from: &str, f: impl Fn(&mut View), to: &str) {
    let mut v = view(from);
    f(&mut v);
    assert_eq!(show(&v), to);
}

#[test]
fn typing_at_many_carets() {
    check("a|b|c", |v| v.insert_text("é"), "aé|bé|c");
    check("«ab»c«d»", |v| v.insert_text("x"), "x|cx|");
    check("ab|c|d", |v| v.backspace(), "a||d".replace("||", "|").as_str());
    let mut v = view("a|\nb|");
    v.insert_text("x");
    v.insert_text("y");
    assert_eq!(show(&v), "axy|\nbxy|");
    v.undo();
    assert_eq!(show(&v), "a|\nb|");
    v.redo();
    assert_eq!(show(&v), "axy|\nbxy|");
}

#[test]
fn unikey_backspace_sequence() {
    // "tieengs" in Telex as Unikey sends it: letters, then Backspace and the letter again.
    let mut v = view("|");
    for t in ["t", "i", "e", "\u{8}", "ê", "n", "g", "\u{8}", "\u{8}", "\u{8}", "ế", "n", "g"] {
        if t == "\u{8}" { v.backspace() } else { v.insert_text(t) }
    }
    assert_eq!(show(&v), "tiếng|");
    // With separate marks each Backspace takes one mark.
    let mut v = view("e\u{302}\u{301}|");
    v.backspace();
    assert_eq!(show(&v), "e\u{302}|");
    check("👩‍💻|", |v| v.backspace(), "|");
}

#[test]
fn composing_text() {
    let mut v = view("a|b");
    v.set_preedit("tiê", 4);
    assert_eq!(v.document().borrow().text(), "ab");
    let x = v.caret_rect(0).x;
    v.set_preedit("", 0);
    assert!(x > v.caret_rect(0).x);
    v.insert_text("tiếng");
    assert_eq!(show(&v), "atiếng|b");
}

#[test]
fn moving_about() {
    let m = |k: Motion| move |v: &mut View| v.move_carets(k, false);
    check("foo.bar|  baz", m(Motion::WordRight), "foo.bar  |baz");
    check("foo.bar  |baz", m(Motion::WordLeft), "foo.|bar  baz");
    check("  ab|c", m(Motion::Home), "  |abc");
    check("  |abc", m(Motion::Home), "|  abc");
    check("abcd|\nx\nabcd", |v| { v.move_carets(Motion::Down, false); v.move_carets(Motion::Down, false) }, "abcd\nx\nabcd|");
    check("«ab»c", m(Motion::Left), "|abc");
    check("ab|c", |v| v.move_carets(Motion::Right, true), "ab«c»");
    check("a|\r\nb", m(Motion::Right), "a\r\n|b");
}

#[test]
fn enter_and_indentation() {
    check("  ab|c", |v| v.new_line(), "  ab\n  |c");
    let mut v = lang(view("int f() {|"), "cpp");
    v.new_line();
    assert_eq!(show(&v), "int f() {\n    |");
    v.insert_text("}");
    assert_eq!(show(&v), "int f() {\n}|");
    let mut v = lang(view("if (x)|"), "cpp");
    v.new_line();
    assert_eq!(show(&v), "if (x)\n    |");
    v.insert_text("{");
    assert_eq!(show(&v), "if (x)\n{|");
    let mut v = lang(view("def f():  # c|"), "python");
    v.new_line();
    assert_eq!(show(&v), "def f():  # c\n    |");
    let mut v = lang(view("x = {1: 2|}"), "python");
    v.new_line();
    assert_eq!(show(&v), "x = {1: 2\n|}");
    let mut v = lang(view("s = \"{\";|"), "cpp");
    v.new_line();
    assert_eq!(show(&v), "s = \"{\";\n|");
    let mut v = lang(view("- a|"), "markdown");
    v.new_line();
    assert_eq!(show(&v), "- a\n- |");
    v.new_line();
    assert_eq!(show(&v), "- a\n|");
    check("a|\nb|", |v| v.new_line(), "a\n|\nb\n|");
    check("     |", |v| v.backspace(), "    |");
}

#[test]
fn auto_closing() {
    let go = |from: &str, keys: &str, to: &str| {
        let mut v = view(from);
        v.set_options(Options { auto_close: true, ..Default::default() });
        for c in keys.chars() {
            if c == '<' { v.backspace() } else { v.insert_text(&c.to_string()) }
        }
        assert_eq!(show(&v), to);
    };
    go("|", "(", "(|)");
    go("|", "()", "()|");
    go("|", "(<", "|");
    go("«ab»", "[", "[«ab»]");
    go("a|b|", "(", "a(|b(|)");
    go("don|", "'", "don'|");
}

#[test]
fn cursors() {
    let mut v = view("foo food |foo\nfoo");
    v.add_next_occurrence();
    assert_eq!(show(&v), "foo food «foo»\nfoo");
    v.add_next_occurrence();
    v.add_next_occurrence();
    assert_eq!(show(&v), "«foo» food «foo»\n«foo»");
    assert!(v.remove_last_cursor());
    assert_eq!(show(&v), "foo food «foo»\n«foo»");
    check("|foo food foo", |v| v.select_all_occurrences(), "«foo» food «foo»");
    check("«fo»o food", |v| v.select_all_occurrences(), "«fo»o «fo»od");
    check("ab|c\nx\nabc", |v| { v.add_cursor_vertically(true); v.add_cursor_vertically(true) }, "ab|c\nx|\nab|c");
    check("«a\nbb\nc»", |v| v.add_cursors_at_line_ends(), "a|\nbb|\nc|");
    check("a|b|", |v| { v.escape(); }, "a|b");
    let mut v = view("a|a\nbb\ncc");
    v.extend_rectangle(Motion::Down);
    v.extend_rectangle(Motion::Down);
    v.extend_rectangle(Motion::Right);
    assert_eq!(show(&v), "a«a»\nb«b»\nc«c»");
    v.insert_text("x");
    assert_eq!(show(&v), "ax|\nbx|\ncx|");
}

#[test]
fn clipboard() {
    let mut v = view("«a»\n«b»");
    assert_eq!(v.copy().unwrap(), "a\nb");
    v.paste("1\r\n2");
    assert_eq!(show(&v), "1|\n2|");
    check("|", |v| v.paste("a\nb"), "a\nb|");
    let mut v = view("x\r\n|");
    v.paste("a\nb");
    assert_eq!(v.document().borrow().text(), "x\r\na\r\nb");
    check("ab|c", |v| assert!(v.cut().is_none()), "ab|c");
}

#[test]
fn commands_and_tools() {
    check("a|\nb", |v| { v.line_command(LineCommand::MoveDown); }, "b\na|");
    check("«b\na»", |v| { v.line_tool(LineTool::SortAscending); }, "«a\nb»");
    check("«a\nb»", |v| v.tab(), "«    a\n    b»");
    check("ab|", |v| v.tab(), "ab  |");
    check("«ab» «cd»", |v| { v.transform_case(line_case_upper()); }, "«AB» «CD»");
    let mut v = lang(view("## a|"), "markdown");
    v.markdown_shift_headings(-1);
    assert_eq!(show(&v), "# a|");
    v.markdown_toggle_tasks();
    assert_eq!(show(&v), "# a|");
    let mut v = view("|{ a(b) \"}\" }");
    v = lang(v, "cpp");
    v.go_to_bracket(false);
    assert_eq!(show(&v), "{ a(b) \"}\" }|");
    v.go_to_bracket(true);
    assert_eq!(show(&v), "«{ a(b) \"}\" }»");
}
fn line_case_upper() -> euklid_core::line_commands::CaseTransform {
    euklid_core::line_commands::CaseTransform::Upper
}

#[test]
fn two_views_of_one_document() {
    let mut a = view("one\ntwo\nthree|");
    let mut b = View::new(a.document().clone(), Options::default(), Rc::new(EditorTheme::default()));
    b.set_selections(vec![Selection::caret(0)], 0);
    b.insert_text("x\n");
    a.sync();
    assert_eq!(show(&a), "x\none\ntwo\nthree|");
    a.undo();
    b.sync();
    assert_eq!(show(&b), "|one\ntwo\nthree");
}

#[test]
fn folding_hides_and_shows() {
    let mut v = lang(view("void f() {\n  a;\n  b;\n}\nint x;|"), "cpp");
    v.toggle_fold(0);
    assert!(v.is_folded(0));
    assert_eq!(v.content_size().1, 2.0 * v.line_height() as f64);
    v.move_carets(Motion::Up, false);
    assert_eq!(show(&v), "void f|() {\n  a;\n  b;\n}\nint x;");
    v.set_selections(vec![Selection::caret(14)], 0);
    v.reveal();
    assert!(!v.is_folded(0));
    v.fold_all(true);
    assert!(v.is_folded(0));
    v.fold_all(false);
    assert!(!v.is_folded(0));
}

#[test]
fn wrapping_and_points() {
    let mut v = view(&"word ".repeat(100));
    v.set_options(Options { word_wrap: true, ..Default::default() });
    v.resize(300, 400, 1.0);
    let rows = v.content_size().1 / v.line_height() as f64;
    assert!(rows > 10.0);
    for p in [0, 7, 33, 120, 499] {
        v.set_selections(vec![Selection::caret(p)], 0);
        let r = v.caret_rect(0);
        assert_eq!(v.position_from_point(r.x, r.y + 3.0), p, "{r:?}");
    }
    v.insert_text("\n");
    assert_eq!(v.document().borrow().buffer().line_count(), 2);
}

#[test]
fn mouse_selects() {
    let mut v = view("hello big world\nsecond");
    let at = |v: &mut View, p: usize| { v.set_selections(vec![Selection::caret(p)], 0); let r = v.caret_rect(0); (r.x, r.y + 5.0) };
    let (x, y) = at(&mut v, 7);
    let (x2, _) = at(&mut v, 12);
    v.mouse_down(Mouse { x, y, clicks: 1, ..Default::default() });
    v.mouse_drag(x2, y);
    v.mouse_up(x2, y, false);
    assert_eq!(show(&v), "hello b«ig wo»rld\nsecond");
    v.mouse_down(Mouse { x: x + 2.0, y, clicks: 2, ..Default::default() });
    v.mouse_up(x, y, false);
    assert_eq!(show(&v), "hello «big» world\nsecond");
    // Dragging the selection moves it.
    let (x3, y3) = { let s = v.selections().to_vec(); let p = at(&mut v, 0); v.set_selections(s, 0); p };
    v.mouse_down(Mouse { x: x + 2.0, y, clicks: 1, ..Default::default() });
    v.mouse_drag(x3, y3);
    v.mouse_up(x3, y3, false);
    assert_eq!(show(&v), "«big»hello  world\nsecond");
    v.mouse_down(Mouse { x: 2.0, y, clicks: 1, ..Default::default() });
    assert_eq!(show(&v), "«bighello  world\n»second");
}

fn picture(v: &mut View) -> Vec<u8> {
    let (w, h) = v.view_size();
    let mut px = vec![0; (w * h * 4) as usize];
    v.paint(&mut Canvas::new(&mut px, w, h));
    px
}

#[test]
fn paints_big_files_quickly() {
    let line = "    const value = compute(index, \"một đoạn văn bản\", 42) + other.field; // ghi chú\n";
    let text = line.repeat(1_000_000); // about 90 MB
    let t = std::time::Instant::now();
    let mut v = lang(view(&text), "javascript");
    println!("open {} MB: {:?}", text.len() >> 20, t.elapsed());
    v.resize(1600, 1000, 1.0);
    picture(&mut v);
    let t = std::time::Instant::now();
    v.move_carets(Motion::DocumentEnd, false);
    let px = picture(&mut v);
    println!("jump to the end and paint: {:?}", t.elapsed());
    assert!(px.chunks(4).any(|p| p[0] < 200));
    let t = std::time::Instant::now();
    for _ in 0..20 {
        v.insert_text("x");
        picture(&mut v);
    }
    println!("a letter typed and painted: {:?}", t.elapsed() / 20);
    v.move_carets(Motion::DocumentStart, false);
    let t = std::time::Instant::now();
    for _ in 0..20 {
        v.scroll_by(0.0, 100.0);
        picture(&mut v);
    }
    println!("a scrolled frame: {:?}", t.elapsed() / 20);
    let t = std::time::Instant::now();
    v.set_options(Options { word_wrap: true, ..Default::default() });
    println!("word wrap on: {:?}", t.elapsed());
}

/// Bytes that are no text: the keys do what they say and nothing else.
#[test]
fn raw_bytes_are_typed_as_they_are() {
    let mut d = Document::new("  if (x) {");
    d.set_raw(true);
    d.set_file("/a/b.md");
    assert_eq!(d.language().label, "Plain Text");
    let options = Options { auto_close: true, ..Default::default() };
    let mut v = View::new(d.shared(), options, Rc::new(EditorTheme::default()));
    v.go_to(0, 10);
    v.insert_text("(");
    v.new_line();
    assert_eq!(v.document().borrow().text(), "  if (x) {(\n");
}

/// A file shown as plain text still has the comments of its own language.
#[test]
fn comments_go_by_the_file() {
    for (path, want) in [("/a/x.zig", "// let"), ("/a/x.jsonc", "// let"), ("/a/x.txt", "let"), ("/a/x.py", "# let")] {
        let mut d = Document::new("let");
        d.set_file(path);
        let mut v = View::new(d.shared(), Options::default(), Rc::new(EditorTheme::default()));
        v.line_command(LineCommand::ToggleComment);
        assert_eq!(v.document().borrow().text(), want, "{path}");
    }
}

/// Fold Level 1 leaves what is closed further in; Fold Level 2 opens what is around it.
#[test]
fn levels_of_folds() {
    let mut d = Document::new("a {\n b {\n  c {\n   d\n  }\n }\n}\n");
    d.set_language(euklid_core::languages::by_id("cpp").unwrap());
    let mut v = View::new(d.shared(), Options::default(), Rc::new(EditorTheme::default()));
    v.toggle_fold(2);
    v.fold_to_level(1);
    v.toggle_fold(0);
    assert!(v.is_folded(2), "the inner one stayed closed");
    v.fold_to_level(2);
    assert!(!v.is_folded(0) && v.is_folded(1));
    v.fold_all(false);
    assert!(![0, 1, 2].iter().any(|&l| v.is_folded(l)));
}

/// The pair at the caret as `at-other/guide`, `at!` for one without its other half.
fn pair(id: &str, text: &str) -> String {
    let mut v = view(text);
    if !id.is_empty() {
        v = lang(v, id);
    }
    v.brackets().map_or(String::new(), |b| match b.other {
        Some(o) => format!("{}-{o}{}", b.at, b.guide.map_or(String::new(), |g| format!("/{g}"))),
        None => format!("{}!", b.at),
    })
}

#[test]
fn brackets_find_each_other() {
    // The one before the caret comes first, and either end finds the other.
    for (id, text, want) in [
        ("cpp", "f(|(a) b)", "1-7/1"),
        ("cpp", "f((a) b)|", "7-1/1"),
        ("cpp", "x|(a)", "1-3/1"),
        ("cpp", "x (a|", ""),
        ("cpp", "x (|a", "2!"),
        ("cpp", ")|", "0!"),
        // Code pairs with code only.
        ("cpp", "{| \"}\" // }\n'}' }", "0-15"),
        ("cpp", "\"(|a)\"", ""),
        ("cpp", "// (|a)", ""),
        // In these, a text pairs with a text and a comment with a comment.
        ("css", "/* (| */ a { b: \")\" } /* ) */", "3-24/3"),
        ("json", "[\"(|a)\", \")\"]", "2-4/2"),
        ("json", "[|\"]\", 1]", "0-7"),
        // Angles pair, but a comparison and an arrow are no mistake.
        ("cpp", "vector<|map<a, b>>", "6-16/6"),
        ("cpp", "a <| b", ""),
        ("cpp", "p->|x", ""),
        ("cpp", "f<|decltype(p->x)>", "1-16/1"),
        ("html", "<a>|b</a>", "2-0"),
        ("", "a [|b (c] d)", "2-7/2"),
        ("", "«a [b]»", "4-2/2"),
        // The guide stands at the outer of the two.
        ("cpp", "    if (a) {|\n        b;\n    }", "11-28/4"),
        ("cpp", "\tif (a) {|\n\t\tb;\n\t}", "8-16/4"),
        // The colon of a block of Python leads to the end of the block.
        ("python", "def f():|\n    if a:\n        b\n    c\nd", "7-34"),
        ("python", "def f():\n    if a:|\n        b\n    c\nd", "17-28/4"),
        ("python", "x = {a:| 1}", ""),
        ("python", "'''def f():|\n    a'''", ""),
        ("cpp", "case 1:|\n  a;", ""),
    ] {
        assert_eq!(pair(id, text), want, "{id}: {text}");
    }
    let go = |id: &str, text: &str, select: bool| {
        let mut v = lang(view(text), id);
        v.go_to_bracket(select);
        show(&v)
    };
    assert_eq!(go("cpp", "|(a)", false), "(a)|");
    assert_eq!(go("cpp", "(|a)", false), "(a|)");
    assert_eq!(go("cpp", "(a|)", false), "(|a)");
    assert_eq!(go("cpp", "(a)|", false), "|(a)");
    assert_eq!(go("cpp", "(a|)", true), "(«a»)");
    assert_eq!(go("cpp", "(a)|", true), "«(a)»");
    assert_eq!(go("python", "if a:|\n    b\nc", false), "if a:\n    b|\nc");
}

#[test]
fn a_far_bracket_is_found_in_pieces() {
    let body = "  call(a, \"}\", { b: [1, 2, 3] });\n".repeat(200_000);
    let mut v = lang(view(&format!("{{|\n{body}}}")), "javascript");
    let mut worst = std::time::Duration::ZERO;
    let mut looks = 0;
    let found = loop {
        let from = std::time::Instant::now();
        let p = v.brackets();
        worst = worst.max(from.elapsed());
        looks += 1;
        if !v.pairing() {
            break p;
        }
        // Nothing is said until it is known.
        assert!(p.is_none());
    };
    assert_eq!(found.unwrap().other, Some(body.len() + 2));
    assert!(looks > 1 && worst.as_millis() < 60, "{looks} {worst:?}");
}

#[test]
fn a_rectangle_is_pasted_as_a_block() {
    let block = |text: &str| {
        // From the first caret to the second.
        let mut v = view(text);
        let s: Vec<_> = v.selections().iter().map(|s| s.caret).collect();
        v.set_selections(vec![Selection::caret(s[0])], 0);
        let (a, b) = (v.caret_line_column(), { v.set_selections(vec![Selection::caret(s[1])], 0); v.caret_line_column() });
        v.set_selections(vec![Selection::caret(s[0])], 0);
        for _ in a.0..b.0 {
            v.extend_rectangle(Motion::Down);
        }
        for _ in a.1..b.1 {
            v.extend_rectangle(Motion::Right);
        }
        v
    };
    let v = block("a|bcd\nx\nefg|h");
    assert!(v.is_block());
    let t = v.copy().unwrap();
    assert_eq!(t, "bc\n\nfg\n");
    let put = |from: &str| {
        let mut v = view(from);
        v.paste_block(&t);
        let after = show(&v);
        v.undo();
        assert_eq!(show(&v), from, "undone in one step");
        after
    };
    assert_eq!(put("12|34\n5\n678\n"), "12|bc34\n5\n67fg8\n");
    // Lines that are too short are filled up, lines that are missing are made.
    assert_eq!(put("12|"), "12|bc\n\n  fg");
    assert_eq!(put("éé|\né\né"), "éé|bc\né\né fg");
    assert_eq!(put("\t|x\n        y"), "\t|bcx\n        y\n    fg");
    // What is selected goes first.
    assert_eq!(put("1«23»4\n5678\n9"), "1|bc4\n5678\n9fg");
    // Cut and pasted, a rectangle comes back.
    let mut v = block("a|bcd\nxyz\nefg|h");
    let t = v.cut().unwrap();
    assert_eq!((t.as_str(), show(&v).as_str()), ("bc\nyz\nfg\n", "a|d\nx|\ne|h"));
    v.paste_block(&t);
    assert_eq!(show(&v), "a|bcd\nxyz\nefgh");
}
