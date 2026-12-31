//! HTML into a [`flow`](crate::flow). Scripts, forms, frames and style sheets are left out: a page is read, not run.
use crate::flow::*;
use euklid_paint::Color;
use scraper::node::Element;
use scraper::{ElementRef, Html, Node};

pub fn parse(html: &str) -> Vec<Block> {
    let doc = Html::parse_document(html);
    let mut b = Builder::default();
    let root = doc.root_element();
    let body = root.children().filter_map(ElementRef::wrap).find(|e| e.value().name() == "body").unwrap_or(root);
    b.children(body, &Marks::default());
    b.flush();
    b.out
}

/// What applies to the text at a place in the tree.
#[derive(Clone, Default)]
struct Marks {
    list: Vec<Mark>,
    link: Option<String>,
    align: Align,
    pre: bool,
    line: Option<usize>,
    depth: u32,
}

/// Elements in elements in elements: what lies deeper is only words. Reading and drawing go down into them, and a stack
/// has an end.
const DEEP: u32 = 60;

/// Elements that [`Builder::element`] does something with.
const KNOWN: [&str; 76] = [
    "script", "style", "head", "template", "noscript", "iframe", "object", "embed", "canvas", "video", "audio", "svg", "select", "textarea", "br",
    "strong", "b", "th", "em", "i", "cite", "dfn", "var", "u", "ins", "s", "del", "strike", "mark", "small", "sup", "sub", "kbd", "code", "samp",
    "tt", "span", "a", "img", "input", "h1", "h2", "h3", "h4", "h5", "h6", "p", "hr", "pre", "blockquote", "div", "section", "article", "main",
    "header", "footer", "nav", "aside", "center", "figure", "figcaption", "address", "fieldset", "hgroup", "form", "dt", "dd", "legend", "caption",
    "ul", "ol", "menu", "li", "dl", "table", "details",
];

#[derive(Default)]
struct Builder {
    out: Vec<Block>,
    rich: Rich,
    align: Align,
    line: Option<usize>,
    /// An `<a id>` or `<div id>` whose content comes next.
    id: String,
}

fn line_of(e: &Element) -> Option<usize> {
    e.attr("data-sourcepos")?.split(':').next()?.parse::<usize>().ok()?.checked_sub(1)
}

fn length(s: Option<&str>) -> Option<f32> {
    let s = s?.trim();
    s.strip_suffix("px").unwrap_or(s).parse().ok().filter(|v| *v > 0.0)
}

fn css_color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(v) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")) {
        let n: Vec<f32> = v.trim_end_matches(')').split([',', ' ', '/']).filter_map(|p| p.trim().parse().ok()).collect();
        return (n.len() >= 3).then(|| Color::rgb(n[0] as u8, n[1] as u8, n[2] as u8));
    }
    if let Some(digits) = s.strip_prefix('#') {
        return match s.len() {
            4 => Color::hex(&digits.chars().flat_map(|c| [c, c]).fold(String::from("#"), |a, c| a + &c.to_string())),
            _ => Color::hex(s),
        };
    }
    Some(match s.to_ascii_lowercase().as_str() {
        "black" => Color::rgb(0, 0, 0),
        "white" => Color::rgb(255, 255, 255),
        "red" => Color::rgb(255, 0, 0),
        "green" => Color::rgb(0, 128, 0),
        "blue" => Color::rgb(0, 0, 255),
        "yellow" => Color::rgb(255, 255, 0),
        "orange" => Color::rgb(255, 165, 0),
        "purple" => Color::rgb(128, 0, 128),
        "gray" | "grey" => Color::rgb(128, 128, 128),
        "brown" => Color::rgb(165, 42, 42),
        "pink" => Color::rgb(255, 192, 203),
        "teal" => Color::rgb(0, 128, 128),
        "navy" => Color::rgb(0, 0, 128),
        "crimson" => Color::rgb(220, 20, 60),
        "tomato" => Color::rgb(255, 99, 71),
        _ => return None,
    })
}

/// The declarations of a `style` attribute that a reader understands.
fn style(e: &Element, m: &mut Marks) -> bool {
    let mut shown = e.attr("hidden").is_none();
    for d in e.attr("style").unwrap_or("").split(';') {
        let Some((k, v)) = d.split_once(':') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "color" => m.list.extend(css_color(v).map(Mark::Color)),
            "background" | "background-color" => m.list.extend(css_color(v).map(Mark::Background)),
            "font-weight" if v == "bold" || v.parse::<u32>().is_ok_and(|w| w >= 600) => m.list.push(Mark::Bold),
            "font-style" if v == "italic" => m.list.push(Mark::Italic),
            "text-decoration" if v.contains("underline") => m.list.push(Mark::Underline),
            "text-decoration" if v.contains("line-through") => m.list.push(Mark::Strike),
            "text-align" => m.align = align(v),
            "display" if v == "none" => shown = false,
            _ => {}
        }
    }
    if let Some(a) = e.attr("align") {
        m.align = align(a);
    }
    shown
}
fn align(v: &str) -> Align {
    match v.trim() {
        "center" | "middle" => Align::Center,
        "right" | "end" => Align::End,
        _ => Align::Start,
    }
}

fn text_of(e: ElementRef) -> String {
    e.text().collect()
}

impl Builder {
    fn sub(&self, e: ElementRef, m: &Marks) -> Vec<Block> {
        let mut b = Builder { line: m.line, ..Default::default() };
        b.children(e, m);
        b.flush();
        b.out
    }
    /// The words of an element, and its blocks when they are more than lines of text.
    fn rich(e: ElementRef, m: &Marks) -> (Rich, Vec<Block>) {
        let mut b = Builder { line: m.line, ..Default::default() };
        b.children(e, m);
        if b.out.is_empty() {
            trim(&mut b.rich);
            return (b.rich, vec![]);
        }
        b.flush();
        let mut r = Rich::default();
        for block in &b.out {
            flatten(block.clone(), &mut r);
        }
        let lines = b.out.iter().all(|b| matches!(b.kind, Kind::Paragraph(..)) && b.id.is_empty());
        (r, if lines { vec![] } else { b.out })
    }

    fn put(&mut self, kind: Kind, line: Option<usize>, id: &str) {
        self.flush();
        let id = if id.is_empty() { std::mem::take(&mut self.id) } else { id.to_owned() };
        self.out.push(Block { kind, line: line.or(self.line), id });
    }
    /// Ends the paragraph being collected.
    fn flush(&mut self) {
        let mut r = std::mem::take(&mut self.rich);
        trim(&mut r);
        if !r.is_blank() {
            let id = std::mem::take(&mut self.id);
            self.out.push(Block { kind: Kind::Paragraph(r, self.align), line: self.line, id });
        }
    }

    fn children(&mut self, e: ElementRef, m: &Marks) {
        // Elements that mean nothing here are gone through without going down: `<name/>` opens one that nothing closes, and
        // a document can hold hundreds.
        let mut open = vec![(e.children(), m.clone())];
        while let Some((nodes, m)) = open.last_mut() {
            let Some(n) = nodes.next() else {
                open.pop();
                continue;
            };
            let Some(c) = ElementRef::wrap(n) else {
                if let Node::Text(t) = n.value() {
                    self.text(t, m);
                }
                continue;
            };
            if KNOWN.contains(&c.value().name()) {
                self.element(c, m);
                continue;
            }
            let mut inner = m.clone();
            inner.line = line_of(c.value()).or(inner.line);
            if style(c.value(), &mut inner) {
                if let Some(id) = c.value().attr("id").filter(|i| !i.is_empty() && self.rich.is_blank()) {
                    self.id = id.into();
                }
                open.push((c.children(), inner));
            }
        }
    }

    fn text(&mut self, t: &str, m: &Marks) {
        if m.pre {
            let from = self.rich.text.len();
            self.rich.text.push_str(t);
            return self.apply(from, m);
        }
        // White space runs together; none at the start of a line.
        let mut s = String::with_capacity(t.len());
        let after_inset = self.rich.insets.last().is_some_and(|i| i.0 == self.rich.text.len());
        let mut space = !after_inset && (self.rich.text.is_empty() || self.rich.text.ends_with([' ', '\n']));
        for c in t.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                if !space {
                    s.push(' ');
                }
                space = true;
            } else {
                s.push(c);
                space = false;
            }
        }
        if !s.is_empty() {
            if self.rich.text.is_empty() && self.rich.insets.is_empty() {
                self.align = m.align;
                self.line = m.line.or(self.line);
            }
            let from = self.rich.text.len();
            self.rich.text.push_str(&s);
            self.apply(from, m);
        }
    }
    fn apply(&mut self, from: usize, m: &Marks) {
        for k in &m.list {
            self.rich.mark(from, k.clone());
        }
        if let Some(url) = &m.link {
            let i = match self.rich.links.iter().position(|l| l == url) {
                Some(i) => i,
                None => {
                    self.rich.links.push(url.clone());
                    self.rich.links.len() - 1
                }
            };
            self.rich.mark(from, Mark::Link(i));
        }
    }
    fn inset(&mut self, i: Inset, m: &Marks) {
        if self.rich.text.is_empty() && self.rich.insets.is_empty() {
            self.align = m.align;
            self.line = m.line.or(self.line);
        }
        let at = self.rich.text.len();
        self.rich.insets.push((at, i));
    }

    fn element(&mut self, e: ElementRef, outer: &Marks) {
        let v = e.value();
        let name = v.name();
        let mut m = outer.clone();
        m.line = line_of(v).or(outer.line);
        m.depth += 1;
        if m.depth > DEEP {
            return self.text(&text_of(e), outer);
        }
        if !style(v, &mut m) {
            return;
        }
        let id = v.attr("id").or(v.attr("name").filter(|_| name == "a")).unwrap_or("");
        match name {
            "script" | "style" | "head" | "template" | "noscript" | "iframe" | "object" | "embed" | "canvas" | "video" | "audio" | "svg" | "select" | "textarea" => {}
            "br" => {
                // Not the room between two pictures.
                let least = self.rich.insets.last().map_or(0, |i| i.0);
                while self.rich.text.len() > least && self.rich.text.ends_with(' ') {
                    self.rich.text.pop();
                }
                self.rich.text.push('\n');
            }
            "strong" | "b" => self.with(e, m, Mark::Bold),
            "th" => self.with(e, m, Mark::Semibold),
            "em" | "i" | "cite" | "dfn" | "var" => self.with(e, m, Mark::Italic),
            "u" | "ins" => self.with(e, m, Mark::Underline),
            "s" | "del" | "strike" => self.with(e, m, Mark::Strike),
            "mark" => self.with(e, m, Mark::Highlight),
            "small" => self.with(e, m, Mark::Small),
            "sup" => self.with(e, m, Mark::Super),
            "sub" => self.with(e, m, Mark::Sub),
            "kbd" => self.with(e, m, Mark::Keyboard),
            "code" | "samp" | "tt" if v.attr("data-math-style").is_some() => self.math(e, &m),
            "code" | "samp" | "tt" => self.with(e, m, Mark::Code),
            "span" if v.attr("data-math-style").is_some() => self.math(e, &m),
            "a" => {
                if let Some(h) = v.attr("href") {
                    m.link = Some(h.to_owned());
                }
                if !id.is_empty() && self.rich.is_blank() {
                    self.id = id.into();
                }
                self.children(e, &m);
            }
            "img" => {
                let i = Inset::Image {
                    source: v.attr("src").unwrap_or("").to_owned(),
                    alt: v.attr("alt").unwrap_or("").to_owned(),
                    width: length(v.attr("width")),
                    height: length(v.attr("height")),
                    link: m.link.clone(),
                };
                self.inset(i, &m);
            }
            "input" if v.attr("type") == Some("checkbox") => self.inset(Inset::Check(v.attr("checked").is_some()), &m),
            "input" => {}
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let (rich, _) = Self::rich(e, &m);
                // Markdown puts the id on an empty link inside.
                let anchor = e.descendants().filter_map(ElementRef::wrap).find_map(|a| a.value().attr("id").map(str::to_owned));
                let id = if id.is_empty() { anchor.unwrap_or_default() } else { id.into() };
                self.put(Kind::Heading(name.as_bytes()[1] - b'0', rich, m.align), m.line, &id);
            }
            "p" => {
                self.flush();
                if !id.is_empty() {
                    self.id = id.into();
                }
                self.align = m.align;
                self.children(e, &m);
                self.flush();
            }
            "hr" => self.put(Kind::Rule, m.line, id),
            "pre" => {
                let code = e.children().filter_map(ElementRef::wrap).find(|c| c.value().name() == "code");
                let language = code
                    .and_then(|c| c.value().attr("class"))
                    .into_iter()
                    .flat_map(str::split_whitespace)
                    .find_map(|c| c.strip_prefix("language-"))
                    .unwrap_or("")
                    .to_owned();
                let mut text = String::new();
                for n in e.descendants() {
                    match n.value() {
                        Node::Text(t) => text.push_str(t),
                        Node::Element(b) if b.name() == "br" => text.push('\n'),
                        _ => {}
                    }
                }
                let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
                if code.is_some_and(|c| c.value().attr("data-math-style").is_some()) || language == "math" {
                    return self.put(Kind::Math(text), m.line, id);
                }
                let kind = match language.to_ascii_lowercase().as_str() {
                    "mermaid" | "plantuml" | "puml" | "uml" => Kind::Diagram { language: if language.eq_ignore_ascii_case("mermaid") { "mermaid" } else { "plantuml" }.into(), source: text },
                    _ => Kind::Code { language, text },
                };
                self.put(kind, m.line, id);
            }
            "blockquote" => {
                let b = self.sub(e, &m);
                self.put(Kind::Quote(b, None), m.line, id);
            }
            "div" | "section" | "article" | "main" | "header" | "footer" | "nav" | "aside" | "center" | "figure" | "figcaption" | "address" | "fieldset" | "hgroup" | "form" | "dt" | "dd" | "legend" | "caption" => {
                let class = v.attr("class").unwrap_or("");
                if let Some(words) = class.strip_prefix(crate::markdown::CALL_OUT) {
                    let alert = crate::markdown::alert_of(words);
                    let b = self.sub(e, &m);
                    return self.put(Kind::Quote(b, Some(alert)), m.line, id);
                }
                if name == "center" {
                    m.align = Align::Center;
                }
                self.flush();
                if !id.is_empty() {
                    self.id = id.into();
                }
                if name == "section" && class.contains("footnotes") {
                    self.put(Kind::Rule, None, "");
                    m.list.push(Mark::Small);
                }
                self.children(e, &m);
                self.flush();
            }
            "ul" | "ol" | "menu" => {
                let mut items: Vec<ListItem> = vec![];
                let mut loose = false;
                // What stands in a list and in no item, as a list right in a list often does, goes with the item before.
                let mut stray = Builder { line: m.line, ..Default::default() };
                let settle = |stray: &mut Builder, items: &mut Vec<ListItem>| {
                    stray.flush();
                    let blocks = std::mem::take(&mut stray.out);
                    match items.last_mut() {
                        _ if blocks.is_empty() => {}
                        Some(i) => i.blocks.extend(blocks),
                        None => items.push(ListItem { task: None, blocks }),
                    }
                };
                for n in e.children() {
                    match (n.value(), ElementRef::wrap(n)) {
                        (Node::Text(t), _) => stray.text(t, &m),
                        (_, Some(li)) if li.value().name() == "li" => {
                            settle(&mut stray, &mut items);
                            loose |= li.children().filter_map(ElementRef::wrap).any(|c| c.value().name() == "p");
                            items.push(self.item(li, &m));
                        }
                        (_, Some(c)) => stray.element(c, &m),
                        _ => {}
                    }
                }
                settle(&mut stray, &mut items);
                let start = (name == "ol").then(|| v.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1));
                self.put(Kind::List { start, loose, items, more: false }, m.line, id);
            }
            // An item without a list.
            "li" => {
                self.flush();
                let item = self.item(e, outer);
                match self.out.last_mut().map(|b| &mut b.kind) {
                    Some(Kind::List { start: None, items, .. }) => items.push(item),
                    _ => self.put(Kind::List { start: None, loose: false, items: vec![item], more: false }, m.line, id),
                }
            }
            "dl" => {
                let mut name: Option<Rich> = None;
                self.definitions(e, &m, &mut name);
                if let Some(n) = name {
                    self.put(Kind::Definition(n, vec![]), m.line, "");
                }
            }
            "table" => {
                let mut rows = vec![];
                for c in e.children().filter_map(ElementRef::wrap).filter(|c| c.value().name() == "caption") {
                    self.element(c, &Marks { align: Align::Center, ..m.clone() });
                }
                for tr in e.descendants().filter_map(ElementRef::wrap).filter(|r| r.value().name() == "tr") {
                    // Rows of a table inside a cell belong to that table.
                    let owner = tr.ancestors().filter_map(ElementRef::wrap).find(|a| a.value().name() == "table");
                    if owner.is_none_or(|o| o.id() != e.id()) {
                        continue;
                    }
                    let mut row = vec![];
                    for c in tr.children().filter_map(ElementRef::wrap).filter(|c| matches!(c.value().name(), "td" | "th")) {
                        let mut cm = m.clone();
                        cm.align = Align::Start;
                        let head = c.value().name() == "th";
                        if head {
                            cm.align = Align::Center;
                            if c.value().attr("align").is_none() && tr.value().attr("data-sourcepos").is_some() {
                                cm.align = Align::Start;
                            }
                            cm.list.push(Mark::Semibold);
                        }
                        style(c.value(), &mut cm);
                        let span = |k: &str| c.value().attr(k).and_then(|s| s.parse::<usize>().ok()).unwrap_or(1).clamp(1, 100);
                        let (rich, blocks) = Self::rich(c, &cm);
                        row.push(Cell { rich, blocks, align: cm.align, head, columns: span("colspan"), rows: span("rowspan") });
                    }
                    if !row.is_empty() {
                        rows.push(row);
                    }
                }
                if !rows.is_empty() {
                    self.put(Kind::Table(rows), m.line, id);
                }
            }
            "details" => {
                let mut summary = Rich::plain("Details");
                let mut b = Builder { line: m.line, ..Default::default() };
                for n in e.children() {
                    match (n.value(), ElementRef::wrap(n)) {
                        (Node::Text(t), _) => b.text(t, &m),
                        (_, Some(c)) if c.value().name() == "summary" => summary = Self::rich(c, &m).0,
                        (_, Some(c)) => b.element(c, &m),
                        _ => {}
                    }
                }
                b.flush();
                self.put(Kind::Details { open: v.attr("open").is_some(), summary, blocks: b.out }, m.line, id);
            }
            // Not in `KNOWN`.
            _ => self.children(e, &m),
        }
    }
    fn item(&self, li: ElementRef, m: &Marks) -> ListItem {
        let mut m = m.clone();
        m.line = line_of(li.value()).or(m.line);
        style(li.value(), &mut m);
        let mut blocks = self.sub(li, &m);
        if let (Some(id), Some(b)) = (li.value().attr("id"), blocks.first_mut()) {
            b.id = id.into();
        }
        let task = match blocks.first_mut().map(|b| &mut b.kind) {
            Some(Kind::Paragraph(r, _)) => match r.insets.first() {
                Some((0, Inset::Check(on))) => {
                    let on = *on;
                    r.insets.remove(0);
                    trim(r);
                    Some(on)
                }
                _ => None,
            },
            _ => None,
        };
        ListItem { task, blocks }
    }
    /// Names and what they mean, also those in a `<div>` for each pair.
    fn definitions(&mut self, e: ElementRef, m: &Marks, name: &mut Option<Rich>) {
        for n in e.children() {
            let Some(c) = ElementRef::wrap(n) else {
                if let Node::Text(t) = n.value() {
                    self.text(t, m);
                }
                continue;
            };
            match c.value().name() {
                "dt" => {
                    if let Some(n) = name.replace(Self::rich(c, m).0) {
                        self.put(Kind::Definition(n, vec![]), m.line, "");
                    }
                }
                "dd" => {
                    let b = self.sub(c, m);
                    self.put(Kind::Definition(name.take().unwrap_or_default(), b), m.line, "");
                }
                "div" if c.children().filter_map(ElementRef::wrap).any(|d| matches!(d.value().name(), "dt" | "dd")) => self.definitions(c, m, name),
                _ => self.element(c, m),
            }
        }
        self.flush();
    }
    fn with(&mut self, e: ElementRef, mut m: Marks, k: Mark) {
        m.list.push(k);
        self.children(e, &m);
    }
    fn math(&mut self, e: ElementRef, m: &Marks) {
        let source = text_of(e);
        if e.value().attr("data-math-style") == Some("display") {
            self.put(Kind::Math(source), m.line, "");
        } else {
            self.inset(Inset::Math(source), m);
        }
    }
}

fn flatten(b: Block, r: &mut Rich) {
    let mut add = |mut o: Rich| {
        if !r.text.is_empty() || !r.insets.is_empty() {
            r.text.push('\n');
        }
        let at = r.text.len();
        let links = r.links.len();
        r.text += &o.text;
        r.links.append(&mut o.links);
        r.marks.extend(o.marks.into_iter().map(|(g, m)| (g.start + at..g.end + at, if let Mark::Link(i) = m { Mark::Link(i + links) } else { m })));
        r.insets.extend(o.insets.into_iter().map(|(i, x)| (i + at, x)));
    };
    match b.kind {
        Kind::Api(_) => {}
        Kind::Paragraph(o, _) | Kind::Heading(_, o, _) => add(o),
        Kind::Code { text, .. } | Kind::Diagram { source: text, .. } => {
            let mut o = Rich::default();
            o.push(&text, &[Mark::Code]);
            add(o);
        }
        Kind::Math(s) => add(Rich { insets: vec![(0, Inset::Math(s))], ..Default::default() }),
        Kind::Quote(v, _) | Kind::Group { blocks: v, .. } => v.into_iter().for_each(|b| flatten(b, r)),
        Kind::Details { summary, blocks, .. } => {
            add(summary);
            blocks.into_iter().for_each(|b| flatten(b, r));
        }
        Kind::Definition(name, v) => {
            add(name);
            v.into_iter().for_each(|b| flatten(b, r));
        }
        Kind::List { start, items, .. } => {
            for (n, item) in items.into_iter().enumerate() {
                let mut o = Rich::default();
                item.blocks.into_iter().for_each(|b| flatten(b, &mut o));
                let head = match (item.task, start) {
                    (Some(true), _) => "☑ ".to_owned(),
                    (Some(false), _) => "☐ ".to_owned(),
                    (_, Some(s)) => format!("{}. ", s + n as u64),
                    _ => "• ".to_owned(),
                };
                let mut whole = Rich::plain(&head);
                let at = head.len();
                whole.text += &o.text;
                whole.links = o.links;
                whole.marks = o.marks.into_iter().map(|(g, m)| (g.start + at..g.end + at, m)).collect();
                whole.insets = o.insets.into_iter().map(|(i, x)| (i + at, x)).collect();
                flatten(Block::new(Kind::Paragraph(whole, Align::Start)), r);
            }
        }
        Kind::Table(rows) => {
            for row in rows {
                let mut o = Rich::default();
                for (i, c) in row.into_iter().enumerate() {
                    let at = o.text.len() + if i > 0 { 3 } else { 0 };
                    if i > 0 {
                        o.text.push_str(" | ");
                    }
                    let links = o.links.len();
                    o.text += &c.rich.text;
                    o.links.extend(c.rich.links);
                    o.marks.extend(c.rich.marks.into_iter().map(|(g, m)| (g.start + at..g.end + at, if let Mark::Link(i) = m { Mark::Link(i + links) } else { m })));
                    o.insets.extend(c.rich.insets.into_iter().map(|(i, x)| (i + at, x)));
                }
                flatten(Block::new(Kind::Paragraph(o, Align::Start)), r);
            }
        }
        Kind::Problem(t) => flatten(Block::new(Kind::Paragraph(Rich::plain(&t), Align::Start)), r),
        Kind::Rule => {}
    }
}

/// White space at both ends of a paragraph goes.
fn trim(r: &mut Rich) {
    let end = r.text.trim_end_matches([' ', '\n']).len();
    let end = r.insets.iter().map(|i| i.0).max().map_or(end, |i| end.max(i.min(r.text.len())));
    r.text.truncate(end);
    let first = r.insets.first().map_or(usize::MAX, |i| i.0);
    let start = (r.text.len() - r.text.trim_start_matches([' ', '\n']).len()).min(first);
    if start > 0 {
        r.text.drain(..start);
    }
    let n = r.text.len();
    for (g, _) in &mut r.marks {
        *g = g.start.saturating_sub(start).min(n)..g.end.saturating_sub(start).min(n);
    }
    r.marks.retain(|(g, _)| !g.is_empty());
    for (i, _) in &mut r.insets {
        *i = i.saturating_sub(start).min(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_become_blocks() {
        let v = parse(
            "<title>x</title><h1 id=top>Hi <em>you</em></h1> <p align=center> a\n  <b>b</b> <a href='#top'>c</a><br>d </p>loose<script>bad()</script>\
             <ul><li>1<ul><li>2</ul><li><input type=checkbox checked> done</ul><table><tr><th>H<td colspan=2>x<br>y</table>",
        );
        let kinds: Vec<&str> = v
            .iter()
            .map(|b| match &b.kind {
                Kind::Heading(..) => "h",
                Kind::Paragraph(..) => "p",
                Kind::List { .. } => "l",
                Kind::Table(_) => "t",
                _ => "?",
            })
            .collect();
        assert_eq!(kinds, ["h", "p", "p", "l", "t"]);
        assert_eq!(v[0].id, "top");
        let Kind::Paragraph(p, a) = &v[1].kind else { panic!() };
        assert_eq!((p.text.as_str(), *a), ("a b c\nd", Align::Center));
        assert_eq!(p.links, ["#top"]);
        assert!(p.marks.contains(&(2..3, Mark::Bold)) && p.marks.contains(&(4..5, Mark::Link(0))));
        let Kind::List { items, start: None, loose: false, .. } = &v[3].kind else { panic!() };
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].task, Some(true));
        assert_eq!(items[0].blocks.len(), 2);
        let Kind::Table(t) = &v[4].kind else { panic!() };
        assert_eq!((t[0][0].head, t[0][1].columns, t[0][1].rich.text.as_str()), (true, 2, "x\ny"));
    }
}
