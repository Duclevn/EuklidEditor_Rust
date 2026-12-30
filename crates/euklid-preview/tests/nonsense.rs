//! Broken and hostile documents of every kind. Whatever a file holds, the program goes on: no crash, no endless work, no
//! memory without a bound. The documents are the samples, changed at random from fixed seeds.
use euklid_paint::{Canvas, Color};
use euklid_preview::draw::{self, DiagramColors, Drawing};
use euklid_preview::flow::Block;
use euklid_preview::structured::Written;
use euklid_preview::viewer::Viewer;
use euklid_preview::{grid::Grid, html, image, markdown, openapi, pdf, tree::Tree, Action, Page, Theme};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

fn color(s: &str) -> Color {
    Color::hex(s).unwrap()
}
fn colors() -> DiagramColors {
    DiagramColors { background: color("#FDF9F6"), text: color("#26272B"), fill: color("#F2EDEA"), stroke: color("#D9D4D1"), accent: color("#C2410C"), line: color("#5B5B5B") }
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
        diagram: colors(),
    }
}

/// Paints a view and does with it what a hand could do.
fn try_out(v: &mut dyn Viewer) {
    let mut px = vec![0; 500 * 400 * 4];
    let mut paint = |v: &mut dyn Viewer| v.paint(&mut Canvas::new(&mut px, 500, 400));
    v.resize(500, 400, 1.0, 1.0);
    paint(v);
    for (x, y) in [(60.0, 60.0), (100.0, 130.0), (480.0, 390.0)] {
        v.pointer(x, y);
        v.press(x, y, 1);
        v.release(x, y);
        v.press(x, y, 1);
        v.drag(499.0 - x, 800.0 - y);
        v.release(499.0 - x, 800.0 - y);
        v.selected_text();
        paint(v);
    }
    let f = euklid_core::find::Finder::new("a", Default::default()).unwrap();
    v.find(Some(&f));
    v.find_step(false);
    v.scroll_to(1e9, 1e9);
    paint(v);
    v.select_all();
    v.selected_text();
    v.resize(90, 70, 2.0, 3.0);
    paint(v);
}

/// Lays a document out and paints it, as a pane does.
fn show(blocks: Vec<Block>) {
    let mut p = Page::new(theme(), || {});
    p.set_blocks(blocks);
    p.resize(500, 400, 1.0);
    let until = Instant::now() + Duration::from_millis(400);
    while p.work(Duration::from_millis(50)) && Instant::now() < until {}
    let mut px = vec![0; 500 * 400 * 4];
    p.paint(&mut Canvas::new(&mut px, 500, 400));
    p.scroll_to(f64::MAX);
    p.paint(&mut Canvas::new(&mut px, 500, 400));
    p.fold_all(false);
    p.select_all();
    p.selected_text();
}

struct Dice(u64);
impl Dice {
    fn throw(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "\n", "\n\n", "\r\n", "  ", "    ", "\t", "`", "```", "~~~", "$", "$$", "*", "**", "_", "~~", "[", "]", "(", ")", "![", "](", "<", ">", "</", "/>", "&", "&#x0;", "&amp;", "|", "|-|", "---", "===", "#", "- ",
    "1. ", "> ", ">", "[^1]", "[^1]: ", ":::", "::: note", "!!! tip", "> [!NOTE]", "<div>", "<table>", "<td>", "<tr>", "<ul>", "<li>", "<details>", "<summary>", "<svg>", "<b>", "<a href='", "<img src=", "{", "}",
    "[[", "{{", "\"", "'", ":", ": ", ",", "%", "@", "!", "&a ", "*a", "<<: ", "? ", "!!int ", "-->", "->", "--", "==>", "end", "\\frac", "\\begin{matrix}", "\\end{matrix}", "\\left(", "\\right)", "^", "\\\\", "\\def\\a{\\a\\a}\\a",
    "0", "-1", "1e999", "99999999999", "\u{0}", "\u{feff}", "\u{200d}", "\u{202e}", "ề", "漢", "👩\u{200d}💻", "\u{301}", "\u{fffd}", "x=\"", "\"/>", "transform=\"scale(1e30)\"", "width=\"1e9\"", "<g>", "<use href=\"#a\"/>", "url(#a)",
];

fn change(d: &mut Dice, s: &str, others: &[String]) -> String {
    let mut c: Vec<char> = s.chars().collect();
    for _ in 0..1 + d.throw(6) {
        let n = c.len();
        let (a, b) = (d.throw(n + 1), d.throw(n + 1));
        let (a, b) = (a.min(b), a.max(b).min(a.min(b) + 200));
        match d.throw(9) {
            0 => drop(c.drain(a..b)),
            1 => {
                let part = c[a..b].to_vec();
                let at = d.throw(n + 1);
                c.splice(at..at, part);
            }
            2 => c.truncate(a),
            // Many times the same: deep nesting, long lines.
            3 => {
                let times = [3, 30, 300, 3000][d.throw(4)];
                let part: Vec<char> = PIECES[d.throw(PIECES.len())].repeat(times).chars().collect();
                c.splice(a..a, part);
            }
            4 => {
                let o = &others[d.throw(others.len())];
                let part: Vec<char> = o.chars().skip(d.throw(o.len() + 1)).take(300).collect();
                c.splice(a..a, part);
            }
            5 if n > 0 => c[a.min(n - 1)] = char::from_u32(d.throw(0x300) as u32).unwrap_or('x'),
            _ => {
                for _ in 0..1 + d.throw(5) {
                    let at = d.throw(c.len() + 1);
                    c.splice(at..at, PIECES[d.throw(PIECES.len())].chars());
                }
            }
        }
        c.truncate(60_000);
    }
    c.into_iter().collect()
}

fn samples(kind: &str) -> Vec<String> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut out = vec![];
    for d in [data.join("documents").join(kind), data.join(kind)] {
        let mut files: Vec<_> = std::fs::read_dir(d).into_iter().flatten().map(|f| f.unwrap().path()).collect();
        files.sort();
        out.extend(files.iter().map(|f| String::from_utf8_lossy(&std::fs::read(f).unwrap()).into_owned()));
    }
    // More of them from elsewhere, for a longer round.
    if let Some(more) = std::env::var_os(format!("EUKLID_MORE_{}", kind.to_uppercase())) {
        let mut files: Vec<_> = std::fs::read_dir(more).unwrap().map(|f| f.unwrap().path()).filter(|f| f.is_file()).collect();
        files.sort();
        out.extend(files.iter().map(|f| String::from_utf8_lossy(&std::fs::read(f).unwrap()).chars().take(30_000).collect()));
    }
    assert!(!out.is_empty(), "{kind}");
    // As git writes them on Windows, which makes another round of the same seed.
    if std::env::var_os("EUKLID_CRLF").is_some() {
        out.iter_mut().for_each(|t| *t = t.replace("\r\n", "\n").replace('\n', "\r\n"));
    }
    out
}

/// Runs a reader over changed samples on a stack like the one it has in the program. `least` is what a slow machine does.
fn survive(kind: &'static str, stack: usize, read: fn(&str)) {
    let given = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let seconds = given("EUKLID_SECONDS").unwrap_or(2);
    let seed = 0x9e37_79b9_7f4a_7c15u64 ^ given("EUKLID_SEED").unwrap_or(0).wrapping_mul(0x2545_f491_4f6c_dd1d);
    let (say, hear) = mpsc::channel::<Option<String>>();
    let work = move || {
        let samples = samples(kind);
        let mut d = Dice(seed | 1);
        let start = Instant::now();
        let mut n = 0;
        let mut slowest = Duration::ZERO;
        while start.elapsed() < Duration::from_secs(seconds) {
            let one = Instant::now();
            let i = if n < samples.len() { n } else { d.throw(samples.len()) };
            let s = if n < samples.len() { samples[i].clone() } else { change(&mut d, &samples[i], &samples) };
            n += 1;
            let _ = say.send(Some(s.clone()));
            if let Err(e) = std::panic::catch_unwind(|| read(&s)) {
                let f = std::env::temp_dir().join(format!("nonsense-{kind}"));
                let _ = std::fs::write(&f, &s);
                eprintln!("{kind}: the document is in {}", f.display());
                std::panic::resume_unwind(e);
            }
            if one.elapsed() > slowest {
                slowest = one.elapsed();
                if std::env::var_os("EUKLID_SECONDS").is_some() {
                    let _ = std::fs::write(std::env::temp_dir().join(format!("slowest-{kind}")), &s);
                }
            }
        }
        let _ = say.send(None);
        println!("{kind}: {n} documents, the slowest took {} ms", slowest.as_millis());
    };
    let t = std::thread::Builder::new().stack_size(stack).spawn(work).unwrap();
    let mut now = String::new();
    loop {
        match hear.recv_timeout(Duration::from_secs(20)) {
            Ok(Some(s)) => now = s,
            Ok(None) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let f = std::env::temp_dir().join(format!("nonsense-{kind}"));
                std::fs::write(&f, &now).unwrap();
                panic!("{kind}: no end after 20 s, the document is in {}", f.display());
            }
        }
    }
    if let Err(e) = t.join() {
        std::panic::resume_unwind(e);
    }
}

/// The main thread of a Windows program.
const SMALL: usize = 1 << 20;
/// What the program gives the engines for drawings.
const LARGE: usize = 64 << 20;

#[test]
fn markdown_documents() {
    survive("markdown", SMALL, |s| show(markdown::parse(s)));
}
#[test]
fn html_documents() {
    survive("html", SMALL, |s| show(html::parse(s)));
}
/// With their styles.
#[test]
fn sites() {
    survive("html", LARGE, |s| {
        let paper = euklid_preview::site::Paper { ground: color("#FFFFFF"), text: color("#202020") };
        euklid_preview::site::whole(s, None, paper, (500, 400), 800);
    });
}
#[test]
fn yaml_documents() {
    survive("yaml", SMALL, |s| Tree::new(s, Written::Yaml, Default::default()).map_or((), |mut t| try_out(&mut t)));
}
#[test]
fn json_documents() {
    survive("json", SMALL, |s| Tree::new(s, Written::Json, Default::default()).map_or((), |mut t| try_out(&mut t)));
}
#[test]
fn apis() {
    survive("openapi", SMALL, |s| show(openapi::blocks(s, Written::Yaml).unwrap_or_default()));
}
/// With everything open that a reader can open: each operation, and what each body is made of.
#[test]
fn open_apis() {
    survive("apis", SMALL, |s| {
        let blocks = openapi::blocks(s, Written::Yaml).unwrap_or_default();
        show(blocks.clone());
        let mut p = Page::new(theme(), || {});
        p.resize(500, 400, 1.0);
        p.set_blocks(blocks);
        let until = Instant::now() + Duration::from_millis(900);
        for deep in [0, 1, 3] {
            if deep == 0 {
                p.open_operations();
            } else {
                p.show_schemas(deep);
            }
            while p.work(Duration::from_millis(50)) && Instant::now() < until {}
            let mut px = vec![0; 500 * 400 * 4];
            let tall = p.content_height();
            for y in (0..12).map(|i| i as f64 * tall / 12.0) {
                p.scroll_to(y);
                p.paint(&mut Canvas::new(&mut px, 500, 400));
                for (x, y) in [(60.0, 90.0), (250.0, 200.0), (430.0, 330.0)] {
                    match p.action_at(x, y) {
                        Some(Action::Fold(id)) => p.fold(id),
                        Some(Action::Pick(id, n)) => p.pick(id, n),
                        _ => p.scroll_by(x, y, 40.0, 60.0),
                    }
                }
            }
        }
    });
}
#[test]
fn tables() {
    survive("csv", SMALL, |s| try_out(&mut Grid::new(s, None, Default::default())));
    survive("tsv", SMALL, |s| try_out(&mut Grid::new(s, Some('\t'), Default::default())));
}
#[test]
fn formulas() {
    survive("katex", SMALL, |s| {
        let _ = draw::formula(s, true, 16.0, color("#202020"));
    });
}
fn draws(language: &str, s: &str) {
    if let Ok(d) = draw::diagram(language, s, &colors()) {
        d.paint((400.0 / d.width.max(1.0)).min(1.0));
    }
}
#[test]
fn mermaid_diagrams() {
    survive("mermaid", LARGE, |s| draws("mermaid", s));
}
#[test]
fn plantuml_diagrams() {
    survive("plantuml", LARGE, |s| draws("plantuml", s));
}
#[test]
fn drawings() {
    survive("svg", LARGE, |s| {
        if let Ok(d) = Drawing::of_file(s) {
            d.paint((400.0 / d.width.max(1.0)).min(1.0));
        }
    });
}

/// Files of bytes: some of them changed, cut off or doubled.
fn survive_bytes(kind: &str, read: fn(Vec<u8>)) {
    let given = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let seconds = given("EUKLID_SECONDS").unwrap_or(2);
    let mut d = Dice(0x9e37_79b9_7f4a_7c15u64 ^ given("EUKLID_SEED").unwrap_or(0).wrapping_mul(0x2545_f491_4f6c_dd1d) | 1);
    let mut files: Vec<_> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/documents").join(kind)).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    if let Some(more) = std::env::var_os(format!("EUKLID_MORE_{}", kind.to_uppercase())) {
        files.extend(std::fs::read_dir(more).unwrap().map(|f| f.unwrap().path()).filter(|f| f.is_file() && f.metadata().is_ok_and(|m| m.len() < 300_000)));
    }
    let files: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
    let (start, mut n, mut slowest) = (Instant::now(), 0, Duration::ZERO);
    while start.elapsed() < Duration::from_secs(seconds) {
        let mut b = files[if n < files.len() { n } else { d.throw(files.len()) }].clone();
        if n >= files.len() {
            for _ in 0..1 + d.throw(8) {
                let len = b.len();
                match d.throw(6) {
                    0 => b.truncate(d.throw(len + 1)),
                    1 if len > 0 => {
                        let a = d.throw(len);
                        b.drain(a..(a + d.throw(64)).min(len));
                    }
                    2 if len > 0 => {
                        let a = d.throw(len);
                        let part = b[a..(a + d.throw(64)).min(len)].to_vec();
                        b.splice(a..a, part);
                    }
                    _ if len > 0 => {
                        let a = d.throw(len);
                        b[a] = [0, 1, 0x7f, 0x80, 0xff, d.throw(256) as u8][d.throw(6)];
                    }
                    _ => {}
                }
            }
        }
        n += 1;
        let one = Instant::now();
        let copy = b.clone();
        if let Err(e) = std::panic::catch_unwind(move || read(b)) {
            let f = std::env::temp_dir().join(format!("nonsense-{kind}"));
            let _ = std::fs::write(&f, copy);
            eprintln!("{kind}: the file is in {}", f.display());
            std::panic::resume_unwind(e);
        }
        slowest = slowest.max(one.elapsed());
    }
    println!("{kind}: {n} files, the slowest took {slowest:?}");
    assert!(slowest < Duration::from_secs(20));
}
#[test]
fn pictures() {
    survive_bytes("image", |b| drop(image::decode(&b)));
}
#[test]
fn portable_documents() {
    survive_bytes("pdf", |b| {
        if let Ok(d) = pdf::Document::open(Arc::new(b)) {
            for i in 0..d.pages.len().min(3) {
                d.paint(i, 0.5, 0, 0, 300, 400);
                d.words(i);
            }
        }
    });
}
