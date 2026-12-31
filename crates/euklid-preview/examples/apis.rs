//! The words of OpenAPI documents as the preview shows them, one JSON line for each:
//! `ls some/*.yaml | cargo run -p euklid-preview --example apis`. `tools/reference/openapi.py` compares them with Swagger UI's.
use euklid_paint::Color;
use euklid_preview::draw::DiagramColors;
use euklid_preview::flow::Kind;
use euklid_preview::page::{Page, Theme};
use euklid_preview::structured::{self, Value, Written};
use euklid_preview::openapi;
use std::io::BufRead;
use std::time::{Duration, Instant};

fn color(s: &str) -> Color {
    Color::hex(s).unwrap()
}
fn colors() -> DiagramColors {
    DiagramColors { background: color("#FDF9F6"), text: color("#26272B"), fill: color("#F2EDEA"), stroke: color("#D9D4D1"), accent: color("#C2410C"), line: color("#5B5B5B") }
}
fn theme() -> Theme {
    let (white, black, grey) = if std::env::var_os("DARK").is_some() { (color("#202024"), color("#E8E8E8"), color("#404040")) } else { (color("#FFFFFF"), color("#202020"), color("#808080")) };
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
        api_paper: color("#FFFFFF"),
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

/// What 1.1.1 does to every text of an API's documentation before Swagger UI gets it: links are their words, addresses
/// and tags are gone. With the variable AS111 the same is done here, so that both start from the same.
/// From OpenAPI 3.0 on what is no address any more is left out there, with the words that stood on it.
fn as_before(v: Value, new: bool, key: &str) -> Value {
    use regex::Regex;
    use std::sync::LazyLock;
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"!\[([^\]]*)\]\([^)]*\)", "$1"),
            (r"\[([^\]]*)\]\([^)]*\)", "$1"),
            (r"\[([^\]]*)\]\[[^\]]*\]", "$1"),
            (r"(?i)<((?:https?|file|data|javascript):[^>]+)>", "[external reference removed]"),
            (r"(?i)(?-u:\b)(?:https?|file|data|javascript):[^\s<>)]+", "[external reference removed]"),
        ]
        .map(|(r, t)| (Regex::new(r).unwrap(), t))
        .into()
    });
    match v {
        Value::Text(t) => {
            let t = RULES.iter().fold(t, |t, (r, by)| r.replace_all(&t, *by).into_owned());
            let t = if t.contains(['<', '&']) {
                let html = scraper::Html::parse_fragment(&t);
                let gone = ["script", "style", "iframe", "title", "noscript", "template"];
                html.tree.root().descendants().filter(|n| !n.ancestors().any(|a| a.value().as_element().is_some_and(|e| gone.contains(&e.name())))).filter_map(|n| n.value().as_text().map(|t| t.to_string())).collect()
            } else {
                t
            };
            Value::Text(if new && key == "url" && t.contains("[external") { String::new() } else { t })
        }
        Value::List(l) => Value::List(l.into_iter().map(|v| as_before(v, new, key)).collect()),
        Value::Map(m) => Value::Map(m.into_iter().map(|(k, v)| {
            let v = as_before(v, new, &k);
            (k, v)
        }).collect()),
        v => v,
    }
}

fn words(p: &mut Page) -> String {
    while p.work(Duration::from_secs(5)) {}
    p.select_all();
    p.selected_text().unwrap_or_default()
}

/// The whole page, with the variables DARK, SHOTS for the folder, and WIDTH.
fn picture(p: &mut Page, name: &str) {
    let Ok(dir) = std::env::var("SHOTS") else { return };
    p.clear_selection();
    let w = width();
    let mut h = 0;
    // What is long in itself is known only once it is seen.
    for _ in 0..3 {
        h = (p.content_height().ceil() as u32).clamp(1, 12000);
        p.resize(w, h, 1.0);
        while p.work(Duration::from_secs(5)) {}
    }
    let mut d = vec![0; (w * h * 4) as usize];
    p.paint(&mut euklid_paint::Canvas::new(&mut d, w, h));
    d.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c[3] = 255);
    let png = resvg::tiny_skia::Pixmap::from_vec(d, resvg::tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap();
    png.save_png(format!("{dir}/{name}.png")).unwrap();
}
fn width() -> u32 {
    std::env::var("WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(900)
}

fn main() {
    let before = std::env::var("AS111").is_ok();
    let work = move || {
        for f in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            let begin = Instant::now();
            let written = if f.ends_with(".json") { Written::Json } else { Written::Yaml };
            let Some(mut blocks) = openapi::blocks(&text, written) else {
                eprintln!("{f}: no API");
                continue;
            };
            if before && matches!(blocks[0].kind, Kind::Api(_)) {
                blocks = {
                    let v = structured::parse(&text, written).unwrap();
                    let new = v.get("openapi").is_some();
                    openapi::blocks_of(as_before(v, new, ""))
                };
            }
            let read = begin.elapsed().as_millis();
            let mut p = Page::new(theme(), || {});
            p.resize(width(), 900, 1.0);
            p.set_blocks(blocks);
            let name = f.rsplit("APIs/").next().unwrap().replace('/', "_");
            let shut = words(&mut p);
            picture(&mut p, &format!("{name}-shut"));
            p.open_operations();
            let open = words(&mut p);
            picture(&mut p, &format!("{name}-open"));
            let ms = begin.elapsed().as_millis();
            p.show_schemas(2);
            let schemas = words(&mut p);
            picture(&mut p, &format!("{name}-schemas"));
            println!("{}", serde_json::json!({ "file": f, "read": read, "ms": ms, "shut": shut, "open": open, "schemas": schemas }));
        }
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(work).unwrap().join().unwrap();
}
