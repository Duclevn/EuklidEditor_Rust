//! Sets formulas and says where each sign stands, one JSON line for each: `… --example formulas -- IN.json` with
//! `[{name, tex, display}]`. `tools/reference/katex.py` compares it with KaTeX.
use euklid_preview::draw;
use serde_json::{json, Value};

fn main() {
    let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(std::env::args().nth(1).expect("a file")).unwrap()).unwrap();
    let work = move || {
        std::panic::set_hook(Box::new(|p| eprintln!("PANIC {p}")));
        for f in all {
            let (tex, display) = (f["tex"].as_str().unwrap().to_owned(), f["display"].as_bool().unwrap_or(false));
            let r = draw::formula_items(&tex, display, euklid_paint::Color::rgb(0, 0, 0));
            let out = match r {
                Ok(l) => {
                    let (mut signs, mut lines, mut paths) = (vec![], 0, 0);
                    for i in &l.items {
                        match i {
                            ratex_types::DisplayItem::GlyphPath { x, y, scale, font, char_code, .. } => signs.push(json!([char::from_u32(*char_code).unwrap_or('?').to_string(), x, l.height - y, scale, font])),
                            ratex_types::DisplayItem::Path { .. } => paths += 1,
                            _ => lines += 1,
                        }
                    }
                    json!({ "name": f["name"], "width": l.width, "height": l.height, "depth": l.depth, "signs": signs, "lines": lines, "paths": paths })
                }
                Err(e) => json!({ "name": f["name"], "error": e }),
            };
            println!("{out}");
        }
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap();
}
