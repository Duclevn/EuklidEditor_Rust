//! What 1.1.1 checks of its line commands (tests/test_line_commands.cpp).
use euklid_core::languages;
use euklid_core::line_commands::{CaseTransform::*, LineTool::*, *};

fn c(p: usize) -> Selection {
    Selection::caret(p)
}
fn s(a: usize, b: usize) -> Selection {
    Selection::new(a, b)
}
type Command = dyn Fn(&dyn TextView, &[Selection]) -> Outcome;
/// The text after a command, and the selections.
#[track_caller]
fn is(text: &str, sels: &[Selection], f: &Command, want: &str, want_sels: &[Selection]) {
    let r = f(&StrView::new(text), sels);
    assert_eq!((apply(text, &r.edits).as_str(), r.selections.as_slice()), (want, want_sels));
}

#[test]
fn moving() {
    let down: &Command = &|v, s| move_lines(v, s, 0, true);
    let up: &Command = &|v, s| move_lines(v, s, 0, false);
    is("a\nb\nc", &[c(0)], down, "b\na\nc", &[c(2)]);
    is("a\nb", &[c(0)], down, "b\na", &[c(2)]);
    is("a\nb", &[c(2)], up, "b\na", &[c(0)]);
    is("a\nb", &[c(1)], up, "a\nb", &[c(1)]);
    is("a\nb", &[c(2)], down, "a\nb", &[c(2)]);
    is("a\nb\nc\nd", &[s(0, 4)], down, "c\na\nb\nd", &[s(2, 6)]);
    is("a\r\nb", &[c(1)], down, "b\r\na", &[c(4)]);
    is("a\nb\nc\nd", &[c(0), c(4)], down, "b\na\nd\nc", &[c(2), c(6)]);
    is("a\nb\nc", &[c(0), c(2)], down, "c\na\nb", &[c(2), c(4)]);
    // Not in 1.1.1: a selection up to the start of the last line has no line below it to end in.
    is("a\r\nb\r\n", &[s(0, 6)], down, "\r\na\r\nb", &[s(2, 6)]);
}

#[test]
fn copying_deleting_inserting() {
    let down: &Command = &|v, s| copy_lines(v, s, 0, true, "\n");
    let up: &Command = &|v, s| copy_lines(v, s, 0, false, "\n");
    is("ab\ncd", &[c(1)], down, "ab\nab\ncd", &[c(4)]);
    is("ab", &[c(1)], down, "ab\nab", &[c(4)]);
    is("ab\ncd", &[c(4)], up, "ab\ncd\ncd", &[c(4)]);
    is("x", &[c(0)], up, "x\nx", &[c(0)]);
    is("a\nb", &[c(0), c(2)], down, "a\nb\na\nb", &[c(4), c(6)]);

    let delete: &Command = &|v, s| delete_lines(v, s, 0);
    is("a\nbb\nc", &[c(3)], delete, "a\nc", &[c(3)]);
    is("a\nb", &[c(2)], delete, "a", &[c(0)]);
    is("x", &[c(1)], delete, "", &[c(0)]);
    is("a\nb\nc\nd", &[c(0), c(4)], delete, "b\nd", &[c(0), c(2)]);

    let below: &Command = &|v, s| insert_line(v, s, 0, false, "\n");
    is("  ab\ncd", &[c(3)], below, "  ab\n  \ncd", &[c(7)]);
    is("  ab", &[c(3)], &|v, s| insert_line(v, s, 0, true, "\n"), "  \n  ab", &[c(2)]);
    is("a\nb", &[c(0), c(2)], below, "a\n\nb\n", &[c(2), c(5)]);
}

#[test]
fn whole_lines() {
    let more: &Command = &|v, s| expand_line_selection(v, s, 0);
    let t = "ab\ncd\nef";
    is(t, &[c(1)], more, t, &[s(0, 3)]);
    is(t, &[s(0, 3)], more, t, &[s(0, 6)]);
    is(t, &[s(0, 6)], more, t, &[s(0, 8)]);
    is(t, &[s(0, 8)], more, t, &[s(0, 8)]);
}

#[test]
fn comments_and_indentation() {
    let of = |id: &str| languages::by_id(id).unwrap().comment;
    let (slashes, hash, markup, none) = (of("cpp"), of("python"), of("html"), of("json"));
    let with = |k: languages::Comment| move |v: &dyn TextView, s: &[Selection]| toggle_comment(v, s, 0, &k);
    is("  a\n    b\n", &[s(0, 9)], &with(slashes), "  // a\n  //   b\n", &[s(0, 15)]);
    is("  // a\n  //   b\n", &[s(0, 15)], &with(slashes), "  a\n    b\n", &[s(0, 9)]);
    is("a\n// b", &[s(0, 6)], &with(slashes), "// a\n// // b", &[s(0, 12)]);
    is("", &[c(0)], &with(hash), "# ", &[c(2)]);
    is("hello", &[c(2)], &with(markup), "<!-- hello -->", &[c(7)]);
    is("<!-- hello -->", &[c(7)], &with(markup), "hello", &[c(2)]);
    is("abc", &[c(1)], &with(none), "abc", &[c(1)]);

    let indent: &Command = &|v, s| indent_lines(v, s, 0, "    ");
    let outdent: &Command = &|v, s| outdent_lines(v, s, 0, 4);
    is("a\n\nb", &[s(0, 4)], indent, "    a\n\n    b", &[s(0, 12)]);
    is("    a\n\n    b", &[s(0, 12)], outdent, "a\n\nb", &[s(0, 4)]);
    is("\tx", &[c(2)], outdent, "x", &[c(1)]);
    is("", &[c(0)], indent, "    ", &[c(4)]);
}

fn tool(t: LineTool, lines: &[&str]) -> String {
    apply_tool(t, &lines.iter().map(|l| l.to_string()).collect::<Vec<_>>()).join("|")
}

#[test]
fn tools_on_lines() {
    assert_eq!(tool(SortAscending, &["pear", "Apple", "apple", "banana", ""]), "|Apple|apple|banana|pear");
    assert_eq!(tool(SortDescending, &["pear", "Apple", "apple", "banana", ""]), "pear|banana|apple|Apple|");
    assert_eq!(tool(SortAscendingIgnoreCase, &["pear", "Apple", "apple", "Banana"]), "Apple|apple|Banana|pear");
    assert_eq!(tool(SortDescendingIgnoreCase, &["b", "A", "a", "B"]), "b|B|A|a");
    let numbers = ["10 ten", "9 nine", "-3 minus", "2.5 two and a half", "x no number", "1e3", "  7 spaced", "+4 plus"];
    assert_eq!(tool(SortNumericAscending, &numbers), "x no number|-3 minus|1e3|2.5 two and a half|+4 plus|  7 spaced|9 nine|10 ten");
    assert_eq!(tool(SortNumericDescending, &["b", "10", "9", "a", "100"]), "100|10|9|b|a");
    assert_eq!(tool(SortNumericAscending, &[".5", "0.25", "1", "-.5"]), "-.5|0.25|.5|1");
    assert_eq!(tool(SortByLengthAscending, &["ccc", "a", "bb", "dd", ""]), "|a|bb|dd|ccc");
    assert_eq!(tool(SortByLengthDescending, &["a", "ccc", "bb", "dd"]), "ccc|bb|dd|a");
    assert_eq!(tool(SortByLengthAscending, &["abc", "🙂🙂"]), "🙂🙂|abc");
    assert_eq!(tool(RemoveDuplicates, &["a", "b", "a", "", "b", ""]), "a|b|");
    assert_eq!(tool(RemoveConsecutiveDuplicates, &["a", "a", "b", "a", "a", "a"]), "a|b|a");
    assert_eq!(tool(RemoveEmptyLines, &["a", "", " ", "b", ""]), "a| |b");
    assert_eq!(tool(RemoveBlankLines, &["a", "", " \t", "b", ""]), "a|b");
    assert_eq!(tool(TrimTrailing, &[" a b \t", "\t c", "  "]), " a b|\t c|");
    assert_eq!(tool(TrimLeading, &[" a b \t", "\t c", "  "]), "a b \t|c|");
    assert_eq!(tool(TrimBoth, &[" a b \t", "\t c", "  "]), "a b|c|");
    assert_eq!(tool(TrimTrailing, &["a\u{a0}"]), "a\u{a0}");
    assert_eq!(tool(Join, &["a", "  b", "c  ", "d", "", "e"]), "a b c  d e");
    assert_eq!(tool(Reverse, &["1", "2", "3"]), "3|2|1");
    assert!(apply_tool(SortAscending, &[]).is_empty() && apply_tool(Join, &[]).len() == 1);
}

#[test]
fn tools_on_a_document() {
    let run = |text: &str, sels: &[Selection], t: LineTool, want: &str, want_sels: &[Selection]| is(text, sels, &move |v, s| line_tool(v, s, 0, t), want, want_sels);
    run("c\nb\na\nz", &[s(0, 6)], SortAscending, "a\nb\nc\nz", &[s(0, 5)]);
    run("c\nb\na\n", &[c(1)], SortAscending, "a\nb\nc\n", &[c(1)]);
    run("c\r\nb\r\na", &[c(0)], SortAscending, "a\r\nb\r\nc", &[c(0)]);
    run("b\r\na\nc\r\n", &[c(0)], SortAscending, "a\r\nb\nc\r\n", &[c(0)]);
    run("a\nb", &[c(0)], Reverse, "b\na", &[c(0)]);
    assert!(line_tool(&StrView::new("a\nb\nc"), &[c(0)], 0, SortAscending).edits.is_empty());
    run("b\na\nx\nz\ny\nq", &[s(0, 3), s(6, 9)], SortAscending, "a\nb\nx\ny\nz\nq", &[s(0, 3), s(6, 9)]);
    run("b\na\nc", &[s(0, 4)], SortAscending, "a\nb\nc", &[s(0, 3)]);
    run("a\n\nb\n  \nc\n", &[c(0)], RemoveEmptyLines, "a\nb\n  \nc\n", &[c(0)]);
    run("a\n\n\n", &[c(0)], RemoveBlankLines, "a\n", &[c(0)]);
    let empty = line_tool(&StrView::new("\n\n"), &[c(0)], 0, RemoveEmptyLines);
    assert!(apply("\n\n", &empty.edits).len() <= 1);
    run("a\nb\nc\nd", &[c(2)], Join, "a\nb c\nd", &[c(2)]);
    run("a\nb\nc\nd", &[s(0, 5)], Join, "a b c\nd", &[s(0, 5)]);
    run("a\nb\nc", &[c(4)], Join, "a\nb\nc", &[c(4)]);
    run("a  \n b\n", &[c(0)], TrimTrailing, "a\n b\n", &[c(0)]);
    run("tab\tcolumn\n", &[c(0)], TrimLeading, "tab\tcolumn\n", &[c(0)]);
    run("é\nz\na", &[c(0)], SortAscending, "a\nz\né", &[c(0)]);
    // A caret keeps its place in bytes, but is never inside a letter.
    run("éé\nzz\n", &[c(4)], SortAscending, "zz\néé\n", &[c(3)]);
    run("🙂🙂\nzz\n", &[c(8)], SortAscending, "zz\n🙂🙂\n", &[c(7)]);
    run("b\na\n", &[c(1)], SortAscending, "a\nb\n", &[c(1)]);
}

#[test]
fn cases() {
    let t = transform_case;
    assert_eq!(t(Title, "hello WORLD, it's a dog-friendly o'clock"), "Hello World, It's A Dog-Friendly O'clock");
    assert_eq!(t(Title, "élan vital über 3rd"), "Élan Vital Über 3rd");
    assert_eq!(t(Sentence, "hELLO there. how ARE you? fine!\nnew line. ok"), "Hello there. How are you? Fine!\nNew line. Ok");
    assert_eq!(t(Sentence, "  leading space"), "  Leading space");
    assert_eq!(t(Invert, "Hello World 123 é"), "hELLO wORLD 123 É");
    assert_eq!(t(Invert, &t(Invert, "MiXed Case")), "MiXed Case");
    assert!(t(Title, "").is_empty() && t(Invert, "").is_empty());
    assert_eq!(t(Title, "🙂 smile 𐐨x"), "🙂 Smile 𐐀x");
}
