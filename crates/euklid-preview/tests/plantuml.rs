//! Every sample is drawn and compared with what the preview of 1.1.1 draws of it, which runs PlantUML 1.2026.9: the size,
//! the place of every word, and the number of boxes, rounds and polygons (`tests/data/plantuml-reference.tsv`, written by
//! `tools/reference/plantuml_tsv.py`).

use euklid_paint::Color;
use euklid_preview::draw::{diagram, diagram_svg, DiagramColors, Drawing};
use std::collections::BTreeMap;

/// What the engine cannot draw yet; docs/PARITY.md tells it too. A sample that begins to work must leave this list.
const MISSING: [&str; 12] = [
    "nwdiag", "regex", "kind_board", "kind_chronology", "kind_creole", "kind_dot", "kind_files",
    "kind_git", "kind_nwdiag", "kind_regex", "kind_wire", "seq04",
];

/// Texts that 1.1.1 refuses as well.
const REFUSED: [&str; 2] = ["bad-syntax", "empty"];

/// Drawn with all its words, some of them elsewhere, for a reason that docs/PARITY.md gives: themes and `scale` are
/// honoured, the signs in the middle of a link and every page are drawn, lines are straight where `handwritten` bends
/// them, a drawing of many boxes may be arranged otherwise.
const OTHERWISE: [&str; 72] = [
    "cjk-emoji", "cls59", "kind_hcl", "seq02",
    "act33", "chen", "class-basic", "class-packages", "cls11", "cls12", "cls42", "cls49", "cls50", "cls51", "cls54", "cls56",
    "cls57", "component", "dsc02", "dsc04", "dsc13", "object-map", "old0", "old1", "rectangles", "seq46", "sequence-style",
    "shape-t7", "shape-u1", "shape-u2", "shape-w2", "shape-w3", "sta06", "sta18", "sta28", "state", "usecase",
    "fe_act120", "fe_act142", "fe_act143", "fe_cla038", "fe_cla061", "fe_cla065", "fe_com085", "fe_com087", "fe_com095", "fe_lol_a4",
    "fe_lol_a7", "fe_lol_a8", "fe_lol_c3", "fe_lol_c4", "fe_ob6", "fe_obj145", "fe_seq007", "fe_seq013", "fe_seq032", "fe_sta101", "fe_sta102",
    "fe_sta104", "fe_sta105", "fe_sta106", "fe_sta107", "fe_sta108", "fe_sta113", "fe_sta114", "fe_sta115", "fe_sta116", "fe_use071", "fe_use072",
    "fe_use076", "fe_use077", "seq19",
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
    /// Boxes, rounds and polygons.
    shapes: [usize; 3],
    words: Vec<(f32, f32, String)>,
}

fn reference() -> BTreeMap<String, Words> {
    let mut all: BTreeMap<String, Words> = BTreeMap::new();
    for l in include_str!("data/plantuml-reference.tsv").lines() {
        let mut p = l.split('\t');
        if let Some(shapes) = l.split_once("\tshapes\t") {
            let mut n = shapes.1.split('\t').map(|n| n.parse().unwrap());
            all.get_mut(shapes.0).unwrap().shapes = std::array::from_fn(|_| n.next().unwrap());
            continue;
        }
        let (name, x, y, word) = (p.next().unwrap(), p.next().unwrap(), p.next().unwrap(), p.next().unwrap_or(""));
        let (x, y) = (x.parse().unwrap(), y.parse().unwrap());
        let of = all.entry(name.to_owned()).or_insert(Words { size: (0.0, 0.0), shapes: [0; 3], words: vec![] });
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
    let count = |tag: &str| svg.matches(tag).count();
    let shapes = [count("<rect "), count("<ellipse ") + count("<circle "), count("<polygon ")];
    let mut out = Words { size: (w.parse().unwrap(), h.parse().unwrap()), shapes, words: vec![] };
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
        assert!(samples.len() > 470, "{} samples", samples.len());
        let mut wrong = vec![];
        for (name, theirs) in &reference {
            let ours = diagram_svg("plantuml", &samples[name], &colors());
            if REFUSED.contains(&&name[..]) {
                assert!(ours.is_err(), "{name}");
                continue;
            }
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
                    // The letter in the circle of a class starts elsewhere in the two sources and is drawn in the same place.
                    Some(i) => far = far.max(gap(&left.remove(i)) - if w.chars().count() == 1 { 2.0 } else { 0.0 }),
                    None => lost.push(w),
                }
            }
            // 1.1.1 does not know the first two kinds, shows the quotes of a name in the third, and writes a text twice in the others.
            if !lost.is_empty() && !["chen", "kind_hcl", "fe_lol_a4", "fe_lol_c3", "fe_seq013", "seq19"].contains(&&name[..]) {
                wrong.push(format!("{name}: without the words {lost:?}"));
            }
            let size = (ours.size.0 - theirs.size.0).abs().max((ours.size.1 - theirs.size.1).abs());
            // The code font is another one on Windows, and in a few samples its text is what is widest.
            let room = if cfg!(windows) && far <= 3.0 { 20.0 } else { 4.0 };
            if is_in(&OTHERWISE) {
                if !cfg!(windows) && ours.shapes == theirs.shapes && far <= 4.0 && size <= 4.0 && lost.is_empty() {
                    wrong.push(format!("{name} stands as it should now: take it from the list"));
                }
                continue;
            }
            if ours.shapes != theirs.shapes {
                wrong.push(format!("{name}: boxes, rounds and polygons {:?}, not {:?}", ours.shapes, theirs.shapes));
            }
            if far > 4.0 || size > room {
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
/// Its notes ask for places that contradict each other: PlantUML itself never comes to an end with it.
#[test]
fn notes_in_parts_beside_each_other() {
    deep(|| {
        let source = "@startuml\na -> b: một\nnote right\nn1\nend note\npar2\nb -> c: hai\nnote right\nn2\nend note\nend\n@enduml\n";
        let svg = diagram_svg("plantuml", source, &colors()).unwrap();
        let w = words(&svg);
        assert!(!w.words.is_empty() && w.size.0 < 1000.0 && w.size.1 < 1000.0, "{:?}", w.size);
    });
}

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
