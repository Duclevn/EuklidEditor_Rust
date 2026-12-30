//! What is in a form on an HTML page: what each field shows, and its size as Chromium has it. The painter draws the parts that
//! are no words (`vendor/blitz-paint/src/render/form_controls.rs`); it knows a field that the page has not styled by the colours
//! that the sheet here gives it.
use blitz_dom::{local_name, ns, Attribute, BaseDocument, NodeId, QualName};
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// How wide a letter is on average, and the widest one, in parts of the size: a field is as wide as twenty letters.
fn letters_of_a_field() -> (f64, f64) {
    static SIZE: LazyLock<Option<(f64, f64)>> = LazyLock::new(|| {
        use skrifa::raw::{FontRef, TableProvider};
        let mut c = crate::site::fonts();
        let family = c.collection.family_by_name("Arial")?;
        let font = family.default_font()?;
        let data = font.load(Some(&mut c.source_cache))?;
        let f = FontRef::from_index(data.data(), font.index()).ok()?;
        let head = f.head().ok()?;
        let em = f64::from(head.units_per_em());
        let wide = f64::from(head.x_max()) - f64::from(head.x_min());
        Some((f64::from(f.os2().ok()?.x_avg_char_width()) / em, wide / em))
    });
    SIZE.unwrap_or((0.6, 1.85))
}

/// A `legend` stands across the top line of its `fieldset`: it starts where the box does, and the padding comes below it.
/// `true` when something moved.
pub(crate) fn titles(d: &mut BaseDocument) -> bool {
    let mut open = vec![d.root_element().id];
    let (mut found, mut rows, mut hidden) = (vec![], vec![], vec![]);
    while let Some(id) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        open.extend(n.children.iter());
        let Some(e) = n.element_data().filter(|e| &*e.name.local == "fieldset") else { continue };
        if !e.attrs().iter().any(|a| &*a.name.local == "class" && a.value.starts_with("euklid-titled")) {
            continue;
        }
        let mut parts = n.children.iter().filter(|c| d.get_node(**c).is_some_and(|c| c.element_data().is_some()));
        let (Some(title), Some(room)) = (parts.next(), parts.next()) else { continue };
        let Some(t) = d.get_node(*title) else { continue };
        let (own, b) = (t.final_layout(), n.final_layout());
        let (line, inside) = (b.border.top, b.padding.top);
        if own.size.height == 0.0 {
            continue;
        }
        // Among boxes in a row it takes no place, so there it stands above them.
        let flows = |s: &str| !s.contains("Flex") && !s.contains("Grid");
        if !n.primary_styles().is_none_or(|s| flows(&format!("{:?}", blitz_dom::CopyStyleGetters::clone_display(&**s).inside()))) {
            let whole = e.attrs().iter().find(|a| &*a.name.local == "style").map(|a| a.value.to_string()).unwrap_or_default();
            if !whole.contains("padding-top: ") {
                rows.push((id, format!("{whole};position: relative; padding-top: {}px !important", inside + (own.size.height - line).max(0.0))));
                found.push((*title, *room, format!("position: absolute; top: {}px; margin: 0", -line), 0.0));
                hidden.push(*room);
            }
            continue;
        }
        let above = ((line - own.size.height) / 2.0).max(0.0);
        let below = inside + (line - own.size.height - above).max(0.0);
        let old = t.element_data().and_then(|e| e.attrs().iter().find(|a| &*a.name.local == "style").map(|a| a.value.to_string())).unwrap_or_default();
        let new = format!("margin-top: {}px !important; margin-bottom: 0 !important", above - line - inside);
        if !old.ends_with(&new) {
            found.push((*title, *room, format!("{old};{new}"), below));
        }
    }
    let moved = !found.is_empty();
    let mut m = d.mutate();
    let style = || QualName::new(None, ns!(), local_name!("style"));
    for (title, room, own, below) in found {
        m.set_attribute(title, style(), &own);
        m.set_attribute(room, style(), &format!("height: {below}px"));
    }
    for room in hidden {
        m.set_attribute(room, style(), "display: none");
    }
    for (whole, own) in rows {
        m.set_attribute(whole, style(), &own);
    }
    moved
}

/// The numbers that attributes of this name have in the page.
fn numbers(html: &str, name: &str) -> BTreeSet<u32> {
    let mut found = BTreeSet::new();
    for (i, _) in html.match_indices(name).take(20_000) {
        let rest = html[i + name.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let digits = rest.trim_start().trim_start_matches(['"', '\'']);
        let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
        found.extend(digits[..end].parse::<u32>().ok().filter(|n| (1..=1000).contains(n)));
    }
    found
}

pub(crate) fn sheet(html: &str) -> String {
    let (usual, widest) = letters_of_a_field();
    let wide = |n: u32| (f64::from(n - 1) * (usual * 13.333).round() + (widest * 13.333).round()).ceil() / 13.333;
    let mut s = format!(
        "input, button, select, textarea {{ font: 13.333px Arial, sans-serif; margin: 0; color: black; border-radius: 0; appearance: auto; align-content: center; text-align: start; }}
        input {{ width: auto; padding: 1px 2px; border: 2px inset rgb(118, 118, 119); background-color: rgb(255, 255, 254); white-space: pre; overflow: clip; }}
        textarea {{ font-family: monospace; display: inline-block; padding: 2px; border: 1px solid #767676; border-radius: 2px; background: white; white-space: pre-wrap; overflow-wrap: break-word; overflow: hidden; align-content: normal; }}
        button, input:is([type=submit i], [type=reset i], [type=button i], [type=color i]) {{ box-sizing: border-box; width: auto; padding: 1px 6px; border: 2px outset rgb(0, 0, 1); border-radius: 0; background-color: rgb(239, 239, 240); text-align: center; }}
        input:is([type=checkbox i], [type=radio i], [type=range i], [type=file i], [type=image i]) {{ border: none; padding: 0; background: none; width: auto; }}
        input:is([type=checkbox i], [type=radio i]) {{ box-sizing: border-box; width: 13px; height: 13px; margin: 3px 3px 3px 4px; border-radius: 0; }} input[type=radio i] {{ margin: 3px 3px 0 5px; }}
        input[type=range i] {{ width: 129px; height: 16px; margin: 2px; }} input[type=color i] {{ width: 50px; height: 27px; padding: 1px 2px; }}
        input:is([type=date i], [type=month i], [type=week i], [type=time i], [type=datetime-local i]) {{ font-family: monospace; width: auto; padding: 0 0 0 1px; }}
        select {{ display: inline-block; box-sizing: border-box; border: 1px solid #767676; border-radius: 2px; background-color: white; padding: 0; white-space: pre; }} select[multiple], select[size]:not([size='1'], [size='0']) {{ vertical-align: text-bottom; }}
        input[disabled] {{ color: #545454; }} button[disabled], input:is([type=submit i], [type=reset i], [type=button i])[disabled], select[disabled] {{ color: rgba(16, 16, 16, 0.3); }} select[disabled] {{ border-color: #d1d1d1; }}
        .euklid-line, .euklid-lines, .euklid-wide, .euklid-sheet {{ display: block; }} .euklid-lines {{ height: 0; }} .euklid-wide {{ height: 0; width: {:.4}em; }} .euklid-sheet {{ width: calc(20ch + 15px); height: 2.25em; }}
        .euklid-hint {{ color: #757575; }} .euklid-room {{ display: inline-block; width: 38px; height: 17px; vertical-align: middle; }}
        .euklid-pick {{ display: inline-block; border: 1px solid #767676; border-radius: 3px; background: #efefef; color: black; padding: 2px 7px; }}
        .euklid-choice {{ display: inline-block; padding: 1px 17px 1px 4px; }} .euklid-widest {{ display: block; height: 0; overflow: hidden; visibility: hidden; }}
        .euklid-rows {{ display: block; }} .euklid-rows > span {{ display: block; padding: 0 2px 1px; min-height: 1.2em; }} .euklid-chosen {{ background: #cecece; }}
        fieldset {{ border-color: rgb(239, 239, 239); }} .euklid-titled > legend {{ width: fit-content; }} legend[align=center i] {{ margin-inline: auto; }} legend[align=right i] {{ margin-inline-start: auto; }} \n",
        wide(20)
    );
    for n in numbers(html, "size") {
        s.push_str(&format!("input[size='{n}'] > .euklid-wide {{ width: {:.4}em; }}", wide(n)));
    }
    for n in numbers(html, "cols") {
        s.push_str(&format!("textarea[cols='{n}'] > .euklid-sheet {{ width: calc({n}ch + 15px); }}"));
    }
    for n in numbers(html, "rows") {
        s.push_str(&format!("textarea[rows='{n}'] > .euklid-sheet {{ height: {:.4}em; }}", f64::from(n) * 1.125));
    }
    s
}

/// A part of what a field shows.
enum Part {
    Text(String),
    Span(&'static str, Vec<Part>),
}
use Part::{Span, Text};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A date or time as Chromium writes it in English, or the places for one.
fn moment(kind: &str, value: &str) -> String {
    let number = |s: &str| s.parse::<u32>().ok();
    let day = |v: &str| {
        let mut p = v.splitn(3, '-');
        let (y, m, d) = (p.next()?, p.next()?, p.next()?);
        (number(y)? > 0 && (1..=12).contains(&number(m)?) && (1..=31).contains(&number(d)?)).then(|| format!("{m}/{d}/{y}"))
    };
    let clock = |v: &str| {
        let mut p = v.split(':');
        let (h, m) = (number(p.next()?)?, number(p.next()?)?);
        (h < 24 && m < 60).then(|| format!("{:02}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }))
    };
    let shown = match kind {
        "date" => day(value),
        "time" => clock(value),
        "datetime-local" => value.split_once(['T', ' ']).and_then(|(d, t)| Some(format!("{}, {}", day(d)?, clock(t)?))),
        "month" => value.split_once('-').and_then(|(y, m)| Some(format!("{} {}", MONTHS.get(number(m)?.checked_sub(1)? as usize)?, number(y)?))),
        _ => value.split_once("-W").and_then(|(y, w)| Some(format!("Week {:02}, {}", number(w)?, number(y)?))),
    };
    shown.unwrap_or_else(|| {
        match kind {
            "date" => "mm/dd/yyyy",
            "time" => "--:-- --",
            "datetime-local" => "mm/dd/yyyy, --:-- --",
            "month" => "--------- ----",
            _ => "Week --, ----",
        }
        .into()
    })
}

struct Choice {
    text: String,
    chosen: bool,
}

fn choices(d: &BaseDocument, list: NodeId) -> Vec<Choice> {
    let mut open = vec![(list, false)];
    let mut all = vec![];
    while let Some((id, inside)) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        let mut inside = inside;
        if let Some(e) = n.element_data() {
            let of = |k: &str| e.attrs().iter().find(|a| &*a.name.local == k).map(|a| a.value.to_string());
            match &*e.name.local {
                "option" => {
                    let words = of("label").filter(|l| !l.is_empty()).unwrap_or_else(|| n.text_content());
                    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
                    all.push(Choice { text: format!("{}{words}", if inside { "    " } else { "" }), chosen: of("selected").is_some() });
                    continue;
                }
                "optgroup" => {
                    all.push(Choice { text: format!("\0{}", of("label").unwrap_or_default()), chosen: false });
                    inside = true;
                }
                _ => {}
            }
        }
        open.extend(n.children.iter().rev().map(|c| (*c, inside)));
        if all.len() > 5000 {
            break;
        }
    }
    all
}

/// Puts into each field what it shows.
pub(crate) fn fill(d: &mut BaseDocument) {
    let mut open = vec![d.root_element().id];
    let mut found: Vec<(NodeId, Vec<Part>)> = vec![];
    let mut titled = vec![];
    while let Some(id) = open.pop() {
        let Some(n) = d.get_node(id) else { continue };
        let Some(e) = n.element_data() else { continue };
        let of = |k: &str| e.attrs().iter().find(|a| &*a.name.local == k).map(|a| a.value.to_string());
        let hint = || match of("placeholder").filter(|h| !h.is_empty()) {
            Some(h) => Span("euklid-hint", vec![Text(h)]),
            // So that the field has a line.
            None => Text("\u{200b}".into()),
        };
        match &*e.name.local {
            "input" => {
                let kind = of("type").unwrap_or_default().trim().to_ascii_lowercase();
                let one_line = |s: String| s.chars().filter(|c| !matches!(c, '\n' | '\r')).take(5000).collect::<String>();
                let value = one_line(of("value").unwrap_or_default());
                let shown = match kind.as_str() {
                    "submit" | "reset" | "button" => {
                        if !n.children.is_empty() {
                            continue;
                        }
                        let word = match (kind.as_str(), of("value")) {
                            (_, Some(v)) => v,
                            ("submit", _) => "Submit".into(),
                            ("reset", _) => "Reset".into(),
                            _ => String::new(),
                        };
                        vec![Text(if word.is_empty() { "\u{200b}".into() } else { word })]
                    }
                    "checkbox" | "radio" | "hidden" | "range" | "color" | "image" => continue,
                    "file" => {
                        let word = if of("multiple").is_some() { "Choose Files" } else { "Choose File" };
                        vec![Span("euklid-pick", vec![Text(word.into())]), Text(" No file chosen".into())]
                    }
                    "date" | "time" | "month" | "week" | "datetime-local" => vec![Text(moment(&kind, &value)), Span("euklid-room", vec![])],
                    kind => {
                        let words = match kind {
                            _ if value.is_empty() => hint(),
                            "password" => Text("•".repeat(value.chars().count())),
                            _ => Text(value),
                        };
                        // The second one makes the field as wide as it is by itself.
                        vec![Span("euklid-line", vec![words]), Span("euklid-wide", vec![])]
                    }
                };
                found.push((id, shown));
            }
            "textarea" => {
                let words = n.text_content();
                let words = words.strip_prefix('\n').unwrap_or(&words).to_string();
                let words = if words.is_empty() { hint() } else { Text(words) };
                found.push((id, vec![Span("euklid-lines", vec![words]), Span("euklid-sheet", vec![])]));
            }
            "select" => {
                let all = choices(d, id);
                let lines = of("size").and_then(|s| s.trim().parse::<usize>().ok()).filter(|n| *n > 0).unwrap_or(if of("multiple").is_some() { 4 } else { 1 });
                let plain = |c: &Choice| c.text.trim_start_matches('\0').to_string();
                let shown = if lines > 1 || of("multiple").is_some() {
                    let mut rows: Vec<_> = all.iter().take(lines.min(200)).map(|c| Span(if c.chosen { "euklid-chosen" } else { "" }, vec![Text(plain(c))])).collect();
                    while rows.len() < lines.min(200) {
                        rows.push(Span("", vec![Text("\u{200b}".into())]));
                    }
                    vec![Span("euklid-rows", rows)]
                } else {
                    let real = || all.iter().filter(|c| !c.text.starts_with('\0'));
                    let one = real().rfind(|c| c.chosen).or(real().next()).map_or(String::new(), |c| c.text.trim().to_string());
                    let widest = all.iter().map(plain).max_by_key(|c| c.chars().count()).unwrap_or_default();
                    let one = if one.is_empty() { "\u{200b}".into() } else { one };
                    vec![Span("euklid-choice", vec![Text(one), Span("euklid-widest", vec![Text(widest)])])]
                };
                found.push((id, shown));
            }
            name => {
                let first = || n.children.iter().filter_map(|c| d.get_node(*c)).find(|c| c.element_data().is_some());
                if let Some(title) = first().filter(|f| name == "fieldset" && f.element_data().is_some_and(|f| &*f.name.local == "legend")) {
                    titled.push((id, of("class").unwrap_or_default(), title.id));
                }
                open.extend(n.children.iter().rev());
            }
        }
    }
    let mut m = d.mutate();
    let class = || QualName::new(None, ns!(), local_name!("class"));
    for (id, own, title) in titled {
        m.set_attribute(id, class(), format!("euklid-titled {own}").trim());
        // What the padding of the box is above everything else; `titles` says how much.
        let room = m.create_element(QualName::new(None, ns!(html), local_name!("div")), vec![]);
        m.insert_nodes_after(title, &[room]);
    }
    for (id, parts) in found {
        m.remove_and_drop_all_children(id);
        // From the outside in: each place with what goes there.
        let mut todo = vec![(id, parts)];
        while let Some((place, parts)) = todo.pop() {
            for p in parts {
                match p {
                    Text(t) => {
                        let t = m.create_text_node(&t);
                        m.append_children(place, &[t]);
                    }
                    Span(kind, inner) => {
                        let span = m.create_element(QualName::new(None, ns!(html), local_name!("span")), vec![Attribute { name: class(), value: kind.into() }]);
                        m.append_children(place, &[span]);
                        todo.push((span, inner));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments() {
        for (kind, value, shown) in [
            ("date", "2026-12-30", "12/30/2026"),
            ("date", "", "mm/dd/yyyy"),
            ("date", "2026-13-30", "mm/dd/yyyy"),
            ("time", "00:05", "12:05 AM"),
            ("time", "15:30:10", "03:30 PM"),
            ("time", "25:00", "--:-- --"),
            ("datetime-local", "2026-01-02T12:00", "01/02/2026, 12:00 PM"),
            ("month", "2026-09", "September 2026"),
            ("month", "2026-00", "--------- ----"),
            ("week", "2026-W07", "Week 07, 2026"),
        ] {
            assert_eq!(moment(kind, value), shown, "{kind} {value}");
        }
    }

    #[test]
    fn numbers_of_attributes() {
        let n = |s: &str| numbers(s, "size").into_iter().collect::<Vec<_>>();
        assert_eq!(n("<input size=5><input size = '40'><font size=\"+1\"><p style='font-size:12px'><input size=99999>"), [5, 40]);
    }
}
