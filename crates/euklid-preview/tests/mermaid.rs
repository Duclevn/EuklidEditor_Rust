//! Samples of Mermaid's own documentation and tests (MIT, see `tests/data/mermaid/LICENSE`) against what the preview of 1.1.1
//! draws of them: size, colours and words (`tests/data/mermaid-reference.tsv`, written with `tools/reference`).

use euklid_paint::Color;
use euklid_preview::draw::{diagram, DiagramColors};
use resvg::usvg::{Group, Node, Paint};
use std::collections::BTreeSet;

fn colors() -> DiagramColors {
    let c = |s| Color::hex(s).unwrap();
    DiagramColors { background: c("#FDF9F6"), text: c("#26272B"), fill: c("#F2EDEA"), stroke: c("#D9D4D1"), accent: c("#C2410C"), line: c("#5B5B5B") }
}

#[derive(Default)]
struct Seen {
    ink: BTreeSet<String>,
    letters: String,
}

fn look(g: &Group, seen: &mut Seen) {
    let hex = |kind: char, p: &Paint, opacity: f32| match p {
        Paint::Color(c) if opacity >= 0.03 => Some(format!("{kind}#{:02x}{:02x}{:02x}", c.red, c.green, c.blue)),
        _ => None,
    };
    for n in g.children() {
        match n {
            Node::Group(g) => look(g, seen),
            Node::Path(p) if p.is_visible() => {
                seen.ink.extend(p.fill().and_then(|f| hex('f', f.paint(), f.opacity().get())));
                seen.ink.extend(p.stroke().and_then(|s| hex('s', s.paint(), s.opacity().get())));
            }
            Node::Text(t) => {
                for c in t.chunks() {
                    seen.letters.push_str(c.text());
                    seen.letters.push(' ');
                    seen.ink.extend(c.spans().iter().filter_map(|s| s.fill()).filter_map(|f| hex('t', f.paint(), f.opacity().get())));
                }
            }
            _ => {}
        }
    }
}

/// The same but for what rounding makes of a colour.
fn alike(a: &str, b: &str) -> bool {
    let part = |s: &str, i: usize| i32::from_str_radix(&s[i..i + 2], 16).unwrap();
    a[..1] == b[..1] && [2, 4, 6].iter().all(|i| (part(a, *i) - part(b, *i)).abs() <= 1)
}

fn work() {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    // The commits of a git graph have names made up anew each time.
    let hash = regex::Regex::new(r"\b[0-9a-f]{7}\b").unwrap();
    let mut wrong = vec![];
    let mut count = 0;
    for row in std::fs::read_to_string(data.join("mermaid-reference.tsv")).unwrap().lines() {
        let [name, w, h, ink, letters] = row.split('\t').collect::<Vec<_>>()[..] else { panic!("{row}") };
        let source = std::fs::read_to_string(data.join(format!("mermaid/{name}.mmd"))).unwrap();
        count += 1;
        let d = match diagram("mermaid", &source, &colors()) {
            Ok(d) => d,
            Err(e) => {
                wrong.push(format!("{name}: {e}"));
                continue;
            }
        };
        let mut seen = Seen::default();
        look(d.tree().root(), &mut seen);
        let lost: Vec<_> = ink.split(' ').filter(|i| !seen.ink.iter().any(|s| alike(s, i))).collect();
        if !lost.is_empty() {
            wrong.push(format!("{name}: no {lost:?} among {:?}", seen.ink));
        }
        let mut left: Vec<char> = hash.replace_all(&seen.letters, "hash").chars().collect();
        let missing: String = letters.chars().filter(|c| left.iter().position(|l| l == c).map(|i| left.swap_remove(i)).is_none()).collect();
        if !missing.is_empty() {
            wrong.push(format!("{name}: the letters {missing:?} are missing"));
        }
        // Other fonts on another system, so only close.
        let near = if cfg!(target_os = "linux") { 0.05 } else { 0.2 };
        // 1.1.1 sets the words of use cases beside their ovals, and the ovals further apart.
        let slack = if cfg!(target_os = "linux") && !name.starts_with("usecase") { 2.0 } else { 18.0 };
        let (w, h): (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());
        if (d.width - w).abs() > w * near + 2.0 || (d.height - h).abs() > h * near + slack {
            wrong.push(format!("{name}: {:.0}x{:.0} in place of {w}x{h}", d.width, d.height));
        }
    }
    assert!(count >= 90, "{count}");
    assert!(wrong.is_empty(), "{} of {count}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn mermaids_own_samples_look_as_in_the_original() {
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap()
}

#[test]
fn what_a_diagram_asks_for_comes_over_the_theme() {
    let d = |s: &str| {
        let mut seen = Seen::default();
        look(diagram("mermaid", s, &colors()).unwrap().tree().root(), &mut seen);
        seen
    };
    assert!(d("graph LR\n A-->B").ink.contains("f#f2edea"));
    let own = d("%%{init: {\"theme\":\"base\",\"themeVariables\":{\"primaryColor\":\"#112233\",\"mainBkg\":\"#112233\"}}}%%\ngraph LR\n A-->B");
    assert!(own.ink.contains("f#112233"), "{:?}", own.ink);
    let front = d("---\nconfig:\n  themeVariables:\n    mainBkg: \"#445566\"\n---\ngraph LR\n A-->B");
    assert!(front.ink.contains("f#445566"), "{:?}", front.ink);
}

#[test]
fn words_of_a_page_inside_a_drawing_are_drawn() {
    let words = |s: &str| {
        let mut seen = Seen::default();
        look(diagram("mermaid", s, &colors()).unwrap().tree().root(), &mut seen);
        seen.letters
    };
    let board = words("kanban\n  Todo\n    [Viết tài liệu]\n  Done\n    [Buy milk]\n");
    for w in ["Todo", "Done", "tài liệu", "milk"] {
        assert!(board.contains(w), "{w} in {board:?}");
    }
    let once = words("sequenceDiagram\n  participant A as Người dùng\n  A->>B: Xin chào\n");
    assert_eq!(once.matches("Xin chào").count(), 1, "{once:?}");
}
