//! HTML pages laid out with their styles: what stands where, what may be read, and what must never stop or end the app.
use euklid_paint::Color;
use euklid_preview::site::{whole, Paper, SiteView};
use euklid_preview::viewer::{Colors, Pointer, Viewer};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PAPER: Paper = Paper { ground: Color::rgb(255, 255, 255), text: Color::rgb(0, 0, 0) };

struct Seen {
    wide: usize,
    pixels: Arc<Vec<u8>>,
    text: String,
}
impl Seen {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.wide + x) * 4;
        self.pixels[i..i + 3].try_into().unwrap()
    }
    /// The box around everything of a colour.
    fn place(&self, c: [u8; 3]) -> Option<(usize, usize, usize, usize)> {
        let mut b: Option<(usize, usize, usize, usize)> = None;
        for (i, p) in self.pixels.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[..3].iter().zip(c).all(|(a, b)| a.abs_diff(b) < 3)) {
            let (x, y, _) = (i % self.wide, i / self.wide, p);
            b = Some(b.map_or((x, y, x, y), |b| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))));
        }
        b.map(|b| (b.0, b.1, b.2 + 1 - b.0, b.3 + 1 - b.1))
    }
}
fn seen_in(html: &str, folder: Option<PathBuf>) -> Seen {
    let (p, text) = whole(html, folder, PAPER, (600, 400), 4000);
    Seen { wide: p.width as usize, pixels: p.data, text }
}
fn seen(html: &str) -> Seen {
    seen_in(html, None)
}

#[test]
fn styles_of_the_page_are_followed() {
    let s = seen("<style>body{margin:0;background:#102030}p{color:#f00}.a{width:100px;height:50px;background:#0f0}</style><div class=a></div><p>x");
    assert_eq!(s.place([0, 255, 0]), Some((0, 0, 100, 50)));
    assert_eq!(s.at(500, 390), [0x10, 0x20, 0x30]);
    let s = seen("<style>body{margin:0}.f{display:flex;gap:20px}.f div{flex:1;height:40px}.x{background:#00f}</style><div class=f><div></div><div class=x></div></div>");
    assert_eq!(s.place([0, 0, 255]), Some((310, 0, 290, 40)));
    let s = seen("<style>body{margin:0}.g{display:grid;grid-template-columns:100px 1fr 100px}.g i{height:30px}.x{background:#00f}</style><div class=g><i></i><i class=x></i><i></i></div>");
    assert_eq!(s.place([0, 0, 255]), Some((100, 0, 400, 30)));
    let s = seen("<style>:root{--c:#00f}body{margin:0}@media(max-width:700px){.a{background:var(--c);width:calc(50% - 10px);height:9px}}</style><div class=a></div>");
    assert_eq!(s.place([0, 0, 255]), Some((0, 0, 290, 9)));
}

#[test]
fn lines_of_a_table_join() {
    // One line between two cells, half of it in each.
    let s = seen("<style>body{margin:0}table{border-collapse:collapse}td{border:4px solid #00f;padding:0;width:50px;height:20px}</style><table><tr><td><td><tr><td><td></table>");
    assert_eq!(s.place([0, 0, 255]), Some((0, 0, 4 + 50 + 4 + 50 + 4, 4 + 20 + 4 + 20 + 4)));
    // The wider line wins, and a row has lines of its own.
    let s = seen("<style>body{margin:0}table{border-collapse:collapse;width:200px}tr{border-bottom:3px solid #f00}td{border-bottom:1px solid #00f;height:20px;padding:0}</style><table><tr><td><td></table>");
    let (_, _, wide, tall) = s.place([255, 0, 0]).unwrap();
    assert_eq!((wide, tall), (200, 3));
    assert_eq!(s.place([0, 0, 255]), None);
    // `hidden` takes every other line away.
    let s = seen("<style>body{margin:0}table{border-collapse:collapse}td{border:4px solid #00f;width:20px;height:20px}.h{border-right:4px hidden}</style><table><tr><td class=h><td></table>");
    assert_eq!(s.at(27, 14), [255, 255, 255]);
}

#[test]
fn what_an_older_engine_left_out_is_there() {
    for (html, words) in [
        ("<table><caption>Bảng một</caption><tr><td>a</table>", &["Bảng một", "a"][..]),
        ("<ol style='counter-reset:n;list-style:none'><li class=x>a<li class=x>b</ol><style>.x::before{counter-increment:n;content:counter(n) ') '}</style>", &["1) a", "2) b"]),
        ("<q>lời</q>", &["\u{201c}lời\u{201d}"]),
        ("<select><option>một<option selected>hai</select>", &["hai"]),
        ("<input type=submit><input type=reset>", &["Submit", "Reset"]),
        ("<p>Trước <img src=none.png alt='Con mèo'> sau", &["Trước Con mèo sau"]),
        ("<p>Đơn <b style='display:inline-block'>mới</b>, <span style='display:inline-flex'><i>đã</i></span> gửi", &["Đơn mới, đã gửi"]),
        ("<pre>a\tb</pre>", &["a       b"]),
        ("<noscript>Không có script</noscript>", &["Không có script"]),
        ("<ol type=i start=3><li>x</ol><header>Đầu</header><footer>Cuối</footer>", &["x", "Đầu", "Cuối"]),
    ] {
        let t = seen(html).text;
        for w in words {
            assert!(t.contains(w), "{html}: {t:?}");
        }
    }
}

#[test]
fn padding_and_border_of_a_word_take_room() {
    let plain = seen("<style>body{margin:0;font:16px Arial}</style><span>a</span><b style='background:#0f0'>&nbsp;</b>").place([0, 255, 0]).unwrap();
    let wide = seen("<style>body{margin:0;font:16px Arial}span{padding:0 10px;border:2px solid;margin:0 5px}</style><span>a</span><b style='background:#0f0'>&nbsp;</b>").place([0, 255, 0]).unwrap();
    assert_eq!(wide.0 - plain.0, 2 * (10 + 2 + 5));
    // White space at the edges stays outside, and a line may break before the box, not in it.
    let s = seen("<div style='width:60px;font:16px Arial'>aaaaa <span style='padding:0 6px;background:#0f0'>bbbbb</span></div>");
    let (_, _, w, h) = s.place([0, 255, 0]).unwrap();
    assert!(w > 45 && h < 24, "{w} {h}");
}

#[test]
fn nothing_is_asked_from_elsewhere() {
    let d = tempfile::tempdir().unwrap();
    let site = d.path().join("site");
    std::fs::create_dir(&site).unwrap();
    let png = |r: u8| {
        let mut out = vec![];
        image::RgbImage::from_pixel(40, 40, image::Rgb([r, 0, 255])).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    };
    std::fs::write(site.join("ảnh 1.png"), png(10)).unwrap();
    std::fs::write(d.path().join("secret.png"), png(200)).unwrap();
    std::fs::write(site.join("a.css"), "body{background:#ff0000}").unwrap();
    std::fs::write(site.join("notes.txt"), "secret words").unwrap();
    let folder = Some(site.clone());
    for src in ["ảnh 1.png", "%E1%BA%A3nh%201.png", "./ảnh 1.png"] {
        let s = seen_in(&format!("<meta charset=utf-8><img src='{src}'>"), folder.clone());
        assert!(s.place([10, 0, 255]).is_some(), "{src}");
    }
    let up = d.path().join("secret.png").to_string_lossy().replace('\\', "/");
    for src in ["../secret.png".to_string(), "x/../../secret.png".into(), "%2e%2e/secret.png".into(), up.clone(), format!("file:///{up}"), "..\\secret.png".into()] {
        for html in [format!("<img src='{src}'>"), format!("<div style=\"width:50px;height:50px;background:url('{src}')\"></div>"), format!("<svg><image href='{src}' width=40 height=40 /></svg>")] {
            assert!(seen_in(&html, folder.clone()).place([200, 0, 255]).is_none(), "{html}");
        }
    }
    // Sheets, frames and scripts bring nothing, neither from the net nor from beside the file.
    let s = seen_in("<base href='https://example.com/'><link rel=stylesheet href=a.css><style>@import 'a.css'; @import url(a.css);</style><iframe src=notes.txt></iframe><object data=notes.txt></object><embed src=notes.txt><script>document.write('ran')</script><p>end", folder);
    assert_eq!(s.at(590, 390), [255, 255, 255]);
    assert_eq!(s.text.trim(), "end");
}

struct Room {
    v: SiteView,
    size: (u32, u32),
}
/// Around the page: the space and the edge of its sheet.
const OFF: f32 = 17.0;
impl Room {
    fn new(html: &str) -> Self {
        let mut v = SiteView::new(Colors::default(), Arc::new(|| {}));
        v.show(html.into(), None, PAPER);
        v.resize(634, 434, 1.0, 1.0);
        let mut r = Self { v, size: (634, 434) };
        r.wait();
        r
    }
    fn paint(&mut self) {
        let mut p = vec![0; (self.size.0 * self.size.1 * 4) as usize];
        self.v.paint(&mut euklid_paint::Canvas::new(&mut p, self.size.0, self.size.1));
    }
    /// Until nothing is under way.
    fn wait(&mut self) {
        let from = Instant::now();
        loop {
            self.paint();
            if self.v.again().is_none() && self.v.extent().height > 0.0 {
                std::thread::sleep(Duration::from_millis(30));
                self.paint();
                if self.v.again().is_none() {
                    return;
                }
            }
            assert!(from.elapsed() < Duration::from_secs(30), "no end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_page_is_read_like_the_others() {
    let mut html = String::from("<style>body{margin:0;font:16px/20px Arial}p{margin:0;height:100px}</style><a href='#down'>go</a><a href='https://example.com/x'>away</a>");
    for i in 0..60 {
        html.push_str(&format!("<p id=p{i}>đoạn {i} chữ"));
    }
    html.push_str("<p id=down>cuối cùng");
    let mut r = Room::new(&html);
    assert_eq!(r.v.extent().height, 6120.0 + 34.0);
    // Find.
    let f = euklid_core::find::Finder::new("đoạn 5", euklid_core::find::Options { whole_word: true, ..Default::default() }).unwrap();
    r.v.find(Some(&f));
    assert_eq!(r.v.found(), (0, 1));
    r.v.scroll_to(0.0, 0.0);
    // A link in the page goes there; one that leads out is none, as in 1.1.1.
    assert_eq!(r.v.pointer(OFF + 5.0, OFF + 8.0), Pointer::Hand);
    assert_ne!(r.v.pointer(OFF + 40.0, OFF + 8.0), Pointer::Hand);
    r.v.press(OFF + 5.0, OFF + 8.0, 1);
    assert!(r.v.release(OFF + 5.0, OFF + 8.0).is_none());
    assert_eq!(r.v.extent().y, 6120.0 - 400.0);
    r.wait();
    // Words are picked.
    r.v.scroll_to(0.0, 0.0);
    r.wait();
    r.v.press(OFF + 20.0, OFF + 30.0, 2);
    assert_eq!(r.v.selected_text().as_deref(), Some("đoạn"));
    r.v.select_all();
    let all = r.v.selected_text().unwrap();
    assert!(all.starts_with("goaway\nđoạn 0 chữ\nđoạn 1 chữ\n") && all.ends_with("cuối cùng"), "{}", &all[..60]);
    // A new text keeps the place.
    r.v.scroll_to(0.0, 2000.0);
    r.v.show(html.replace("chữ", "câu"), None, PAPER);
    r.wait();
    assert_eq!(r.v.extent().y, 2000.0);
    // Another size of letters keeps the part that is in view.
    r.v.resize(668, 468, 1.0, 2.0);
    r.wait();
    assert_eq!(r.v.extent().height, 12240.0 + 68.0);
    assert!((r.v.extent().y - 4000.0).abs() < 60.0, "{}", r.v.extent().y);
}

#[test]
fn what_is_not_shown_does_not_break_a_line() {
    let red = "<p style='margin:0;height:9px;background:#f00'></p>";
    let tall = |html: &str| seen(&format!("<style>body{{margin:0;font:16px/20px Arial}}</style>{html}{red}")).place([255, 0, 0]).unwrap().1;
    assert_eq!(tall("<div>x</div>một<script>x</script> hai<style>i{}</style> ba<template>q</template> bốn<noscript>năm</noscript><!-- c -->"), 40);
    // A picture without words has no room of its own, but it has a line.
    assert_eq!(tall("<div><img alt=''></div>"), 20);
    // Every item of a list has a line for its sign, whether there is something in it or not.
    let list = "<style>ul,ol{margin:0}</style>";
    assert_eq!(tall(&format!("{list}<ul><li></li><li><a><i></i></a></li><li>x</li><li><div>y</div></li></ul>")), 80);
    assert_eq!(tall(&format!("{list}<ul style='list-style:none'><li></li><li>x</li></ul>")), 20);
}

#[test]
fn signs_of_lists_and_edges_have_the_place_and_colour_of_a_browser() {
    // Measured in Chromium 158 with Arial; the height of its letters decides.
    let s = |kind: &str| seen(&format!("<style>body{{margin:0;font:20px/40px Arial}}ul{{margin:0;padding:0 0 0 60px}}li{{list-style:{kind};color:#f00}}</style><ul><li>&nbsp;"));
    let (x, _, w, h) = s("square").place([255, 0, 0]).unwrap();
    assert_eq!((x, w, h), (60 - 19, 6, 6));
    let (x, _, w, _) = s("disc").place([255, 0, 0]).unwrap();
    assert!(x.abs_diff(60 - 19) < 2 && w.abs_diff(6) < 3, "{x} {w}");
    let edges = |css: &str| {
        let s = seen(&format!("<style>body{{margin:0}}div{{border:10px inset;width:40px;height:40px;{css}}}</style><div></div>"));
        (s.at(30, 4), s.at(30, 56))
    };
    assert_eq!(edges(""), ([0x9a; 3], [0xee; 3]));
    assert_eq!(edges("border-color:gray"), ([0x2c; 3], [0xd4; 3]));
    assert_eq!(edges("border-color:#000"), ([0x54; 3], [0xa8; 3]));
    assert_eq!(edges("border-color:#06c"), ([0, 0x3c, 0x78], [0, 0x80, 0xff]));
    assert_eq!(edges("border-color:#fff;border-style:outset"), ([255; 3], [0xab; 3]));
}

#[test]
fn a_form_shows_what_its_fields_hold() {
    let base = "<style>*{box-sizing:border-box}body{margin:0;font:14px Arial}input,select,textarea{display:block;width:200px;padding:8px 12px;border:1px solid #f00}</style>";
    let s = seen(&format!(
        "{base}<form><input placeholder='Nhập họ tên'><input type=email value=a@example.com><input type=PASSWORD value=bíẩn><input type=date value=2026-12-30><input type=time value=15:05>\
        <select><option>BA<option selected>Trưởng nhóm<option>Khác</select><select multiple><option>một<option>hai</select><textarea rows=2>dòng một\ndòng hai</textarea>\
        <input type=file><input type=hidden value=giấu><input type={{{{lạ}}}} value=thường><input type=submit value='Gửi đi'><input type=reset></form>"
    ));
    let words: Vec<_> = s.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    assert_eq!(
        words,
        ["Nhập họ tên", "a@example.com", "••••", "12/30/2026", "03:05 PM", "Trưởng nhóm", "một", "hai", "dòng một", "dòng hai", "Choose File No file chosen", "thường", "Gửi đi", "Reset"],
        "{}",
        s.text
    );
    // The page's own edge around each one, as wide as told.
    let (x, y, w, _) = s.place([255, 0, 0]).unwrap();
    assert_eq!((x, y, w), (0, 0, 200));
    // Words stand in the middle of a field and of a button that is higher than they are.
    for field in ["<input value=■>", "<button>■</button>", "<input type=submit value=■>", "<select><option>■</select>"] {
        let s = seen(&format!("<style>body{{margin:0}}input,button,select{{height:80px;border:none;background:#fff;color:#00f;font:20px Arial}}</style>{field}"));
        let (_, y, _, h) = s.place([0, 0, 255]).unwrap();
        assert!((y as f32 + h as f32 / 2.0 - 41.0).abs() < 5.0, "{field} {y} {h}");
    }
    // A tick, a dot and a slider.
    let blue = |html: &str| seen(&format!("<style>body{{margin:0}}</style>{html}")).place([0, 117, 255]);
    assert_eq!(blue("<input type=checkbox checked>").map(|b| (b.2, b.3)), Some((13, 13)));
    assert_eq!(blue("<input type=checkbox>"), None);
    assert!(blue("<input type=radio checked>").is_some_and(|b| b.2.abs_diff(9) < 5));
    let slider = |v: u32| blue(&format!("<input type=range value={v}>")).unwrap();
    assert!(slider(90).2 > slider(10).2 + 80);
    // One that the page draws by itself has neither.
    assert_eq!(blue("<input type=checkbox checked style='appearance:none'>"), None);
}

#[test]
fn columns_of_a_table_go_by_what_they_hold() {
    let column = |html: &str| seen(&format!("<style>body{{margin:0}}table{{border-spacing:0}}td{{padding:0}}i{{display:inline-block;height:9px}}.x{{background:#00f}}</style>{html}")).place([0, 0, 255]).map(|b| (b.0, b.2));
    let cell = |w: u32, more: &str| format!("<td {more}><i style='width:{w}px'></i>");
    // What is left over goes to each column by its own width.
    assert_eq!(column(&format!("<table style='width:100%'><tr>{}{}", cell(50, ""), cell(100, "class=x"))), Some((200, 400)));
    // A width that is asked for stays, and a percentage is one of the table.
    assert_eq!(column(&format!("<table style='width:100%'><tr>{}{}{}", cell(50, "width=100"), cell(10, "width=50% class=x"), cell(9, ""))), Some((100, 300)));
    // Not wider than what it holds, and a cell across two makes room in both.
    assert_eq!(column(&format!("<table><tr>{}{}", cell(50, ""), cell(80, "class=x"))), Some((50, 80)));
    assert_eq!(column(&format!("<table><tr>{}<tr>{}{}", cell(120, "colspan=2"), cell(20, ""), cell(40, "class=x"))), Some((40, 80)));
    // Fixed ones share alike whatever they hold.
    assert_eq!(column(&format!("<table style='width:600px;table-layout:fixed'><tr>{}{}", cell(50, ""), cell(200, "class=x"))), Some((300, 300)));
}

#[test]
fn what_fades_in_is_there() {
    let html = |how: &str| format!("<style>body{{margin:0}}@keyframes in{{from{{opacity:0;transform:translateY(20px)}}to{{opacity:1;transform:none}}}}@keyframes beat{{50%{{opacity:.1}}}}div{{width:90px;height:30px;background:#00f;{how}}}</style><div></div>");
    for how in ["opacity:0;animation:in 1s ease 2s forwards", "animation:in .3s both", "animation:beat 2s infinite", "transition:all 3s"] {
        assert_eq!(seen(&html(how)).place([0, 0, 255]), Some((0, 0, 90, 30)), "{how}");
    }
}

#[test]
fn words_that_do_not_fit_end_in_three_dots() {
    let place = |css: &str| seen(&format!("<style>body{{margin:0}}p{{margin:0;width:100px;font:20px/20px Arial;color:#00f;overflow:hidden;{css}}}</style><p>■■■■■■■■■■ ■■■■■■■■■■ ■■■■")).place([0, 0, 255]).unwrap();
    let (cut, dots) = (place("white-space:nowrap"), place("white-space:nowrap;text-overflow:ellipsis"));
    assert!(cut.0 + cut.2 == 100 && dots.2 + 5 < cut.2, "{cut:?} {dots:?}");
    // The first lines only, with the box as high as they are.
    let green = |css: &str| seen(&format!("<style>body{{margin:0}}p{{margin:0;width:100px;font:20px/20px Arial;background:#0f0;{css}}}</style><p>một hai ba bốn năm sáu bảy tám chín mười")).place([0, 255, 0]).unwrap().3;
    assert!(green("") > 40);
    assert_eq!(green("display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2;overflow:hidden"), 40);
    assert_eq!(green("-webkit-line-clamp:40;overflow:hidden"), green(""));
}

#[test]
fn the_line_of_a_group_runs_through_its_title() {
    let s = seen("<style>body{margin:0}fieldset{margin:0;border:2px solid #00f;padding:10px}legend{height:20px;padding:0;width:50px;background:#f00}i{display:block;height:7px;background:#0f0}</style><fieldset><legend></legend><i></i></fieldset>");
    assert_eq!(s.place([255, 0, 0]), Some((12, 0, 50, 20)));
    assert_eq!(s.place([0, 0, 255]), Some((0, 9, 600, 20 + 10 + 7 + 10 + 2 - 9)));
    assert_eq!(s.place([0, 255, 0]), Some((12, 30, 576, 7)));
}

#[test]
fn colours_of_a_gradient_stand_where_they_are_told() {
    let s = |css: &str| seen(&format!("<style>body{{margin:0}}div{{width:100px;height:100px;background:{css}}}</style><div></div>"));
    let round = s("conic-gradient(#f00 0 25%, #0f0 0 50%, #00f 0)");
    assert_eq!([round.at(75, 25), round.at(75, 75), round.at(25, 50)], [[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
    let line = s("linear-gradient(90deg, #f00 40px, #00f 20px 60px, #0f0 0)");
    assert_eq!([line.at(20, 9), line.at(50, 9), line.at(80, 9)], [[255, 0, 0], [0, 0, 255], [0, 255, 0]]);
}

#[test]
fn it_says_what_is_not_drawn_as_in_a_browser() {
    let facts = |html: &str| Room::new(html).v.facts();
    assert_eq!(facts("<p>chữ</p><img src=none.png>"), "1 picture not shown: from the web, or not found");
    assert_eq!(facts("<p style='writing-mode:vertical-rl'>dọc</p><p>chữ <b style='filter:blur(2px)'>mờ</b></p>"), "Not drawn as in a browser: filters, vertical writing");
    assert_eq!(facts("<math><mi>x</mi></math><img src=a.png><img src=b.png>"), "Not drawn as in a browser: formulas in MathML; 2 pictures not shown: from the web, or not found");
    assert_eq!(facts("<style>p{border:1px solid;columns:auto;filter:none}</style><p>chữ"), "");
}

#[test]
fn a_part_opens_and_shuts() {
    let html = "<style>body{margin:0;font:16px/20px Arial}p{margin:0}</style><details><summary>một</summary>chữ trần <p>hai</p></details><p id=x>ba</p><p style='height:3000px'>bốn";
    let mut r = Room::new(html);
    let words = |r: &mut Room| {
        r.v.select_all();
        r.v.selected_text().unwrap()
    };
    assert!(!words(&mut r).contains("hai") && !words(&mut r).contains("trần"));
    let shut = r.v.extent().height;
    let click = |r: &mut Room| {
        r.v.press(OFF + 200.0, OFF + 10.0, 1);
        r.v.release(OFF + 200.0, OFF + 10.0);
        r.wait();
    };
    r.v.scroll_to(0.0, 5.0);
    r.wait();
    click(&mut r);
    assert!(words(&mut r).contains("chữ trần") && words(&mut r).contains("hai"), "{}", words(&mut r));
    assert_eq!((r.v.extent().height, r.v.extent().y), (shut + 40.0, 5.0));
    click(&mut r);
    assert_eq!(r.v.extent().height, shut);
    assert!(!words(&mut r).contains("hai"));
}

#[test]
fn hostile_pages_end() {
    let deep = |tag: &str, n: usize| format!("<{tag}>").repeat(n) + "x";
    let pages = [
        deep("div", 20_000),
        deep("b", 5_000),
        deep("table><tr><td", 300),
        deep("ul><li", 1_500),
        deep("div style='display:flex'", 200),
        format!("<style>{}</style>x", ".a .b > .c:nth-child(2n+1):not(.d) ~ p,".repeat(20_000)),
        format!("<style>:root{{--a0:x;{}}}p::before{{content:var(--a40)}}</style><p>x", (0..40).map(|i| format!("--a{}:var(--a{i}) var(--a{i});", i + 1)).collect::<String>()),
        "<div style='width:1e30px;height:1e30px;border:1e20px solid;padding:99999999px'>x</div>".into(),
        "<div style='width:NaNpx;margin:-1e30px;transform:scale(1e20) rotate(1e9deg)'>x</div>".into(),
        "<table><tr><td colspan=99999999 rowspan=99999999>x<td></table>".into(),
        "<ol start=999999999999><li>x</ol><ol start=-2147483648 reversed><li>x<li>y</ol>".into(),
        format!("<p style='font-size:1e9px'>x</p><p style='letter-spacing:1e9px'>{}</p>", "a".repeat(5000)),
        format!("<p>{}</p>", "chữ ".repeat(100_000)),
        format!("<p>{}</p>", "a".repeat(200_000)),
        "<svg width=1e9 height=1e9 viewBox='0 0 0 0'><use href='#a' id=a /></svg>".into(),
        "<svg><defs><g id=a><use href='#b'/></g><g id=b><use href='#a'/></g></defs><use href='#a'/></svg>x".into(),
        "<details><summary><details><summary>x".into(),
        "<style>@media{@media{@media{*{color:red</style><!--".into(),
        "<div style='display:grid;grid-template-columns:repeat(9999,1fr);grid-template-rows:repeat(9999,1px)'>x</div>".into(),
        "<style>table{border-collapse:collapse;width:100%}th,td{padding:8px 101e999px}</style><table><tr><th>x y<td>chữ và chữ</table>".into(),
        "<div style='padding:0 1e999%;margin:0 -1e999px'><p style='text-indent:1e999px'>x y <b style='padding:1e999px'>z</b></div>".into(),
        "\0\u{feff}<html\0><p\0>x</p\0></html>".into(),
    ];
    for (i, html) in pages.iter().enumerate() {
        let mut v = SiteView::new(Colors::default(), Arc::new(|| {}));
        let from = Instant::now();
        v.show(html.clone(), None, PAPER);
        v.resize(600, 400, 1.0, 1.0);
        let mut p = vec![0; 600 * 400 * 4];
        loop {
            v.paint(&mut euklid_paint::Canvas::new(&mut p, 600, 400));
            // Either it is there or it says why not; what waits for it never waits long.
            if v.failed().is_some() || (v.again().is_none() && v.extent().height > 0.0) {
                break;
            }
            assert!(from.elapsed() < Duration::from_secs(25), "page {i} has no end");
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("{i}: {} ms {:?}", from.elapsed().as_millis(), v.failed());
        // The next page is not held up by the last one.
        v.show("<p>next".into(), None, PAPER);
        let from = Instant::now();
        while v.selected_text().as_deref() != Some("next") {
            v.paint(&mut euklid_paint::Canvas::new(&mut p, 600, 400));
            v.select_all();
            assert!(from.elapsed() < Duration::from_secs(25), "after page {i}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_report_in_vietnamese() {
    let s = seen(include_str!("data/html/report.html"));
    for w in ["Báo cáo quý 3: Trạm Mây Hồng", "1. Số liệu chính", "2. Công việc", "3. Biểu đồ", "Các việc trong tháng 9", "Đổi mẫu hoá đơn", "Số liệu trong trang này là bịa ra để thử."] {
        assert!(s.text.contains(w), "{w}: {}", s.text);
    }
    assert!(!s.text.contains("scripts ran"));
    // The bars of the chart, in a colour from the page's own variable.
    assert!(s.place([0x0b, 0x6e, 0x4f]).is_some());
}

/// How far each channel may be off where colours run into each other.
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 9)
}

#[test]
fn the_ground_of_the_page_covers_all_of_it() {
    // The colours of `<body>` lie as in the root, and go on where it ends.
    let s = seen("<style>body{height:100px;margin:20px;background:linear-gradient(90deg,#f00,#00f)}</style>");
    assert!(near(s.at(2, 390), [254, 0, 1]) && near(s.at(300, 390), [128, 0, 128]) && near(s.at(598, 5), [1, 0, 254]), "{:?}", [s.at(2, 390), s.at(300, 390), s.at(598, 5)]);
    // A root with a ground of its own keeps `<body>` in its box.
    let s = seen("<style>html{background:#0f0}body{height:100px;margin:20px;background:linear-gradient(#f00,#f00)}</style>");
    assert_eq!(s.place([255, 0, 0]), Some((20, 20, 560, 100)));
    // What lies behind the text lies before the ground.
    let s = seen("<style>body{background:linear-gradient(#f00,#f00)}i{position:absolute;z-index:-1;left:40px;top:50px;width:30px;height:20px;background:#00f}</style><i></i>");
    assert_eq!(s.place([0, 0, 255]), Some((40, 50, 30, 20)));
}

#[test]
fn pictures_are_repeated_and_colours_run_as_told() {
    const DOT: &str = "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='40' height='20'%3E%3Cpath d='M0 0h10v10h-10z' fill='%23f00'/%3E%3C/svg%3E\")";
    let at = |css: &str, x, y| seen(&format!("<style>body{{margin:0}}div{{width:200px;height:100px;background:{css}}}</style><div></div>")).at(x, y);
    let (red, blue, white) = ([255, 0, 0], [0, 0, 255], [255, 255, 255]);
    assert_eq!([at(DOT, 85, 45), at(DOT, 95, 45), at(DOT, 195, 5)], [red, white, white]);
    let across = format!("{DOT} 5px 0 repeat-x");
    assert_eq!([at(&across, 90, 5), at(&across, 90, 25)], [red, white]);
    // A grid of thin lines, thousands of pieces.
    let grid = "linear-gradient(#00f 1px,transparent 1px) 0 0/5px 5px";
    assert_eq!([at(grid, 100, 50), at(grid, 100, 52)], [blue, white]);
    // One that has a size of its own turns around its own middle.
    let sized = "linear-gradient(90deg,#f00 50%,#00f 50%) 0 0/100px 100px no-repeat";
    assert_eq!([at(sized, 40, 50), at(sized, 60, 50), at(sized, 150, 50)], [red, blue, white]);
    // To a corner: the two others have the colour of the middle.
    let corner = "linear-gradient(to bottom right,#f00,#fff 50%,#00f)";
    assert!(near(at(corner, 197, 1), white) && near(at(corner, 2, 97), white), "{:?}", at(corner, 197, 1));
    // Colours that stand after the end.
    let far = "linear-gradient(90deg,#f00 0,#f00 100px,#00f 100px,#00f 900px)";
    assert_eq!([at(far, 90, 5), at(far, 110, 5)], [red, blue]);
    let ring = "repeating-radial-gradient(circle at 0 0,#f00 10px 20px,#00f 20px 30px)";
    assert_eq!([at(ring, 15, 0), at(ring, 25, 0), at(ring, 5, 0)], [red, blue, blue]);
}

#[test]
fn lengths_in_colours_grow_with_the_screen() {
    let html = "<style>body{margin:0}div{width:200px;height:100px;background:radial-gradient(circle at 100px 50px,#f00 20px,#00f 20px)}</style><div></div>";
    let (p, _) = euklid_preview::site::whole_at(html, None, PAPER, (600, 400), 4000, 1.5);
    let s = Seen { wide: p.width as usize, pixels: p.data, text: String::new() };
    let (x, y, wide, tall) = s.place([255, 0, 0]).unwrap();
    assert!(x.abs_diff(120) < 2 && y.abs_diff(45) < 2 && wide.abs_diff(60) < 3 && tall.abs_diff(60) < 3, "{:?}", (x, y, wide, tall));
}

#[test]
fn a_canvas_is_what_stands_in_it() {
    let s = seen("<style>body{margin:0}</style><canvas width=300 height=200></canvas><canvas width=300 height=200>no <b>picture</b></canvas><div style='width:9px;height:9px;background:#00f'></div>");
    assert_eq!(s.text.trim(), "no picture");
    assert!(s.place([0, 0, 255]).unwrap().1 < 40);
}

#[test]
fn a_missing_picture_leaves_its_sign() {
    let wide = |img: &str| seen(&format!("<style>body{{margin:0}}i{{display:inline-block;width:9px;height:9px;background:#00f}}</style>{img}<i></i>")).place([0, 0, 255]).unwrap().0;
    assert_eq!([wide("<img src=none.png>"), wide("<img src=none.png alt=''>"), wide("<img>")], [16, 0, 0]);
    assert!(wide("<img src=none.png alt=word>") > 30 && wide("<img src=none.png title=word>") > 30);
}

#[test]
fn lines_go_round_a_float_and_no_further() {
    // The float ends in the space between the paragraphs, so the second one has its whole width again.
    let words = "Words that go on for a while so that they need more than one line. ".repeat(3);
    let page = |tall: u32| {
        seen(&format!("<style>body{{margin:0;font:16px/20px sans-serif}}i{{float:right;width:300px;height:{tall}px}}p{{margin:16px 0}}b{{background:#00f;color:#00f}}</style><p><i></i>one</p><p><b>{words}</b></p>"))
    };
    let (_, _, beside, _) = page(60).place([0, 0, 255]).unwrap();
    let (_, _, free, _) = page(30).place([0, 0, 255]).unwrap();
    assert!(beside > 300 && free > 400, "{beside} {free}");
    let first_line = |s: Seen| (0..600).filter(|x| s.at(*x, 62) == [0, 0, 255]).max().unwrap();
    assert!(first_line(page(30)) > 400 && first_line(page(60)) < 300);
    // A float in the middle of a word that goes on to the next line is there once.
    let s = seen(&format!("<style>body{{margin:0;width:300px;font:16px/20px sans-serif}}i{{float:right;width:50px;height:20px;background:#00f}}</style>{}", "Wo<i></i>rds ".to_owned() + &words.replace("while", "wh<i></i>ile")));
    let (x, _, wide, _) = s.place([0, 0, 255]).unwrap();
    assert!(x >= 150 && x + wide == 300, "{x} {wide}");
    // One after words does not end their line, also where a paragraph follows.
    let s = seen("<style>body{margin:0;width:400px;font:16px/20px sans-serif}i{float:right;width:50px;height:20px;background:#00f}b{background:#f00;color:#f00}p{margin:20px 0}</style><div>Some words <i></i><b>and more</b><p>End</p></div>");
    let (float, more) = (s.place([0, 0, 255]).unwrap(), s.place([255, 0, 0]).unwrap());
    assert!(float.1 == 0 && float.0 == 350 && more.1 < 5 && more.0 > 60, "{float:?} {more:?}");
}

#[test]
fn signs_of_a_list_as_the_page_wants_them() {
    let s = seen("<style>body{margin:0}li::marker{color:#f00}ol li::marker{content:counter(list-item) ') '}</style><ul><li>a</ul><ol><li>b<li>c</ol>");
    let (x, y, _, tall) = s.place([255, 0, 0]).unwrap();
    assert!(x < 40 && y < 40 && tall > 40, "{x} {y} {tall}");
}

#[test]
fn what_is_moved_from_its_place_is_drawn_there() {
    let at = |css: &str| seen(&format!("<style>body{{margin:0}}b{{background:#00f;color:#00f;{css}}}</style><p>a <b>word</b> c</p>")).place([0, 0, 255]).unwrap();
    let (x, y, _, _) = at("");
    assert_eq!((at("position:relative;top:7px;left:30px").0, at("position:relative;top:7px;left:30px").1), (x + 30, y + 7));
    assert_eq!((at("position:relative;bottom:5px;right:3px").0, at("position:relative;bottom:5px;right:3px").1), (x - 3, y - 5));
}

#[test]
fn boxes_are_cut_to_a_shape() {
    let s = |shape: &str| seen(&format!("<style>body{{margin:0}}div{{width:200px;height:100px;background:#00f;clip-path:{shape}}}</style><div></div>"));
    // A share of the diagonal over the root of two: 158 pixels, not the 200 of the width.
    let (_, _, wide, _) = s("circle(25%)").place([0, 0, 255]).unwrap();
    assert!(wide.abs_diff(79) < 3, "{wide}");
    let round = s("inset(10px round 20px)");
    assert_eq!([round.at(12, 12), round.at(40, 12), round.at(100, 5)], [[255, 255, 255], [0, 0, 255], [255, 255, 255]]);
}

#[test]
fn a_caption_stands_right_at_its_table() {
    let top = |caption: &str| seen(&format!("<style>body{{margin:0}}table{{border-spacing:6px}}td{{background:#00f}}caption{{height:30px}}</style><table>{caption}<tr><td>a</table>")).place([0, 0, 255]).unwrap().1;
    assert_eq!((top(""), top("<caption>x</caption>")), (6, 36));
}
