//! Paints formulas under each other: `… --example formula_png -- OUT.png IN.json [name …]`, with `[{name, tex, display}]`.
use euklid_preview::draw;
use resvg::tiny_skia::{Color, Pixmap, PixmapPaint, PixmapRef, Transform};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let all: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let pictures: Vec<_> = all
        .iter()
        .filter(|f| a.len() < 3 || a[2..].iter().any(|n| f["name"] == n.as_str()))
        .filter_map(|f| draw::formula(f["tex"].as_str().unwrap(), f["display"].as_bool().unwrap_or(false), 24.0, euklid_paint::Color::rgb(0, 0, 0)).map_err(|e| eprintln!("{}: {e}", f["name"])).ok())
        .map(|f| f.picture)
        .collect();
    let (w, h) = (pictures.iter().map(|p| p.width).max().unwrap_or(1) + 20, pictures.iter().map(|p| p.height + 16).sum::<u32>() + 16);
    let mut out = Pixmap::new(w.min(4000), h).unwrap();
    out.fill(Color::WHITE);
    let mut y = 16;
    for p in &pictures {
        out.draw_pixmap(10, y, PixmapRef::from_bytes(&p.data, p.width, p.height).unwrap(), &PixmapPaint::default(), Transform::identity(), None);
        y += p.height as i32 + 16;
    }
    out.save_png(&a[0]).unwrap();
}
