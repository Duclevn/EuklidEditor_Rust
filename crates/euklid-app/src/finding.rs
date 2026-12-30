//! The find bar.
use crate::app::{App, Place};
use euklid_core::find::{Finder, Options};
use euklid_core::line_commands::TextView;
use euklid_edit::{Edit, View};
use slint::SharedString;
use std::ops::Range;

/// More matches are counted as "10000+" and not marked.
const MOST: usize = 10_000;

/// Every match in `within`, line by line.
pub fn matches(v: &View, f: &Finder, within: Range<usize>, most: usize) -> Vec<Range<usize>> {
    matches_in(v.document().borrow().buffer(), f, within, most)
}

fn matches_in(b: &euklid_edit::Buffer, f: &Finder, within: Range<usize>, most: usize) -> Vec<Range<usize>> {
    let mut out = vec![];
    let (first, last) = (b.line_at(within.start), b.line_at(within.end));
    // False when there are enough.
    let look = |l: usize, out: &mut Vec<Range<usize>>| {
        let start = b.line_start(l);
        for r in f.ranges(&b.line_text(l)) {
            let r = start + r.start..start + r.end;
            if r.start >= within.start && r.end <= within.end {
                out.push(r);
                if out.len() >= most {
                    return false;
                }
            }
        }
        true
    };
    // A part of the text at a time; most of a long one is passed over without a look at its lines.
    const PART: usize = 1 << 20;
    let mut line = first;
    while line <= last {
        let from = b.line_start(line);
        let end = b.line_at(from + PART).clamp(line, last);
        let part = b.text(from, b.line_end(end));
        let mut next = line;
        let mut enough = false;
        let quick = f.candidates(&part, |r| {
            let (s, e) = (b.line_at(from + r.start).max(next), b.line_at(from + r.end).min(end));
            for l in s..=e {
                if !look(l, &mut out) {
                    enough = true;
                    return None;
                }
            }
            next = next.max(e + 1);
            (next <= end).then(|| b.line_start(next) - from)
        });
        if quick.is_none() {
            enough = (next..=end).any(|l| !look(l, &mut out));
        }
        if enough {
            break;
        }
        line = end + 1;
    }
    out
}

/// What the find bar looks in, as the window numbers it.
const PREVIEW: i32 = 2;
const TERMINAL: i32 = 3;

impl App {
    /// The drawn document the bar belongs to.
    pub fn found_pane(&self) -> Option<usize> {
        match self.model().get_find_group() {
            PREVIEW => Some(0),
            g @ 0..=1 if self.reads(g as usize) => Some(g as usize + 1),
            _ => None,
        }
    }
    /// Opens the bar over a drawn document or the terminal: it only finds.
    fn open_simple_find(&mut self, group: i32, text: Option<String>) {
        self.end_simple_find();
        let m = self.model();
        if let Some(t) = text.filter(|t| !t.is_empty() && t.len() < 1000 && !t.contains('\n')) {
            m.set_find_text(t.trim_end().into());
        }
        m.set_find_selection(false);
        m.set_find_replace(false);
        m.set_find_simple(true);
        m.set_find_group(group);
        m.set_find_serial(m.get_find_serial() + 1);
        self.hold_focus();
        self.find_again(false);
    }
    fn end_simple_find(&mut self) {
        if let Some(p) = self.found_pane() {
            self.panes[p].find(None);
            self.pane_changed(p);
        }
        if self.model().get_find_group() == TERMINAL {
            if let Some(t) = self.terminals.get_mut(self.terminal) {
                t.term.end_find();
            }
            self.term_dirty = true;
        }
    }
    /// Finds in a drawn document or the terminal. True when the bar belongs to one.
    fn simple_find(&mut self, step: Option<bool>) -> bool {
        let m = self.model();
        let options = (m.get_find_case(), m.get_find_word(), m.get_find_regex());
        let (at, n, problem) = if let Some(p) = self.found_pane() {
            let finder = self.finder();
            let pane = &mut self.panes[p];
            let problem = match (finder, step) {
                (Err(e), _) => {
                    pane.find(None);
                    e
                }
                (Ok(f), None) => {
                    pane.find(Some(&f));
                    String::new()
                }
                (Ok(_), Some(forward)) => {
                    pane.find_step(forward);
                    String::new()
                }
            };
            let (at, n) = pane.found();
            let r = (at, n, problem);
            self.pane_changed(p);
            r
        } else if m.get_find_group() == TERMINAL {
            let text = m.get_find_text();
            let Some(t) = self.terminals.get_mut(self.terminal) else { return true };
            let r = match step {
                Some(forward) if t.term.match_count() > 0 => (t.term.find_next(forward), t.term.match_count(), String::new()),
                _ => match t.term.find(&text, options.0, options.1, options.2) {
                    Ok(n) => (t.term.match_at(), n, String::new()),
                    Err(()) => (0, 0, "Not a regular expression".into()),
                },
            };
            self.term_dirty = true;
            r
        } else {
            return false;
        };
        let m = self.model();
        m.set_find_error(!problem.is_empty() && !m.get_find_text().is_empty());
        if problem.is_empty() || m.get_find_text().is_empty() {
            self.show_matches(at, n);
        } else {
            m.set_find_result(problem.into());
        }
        self.touch();
        true
    }

    fn show_matches(&self, at: usize, n: usize) {
        let m = self.model();
        m.set_find_result(match n {
            _ if m.get_find_text().is_empty() => "".into(),
            0 => "No results".into(),
            _ => slint::format!("{} of {n}", at + 1),
        });
    }
    /// The bar follows a document that is still being looked through.
    pub fn show_pane_matches(&mut self, p: usize) {
        if !self.model().get_find_error() {
            let (at, n) = self.panes[p].found();
            self.show_matches(at, n);
        }
    }

    fn finder(&self) -> Result<Finder, String> {
        let m = self.model();
        Finder::new(&m.get_find_text(), Options { case_sensitive: m.get_find_case(), whole_word: m.get_find_word(), regex: m.get_find_regex() })
    }
    pub fn open_find(&mut self, replace: bool) {
        let g = self.active;
        if matches!(self.place, Place::Compare(_)) {
            return;
        }
        if self.place == Place::Terminal && !replace {
            let chosen = self.terminals.get(self.terminal).and_then(|t| t.term.selection());
            return self.open_simple_find(TERMINAL, chosen);
        }
        if self.place == Place::Preview && !replace {
            let chosen = self.panes[0].selected_text();
            return self.open_simple_find(PREVIEW, chosen);
        }
        if self.reads(g) {
            if !self.panes[g + 1].has_text() {
                return self.say("There is no text to search in this document.");
            }
            if !replace {
                let chosen = self.panes[g + 1].selected_text();
                return self.open_simple_find(g as i32, chosen);
            }
            self.show_as_text(true);
        }
        self.end_simple_find();
        self.model().set_find_simple(false);
        let Some(v) = self.active_view() else { return };
        let texts = v.selected_texts();
        let s = v.main_selection();
        let many_lines = texts.first().is_some_and(|t| t.contains(['\n', '\r']));
        let doc_len = v.document().borrow().buffer().len();
        let part = many_lines && s.end() - s.start() < doc_len;
        if part {
            self.find_range = Some(s.start()..s.end());
        }
        let m = self.model();
        if part {
            m.set_find_selection(true);
        } else if let Some(t) = texts.first().filter(|t| !t.is_empty() && t.len() < 1000 && !many_lines) {
            m.set_find_text(t.as_str().into());
        }
        m.set_find_replace(replace || (m.get_find_replace() && m.get_find_group() >= 0));
        m.set_find_group(g as i32);
        m.set_find_serial(m.get_find_serial() + 1);
        self.find_again(false);
    }
    pub fn close_find(&mut self) {
        let from = self.model().get_find_group();
        self.end_simple_find();
        let m = self.model();
        m.set_find_group(-1);
        m.set_find_selection(false);
        self.find_range = None;
        self.found.clear();
        for g in &mut self.groups {
            if let Some(v) = g.view_mut() {
                v.set_highlights(vec![]);
            }
            g.dirty = true;
        }
        match from {
            PREVIEW => self.focus(Place::Preview),
            TERMINAL => self.focus(Place::Terminal),
            _ => self.focus_editor(),
        }
        self.touch();
    }

    /// Looks for the text anew and marks what it finds. `jump` goes to the first match from the caret on.
    pub fn find_again(&mut self, jump: bool) {
        if self.simple_find(None) {
            return;
        }
        let g = self.model().get_find_group();
        if g < 0 || g as usize >= self.groups.len() {
            return;
        }
        let finder = self.finder();
        let range = self.find_range.clone();
        let Some(v) = self.groups[g as usize].view_mut() else { return };
        let mut error = false;
        let text;
        let mut found = vec![];
        match finder {
            Ok(f) => {
                let whole = 0..v.document().borrow().buffer().len();
                let within = range.map_or(whole.clone(), |r| r.start.min(whole.end)..r.end.min(whole.end));
                found = matches(v, &f, within, MOST);
                if jump {
                    let from = v.main_selection().start();
                    if let Some(r) = found.iter().find(|r| r.start >= from).or(found.first()) {
                        v.select(r.start, r.end);
                        v.reveal_centered();
                    }
                }
                let s = v.main_selection();
                let n = found.len();
                let at = found.iter().position(|r| r.start == s.start() && r.end == s.end());
                text = match (n, at) {
                    (0, _) => "No results".into(),
                    (MOST, _) => format!("{MOST}+"),
                    (_, Some(i)) => format!("{} of {n}", i + 1),
                    (1, None) => "1 result".into(),
                    (_, None) => format!("{n} results"),
                };
                v.set_highlights(found.clone());
            }
            Err(e) => {
                error = !e.is_empty();
                text = e;
                v.set_highlights(vec![]);
            }
        }
        self.found = found;
        let m = self.model();
        m.set_find_result(SharedString::from(&text));
        m.set_find_error(error);
        self.groups[g as usize].dirty = true;
        self.touch_chrome();
    }

    fn find_step(&mut self, forward: bool) {
        if self.simple_find(Some(forward)) {
            return;
        }
        let g = self.model().get_find_group().max(0) as usize;
        self.find_again(false);
        let found = std::mem::take(&mut self.found);
        if let Some(v) = self.groups.get_mut(g).and_then(|g| g.view_mut()) {
            let s = v.main_selection();
            let next = if forward {
                found.iter().find(|r| r.start >= s.end() && (r.start, r.end) != (s.start(), s.end())).or(found.first())
            } else {
                found.iter().rev().find(|r| r.end <= s.start() && (r.start, r.end) != (s.start(), s.end())).or(found.last())
            };
            if let Some(r) = next {
                v.select(r.start, r.end);
                v.reveal_centered();
            }
        }
        self.found = found;
        self.find_again(false);
        self.edited(g);
    }

    fn replace(&mut self, all: bool) {
        let g = self.model().get_find_group().max(0) as usize;
        let Ok(f) = self.finder() else { return };
        let with = self.model().get_replace_text().to_string();
        let keep_case = self.model().get_find_keep_case();
        let range = self.find_range.clone();
        let Some(v) = self.groups.get_mut(g).and_then(|g| g.view_mut()) else { return };
        let mut budget = euklid_core::find::MAX_REPLACEMENT;
        let mut edits = vec![];
        let mut too_much = false;
        let s = v.main_selection();
        {
            let doc = v.document().borrow();
            let b = doc.buffer();
            let within = range.map_or(0..b.len(), |r| r.start.min(b.len())..r.end.min(b.len()));
            let within = if all { within } else { s.start()..s.end() };
            for l in b.line_at(within.start)..=b.line_at(within.end) {
                let text = b.line_text(l);
                let start = b.line_start(l);
                let ok = f.each(&text, |r, c| {
                    let (a, z) = (start + r.start, start + r.end);
                    if a >= within.start && z <= within.end && (all || (a, z) == (s.start(), s.end())) {
                        match f.expand(&with, c, keep_case, &mut budget) {
                            Some(t) => edits.push(Edit::new(a, z - a, t)),
                            None => return false,
                        }
                    }
                    true
                });
                if !ok {
                    too_much = true;
                    break;
                }
            }
        }
        if too_much {
            return self.say("The replacements would add more than 16 MiB; nothing was changed.");
        }
        let n = edits.len();
        if n > 0 {
            let end = edits.last().map(|e| e.position + e.inserted.len());
            v.replace_ranges(edits);
            if let (false, Some(end)) = (all, end) {
                v.select(end, end);
            }
        }
        self.edited(g);
        if all {
            self.find_again(false);
            self.say(format!("{n} replaced."));
        } else {
            self.find_step(true);
        }
    }

    pub fn find_action(&mut self, what: &str) {
        let simple = self.model().get_find_simple();
        match what {
            "replace" | "replace-all" | "replace-row" | "bookmark" if simple => {}
            "next" => self.find_step(true),
            "previous" => self.find_step(false),
            "close" => self.close_find(),
            "replace" => self.replace(false),
            "replace-all" => self.replace(true),
            "replace-row" => {
                let m = self.model();
                m.set_find_replace(!m.get_find_replace());
            }
            "bookmark" => {
                let g = self.model().get_find_group().max(0) as usize;
                if let Some(v) = self.groups.get_mut(g).and_then(|g| g.view_mut()) {
                    let mut doc = v.document().borrow_mut();
                    let lines: Vec<usize> = self.found.iter().map(|r| doc.buffer().line_at(r.start)).collect();
                    doc.add_bookmarks(lines);
                }
                self.edited(g);
            }
            _ => {}
        }
    }
    pub fn find_toggle(&mut self, which: i32) {
        let m = self.model();
        match which {
            0 => m.set_find_case(!m.get_find_case()),
            1 => m.set_find_word(!m.get_find_word()),
            2 => m.set_find_regex(!m.get_find_regex()),
            4 => return m.set_find_keep_case(!m.get_find_keep_case()),
            _ => {
                let on = !m.get_find_selection();
                m.set_find_selection(on);
                let s = self.active_view().map(|v| v.main_selection());
                self.find_range = s.filter(|s| on && !s.is_empty()).map(|s| s.start()..s.end());
                if self.find_range.is_none() {
                    self.model().set_find_selection(false);
                }
            }
        }
        self.find_again(false);
    }
    /// The keys of the find bar beyond typing.
    pub fn find_key(&mut self, in_replace: bool, name: &str) -> bool {
        match name {
            "Ctrl+Alt+Enter" | "Alt+L" if self.model().get_find_simple() => {}
            "Down" if self.model().get_find_simple() => self.find_step(true),
            "Enter" if in_replace => self.replace(false),
            "Enter" => self.find_step(true),
            "Shift+Enter" => self.find_step(false),
            "Ctrl+Alt+Enter" => self.replace(true),
            "Esc" => self.close_find(),
            "Alt+C" => self.find_toggle(0),
            "Alt+W" => self.find_toggle(1),
            "Alt+R" => self.find_toggle(2),
            "Alt+P" => self.find_toggle(4),
            "Alt+L" => self.find_toggle(3),
            "Down" => self.focus(Place::Editor(self.active)),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use euklid_core::find::Options;
    use euklid_core::line_commands::TextView;

    #[test]
    fn long_texts_are_found_as_their_lines_are() {
        let mut text = String::new();
        for i in 0..60_000 {
            text += &format!("dòng {i} abc  foo_{} Foo{}", i % 7, ["\n", "\r\n", "\r", " bar\n\n"][i % 4]);
        }
        let b = &euklid_edit::Buffer::new(&text);
        let cases = [("foo", 0), ("Foo", 1), ("foo", 2), (r"foo_\d\s+Foo", 4), (r"abc[^x]*b", 4), (r"^dòng \d+9 ", 4), (r"Foo$", 5), (r"\s*", 4), ("khong co", 0)];
        for (query, kind) in cases {
            let f = Finder::new(query, Options { case_sensitive: kind & 1 != 0, whole_word: kind & 2 != 0, regex: kind & 4 != 0 }).unwrap();
            let within = 1000..b.len() - 5;
            let slow: Vec<_> = (0..b.line_count())
                .flat_map(|l| f.ranges(&b.line_text(l)).into_iter().map(move |r| (l, r)))
                .map(|(l, r)| b.line_start(l) + r.start..b.line_start(l) + r.end)
                .filter(|r| r.start >= within.start && r.end <= within.end)
                .collect();
            for most in [5, 100, usize::MAX] {
                assert_eq!(matches_in(b, &f, within.clone(), most), slow[..slow.len().min(most)], "{query}");
            }
        }
    }
}
