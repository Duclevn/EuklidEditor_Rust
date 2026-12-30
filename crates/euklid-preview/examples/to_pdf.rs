//! A Markdown document on paper, as Export as PDF makes it: `… --example to_pdf -- IN.md OUT.pdf`.
use euklid_paint::Color;
use euklid_preview::draw::DiagramColors;
use euklid_preview::page::export::{export, Request};
use euklid_preview::{markdown, Theme};
use std::sync::atomic::AtomicBool;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let c = |s: &str| Color::hex(s).unwrap();
    let theme = Theme {
        background: c("#FFFFFF"),
        foreground: c("#26272B"),
        muted: c("#6B6B6B"),
        link: c("#0B62C4"),
        accent: c("#C2410C"),
        code_background: c("#F4F4F4"),
        border: c("#D9D4D1"),
        rule: c("#D9D4D1"),
        quote: c("#6B6B6B"),
        subtle: c("#F8F8F8"),
        paper: c("#FFFFFF"),
        paper_border: c("#D9D4D1"),
        api_paper: c("#FFFFFF"),
        api_border: c("#D9D4D1"),
        selection: c("#CCDDFF"),
        error: c("#B00020"),
        alert_note: c("#0B62C4"),
        alert_good: c("#1A7F37"),
        alert_careful: c("#9A6700"),
        alert_danger: c("#CF222E"),
        syntax: [c("#26272B"); euklid_syntax::Class::COUNT],
        diagram: DiagramColors { background: c("#FFFFFF"), text: c("#26272B"), fill: c("#F2EDEA"), stroke: c("#D9D4D1"), accent: c("#C2410C"), line: c("#5B5B5B") },
    };
    let folder = std::path::Path::new(&a[0]).parent().map(Into::into);
    let work = move || {
        let r = Request { blocks: markdown::parse(&std::fs::read_to_string(&a[0]).unwrap()), theme, folder, title: a[0].clone() };
        let (bytes, pages) = export(r, &AtomicBool::new(false)).unwrap().unwrap();
        std::fs::write(&a[1], bytes).unwrap();
        println!("{pages} pages");
    };
    std::thread::Builder::new().stack_size(32 << 20).spawn(work).unwrap().join().unwrap();
}
