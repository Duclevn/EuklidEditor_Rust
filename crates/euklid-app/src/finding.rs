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
    let doc = v.document().borrow();
    let b = doc.buffer();
    let mut out = vec![];
    let (first, last) = (b.line_at(within.start), b.line_at(within.end));
    for l in first..=last {
        let text = b.line_text(l);
        let start = b.line_start(l);
        for r in f.ranges(&text) {
            let r = start + r.start..start + r.end;
            if r.start >= within.start && r.end <= within.end {
                out.push(r);
                if out.len() >= most {
                    return out;
                }
            }
        }
    }
    out
}

impl App {
    fn finder(&self) -> Result<Finder, String> {
        let m = self.model();
        Finder::new(&m.get_find_text(), Options { case_sensitive: m.get_find_case(), whole_word: m.get_find_word(), regex: m.get_find_regex() })
    }
    pub fn open_find(&mut self, replace: bool) {
        let g = self.active;
        if self.reads(g) {
            if self.active_tab().is_some_and(|t| t.file.borrow().binary.is_some()) {
                return self.say("There is no text to search in this document.");
            }
            self.show_as_text(true);
        }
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
        self.focus_editor();
        self.touch();
    }

    /// Looks for the text anew and marks what it finds. `jump` goes to the first match from the caret on.
    pub fn find_again(&mut self, jump: bool) {
        let g = self.model().get_find_group();
        if g < 0 || g as usize >= self.groups.len() {
            return;
        }
        let finder = self.finder();
        let range = self.find_range.clone();
        let Some(v) = self.groups[g as usize].view_mut() else { return };
        let mut error = false;
        let mut text = String::new();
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
                        match f.expand(&with, c, false, &mut budget) {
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
        match what {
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
            "Enter" if in_replace => self.replace(false),
            "Enter" => self.find_step(true),
            "Shift+Enter" => self.find_step(false),
            "Ctrl+Alt+Enter" => self.replace(true),
            "Esc" => self.close_find(),
            "Alt+C" => self.find_toggle(0),
            "Alt+W" => self.find_toggle(1),
            "Alt+R" => self.find_toggle(2),
            "Alt+L" => self.find_toggle(3),
            "Down" => self.focus(Place::Editor(self.active)),
            _ => return false,
        }
        true
    }
}
