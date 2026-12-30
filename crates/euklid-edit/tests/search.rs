//! The find bar's work on a text, with the cases of 1.1.1's `test_find_replace.cpp`.
use euklid_core::find::{Finder, Options};
use euklid_core::line_commands::TextView;
use euklid_edit::search::{matches, Search, MOST_COUNTED};
use euklid_edit::{Document, Edit, EditorTheme, View};
use std::ops::Range;
use std::rc::Rc;

struct Bar {
    s: Search,
    v: View,
    query: String,
    o: Options,
    with: String,
}
impl Bar {
    fn new(text: &str) -> Bar {
        let v = View::new(Document::new(text).shared(), euklid_edit::Options::default(), Rc::new(EditorTheme::default()));
        let mut b = Bar { s: Search::default(), v, query: String::new(), o: Options::default(), with: String::new() };
        b.s.begin(&mut b.v);
        b
    }
    fn regex(text: &str, query: &str, with: &str) -> Bar {
        let mut b = Bar::new(text);
        b.o.regex = true;
        b.with = with.into();
        b.ask(query);
        b
    }
    fn plain(text: &str, query: &str, with: &str) -> Bar {
        let mut b = Bar::new(text);
        b.with = with.into();
        b.ask(query);
        b
    }
    fn ask(&mut self, query: &str) {
        self.query = query.into();
        self.s.set_finder(Finder::new(query, self.o));
    }
    fn text(&self) -> String {
        self.v.document().borrow().text()
    }
    fn next(&mut self) -> String {
        self.s.step(&mut self.v, true).text
    }
    fn previous(&mut self) -> String {
        self.s.step(&mut self.v, false).text
    }
    fn one(&mut self) -> String {
        let with = self.with.clone();
        self.s.replace(&mut self.v, &with).text
    }
    fn all(&mut self) -> String {
        let with = self.with.clone();
        self.s.replace_all(&mut self.v, &with).text
    }
    fn at(&self) -> Range<usize> {
        let s = self.v.main_selection();
        s.start()..s.end()
    }
    /// An edit made elsewhere.
    fn edit(&mut self, at: usize, removed: usize, new: &str) {
        self.v.document().borrow_mut().change(&[Edit::new(at, removed, new)]);
        self.v.sync();
    }
}

#[test]
fn what_is_put_in_is_not_looked_through_and_is_one_step() {
    let mut b = Bar::plain("a-a", "a", "aa");
    assert_eq!(b.all(), "Replaced 2 occurrences");
    assert_eq!(b.text(), "aa-aa");
    b.v.undo();
    assert_eq!(b.text(), "a-a");
}

#[test]
fn groups() {
    let mut b = Bar::regex("12", r"(\d)(\d)", "$2$1");
    b.all();
    assert_eq!(b.text(), "21");
    let mut b = Bar::regex("abcdefghij αb", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "$10${1}$2");
    b.all();
    assert_eq!(b.text(), "jab αb");
    b.with = "B".into();
    b.ask(r"(?<=\p{Greek})b");
    b.all();
    assert_eq!(b.text(), "jab αB");
}

#[test]
fn too_much_is_refused_before_the_text_changes() {
    let long = "a".repeat(65536);
    let mut b = Bar::regex(&long, "(a+)", &"$1".repeat(257));
    assert_eq!(b.all(), "Replacement exceeds 16 MiB");
    assert!(b.text() == long && !b.v.document().borrow().can_undo());
    assert_eq!(b.one(), "Replacement exceeds 16 MiB");
    assert!(b.text() == long);
}

#[test]
fn the_dialect() {
    let ten = "aaaaaaaaaa";
    let mut b = Bar::regex(ten, "(a)(a)(a)(a)(a)(a)(a)(a)(a)(a)", "");
    assert_eq!(b.next(), "1 of 1");
    b.ask(r"\Q(a)\E");
    assert_eq!(b.next(), "No results");
    b.ask("(a");
    let said = b.s.step(&mut b.v, true);
    assert!(said.error && said.text.contains("not valid"), "{said:?}");
    b.v.select(0, 0);
    b.ask("[[:alpha:]()](a)(a)(a)(a)(a)(a)(a)(a)(a)");
    assert_eq!(b.next(), "1 of 1");
    assert_eq!(b.at(), 0..10);
}

#[test]
fn empty_matches() {
    for (text, query, with, after) in [
        ("a\nb", "$", "!", "a!\nb!"),
        ("a\n", "$", "!", "a!\n!"),
        ("🧪", "$", "!", "🧪!"),
        ("🧪", "(?=🧪)", "X", "X🧪"),
        ("a\r\nb", "$", "!", "a!\r\nb!"),
        ("", r"\B$", "empty", "empty"),
        ("a\n", r"\B$", "X", "a\nX"),
        ("", r"[[:alpha:]\b]*$", "class", "class"),
        ("", "^$", "empty", "empty"),
    ] {
        let mut b = Bar::regex(text, query, with);
        let said = b.all();
        assert_eq!(b.text(), after, "{query} in {text:?}: {said}");
    }
    let mut b = Bar::regex("a\n", "$", "");
    for at in [1, 2, 1] {
        b.next();
        assert_eq!(b.at(), at..at);
    }
    for (text, at, query, with, after) in [("a\n", 2, r"\b$", "X", "aX\n"), ("a", 1, "(a)|$", "$1$1X", "aX"), ("a", 1, r"\b$", "X", "aX")] {
        let mut b = Bar::regex(text, query, with);
        b.v.select(at, at);
        b.one();
        assert_eq!(b.text(), after, "{query}");
    }
    for (text, query) in [("!", r"\b$"), ("a", r"\B$")] {
        let mut b = Bar::regex(text, query, "");
        b.v.select(1, 1);
        assert_eq!(b.next(), "No results", "{query}");
    }
    // An empty match that is gone is not replaced.
    let mut b = Bar::regex("a", "(?=a)", "X");
    b.next();
    b.edit(0, 1, "");
    b.one();
    assert_eq!(b.text(), "");
    // One after the other, each once.
    let mut b = Bar::regex("ab\nc", "^|$", "|");
    for _ in 0..4 {
        b.one();
    }
    assert_eq!(b.text(), "|ab|\n|c|");
}

#[test]
fn replacing_one_after_the_other() {
    // A selection that is no match is left alone; the next match is replaced.
    let mut b = Bar::plain("aa bb", "aa", "X");
    b.v.select(3, 5);
    b.one();
    assert_eq!(b.text(), "X bb");
    let mut b = Bar::plain("a-a", "a", "aa");
    b.next();
    assert_eq!(b.one(), "1 of 1".replace("1 of 1", "3 of 3"));
    assert_eq!((b.text().as_str(), b.at()), ("aa-a", 3..4));
}

#[test]
fn there_and_back() {
    let mut b = Bar::plain("a\n", "a", "");
    b.v.select(2, 2);
    b.previous();
    assert_eq!(b.at(), 0..1);
    let mut b = Bar::plain("aa", "a", "");
    b.next();
    b.next();
    b.previous();
    assert_eq!(b.at(), 0..1);
    let mut b = Bar::plain("x x x", "x", "");
    b.next();
    b.previous();
    assert_eq!(b.at(), 4..5);
    b.next();
    assert_eq!(b.at(), 0..1);
    // From within a match, back goes to its start.
    let mut b = Bar::plain("foo foo", "foo", "");
    b.v.select(6, 6);
    b.previous();
    assert_eq!(b.at(), 4..7);
}

#[test]
fn counting() {
    let mut b = Bar::plain("one two one two one", "one", "");
    assert_eq!(b.s.count(&mut b.v).text, "3 results");
    assert_eq!(b.at(), 0..0);
    assert_eq!((b.next(), b.next()), ("1 of 3".into(), "2 of 3".into()));
    assert_eq!(b.at(), 8..11);
    let mut b = Bar::new("One one oneself");
    b.o = Options { case_sensitive: true, whole_word: true, regex: false };
    b.ask("one");
    assert_eq!(b.next(), "1 of 1");
    b.ask("zzz");
    assert_eq!(b.next(), "No results");
    b.ask("");
    assert_eq!((b.next().as_str(), b.all().as_str(), b.s.bookmark(&mut b.v).text.as_str()), ("Type to search", "Type to search", "Type to search"));
}

#[test]
fn typing_looks_from_where_it_began() {
    let mut b = Bar::new("ab foo abc abd");
    b.v.select(3, 3);
    b.s.anchor_here(&b.v);
    for (query, at) in [("a", 7..8), ("abd", 11..14), ("ab", 7..9), ("abq", 7..9), ("foo", 3..6), ("ab foo", 0..6)] {
        b.ask(query);
        b.s.typed(&mut b.v);
        assert_eq!(b.at(), at, "{query}");
    }
}

#[test]
fn an_edit_moves_nothing_but_the_count() {
    let mut b = Bar::plain("alpha foo\nbeta\ngamma foo\ndelta", "foo", "");
    b.v.select(30, 30);
    b.v.insert_text("X");
    b.edit(31, 0, " foo");
    assert_eq!(b.s.count(&mut b.v).text, "3 results");
    assert_eq!(b.at(), 31..31);
}

const FIVE: &str = "foo 1\nfoo 2\nfoo 3\nfoo 4\nfoo 5\n";

#[test]
fn a_part_of_the_text() {
    let mut b = Bar::plain(FIVE, "foo", "quux");
    assert_eq!(b.next(), "1 of 5");
    b.v.select(6, 17);
    assert_eq!(b.s.limit(&mut b.v, true).text, "2 results");
    for (said, at) in [("1 of 2", 6), ("2 of 2", 12), ("1 of 2", 6)] {
        assert_eq!((b.next().as_str(), b.at().start), (said, at));
    }
    assert_eq!(b.previous(), "2 of 2");
    // It follows an edit above it.
    b.edit(0, 0, "zzz\n");
    assert!(b.next().ends_with("of 2"));
    assert_eq!(b.s.scope(), Some(&(10..21)));
    // A match only partly inside is none.
    let mut b = Bar::plain(FIVE, "foo", "quux");
    b.v.select(7, 17);
    b.s.limit(&mut b.v, true);
    assert_eq!(b.next(), "1 of 1");
    // Replace All stays inside, and the part grows with it.
    let mut b = Bar::plain(FIVE, "foo", "quux");
    b.v.select(6, 17);
    b.s.limit(&mut b.v, true);
    assert_eq!(b.all(), "Replaced 2 occurrences");
    assert_eq!(b.text(), "foo 1\nquux 2\nquux 3\nfoo 4\nfoo 5\n");
    b.ask("quux");
    assert_eq!(b.next(), "1 of 2");
    b.v.undo();
    assert_eq!(b.text(), FIVE);
    b.ask("foo");
    b.s.limit(&mut b.v, false);
    assert!(b.next().ends_with("of 5"));
    // Nothing selected, nothing to limit to.
    b.v.select(3, 3);
    let said = b.s.limit(&mut b.v, true);
    assert!(said.error && said.text == "Select text first" && b.s.scope().is_none());
    // Another text, or another tab, starts without it.
    b.v.select(6, 17);
    b.s.limit(&mut b.v, true);
    b.s.begin(&mut b.v);
    assert!(b.s.scope().is_none());
}

#[test]
fn a_match_at_the_end_of_the_part() {
    let mut b = Bar::plain("aa aa aa", "aa", "bbb");
    b.v.select(0, 5);
    b.s.limit(&mut b.v, true);
    assert_eq!(b.one(), "2 of 2".replace("2 of 2", "1 of 1"));
    assert_eq!(b.one(), "No results");
    assert_eq!((b.text().as_str(), b.s.scope()), ("bbb bbb aa", Some(&(0..7))));
    b.one();
    assert_eq!(b.text(), "bbb bbb aa");
}

#[test]
fn bookmarks() {
    let lines = |b: &Bar| b.v.document().borrow().bookmarks().collect::<Vec<_>>();
    let mut b = Bar::plain("foo\nbar\nfoo foo\nbar\nfoo\n", "foo", "");
    assert_eq!(b.s.bookmark(&mut b.v).text, "Bookmarked 3 lines");
    assert_eq!(lines(&b), [0, 2, 4]);
    b.v.document().borrow_mut().clear_bookmarks();
    b.v.select(0, 11);
    b.s.limit(&mut b.v, true);
    b.s.bookmark(&mut b.v);
    assert_eq!(lines(&b), [0, 2]);
    b.v.document().borrow_mut().clear_bookmarks();
    b.s.limit(&mut b.v, false);
    b.ask("nothing");
    assert_eq!(b.s.bookmark(&mut b.v).text, "No results");
    b.o.regex = true;
    b.ask("(");
    assert!(b.s.bookmark(&mut b.v).error && lines(&b).is_empty());
    b.ask("^");
    b.s.bookmark(&mut b.v);
    assert_eq!(lines(&b).len(), 6);
}

#[test]
fn more_than_are_counted_are_still_found() {
    let n = MOST_COUNTED + 500;
    let mut b = Bar::plain(&"x\n".repeat(n), "x", "y");
    assert_eq!(b.s.count(&mut b.v).text, "9999+ results");
    let near = 2 * (n - 3);
    b.v.select(near, near);
    b.next();
    b.next();
    assert_eq!(b.at(), near + 2..near + 3);
    b.previous();
    assert_eq!(b.at(), near..near + 1);
    b.next();
    b.next();
    b.next();
    assert_eq!((b.at(), b.next().as_str()), (0..1, "2 of 9999+"));
    b.v.select(0, 1);
    b.previous();
    assert_eq!(b.at().start, 2 * (n - 1));
    assert_eq!(b.all(), format!("Replaced {n} occurrences"));
    assert_eq!(b.text(), "y\n".repeat(n));
}

/// Numbers without a crate.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Every match as a text of lines has them.
fn plainly(text: &str, f: &Finder, within: &Range<usize>) -> Vec<Range<usize>> {
    let doc = Document::new(text);
    let b = doc.buffer();
    (0..b.line_count())
        .flat_map(|l| f.ranges(&b.line_text(l)).into_iter().map(move |r| (l, r)))
        .map(|(l, r)| b.line_start(l) + r.start..b.line_start(l) + r.end)
        .filter(|r| r.start >= within.start && r.end <= within.end)
        .collect()
}

#[test]
fn whatever_is_done_the_bar_tells_the_truth() {
    let words = ["foo", "Foo", "fo", "o", "ư", "ệ", "🧪", " ", "\n", "\r\n", "x", "foofoo", "\t", "\r"];
    let queries = ["foo", "o", "^", "$", "fo+", "f(o)o|x", r"\bfoo\b", "ệ", r"\s", ""];
    let withs = ["", "bar", "foo", "$0$0", "ồ", "\n"];
    for seed in 1..=120u64 {
        let mut d = Dice(seed * 7_919);
        let some = |d: &mut Dice, n: usize| (0..d.roll(n)).map(|_| words[d.roll(words.len())]).collect::<String>();
        let mut b = Bar::regex(&some(&mut d, 60), "foo", "bar");
        for step in 0..60 {
            let before = b.text();
            let floor = |mut at: usize| {
                while !before.is_char_boundary(at) || (at > 0 && at < before.len() && before.as_bytes()[at - 1] == b'\r' && before.as_bytes()[at] == b'\n') {
                    at -= 1;
                }
                at
            };
            let (x, y) = (floor(d.roll(before.len() + 1)), floor(d.roll(before.len() + 1)));
            let what = d.roll(10);
            let was = b.at();
            let said = match what {
                0 => {
                    let new = some(&mut d, 4);
                    b.edit(x.min(y), x.max(y) - x.min(y), &new);
                    b.s.count(&mut b.v).text
                }
                1 => {
                    b.v.select(x, y);
                    b.s.count(&mut b.v).text
                }
                2 => {
                    let q = queries[d.roll(queries.len())];
                    b.ask(q);
                    b.s.typed(&mut b.v).text
                }
                3 => {
                    let on = b.s.scope().is_none();
                    b.s.limit(&mut b.v, on).text
                }
                4 | 5 => b.next(),
                6 => b.previous(),
                7 => {
                    b.with = withs[d.roll(withs.len())].into();
                    b.one()
                }
                8 => b.all(),
                _ => {
                    b.v.undo();
                    b.s.count(&mut b.v).text
                }
            };
            let text = b.text();
            let place = format!("seed {seed}, step {step}, {what}, {:?} in {before:?}, now {text:?}: {said}", b.query);
            let Ok(f) = Finder::new(&b.query, b.o) else { continue };
            let within = b.s.scope().cloned().unwrap_or(0..text.len());
            assert!(within.start <= within.end && within.end <= text.len(), "{place}: {within:?}");
            let found = plainly(&text, &f, &within);
            assert_eq!(matches(b.v.document().borrow().buffer(), &f, within.clone(), usize::MAX), found, "{place}");
            let (n, now) = (found.len(), b.at());
            let at = found.iter().position(|r| *r == now);
            let counted = match (n, at) {
                (0, _) => "No results".to_owned(),
                (_, Some(i)) => format!("{} of {n}", i + 1),
                (1, None) => "1 result".into(),
                _ => format!("{n} results"),
            };
            assert!(said == counted || said.starts_with("Replaced") || said == "Select text first", "{place}, not {counted}");
            match what {
                4..=6 if n > 0 => {
                    let i = at.unwrap_or_else(|| panic!("no match is selected: {place}"));
                    let from = plainly(&before, &f, &within).iter().position(|r| *r == was);
                    let expected = match (from, what) {
                        (Some(k), 6) => (k + n - 1) % n,
                        (Some(k), _) => (k + 1) % n,
                        (None, 6) => found.iter().rposition(|r| r.start < was.start).unwrap_or(n - 1),
                        (None, _) => found.iter().position(|r| r.start >= was.end).unwrap_or(0),
                    };
                    // A caret that no search has put there is no match yet.
                    assert!(i == expected || (was.is_empty() && what != 6 && found[i] == was), "{i}, not {expected}: {place}, from {was:?}");
                }
                7 => {
                    // One match at most is another text now, and all around it is as it was.
                    let scope = plainly(&before, &f, &(0..before.len()));
                    let same = text == before || scope.iter().any(|r| text.starts_with(&before[..r.start]) && text.ends_with(&before[r.end..]));
                    assert!(same, "{place}");
                }
                _ => {}
            }
        }
    }
}
