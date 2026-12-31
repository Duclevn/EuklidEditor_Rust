//! Long random sequences of what a person can do, checked after each step against a plain string and against a fresh start.
//! `EUKLID_ROUNDS` sets how many sequences run; a failure names the seed, and `EUKLID_SEED` runs that one again.

use std::path::PathBuf;
use euklid_core::languages;
use euklid_core::line_commands::{CaseTransform, Edit, LineTool, Selection, TextView};
use euklid_edit::*;
use euklid_paint::{Canvas, Surface};
use std::rc::Rc;

struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a, T: ?Sized>(&mut self, v: &[&'a T]) -> &'a T {
        v[self.below(v.len())]
    }
}

const BITS: [&str; 34] = [
    "a", "b", " ", "  ", "\t", "\n", "\r\n", "\r", "\n\n", "é", "ế", "e\u{302}\u{301}", "Đường", "😀", "👩‍💻", "漢字", "word", "foo.bar", "(", ")", "{", "}", "\"", "/*", "*/",
    "// x", "# h", "- [ ] t", "| a | b |", "1. ", "```", "\u{2028}", "\u{feff}", "\0",
];

fn text(d: &mut Dice, parts: usize) -> String {
    (0..d.below(parts)).map(|_| d.pick(&BITS)).collect()
}

/// Names the seed when a run ends in a fault.
struct Named(u64);
impl Drop for Named {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("EUKLID_SEED={}", self.0);
        }
    }
}

fn runs(rounds: usize, f: impl Fn(u64, &mut Dice)) {
    let set = |n: &str| std::env::var(n).ok().and_then(|v| v.parse::<u64>().ok());
    if let Some(seed) = set("EUKLID_SEED") {
        let _name = Named(seed);
        return f(seed, &mut Dice(seed));
    }
    let rounds = set("EUKLID_ROUNDS").unwrap_or(rounds as u64);
    for i in 1..=rounds {
        let seed = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let _name = Named(seed);
        f(seed, &mut Dice(seed));
    }
}

/// The starts of the lines of a text: LF, CR LF and a lone CR end one, and nothing else does.
fn starts(t: &str) -> Vec<usize> {
    let b = t.as_bytes();
    let mut v = vec![0];
    for i in 0..b.len() {
        if b[i] == b'\n' || (b[i] == b'\r' && b.get(i + 1) != Some(&b'\n')) {
            v.push(i + 1);
        }
    }
    v
}

#[test]
fn a_buffer_is_a_string() {
    runs(150, |seed, d| {
        let mut s = text(d, 60);
        let mut b = Buffer::new(&s);
        for step in 0..60 {
            let at = |d: &mut Dice, s: &str| {
                let mut p = d.below(s.len() + 1);
                while !s.is_char_boundary(p) {
                    p -= 1;
                }
                p
            };
            let (x, y) = (at(d, &s), at(d, &s));
            let (x, y) = (x.min(y), x.max(y).min(x.min(y) + 40));
            let y = (0..=y).rev().find(|&y| s.is_char_boundary(y)).unwrap().max(x);
            if d.below(3) == 0 {
                b.remove(x, y);
                s.replace_range(x..y, "");
            } else {
                let t = text(d, 6);
                b.insert(x, &t);
                s.insert_str(x, &t);
            }
            let say = || format!("seed {seed} step {step} {s:?}");
            assert_eq!(b.rope().to_string(), s, "{}", say());
            let v = starts(&s);
            assert_eq!(b.line_count(), v.len(), "{}", say());
            for (i, &from) in v.iter().enumerate() {
                let next = v.get(i + 1).copied().unwrap_or(s.len());
                let line = s[from..next].trim_end_matches(['\n', '\r']);
                // One line has one break at its end.
                let end = from + if next > from && i + 1 < v.len() { s[from..next].strip_suffix("\r\n").or(s[from..next].strip_suffix(['\n', '\r'])).unwrap().len() } else { next - from };
                assert_eq!((b.line_start(i), b.line_next(i), b.line_end(i)), (from, next, end), "line {i} {line:?} {}", say());
                assert_eq!(b.line_text(i), s[from..end]);
            }
            for p in 0..=s.len() {
                assert_eq!(b.line_at(p), v.partition_point(|&x| x <= p) - 1, "at {p} {}", say());
                let f = b.floor(p);
                assert!(s.is_char_boundary(f) && f <= p && p - f < 4);
            }
            // Walking by letters meets the same places both ways.
            let mut there = vec![0];
            while *there.last().unwrap() < s.len() {
                let n = b.next_grapheme(*there.last().unwrap());
                assert!(n > *there.last().unwrap() && s.is_char_boundary(n), "{}", say());
                there.push(n);
            }
            let mut back = vec![s.len()];
            while *back.last().unwrap() > 0 {
                back.push(b.prev_grapheme(*back.last().unwrap()));
            }
            back.reverse();
            assert_eq!(there, back, "{}", say());
        }
    });
}

fn sorted(v: &View) -> Vec<(usize, usize)> {
    let mut s: Vec<_> = v.selections().iter().map(|s| (s.start(), s.end())).collect();
    s.sort();
    s
}

/// One thing a person does. Gives the text that must come out where a plain rule says so.
fn act(d: &mut Dice, v: &mut View, before: &str) -> (String, Option<String>) {
    let put = |v: &View, with: &str| {
        let mut t = before.to_owned();
        for (a, b) in sorted(v).into_iter().rev() {
            t.replace_range(a..b, with);
        }
        t
    };
    match d.below(40) {
        0..=5 => {
            let t = d.pick(&["a", "é", "漢", "😀", " ", "x y"]).to_owned();
            let want = put(v, &t);
            v.insert_text(&t);
            (format!("type {t:?}"), Some(want))
        }
        6..=7 => {
            v.insert_text(d.pick(&["(", "}", "\"", "{", "#", "-", "/", "*", "`"]));
            ("type a sign".into(), None)
        }
        8..=9 => {
            v.new_line();
            ("enter".into(), None)
        }
        10..=11 => {
            let empty = v.selections().iter().all(|s| s.is_empty());
            let want = (!empty && v.selections().iter().all(|s| !s.is_empty())).then(|| put(v, ""));
            v.backspace();
            ("backspace".into(), want)
        }
        12 => {
            v.delete();
            ("delete".into(), None)
        }
        13 => {
            let m = [Motion::WordLeft, Motion::WordRight, Motion::Home, Motion::End][d.below(4)];
            v.delete_to(m);
            (format!("delete to {m:?}"), None)
        }
        14 => {
            v.tab();
            ("tab".into(), None)
        }
        15 => {
            let t = text(d, 8);
            v.paste(&t);
            (format!("paste {t:?}"), None)
        }
        16 => {
            let _ = v.cut();
            ("cut".into(), None)
        }
        17..=19 => {
            use LineCommand::*;
            let c = [MoveUp, MoveDown, CopyUp, CopyDown, Delete, InsertAbove, InsertBelow, ExpandSelection, ToggleComment, Indent, Outdent];
            let c = c[d.below(c.len())];
            v.line_command(c);
            (format!("{c:?}"), None)
        }
        20..=21 => {
            use LineTool::*;
            let t = [SortAscending, SortDescendingIgnoreCase, SortNumericAscending, SortByLengthDescending, RemoveDuplicates, RemoveEmptyLines, RemoveBlankLines, TrimTrailing, TrimLeading, TrimBoth, Join, Reverse];
            let t = t[d.below(t.len())];
            v.line_tool(t);
            (format!("{t:?}"), None)
        }
        22 => {
            use CaseTransform::*;
            v.transform_case([Upper, Lower, Title, Sentence, Invert][d.below(5)]);
            ("case".into(), None)
        }
        23 => {
            v.convert_eol([Eol::Lf, Eol::CrLf, Eol::Cr][d.below(3)]);
            ("line ends".into(), None)
        }
        24 => {
            v.add_next_occurrence();
            ("next occurrence".into(), Some(before.to_owned()))
        }
        25 => {
            v.select_all_occurrences();
            ("all occurrences".into(), Some(before.to_owned()))
        }
        26 => {
            v.add_cursor_vertically(d.below(2) == 0);
            ("cursor above or below".into(), Some(before.to_owned()))
        }
        27 => {
            v.extend_rectangle([Motion::Up, Motion::Down, Motion::Left, Motion::Right][d.below(4)]);
            ("rectangle".into(), Some(before.to_owned()))
        }
        28 => {
            v.escape();
            ("escape".into(), Some(before.to_owned()))
        }
        29 => {
            let _ = v.markdown_format_table();
            v.markdown_toggle_tasks();
            v.markdown_shift_headings(if d.below(2) == 0 { 1 } else { -1 });
            ("markdown".into(), None)
        }
        30 => {
            let l = d.below(12);
            v.toggle_fold(l);
            (format!("fold {l}"), Some(before.to_owned()))
        }
        31 => {
            let o = Options { word_wrap: d.below(2) == 0, show_whitespace: d.below(2) == 0, show_line_endings: d.below(2) == 0, auto_close: d.below(3) == 0, tab_width: 1 + d.below(8), insert_spaces: d.below(2) == 0, ..Options::default() };
            v.set_options(o);
            ("options".into(), Some(before.to_owned()))
        }
        32 => {
            v.go_to(d.below(20), d.below(20));
            ("go to".into(), Some(before.to_owned()))
        }
        _ => {
            use Motion::*;
            let m = [Left, Right, Up, Down, WordLeft, WordRight, Home, End, DocumentStart, DocumentEnd, PageUp, PageDown, ParagraphUp, ParagraphDown];
            let m = m[d.below(m.len())];
            for _ in 0..1 + d.below(3) {
                v.move_carets(m, d.below(2) == 0);
            }
            (format!("move {m:?}"), Some(before.to_owned()))
        }
    }
}

fn check(v: &mut View, say: &dyn Fn() -> String) {
    let doc = v.document().clone();
    let t = doc.borrow().text();
    assert!(!v.selections().is_empty(), "{}", say());
    let s = sorted(v);
    for w in s.windows(2) {
        assert!(w[0].1 <= w[1].0 && w[0] != w[1], "selections cross: {s:?} {}", say());
    }
    for (a, b) in s {
        assert!(b <= t.len() && t.is_char_boundary(a) && t.is_char_boundary(b), "{a}..{b} of {t:?} {}", say());
    }
    let n = doc.borrow().buffer().line_count();
    assert!(doc.borrow().bookmarks().all(|l| l < n), "{}", say());
}

#[test]
fn whatever_is_done_can_be_undone() {
    let names = ["plaintext", "markdown", "cpp", "python", "html", "yaml", "json"];
    runs(120, |seed, d| {
        let start = text(d, 80);
        let doc = Document::new(&start).shared();
        doc.borrow_mut().set_language(languages::by_id(names[d.below(names.len())]).unwrap());
        let theme = Rc::new(EditorTheme::default());
        let mut views = [View::new(doc.clone(), Options::default(), theme.clone()), View::new(doc.clone(), Options { word_wrap: true, ..Options::default() }, theme)];
        let mut screens = [Surface::default(), Surface::default()];
        let sizes = [(420, 260), (230, 300)];
        for (v, (w, h)) in views.iter_mut().zip(sizes) {
            v.resize(w, h, 1.0);
        }
        // What the text was at each depth of Undo that was seen, to know it again on the way back.
        let mut saved = start.clone();
        let mut done: Vec<String> = vec![];
        for step in 0..70 {
            let i = d.below(2);
            let before = doc.borrow().text();
            let what = match d.below(12) {
                0 => {
                    let had = doc.borrow().can_undo();
                    assert_eq!(views[i].undo(), had);
                    if had {
                        let undone = doc.borrow().text();
                        assert!(views[i].redo());
                        assert_eq!(doc.borrow().text(), before, "seed {seed}: redo after undo, after {done:?}");
                        views[i].undo();
                        assert_eq!(doc.borrow().text(), undone);
                    }
                    "undo".to_owned()
                }
                1 => {
                    views[i].redo();
                    "redo".to_owned()
                }
                2 => {
                    doc.borrow_mut().mark_saved();
                    saved = before.clone();
                    "save".to_owned()
                }
                3 => {
                    // Another program wrote the file.
                    let t = format!("{}{}", &before[..doc.borrow().buffer().floor(d.below(before.len() + 1))], text(d, 5));
                    let from = t.bytes().zip(before.bytes()).take_while(|(a, b)| a == b).count();
                    let from = (0..=from).rev().find(|&p| t.is_char_boundary(p) && before.is_char_boundary(p)).unwrap();
                    doc.borrow_mut().reload(&[Edit::new(from, before.len() - from, &t[from..])]);
                    assert_eq!(doc.borrow().text(), t);
                    saved = t;
                    "reload".to_owned()
                }
                4 => {
                    let n = doc.borrow().buffer().line_count();
                    doc.borrow_mut().toggle_bookmark(d.below(n));
                    "bookmark".to_owned()
                }
                5 => {
                    views[i].scroll_by(d.below(90) as f32 - 40.0, d.below(400) as f32 - 200.0);
                    "scroll".to_owned()
                }
                6 => {
                    let n = 1 + d.below(4);
                    let sels = (0..n)
                        .map(|_| {
                            let (a, b) = (d.below(before.len() + 1), d.below(before.len() + 1));
                            let r = doc.borrow();
                            Selection::new(r.buffer().floor(a), if d.below(2) == 0 { r.buffer().floor(a) } else { r.buffer().floor(b) })
                        })
                        .collect();
                    views[i].set_selections(sels, d.below(n));
                    "select".to_owned()
                }
                _ => {
                    let (what, want) = act(d, &mut views[i], &before);
                    if let Some(want) = want {
                        assert_eq!(doc.borrow().text(), want, "seed {seed} step {step}: {what} in {before:?}");
                    }
                    what
                }
            };
            done.push(what);
            views[1 - i].sync();
            views[i].sync();
            let say = || format!("seed {seed} step {step} from {before:?} after {:?}", &done[done.len().saturating_sub(6)..]);
            for v in &mut views {
                check(v, &say);
            }
            if !doc.borrow().is_modified() {
                assert_eq!(doc.borrow().text(), saved, "said to be saved: {}", say());
            }
            for (k, (v, (w, h))) in views.iter_mut().zip(sizes).enumerate() {
                v.resize(w, h, 1.0);
                let at = v.scroll().1.round() as i64;
                screens[k].paint(w, h, at, |c| v.paint(c));
                let mut whole = vec![0; (w * h * 4) as usize];
                v.paint(&mut Canvas::new(&mut whole, w, h));
                // The edge of a slanted line may round otherwise in a part; no eye sees two steps of 255.
                if screens[k].data().iter().zip(&whole).any(|(a, b)| a.abs_diff(*b) > 4) {
                    let first = screens[k].data().iter().zip(&whole).position(|(a, b)| a != b).unwrap() / 4;
                    if let Ok(to) = std::env::var("EUKLID_PICTURES") {
                        for (n, px) in [("parts", screens[k].data()), ("whole", &whole[..])] {
                            let rgb: Vec<u8> = px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
                            std::fs::write(format!("{to}/{n}.ppm"), [format!("P6 {w} {h} 255\n").as_bytes(), &rgb].concat()).unwrap();
                        }
                    }
                    let off = screens[k].data().iter().zip(&whole).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                    let count = screens[k].data().chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
                    panic!("view {k} differs in {count} places by at most {off}, first at {}, {}: {}", first % w as usize, first / w as usize, say());
                }
            }
        }
        let end = doc.borrow().text();
        let mut steps = 0;
        while views[0].undo() {
            steps += 1;
        }
        assert_eq!(doc.borrow().text(), start, "seed {seed}: undone to the start after {done:?}");
        for _ in 0..steps {
            assert!(views[0].redo());
        }
        while views[0].redo() {}
        let _ = end;
        check(&mut views[0], &|| format!("seed {seed} at the end"));
    });
}

/// Colours, folds and lines after any edits are those of the same text opened anew.
#[test]
fn an_edited_text_looks_like_a_fresh_one() {
    let all: Vec<_> = languages::ALL.iter().filter(|l| l.listed).collect();
    runs(200, |seed, d| {
        let l = all[d.below(all.len())];
        // Half of them start from a sample of the language, and take pieces of it.
        let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../euklid-syntax/tests/samples").join(format!("{}.txt", l.id));
        let sample = std::fs::read_to_string(sample).unwrap_or_default().replace("\r\n", "\n");
        let known = d.below(2) == 0;
        let doc = Document::new(&if known { sample.clone() } else { text(d, 120) }).shared();
        doc.borrow_mut().set_language(l);
        for step in 0..25 {
            {
                let mut x = doc.borrow_mut();
                let len = x.buffer().len();
                let a = x.buffer().floor(d.below(len + 1));
                let b = x.buffer().floor((a + d.below(12)).min(len)).max(a);
                let at = (vec![Selection::caret(a)], 0);
                let new = if known && d.below(2) == 0 && !sample.is_empty() {
                    let from = (0..).map(|_| d.below(sample.len())).find(|p| sample.is_char_boundary(*p)).unwrap();
                    sample[from..].chars().take(d.below(60)).collect()
                } else {
                    text(d, 5)
                };
                x.apply(&[Edit::new(a, b - a, new)], at.clone(), at, EditKind::Step);
                if d.below(4) == 0 {
                    x.undo();
                }
                if d.below(3) == 0 {
                    continue;
                }
                while x.idle() {}
            }
            let now = doc.borrow().text();
            let mut fresh = Document::new(&now);
            fresh.set_language(l);
            while fresh.idle() {}
            let mut x = doc.borrow_mut();
            let (mut p, mut q) = (vec![], vec![]);
            for i in 0..fresh.buffer().line_count() {
                let line = fresh.buffer().line_text(i);
                fresh.tokens(i, &line, &mut p);
                x.tokens(i, &line, &mut q);
                assert_eq!(format!("{p:?}"), format!("{q:?}"), "seed {seed} step {step} {} line {i} of {now:?}", l.id);
                assert_eq!((fresh.is_fold_head(i), fresh.fold_end(i)), (x.is_fold_head(i), x.fold_end(i)), "seed {seed} step {step} {} fold {i} of {now:?}", l.id);
                // Tokens stay in the line and in order.
                assert!(p.windows(2).all(|w| w[0].end <= w[1].start) && p.last().is_none_or(|t| t.end as usize <= line.len()), "{} {line:?} {p:?}", l.id);
            }
        }
    });
}
