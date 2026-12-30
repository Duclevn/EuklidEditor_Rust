//! An HTML page as its own CSS sets it: read, laid out and painted by Blitz, a layout engine in Rust, on a thread of its own.
//! It runs no script and asks for nothing but pictures beside the file, as 1.1.1 did with its frame.
use crate::draw::Picture;
use crate::pdf::view::strips;
use crate::pdf::{Letter, Words};
use crate::viewer::{Origin, line_around, word_around, Colors, Extent, Pointer, Viewer, Wake};
use crate::Action;
use anyrender::PaintScene;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{BaseDocument, DocumentConfig, FontContext, Node, NodeId, UserAgentStylesheet};
use blitz_html::HtmlDocument;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use euklid_core::find::Finder;
use euklid_paint::{Canvas, Color, Rect};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// A page that takes longer than this is given up, and its text is shown.
const PATIENCE: Duration = Duration::from_secs(20);
/// Style sheets and layout go down into elements in elements.
const STACK: usize = 64 << 20;
/// The painter counts pixels in 16 bits.
const TALLEST: u32 = 16_000;

/// Colours a page has where it says nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Paper {
    pub ground: Color,
    pub text: Color,
}

struct Page {
    html: String,
    folder: Option<PathBuf>,
    paper: Paper,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Want {
    page: u64,
    size: (u32, u32),
    /// Pixels per CSS pixel.
    scale: f32,
    /// The part to paint: from here, and how much of it.
    top: u32,
    tall: u32,
}
/// A page in its boxes, in CSS pixels.
#[derive(Default)]
struct Laid {
    want: Want,
    size: (f32, f32),
    words: Words,
    /// Where a link goes, by its number in `words`.
    links: Vec<([f32; 4], String)>,
    anchors: HashMap<String, f32>,
    /// Something stays in place while the rest scrolls.
    fixed: bool,
    /// What the page has that is not drawn as a browser does.
    note: &'static str,
}
#[derive(Default)]
struct Board {
    page: Option<Arc<Page>>,
    want: Want,
    /// Since when the thread has been at the same thing.
    busy: Option<Instant>,
    laid: Option<Arc<Laid>>,
    picture: Option<(Want, Picture)>,
    failed: Option<String>,
    closed: bool,
}
type Shared = Arc<(Mutex<Board>, Condvar)>;

// ---- The thread ----

/// Pictures beside the file, and those in the page itself. Whatever else is asked for is refused.
struct Files(Option<PathBuf>);
impl Files {
    /// The picture's file, or nothing where it may not be read.
    fn place(&self, url: &blitz_traits::net::Url) -> Option<String> {
        let path = crate::page::percent(url.path().trim_start_matches('/'));
        let kind = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "avif"].contains(&kind.as_str()).then_some(path)
    }
    fn has(&self, url: &blitz_traits::net::Url) -> bool {
        match url.scheme() {
            "data" => true,
            "page" => self.0.as_ref().zip(self.place(url)).is_some_and(|(f, p)| euklid_core::preview_links::local_image(f, &p).is_some()),
            _ => false,
        }
    }
}
impl NetProvider for Files {
    fn fetch(&self, _: usize, request: Request, handler: Box<dyn NetHandler>) {
        let url = request.url.as_str().to_string();
        let found = match request.url.scheme() {
            "data" => crate::page::embedded(&url).filter(|b| b.len() < 32 << 20),
            "page" => self.0.as_ref().zip(self.place(&request.url)).and_then(|(f, p)| euklid_core::preview_links::local_image(f, &p)),
            _ => None,
        };
        match found {
            Some(b) => handler.bytes(url, Bytes::from(b)),
            None => handler.error(url, "refused".into()),
        }
    }
}

fn fonts() -> FontContext {
    static ALL: std::sync::LazyLock<Mutex<FontContext>> = std::sync::LazyLock::new(|| Mutex::new(all_fonts()));
    ALL.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn all_fonts() -> FontContext {
    use parley::fontique::FontInfoOverride;
    let mut c = FontContext::default();
    // A name that is not installed stands for one that is, as Windows and a browser there have it.
    for (names, stand) in [
        (&["Helvetica", "Arial"][..], &["Arial", "Liberation Sans", "Nimbus Sans"][..]),
        (&["Times", "Times New Roman"], &["Times New Roman", "Liberation Serif", "Nimbus Roman"]),
        (&["Courier", "Courier New"], &["Courier New", "Liberation Mono", "Nimbus Mono PS"]),
        (&["Consolas"], &["Consolas", "Liberation Mono", "Nimbus Mono PS"]),
        (&["Segoe UI", "BlinkMacSystemFont", "-apple-system"], &["Segoe UI", "Noto Sans", "DejaVu Sans"]),
    ] {
        let Some(family) = stand.iter().find_map(|n| c.collection.family_by_name(n)) else { continue };
        for name in names {
            if c.collection.family_id(name).is_some() {
                continue;
            }
            for f in family.fonts() {
                let Some(data) = f.load(Some(&mut c.source_cache)) else { continue };
                // A file of several fonts comes whole each time.
                if f.index() == 0 {
                    c.collection.register_fonts(data, Some(FontInfoOverride { family_name: Some(name), ..Default::default() }));
                }
            }
        }
    }
    c
}

/// The sign for a picture that is not there.
const LOST: &str = "\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Cpath d='M2.5 1.5h7l4 4v9h-11z' fill='white' stroke='%23999'/%3E%3Cpath d='M9.5 1.5v4h4' fill='%23ddd' stroke='%23999'/%3E%3Cpath d='M4 13l3-4 2 2 1-1 2 3z' fill='%2362a55c'/%3E%3C/svg%3E\"";

/// What a browser shows by itself and the engine does not.
fn own_sheet(paper: Paper) -> String {
    let mut s = format!("body {{ background-color: {}; color: {}; }}", paper.ground.to_hex(), paper.text.to_hex());
    s.push_str(
        "iframe, frame, frameset, object, embed, template, audio:not([controls]), dialog:not([open]) { display: none !important; }
        canvas { display: inline-block; } video { display: inline-block; width: 300px; height: 150px; background: black; } audio { display: inline-block; width: 300px; height: 54px; border-radius: 27px; background: #f1f3f4; } video > *, audio > *, canvas > * { display: none !important; }
        q::before { content: '\\201C'; } q::after { content: '\\201D'; }
        abbr[title], acronym[title] { text-decoration: underline dotted; }
        ol[type=a s], li[type=a s] { list-style-type: lower-alpha; } ol[type=A s], li[type=A s] { list-style-type: upper-alpha; }
        ol[type=i s], li[type=i s] { list-style-type: lower-roman; } ol[type=I s], li[type=I s] { list-style-type: upper-roman; }
        ul[type=square i], li[type=square i] { list-style-type: square; } ul[type=circle i], li[type=circle i] { list-style-type: circle; }
        ul[type=disc i], li[type=disc i] { list-style-type: disc; }
        img[align=right i], object[align=right i], table[align=right i] { float: right; } img[align=left i], table[align=left i] { float: left; }
        img[align=middle i] { vertical-align: middle; } img[align=top i] { vertical-align: top; }
        table[align=center i] { margin-left: auto; margin-right: auto; }
        table[border]:not([border='0']) > :is(thead, tbody, tfoot) > tr > :is(td, th) { border: 1px inset gray; }
        table[rules=all i], table[rules=rows i], table[rules=cols i] { border-collapse: collapse; }
        table[rules=all i] > :is(thead, tbody, tfoot) > tr > :is(td, th) { border: 1px solid gray; }
        table[rules=rows i] > :is(thead, tbody, tfoot) > tr { border-top: 1px solid gray; border-bottom: 1px solid gray; }
        table[rules=cols i] > :is(thead, tbody, tfoot) > tr > :is(td, th) { border: 0 solid gray; border-left-width: 1px; border-right-width: 1px; }
        table[border]:not([border='0']) { border: 1px outset gray; }
        input, button, .euklid-select { font: 13.333px Arial, sans-serif; border: 1px solid #767676; border-radius: 2px; }
        input { width: 153px; padding: 1px 2px; } textarea { font-size: 13.333px; border: 1px solid #767676; }
        input:is([type=submit i], [type=reset i], [type=button i], [type=image i], [type=file i]) { width: auto; }
        input:is([type=submit i], [type=reset i], [type=button i]), button { padding: 1px 6px; border-radius: 3px; }
        input:is([type=checkbox i], [type=radio i]) { width: 13px; height: 13px; border: none; padding: 0; } input[type=radio i] { border-radius: 13px; }
        input[type=checkbox i] { border-radius: 2px; } input[type=color i] { width: 44px; } input[type=range i] { width: 129px; height: 16px; }
        .euklid-select { display: inline-block; white-space: pre; padding: 1px 4px; background: white; color: black; }
        .euklid-lost::before { content: ''; display: inline-block; width: 16px; height: 16px; vertical-align: text-bottom; background: url(LOST) center/contain no-repeat; }
        .euklid-bar { display: inline-block; width: 160px; height: 16px; } .euklid-meter { width: 80px; }
        .euklid-bar > span { display: block; height: 8px; margin: 4px 0; border: 1px solid #b2b2b2; border-radius: 5px; background: #efefef; overflow: hidden; }
        .euklid-bar > span > span { display: block; height: 100%; background: #0075ff; } .euklid-meter > span > span { background: #107c10; }",
    );
    s = s.replace("LOST", LOST);
    for n in 2..=20 {
        s.push_str(&format!("table[border='{n}'] {{ border-width: {n}px; }}"));
    }
    s
}

/// The HTML of an SVG (`foreign.rs`), laid out; `more` are rules that come first. `None` when it is nested without end.
pub(crate) fn inside_a_drawing(page: &str, size: (u32, u32), paper: Paper, more: &str) -> Option<HtmlDocument> {
    let config = config(size, 1.0, &format!("{}{more}", own_sheet(paper)), None);
    let mut d = HtmlDocument::from_xml(page, config);
    if depth(&d) > 400 {
        return None;
    }
    complete(&mut d, &Files(None));
    settle(&mut d);
    Some(d)
}

fn config(size: (u32, u32), scale: f32, sheet: &str, folder: Option<PathBuf>) -> DocumentConfig {
    let _ = blitz_dom::util::SVG_STYLES.set(crate::svg_style::settled);
    DocumentConfig {
        viewport: Some(Viewport::new(size.0, size.1, scale, ColorScheme::Light)),
        base_url: Some("page:///".into()),
        ua_stylesheets: vec![UserAgentStylesheet::default_sheet(), UserAgentStylesheet::parse(sheet)],
        net_provider: Some(Arc::new(Files(folder))),
        font_ctx: Some(fonts()),
        ..Default::default()
    }
}

fn read(p: &Page, size: (u32, u32), scale: f32) -> HtmlDocument {
    let config = config(size, scale, &own_sheet(p.paper), p.folder.clone());
    let mut d = HtmlDocument::from_html(&p.html, config);
    complete(&mut d, &Files(p.folder.clone()));
    d
}

fn depth(d: &BaseDocument) -> usize {
    let mut open = vec![(d.root_element().id, 0)];
    let mut most = 0;
    while let Some((id, deep)) = open.pop() {
        most = most.max(deep);
        if let Some(n) = d.get_node(id) {
            open.extend(n.children.iter().map(|c| (*c, deep + 1)));
        }
    }
    most
}

/// Words where a picture or a button has none of its own.
fn complete(d: &mut BaseDocument, files: &Files) {
    use blitz_dom::{local_name, ns, Attribute, QualName};
    let name = |local| QualName::new(None, ns!(html), local);
    let plain = |local, value: String| Attribute { name: QualName::new(None, ns!(), local), value };
    let mut open = vec![d.root_element().id];
    assert!(depth(d) < 1500, "elements in elements without an end");
    let (mut found, mut bars, mut sources, mut dead) = (vec![], vec![], vec![], vec![]);
    while let Some(id) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        open.extend(n.children.iter().rev());
        let Some(e) = n.element_data() else { continue };
        let of = |k: &str| e.attrs().iter().find(|a| &*a.name.local == k).map(|a| a.value.to_string());
        match &*e.name.local {
            "input" if of("value").is_none() => {
                let word = match of("type").unwrap_or_default().to_ascii_lowercase().as_str() {
                    "submit" => "Submit",
                    "reset" => "Reset",
                    _ => continue,
                };
                found.push((id, None, word.to_string()));
            }
            // As in 1.1.1, only links to places in the page itself are links.
            "a" if of("href").is_some_and(|h| !h.trim().starts_with('#')) => dead.push(id),
            "img" => {
                let there = |s: &str| d.resolve_url(s.trim()).is_some_and(|u| files.has(&u));
                let src = of("src").filter(|s| !s.trim().is_empty());
                if src.as_ref().is_some_and(|s| there(s)) {
                    continue;
                }
                // The engine reads no list of pictures for several sizes.
                let list = of("srcset").unwrap_or_default();
                let others = list.split(',').filter_map(|c| c.split_whitespace().next());
                if let Some(one) = others.into_iter().find(|c| there(c)) {
                    sources.push((id, one.to_string()));
                    continue;
                }
                // A size of its own holds only where no words stand in for the picture, as in a browser.
                let words = of("alt");
                let mut style = String::new();
                let mut sized = 0;
                for side in ["width", "height"] {
                    let v = of(side).unwrap_or_default();
                    let v = v.trim().trim_end_matches("px");
                    if v.trim_end_matches('%').parse::<f32>().is_ok() {
                        style.push_str(&format!("{side}: {v}{};", if v.ends_with('%') { "" } else { "px" }));
                        sized += 1;
                    }
                }
                let words = match words {
                    Some(w) if !w.trim().is_empty() => {
                        style.clear();
                        w
                    }
                    _ if sized == 2 => {
                        style.push_str("display: inline-block; box-sizing: border-box; border: 1px solid #c0c0c0;");
                        String::new()
                    }
                    Some(_) => {
                        style = "display: none;".into();
                        String::new()
                    }
                    None => {
                        if src.is_none() {
                            style = "display: none;".into();
                        }
                        String::new()
                    }
                };
                if let Some(own) = of("style") {
                    style.push_str(&own);
                }
                let mut attrs = vec![plain(local_name!("style"), style)];
                attrs.push(plain(local_name!("class"), format!("euklid-lost {}", of("class").unwrap_or_default())));
                attrs.extend(of("id").map(|c| plain(local_name!("id"), c)));
                found.push((id, Some(attrs), words));
            }
            "select" => {
                let shown = options(d, id, of("multiple").is_some(), of("size").and_then(|s| s.trim().parse().ok()).unwrap_or(0));
                let mut attrs = vec![plain(local_name!("class"), format!("euklid-select {}", of("class").unwrap_or_default()))];
                attrs.extend(of("id").map(|c| plain(local_name!("id"), c)));
                attrs.extend(of("style").map(|c| plain(local_name!("style"), c)));
                found.push((id, Some(attrs), shown));
            }
            kind @ ("progress" | "meter") => {
                let number = |k: &str, or: f32| of(k).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(or);
                let (least, most) = (number("min", 0.0), number("max", 1.0));
                let part = ((number("value", least) - least) / (most - least)).clamp(0.0, 1.0);
                let class = format!("euklid-bar euklid-{kind} {}", of("class").unwrap_or_default());
                let mut attrs = vec![plain(local_name!("class"), class)];
                attrs.extend(of("style").map(|c| plain(local_name!("style"), c)));
                bars.push((id, attrs, if part.is_nan() { 0.0 } else { part * 100.0 }));
            }
            _ => {}
        }
    }
    if found.is_empty() && bars.is_empty() && sources.is_empty() && dead.is_empty() {
        return;
    }
    let mut m = d.mutate();
    for id in dead {
        m.clear_attribute(id, QualName::new(None, ns!(), local_name!("href")));
    }
    for (id, src) in sources {
        m.set_attribute(id, QualName::new(None, ns!(), local_name!("src")), &src);
    }
    for (id, attrs, part) in bars {
        let outer = m.create_element(name(local_name!("span")), attrs);
        let frame = m.create_element(name(local_name!("span")), vec![]);
        let bar = m.create_element(name(local_name!("span")), vec![plain(local_name!("style"), format!("width: {part}%"))]);
        m.append_children(frame, &[bar]);
        m.append_children(outer, &[frame]);
        m.replace_node_with(id, &[outer]);
    }
    for (id, attrs, words) in found {
        match attrs {
            None => {
                m.set_attribute(id, QualName::new(None, ns!(), local_name!("value")), &words);
                let text = m.create_text_node(&words);
                m.append_children(id, &[text]);
            }
            Some(attrs) => {
                let span = m.create_element(name(local_name!("span")), attrs);
                let text = m.create_text_node(&words);
                m.append_children(span, &[text]);
                m.replace_node_with(id, &[span]);
            }
        }
    }
}

/// What a list to choose from shows: the choice, or its first lines.
fn options(d: &BaseDocument, list: NodeId, several: bool, lines: usize) -> String {
    let mut open = vec![list];
    let mut all: Vec<(String, bool)> = vec![];
    while let Some(id) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        if let Some(e) = n.element_data().filter(|e| &*e.name.local == "option") {
            let text = n.text_content().split_whitespace().collect::<Vec<_>>().join(" ");
            all.push((text, e.attrs().iter().any(|a| &*a.name.local == "selected")));
            continue;
        }
        open.extend(n.children.iter().rev());
    }
    if several || lines > 1 {
        let shown: Vec<_> = all.into_iter().take(if lines > 0 { lines.min(100) } else { 4 }).map(|o| o.0).collect();
        return shown.join("\n");
    }
    let chosen = all.iter().rfind(|o| o.1).or(all.first()).map_or("", |o| &o.0);
    format!("{chosen} \u{25be}")
}

fn settle(d: &mut BaseDocument) {
    // Each round may ask for more pictures.
    for n in 0..8 {
        d.handle_messages();
        d.resolve_frame(Default::default());
        if n > 1 && !d.has_pending_critical_resources() {
            break;
        }
    }
    if d.count() {
        d.resolve_frame(Default::default());
    }
}

/// The text of the page with the box of each letter, its links and its named places.
fn look(d: &BaseDocument, want: Want) -> Laid {
    let root = d.root_element();
    let mut l = Laid { want, ..Default::default() };
    let wide = root.final_layout();
    let mut most = (wide.size.width.max(wide.scroll_width() + wide.size.width), wide.size.height.max(wide.scroll_height() + wide.size.height));
    let mut links: HashMap<NodeId, Option<String>> = HashMap::new();
    let mut open: Vec<NodeId> = vec![root.id];
    while let Some(id) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        let at = n.absolute_position(0.0, 0.0);
        if let Some(e) = n.element_data() {
            if let Some(name) = e.id.as_ref() {
                l.anchors.entry(name.to_string()).or_insert(at.y);
            }
            if let Some(name) = e.attrs().iter().find(|a| &*a.name.local == "name").filter(|_| &*e.name.local == "a") {
                l.anchors.entry(name.value.to_string()).or_insert(at.y);
            }
            let position = n.primary_styles().map(|s| format!("{:?}", s.get_box().position));
            l.fixed |= position.is_some_and(|p| p == "Fixed" || p == "Sticky");
            if &*e.name.local == "math" {
                l.note = "Formulas in MathML are shown as plain text";
            }
            letters(d, n, (at.x, at.y), &mut l, &mut links);
        }
        let first = open.len();
        match n.layout_children.borrow().as_ref() {
            Some(c) => open.extend(c.iter().copied()),
            None => open.extend(n.children.iter().copied()),
        }
        open[first..].reverse();
    }
    if let Some(right) = l.words.letters.iter().map(|l| l.place[2]).max_by(f32::total_cmp) {
        // A word that reaches out of its box to the right can be scrolled to, as in a browser.
        most.0 = most.0.max(right.min(most.0 + 4000.0));
    }
    l.size = most;
    l
}

fn letters(d: &BaseDocument, n: &Node, (x, y): (f32, f32), l: &mut Laid, links: &mut HashMap<NodeId, Option<String>>) {
    let Some(t) = n.element_data().and_then(|e| e.inline_layout_data.as_deref()) else { return };
    if t.text.trim_matches(['\u{fffc}', ' ', '\n']).is_empty() {
        return;
    }
    let b = n.final_layout();
    let (x, y) = (x + b.border.left + b.padding.left + t.content_box_subpixel_offset.x, y + b.border.top + b.padding.top + t.content_box_subpixel_offset.y + t.block_offset);
    let k = 1.0 / t.layout.scale();
    // The text in the order of its bytes, without the signs that stand for boxes in it.
    let mut found: Vec<(Range<usize>, [f32; 4], NodeId)> = vec![];
    for line in t.layout.lines() {
        let m = line.metrics();
        for run in line.runs() {
            // Asked for each letter, this would go through the whole line each time.
            let mut at = None;
            for c in run.visual_clusters() {
                let Some(left) = at.or_else(|| c.visual_offset()) else { continue };
                let wide = c.advance();
                at = Some(left + wide);
                // The edge of a box in the line.
                if c.style().brush.edge != 0 {
                    continue;
                }
                let place = [x + left * k, y + m.block_min_coord * k, x + (left + wide) * k, y + m.block_max_coord * k];
                found.push((c.text_range(), place, c.style().brush.id));
            }
        }
    }
    found.sort_by_key(|f| f.0.start);
    let words = &mut l.words;
    let mut last = None;
    for (g, place, node) in found {
        let Some(s) = t.text.get(g).filter(|s| *s != "\u{fffc}") else { continue };
        // A line that broke by itself is one line of text.
        let start = words.text.len() as u32;
        words.text.push_str(s);
        words.letters.push(Letter { place, start, end: words.text.len() as u32 });
        let to = links.entry(node).or_insert_with(|| target(d, node));
        if let Some(to) = to {
            match l.links.last_mut() {
                Some((r, old)) if last == Some(node) && old == to && (r[1] - place[1]).abs() < 1.0 => *r = [r[0].min(place[0]), r[1], r[2].max(place[2]), r[3].max(place[3])],
                _ => l.links.push((place, to.clone())),
            }
        }
        last = Some(node);
    }
    if !words.text.ends_with('\n') {
        words.text.push('\n');
    }
}

fn target(d: &BaseDocument, node: NodeId) -> Option<String> {
    let mut at = Some(node);
    while let Some(n) = at.and_then(|n| d.get_node(n)) {
        if let Some(e) = n.element_data().filter(|e| &*e.name.local == "a") {
            return e.attrs().iter().find(|a| &*a.name.local == "href").map(|a| a.value.trim().to_string()).filter(|h| !h.is_empty());
        }
        at = n.parent;
    }
    None
}

fn painted(d: &mut BaseDocument, want: &mut Want, l: &Laid, paper: Paper) -> Picture {
    let whole = ((l.size.1 * want.scale).ceil().max(want.size.1 as f32)) as u32;
    want.top = want.top.min(whole.saturating_sub(want.size.1));
    want.tall = want.tall.min(whole - want.top).clamp(1, TALLEST);
    let (w, h) = (want.size.0.min(TALLEST), want.tall);
    d.set_viewport_scroll(blitz_dom::Point { x: 0.0, y: (want.top as f32 / want.scale) as f64 });
    let g = paper.ground;
    let data = anyrender::render_to_buffer::<VelloCpuImageRenderer, _>(
        |s| {
            let all = kurbo::Rect::new(0.0, 0.0, w as f64, h as f64);
            s.fill(peniko::Fill::NonZero, Default::default(), peniko::Color::from_rgb8(g.r, g.g, g.b), None, &all, Default::default());
            blitz_paint::paint_scene(s, d, 1.0, w, h, 0, 0);
        },
        w,
        h,
    );
    d.set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
    Picture { width: w, height: h, data: Arc::new(data) }
}

fn work(shared: &Shared, wake: &Wake) {
    let (board, bell) = &**shared;
    let mut now: Option<(u64, HtmlDocument, Arc<Page>)> = None;
    let mut laid: Option<Arc<Laid>> = None;
    let mut done = Want::default();
    loop {
        let (page, mut want) = {
            let mut b = board.lock().unwrap();
            b.busy = None;
            loop {
                if b.closed {
                    return;
                }
                if b.want != done && b.page.is_some() && b.want.size.0 > 0 {
                    break;
                }
                b = bell.wait(b).unwrap();
            }
            b.busy = Some(Instant::now());
            (b.page.clone().unwrap(), b.want)
        };
        done = want;
        let new = now.as_ref().is_none_or(|n| n.0 != want.page);
        if new {
            now = Some((want.page, read(&page, want.size, want.scale), page.clone()));
        }
        let Some((_, d, _)) = &mut now else { continue };
        if new || laid.as_ref().is_none_or(|l| (l.want.size, l.want.scale) != (want.size, want.scale)) {
            d.set_viewport(Viewport::new(want.size.0, want.size.1, want.scale, ColorScheme::Light));
            settle(d);
            let l = Arc::new(look(d, want));
            laid = Some(l.clone());
            board.lock().unwrap().laid = Some(l);
        }
        let p = painted(d, &mut want, laid.as_ref().unwrap(), page.paper);
        board.lock().unwrap().picture = Some((want, p));
        wake();
    }
}

fn start(shared: &Shared, wake: &Wake) {
    let (shared, wake) = (shared.clone(), wake.clone());
    let run = move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&shared, &wake)));
        if r.is_err() {
            let mut b = shared.0.lock().unwrap_or_else(|e| e.into_inner());
            b.failed = Some("This page could not be laid out with its styles, so it is shown without them.".into());
            drop(b);
            wake();
        }
    };
    let _ = std::thread::Builder::new().name("html".into()).stack_size(STACK).spawn(run);
}

// ---- The view ----

pub struct SiteView {
    shared: Shared,
    wake: Wake,
    page: Option<Arc<Page>>,
    number: u64,
    laid: Option<Arc<Laid>>,
    picture: Option<(Want, Picture)>,
    size: (u32, u32),
    scale: f32,
    at: (f64, f64),
    colors: Colors,
    selection: Option<(usize, usize)>,
    /// Where the button went down, the letter there, and whether it moved.
    pressed: Option<(f32, f32, Option<usize>, bool)>,
    finder: Option<Finder>,
    origin: Origin,
    found: Vec<Range<usize>>,
    current: usize,
    /// Where to go once the page is laid out.
    sought: Option<String>,
}

impl Drop for SiteView {
    fn drop(&mut self) {
        self.close();
    }
}

impl SiteView {
    pub fn new(colors: Colors, wake: Wake) -> Self {
        let shared = Shared::default();
        start(&shared, &wake);
        Self {
            shared,
            wake,
            page: None,
            number: 0,
            laid: None,
            picture: None,
            size: (0, 0),
            scale: 1.0,
            at: (0.0, 0.0),
            colors,
            selection: None,
            pressed: None,
            finder: None,
            origin: Origin::default(),
            found: vec![],
            current: 0,
            sought: None,
        }
    }
    fn close(&self) {
        if let Ok(mut b) = self.shared.0.lock() {
            b.closed = true;
        }
        self.shared.1.notify_all();
    }
    /// Shows another text. What is on the screen stays until the new one is laid out.
    pub fn show(&mut self, html: String, folder: Option<PathBuf>, paper: Paper) {
        self.number += 1;
        self.page = Some(Arc::new(Page { html, folder, paper }));
        let stuck = self.shared.0.lock().map_or(true, |b| b.failed.is_some() || b.busy.is_some_and(|t| t.elapsed() > PATIENCE));
        if stuck {
            self.close();
            self.shared = Shared::default();
            start(&self.shared, &self.wake);
        }
        self.ask();
    }
    /// Why it cannot be shown this way.
    /// The second says that it took too long, as it would again.
    pub fn failed(&self) -> Option<(String, bool)> {
        let b = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(why) = &b.failed {
            return Some((why.clone(), false));
        }
        let slow = b.busy.is_some_and(|t| t.elapsed() > PATIENCE);
        slow.then(|| (format!("This page takes more than {} seconds to lay out, so it is shown without its styles.", PATIENCE.as_secs()), true))
    }
    fn total(&self) -> (f64, f64) {
        self.laid.as_ref().map_or((0.0, 0.0), |l| ((l.size.0 * self.scale) as f64, (l.size.1 * self.scale) as f64))
    }
    fn clamp(&mut self) {
        let t = self.total();
        self.at.0 = self.at.0.clamp(0.0, (t.0.round() - self.size.0 as f64).max(0.0));
        self.at.1 = self.at.1.clamp(0.0, (t.1.ceil() - self.size.1 as f64).max(0.0)).round();
    }
    /// Says what is to be painted, when that is something else than what is there.
    fn ask(&mut self) {
        if self.size.0 == 0 || self.page.is_none() {
            return;
        }
        let h = self.size.1;
        // More than is seen, so that scrolling finds it there. A part that stays in place is painted where it is now.
        let room = if self.laid.as_ref().is_some_and(|l| l.fixed) { 0 } else { h };
        let top = self.at.1 as u32;
        let now = Want { page: self.number, size: self.size, scale: self.scale, top: 0, tall: 0 };
        let covers = |w: &Want, room: u32| {
            let whole = self.total().1.ceil() as u32;
            (Want { top: 0, tall: 0, ..*w }) == now && w.top <= top.saturating_sub(room) && w.top + w.tall >= (top + h + room).min(whole.max(h))
        };
        if self.picture.as_ref().is_some_and(|p| covers(&p.0, room / 2)) {
            return;
        }
        let mut b = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        if covers(&b.want, 0) && b.busy.is_some() {
            return;
        }
        b.page = self.page.clone();
        b.want = Want { top: top.saturating_sub(room), tall: h + room + room.min(top), ..now };
        drop(b);
        self.shared.1.notify_all();
    }
    fn take(&mut self) {
        let (laid, picture) = {
            let Ok(b) = self.shared.0.lock() else { return };
            (b.laid.clone(), b.picture.clone())
        };
        if let Some(l) = laid.filter(|l| self.laid.as_ref().is_none_or(|o| !Arc::ptr_eq(o, l))) {
            let again = self.laid.as_ref().is_none_or(|o| o.want.page != l.want.page);
            // The same part of the page stays in view when its width changes.
            let share = self.laid.as_ref().filter(|o| o.want.page == l.want.page).map(|o| self.at.1 / (o.size.1 as f64).max(1.0));
            self.laid = Some(l.clone());
            if let Some(s) = share.filter(|_| self.at.1 > 0.0) {
                self.at.1 = s * l.size.1 as f64;
            }
            self.clamp();
            if again {
                self.selection = None;
                self.search(self.at.1);
            }
            if let Some(name) = self.sought.take() {
                self.go_to_anchor(&name);
            }
        }
        if let Some(p) = picture {
            self.picture = Some(p);
        }
    }
    /// Marks what is found; the first one below `from` is the current one.
    fn search(&mut self, from: f64) {
        self.found.clear();
        self.current = 0;
        let (Some(f), Some(l)) = (&self.finder, &self.laid) else { return };
        let mut at = 0;
        for line in l.words.text.split_inclusive('\n') {
            self.found.extend(f.ranges(line.trim_end_matches('\n')).into_iter().map(|r| at + r.start..at + r.end));
            at += line.len();
        }
        let top = (from / self.scale as f64) as f32;
        let below = |g: &Range<usize>| strips(&l.words, g).first().is_some_and(|b| b[3] > top);
        self.current = self.found.iter().position(below).unwrap_or(0);
    }
    fn show_found(&mut self) {
        let (Some(g), Some(l)) = (self.found.get(self.current), &self.laid) else { return };
        let Some(b) = strips(&l.words, g).first().copied() else { return };
        let r = self.on_screen(&b);
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        if r.y < h / 8.0 || r.y > h * 7.0 / 8.0 {
            self.at.1 += (r.y - h / 3.0) as f64;
        }
        if r.x < 0.0 || r.right() > w {
            self.at.0 += (r.x - w / 3.0) as f64;
        }
        self.clamp();
        self.ask();
    }
    fn on_screen(&self, b: &[f32; 4]) -> Rect {
        let s = self.scale;
        Rect::new(b[0] * s - self.at.0 as f32, b[1] * s - self.at.1 as f32, (b[2] - b[0]) * s, (b[3] - b[1]) * s)
    }
    fn on_page(&self, x: f32, y: f32) -> (f32, f32) {
        ((x + self.at.0 as f32) / self.scale, (y + self.at.1 as f32) / self.scale)
    }
    fn letter(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = self.on_page(x, y);
        let away = |r: &[f32; 4]| {
            let (dx, dy) = ((r[0] - x).max(x - r[2]).max(0.0), (r[1] - y).max(y - r[3]).max(0.0));
            dx * dx + 9.0 * dy * dy
        };
        let l = self.laid.as_ref()?.words.letters.iter().min_by(|a, b| away(&a.place).total_cmp(&away(&b.place)))?;
        let after = x > (l.place[0] + l.place[2]) / 2.0 || y > l.place[3] + 4.0;
        Some(if after { l.end } else { l.start } as usize)
    }
    fn link(&self, x: f32, y: f32) -> Option<&String> {
        let (x, y) = self.on_page(x, y);
        self.laid.as_ref()?.links.iter().find(|(r, _)| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]).map(|l| &l.1)
    }
    pub fn go_to_anchor(&mut self, name: &str) -> bool {
        self.take();
        let name = crate::page::percent(name);
        let Some(l) = &self.laid else {
            self.sought = Some(name);
            return true;
        };
        let y = l.anchors.get(&name).copied();
        let y = y.or_else(|| (name.is_empty() || name == "top").then_some(0.0));
        if let Some(y) = y {
            self.scroll_to(self.at.0, (y * self.scale) as f64);
        }
        y.is_some()
    }
}

impl Viewer for SiteView {
    fn resize(&mut self, width: u32, height: u32, k: f32, zoom: f32) {
        if ((width, height), k * zoom) != (self.size, self.scale) {
            let old = self.scale;
            (self.size, self.scale) = ((width, height), k * zoom);
            self.at.1 *= (self.scale / old) as f64;
            self.clamp();
            self.ask();
        }
    }
    fn set_colors(&mut self, c: Colors) {
        self.colors = c;
    }
    fn paint(&mut self, c: &mut Canvas) {
        self.take();
        let ground = self.page.as_ref().map_or(self.colors.surface, |p| p.paper.ground);
        c.clear(ground);
        if let Some((w, p)) = &self.picture {
            // One of another size does until the new one is there.
            let s = self.scale / w.scale;
            let r = Rect::new(-self.at.0 as f32, w.top as f32 * s - self.at.1 as f32, p.width as f32 * s, p.height as f32 * s);
            if s == 1.0 {
                c.draw_image(&p.data, p.width, p.height, r.x as i32, r.y as i32);
            } else {
                c.draw_image_scaled(&p.data, p.width, p.height, r, true);
            }
        }
        if let Some(l) = &self.laid {
            for (n, g) in self.found.iter().enumerate() {
                for b in strips(&l.words, g) {
                    let r = self.on_screen(&b);
                    if r.bottom() >= 0.0 && r.y <= self.size.1 as f32 {
                        c.fill_rect(r, Color { a: if n == self.current { 150 } else { 70 }, ..self.colors.accent });
                    }
                }
            }
            if let Some((a, b)) = self.selection {
                for b in strips(&l.words, &(a..b)) {
                    c.fill_rect(self.on_screen(&b), Color { a: 80, ..Color::rgb(40, 110, 220) });
                }
            }
        }
        self.ask();
    }
    fn again(&self) -> Option<Duration> {
        // To notice that a page takes too long.
        let busy = self.shared.0.lock().ok()?.busy?;
        Some((PATIENCE + Duration::from_millis(100)).saturating_sub(busy.elapsed()).max(Duration::from_millis(50)))
    }
    fn extent(&self) -> Extent {
        let t = self.total();
        Extent { width: t.0.max(self.size.0 as f64), height: t.1.max(self.size.1 as f64), x: self.at.0, y: self.at.1 }
    }
    fn scroll_to(&mut self, x: f64, y: f64) {
        self.at = (x, y);
        self.clamp();
        self.ask();
    }
    fn zoom(&mut self, _: f32, _: f32, _: f32) {}
    fn zoom_step(&mut self, _: bool) {}
    fn zoom_reset(&mut self) {}
    fn zooms_with_pages(&self) -> bool {
        true
    }
    fn press(&mut self, x: f32, y: f32, clicks: u32) {
        let from = self.letter(x, y);
        self.selection = None;
        self.pressed = Some((x, y, from, false));
        if let (Some(at), Some(l), 2..) = (from, &self.laid, clicks) {
            let t = &l.words.text;
            let g = if clicks == 2 { word_around(t, at) } else { line_around(t, at) };
            self.selection = (!g.is_empty()).then_some((g.start, g.end));
            self.pressed = None;
        }
    }
    fn drag(&mut self, x: f32, y: f32) {
        let far = 4.0 * self.scale;
        let Some(p) = &mut self.pressed else { return };
        if !p.3 && (x - p.0).abs() + (y - p.1).abs() < far {
            return;
        }
        p.3 = true;
        let from = p.2;
        let over = if y < 0.0 { y } else { (y - self.size.1 as f32).max(0.0) };
        if over != 0.0 {
            self.scroll_to(self.at.0, self.at.1 + over as f64 / 2.0);
        }
        if let (Some(a), Some(b)) = (from, self.letter(x, y)) {
            self.selection = (a != b).then_some((a.min(b), a.max(b)));
        }
    }
    fn release(&mut self, x: f32, y: f32) -> Option<Action> {
        if self.pressed.take()?.3 {
            return None;
        }
        let to = self.link(x, y)?.clone();
        if let Some(name) = to.strip_prefix('#') {
            self.go_to_anchor(name);
        }
        None
    }
    fn pointer(&mut self, x: f32, y: f32) -> Pointer {
        if self.link(x, y).is_some() {
            return Pointer::Hand;
        }
        let (px, py) = self.on_page(x, y);
        let on = |l: &Letter| px >= l.place[0] - 2.0 && px < l.place[2] + 2.0 && py >= l.place[1] && py < l.place[3];
        if self.laid.as_ref().is_some_and(|l| l.words.letters.iter().any(on)) { Pointer::Text } else { Pointer::Arrow }
    }
    fn selected_text(&self) -> Option<String> {
        let ((a, b), l) = (self.selection?, self.laid.as_ref()?);
        Some(l.words.text[a..b.min(l.words.text.len())].trim_end_matches('\n').to_string()).filter(|t| !t.is_empty())
    }
    fn select_all(&mut self) {
        self.selection = self.laid.as_ref().map(|l| (0, l.words.text.len()));
    }
    fn clear_selection(&mut self) -> bool {
        self.selection.take().is_some()
    }
    fn has_text(&self) -> bool {
        true
    }
    fn find(&mut self, f: Option<&Finder>) {
        self.finder = f.cloned();
        let from = self.origin.of(self.at.1);
        self.search(from);
        self.show_found();
        self.origin.went(self.at.1);
        if f.is_none() {
            self.origin.forget();
        }
    }
    fn find_step(&mut self, forward: bool) {
        let n = self.found.len();
        if n > 0 {
            self.current = if forward { (self.current + 1) % n } else { (self.current + n - 1) % n };
            self.show_found();
            self.origin.forget();
        }
    }
    fn found(&self) -> (usize, usize) {
        (self.current, self.found.len())
    }
    fn facts(&self) -> String {
        self.laid.as_ref().map(|l| l.note.to_string()).unwrap_or_default()
    }
}

/// A page painted whole, as wide as told and no taller than `tallest`, and its text: for tests and comparisons.
pub fn whole(html: &str, folder: Option<PathBuf>, paper: Paper, size: (u32, u32), tallest: u32) -> (Picture, String) {
    let page = Page { html: html.into(), folder, paper };
    let mut d = read(&page, size, 1.0);
    settle(&mut d);
    let mut want = Want { page: 1, size, scale: 1.0, top: 0, tall: tallest };
    let l = look(&d, want);
    let p = painted(&mut d, &mut want, &l, paper);
    (p, l.words.text)
}
