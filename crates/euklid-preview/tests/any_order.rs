//! Everything a hand can do in a preview, in any order, from fixed seeds: a press, a fold, a search, another text, another size.
//! No step ends the program or takes for ever, and what the view says of itself stays true.
//! A longer round: `EUKLID_SECONDS=60 EUKLID_SEED=7 cargo test --workspace --test any_order`.
use euklid_core::find::{Finder, Options};
use euklid_paint::{Canvas, Color};
use euklid_preview::draw::DiagramColors;
use euklid_preview::flow::Block;
use euklid_preview::pdf::{self, view::PdfView};
use euklid_preview::site::{Paper, SiteView};
use euklid_preview::stage::{Source, Stage};
use euklid_preview::structured::Written;
use euklid_preview::viewer::{Colors, Viewer};
use euklid_preview::{grid::Grid, html, markdown, openapi, page::Look, tree::Tree, Action, Page, Theme};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

fn color(s: &str) -> Color {
    Color::hex(s).unwrap()
}
fn theme() -> Theme {
    let (white, black, grey) = (color("#FFFFFF"), color("#202020"), color("#808080"));
    Theme {
        background: white,
        foreground: black,
        muted: grey,
        link: black,
        accent: black,
        code_background: white,
        border: grey,
        rule: grey,
        quote: grey,
        subtle: white,
        paper: white,
        paper_border: grey,
        api_paper: white,
        api_border: grey,
        selection: grey,
        error: black,
        alert_note: grey,
        alert_good: grey,
        alert_careful: grey,
        alert_danger: grey,
        syntax: [black; euklid_syntax::Class::COUNT],
        diagram: DiagramColors { background: white, text: black, fill: white, stroke: grey, accent: black, line: grey },
    }
}

struct Dice(u64);
impl Dice {
    fn throw(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.throw(of.len())]
    }
    /// A place in the view, at times beside it.
    fn at(&mut self, (w, h): (u32, u32)) -> (f32, f32) {
        (self.throw(w as usize + 20) as f32 - 10.0, self.throw(h as usize + 20) as f32 - 10.0)
    }
    fn size(&mut self) -> (u32, u32) {
        *self.one(&[(500, 400), (900, 300), (320, 240), (700, 500), (90, 70), (1, 1), (0, 0), (300, 0)])
    }
    fn finder(&mut self) -> Option<Finder> {
        let what = *self.one(&["a", "e", "the", "ộ", "1", ":", " ", "[a-z]+", "zzzz", "\\b", "^", "$", ".*"]);
        let o = Options { case_sensitive: self.throw(2) == 0, whole_word: self.throw(4) == 0, regex: self.throw(3) == 0 };
        Finder::new(what, o).ok()
    }
}

fn files(kinds: &[&str]) -> Vec<Vec<u8>> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut found = vec![];
    for k in kinds {
        for d in [data.join("documents").join(k), data.join(k)] {
            let mut files: Vec<_> = std::fs::read_dir(d).into_iter().flatten().map(|f| f.unwrap().path()).collect();
            files.sort();
            found.extend(files.iter().map(|f| std::fs::read(f).unwrap()));
        }
        // More of them from elsewhere, for a longer round.
        if let Some(more) = std::env::var_os(format!("EUKLID_MORE_{}", k.to_uppercase())) {
            let mut files: Vec<_> = std::fs::read_dir(more).unwrap().map(|f| f.unwrap().path()).filter(|f| f.metadata().is_ok_and(|m| m.is_file() && m.len() < 400_000)).collect();
            files.sort();
            found.extend(files.iter().map(|f| std::fs::read(f).unwrap()));
        }
    }
    assert!(!found.is_empty());
    found
}
fn texts(kinds: &[&str]) -> Vec<String> {
    files(kinds).iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect()
}

/// Rounds of steps, each on a thread like the main one of the program. The last steps are said when one of them goes wrong.
fn rounds(kind: &'static str, round: impl Fn(&mut Dice, &mut dyn FnMut(String)) + Send + 'static) {
    let given = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let seconds = given("EUKLID_SECONDS").unwrap_or(3);
    let first = given("EUKLID_SEED").unwrap_or(0) * 1_000_000;
    let (say, hear) = mpsc::channel::<Option<String>>();
    let work = move || {
        let start = Instant::now();
        let mut n = 0;
        while start.elapsed() < Duration::from_secs(seconds) {
            n += 1;
            let _ = say.send(Some(format!("--- {}", first + n)));
            let mut d = Dice((first + n).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            (0..8).for_each(|_| _ = d.throw(2));
            round(&mut d, &mut |s| drop(say.send(Some(s))));
        }
        let _ = say.send(None);
        println!("{kind}: {n} rounds");
    };
    let t = std::thread::Builder::new().stack_size(1 << 20).spawn(AssertUnwindSafe(work).0).unwrap();
    let mut last: Vec<String> = vec![];
    let why = loop {
        match hear.recv_timeout(Duration::from_secs(20)) {
            Ok(Some(s)) => {
                if s.starts_with("---") {
                    last.clear();
                }
                last.push(s);
            }
            Ok(None) => break None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Some("a fault"),
            Err(mpsc::RecvTimeoutError::Timeout) => break Some("no end after 20 s"),
        }
    };
    if let Some(why) = why {
        panic!("{kind}: {why}\n{}", last.join("\n"));
    }
    t.join().unwrap();
}

/// A page and what is done with it.
fn read_a_page(d: &mut Dice, say: &mut dyn FnMut(String), documents: &[Vec<Block>]) {
    let mut p = Page::new(theme(), || {});
    let mut size = (0, 0);
    if d.throw(4) > 0 {
        size = d.size();
        say(format!("resize {size:?}"));
        p.resize(size.0, size.1, 1.0);
    }
    let n = d.throw(documents.len());
    say(format!("document {n}"));
    p.set_blocks(documents[n].clone());
    let mut looked = false;
    for _ in 0..40 {
        let (x, y) = d.at(size);
        let step = d.throw(27);
        say(format!("{step} at {x} {y}"));
        match step {
            0 => {
                size = d.size();
                let k = *d.one(&[1.0, 1.0, 1.5, 2.0]);
                say(format!("  {size:?} {k}"));
                p.resize(size.0, size.1, k);
            }
            1 => {
                let n = d.throw(documents.len());
                say(format!("  document {n}"));
                p.set_blocks(documents[n].clone());
                // As the program does it.
                looked = false;
            }
            2..=4 => {
                p.work(Duration::from_millis(d.throw(20) as u64));
            }
            5..=9 => match p.action_at(x, y) {
                Some(Action::Fold(id)) => p.fold(id),
                Some(Action::Pick(id, n)) => p.pick(id, n),
                Some(Action::Link(l)) => drop(p.go_to_anchor(l.trim_start_matches('#'))),
                _ => {}
            },
            10 => p.fold_all(d.throw(2) == 0),
            11 => p.press(x, y, 1 + d.throw(3) as u32),
            12 | 13 => drop(p.drag(x, y)),
            14 => p.release(),
            15 => p.select_all(),
            16 => {
                if p.has_selection() {
                    p.selected_text();
                }
            }
            17 | 18 => {
                let f = d.finder();
                looked = f.is_some();
                let n = p.find(f.as_ref());
                assert_eq!(n, p.found_count());
                p.show_found();
            }
            19 => {
                let at = p.find_step(d.throw(2) == 0);
                assert!(at.is_none_or(|a| a < p.found_count()) && (looked || at.is_none()));
            }
            20 => p.scroll_to(d.throw(9000) as f64 - 500.0),
            21 => p.scroll_by(x, y, d.throw(200) as f32 - 100.0, d.throw(600) as f32 - 300.0),
            22 => p.scroll_to_line(d.throw(400) as f64),
            23 => p.open_operations(),
            24 => p.show_schemas(d.throw(3)),
            25 => p.set_look(*d.one(&[Look::Plain, Look::default()])),
            _ => {
                p.top_line();
                p.source_lines();
                p.anchor_at(y);
                p.line_at(y);
                p.is_text(x, y);
            }
        }
        if size.0 > 0 && size.1 > 0 && d.throw(3) == 0 {
            say("paint".into());
            let mut px = vec![0; (size.0 * size.1 * 4) as usize];
            p.paint(&mut Canvas::new(&mut px, size.0, size.1));
        }
        assert!(p.found_at() < p.found_count().max(1));
        // The place is put right with the next work, which the program does before it paints.
        if size.0 > 0 && !p.work(Duration::ZERO) {
            assert!(p.scroll() >= 0.0 && p.scroll() < (p.content_height() - size.1 as f64).max(0.0) + 1.0, "{} of {}", p.scroll(), p.content_height());
        }
        if p.has_selection() {
            p.selected_text();
        }
    }
}

/// What the other previews are asked.
fn use_a_view(d: &mut Dice, say: &mut dyn FnMut(String), mut make: impl FnMut(&mut Dice) -> Option<Box<dyn Viewer>>) {
    let Some(mut v) = make(d) else { return };
    let mut size = (0, 0);
    for _ in 0..40 {
        let (x, y) = d.at(size);
        let step = d.throw(24);
        say(format!("{step} at {x} {y}"));
        match step {
            0 | 1 => {
                size = d.size();
                let (k, zoom) = (*d.one(&[1.0, 1.0, 1.5, 2.0]), *d.one(&[1.0, 1.0, 0.5, 3.0]));
                say(format!("  {size:?} {k} {zoom}"));
                v.resize(size.0, size.1, k, zoom);
            }
            2 | 3 => {
                let f = d.finder();
                v.find(f.as_ref());
            }
            4 | 5 => v.find_step(d.throw(2) == 0),
            6 => v.scroll_to(d.throw(4000) as f64 - 500.0, d.throw(9000) as f64 - 500.0),
            7 => v.zoom(d.throw(20) as f32 - 10.0, x, y),
            8 => v.zoom_step(d.throw(2) == 0),
            9 => v.zoom_reset(),
            10..=12 => v.press(x, y, 1 + d.throw(3) as u32),
            13 => v.drag(x, y),
            14 | 15 => drop(v.release(x, y)),
            16 => drop(v.pointer(x, y)),
            17 => v.leave(),
            18 => v.select_all(),
            19 => drop(v.clear_selection()),
            20 => v.hold(d.throw(2) == 0, d.throw(2) == 0),
            21 | 22 => drop(v.key(d.one(&["Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown", "Enter", "Space", "Escape", "Tab"]))),
            _ => v.actual_size(),
        }
        if size.0 > 0 && size.1 > 0 && d.throw(2) == 0 {
            say("paint".into());
            let mut px = vec![0; (size.0 * size.1 * 4) as usize];
            v.paint(&mut Canvas::new(&mut px, size.0, size.1));
        }
        v.selected_text();
        v.facts();
        v.stage();
        v.restless();
        v.again();
        let (at, all) = v.found();
        assert!(at <= all, "{at} of {all}");
        let e = v.extent();
        assert!([e.width, e.height, e.x, e.y].iter().all(|n| n.is_finite() && *n >= 0.0), "{e:?}");
    }
}
fn wake() -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(|| {})
}

#[test]
fn pages_of_text() {
    let mut all: Vec<Vec<Block>> = texts(&["markdown"]).iter().map(|t| markdown::parse(t)).collect();
    all.extend(texts(&["html"]).iter().map(|t| html::parse(t)));
    all.push(vec![]);
    all.push(markdown::parse("<details><summary>một</summary>\n\nhai ộ\n\n<details open><summary>ba</summary>\n\n| a | b |\n|---|---|\n| ộ | e |\n\n</details></details>\n\n1. a\n2. e\n"));
    rounds("pages", move |d, say| read_a_page(d, say, &all));
}
#[test]
fn pages_of_apis() {
    let all: Vec<Vec<Block>> = texts(&["apis", "openapi"]).iter().filter_map(|t| openapi::blocks(t, Written::Yaml)).collect();
    rounds("apis", move |d, say| read_a_page(d, say, &all));
}
#[test]
fn tables() {
    let all = texts(&["csv", "tsv"]);
    rounds("tables", move |d, say| use_a_view(d, say, |d| Some(Box::new(Grid::new(d.one(&all), None, Colors::default())))));
}
#[test]
fn trees() {
    let all = texts(&["yaml", "json"]);
    rounds("trees", move |d, say| {
        use_a_view(d, say, |d| {
            let mut t = Tree::new(d.one(&all), Written::Yaml, Colors::default()).ok()?;
            t.set_filter(d.one(&["", "", "a", "name", "zzz"]));
            if d.throw(3) == 0 {
                t.fold_all(d.throw(2) == 0);
            }
            Some(Box::new(t))
        })
    });
}
#[test]
fn pictures() {
    let (pixels, drawings) = (files(&["image"]), texts(&["svg"]));
    rounds("pictures", move |d, say| {
        use_a_view(d, say, |d| {
            let mut s = Stage::new(Colors::default(), wake());
            s.show(if d.throw(2) == 0 { Source::Picture(Arc::new(d.one(&pixels).clone())) } else { Source::Drawing(d.one(&drawings).clone()) });
            if d.throw(2) == 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            Some(Box::new(s))
        })
    });
}
#[test]
fn portable_documents() {
    let all = files(&["pdf"]);
    rounds("pdf", move |d, say| {
        use_a_view(d, say, |d| {
            let doc = pdf::Document::open(Arc::new(d.one(&all).clone())).ok()?;
            Some(Box::new(PdfView::new(doc, Colors::default(), wake())))
        })
    });
}
#[test]
fn sites() {
    let all = texts(&["html"]);
    rounds("sites", move |d, say| {
        use_a_view(d, say, |d| {
            let mut v = SiteView::new(Colors::default(), wake());
            v.show(d.one(&all).clone(), None, Paper { ground: color("#FFFFFF"), text: color("#202020") });
            Some(Box::new(v))
        })
    });
}
