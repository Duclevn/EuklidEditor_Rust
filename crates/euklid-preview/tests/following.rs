//! The page goes along with the text: what test_markdown_sync.cpp and test_markdown_blocks.cpp of the original check.
use euklid_preview::page::{Look, Page, Theme};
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

/// Much of the same small thing. 1.1.1 shows a text of more than 20,000 lines without a layout, since that took minutes.
#[test]
fn many_small_things() {
    let kinds = [
        "# a\n", "a\n\n", "- a\n", "> a\n", "|a|b|\n|-|-|\n|1|2|\n\n", "```\na\n```\n", "    a\n", "[a](b) ", "`a` ", "**a** ", "![a](b)\n", "a\\\n", "$a$ ", "$$a$$\n\n",
        "[^1]\n\n[^1]: a\n\n", "---\n", "<b>a</b> ", "<div>\n\na\n\n</div>\n\n", "~~a~~ ", "> > > a\n\n", "- a\n  - b\n    - c\n", "&amp; ", "https://a.b/c ", "\u{1F600}**a**", "| a ", "*a_ ",
        // One block with many lines.
        "|a|b|\n|-|-|\n+|1|2|\n", "```rust\n+let a = 1;\n", "```\n+a\n", "1. a\n\n", "<ul>\n+<li>a</li>\n",
    ];
    let size = std::env::var("EUKLID_BYTES").map_or(1 << 18, |n| n.parse().unwrap());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                while let Some(k) = kinds.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let (first, more) = k.split_once('+').unwrap_or(("", k));
                    let text = first.to_owned() + &more.repeat(size / more.len());
                    let began = Instant::now();
                    let blocks = euklid_preview::markdown::parse(&text);
                    let read = began.elapsed();
                    let mut p = Page::new(Theme::plain(), || {});
                    p.set_blocks(blocks);
                    p.resize(700, 500, 1.0);
                    // What is in view comes first, and the rest while nothing else is to be done.
                    p.work(Duration::from_millis(100));
                    let seen = began.elapsed();
                    println!("{k:28?} read {read:9.2?} seen {seen:9.2?}");
                    assert!(seen < Duration::from_secs(5), "{k:?} took {seen:?}");
                }
            });
        }
    });
}

/// A long list stands in pieces; nothing shows where one ends.
#[test]
fn a_long_list_is_one_list() {
    for (loose, end) in [(false, "\n"), (true, "\n\n")] {
        for look in [Look::Page, Look::Plain, Look::Reader] {
            let make = |n: usize| (0..n).map(|i| format!("{}. item {i}{end}", i + 1)).collect::<String>();
            let height = |n: usize| {
                let mut p = Page::new(Theme::plain(), || {});
                p.set_look(look);
                p.set_blocks(euklid_preview::markdown::parse(&make(n)));
                p.resize(700, 500, 1.0);
                while p.work(Duration::from_secs(1)) {}
                p
            };
            // 200 stand in one piece, 1000 in ten.
            let (one, many) = (height(200), height(1000));
            let each = (one.content_height() - height(100).content_height()) / 100.0;
            assert!((many.content_height() - one.content_height() - each * 800.0).abs() < 1.0, "{loose}: {} {} {each}", one.content_height(), many.content_height());
            let mut p = many;
            p.select_all();
            let text = p.selected_text().unwrap();
            assert_eq!(text.lines().filter(|l| !l.is_empty()).count(), 1000);
            assert!(!text.contains("\n\n") , "a line between the items");
        }
    }
}

/// Each letter typed into Find looks from where the search began, not from the place that the letters before it led to.
/// A page that no window has shown yet has no width. Looking for something in it went round for ever.
#[test]
fn a_page_without_a_width_is_looked_through_later() {
    let mut p = Page::new(Theme::plain(), || {});
    p.set_blocks(euklid_preview::markdown::parse(&document(30).0));
    let f = euklid_core::find::Finder::new("remark", Default::default()).unwrap();
    assert_eq!(p.find(Some(&f)), 0);
    p.select_all();
    p.resize(700, 500, 1.0);
    assert_eq!((p.found_count(), p.found_at()), (30, 0));
}

/// A folded block holds less text than when it was chosen or looked through.
#[test]
fn what_is_chosen_and_found_goes_with_the_folds() {
    let text = "before\n\n<details open><summary>More</summary>\n\nngôn ngữ word ngôn ngữ\n\n</details>\n\nword after";
    let mut p = page(text, 700);
    p.select_all();
    let all = p.selected_text().unwrap();
    assert!(all.contains("ngôn ngữ"));
    p.fold_all(false);
    while p.work(Duration::from_secs(1)) {}
    let left = p.selected_text().unwrap();
    assert!(left.contains("More") && !left.contains("ngôn"), "{left}");
    p.paint(&mut euklid_paint::Canvas::new(&mut vec![0; 700 * 500 * 4], 700, 500));

    let mut p = page(text, 700);
    p.find(Some(&euklid_core::find::Finder::new("word", Default::default()).unwrap()));
    assert_eq!(p.found_count(), 2);
    let id = (0..500).find_map(|y| match p.action_at(30.0, y as f32) { Some(euklid_preview::page::Action::Fold(id)) => Some(id), _ => None });
    p.fold(id.expect("a place to fold"));
    assert_eq!(p.found_count(), 1);
    p.show_found();
    p.paint(&mut euklid_paint::Canvas::new(&mut vec![0; 700 * 500 * 4], 700, 500));
}

#[test]
fn find_goes_on_from_where_it_began() {
    use euklid_core::find::{Finder, Options};
    let text = format!("start\n\nname\n\n{0}nab\n\n{0}namely\n\n{0}", "filler\n\n".repeat(60));
    let mut p = page(&text, 700);
    let look = |p: &mut Page, t: &str| {
        p.find(Some(&Finder::new(t, Options::default()).unwrap()));
        p.show_found();
        (p.found_at(), p.found_count(), p.scroll())
    };
    assert_eq!(look(&mut p, "n").0, 0);
    let nab = look(&mut p, "nab");
    assert!(nab.2 > 500.0, "{nab:?}");
    // Two letters less: back to the first one.
    let (at, count, scroll) = look(&mut p, "na");
    assert_eq!((at, count), (0, 3));
    assert!(scroll < 200.0, "{scroll}");
    // After a step, or when the page was scrolled, it goes on from there.
    p.find_step(true);
    let there = p.scroll();
    assert_eq!((look(&mut p, "nab").0, p.scroll()), (0, there));
    p.scroll_to(1e6);
    assert_eq!(look(&mut p, "nam").0, 0, "around the end");
}
