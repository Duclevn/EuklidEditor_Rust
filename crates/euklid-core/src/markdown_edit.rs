//! Editing aids for Markdown documents, as pure text functions.

use fancy_regex::Regex;
use std::sync::LazyLock;

macro_rules! re {
    ($p:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($p).unwrap());
        &*R
    }};
}

const LIST: &str = r"^(?<lead>[ \t]*(?:>[ \t]?)*[ \t]*)(?:(?<bullet>[-*+])|(?<number>\d{1,9})(?<delimiter>[.)]))(?<gap>[ \t]+)(?:\[(?<task>[ xX])\](?<taskgap>[ \t]+|$))?(?<rest>.*)$";

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Enter {
    /// Enter works as usual.
    None,
    /// Start the next line with this marker.
    Continue(String),
    /// The item or quote is empty: remove it.
    EndList,
}

fn is_rule(line: &str) -> bool {
    re!(r"^[ \t]{0,3}(?:(?:-[ \t]*){3,}|(?:\*[ \t]*){3,}|(?:_[ \t]*){3,})$").is_match(line).unwrap_or(false)
}
fn is_heading(line: &str) -> bool {
    re!(r"^[ ]{0,3}#{1,6}(?:[ \t]|$)").is_match(line).unwrap_or(false)
}

/// What Enter does with the caret at the end of `line`.
pub fn enter_at(line: &str, inside_fence: bool) -> Enter {
    if inside_fence || is_rule(line) || is_heading(line) {
        return Enter::None;
    }
    if let Ok(Some(m)) = re!(LIST).captures(line) {
        let g = |n: &str| m.name(n).map_or("", |x| x.as_str());
        if g("rest").trim().is_empty() {
            return Enter::EndList;
        }
        let mut marker = g("lead").to_string();
        if !g("bullet").is_empty() {
            marker += g("bullet");
        } else {
            marker += &(g("number").parse::<u64>().unwrap_or(0) + 1).to_string();
            marker += g("delimiter");
        }
        marker += g("gap");
        if m.name("task").is_some() {
            marker += "[ ]";
            marker += if g("taskgap").is_empty() { " " } else { g("taskgap") };
        }
        return Enter::Continue(marker);
    }
    if let Ok(Some(m)) = re!(r"^(?<lead>[ \t]*(?:>[ \t]?)+)(?<rest>.*)$").captures(line) {
        if m["rest"].trim().is_empty() {
            return Enter::EndList;
        }
        let mut marker = m["lead"].to_string();
        if !marker.ends_with([' ', '\t']) {
            marker.push(' ');
        }
        return Enter::Continue(marker);
    }
    Enter::None
}

/// Whether the end of `before` is inside an open code fence.
pub fn ends_inside_fence(before: &str) -> bool {
    let mut open: Option<(char, usize)> = None;
    for line in before.split('\n') {
        let t = line.trim_start_matches(' ');
        if line.len() - t.len() >= 4 {
            continue;
        }
        let Some(f) = t.chars().next().filter(|c| matches!(c, '`' | '~')) else { continue };
        let rest = t.trim_start_matches(f);
        let n = t.len() - rest.len();
        if n < 3 {
            continue;
        }
        match open {
            None if !(f == '`' && rest.contains('`')) => open = Some((f, n)),
            Some((c, len)) if f == c && n >= len && rest.trim().is_empty() => open = None,
            _ => {}
        }
    }
    open.is_some()
}

/// "[ ]" and "[x]" change places; another item becomes a task; any other line becomes "- [ ] line".
pub fn toggle_task(line: &str) -> String {
    if line.trim().is_empty() || is_heading(line) || is_rule(line) {
        return line.into();
    }
    if let Ok(Some(m)) = re!(r"^([ \t]*(?:>[ \t]?)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+)\[([ xX])\]((?:[ \t].*)?)$").captures(line) {
        return format!("{}{}{}", &m[1], if &m[2] == " " { "[x]" } else { "[ ]" }, &m[3]);
    }
    if let Ok(Some(m)) = re!(r"^([ \t]*(?:>[ \t]?)*[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]+)(.+)$").captures(line) {
        return format!("{}[ ] {}", &m[1], &m[2]);
    }
    let i = line.len() - line.trim_start_matches([' ', '\t']).len();
    format!("{}- [ ] {}", &line[..i], &line[i..])
}

/// Promotes (-1) or demotes (1) an ATX heading; other lines come back unchanged.
pub fn shift_heading(line: &str, delta: i32) -> String {
    if let Ok(Some(m)) = re!(r"^([ ]{0,3})(#{1,6})((?:[ \t].*)?)$").captures(line) {
        let level = m[2].len() as i32 + delta;
        if (1..=6).contains(&level) {
            return format!("{}{}{}", &m[1], "#".repeat(level as usize), &m[3]);
        }
    }
    line.into()
}

/// Width in terminal cells: East Asian wide characters and emoji take two, marks none.
pub fn display_width(text: &str) -> usize {
    text.chars().map(|c| unicode_width::UnicodeWidthChar::width(c).unwrap_or(0)).sum()
}

fn split_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let mut cells = vec![String::new()];
    let mut it = t.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                cells.last_mut().unwrap().push(c);
                cells.last_mut().unwrap().extend(it.next());
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut().unwrap().push(c),
        }
    }
    if t.starts_with('|') {
        cells.remove(0);
    }
    if t.ends_with('|') && !t.ends_with("\\|") && !cells.is_empty() {
        cells.pop();
    }
    cells.iter().map(|c| c.trim().to_string()).collect()
}

fn is_delimiter_row(line: &str) -> bool {
    line.contains('|') && re!(r"^[ \t]*\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$").is_match(line).unwrap_or(false)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Table {
    pub first: usize,
    pub last: usize,
    pub lines: Vec<String>,
}

/// Formats the pipe table that holds `line`. `Err` with an empty text when there is none there.
pub fn format_table(lines: &[String], line: usize) -> Result<Table, String> {
    let in_block = |i: usize| lines.get(i).is_some_and(|l| !l.trim().is_empty() && l.contains('|'));
    if !in_block(line) {
        return Err(String::new());
    }
    let mut first = line;
    while first > 0 && in_block(first - 1) {
        first -= 1;
    }
    let mut last = line;
    while in_block(last + 1) {
        last += 1;
    }
    let delimiter = (first + 1..=last).find(|&i| is_delimiter_row(&lines[i])).ok_or(String::new())?;
    if line + 1 < delimiter {
        return Err(String::new());
    }
    let header = split_row(&lines[delimiter - 1]);
    let marks = split_row(&lines[delimiter]);
    let n = header.len();
    if n == 0 || marks.len() != n {
        return Err(format!("The delimiter row has {} cells and the header {n}.", marks.len()));
    }
    let mut body = vec![];
    for (i, l) in lines.iter().enumerate().take(last + 1).skip(delimiter + 1) {
        let mut cells = split_row(l);
        if cells.len() > n {
            return Err(format!("Line {} has more cells than the header; formatting would drop them.", i + 1));
        }
        cells.resize(n, String::new());
        body.push(cells);
    }
    let align: Vec<(bool, bool)> = marks.iter().map(|m| (m.starts_with(':'), m.ends_with(':'))).collect();
    let mut widths = vec![3; n];
    for row in std::iter::once(&header).chain(&body) {
        for (w, c) in widths.iter_mut().zip(row) {
            *w = (*w).max(display_width(c));
        }
    }
    let h = &lines[delimiter - 1];
    let lead = &h[..h.len() - h.trim_start_matches([' ', '\t']).len()];
    let row = |cells: &Vec<String>| {
        let mut out = format!("{lead}|");
        for (i, c) in cells.iter().enumerate() {
            let pad = widths[i] - display_width(c);
            let before = match align[i] {
                (false, true) => pad,
                (true, true) => pad / 2,
                _ => 0,
            };
            out += &format!(" {}{c}{} |", " ".repeat(before), " ".repeat(pad - before));
        }
        out
    };
    let mut rule = format!("{lead}|");
    for (w, (l, r)) in widths.iter().zip(&align) {
        let dashes = "-".repeat(w - *l as usize - *r as usize);
        rule += &format!(" {}{dashes}{} |", if *l { ":" } else { "" }, if *r { ":" } else { "" });
    }
    let mut out = vec![row(&header), rule];
    out.extend(body.iter().map(row));
    Ok(Table { first: delimiter - 1, last, lines: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter() {
        let go = |l: &str| enter_at(l, false);
        assert_eq!(go("- a"), Enter::Continue("- ".into()));
        assert_eq!(go("  9. a"), Enter::Continue("  10. ".into()));
        assert_eq!(go("1) a"), Enter::Continue("2) ".into()));
        assert_eq!(go("- [x] done"), Enter::Continue("- [ ] ".into()));
        assert_eq!(go("- [ ] "), Enter::EndList);
        assert_eq!(go("- "), Enter::EndList);
        assert_eq!(go("> q"), Enter::Continue("> ".into()));
        assert_eq!(go(">> q"), Enter::Continue(">> ".into()));
        assert_eq!(go("> - a"), Enter::Continue("> - ".into()));
        assert_eq!(go("> "), Enter::EndList);
        for l in ["---", "* * *", "# h", "text", ""] {
            assert_eq!(go(l), Enter::None, "{l}");
        }
        assert_eq!(enter_at("- a", true), Enter::None);
    }

    #[test]
    fn fences() {
        assert!(ends_inside_fence("```js\ncode\n"));
        assert!(!ends_inside_fence("```js\ncode\n```\n"));
        assert!(ends_inside_fence("````\n```\n"));
        assert!(!ends_inside_fence("``` a`b\n"));
        assert!(!ends_inside_fence("    ```\n"));
    }

    #[test]
    fn tasks_and_headings() {
        assert_eq!(toggle_task("- [ ] a"), "- [x] a");
        assert_eq!(toggle_task("- [X] a"), "- [ ] a");
        assert_eq!(toggle_task("* a"), "* [ ] a");
        assert_eq!(toggle_task("  a"), "  - [ ] a");
        assert_eq!(toggle_task("# a"), "# a");
        assert_eq!(shift_heading("## T", -1), "# T");
        assert_eq!(shift_heading("# T", -1), "# T");
        assert_eq!(shift_heading("###### T", 1), "###### T");
        assert_eq!(shift_heading("#x", 1), "#x");
    }

    #[test]
    fn tables() {
        let v = |s: &str| s.lines().map(String::from).collect::<Vec<_>>();
        let t = format_table(&v("|a|b|c|\n|---|:-:|--:|\n|việt|1|22222|\n|x|"), 2).unwrap();
        assert_eq!(t.lines, v("| a    |  b  |     c |\n| ---- | :-: | ----: |\n| việt |  1  | 22222 |\n| x    |     |       |"));
        assert_eq!((t.first, t.last), (0, 3));
        assert_eq!(format_table(&v("text"), 0), Err(String::new()));
        assert!(format_table(&v("|a|\n|-|\n|1|2|"), 0).unwrap_err().contains("Line 3"));
        // Formatting twice changes nothing.
        assert_eq!(format_table(&t.lines, 0).unwrap().lines, t.lines);
        assert_eq!(display_width("漢字a\u{301}"), 5);
    }
}
