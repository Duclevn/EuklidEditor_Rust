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

/// Labels in HTML, as Mermaid, draw.io and Figma export them, stand in the drawing with the style of its rules.
#[test]
fn html_inside() {
    let html = |own: &str, inside: &str| format!(r#"<foreignObject x="20" y="20" width="40" height="40" {own}><div xmlns="http://www.w3.org/1999/xhtml" {inside}</div></foreignObject>"#);
    let green = r#"style="height:100%;background:#0a0">"#;
    let none = [0, 0, 0, 0];
    for (what, svg, at, want) in [
        ("its place", html("", green), (30, 30), GREEN),
        ("outside of it", html("", green), (15, 30), none),
        ("cut at its edge", html("", r#"style="height:80px;width:80px;background:#0a0">"#), (65, 30), none),
        ("shown beyond its edge", html(r#"style="overflow:visible""#, r#"style="height:80px;width:80px;background:#0a0">"#), (65, 30), GREEN),
        ("in the first place of a switch", format!("<switch>{}<rect width='100' height='100' fill='red'/></switch>", html(r#"requiredFeatures="http://www.w3.org/TR/SVG11/feature#Extensibility""#, green)), (30, 30), GREEN),
        ("moved with its group", format!(r#"<g transform="translate(30 0)">{}</g>"#, html("", green)), (80, 30), GREEN),
        ("by a rule on what is around it", format!(r#"<style>#a .n > g div{{background:#0a0;height:40px}}</style><g id="a"><g class="n"><g>{}</g></g></g>"#, html("", ">")), (30, 30), GREEN),
        ("hidden with its group", format!(r#"<g display="none">{}</g>"#, html("", green)), (30, 30), none),
        ("no lines from outside", format!(r#"<g stroke="red" stroke-width="30">{}</g>"#, html("", r#"style="height:20px;margin-top:20px;background:#0a0">"#)), (30, 30), none),
        ("a colour that turns", html("", r#"style="height:100%;background:conic-gradient(#0a0,#0a0)">"#), (30, 30), GREEN),
        ("without the name of HTML", r##"<foreignObject width="100" height="100"><div style="height:100px;background:red"/></foreignObject>"##.into(), (30, 30), none),
        ("no size", r##"<foreignObject><div xmlns="http://www.w3.org/1999/xhtml" style="height:100px;background:red"/></foreignObject>"##.into(), (30, 30), none),
    ] {
        assert_eq!(point(&page(&svg), at.0, at.1), want, "{what}");
        assert!(!Drawing::of_file(&page(&svg)).unwrap().lacks_text, "{what}");
    }
    // Letters: with a cell of a table, and with none, which stands for one.
    for (what, inside) in [
        ("plain", ">Kho hàng".to_string()),
        ("a cell", r#"style="display:table-cell">Kho hàng"#.into()),
        ("a table without cells", r#"style="display:table"><span>Kho hàng</span>"#.into()),
        ("a row without cells", r#"style="display:table"><i style="display:table-row">Kho hàng</i>"#.into()),
        ("as draw.io centres it", r#"style="display:flex;align-items:unsafe center;justify-content:unsafe center;width:38px;height:1px;padding-top:20px"><span style="display:inline-block;font-size:12px">Kho hàng</span>"#.into()),
    ] {
        let ink = Drawing::of_file(&page(&html("", &inside))).unwrap().paint(2.0).unwrap().data.as_chunks::<4>().0.iter().filter(|p| p[3] > 100).count();
        assert!(ink > 100, "{what}: {ink}");
    }
}

/// HTML in a drawing that nobody can lay out is left out, that is said, and it takes no time.
#[test]
fn html_inside_without_end() {
    let holds = |s: &str| page(&format!(r#"<foreignObject width="90" height="90"><div xmlns="http://www.w3.org/1999/xhtml">{s}</div></foreignObject>"#));
    let begin = std::time::Instant::now();
    let deep = holds(&format!("{}x{}", "<b>".repeat(900), "</b>".repeat(900)));
    assert!(Drawing::of_file(&deep).is_ok_and(|d| d.lacks_text));
    // Only the first is drawn; what is in HTML in a drawing in HTML is not.
    let mut within = "<b>x</b>".to_string();
    for _ in 0..40 {
        within = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><foreignObject width="90" height="90"><div xmlns="http://www.w3.org/1999/xhtml">{within}</div></foreignObject></svg>"#);
    }
    let _ = Drawing::of_file(&holds(&within)).unwrap().paint(1.0);
    let many: String = (0..2000).map(|i| format!(r#"<g transform="translate({} {})"><foreignObject width="90" height="20"><p xmlns="http://www.w3.org/1999/xhtml">Kho {i}</p></foreignObject></g>"#, i % 40 * 90, i / 40 * 20)).collect();
    assert!(!Drawing::of_file(&page(&many)).unwrap().lacks_text);
    for s in ["<script>x</script>", r#"<img src="http://127.0.0.1:1/a.png"/>"#, r#"<img src="file:///etc/passwd"/>"#, r#"<iframe src="data:text/html,x"/>"#, r#"<p style="width:1e39px;height:1e39px;font-size:1e30px">x</p>"#] {
        let _ = Drawing::of_file(&holds(s)).unwrap().paint(1.0);
    }
    assert!(begin.elapsed().as_secs() < 20, "{:?}", begin.elapsed());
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

/// A font of one letter: `A` is a black box, twice as wide as it is tall.
const WIDE: &str = "d09GMgABAAAAAAEUAAoAAAAAAlwAAADNAAEAAAAAAAAAAAAAAAAAAAAAAAAAAAAABmAANAoYOAE2AiQDCAsGAAQgBVcHIBvEAQCeBXaLc4p9NtPTiizGbs9jPJ8N2/s7c5VS488oVDcaJQlGgRVIhO4bD/q+MSV7GNcxJSRlKY0DaUytgP8/uBYpyngRJUqKU6vPvDix4tRwG1OPniCIxo02qv6ISAsFcDcGD7gm1PQGANiBgcKlElxqO7QWPOzXawmAARpBYwVoQDqrp6X5DCYQhJeztpPr/3XVhN/H17Ct3ndVGSDU3ANDMoCP/BEJDy2J1tWuBEQjYFhpJb0RawdzDMcujtD0Z9T91EhFlPaWO4gA";

#[test]
fn a_drawing_may_bring_its_own_font() {
    let wide = |css: &str, family: &str| {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='200' height='40'><style>{css}</style><text x='0' y='30' font-size='20' font-family='{family}'>A</text></svg>");
        let p = Drawing::of_file(&svg).unwrap().paint(1.0).unwrap();
        let row = &p.data[20 * 200 * 4..21 * 200 * 4];
        row.as_chunks::<4>().0.iter().filter(|p| p[3] > 200).count()
    };
    let face = format!("@font-face {{ font-family: \"Hand\"; src: url(data:font/woff2;base64,{WIDE}) format('woff2'); }}");
    assert_eq!(wide(&face, "Hand, monospace"), 40, "twice as wide as its size, under the name that the file gives it");
    assert!(wide(&face, "monospace") < 20);
    assert!(wide("", "Hand, monospace") < 20);
    // One that is broken, or that stands somewhere else, is a font that is not there.
    assert!(wide("@font-face { font-family: Hand; src: url(data:font/woff2;base64,d09GMgABAAAA) }", "Hand, monospace") < 20);
    assert!(wide("@font-face { font-family: Hand; src: url(https://example.com/a.woff2) }", "Hand, monospace") < 20);
    assert!(wide("@font-face { font-family: Hand; src: url(", "Hand, monospace") < 20);
}
