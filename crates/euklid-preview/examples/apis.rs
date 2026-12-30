//! The words of OpenAPI documents as the preview shows them, one JSON line for each:
//! `ls some/*.yaml | cargo run -p euklid-preview --example apis`. `tools/reference/openapi.py` compares them with Swagger UI's.
use euklid_paint::Color;
use euklid_preview::draw::DiagramColors;
use euklid_preview::page::{Page, Theme};
use std::io::BufRead;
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

fn words(p: &mut Page) -> String {
    while p.work(Duration::from_secs(5)) {}
    p.select_all();
    p.selected_text().unwrap_or_default()
}

fn main() {
    let work = || {
        for f in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            let begin = Instant::now();
            let blocks = euklid_preview::structured::openapi(&text);
            let read = begin.elapsed().as_millis();
            let mut p = Page::new(theme(), || {});
            p.resize(900, 900, 1.0);
            p.set_blocks(blocks);
            let shut = words(&mut p);
            p.fold_all(true);
            let open = words(&mut p);
            println!("{}", serde_json::json!({ "file": f, "read": read, "ms": begin.elapsed().as_millis(), "shut": shut, "open": open }));
        }
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap();
}
