//! The page goes along with the text: what test_markdown_sync.cpp and test_markdown_blocks.cpp of the original check.
use euklid_preview::page::{Page, Theme};
use std::time::{Duration, Instant};

/// Sections with a heading, paragraphs, a list, a quote, a table and two pieces of code, and the lines of the headings.
fn document(sections: usize) -> (String, Vec<usize>) {
    let (mut text, mut headings) = (String::new(), vec![]);
    for n in 0..sections {
        headings.push(text.matches('\n').count());
        text += &format!(
            "## Section {n}\n\nFirst paragraph of section {n}, long enough to be worth reading and wrapping on a narrow page.\nSecond line of it.\n\n\
             - item one\n- item two\n- item three\n\n> a quoted remark\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```cpp\nint a = 1;\nint b = 2;\n```\n\n```sh\necho done\n```\n\nClosing paragraph.\n\n"
        );
    }
    (text, headings)
}
fn page(text: &str, width: u32) -> Page {
    let mut p = Page::new(Theme::plain(), || {});
    p.set_blocks(euklid_preview::markdown::parse(text));
    p.resize(width, 500, 1.0);
    while p.work(Duration::from_secs(1)) {}
    p
}
/// How far the page can go.
fn most(p: &Page) -> f64 {
    (p.content_height() - 500.0).max(0.0)
}

#[test]
fn a_heading_comes_to_the_top() {
    let (text, headings) = document(60);
    let mut p = page(&text, 700);
    for n in [0, 1, 7, 30, 59] {
        p.scroll_to_line(headings[n] as f64);
        if p.scroll() >= most(&p) - 1.0 {
            continue;
        }
        let near = (0..40).find_map(|y| p.anchor_at(y as f32).filter(|a| a.ends_with(&format!("section-{n}"))).map(|_| y));
        assert!(near.is_some(), "section {n} is not within 40 px of the top");
    }
    // After the width changed it is so again, and what was at the top stays there.
    p.scroll_to_line(headings[10] as f64);
    let wide = p.scroll();
    p.resize(380, 500, 1.0);
    while p.work(Duration::from_secs(1)) {}
    assert!((p.top_line().unwrap() - headings[10] as f64).abs() < 2.0, "{:?}", p.top_line());
    p.scroll_to_line(headings[10] as f64);
    assert!(p.scroll() > wide && (0..40).any(|y| p.anchor_at(y as f32).is_some_and(|a| a.ends_with("section-10"))));
}

#[test]
fn forward_and_back() {
    let (text, headings) = document(60);
    // With front matter in front, its lines count too.
    for (before, front) in [(0, ""), (4, "---\ntitle: A\ntags: [x]\n---\n")] {
        let mut p = page(&format!("{front}{text}"), 700);
        let mut last = -1.0;
        for line in (0..headings[59] + before).step_by(7) {
            p.scroll_to_line(line as f64);
            assert!(p.scroll() >= last, "it goes back at line {line}");
            last = p.scroll();
            if last > 0.0 && last < most(&p) - 1.0 {
                let back = p.top_line().unwrap();
                assert!((back - line as f64).abs() < 2.5, "line {line} came back as {back}");
            }
        }
        p.scroll_to_line(0.0);
        assert_eq!(p.scroll(), 0.0);
        p.scroll_to_line(1e6);
        assert!((p.scroll() - most(&p)).abs() < 1.0, "a line past the end is the bottom: {} of {}", p.scroll(), most(&p));
        p.scroll_to_line(-5.0);
        assert_eq!(p.scroll(), 0.0);
        // A double click near the top leads to a line near the one that was asked for.
        p.scroll_to_line((headings[20] + before) as f64);
        let at = p.line_at(12.0).unwrap();
        assert!((headings[20] + before..headings[20] + before + 6).contains(&at), "{at} for {}", headings[20] + before);
    }
}

#[test]
fn no_headings_and_nothing_at_all() {
    let mut p = page(&format!("Just text without headings.\n\n{}", "More text in a paragraph.\n\n".repeat(200)), 700);
    p.scroll_to_line(100.0);
    let middle = p.scroll();
    p.scroll_to_line(300.0);
    assert!(middle > 0.0 && p.scroll() > middle);
    let mut p = page("", 700);
    p.scroll_to_line(3.0);
    assert_eq!(p.scroll(), 0.0);
    assert!(p.line_at(5.0).is_none());
}

#[test]
fn a_long_document_is_followed_fast() {
    let (text, _) = document(400);
    let mut p = page(&text, 700);
    let began = Instant::now();
    for i in 0..200 {
        p.scroll_to_line((i * 40) as f64);
    }
    let took = began.elapsed();
    assert!(took < Duration::from_millis(500), "200 steps took {took:?}");
}
