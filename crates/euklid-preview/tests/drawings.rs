//! SVG files with the ways to write style that drawing programs use today, and what a browser makes of them. Each was
//! compared with a browser's picture once (`tools/reference/svg.py`); here one or two points of it are looked at.
use euklid_preview::draw::Drawing;

fn point(svg: &str, x: u32, y: u32) -> [u8; 4] {
    let d = Drawing::of_file(svg).unwrap_or_else(|e| panic!("{e}: {svg}"));
    let p = d.paint(1.0).unwrap();
    let i = ((y * p.width + x) * 4) as usize;
    let [r, g, b, a] = [0, 1, 2, 3].map(|n| p.data[i + n] as u32);
    let whole = |c: u32| (c * 255 + a / 2).checked_div(a).unwrap_or(0) as u8;
    [whole(r), whole(g), whole(b), a as u8]
}
fn page(inside: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">{inside}</svg>"#)
}
const GREEN: [u8; 4] = [0, 170, 0, 255];

#[test]
fn colors_however_they_are_written() {
    let solid = |r, g, b| [r, g, b, 255];
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
    for (color, want) in [
        ("#0a0", GREEN),
        ("#00aa0080", [0, 170, 0, 128]),
        ("rgb(0 170 0)", GREEN),
        ("rgb(0 170 0 / 50%)", [0, 170, 0, 128]),
        ("rgba(0, 170, 0, 50%)", [0, 170, 0, 128]),
        ("RGB(0,170,0)", GREEN),
        ("hsl(120deg 100% 33.333%)", GREEN),
        ("rebeccapurple", solid(102, 51, 153)),
        ("light-dark(#00aa00, #ff0000)", GREEN),
        ("light-dark(rgb(0, 170, 0), var(--ge-dark-color, #121212))", GREEN),
        ("var(--missing, #00aa00)", GREEN),
        ("var(--missing, var(--too, #0a0))", GREEN),
        ("color(display-p3 1 0 0)", solid(255, 0, 0)),
        ("color(srgb 0 0.6667 0)", GREEN),
        ("color-mix(in srgb, red 50%, blue)", solid(128, 0, 128)),
        ("oklch(0.7 0.15 200)", solid(0, 183, 195)),
        ("CurrentColor", solid(0, 0, 255)),
        ("url(#missing) #0a0", GREEN),
        ("CanvasText", solid(0, 0, 0)),
    ] {
        for way in [format!(r#"fill="{color}""#), format!(r#"fill="orange" style="fill: {color}""#)] {
            let svg = page(&format!(r#"<g fill="teal" color="blue"><rect width="100" height="100" {way}/></g>"#));
            let got = point(&svg, 50, 50);
            assert!(near(got, want), "{way}: {got:?}, not {want:?}");
        }
    }
    // What is no colour counts as not said: the attribute counts, or what is handed on.
    for bad in ["#12345", "nocolor", "rgb(1,2)", "light-dark(red)x", "'red'", "12"] {
        assert_eq!(point(&page(&format!(r##"<rect width="100" height="100" fill="#0a0" style="fill:{bad}"/>"##)), 50, 50), GREEN, "{bad}");
        assert_eq!(point(&page(&format!(r##"<g fill="#0a0"><rect width="100" height="100" fill="{bad}"/></g>"##)), 50, 50), GREEN, "{bad}");
    }
    // One with a variable that is not there undoes the attribute too.
    assert_eq!(point(&page(r##"<g fill="#0a0"><rect width="100" height="100" fill="red" style="fill:var(--no)"/></g>"##), 50, 50), GREEN);
}

#[test]
fn rules_find_their_elements() {
    let rect = r#"<rect width="100" height="100" class="x a" id="i" data-k="v"/>"#;
    for css in [
        ".b, .a { fill: #0a0 }",
        "g > rect { fill: #0a0 }",
        "svg g rect { fill: #0a0 }",
        "#i { fill: #0a0 } rect { fill: red } .a { fill: blue }",
        "rect { fill: #0a0 !important } #i { fill: red }",
        "rect { fill: #0a0 } @media (prefers-color-scheme: dark) { rect { fill: red } }",
        "@media screen { rect { fill: #0a0 } } @media print { rect { fill: red } }",
        "@media (max-width: 200px) { rect { fill: #0a0 } } @media (min-width: 200px) { rect { fill: red } }",
        ":root { --c: #0a0 } rect { fill: var(--c) }",
        ":root { --a: #0a0; --b: var(--a) } rect { fill: var(--b) }",
        "svg { --c: red } g { --c: #0a0 } rect { fill: var(--c) }",
        "<![CDATA[ rect { fill: #0a0 } ]]>",
        "/* a { */ rect/**/{ fill: /* red */ #0a0 }",
        "@import url('x.css'); @font-face { font-family: q; src: url(data:a;b) } rect { fill: #0a0 }",
        "@keyframes k { from { fill: red } to { fill: red } } rect { fill: #0a0 }",
        "rect:nth-child(2) { fill: #0a0 }",
        "rect:nth-child(2n) { fill: #0a0 } rect:nth-child(odd) { fill: red }",
        "rect:first-of-type { fill: #0a0 }",
        "rect:last-child { fill: #0a0 }",
        "rect:not(.z) { fill: #0a0 } rect:not(.a) { fill: red }",
        ":is(rect, circle) { fill: #0a0 }",
        "[data-k='v'] { fill: #0a0 } [data-k=w] { fill: red }",
        "[class^=\"x\"] { fill: #0a0 }",
        "path + rect { fill: #0a0 }",
        "path ~ rect { fill: #0a0 }",
        "* { fill: #0a0 }",
        "g { &amp; rect { fill: #0a0 } }",
        "g { .a { fill: #0a0 } fill: red }",
        "rect:hover { fill: red } rect { fill: #0a0 }",
        "rect { fill: #0a0 } rect::before { fill: red } rect:unheard { fill: red }",
        "@layer x { rect { fill: #0a0 } }",
        "rect { fill: #0a0; ; nonsense; fill: }",
    ] {
        assert_eq!(point(&page(&format!("<style>{css}</style><g><path/>{rect}</g>")), 50, 50), GREEN, "{css}");
    }
}

#[test]
fn sizes_places_and_the_page_from_css() {
    let clear = [0; 4];
    let two = |inside: &str| (point(&page(inside), 50, 50), point(&page(inside), 5, 5));
    for shape in [
        r#"<style>circle{cx:50px;cy:50px;r:20px;fill:#0a0}</style><circle/>"#,
        r#"<style>rect{x:30px;y:30px;width:40px;height:40px;fill:#0a0}</style><rect/>"#,
        r#"<style>path{d:path('M30 30h40v40h-40z');fill:#0a0}</style><path/>"#,
        r##"<rect width="40" height="40" fill="#0a0" style="transform: translate(30px, 30px)"/>"##,
        r##"<rect width="40" height="40" fill="#0a0" style="translate: 30px 30px"/>"##,
        r##"<rect x="40" y="40" width="20" height="20" fill="#0a0" style="transform:scale(2);transform-origin:center"/>"##,
        r##"<rect x="40" y="40" width="20" height="20" fill="#0a0" style="transform:rotate(45deg);transform-box:fill-box;transform-origin:50% 50%"/>"##,
        r##"<path d="M40 40h20v20h-20z" fill="#0a0" style="scale:2;transform-box:fill-box;transform-origin:center"/>"##,
    ] {
        assert_eq!(two(shape), (GREEN, clear), "{shape}");
    }
    for ground in ["background:#0a0", "background: url(x.png) no-repeat #0a0", "background-color: rgb(0 170 0)", "background: red; background-color: light-dark(#0a0, #121212)"] {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" style="{ground};"><rect width="9" height="9"/></svg>"#);
        assert_eq!(point(&svg, 50, 50), GREEN, "{ground}");
    }
    // A line that keeps its width: 4 wide, not 40.
    let line = r##"<g transform="scale(10)"><path d="M0 5H10" stroke="#0a0" stroke-width="4" vector-effect="non-scaling-stroke"/></g>"##;
    assert_eq!((point(&page(line), 50, 50), point(&page(line), 50, 60)), (GREEN, clear));
}

#[test]
fn letters_from_css() {
    let plain = |t: &str| euklid_preview::svg_style::settled(&page(t)).unwrap();
    assert!(plain(r#"<text style="text-transform:uppercase">tiếng <tspan>việt</tspan></text>"#).contains(">TIẾNG <tspan>VIỆT</tspan>"));
    assert!(plain(r#"<g style="white-space:pre"><text>a  b</text></g>"#).contains(r#"xml:space="preserve">a  b"#));
    let f = plain(r#"<text style="font: italic 600 12pt/1.5 'Courier New', monospace">a</text>"#);
    for part in ["font-style:italic", "font-weight:600", "font-size:12pt", "font-family:'Courier New', monospace"] {
        assert!(f.contains(part), "{f}");
    }
    // Entities, names before a colon, and what is not of SVG.
    let other = r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY c "&#35;0a0">]><s:svg xmlns:s="http://www.w3.org/2000/svg" xmlns:i="urn:x" width="9" height="9" i:k="1"><i:x/><s:rect width="9" height="9" fill="&c;"/>a &lt; b</s:svg>"#;
    let p = euklid_preview::svg_style::settled(other).unwrap();
    assert!(p.contains(r##"<rect width="9" height="9" fill="#00aa00"/>a &lt; b</svg>"##) && !p.contains("i:"), "{p}");
    assert_eq!(point(other, 4, 4), GREEN);
}

/// Labels in HTML, as Mermaid exports them, are not drawn, and that is said.
#[test]
fn text_in_html_is_told_of() {
    let html = r#"<foreignObject width="50" height="20"><div xmlns="http://www.w3.org/1999/xhtml">Kho hàng</div></foreignObject>"#;
    let lacks = |s: &str| Drawing::of_file(&page(s)).unwrap().lacks_text;
    assert!(lacks(html) && lacks(&format!("<g>{html}</g>")));
    assert!(!lacks(&format!("<switch>{html}<text>Kho</text></switch>")));
    assert!(!lacks("<foreignObject/>") && !lacks("<text>foreignObject</text>"));
}

/// Variables that name each other, or that grow and grow, end.
#[test]
fn endless_variables() {
    let mut css = String::from(":root{--a:var(--b);--b:var(--a);--x0:0123456789;");
    (1..60).for_each(|i| css += &format!("--x{i}:var(--x{0})var(--x{0})var(--x{0});", i - 1));
    let begin = std::time::Instant::now();
    let svg = page(&format!("<style>{css}}} rect{{fill:var(--a, #0a0);stroke:var(--x59)}}</style><rect width='100' height='100'/>"));
    assert_eq!(point(&svg, 50, 50), GREEN);
    assert!(begin.elapsed().as_secs() < 5);
}

/// Style of random pieces: it may mean nothing, but it ends, and soon.
#[test]
fn any_style_is_survived() {
    const PIECES: &[&str] = &[
        "{", "}", "(", ")", "[", "]", ";", ":", ",", " ", ">", "+", "~", "*", "&amp;", "|", "#", ".", "\\", "\"", "'", "/*", "*/", "@", "@media ", "@supports not ", "@layer a", "!important", "!", "%", "-", "--a", "--b:var(--a)", "var(", "var(--a",
        "var(--b, ", "light-dark(", "rgb(", "rgb(1 2 3 / 4)", "color(", "color(display-p3 1 none 0 / 2%)", "color-mix(in srgb, red", "hsl(", "url(", "path('M0", "calc(1px + 2px)", "fill:", "stroke:", "font:", "font: 1px/ a", "background:", "transform:",
        "translate(", "rotate(1turn)", "scale(0)", "matrix(1,2,3,4,5,6)", "transform-box:fill-box;", "transform-origin:", "d:", "x:", "r:1e39px;", "filter:drop-shadow(", "vector-effect:non-scaling-stroke;", "stroke-dasharray:", "1e-40", "1e999", "50%", "2em", "ề", "漢",
        "👩\u{200d}💻", "g", "rect", "svg", ":root", ":not(", ":is(", ":nth-child(", ":nth-child(-2n+1)", "2n", "n", "::before", ":hover", "[a^=", "[id]", ".a", "#i", "red", "none", "inherit", "center", "\n",
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut throw = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let long = std::env::var("EUKLID_LONG").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < long {
        let mut any = |n: usize| (0..throw(n)).map(|_| PIECES[throw(PIECES.len())]).collect::<String>().replace("\"", "&quot;");
        let (css, a, b, c) = (any(60), any(12), any(12), any(6));
        let svg = page(&format!(r#"<style>{css}</style><g class="a" style="{a}"><rect id="i" width="50" height="50" style="{b}" fill="{c}" transform="{c}" stroke-dasharray="{c}"/><path d="M0 0L9 9"/></g>"#));
        let one = std::time::Instant::now();
        if let Ok(d) = Drawing::of_file(&svg) {
            d.paint(0.3);
        }
        assert!(one.elapsed().as_millis() < 2000, "{} ms: {svg}", one.elapsed().as_millis());
    }
}
