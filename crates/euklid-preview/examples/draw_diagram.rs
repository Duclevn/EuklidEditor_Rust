//! Draws diagram files as the previews do: `cargo run -p euklid-preview --example draw_diagram -- outdir a.puml b.mmd …`;
//! with `SVG=dir` it leaves what the engines wrote there too.
use euklid_paint::Color;
use euklid_preview::draw::{diagram, diagram_svg, DiagramColors};
use std::path::Path;

fn main() {
    let mut files: Vec<String> = std::env::args().skip(1).collect();
    let out = files.remove(0);
    let c = |s| Color::hex(s).unwrap();
    let colors = DiagramColors { background: c("#FDF9F6"), text: c("#26272B"), fill: c("#F2EDEA"), stroke: c("#D9D4D1"), accent: c("#C2410C"), line: c("#5B5B5B") };
    let work = move || {
        for f in files {
            let (f, begin) = (Path::new(&f), std::time::Instant::now());
            let source = std::fs::read_to_string(f).unwrap();
            let name = f.file_stem().unwrap().to_string_lossy();
            let language = match f.extension().and_then(|e| e.to_str()) {
                Some("mmd") => "mermaid",
                Some("svg") => "svg",
                _ => "plantuml",
            };
            if let (Some(to), Ok(svg)) = (std::env::var_os("SVG"), diagram_svg(language, &source, &colors)) {
                std::fs::write(Path::new(&to).join(format!("{name}.svg")), svg).unwrap();
            }
            match diagram(language, &source, &colors) {
                Ok(d) => {
                    let took = begin.elapsed();
                    let p = d.paint(1.0).unwrap();
                    let png = image::RgbaImage::from_raw(p.width, p.height, p.data.to_vec()).unwrap();
                    png.save(Path::new(&out).join(format!("{name}.png"))).unwrap();
                    println!("{name}: {}x{} in {took:.1?}", p.width, p.height);
                }
                Err(e) => println!("{name}: {e}"),
            }
        }
    };
    // As in the app: the engines call themselves deeply.
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap();
}
