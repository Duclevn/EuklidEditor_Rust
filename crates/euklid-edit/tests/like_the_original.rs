//! What the tests of 1.1.1 say of its editor (`test_editor.cpp`, `test_editor_characterization.cpp`), asked of this one.

use euklid_core::languages;
use euklid_core::line_commands::TextView;
use euklid_edit::{Document, Edit, EditorTheme, Eol, LineCommand, Motion, Options, Selection, View};
use std::rc::Rc;

fn view(text: &str) -> View {
    let mut v = View::new(Document::new(text).shared(), Options::default(), Rc::new(EditorTheme::default()));
    v.resize(800, 400, 1.0);
    v
}
fn with(text: &str, language: &str) -> View {
    let v = view(text);
    v.document().borrow_mut().set_language(languages::by_id(language).unwrap());
    v
}
fn at(mut v: View, caret: usize) -> View {
    v.select(caret, caret);
    v
}
fn text(v: &View) -> String {
    v.document().borrow().text()
}
/// Each selection as start and end, in the order they were made.
fn ranges(v: &View) -> String {
    v.selections().iter().map(|s| format!("{}-{}", s.start(), s.end())).collect::<Vec<_>>().join(" ")
}

#[test]
fn line_commands_are_one_step() {
    let mut v = at(view("alpha\nbeta\ngamma"), 1);
    assert!(v.line_command(LineCommand::MoveDown));
    assert_eq!((text(&v).as_str(), ranges(&v).as_str()), ("beta\nalpha\ngamma", "6-6"));
    v.undo();
    assert_eq!(text(&v), "alpha\nbeta\ngamma");
    assert!(!at(v, 0).line_command(LineCommand::MoveUp), "the first line moved up");

    let mut v = at(view("one\r\ntwo"), 1);
    assert!(v.line_command(LineCommand::CopyDown));
    assert_eq!(text(&v), "one\r\none\r\ntwo");

    let mut v = with("int a;\n  int b;", "cpp");
    v.select(0, 14);
    assert!(v.line_command(LineCommand::ToggleComment));
    assert_eq!(text(&v), "// int a;\n//   int b;");
    assert!(v.line_command(LineCommand::ToggleComment));
    assert_eq!(text(&v), "int a;\n  int b;");
    v.document().borrow_mut().read_only = true;
    assert!(!v.line_command(LineCommand::Delete));

    // Over every cursor.
    let mut v = at(view("a\nb\nc"), 0);
    v.add_cursor_vertically(true);
    v.add_cursor_vertically(true);
    assert!(v.line_command(LineCommand::Indent));
    assert_eq!(text(&v), "    a\n    b\n    c");
    v.undo();
    assert_eq!(text(&v), "a\nb\nc");
}

#[test]
fn the_next_of_the_same_word() {
    // The word at the caret, then its next matches as whole words, around the end once.
    let mut v = at(view("foo bar foo foobar foo"), 9);
    for want in ["8-11", "8-11 19-22", "8-11 19-22 0-3", "8-11 19-22 0-3"] {
        v.add_next_occurrence();
        assert_eq!(ranges(&v), want);
    }
    assert!(v.remove_last_cursor());
    assert_eq!(ranges(&v), "8-11 19-22");
    // What was selected by hand is found inside words too.
    v.select(0, 3);
    for want in ["0-3 8-11", "0-3 8-11 12-15"] {
        v.add_next_occurrence();
        assert_eq!(ranges(&v), want);
    }
    let mut v = at(v, 1);
    v.select_all_occurrences();
    assert_eq!(ranges(&v), "0-3 8-11 19-22");
    v.insert_text("x");
    assert_eq!(text(&v), "x bar x foobar x");
    // The newest is the main one.
    let mut v = at(view("one two one two one"), 0);
    for _ in 0..3 {
        v.add_next_occurrence();
    }
    assert_eq!((v.selections().len(), v.main_index()), (3, 2));
    assert_eq!(v.selected_texts(), ["one", "one", "one"]);
}

#[test]
fn cursors_on_other_lines() {
    // They keep their column over a shorter line.
    let mut v = at(view("abcdef\n\nabcdef"), 5);
    v.add_cursor_vertically(true);
    v.add_cursor_vertically(true);
    assert_eq!(ranges(&v), "5-5 7-7 13-13");
    v.add_cursor_vertically(true);
    assert_eq!(ranges(&v), "5-5 7-7 13-13");
    v.select(0, 14);
    v.add_cursors_at_line_ends();
    assert_eq!(ranges(&v), "6-6 7-7 14-14");
    // Ten thousand are enough.
    let mut v = view(&"line\n".repeat(12_000));
    v.select_all();
    v.add_cursors_at_line_ends();
    assert_eq!(v.selections().len(), 10_000);
    let mut v = at(view(&"x ".repeat(12_000)), 0);
    v.select_all_occurrences();
    assert_eq!(v.selections().len(), 10_000);
}

#[test]
fn vietnamese_as_keyboards_send_it() {
    // `<` is Backspace.
    for (keys, want) in [("tie<êng", "tiêng"), ("tie<êng<<<ếng", "tiếng"), ("viêt<<ệt", "việt"), ("ăâêôơưđ", "ăâêôơưđ"), ("ếệờửỵ", "ếệờửỵ")] {
        let mut v = view("");
        for c in keys.chars() {
            if c == '<' { v.backspace() } else { v.insert_text(&c.to_string()) }
        }
        assert_eq!(text(&v), want);
    }
}

#[test]
fn columns_and_characters() {
    // A tab counts as far as it reaches; an emoji and a letter with a mark of its own are gone over whole.
    let mut v = at(view("\tab\na\u{1F600}b\ncafe\u{301}x\n"), 3);
    assert_eq!(v.caret_line_column(), (0, 6));
    v.select(5, 5);
    v.move_carets(Motion::Right, false);
    assert_eq!(v.main_selection().caret, 9);
    v.move_carets(Motion::Left, false);
    assert_eq!(v.main_selection().caret, 5);
    v.select(14, 14);
    v.move_carets(Motion::Right, false);
    assert_eq!(v.main_selection().caret, 17);
}

#[test]
fn another_view_of_the_document() {
    let mut a = view("one\ntwo\nthree\nfour");
    let mut b = View::new(a.document().clone(), Options::default(), Rc::new(EditorTheme::default()));
    b.resize(800, 400, 1.0);
    a.select(3, 3);
    b.select(16, 16);
    a.insert_text("!");
    b.sync();
    assert_eq!((text(&b).as_str(), b.main_selection().caret), ("one!\ntwo\nthree\nfour", 17));
    a.undo();
    b.sync();
    assert_eq!((text(&b).as_str(), b.main_selection().caret), ("one\ntwo\nthree\nfour", 16), "undo moves only the caret of its own view");
    a.redo();
    assert_eq!(text(&b), "one!\ntwo\nthree\nfour");
    drop(b);
    a.undo();
    assert_eq!(text(&a), "one\ntwo\nthree\nfour");
    // What is put in at either end of a selection does not grow it.
    let mut b = View::new(view("abcdef").document().clone(), Options::default(), Rc::new(EditorTheme::default()));
    b.resize(800, 400, 1.0);
    let mut a = View::new(b.document().clone(), Options::default(), Rc::new(EditorTheme::default()));
    a.resize(800, 400, 1.0);
    b.select(2, 4);
    a.select(2, 2);
    a.insert_text("XX");
    b.sync();
    assert_eq!(b.selected_texts(), ["cd"]);
    a.select(6, 6);
    a.insert_text("YY");
    b.sync();
    assert_eq!((b.selected_texts(), text(&b)), (vec!["cd".to_string()], "abXXcdYYef".into()));
}

#[test]
fn undo_and_the_saved_state() {
    let mut v = at(view("alpha\nbeta\ngamma"), 10);
    let modified = |v: &View| v.document().borrow().is_modified();
    assert!(!modified(&v) && !v.undo());
    v.insert_text("1");
    assert!(modified(&v));
    v.document().borrow_mut().mark_saved();
    v.insert_text("2");
    assert!(modified(&v));
    v.undo();
    assert!(!modified(&v), "what was saved is reached again");
    assert_eq!(text(&v), "alpha\nbeta1\ngamma");
    v.undo();
    assert!(modified(&v), "before what was saved");
    v.redo();
    assert!(!modified(&v));
    // After another way was taken the saved state cannot come back.
    v.undo();
    v.insert_text("3");
    v.undo();
    assert!(modified(&v));
}

#[test]
fn line_ends() {
    let mut v = view("a\nb\r\nc\rd");
    assert_eq!(v.document().borrow().buffer().line_count(), 4);
    assert!(v.convert_eol(Eol::CrLf));
    assert_eq!(text(&v), "a\r\nb\r\nc\r\nd");
    assert!(!v.convert_eol(Eol::CrLf));
    v.undo();
    assert_eq!(text(&v), "a\nb\r\nc\rd");
    assert!(v.convert_eol(Eol::Lf));
    assert_eq!(text(&v), "a\nb\nc\nd");
    let mut v = at(view("a\r\nb"), 1);
    v.new_line();
    assert_eq!(text(&v), "a\r\n\r\nb");
}

#[test]
fn bookmarks_go_with_their_lines() {
    let mut v = view("one\ntwo\nthree");
    v.document().borrow_mut().toggle_bookmark(1);
    let marks = |v: &View| v.document().borrow().bookmarks().collect::<Vec<_>>();
    assert_eq!(marks(&v), [1]);
    v.select(0, 0);
    v.insert_text("new\n");
    assert_eq!(marks(&v), [2]);
    v.document().borrow_mut().toggle_bookmark(999);
    v.document().borrow_mut().add_bookmarks([0, 3, 77]);
    assert_eq!(marks(&v), [0, 2, 3]);
    assert!(v.go_to_bookmark(true));
    v.document().borrow_mut().clear_bookmarks();
    assert!(marks(&v).is_empty() && !v.go_to_bookmark(true));
}

#[test]
fn enter_keeps_and_adds_indentation() {
    for (language, before, after) in [
        ("", "    text", "    text\n    "),
        ("cpp", "void f() {", "void f() {\n    "),
        ("python", "if x:", "if x:\n    "),
        ("json", "{", "{\n"),
        ("json", "  [", "  [\n  "),
    ] {
        let v = if language.is_empty() { view(before) } else { with(before, language) };
        let mut v = at(v, before.len());
        v.new_line();
        assert_eq!(text(&v), after, "{language}: {before}");
    }
}

#[test]
fn brackets_close_and_wrap() {
    let mut v = view("");
    v.set_options(Options { auto_close: true, ..Options::default() });
    v.insert_text("(");
    assert_eq!((text(&v).as_str(), v.main_selection().caret), ("()", 1));
    v.insert_text(")");
    assert_eq!((text(&v).as_str(), v.main_selection().caret), ("()", 2));
    let mut v = view("word");
    v.set_options(Options { auto_close: true, ..Options::default() });
    v.select(0, 4);
    v.insert_text("[");
    assert_eq!((text(&v).as_str(), v.selected_texts()), ("[word]", vec!["word".to_string()]));
}

#[test]
fn many_places_at_once() {
    let mut v = view("aa bb aa");
    assert!(v.replace_ranges(vec![Edit::new(0, 2, "X"), Edit::new(6, 2, "YYY")]));
    assert_eq!(text(&v), "X bb YYY");
    v.undo();
    assert_eq!(text(&v), "aa bb aa");
    let mut v = view("one two");
    v.select(4, 7);
    v.transform_case(euklid_core::line_commands::CaseTransform::Upper);
    assert_eq!((text(&v).as_str(), v.selected_texts()), ("one TWO", vec!["TWO".to_string()]));
}

#[test]
fn folds_never_change_the_text() {
    let source = "if (a) {\n  b;\n  if (c) {\n    d;\n  }\n}\ne;";
    let mut v = at(with(source, "cpp"), 9);
    v.fold_at_caret(true);
    assert!(v.is_folded(0));
    // The caret does not stay where nobody sees it.
    assert_eq!(v.document().borrow().buffer().line_at(v.main_selection().caret), 0);
    v.fold_all(false);
    v.fold_to_level(1);
    v.fold_all(false);
    assert_eq!(text(&v), source);
    let v = at(view("x"), 1);
    assert_eq!(v.selections(), [Selection::caret(1)]);
}

#[test]
fn folding_goes_by_levels() {
    let source = "a {\n  b {\n    c {\n      d;\n    }\n\n  }\n  e {\n    f;\n  }\n}\n\ng {\n  h;\n}\n";
    let mut v = at(with(source, "cpp"), 0);
    let folded = |v: &View| (0..16).filter(|l| v.is_folded(*l)).collect::<Vec<_>>();
    // All: the outermost ones only; what was closed in them stays closed.
    v.toggle_fold(2);
    v.fold_all(true);
    assert_eq!(folded(&v), [0, 2, 12]);
    v.fold_all(false);
    // A depth: those around it open, those in it as they are.
    v.fold_to_level(3);
    assert_eq!(folded(&v), [2]);
    v.fold_to_level(2);
    assert_eq!(folded(&v), [1, 2, 7]);
    v.fold_to_level(1);
    assert_eq!(folded(&v), [0, 1, 2, 7, 12]);
    v.fold_all(false);
    // At the caret: the line's own region, or the one it lies in.
    let line = |v: &View, l: usize| euklid_core::line_commands::TextView::line_start(v.document().borrow().buffer(), l);
    let place = line(&v, 3);
    v.set_selections(vec![Selection::caret(place)], 0);
    v.fold_at_caret(true);
    assert_eq!(folded(&v), [2]);
    v.fold_at_caret(true);
    assert_eq!(folded(&v), [1, 2]);
    // The last line of a block and the blank lines after it are part of its region.
    let doc = v.document().clone();
    assert_eq!((doc.borrow().fold_end(2), doc.borrow().fold_end(1), doc.borrow().fold_end(0)), (Some(5), Some(6), Some(11)));
}

#[test]
fn a_closed_region_opens_when_its_first_line_heads_it_no_more() {
    let mut v = at(with("a {\n  b;\n}\nc {\n  d;\n}\n", "cpp"), 3);
    v.toggle_fold(0);
    v.toggle_fold(3);
    v.insert_text("x");
    assert!(v.is_folded(0) && v.is_folded(3));
    v.backspace();
    v.backspace();
    assert_eq!(text(&v), "a \n  b;\n}\nc {\n  d;\n}\n");
    assert!(!v.is_folded(0) && v.is_folded(3));
}

#[test]
fn a_formatted_text_keeps_the_caret_at_its_letter() {
    let new = "{\n    \"b\": [\n        1,\n        2\n    ],\n    \"tên\": {}\n}";
    for at in [0, 1, 4, 7, 8, 13, 18, 21, 23] {
        let mut v = view("{\"b\":[1,2],\"tên\":{}}  ");
        v.select(at, at);
        assert!(v.take_formatted(new));
        assert_eq!(v.document().borrow().text(), new);
        let caret = v.main_selection().caret;
        assert_eq!(new[..caret].bytes().filter(|b| !b.is_ascii_whitespace()).count(), "{\"b\":[1,2],\"tên\":{}}  "[..at].bytes().filter(|b| !b.is_ascii_whitespace()).count(), "{at}");
        assert!(caret == 0 || at == 23 || !new.as_bytes()[caret - 1].is_ascii_whitespace(), "{at}: right after the letter it was after");
        assert!(!v.take_formatted(new), "nothing more to do");
        v.undo();
        assert_eq!(v.document().borrow().text(), "{\"b\":[1,2],\"tên\":{}}  ");
    }
}
