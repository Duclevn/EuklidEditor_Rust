//! Proof: draw Mermaid, PlantUML and math blocks of a Markdown file with no browser and no JS.
//! `cargo run --release -p euklid-preview --example proof_diagrams -- in.md outdir`
use std::{fs, path::Path, time::Instant};

fn svg_png(svg: &str, out: &Path) -> Result<(u32, u32), String> {
    let fonts = resvg::usvg::FontdbResolver::system();
    let res = resvg::usvg::Resolvers { font: &fonts, ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(svg, &Default::default(), &res).map_err(|e| e.to_string())?;
    let s = tree.size().to_int_size();
    let mut pm = resvg::tiny_skia::Pixmap::new(s.width().max(1), s.height().max(1)).ok_or("size")?;
    pm.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(&tree, Default::default(), &mut pm.as_mut());
    pm.save_png(out).map_err(|e| e.to_string())?;
    Ok((s.width(), s.height()))
}

fn main() {
    std::panic::set_hook(Box::new(|i| eprintln!("PANIC {i}")));
    let a: Vec<String> = std::env::args().collect();
    let src = fs::read_to_string(&a[1]).unwrap();
    let out = Path::new(&a[2]);
    fs::create_dir_all(out).unwrap();
    let mut lang = String::new();
    let mut body = String::new();
    let mut n = 0;
    for line in src.lines() {
        if let Some(l) = line.strip_prefix("```") {
            if lang.is_empty() && !l.is_empty() { lang = l.trim().into(); body.clear(); continue; }
            if !lang.is_empty() {
                n += 1;
                let t = Instant::now();
                let p = out.join(format!("{n:02}-{lang}.png"));
                let r = match lang.as_str() {
                    "mermaid" => merman::Renderer::new().render_svg(&body).map_err(|e| e.to_string())
                        .and_then(|o| { fs::write(p.with_extension("svg"), o.svg()).unwrap(); svg_png(&o.svg(), &p) }),
                    "plantuml" | "puml" => std::panic::catch_unwind(|| plantuml_little::convert(&body)).map_err(|_| "panic".to_string()).and_then(|r| r.map_err(|e| e.to_string())).map_err(|e| e.to_string())
                        .and_then(|s| { fs::write(p.with_extension("svg"), &s).unwrap(); svg_png(&s, &p) }),
                    "math" => ratex_parser::parse(&body).map_err(|e| format!("{e:?}")).and_then(|ast| {
                        let b = ratex_layout::layout(&ast, &ratex_layout::LayoutOptions::default());
                        let dl = ratex_layout::to_display_list(&b);
                        let png = ratex_render::render_to_png(&dl, &Default::default())?;
                        fs::write(&p, png).unwrap();
                        Ok((0, 0))
                    }),
                    _ => { lang.clear(); continue }
                };
                println!("{n:02} {lang:9} {:7.1} ms  {:?}  {}", t.elapsed().as_secs_f64() * 1e3, r, body.lines().find(|l| !l.trim().is_empty() && !l.starts_with('@')).unwrap_or(""));
                lang.clear();
            }
            continue;
        }
        body.push_str(line); body.push('\n');
    }
}
