//! Draws many files and says how each went, one line each: `cargo run -p euklid-preview --example survey -- outdir files…`.
//! With a folder instead of `-`, the drawings go there as SVG and the words that will be seen as `.txt`.
use euklid_paint::Color;
use euklid_preview::draw::{diagram_in_time, diagram_svg, DiagramColors, Drawing};
use resvg::usvg::{Group, Node};
use std::path::Path;

fn words(g: &Group, out: &mut String) {
    for n in g.children() {
        match n {
            Node::Group(g) => words(g, out),
            Node::Text(t) if t.bounding_box().width() > 0.0 => t.chunks().iter().for_each(|c| {
                out.push_str(c.text());
                out.push('\n');
            }),
            _ => {}
        }
    }
}

fn main() {
    let mut files: Vec<String> = std::env::args().skip(1).collect();
    let out = files.remove(0);
    let c = |s| Color::hex(s).unwrap();
    let colors = DiagramColors { background: c("#FDF9F6"), text: c("#26272B"), fill: c("#F2EDEA"), stroke: c("#D9D4D1"), accent: c("#C2410C"), line: c("#5B5B5B") };
    std::panic::set_hook(Box::new(|p| eprintln!("PANIC {p}")));
    let work = move || {
        for f in files {
            let Ok(source) = std::fs::read_to_string(&f) else { continue };
            let p = Path::new(&f);
            let language = if p.extension().is_some_and(|e| e == "mmd") { "mermaid" } else { "plantuml" };
            let begin = std::time::Instant::now();
            let r: Result<Drawing, String> = diagram_in_time(language, &source, &colors);
            let ms = begin.elapsed().as_millis();
            let name = p.file_stem().unwrap().to_string_lossy();
            match r {
                Ok(d) => {
                    if out != "-" {
                        let to = Path::new(&out);
                        std::fs::write(to.join(format!("{name}.svg")), diagram_svg(language, &source, &colors).unwrap()).unwrap();
                        let mut seen = String::new();
                        words(d.tree().root(), &mut seen);
                        std::fs::write(to.join(format!("{name}.txt")), seen).unwrap();
                    }
                    println!("{name}\tok\t{ms}\t{:.0}x{:.0}", d.width, d.height);
                }
                Err(e) => println!("{name}\tno\t{ms}\t{}", e.replace('\n', " ⏎ ")),
            }
        }
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap();
}
