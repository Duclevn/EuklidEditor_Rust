//! The style of an SVG file worked out as a browser does it: rules with all their selectors, variables, `light-dark`,
//! every way to write a colour, sizes and transforms given in CSS. The drawing engine knows only the older half of that and
//! leaves out or blackens the rest, so it gets the file with plain values on each element and no rules.
use roxmltree::{Document, Node, NodeId, ParsingOptions};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
/// A value that grows past this through its variables counts as wrong.
const LONGEST: usize = 64 << 10;
const XHTML: &str = "http://www.w3.org/1999/xhtml";
const COLORS: [&str; 7] = ["fill", "stroke", "color", "stop-color", "flood-color", "lighting-color", "background-color"];

// ---- Rules ----

#[derive(Debug, Clone)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Has(String, char, String, bool),
    /// The place among the children, of the same name only, counted from the end: `an + b`.
    Nth { a: i32, b: i32, same: bool, last: bool },
    Empty,
    Root,
    Any(Vec<Selector>, bool),
    Never,
}
/// Compounds from the right to the left, each with how it follows the one to its left.
#[derive(Debug, Clone, Default)]
struct Selector {
    parts: Vec<(Vec<Test>, char)>,
    weight: (u32, u32, u32),
}
struct Rule {
    selector: Selector,
    values: Rc<Vec<(String, String, bool)>>,
}

/// The position after what closes the bracket, quote or word at the start of `s`.
fn skip(s: &str) -> usize {
    let mut open: Vec<char> = vec![];
    let mut it = s.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '\\' => {
                it.next();
            }
            q @ ('"' | '\'') => {
                while let Some((_, c)) = it.next() {
                    if c == '\\' {
                        it.next();
                    } else if c == q {
                        break;
                    }
                }
            }
            '(' | '[' | '{' => open.push(c),
            ')' | ']' | '}' => {
                open.pop();
            }
            _ => {}
        }
        if open.is_empty() {
            return it.next().map_or(s.len(), |n| n.0).max(i + c.len_utf8());
        }
    }
    s.len()
}
/// The parts between separators that stand in no bracket and no quotes.
fn split(s: &str, at: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut out, mut start, mut i) = (vec![], 0, 0);
    while i < s.len() {
        let c = s[i..].chars().next().unwrap();
        if at(c) {
            out.push(&s[start..i]);
            i += c.len_utf8();
            start = i;
        } else {
            i += skip(&s[i..]);
        }
    }
    out.push(&s[start..]);
    out
}

fn without_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out += &rest[..i];
        out.push(' ');
        rest = rest[i + 2..].find("*/").map_or("", |j| &rest[i + 2 + j + 2..]);
    }
    (out + rest).replace("<!--", " ").replace("-->", " ")
}

fn declarations(s: &str) -> Vec<(String, String, bool)> {
    split(s, |c| c == ';')
        .into_iter()
        .filter_map(|d| {
            let (name, value) = d.split_once(':')?;
            let name = name.trim();
            let name = if name.starts_with("--") { name.to_string() } else { name.to_ascii_lowercase() };
            let value = value.trim();
            let (value, important) = match value.rsplit_once('!') {
                Some((v, i)) if i.trim().eq_ignore_ascii_case("important") => (v.trim(), true),
                _ => (value, false),
            };
            (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| (name, value.to_string(), important))
        })
        .collect()
}

/// A font that the file brings along.
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub data: Vec<u8>,
}
/// The `@font-face` rules whose font stands in the file itself; no other one is fetched.
pub fn faces(svg: &str) -> Vec<Face> {
    let mut out = vec![];
    for part in svg.split("@font-face").skip(1) {
        let Some(body) = part.trim_start().strip_prefix('{').and_then(|b| b.split_once('}')).map(|b| b.0) else { continue };
        let body = body.replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'");
        let all = declarations(&without_comments(&body));
        let value = |name: &str| all.iter().rfind(|d| d.0 == name).map(|d| d.1.as_str());
        let bare = |s: &str| s.trim().trim_matches(['"', '\'']).to_string();
        let source = value("src").into_iter().flat_map(|v| split(v, |c| c == ',')).find_map(|v| {
            let address = v.trim().strip_prefix("url(")?.split_once(')')?.0;
            crate::page::embedded(&bare(address))
        });
        let (Some(family), Some(data)) = (value("font-family"), source) else { continue };
        let weight = value("font-weight").and_then(|w| w.split_whitespace().next()).map_or(400, |w| if w == "bold" { 700 } else { w.parse().unwrap_or(400) });
        out.push(Face { family: bare(family), weight, italic: value("font-style").is_some_and(|s| s != "normal"), data });
    }
    out
}

struct Sheet {
    rules: Vec<Rule>,
    /// The size of the drawing, which `@media` asks for.
    size: (f32, f32),
}
impl Sheet {
    fn add(&mut self, css: &str, under: Option<&[Selector]>, depth: usize) {
        let mut rest = css;
        if depth > 16 || self.rules.len() > 50_000 {
            return;
        }
        while !rest.trim_start().is_empty() {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';' || c == '}');
            // What comes first: the block of a rule, or the end of a line without one.
            let (mut i, mut block) = (0, None);
            while i < rest.len() {
                match rest.as_bytes()[i] {
                    b'{' => {
                        block = Some(i);
                        break;
                    }
                    b';' => break,
                    _ => i += skip(&rest[i..]),
                }
            }
            let Some(b) = block else {
                rest = rest.get(i + 1..).unwrap_or("");
                continue;
            };
            let end = b + skip(&rest[b..]);
            let head = rest[..b].trim();
            let body = rest[b + 1..end].strip_suffix('}').unwrap_or(&rest[b + 1..end]);
            rest = &rest[end..];
            if let Some(at) = head.strip_prefix('@') {
                let (name, what) = at.split_at(at.find(|c: char| c.is_whitespace() || c == '(').unwrap_or(at.len()));
                let inside = match name.to_ascii_lowercase().as_str() {
                    "media" => self.media(what),
                    "supports" => !what.trim().to_ascii_lowercase().starts_with("not"),
                    "layer" => true,
                    _ => false,
                };
                if inside {
                    match under {
                        Some(u) => self.block(body, u, depth + 1),
                        None => self.add(body, None, depth + 1),
                    }
                }
                continue;
            }
            let all: Vec<Selector> = split(head, |c| c == ',').into_iter().flat_map(|s| selector(s, under)).collect();
            self.block(body, &all, depth + 1);
        }
    }
    /// What stands in the braces of a rule: values, and rules for what is in it.
    fn block(&mut self, body: &str, all: &[Selector], depth: usize) {
        let (mut own, mut nested, mut start, mut i) = (String::new(), String::new(), 0, 0);
        while i < body.len() {
            match body.as_bytes()[i] {
                b'{' => {
                    i += skip(&body[i..]);
                    nested += &body[start..i];
                    start = i;
                }
                b';' => {
                    i += 1;
                    own += &body[start..i];
                    start = i;
                }
                _ => i += skip(&body[i..]),
            }
        }
        own += &body[start..];
        let values = Rc::new(declarations(&own));
        if !values.is_empty() {
            self.rules.extend(all.iter().map(|s| Rule { selector: s.clone(), values: values.clone() }));
        }
        if !nested.is_empty() {
            self.add(&nested, Some(all), depth);
        }
    }
    fn media(&self, all: &str) -> bool {
        let one = |q: &str| {
            let q = q.trim().to_ascii_lowercase();
            let (not, q) = q.strip_prefix("not ").map_or((false, q.as_str()), |q| (true, q));
            let good = q.strip_prefix("only ").unwrap_or(q).split(" and ").all(|p| {
                let p = p.trim();
                let Some(p) = p.strip_prefix('(').and_then(|p| p.strip_suffix(')')) else { return matches!(p, "all" | "screen" | "") };
                let (name, value) = p.split_once(':').map_or((p, ""), |(a, b)| (a.trim(), b.trim()));
                let n = length(value).unwrap_or(0.0);
                match name {
                    "prefers-color-scheme" => value == "light",
                    "prefers-reduced-motion" | "prefers-contrast" => value == "no-preference",
                    "min-width" => self.size.0 >= n,
                    "max-width" => self.size.0 <= n,
                    "min-height" => self.size.1 >= n,
                    "max-height" => self.size.1 <= n,
                    _ => false,
                }
            });
            good != not
        };
        split(all, |c| c == ',').into_iter().any(one)
    }
}

fn word(s: &str) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '\\' || !c.is_ascii())).unwrap_or(s.len())
}

/// `:not(…)` and the others with a list in them count as the weightiest of it.
fn compound(s: &str, weight: &mut (u32, u32, u32), under: Option<&[Selector]>) -> Option<Vec<Test>> {
    let (mut out, mut i) = (vec![], 0);
    while i < s.len() {
        let rest = &s[i + s[i..].chars().next()?.len_utf8()..];
        let n = word(rest);
        let name = rest[..n].replace('\\', "");
        match s.as_bytes()[i] {
            b'*' => i += 1,
            b'&' => {
                let u = under?;
                let w = u.iter().map(|s| s.weight).max()?;
                *weight = (weight.0 + w.0, weight.1 + w.1, weight.2 + w.2);
                out.push(Test::Any(u.to_vec(), true));
                i += 1;
            }
            b'#' if n > 0 => {
                out.push(Test::Id(name));
                weight.0 += 1;
                i += 1 + n;
            }
            b'.' if n > 0 => {
                out.push(Test::Class(name));
                weight.1 += 1;
                i += 1 + n;
            }
            b'[' => {
                let end = i + skip(&s[i..]);
                let inside = s[i + 1..end].strip_suffix(']')?.trim();
                let at = inside.find('=');
                let test = match at {
                    None => Test::Has(inside.into(), ' ', String::new(), false),
                    Some(at) => {
                        let how = inside[..at].chars().last().filter(|c| "~|^$*".contains(*c)).unwrap_or('=');
                        let name = inside[..at].trim_end_matches(['~', '|', '^', '$', '*']).trim();
                        let v = inside[at + 1..].trim();
                        let (v, small) = v.strip_suffix(" i").map_or((v, false), |v| (v.trim(), true));
                        Test::Has(name.into(), how, v.trim_matches(['"', '\'']).into(), small)
                    }
                };
                out.push(test);
                weight.1 += 1;
                i = end;
            }
            b':' => {
                if rest.starts_with(':') {
                    return None;
                }
                i += 1 + n;
                let inside = if s[i..].starts_with('(') {
                    let end = i + skip(&s[i..]);
                    let inside = s[i + 1..end].strip_suffix(')')?.trim();
                    i = end;
                    inside
                } else {
                    ""
                };
                let name = name.to_ascii_lowercase();
                let nth = |same, last| {
                    let (a, b) = nth(inside)?;
                    Some(Test::Nth { a, b, same, last })
                };
                let first = |same, last| Some(Test::Nth { a: 0, b: 1, same, last });
                weight.1 += 1;
                let test = match name.as_str() {
                    "root" => Some(Test::Root),
                    "empty" => Some(Test::Empty),
                    "first-child" => first(false, false),
                    "last-child" => first(false, true),
                    "first-of-type" => first(true, false),
                    "last-of-type" => first(true, true),
                    "nth-child" => nth(false, false),
                    "nth-last-child" => nth(false, true),
                    "nth-of-type" => nth(true, false),
                    "nth-last-of-type" => nth(true, true),
                    "only-child" | "only-of-type" => {
                        out.extend(first(name == "only-of-type", false));
                        first(name == "only-of-type", true)
                    }
                    "is" | "where" | "not" | "matches" | "-webkit-any" => {
                        let all: Vec<Selector> = split(inside, |c| c == ',').into_iter().flat_map(|s| selector(s, None)).collect();
                        weight.1 -= 1;
                        if name != "where" {
                            let w = all.iter().map(|s| s.weight).max().unwrap_or_default();
                            *weight = (weight.0 + w.0, weight.1 + w.1, weight.2 + w.2);
                        }
                        Some(Test::Any(all, name != "not"))
                    }
                    "link" | "any-link" => Some(Test::Tag("a".into())),
                    // Nothing is pointed at, pressed or visited.
                    "hover" | "active" | "focus" | "visited" | "focus-within" | "focus-visible" | "target" | "checked" | "disabled" => Some(Test::Never),
                    _ => None,
                };
                out.push(test?);
            }
            c if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 => {
                let n = word(&s[i..]);
                let name = &s[i..i + n];
                i += n;
                // A name before a bar is that of a namespace.
                if s[i..].starts_with('|') {
                    i += 1;
                    continue;
                }
                out.push(Test::Tag(name.into()));
                weight.2 += 1;
            }
            b'|' => i += 1,
            _ => return None,
        }
    }
    Some(out)
}
fn nth(s: &str) -> Option<(i32, i32)> {
    let s: String = s.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    match s.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let Some((a, b)) = s.split_once('n') else { return Some((0, s.parse().ok()?)) };
    let a = match a {
        "" | "+" => 1,
        "-" => -1,
        a => a.parse().ok()?,
    };
    Some((a, if b.is_empty() { 0 } else { b.parse().ok()? }))
}

fn selector(s: &str, under: Option<&[Selector]>) -> Option<Selector> {
    let s = s.trim();
    let (mut weight, mut parts, mut i, mut joint) = ((0, 0, 0), vec![], 0, ' ');
    let mut started = false;
    // A rule in a rule that does not say `&` is about what is in it.
    if under.is_some() && !s.contains('&') {
        parts.push((compound("&", &mut weight, under)?, ' '));
        started = true;
    }
    while i < s.len() {
        let space = s[i..].len() - s[i..].trim_start().len();
        i += space;
        if let Some(c) = s[i..].chars().next().filter(|c| ">+~".contains(*c)) {
            joint = c;
            i += 1;
            i += s[i..].len() - s[i..].trim_start().len();
        }
        let start = i;
        while i < s.len() && !s[i..].starts_with(|c: char| c.is_whitespace() || ">+~".contains(c)) {
            i += skip(&s[i..]);
        }
        if start == i {
            return None;
        }
        parts.push((compound(&s[start..i], &mut weight, under)?, if started { joint } else { ' ' }));
        started = true;
        joint = ' ';
    }
    parts.reverse();
    (!parts.is_empty()).then_some(Selector { parts, weight })
}

fn siblings<'a, 'i: 'a>(n: Node<'a, 'i>, back: bool) -> impl Iterator<Item = Node<'a, 'i>> {
    std::iter::successors(Some(n), move |n| if back { n.prev_sibling() } else { n.next_sibling() }).skip(1).filter(|n| n.is_element())
}
fn passes(t: &Test, n: Node, depth: usize) -> bool {
    match t {
        Test::Tag(t) => n.tag_name().name() == t,
        Test::Id(i) => n.attribute("id") == Some(i),
        Test::Class(c) => n.attribute("class").is_some_and(|v| v.split_ascii_whitespace().any(|w| w == c)),
        Test::Has(name, how, v, small) => n.attribute(name.as_str()).is_some_and(|a| {
            let (a, v) = if *small { (a.to_lowercase(), v.to_lowercase()) } else { (a.to_string(), v.clone()) };
            match how {
                ' ' => true,
                '=' => a == v,
                '~' => a.split_whitespace().any(|w| w == v),
                '|' => a == v || a.strip_prefix(&v).is_some_and(|r| r.starts_with('-')),
                '^' => !v.is_empty() && a.starts_with(&v),
                '$' => !v.is_empty() && a.ends_with(&v),
                _ => !v.is_empty() && a.contains(&v),
            }
        }),
        Test::Nth { a, b, same, last } => {
            let before = siblings(n, !*last).filter(|s| !*same || s.tag_name() == n.tag_name()).count() as i32 + 1;
            if *a == 0 { before == *b } else { (before - b) % a == 0 && (before - b) / a >= 0 }
        }
        Test::Empty => !n.children().any(|c| c.is_element() || c.is_text()),
        Test::Root => n.parent().is_none_or(|p| p.is_root()),
        Test::Any(all, yes) => depth < 24 && all.iter().any(|s| fits(s, n, depth + 1)) == *yes,
        Test::Never => false,
    }
}
fn fits(s: &Selector, n: Node, depth: usize) -> bool {
    fn from(parts: &[(Vec<Test>, char)], n: Node, depth: usize) -> bool {
        let Some(((tests, joint), rest)) = parts.split_first() else { return true };
        if !tests.iter().all(|t| passes(t, n, depth)) {
            return false;
        }
        if rest.is_empty() {
            return true;
        }
        match joint {
            '>' => n.parent_element().is_some_and(|p| from(rest, p, depth)),
            '+' => siblings(n, true).next().is_some_and(|p| from(rest, p, depth)),
            '~' => siblings(n, true).any(|p| from(rest, p, depth)),
            _ => n.ancestors().skip(1).filter(|p| p.is_element()).any(|p| from(rest, p, depth)),
        }
    }
    from(&s.parts, n, depth)
}

// ---- Values ----

type Names = Rc<HashMap<String, String>>;

/// The value with its variables put in; `None` when one is not there.
fn filled(v: &str, get: &mut dyn FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = v;
    while let Some(i) = rest.find("var(") {
        let end = i + 3 + skip(&rest[i + 3..]);
        let inside = rest[i + 4..end].strip_suffix(')')?;
        let (name, or) = inside.split_once(',').map_or((inside, None), |(n, o)| (n, Some(o)));
        out += &rest[..i];
        out += &match get(name.trim()) {
            Some(v) => v,
            None => filled(or?, get)?,
        };
        if out.len() > LONGEST {
            return None;
        }
        rest = &rest[end..];
    }
    Some(out + rest)
}
fn variables(own: HashMap<String, String>, above: &Names) -> Names {
    if own.is_empty() {
        return above.clone();
    }
    fn get(name: &str, own: &HashMap<String, String>, above: &Names, open: &mut Vec<String>) -> Option<String> {
        let Some(v) = own.get(name) else { return above.get(name).cloned() };
        if open.iter().any(|o| o == name) || open.len() > 32 {
            return None;
        }
        open.push(name.into());
        let v = filled(v, &mut |n| get(n, own, above, open));
        open.pop();
        v
    }
    let mut all = (**above).clone();
    for name in own.keys() {
        match get(name, &own, above, &mut vec![]) {
            Some(v) => all.insert(name.clone(), v),
            None => all.remove(name),
        };
    }
    Rc::new(all)
}

/// The first of two colours: an SVG file is shown on a light page.
fn in_the_light(v: &str) -> String {
    let mut v = v.to_string();
    while let Some(i) = v.find("light-dark(") {
        let end = i + 10 + skip(&v[i + 10..]);
        let first = split(v[i + 11..end].trim_end_matches(')'), |c| c == ',').first().map_or(String::new(), |f| f.trim().to_string());
        v.replace_range(i..end, &first);
    }
    v
}

/// Red, green, blue and how solid, from 0 to 1.
fn rgba(v: &str) -> Option<[f32; 4]> {
    let v = v.trim();
    let low = v.to_ascii_lowercase();
    let inside = |name: &str| low.strip_prefix(name).and_then(|r| r.strip_suffix(')'));
    if let Some(r) = inside("color(") {
        let (c, a) = r.split_once('/').map_or((r, None), |(c, a)| (c, Some(a)));
        let mut w = c.split_whitespace();
        let space = w.next()?;
        let part = |p: &str| if p == "none" { Some(0.0) } else { p.strip_suffix('%').map_or_else(|| p.parse().ok(), |p| p.parse::<f32>().ok().map(|p| p / 100.0)) };
        let c = [part(w.next()?)?, part(w.next()?)?, part(w.next()?)?];
        let a = a.map_or(Some(1.0), |a| part(a.trim()))?;
        let bent = |x: f32| if x <= 0.040_45 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        let back = |x: f32| if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        let [r, g, b] = match space {
            "srgb" => c,
            "srgb-linear" => c.map(back),
            "display-p3" => {
                let [r, g, b] = c.map(bent);
                [1.224_94 * r - 0.224_94 * g, -0.042_06 * r + 1.042_06 * g, -0.019_64 * r - 0.078_64 * g + 1.098_27 * b].map(back)
            }
            _ => return None,
        };
        return Some([r, g, b, a]);
    }
    if let Some(r) = inside("color-mix(") {
        // Mixed in sRGB, whatever the space; of the others only the middle tones look a little different.
        let p = split(r, |c| c == ',');
        let [_, a, b] = p[..] else { return None };
        let part = |s: &str| -> Option<([f32; 4], Option<f32>)> {
            let s = s.trim();
            match s.rsplit_once(char::is_whitespace).and_then(|(c, p)| Some((c, p.strip_suffix('%')?.parse::<f32>().ok()?))) {
                Some((c, p)) => Some((rgba(c)?, Some(p / 100.0))),
                None => Some((rgba(s)?, None)),
            }
        };
        let ((a, m), (b, n)) = (part(a)?, part(b)?);
        let m = m.unwrap_or_else(|| 1.0 - n.unwrap_or(0.5));
        let n = n.unwrap_or(1.0 - m);
        let (m, n) = (m / (m + n).max(1e-6), n / (m + n).max(1e-6));
        let solid = a[3] * m + b[3] * n;
        let mix = |i: usize| (a[i] * a[3] * m + b[i] * b[3] * n) / solid.max(1e-6);
        return Some([mix(0), mix(1), mix(2), solid]);
    }
    let named = match low.as_str() {
        "canvas" | "field" | "highlighttext" | "buttonface" => "white",
        "canvastext" | "fieldtext" | "buttontext" | "windowtext" => "black",
        "linktext" => "#0000ee",
        "graytext" => "#808080",
        _ => &low,
    };
    // Words without a number sign are no colours in hexadecimal.
    if !named.starts_with('#') && !named.contains('(') && named.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    csscolorparser::parse(named).ok().map(|c| [c.r, c.g, c.b, c.a])
}

fn hex(c: [f32; 4]) -> String {
    c.iter().fold(String::from("#"), |s, c| s + &format!("{:02x}", (c.clamp(0.0, 1.0) * 255.0).round() as u8))
}
fn written(c: [f32; 4]) -> String {
    let [r, g, b] = [c[0], c[1], c[2]].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    match c[3].clamp(0.0, 1.0) {
        a if a >= 1.0 => format!("#{r:02x}{g:02x}{b:02x}"),
        a => format!("rgba({r},{g},{b},{a})"),
    }
}

/// A colour or a paint as the engine reads it. `None` when it is none, so that the value under it counts.
fn paint(name: &str, v: &str) -> Option<String> {
    let v = v.trim();
    let low = v.to_ascii_lowercase();
    Some(match low.as_str() {
        "none" if matches!(name, "fill" | "stroke") => "none".into(),
        "currentcolor" => "currentColor".into(),
        "context-fill" | "context-stroke" => low,
        "inherit" => "inherit".into(),
        "unset" | "revert" | "revert-layer" if matches!(name, "fill" | "stroke" | "color") => "inherit".into(),
        "initial" | "unset" | "revert" | "revert-layer" => match name {
            "stroke" => "none",
            "lighting-color" => "#ffffff",
            "background-color" => "rgba(0,0,0,0)",
            _ => "#000000",
        }
        .into(),
        _ if low.starts_with("url(") => {
            let end = 3 + skip(&v[3..]);
            match v[end..].trim() {
                "" => v.into(),
                or => format!("{} {}", &v[..end], paint(name, or)?),
            }
        }
        _ => written(rgba(v)?),
    })
}

/// The colours of the shadows in a filter, made plain; the engine takes no function there.
fn shadows(v: &str) -> String {
    let mut out = String::new();
    let mut rest = v;
    while let Some(i) = rest.find("drop-shadow(") {
        let end = i + 11 + skip(&rest[i + 11..]);
        let parts = split(rest[i + 12..end].trim_end_matches(')').trim(), char::is_whitespace);
        out += &rest[..i];
        let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).map(|p| rgba(p).filter(|_| length(p).is_none()).map_or(p.into(), hex)).collect();
        let _ = write!(out, "drop-shadow({})", parts.join(" "));
        rest = &rest[end..];
    }
    out + rest
}

/// What `font: …` says, with everything it leaves out set back.
fn font(v: &str) -> Option<Vec<(&'static str, String)>> {
    let v = v.trim();
    let mut at = 0;
    let (mut style, mut variant, mut weight, mut stretch) = ("normal", "normal", "normal", "normal");
    for w in split(v, char::is_whitespace) {
        let start = at;
        at += w.len() + 1;
        match w {
            "" | "normal" => {}
            "italic" | "oblique" => style = w,
            "small-caps" => variant = w,
            "bold" | "bolder" | "lighter" => weight = w,
            _ if w.parse::<f32>().is_ok_and(|n| (1.0..=1000.0).contains(&n)) => weight = w,
            _ if w.ends_with("condensed") || w.ends_with("expanded") => stretch = w,
            _ => {
                // The size, with the height of lines after a slash; what follows are the names.
                let mut size = &v[start..start + w.len()];
                let mut names = v.get(at..).unwrap_or("").trim_start();
                if let Some(r) = names.strip_prefix('/') {
                    names = r.trim_start();
                    names = names.split_once(char::is_whitespace)?.1;
                } else if let Some((s, line)) = size.split_once('/') {
                    size = s;
                    if line.is_empty() {
                        names = names.split_once(char::is_whitespace)?.1;
                    }
                }
                let good = size.starts_with(|c: char| c.is_ascii_digit() || c == '.') || ["small", "medium", "large", "smaller"].iter().any(|s| size.ends_with(s)) || size.starts_with("larger");
                let own = |s: &str| s.to_string();
                return (good && !names.trim().is_empty()).then(|| {
                    vec![
                        ("font-kerning", own("auto")),
                        ("font-style", own(style)),
                        ("font-variant", own(variant)),
                        ("font-weight", own(weight)),
                        ("font-stretch", own(stretch)),
                        ("font-size", own(size)),
                        ("font-family", own(names.trim())),
                    ]
                });
            }
        }
    }
    None
}

/// A length in pixels; those that depend on something else are `None`.
fn length(v: &str) -> Option<f32> {
    let v = v.trim();
    let n = v.find(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E') || c == '%' || v[..].ends_with("em") && c == 'e').unwrap_or(v.len());
    let x: f32 = v[..n].trim().parse().ok()?;
    Some(match v[n..].to_ascii_lowercase().as_str() {
        "" | "px" => x,
        "pt" => x * 4.0 / 3.0,
        "pc" => x * 16.0,
        "in" => x * 96.0,
        "cm" => x * 96.0 / 2.54,
        "mm" => x * 96.0 / 25.4,
        _ => return None,
    })
}
fn sized(v: &str, whole: f32, em: f32) -> Option<f32> {
    if let Some(x) = length(v) {
        return Some(x);
    }
    let v = v.trim();
    let of = |s: &str, k: f32| v.strip_suffix(s).and_then(|x| x.trim().parse::<f32>().ok()).map(|x| x * k);
    of("%", whole / 100.0).or_else(|| of("rem", 16.0)).or_else(|| of("em", em))
}

/// The six numbers of a transform.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Matrix([f32; 6]);
impl Matrix {
    const NONE: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    fn of(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }
    fn then(self, n: Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, n.0);
        Self([a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f])
    }
    fn scale(self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}
fn angle(v: &str) -> Option<f32> {
    let v = v.trim();
    let of = |s: &str, k: f32| v.strip_suffix(s).and_then(|x| x.trim().parse::<f32>().ok()).map(|x| x * k);
    v.parse().ok().or_else(|| of("deg", 1.0)).or_else(|| of("grad", 0.9)).or_else(|| of("rad", 180.0 / std::f32::consts::PI)).or_else(|| of("turn", 360.0)).map(f32::to_radians)
}
/// The functions of a transform, of CSS or of the attribute. `None` when there is one that is not flat.
fn transform(v: &str, (w, h): (f32, f32)) -> Option<Matrix> {
    let mut all = Matrix::NONE;
    let mut rest = v.trim().trim_start_matches(',').trim();
    if rest.eq_ignore_ascii_case("none") {
        return Some(all);
    }
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let end = open + skip(&rest[open..]);
        let name = rest[..open].trim().to_ascii_lowercase();
        let v: Vec<&str> = rest[open + 1..end].strip_suffix(')')?.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).collect();
        let first = *v.first()?;
        let x = |s: &str| sized(s, w, 16.0);
        let y = |s: &str| sized(s, h, 16.0);
        let k = |s: &str| s.strip_suffix('%').map_or_else(|| s.parse().ok(), |s| s.parse::<f32>().ok().map(|s| s / 100.0));
        let turn = |a: f32| Matrix([a.cos(), a.sin(), -a.sin(), a.cos(), 0.0, 0.0]);
        let m = match name.as_str() {
            "translate" | "translate3d" => Matrix::of(x(first)?, v.get(1).map_or(Some(0.0), |s| y(s))?),
            "translatex" => Matrix::of(x(first)?, 0.0),
            "translatey" => Matrix::of(0.0, y(first)?),
            "scale" | "scale3d" => Matrix([k(first)?, 0.0, 0.0, k(v.get(1).unwrap_or(&first))?, 0.0, 0.0]),
            "scalex" => Matrix([k(first)?, 0.0, 0.0, 1.0, 0.0, 0.0]),
            "scaley" => Matrix([1.0, 0.0, 0.0, k(first)?, 0.0, 0.0]),
            "rotate" | "rotatez" if v.len() >= 3 => {
                let (x, y) = (x(v[1])?, y(v[2])?);
                Matrix::of(x, y).then(turn(angle(first)?)).then(Matrix::of(-x, -y))
            }
            "rotate" | "rotatez" => turn(angle(first)?),
            "skewx" => Matrix([1.0, 0.0, angle(first)?.tan(), 1.0, 0.0, 0.0]),
            "skewy" => Matrix([1.0, angle(first)?.tan(), 0.0, 1.0, 0.0, 0.0]),
            "skew" => Matrix([1.0, v.get(1).map_or(Some(0.0), |a| angle(a))?.tan(), angle(first)?.tan(), 1.0, 0.0, 0.0]),
            "matrix" if v.len() == 6 => {
                let v: Vec<f32> = v.iter().filter_map(|n| length(n)).collect();
                Matrix(v.try_into().ok()?)
            }
            _ => return None,
        };
        all = all.then(m);
        rest = rest[end..].trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    }
    Some(all)
}

/// The box that `transform-box: fill-box` means, of the shapes that have it in their attributes.
fn own_box(n: Node, get: &dyn Fn(&str) -> f32) -> Option<(f32, f32, f32, f32)> {
    Some(match n.tag_name().name() {
        "rect" | "image" | "foreignObject" | "svg" => (get("x"), get("y"), get("width"), get("height")),
        "circle" => (get("cx") - get("r"), get("cy") - get("r"), 2.0 * get("r"), 2.0 * get("r")),
        "ellipse" => (get("cx") - get("rx"), get("cy") - get("ry"), 2.0 * get("rx"), 2.0 * get("ry")),
        "line" => (get("x1").min(get("x2")), get("y1").min(get("y2")), (get("x1") - get("x2")).abs(), (get("y1") - get("y2")).abs()),
        "path" | "polygon" | "polyline" => {
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let mut to = |x: f64, y: f64| b = [b[0].min(x as f32), b[1].min(y as f32), b[2].max(x as f32), b[3].max(y as f32)];
            if let Some(d) = n.attribute("d") {
                use svgtypes::SimplePathSegment as S;
                for s in svgtypes::SimplifyingPathParser::from(d).flatten() {
                    match s {
                        S::MoveTo { x, y } | S::LineTo { x, y } => to(x, y),
                        S::CurveTo { x1, y1, x2, y2, x, y } => [(x1, y1), (x2, y2), (x, y)].into_iter().for_each(|p| to(p.0, p.1)),
                        S::Quadratic { x1, y1, x, y } => [(x1, y1), (x, y)].into_iter().for_each(|p| to(p.0, p.1)),
                        S::ClosePath => {}
                    }
                }
            }
            svgtypes::PointsParser::from(n.attribute("points").unwrap_or("")).for_each(|(x, y)| to(x, y));
            if b[0] > b[2] {
                return None;
            }
            (b[0], b[1], b[2] - b[0], b[3] - b[1])
        }
        _ => return None,
    })
}

fn origin(v: &str, (x, y, w, h): (f32, f32, f32, f32)) -> (f32, f32) {
    let one = |s: &str, from: f32, whole: f32| match s {
        "left" | "top" => from,
        "center" => from + whole / 2.0,
        "right" | "bottom" => from + whole,
        s => from + sized(s, whole, 16.0).unwrap_or(0.0),
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    match p[..] {
        [] => (x, y),
        [a @ ("top" | "bottom")] => (x + w / 2.0, one(a, y, h)),
        [a] => (one(a, x, w), y + h / 2.0),
        [a, b, ..] if matches!(a, "top" | "bottom") || matches!(b, "left" | "right") => (one(b, x, w), one(a, y, h)),
        [a, b, ..] => (one(a, x, w), one(b, y, h)),
    }
}

// ---- The document ----

/// What an element hands on to those in it.
#[derive(Clone)]
struct From {
    names: Names,
    /// `text-transform`, and whether white space is kept.
    case: Rc<str>,
    keep: bool,
    /// How much larger things come out than they say, and the width and dashes of lines.
    scale: Matrix,
    line: f32,
    dash: Rc<str>,
}

fn escaped(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
}
fn cased(s: &str, how: &str) -> String {
    match how {
        "uppercase" => s.to_uppercase(),
        "lowercase" => s.to_lowercase(),
        "capitalize" => {
            let mut start = true;
            let one = |c: char| {
                let first = std::mem::replace(&mut start, !c.is_alphanumeric() && c != '\'' && c != '’');
                if first { c.to_uppercase().collect::<String>() } else { c.into() }
            };
            s.chars().map(one).collect()
        }
        _ => s.into(),
    }
}

/// The names under which a rule can be found: of its last part, the identifier, else a class, else the name.
fn key(s: &Selector) -> String {
    let tests = &s.parts[0].0;
    let find = |f: fn(&Test) -> Option<String>| tests.iter().find_map(f);
    find(|t| if let Test::Id(i) = t { Some(format!("#{i}")) } else { None })
        .or_else(|| find(|t| if let Test::Class(c) = t { Some(format!(".{c}")) } else { None }))
        .or_else(|| find(|t| if let Test::Tag(t) = t { Some(t.clone()) } else { None }))
        .unwrap_or_default()
}

/// The same drawing without rules, each element with its own plain values. `None` when it is no SVG that can be read;
/// the engine then says what is wrong with it.
pub fn settled(svg: &str) -> Option<String> {
    let doc = Document::parse_with_options(svg, ParsingOptions { allow_dtd: true, ..Default::default() }).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(SVG) {
        return None;
    }
    let view: Vec<f32> = root.attribute("viewBox").unwrap_or("").split(|c: char| c == ',' || c.is_whitespace()).filter_map(|n| n.parse().ok()).collect();
    let view = <[f32; 4]>::try_from(view).ok().filter(|v| v[2] > 0.0 && v[3] > 0.0);
    let size = |name: &str, or: f32| root.attribute(name).and_then(length).filter(|n| *n > 0.0).unwrap_or(or);
    let size = (size("width", view.map_or(300.0, |v| v[2])), size("height", view.map_or(150.0, |v| v[3])));
    let view = view.unwrap_or([0.0, 0.0, size.0, size.1]);

    let mut sheet = Sheet { rules: vec![], size };
    for s in doc.descendants().filter(|n| n.has_tag_name((SVG, "style")) || n.has_tag_name((XHTML, "style"))) {
        let css = s.attribute("type").is_none_or(|t| matches!(t.trim().to_ascii_lowercase().as_str(), "" | "text/css"));
        if css && s.attribute("media").is_none_or(|m| sheet.media(m)) {
            let text: String = s.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
            sheet.add(&without_comments(&text), None, 0);
        }
    }
    // The lighter rules first, and of two that weigh the same the earlier.
    sheet.rules.sort_by_key(|r| r.selector.weight);
    let mut at: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, r) in sheet.rules.iter().enumerate() {
        at.entry(key(&r.selector)).or_default().push(i);
    }

    let mut labels = if svg.contains("foreignObject") { labels(root, size, view) } else { HashMap::new() };
    let mut out = String::with_capacity(svg.len() + svg.len() / 4);
    enum Step<'a, 'i> {
        Into(Node<'a, 'i>, From),
        End(&'a str),
    }
    let start = From { names: Default::default(), case: "".into(), keep: false, scale: Matrix::NONE, line: 1.0, dash: "".into() };
    let mut steps = vec![Step::Into(root, start)];
    while let Some(step) = steps.pop() {
        let (n, from) = match step {
            Step::End(name) => {
                let _ = write!(out, "</{name}>");
                continue;
            }
            Step::Into(n, from) => (n, from),
        };
        if n.is_text() {
            let t = cased(n.text().unwrap_or(""), &from.case);
            // In text, line breaks stay what they are.
            out.extend(t.chars().map(|c| match c {
                '&' => "&amp;".to_string(),
                '<' => "&lt;".into(),
                '>' => "&gt;".into(),
                '\r' => "&#13;".into(),
                c => c.to_string(),
            }));
            continue;
        }
        let name = n.tag_name().name();
        if !n.is_element() || n.tag_name().namespace() != Some(SVG) || name == "style" {
            continue;
        }
        let label = labels.remove(&n.id());
        let here = element(&mut out, n, from, &sheet, &at, view, size, label.is_some());
        if let Some((x, y, drawn)) = label {
            let _ = write!(out, "><g transform=\"translate({x} {y})\" stroke=\"none\" fill-rule=\"nonzero\" clip-rule=\"nonzero\" paint-order=\"normal\">{drawn}</g></g>");
        } else if n.has_children() {
            out.push('>');
            steps.push(Step::End(name));
            let mut kids: Vec<_> = n.children().collect();
            kids.reverse();
            steps.extend(kids.into_iter().map(|k| Step::Into(k, here.clone())));
        } else {
            out.push_str("/>");
        }
    }
    Some(out)
}

/// The HTML in it drawn as shapes, by the element that holds it, with its place.
fn labels(root: Node, size: (f32, f32), view: [f32; 4]) -> HashMap<NodeId, (f32, f32, String)> {
    let mut all = HashMap::new();
    // What a browser shows of an element that holds HTML.
    let boxes: Vec<(Node, [f32; 4])> = root
        .descendants()
        .filter(|n| n.has_tag_name((SVG, "foreignObject")) && !n.ancestors().skip(1).any(|a| a.has_tag_name((SVG, "foreignObject"))))
        .filter(|n| n.children().any(|c| c.is_element() && c.tag_name().namespace() == Some(XHTML) || c.has_tag_name((SVG, "svg"))))
        .map(|n| {
            let own = n.attribute("style").map(|s| declarations(&without_comments(s))).unwrap_or_default();
            let get = |k: &str, whole: f32| {
                let v = own.iter().rev().find(|d| d.0 == k).map(|d| d.1.as_str()).or(n.attribute(k));
                v.and_then(|v| sized(v.trim(), whole, 16.0)).filter(|v| v.is_finite()).unwrap_or(0.0)
            };
            (n, [get("x", view[2]), get("y", view[3]), get("width", view[2]).clamp(0.0, 1e6), get("height", view[3]).clamp(0.0, 1e6)])
        })
        .collect();
    if boxes.is_empty() {
        return all;
    }
    // Only the elements around them, since rules may ask for these, and without what they draw.
    let mut around: HashSet<NodeId> = HashSet::new();
    for (n, _) in &boxes {
        for a in n.ancestors() {
            if !around.insert(a.id()) {
                break;
            }
        }
    }
    let numbers: HashMap<NodeId, usize> = boxes.iter().enumerate().map(|(i, b)| (b.0.id(), i)).collect();
    let mut page = String::from("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head>");
    for s in root.descendants().filter(|n| n.tag_name().name() == "style") {
        page.push_str("<style>");
        s.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).for_each(|t| escaped(&mut page, t));
        page.push_str("</style>");
    }
    page.push_str("</head><body>");
    if !html(&mut page, root, &around, &numbers, 0) {
        return all;
    }
    page.push_str("</body></html>");
    let places = boxes.iter().map(|b| crate::foreign::Place { size: (b.1[2], b.1[3]) }).collect();
    let Some(drawn) = crate::foreign::drawn(page, size, places) else { return all };
    all.extend(boxes.iter().zip(drawn).map(|((n, b), d)| (n.id(), (b[0], b[1], d))));
    all
}

/// Properties that text in HTML takes from the attributes of the drawing around it.
const HANDED: [&str; 14] = [
    "color", "font", "font-family", "font-size", "font-style", "font-variant", "font-weight", "font-stretch", "letter-spacing", "word-spacing", "text-decoration", "visibility", "direction", "writing-mode",
];

/// Writes an element as HTML. `false` when they are nested deeper than anyone writes.
fn html(out: &mut String, n: Node, around: &HashSet<NodeId>, numbers: &HashMap<NodeId, usize>, deep: usize) -> bool {
    if n.is_text() {
        escaped(out, n.text().unwrap_or(""));
        return true;
    }
    if !n.is_element() {
        return true;
    }
    if deep > 300 {
        return false;
    }
    let (way, number) = (around.contains(&n.id()), numbers.get(&n.id()));
    let space = n.tag_name().namespace();
    let name = match n.tag_name().name() {
        // This one would be taken for a picture.
        "svg" if way => "g",
        "script" | "style" => return true,
        name => name,
    };
    let _ = write!(out, "<{name}");
    if way {
        out.push_str(" data-euklid-way=\"\"");
    } else {
        let parent = n.parent_element().filter(|p| !around.contains(&p.id())).and_then(|p| p.tag_name().namespace()).unwrap_or(XHTML);
        if space.unwrap_or("") != parent {
            out.push_str(" xmlns=\"");
            escaped(out, space.unwrap_or(""));
            out.push('"');
        }
    }
    if let Some(i) = number {
        let _ = write!(out, " data-euklid-box=\"{i}\"");
    }
    let mut style = String::new();
    for a in n.attributes() {
        let key = match a.namespace() {
            None => a.name(),
            Some(XLINK) if a.name() == "href" && space == Some(SVG) => "href",
            _ => continue,
        };
        if key.starts_with("on") || way && matches!(key, "width" | "height" | "x" | "y" | "transform" | "style") {
            continue;
        }
        if way && HANDED.contains(&key) {
            let _ = write!(style, "{key}:{}{};", a.value(), if key == "font-size" && a.value().trim().parse::<f32>().is_ok() { "px" } else { "" });
            continue;
        }
        let _ = write!(out, " {key}=\"");
        escaped(out, a.value());
        out.push('"');
    }
    if way {
        style.push_str(n.attribute("style").unwrap_or(""));
        if !style.is_empty() {
            out.push_str(" style=\"");
            escaped(out, &style);
            out.push('"');
        }
    }
    out.push('>');
    for c in n.children() {
        // Between the elements around a label there is only the drawing.
        let wanted = !way || (number.is_some() && c.is_element() && (c.tag_name().namespace() == Some(XHTML) || c.has_tag_name((SVG, "svg")))) || around.contains(&c.id());
        if wanted && !html(out, c, around, numbers, deep + 1) {
            return false;
        }
    }
    let _ = write!(out, "</{name}>");
    true
}

/// Whether text in HTML stands in it without a `switch` that offers something else. For what `settled` gave.
pub fn lacks_text(plain: &str) -> bool {
    let Ok(doc) = Document::parse(plain) else { return false };
    let alone = |n: &Node| n.has_attribute("data-text") && !n.ancestors().any(|a| a.has_tag_name((SVG, "switch")));
    doc.descendants().any(|n| n.has_tag_name((SVG, "foreignObject")) && alone(&n))
}

/// Writes the start of an element up to its bracket.
fn element(out: &mut String, n: Node, mut from: From, sheet: &Sheet, at: &HashMap<String, Vec<usize>>, view: [f32; 4], size: (f32, f32), group: bool) -> From {
    let name = n.tag_name().name();
    let top = n.parent().is_none_or(|p| p.is_root());
    // The rules for it, in the order in which the later ones win.
    let mut mine: Vec<usize> = vec![];
    let mut look = |k: &str| mine.extend(at.get(k).into_iter().flatten().copied().filter(|i| fits(&sheet.rules[*i].selector, n, 0)));
    if !sheet.rules.is_empty() {
        look("");
        look(name);
        n.attribute("id").into_iter().for_each(|i| look(&format!("#{i}")));
        let classes: HashSet<&str> = n.attribute("class").unwrap_or("").split_ascii_whitespace().collect();
        classes.into_iter().for_each(|c| look(&format!(".{c}")));
        mine.sort_unstable();
    }
    let own = Rc::new(n.attribute("style").map(|s| declarations(&without_comments(s))).unwrap_or_default());
    let layers: Vec<&Rc<Vec<(String, String, bool)>>> = mine.iter().map(|i| &sheet.rules[*i].values).chain([&own]).collect();
    let all = || [false, true].into_iter().flat_map(|i| layers.iter().flat_map(|l| l.iter()).filter(move |d| d.2 == i));
    from.names = variables(all().filter(|d| d.0.starts_with("--")).map(|d| (d.0.clone(), d.1.clone())).collect(), &from.names);

    let names = from.names.clone();
    // `Some(None)` is a value that turned out to be none only when its variables were put in.
    let plain = |prop: &str, v: &str| -> Option<Option<String>> {
        let v = if v.contains("var(") {
            match filled(v, &mut |n| names.get(n).cloned()) {
                Some(v) => v,
                None => return Some(None),
            }
        } else {
            v.to_string()
        };
        let v = in_the_light(&v);
        if COLORS.contains(&prop) {
            return paint(prop, &v).map(Some);
        }
        if prop == "filter" {
            return Some(Some(shadows(&v)));
        }
        (!v.trim().is_empty()).then_some(Some(v))
    };
    let mut values: Vec<(&str, Option<String>)> = vec![];
    let mut set = |prop, v| match values.iter_mut().find(|p| p.0 == prop) {
        Some(p) => p.1 = v,
        None => values.push((prop, v)),
    };
    for (prop, v, _) in all().filter(|d| !d.0.starts_with("--")) {
        let prop = prop.as_str();
        match prop {
            "background" => {
                // Only its colour.
                let Some(Some(v)) = plain("", v) else { continue };
                let color = split(&v, char::is_whitespace).into_iter().filter(|p| !p.is_empty()).find_map(|p| paint("background-color", p).filter(|c| c.starts_with(['#', 'r'])));
                if let Some(c) = color {
                    set("background-color", Some(c));
                }
            }
            "font" => {
                let Some(Some(v)) = plain("", v) else { continue };
                font(&v).into_iter().flatten().for_each(|(p, v)| set(p, Some(v)));
            }
            _ => {
                if let Some(v) = plain(prop, v) {
                    set(prop, v);
                }
            }
        }
    }
    let _ = &mut set;
    let mut take = |prop: &str| values.iter().position(|p| p.0 == prop).map(|i| values.remove(i)).and_then(|p| p.1);

    // Attributes: those that hold values of CSS are made plain as well, and some properties become attributes.
    let mut attributes: Vec<(&str, String)> = vec![];
    for a in n.attributes() {
        let key = match a.namespace() {
            None => a.name(),
            Some(XLINK) if a.name() == "href" => "xlink:href",
            Some(XML) if a.name() == "space" => "xml:space",
            _ => continue,
        };
        // What a drawing says it needs is no longer asked; every browser draws it.
        if matches!(key, "style" | "class" | "requiredFeatures") || key.starts_with("on") {
            continue;
        }
        let v = a.value();
        if COLORS.contains(&key) || v.contains("var(") || v.contains("light-dark(") {
            match plain(key, v) {
                Some(Some(v)) => attributes.push((key, v)),
                _ => continue,
            }
        } else {
            attributes.push((key, v.into()));
        }
    }
    let shape: &[&'static str] = match name {
        "rect" => &["x", "y", "width", "height", "rx", "ry"],
        "svg" | "image" | "foreignObject" => &["x", "y", "width", "height"],
        "circle" => &["cx", "cy", "r"],
        "ellipse" => &["cx", "cy", "rx", "ry"],
        "path" => &["d"],
        _ => &[],
    };
    // In a picture the size of the whole is that of its attributes.
    for prop in shape.iter().filter(|_| !top) {
        let Some(v) = take(prop) else { continue };
        let v = match *prop {
            "d" => v.trim().strip_prefix("path(").and_then(|v| v.strip_suffix(')')).map(|v| v.trim().trim_matches(['"', '\'']).to_string()),
            _ if v.trim().starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c)) => Some(v.trim().into()),
            _ => None,
        };
        if let Some(v) = v {
            attributes.retain(|a| a.0 != *prop);
            attributes.push((prop, v));
        }
    }

    // Transforms.
    let (moved, turned, sized_, css) = (take("translate"), take("rotate"), take("scale"), take("transform"));
    let (box_, point) = (take("transform-box"), take("transform-origin"));
    let given = attributes.iter().position(|a| a.0 == "transform");
    let old = given.and_then(|i| transform(&attributes[i].1, (0.0, 0.0)));
    let mut own_matrix = old.unwrap_or(Matrix::NONE);
    let near = matches!(box_.as_deref().map(str::trim), Some("fill-box" | "content-box" | "stroke-box" | "border-box"));
    if [&moved, &turned, &sized_, &css].iter().any(|v| v.is_some()) || near && given.is_some() {
        let whole = (view[0], view[1], view[2], view[3]);
        let get = |k: &str| attributes.iter().find(|a| a.0 == k).and_then(|a| sized(&a.1, 0.0, 16.0)).unwrap_or(0.0);
        let of = if near { own_box(n, &get).unwrap_or((0.0, 0.0, 0.0, 0.0)) } else { whole };
        let point = point.or_else(|| attributes.iter().find(|a| a.0 == "transform-origin").map(|a| a.1.clone()));
        let (x, y) = point.map_or((0.0, 0.0), |p| origin(p.trim(), if near { of } else { (0.0, 0.0, of.2, of.3) }));
        let inner = css.as_deref().map_or(Some(own_matrix), |v| transform(v, (of.2, of.3)));
        let one = |name: &str, v: &Option<String>| v.as_deref().filter(|v| v.trim() != "none").map_or(Some(Matrix::NONE), |v| transform(&format!("{name}({v})"), (of.2, of.3)));
        let every = [one("translate", &moved), one("rotate", &turned), one("scale", &sized_), inner];
        if let [Some(a), Some(b), Some(c), Some(d)] = every {
            own_matrix = Matrix::of(x, y).then(a).then(b).then(c).then(d).then(Matrix::of(-x, -y));
            attributes.retain(|a| a.0 != "transform" && a.0 != "transform-origin");
            if own_matrix != Matrix::NONE {
                let v = own_matrix.0.map(|v| v.to_string()).join(" ");
                attributes.push(("transform", format!("matrix({v})")));
            }
        }
    } else if let Some(p) = point {
        attributes.retain(|a| a.0 != "transform-origin");
        attributes.push(("transform-origin", p));
    }
    from.scale = from.scale.then(own_matrix);
    if top {
        // What is drawn on the screen as it says there is made larger or smaller by the view.
        let k = (size.0 / view[2]).min(size.1 / view[3]);
        from.scale = Matrix([k, 0.0, 0.0, k, 0.0, 0.0]);
    }

    // The letters.
    if let Some(v) = take("text-transform").filter(|v| v.trim() != "inherit") {
        from.case = v.trim().to_ascii_lowercase().into();
    }
    if let Some(v) = take("white-space") {
        from.keep = matches!(v.trim(), "pre" | "pre-wrap" | "break-spaces");
    }
    if from.keep && name == "text" && !attributes.iter().any(|a| a.0 == "xml:space") {
        attributes.push(("xml:space", "preserve".into()));
    }

    // Lines that keep their width however the drawing is scaled.
    let attribute = |k: &str| attributes.iter().find(|a| a.0 == k).map(|a| a.1.clone());
    let line = take("stroke-width").or_else(|| attribute("stroke-width"));
    if let Some(w) = line.as_deref().and_then(|v| sized(v, (size.0 * size.1).sqrt(), 16.0)) {
        from.line = w;
    }
    let dash = take("stroke-dasharray").or_else(|| attribute("stroke-dasharray"));
    if let Some(d) = &dash {
        from.dash = d.as_str().into();
    }
    let steady = take("vector-effect").or_else(|| attribute("vector-effect")).is_some_and(|v| v.trim() == "non-scaling-stroke");
    let k = from.scale.scale();
    let mut lines = vec![("stroke-width", line), ("stroke-dasharray", dash)];
    if steady && k > 0.0 && (k - 1.0).abs() > 1e-3 {
        let dash: Option<Vec<String>> = from.dash.split(|c: char| c == ',' || c.is_whitespace()).filter(|d| !d.is_empty()).map(|d| length(d).map(|d| (d / k).to_string())).collect();
        lines = vec![("stroke-width", Some((from.line / k).to_string())), ("stroke-dasharray", dash.filter(|d| !d.is_empty()).map(|d| d.join(" ")))];
    }
    attributes.retain(|a| !lines.iter().any(|l| l.0 == a.0 && l.1.is_some()) && a.0 != "vector-effect");
    values.extend(lines.into_iter().filter(|l| l.1.is_some()));

    // What HTML it held is drawn by shapes in a group.
    if group {
        attributes.retain(|a| !matches!(a.0, "x" | "y" | "width" | "height" | "requiredExtensions" | "overflow"));
        values.retain(|v| !v.0.starts_with("overflow"));
    }
    let _ = write!(out, "<{}", if group { "g" } else { name });
    // The engine leaves it out, and what is in it is not copied; only that there was text is kept.
    if !group && name == "foreignObject" && n.descendants().any(|t| t.is_text() && t.text().is_some_and(|t| !t.trim().is_empty())) {
        out.push_str(" data-text=\"\"");
    }
    if top {
        let _ = write!(out, " xmlns=\"{SVG}\" xmlns:xlink=\"{XLINK}\"");
    }
    let mut style = String::new();
    for (prop, v) in &values {
        match v {
            Some(v) => {
                let _ = write!(style, "{prop}:{};", v.trim());
            }
            // As if it were not set: what is handed on, or the usual value.
            None if matches!(*prop, "fill" | "stroke" | "color") => {
                let _ = write!(style, "{prop}:inherit;");
            }
            None => attributes.retain(|a| a.0 != *prop),
        }
    }
    for (k, v) in &attributes {
        let _ = write!(out, " {k}=\"");
        escaped(out, v);
        out.push('"');
    }
    if !style.is_empty() {
        out.push_str(" style=\"");
        escaped(out, &style);
        out.push('"');
    }
    from
}
