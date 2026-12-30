//! Every sample is drawn and its words are compared with where PlantUML 1.2026.9 itself puts them
//! (`tests/data/plantuml-reference.tsv`, written by `tools/plantuml_reference.py`).

use euklid_paint::Color;
use euklid_preview::draw::{diagram, diagram_svg, DiagramColors, Drawing};
use std::collections::BTreeMap;

/// Drawn, but not laid out as PlantUML does: boxes joined by lines come from another layout engine.
const JOINED: [&str; 17] = [
    "cls", "dsc", "sta", "pre08", "pre09", "pre10", "pre11", "class-", "object-", "component", "rectangles", "usecase", "state",
    "chen", "deployment-", "creole", "old",
];

/// What the engine cannot draw yet; docs/PARITY.md tells it too. A sample that begins to work must leave this list.
const MISSING: [&str; 16] = [
    "nwdiag", "regex", "act30", "cls26", "cls64", "kind_board", "kind_chronology", "kind_creole", "kind_dot", "kind_files",
    "kind_git", "kind_nwdiag", "kind_regex", "kind_wire", "seq04", "seq19",
];

/// Drawn with all its words, some of them elsewhere or worded otherwise.
const ELSEWHERE: [&str; 16] = [
    "act09", "act15", "act28", "act29", "dsc19", "kind_hcl", "seq02", "seq24", "seq39", "cjk-emoji", "cls28", "cls59", "dsc14", "sta28",
    "deployment-c4", "act33",
];

fn colors() -> DiagramColors {
    let c = |s| Color::hex(s).unwrap();
    DiagramColors { background: c("#FDF9F6"), text: c("#26272B"), fill: c("#F2EDEA"), stroke: c("#D9D4D1"), accent: c("#C2410C"), line: c("#5B5B5B") }
}

/// The engines call themselves deeply, so the app gives them a thread like this one.
fn deep(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap()
}

fn samples() -> BTreeMap<String, String> {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut all = BTreeMap::new();
    for f in std::fs::read_dir(data.join("plantuml")).unwrap() {
        let f = f.unwrap().path();
        all.insert(f.file_stem().unwrap().to_str().unwrap().to_owned(), std::fs::read_to_string(&f).unwrap());
    }
    let small = std::fs::read_to_string(data.join("plantuml-small.txt")).unwrap().replace("\r\n", "\n");
    for part in small.split("\n=== ").skip(1) {
        let (name, source) = part.split_once('\n').unwrap();
        all.insert(name.to_owned(), source.to_owned());
    }
    all
}

struct Words {
    size: (f32, f32),
    words: Vec<(f32, f32, String)>,
}

fn reference() -> BTreeMap<String, Words> {
    let mut all: BTreeMap<String, Words> = BTreeMap::new();
    for l in include_str!("data/plantuml-reference.tsv").lines() {
        let mut p = l.split('\t');
        let (name, x, y, word) = (p.next().unwrap(), p.next().unwrap(), p.next().unwrap(), p.next().unwrap_or(""));
        let (x, y) = (x.parse().unwrap(), y.parse().unwrap());
        let of = all.entry(name.to_owned()).or_insert(Words { size: (0.0, 0.0), words: vec![] });
        if word.is_empty() {
            of.size = (x, y);
        } else {
            of.words.push((x, y, word.to_owned()));
        }
    }
    all
}

fn words(svg: &str) -> Words {
    let attribute = |tag: &str, name: &str| -> f32 {
        tag.split_once(&format!(" {name}=\"")).and_then(|r| r.1.split_once('"')).and_then(|v| v.0.parse().ok()).unwrap_or(0.0)
    };
    let view = svg.split_once("viewBox=\"0 0 ").unwrap().1.split_once('"').unwrap().0;
    let (w, h) = view.split_once(' ').unwrap();
    let mut out = Words { size: (w.parse().unwrap(), h.parse().unwrap()), words: vec![] };
    for part in svg.split("<text").skip(1) {
        let (tag, rest) = part.split_once('>').unwrap();
        let text = rest.split_once("</text>").unwrap().0.replace(['\u{a0}', '\n'], " ");
        let text = text.replace("&#160;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            out.words.push((attribute(tag, "x"), attribute(tag, "y"), text));
        }
    }
    out
}

#[test]
fn every_kind_of_diagram_stands_as_plantuml_draws_it() {
    deep(|| {
        let (samples, reference) = (samples(), reference());
        assert!(samples.len() > 280, "{} samples", samples.len());
        let mut wrong = vec![];
        for (name, theirs) in &reference {
            let ours = diagram_svg("plantuml", &samples[name], &colors());
            let is_in = |list: &[&str]| list.contains(&&name[..]);
            let ours = match ours {
                Ok(_) if is_in(&MISSING) => {
                    wrong.push(format!("{name} is drawn now: take it from the list of what is missing"));
                    continue;
                }
                Ok(svg) => words(&svg),
                Err(_) if is_in(&MISSING) => continue,
                Err(e) => {
                    wrong.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let mut left = ours.words;
            let (mut far, mut lost) = (0.0f32, vec![]);
            for (x, y, w) in &theirs.words {
                let gap = |o: &(f32, f32, String)| (o.0 - x).abs().max((o.1 - y).abs());
                let near = left.iter().enumerate().filter(|o| o.1 .2 == *w).min_by(|a, b| gap(a.1).total_cmp(&gap(b.1)));
                match near.map(|n| n.0) {
                    Some(i) => far = far.max(gap(&left.remove(i))),
                    None => lost.push(w),
                }
            }
            if is_in(&ELSEWHERE) {
                continue;
            }
            if !lost.is_empty() {
                wrong.push(format!("{name}: without the words {lost:?}"));
            }
            let size = (ours.size.0 - theirs.size.0).abs().max((ours.size.1 - theirs.size.1).abs());
            let joined = JOINED.iter().any(|p| name.starts_with(p));
            // Its widest line is a note in the code font, which is another one on Windows.
            let size = if cfg!(windows) && name == "activity" { (size - 16.0).max(0.0) } else { size };
            if !joined && (far > 4.0 || size > 4.0) {
                wrong.push(format!("{name}: a word {far:.1} px off, the size {size:.1} px"));
            }
        }
        assert!(wrong.is_empty(), "{} of {} samples:\n{}", wrong.len(), reference.len(), wrong.join("\n"));
    });
}

#[test]
fn what_cannot_be_drawn_says_why() {
    deep(|| {
        for (source, says) in [
            ("@startuml\nthis is no line of any diagram @@@\n@enduml", "Syntax"),
            ("@startuml\n@enduml", "mpty"),
            ("@startwhatever\nx\n@endwhatever", "unsupported"),
            ("@startregex\na|b\n@endregex", "unsupported"),
        ] {
            let e = diagram("plantuml", source, &colors()).err().unwrap_or_else(|| panic!("{source} was drawn"));
            assert!(e.contains(says), "{source}: {e}");
        }
    });
}

#[test]
fn hostile_sources_end_with_a_word_not_with_the_program() {
    deep(|| {
        let deep_nest = format!("@startuml\n{}A -> B : x\n{}@enduml", "alt x\n".repeat(200), "end\n".repeat(200));
        let long = format!("@startuml\nA -> B : {}\n@enduml", "word ".repeat(20_000));
        let many = format!("@startuml\n{}@enduml", (0..300).map(|i| format!("A{i} --> A{}\n", i * 7 % 300)).collect::<String>());
        for source in [
            "", "@startuml", "@enduml", "\u{0}\u{1}\u{2}", "@startuml\nA -> \n@enduml", "@startuml\n!include /etc/passwd\nA -> B\n@enduml",
            "@startuml\n!include https://example.com/x.puml\nA -> B\n@enduml", "@startuml\n!procedure $a()\n$a()\n!endprocedure\n$a()\n@enduml",
            "@startjson\n{\"a\":\n@endjson", "@startyaml\n: : :\n\t- x\n@endyaml", "@startgantt\n[x] lasts 99999999999 days\n@endgantt",
            "@startuml\nsprite $x [9999x9999/16] {\nFF\n}\nA -> B : <$x>\n@enduml", "@startsalt\n{{{{{{{{\n@endsalt", &deep_nest, &long, &many,
        ] {
            let begin = std::time::Instant::now();
            if let Ok(svg) = diagram_svg("plantuml", source, &colors()) {
                assert!(!svg.contains("root:"), "a file of the computer in the drawing");
                let _ = Drawing::new(&svg);
            }
            assert!(begin.elapsed().as_secs() < 20, "{:.60} took {:?}", source, begin.elapsed());
        }
    });
}

/// A picture that names a file or a share would fetch it, and on Windows tell the share who is asking.
#[test]
fn a_drawing_fetches_no_file_and_no_address() {
    let dir = std::env::temp_dir().join(format!("euklid-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("red.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255])).save(&png).unwrap();
    for href in [png.to_string_lossy().into_owned(), format!("file://{}", png.display()), "https://example.com/red.png".into(), r"\\host\share\red.png".into()] {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image href="{href}" width="8" height="8"/></svg>"#);
        let p = Drawing::new(&svg).unwrap().paint(1.0).unwrap();
        assert!(p.data.iter().all(|b| *b == 0), "{href} was drawn");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
