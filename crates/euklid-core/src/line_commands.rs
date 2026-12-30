//! Line-oriented editing commands over a read-only view of a document. A command returns its
//! edits against the original text (ascending, not overlapping) and the selections to have after.

use crate::languages::Comment;
use std::collections::HashSet;

/// A document as the commands see it: UTF-8, addressed by byte offsets.
pub trait TextView {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// At least 1: an empty document has one empty line.
    fn line_count(&self) -> usize;
    fn line_at(&self, pos: usize) -> usize;
    fn line_start(&self, line: usize) -> usize;
    /// The position before the line break.
    fn line_end(&self, line: usize) -> usize;
    fn text(&self, from: usize, to: usize) -> String;
}

/// A document held in one string; for tests and small helpers.
pub struct StrView {
    text: String,
    starts: Vec<usize>,
}

impl StrView {
    pub fn new(text: &str) -> Self {
        let b = text.as_bytes();
        let mut starts = vec![0];
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'\r' => {
                    if b.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                    starts.push(i + 1);
                }
                b'\n' => starts.push(i + 1),
                _ => {}
            }
            i += 1;
        }
        Self { text: text.into(), starts }
    }
}

impl TextView for StrView {
    fn len(&self) -> usize {
        self.text.len()
    }
    fn line_count(&self) -> usize {
        self.starts.len()
    }
    fn line_at(&self, pos: usize) -> usize {
        self.starts.partition_point(|&s| s <= pos) - 1
    }
    fn line_start(&self, line: usize) -> usize {
        self.starts[line]
    }
    fn line_end(&self, line: usize) -> usize {
        let mut e = self.starts.get(line + 1).copied().unwrap_or(self.text.len());
        let s = self.starts[line];
        let b = self.text.as_bytes();
        if e > s && b[e - 1] == b'\n' {
            e -= 1;
        }
        if e > s && b[e - 1] == b'\r' {
            e -= 1;
        }
        e
    }
    fn text(&self, from: usize, to: usize) -> String {
        self.text[from..to].into()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Selection {
    pub anchor: usize,
    pub caret: usize,
}

impl Selection {
    pub fn caret(p: usize) -> Self {
        Self { anchor: p, caret: p }
    }
    pub fn new(anchor: usize, caret: usize) -> Self {
        Self { anchor, caret }
    }
    pub fn start(&self) -> usize {
        self.anchor.min(self.caret)
    }
    pub fn end(&self) -> usize {
        self.anchor.max(self.caret)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.caret
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    pub position: usize,
    pub removed: usize,
    pub inserted: String,
}

impl Edit {
    pub fn new(position: usize, removed: usize, inserted: impl Into<String>) -> Self {
        Self { position, removed, inserted: inserted.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub edits: Vec<Edit>,
    pub selections: Vec<Selection>,
    pub main: usize,
}

struct Block {
    first: usize,
    last: usize,
    selections: Vec<usize>,
}

fn next_start(v: &dyn TextView, line: usize) -> usize {
    if line + 1 < v.line_count() { v.line_start(line + 1) } else { v.len() }
}
fn line_text(v: &dyn TextView, line: usize) -> String {
    v.text(v.line_start(line), v.line_end(line))
}
fn break_after(v: &dyn TextView, line: usize) -> String {
    v.text(v.line_end(line), next_start(v, line))
}
fn leading(t: &str) -> usize {
    t.len() - t.trim_start_matches([' ', '\t']).len()
}
fn blank(t: &str) -> bool {
    leading(t) == t.len()
}

/// The lines each selection touches, merged when they overlap or are adjacent. A selection
/// ending at the start of a later line does not include that line.
fn line_blocks(v: &dyn TextView, sels: &[Selection]) -> Vec<Block> {
    let mut blocks: Vec<Block> = sels
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (a, b) = (s.start(), s.end());
            let first = v.line_at(a);
            let mut last = v.line_at(b);
            if b > a && last > first && b == v.line_start(last) {
                last -= 1;
            }
            Block { first, last, selections: vec![i] }
        })
        .collect();
    blocks.sort_by_key(|b| b.first);
    let mut merged: Vec<Block> = vec![];
    for b in blocks {
        match merged.last_mut() {
            Some(m) if b.first <= m.last + 1 => {
                m.last = m.last.max(b.last);
                m.selections.extend(b.selections);
            }
            _ => merged.push(b),
        }
    }
    merged
}

fn unchanged(sels: &[Selection], main: usize) -> Outcome {
    Outcome { edits: vec![], selections: sels.to_vec(), main }
}

/// Maps a position through ascending edits. An insertion at the position moves it past the new
/// text unless `stay` is set.
pub fn map_position(pos: usize, edits: &[Edit], stay: bool) -> usize {
    let mut delta = 0isize;
    for e in edits {
        let end = e.position + e.removed;
        if e.removed == 0 {
            if pos > e.position || (pos == e.position && !stay) {
                delta += e.inserted.len() as isize;
            } else {
                break;
            }
        } else if pos >= end {
            delta += e.inserted.len() as isize - e.removed as isize;
        } else if pos > e.position {
            return (e.position as isize + delta) as usize;
        } else {
            break;
        }
    }
    (pos as isize + delta) as usize
}

fn map_selections(mut edits: Vec<Edit>, sels: &[Selection], main: usize) -> Outcome {
    edits.sort_by_key(|e| e.position);
    let selections = sels
        .iter()
        .map(|s| {
            if s.is_empty() {
                Selection::caret(map_position(s.caret, &edits, false))
            } else {
                let (a, b) = (map_position(s.start(), &edits, true), map_position(s.end(), &edits, false));
                if s.anchor < s.caret { Selection::new(a, b) } else { Selection::new(b, a) }
            }
        })
        .collect();
    Outcome { edits, selections, main }
}

fn shift(p: usize, d: isize) -> usize {
    (p as isize + d) as usize
}

pub fn move_lines(v: &dyn TextView, sels: &[Selection], main: usize, down: bool) -> Outcome {
    let blocks = line_blocks(v, sels);
    let count = v.line_count();
    if blocks.is_empty() || if down { blocks.last().unwrap().last >= count - 1 } else { blocks[0].first == 0 } {
        return unchanged(sels, main);
    }
    let mut r = unchanged(sels, main);
    for b in &blocks {
        let start = v.line_start(b.first);
        let moved;
        // A selection that ends where the next line starts has no such place below the last line.
        let mut most = v.len();
        if down {
            let below = b.last + 1;
            let mut line = v.text(v.line_start(below), next_start(v, below));
            let removed = v.line_start(below) - start + line.len();
            let mut block = v.text(start, v.line_start(below));
            if below == count - 1 {
                let br = break_after(v, b.last);
                line.push_str(&br);
                block.truncate(block.len() - br.len());
            }
            moved = line.len() as isize;
            most = start + removed;
            r.edits.push(Edit::new(start, removed, line + &block));
        } else {
            let above = v.line_start(b.first - 1);
            let mut line = v.text(above, start);
            let mut block = v.text(start, next_start(v, b.last));
            let removed = line.len() + block.len();
            if b.last == count - 1 {
                let br = break_after(v, b.first - 1);
                block.push_str(&br);
                line.truncate(line.len() - br.len());
            }
            moved = -((start - above) as isize);
            r.edits.push(Edit::new(above, removed, block + &line));
        }
        for &i in &b.selections {
            r.selections[i].anchor = shift(r.selections[i].anchor, moved).min(most);
            r.selections[i].caret = shift(r.selections[i].caret, moved).min(most);
        }
    }
    r
}

pub fn copy_lines(v: &dyn TextView, sels: &[Selection], main: usize, down: bool, eol: &str) -> Outcome {
    let count = v.line_count();
    let mut r = unchanged(sels, main);
    let mut above = 0;
    for b in line_blocks(v, sels) {
        let start = v.line_start(b.first);
        let end = next_start(v, b.last);
        let text = v.text(start, end);
        let last = b.last == count - 1;
        let e = match (down, last) {
            (true, true) => Edit::new(end, 0, format!("{eol}{text}")),
            (true, false) => Edit::new(end, 0, text),
            (false, true) => Edit::new(start, 0, format!("{text}{eol}")),
            (false, false) => Edit::new(start, 0, text),
        };
        let own = if down { e.inserted.len() } else { 0 };
        for &i in &b.selections {
            r.selections[i].anchor += above + own;
            r.selections[i].caret += above + own;
        }
        above += e.inserted.len();
        r.edits.push(e);
    }
    r
}

pub fn delete_lines(v: &dyn TextView, sels: &[Selection], main: usize) -> Outcome {
    let blocks = line_blocks(v, sels);
    let count = v.line_count();
    let mut r = Outcome::default();
    let mut gone = 0usize;
    for b in &blocks {
        let at = sels[b.selections[0]].caret;
        let line = v.line_at(at);
        let column = v.text(v.line_start(line), at).chars().count();
        let (from, to, target) = if b.last + 1 < count {
            let f = v.line_start(b.first);
            (f, v.line_start(b.last + 1), Some((b.last + 1, f)))
        } else if b.first > 0 {
            let t = b.first - 1;
            (v.line_end(t), v.len(), Some((t, v.line_start(t))))
        } else {
            (0, v.len(), None)
        };
        r.edits.push(Edit::new(from, to - from, ""));
        let mut caret = target.map_or(0, |t| t.1) - gone;
        if let Some((t, _)) = target {
            let text = line_text(v, t);
            caret += text.char_indices().nth(column).map_or(text.len(), |c| c.0);
        }
        r.selections.push(Selection::caret(caret));
        gone += to - from;
    }
    r.main = blocks.iter().position(|b| b.selections.contains(&main)).unwrap_or(0);
    r
}

pub fn insert_line(v: &dyn TextView, sels: &[Selection], main: usize, above: bool, eol: &str) -> Outcome {
    let mut lines: Vec<usize> = sels.iter().map(|s| v.line_at(s.caret)).collect();
    lines.sort();
    lines.dedup();
    let mut r = Outcome::default();
    let mut delta = 0;
    for &line in &lines {
        let text = line_text(v, line);
        let indent = &text[..leading(&text)];
        let (e, caret) = if above {
            let e = Edit::new(v.line_start(line), 0, format!("{indent}{eol}"));
            let c = e.position + delta + indent.len();
            (e, c)
        } else {
            let e = Edit::new(v.line_end(line), 0, format!("{eol}{indent}"));
            let c = e.position + delta + e.inserted.len();
            (e, c)
        };
        delta += e.inserted.len();
        r.edits.push(e);
        r.selections.push(Selection::caret(caret));
    }
    let main_line = v.line_at(sels.get(main).copied().unwrap_or_default().caret);
    r.main = lines.iter().position(|&l| l == main_line).unwrap_or(0);
    r
}

pub fn expand_line_selection(v: &dyn TextView, sels: &[Selection], main: usize) -> Outcome {
    let mut ranges: Vec<(usize, usize, bool)> = vec![];
    for (i, s) in sels.iter().enumerate() {
        let (a, b) = (s.start(), s.end());
        let first = v.line_at(a);
        let mut last = v.line_at(b);
        let whole = b > a && a == v.line_start(first) && (b == v.len() || (last > first && b == v.line_start(last)));
        if whole {
            ranges.push((a, if b == v.len() { b } else { next_start(v, last) }, i == main));
        } else {
            if b > a && last > first && b == v.line_start(last) {
                last -= 1;
            }
            ranges.push((v.line_start(first), next_start(v, last), i == main));
        }
    }
    ranges.sort();
    let mut r = Outcome::default();
    for (a, b, m) in ranges {
        match r.selections.last_mut() {
            Some(l) if a < l.caret => l.caret = l.caret.max(b),
            _ => r.selections.push(Selection::new(a, b)),
        }
        if m {
            r.main = r.selections.len() - 1;
        }
    }
    r
}

pub fn toggle_comment(v: &dyn TextView, sels: &[Selection], main: usize, c: &Comment) -> Outcome {
    let blocks = line_blocks(v, sels);
    if blocks.is_empty() || c.is_empty() {
        return unchanged(sels, main);
    }
    if !c.line.is_empty() { toggle_line(v, &blocks, sels, main, c.line) } else { toggle_block(v, &blocks, sels, main, c.block_start, c.block_end) }
}

fn toggle_line(v: &dyn TextView, blocks: &[Block], sels: &[Selection], main: usize, token: &str) -> Outcome {
    let mut any = false;
    let mut all = true;
    for b in blocks {
        for l in b.first..=b.last {
            let t = line_text(v, l);
            if !blank(&t) {
                any = true;
                all &= t[leading(&t)..].starts_with(token);
            }
        }
    }
    let mut edits = vec![];
    if any && all {
        for b in blocks {
            for l in b.first..=b.last {
                let t = line_text(v, l);
                if blank(&t) {
                    continue;
                }
                let i = leading(&t);
                let space = t[i + token.len()..].starts_with(' ') as usize;
                edits.push(Edit::new(v.line_start(l) + i, token.len() + space, ""));
            }
        }
        return map_selections(edits, sels, main);
    }
    let prefix = format!("{token} ");
    for b in blocks {
        let min = (b.first..=b.last).map(|l| line_text(v, l)).filter(|t| !blank(t)).map(|t| leading(&t)).min();
        for l in b.first..=b.last {
            let t = line_text(v, l);
            match min {
                Some(m) if !blank(&t) => edits.push(Edit::new(v.line_start(l) + m, 0, prefix.clone())),
                Some(_) => {}
                // Only blank lines: comment them where the caret would type.
                None => edits.push(Edit::new(v.line_start(l) + t.len(), 0, prefix.clone())),
            }
        }
    }
    map_selections(edits, sels, main)
}

fn toggle_block(v: &dyn TextView, blocks: &[Block], sels: &[Selection], main: usize, open: &str, close: &str) -> Outcome {
    let ws = [' ', '\t', '\r', '\n'];
    let mut edits = vec![];
    for b in blocks {
        let from = v.line_start(b.first);
        let text = v.text(from, v.line_end(b.last));
        let start = text.len() - text.trim_start_matches(ws).len();
        let body = text.trim_matches(ws);
        if body.is_empty() {
            continue;
        }
        let end = start + body.len();
        let tb = text.as_bytes();
        if body.len() >= open.len() + close.len() && body.starts_with(open) && body.ends_with(close) {
            let mut o = open.len();
            if start + o < end - close.len() && tb[start + o] == b' ' {
                o += 1;
            }
            let mut cs = end - close.len();
            if cs > start + o && tb[cs - 1] == b' ' {
                cs -= 1;
            }
            edits.push(Edit::new(from + start, o, ""));
            edits.push(Edit::new(from + cs, end - cs, ""));
        } else {
            edits.push(Edit::new(from + start, 0, format!("{open} ")));
            edits.push(Edit::new(from + end, 0, format!(" {close}")));
        }
    }
    map_selections(edits, sels, main)
}

pub fn indent_lines(v: &dyn TextView, sels: &[Selection], main: usize, unit: &str) -> Outcome {
    let mut edits = vec![];
    for b in line_blocks(v, sels) {
        let any = (b.first..=b.last).any(|l| v.line_end(l) > v.line_start(l));
        for l in b.first..=b.last {
            if !any || v.line_end(l) > v.line_start(l) {
                edits.push(Edit::new(v.line_start(l), 0, unit));
            }
        }
    }
    map_selections(edits, sels, main)
}

pub fn outdent_lines(v: &dyn TextView, sels: &[Selection], main: usize, tab_width: usize) -> Outcome {
    let mut edits = vec![];
    for b in line_blocks(v, sels) {
        for l in b.first..=b.last {
            let t = line_text(v, l);
            let n = if t.starts_with('\t') { 1 } else { t.bytes().take(tab_width.max(1)).take_while(|&c| c == b' ').count() };
            if n > 0 {
                edits.push(Edit::new(v.line_start(l), n, ""));
            }
        }
    }
    map_selections(edits, sels, main)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineTool {
    SortAscending,
    SortDescending,
    SortAscendingIgnoreCase,
    SortDescendingIgnoreCase,
    SortNumericAscending,
    SortNumericDescending,
    SortByLengthAscending,
    SortByLengthDescending,
    RemoveDuplicates,
    RemoveConsecutiveDuplicates,
    RemoveEmptyLines,
    RemoveBlankLines,
    TrimTrailing,
    TrimLeading,
    TrimBoth,
    Join,
    Reverse,
}

const TRIM: [char; 5] = [' ', '\t', '\x0b', '\x0c', '\u{3000}'];

/// The number a line starts with: spaces, a sign, digits with at most one dot.
fn leading_number(line: &str) -> Option<f64> {
    let t = line.trim_start_matches(TRIM);
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let mut digits = 0;
    let mut run = |i: &mut usize| {
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
            digits += 1;
        }
    };
    run(&mut i);
    if b.get(i) == Some(&b'.') {
        i += 1;
        run(&mut i);
    }
    if digits == 0 { None } else { t[..i].parse().ok() }
}

pub fn apply_tool(tool: LineTool, lines: &[String]) -> Vec<String> {
    use LineTool::*;
    let mut v = lines.to_vec();
    let desc = matches!(tool, SortDescending | SortDescendingIgnoreCase | SortNumericDescending | SortByLengthDescending);
    fn by<K: PartialOrd>(v: &mut [String], desc: bool, key: impl Fn(&String) -> K) {
        v.sort_by(|a, b| {
            let o = key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal);
            if desc { o.reverse() } else { o }
        });
    }
    match tool {
        SortAscending | SortDescending => v.sort_by(|a, b| if desc { b.cmp(a) } else { a.cmp(b) }),
        SortAscendingIgnoreCase | SortDescendingIgnoreCase => by(&mut v, desc, |s| s.to_lowercase()),
        // A line without a number is the smallest key.
        SortNumericAscending | SortNumericDescending => by(&mut v, desc, |s| leading_number(s).map_or((false, 0.0), |n| (true, n))),
        SortByLengthAscending | SortByLengthDescending => by(&mut v, desc, |s| s.chars().count()),
        RemoveDuplicates => {
            let mut seen = HashSet::new();
            v.retain(|l| seen.insert(l.clone()));
        }
        RemoveConsecutiveDuplicates => v.dedup(),
        RemoveEmptyLines => v.retain(|l| !l.is_empty()),
        RemoveBlankLines => v.retain(|l| !l.trim_start_matches(TRIM).is_empty()),
        TrimTrailing => v.iter_mut().for_each(|l| *l = l.trim_end_matches(TRIM).into()),
        TrimLeading => v.iter_mut().for_each(|l| *l = l.trim_start_matches(TRIM).into()),
        TrimBoth => v.iter_mut().for_each(|l| *l = l.trim_matches(TRIM).into()),
        Join => {
            let mut out = v.first().cloned().unwrap_or_default();
            for l in v.iter().skip(1) {
                let piece = l.trim_start_matches(TRIM);
                if !out.is_empty() && !piece.is_empty() && !out.ends_with(TRIM) {
                    out.push(' ');
                }
                out.push_str(piece);
            }
            v = vec![out];
        }
        Reverse => v.reverse(),
    }
    v
}

/// Applies a tool to the lines each non-empty selection touches, or to the whole document (Join
/// then joins the caret's line with the next one). Blocks keep the line breaks they had.
pub fn line_tool(v: &dyn TextView, sels: &[Selection], main: usize, tool: LineTool) -> Outcome {
    let selected: Vec<Selection> = sels.iter().copied().filter(|s| !s.is_empty()).collect();
    let caret = sels.get(main).or(sels.first()).copied().unwrap_or_default().caret;
    let blocks = if !selected.is_empty() {
        line_blocks(v, &selected)
    } else if tool == LineTool::Join {
        let first = v.line_at(caret);
        vec![Block { first, last: (first + 1).min(v.line_count() - 1), selections: vec![] }]
    } else {
        let mut last = v.line_count() - 1;
        // The empty line after a final line break is not a line of the document.
        if last > 0 && v.line_start(last) == v.len() {
            last -= 1;
        }
        vec![Block { first: 0, last, selections: vec![] }]
    };
    let mut edits: Vec<Edit> = vec![];
    let mut changed = vec![];
    let mut moved = 0isize;
    for b in &blocks {
        let start = v.line_start(b.first);
        let end = v.line_end(b.last);
        let lines: Vec<String> = (b.first..=b.last).map(|l| line_text(v, l)).collect();
        let breaks: Vec<String> = (b.first..b.last).map(|l| break_after(v, l)).collect();
        let result = apply_tool(tool, &lines);
        if result == lines {
            continue;
        }
        let mut inserted = String::new();
        for (i, l) in result.iter().enumerate() {
            if i > 0 {
                inserted.push_str(breaks.get(i - 1).or(breaks.first()).map_or("\n", |s| s));
            }
            inserted.push_str(l);
        }
        let mut removed = end - start;
        let mut at = start;
        if result.is_empty() {
            // Nothing is left of the block: its line break goes too.
            if b.last + 1 < v.line_count() {
                removed = v.line_start(b.last + 1) - start;
            } else if b.first > 0 {
                at = v.line_end(b.first - 1);
                removed = end - at;
            }
        }
        let ns = shift(at, moved);
        changed.push(Selection::new(ns, ns + inserted.len()));
        moved += inserted.len() as isize - removed as isize;
        edits.push(Edit::new(at, removed, inserted));
    }
    if edits.is_empty() {
        return unchanged(sels, main);
    }
    if !selected.is_empty() {
        return Outcome { edits, selections: changed, main: 0 };
    }
    // The caret stays at its place, clamped and on a character boundary of the new text.
    let new = apply(&v.text(0, v.len()), &edits);
    let mut p = caret.min(new.len());
    while !new.is_char_boundary(p) {
        p -= 1;
    }
    Outcome { edits, selections: vec![Selection::caret(p)], main: 0 }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CaseTransform {
    Upper,
    Lower,
    Title,
    Sentence,
    Invert,
}

pub fn transform_case(mode: CaseTransform, text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_alphanumeric() || is_mark(c);
    let mut out = String::with_capacity(text.len());
    match mode {
        CaseTransform::Upper => return text.to_uppercase(),
        CaseTransform::Lower => return text.to_lowercase(),
        CaseTransform::Invert => {
            for c in chars {
                if c.is_uppercase() {
                    out.extend(c.to_lowercase());
                } else if c.is_lowercase() {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
            }
        }
        CaseTransform::Title => {
            let mut inside = false;
            for (i, &c) in chars.iter().enumerate() {
                if word(c) {
                    if inside { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) }
                    inside = true;
                } else {
                    // An apostrophe between two letters belongs to the word.
                    let inner = matches!(c, '\'' | '\u{2019}') && inside && chars.get(i + 1).is_some_and(|&n| word(n));
                    out.push(c);
                    inside &= inner;
                }
            }
        }
        CaseTransform::Sentence => {
            let mut start = true;
            for c in chars {
                if c.is_alphanumeric() {
                    if start { out.extend(c.to_uppercase()) } else { out.extend(c.to_lowercase()) }
                    start = false;
                } else {
                    out.push(c);
                    start |= matches!(c, '.' | '!' | '?' | '\n' | '\r' | '\u{2028}' | '\u{2029}');
                }
            }
        }
    }
    out
}

fn is_mark(c: char) -> bool {
    !c.is_ascii() && !c.is_control() && unicode_width::UnicodeWidthChar::width(c) == Some(0)
}

/// Applies ascending edits to a string.
pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in edits {
        out.push_str(&text[at..e.position]);
        out.push_str(&e.inserted);
        at = e.position + e.removed;
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(p: usize) -> Selection {
        Selection::caret(p)
    }
    fn s(a: usize, b: usize) -> Selection {
        Selection::new(a, b)
    }
    #[track_caller]
    fn check(text: &str, sels: &[Selection], f: impl Fn(&dyn TextView, &[Selection]) -> Outcome, want: &str, want_sels: &[Selection]) {
        let r = f(&StrView::new(text), sels);
        assert_eq!((apply(text, &r.edits).as_str(), r.selections.as_slice()), (want, want_sels));
    }

    #[test]
    fn moving() {
        let down = |v: &dyn TextView, s: &[Selection]| move_lines(v, s, 0, true);
        let up = |v: &dyn TextView, s: &[Selection]| move_lines(v, s, 0, false);
        check("a\nb\nc", &[c(0)], down, "b\na\nc", &[c(2)]);
        check("a\nb", &[c(0)], down, "b\na", &[c(2)]);
        check("a\r\nb", &[c(3)], up, "b\r\na", &[c(0)]);
        check("a\nb\nc", &[c(4)], up, "a\nc\nb", &[c(2)]);
        check("a\nb", &[c(0)], up, "a\nb", &[c(0)]);
        check("a\nb\nc\nd", &[s(0, 4)], down, "c\na\nb\nd", &[s(2, 6)]);
    }

    #[test]
    fn copying_and_deleting() {
        check("a\nb", &[c(1)], |v, s| copy_lines(v, s, 0, true, "\n"), "a\na\nb", &[c(3)]);
        check("a\nb", &[c(2)], |v, s| copy_lines(v, s, 0, true, "\n"), "a\nb\nb", &[c(4)]);
        check("a\nb", &[c(2)], |v, s| copy_lines(v, s, 0, false, "\n"), "a\nb\nb", &[c(2)]);
        let del = |v: &dyn TextView, s: &[Selection]| delete_lines(v, s, 0);
        check("ab\ncd\nef", &[c(1)], del, "cd\nef", &[c(1)]);
        check("ab\ncd", &[c(4)], del, "ab", &[c(1)]);
        check("ab", &[c(1)], del, "", &[c(0)]);
        check("a\nb\nc\nd", &[c(0), c(4)], del, "b\nd", &[c(0), c(2)]);
        check("é1\nab", &[c(2)], del, "ab", &[c(1)]);
    }

    #[test]
    fn inserting_and_expanding() {
        check("  a\nb", &[c(3)], |v, s| insert_line(v, s, 0, false, "\n"), "  a\n  \nb", &[c(6)]);
        check("  a\nb", &[c(3)], |v, s| insert_line(v, s, 0, true, "\n"), "  \n  a\nb", &[c(2)]);
        let ex = |v: &dyn TextView, s: &[Selection]| expand_line_selection(v, s, 0);
        check("a\nb\nc", &[c(0)], ex, "a\nb\nc", &[s(0, 2)]);
        check("a\nb\nc", &[s(0, 2)], ex, "a\nb\nc", &[s(0, 4)]);
    }

    #[test]
    fn commenting() {
        let slashes = crate::languages::by_id("cpp").unwrap().comment;
        let html = crate::languages::by_id("html").unwrap().comment;
        check("  a\n    b", &[s(0, 9)], |v, s| toggle_comment(v, s, 0, &slashes), "  // a\n  //   b", &[s(0, 15)]);
        check("  // a\n  //   b", &[s(0, 15)], |v, s| toggle_comment(v, s, 0, &slashes), "  a\n    b", &[s(0, 9)]);
        check("", &[c(0)], |v, s| toggle_comment(v, s, 0, &slashes), "// ", &[c(3)]);
        check(" <p>", &[c(2)], |v, s| toggle_comment(v, s, 0, &html), " <!-- <p> -->", &[c(7)]);
        check(" <!-- <p> -->", &[c(7)], |v, s| toggle_comment(v, s, 0, &html), " <p>", &[c(2)]);
        check("<!---->", &[c(0)], |v, s| toggle_comment(v, s, 0, &html), "", &[c(0)]);
    }

    #[test]
    fn indenting() {
        check("a\n\nb", &[s(0, 4)], |v, s| indent_lines(v, s, 0, "    "), "    a\n\n    b", &[s(0, 12)]);
        check("\ta\n  b\n     c", &[s(0, 13)], |v, s| outdent_lines(v, s, 0, 4), "a\nb\n c", &[s(0, 6)]);
    }

    #[test]
    fn tools() {
        use LineTool::*;
        let t = |tool, l: &[&str]| apply_tool(tool, &l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(t(SortAscending, &["b", "a", "B"]), ["B", "a", "b"]);
        assert_eq!(t(SortAscendingIgnoreCase, &["b", "A", "a"]), ["A", "a", "b"]);
        assert_eq!(t(SortNumericAscending, &["10 x", "9", "abc", "-1.5"]), ["abc", "-1.5", "9", "10 x"]);
        assert_eq!(t(SortNumericDescending, &["10", "abc", "9"]), ["10", "9", "abc"]);
        assert_eq!(t(SortByLengthAscending, &["ééé", "ab", "x"]), ["x", "ab", "ééé"]);
        assert_eq!(t(RemoveDuplicates, &["a", "b", "a"]), ["a", "b"]);
        assert_eq!(t(RemoveBlankLines, &["a", " \t", ""]), ["a"]);
        assert_eq!(t(Join, &["a", "  b", "", "c "]), ["a b c "]);
        check("b\r\na\r\n", &[c(0)], |v, s| line_tool(v, s, 0, SortAscending), "a\r\nb\r\n", &[c(0)]);
        check("a\n\nb", &[c(0)], |v, s| line_tool(v, s, 0, RemoveEmptyLines), "a\nb", &[c(0)]);
        check("x\n\n\ny", &[s(2, 3)], |v, s| line_tool(v, s, 0, RemoveEmptyLines), "x\n\ny", &[c(2)]);
        check("a\nb\nc", &[c(0)], |v, s| line_tool(v, s, 0, Join), "a b\nc", &[c(0)]);
    }

    #[test]
    fn cases() {
        assert_eq!(transform_case(CaseTransform::Title, "don't STOP việt nam"), "Don't Stop Việt Nam");
        assert_eq!(transform_case(CaseTransform::Sentence, "HELLO. world! ok"), "Hello. World! Ok");
        assert_eq!(transform_case(CaseTransform::Invert, "aBc Đ"), "AbC đ");
    }
}
