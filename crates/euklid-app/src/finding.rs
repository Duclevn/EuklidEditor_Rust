//! The find bar.
use crate::app::{App, Place};
use crate::app::with;
use crate::documents::FileRef;
use euklid_core::find::{Finder, Options};
use euklid_core::line_commands::TextView;
use euklid_edit::search::{Said, Search};
use euklid_edit::View;
use euklid_paint::Rect;
use slint::{Timer, TimerMode};
use std::rc::Rc;
use std::time::Duration;

/// Above this many bytes, a text is looked through again only when typing pauses.
const LONG: usize = 8 << 20;

/// The find bar over a text: what it has found, and where.
#[derive(Default)]
pub struct Finding {
    search: Search,
    /// The tab it belongs to: its group and its file.
    on: Option<(usize, FileRef)>,
    wait: Timer,
}

/// A longer selection is no query.
const MOST_CHOSEN: usize = 200;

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
        if let Some(t) = text.filter(|t| !t.is_empty() && t.chars().count() <= MOST_CHOSEN && !t.contains(['\n', '\r'])) {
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
    /// The bar goes with the tab of the terminal that it was opened over.
    pub fn end_terminal_find(&mut self) {
        if self.model().get_find_group() == TERMINAL {
            self.end_simple_find();
            self.model().set_find_group(-1);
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
                    Some(n) => (t.term.match_at(), n, String::new()),
                    None => (0, 0, "Not a regular expression".into()),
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
        let m = self.model();
        m.set_find_simple(false);
        m.set_find_replace(replace);
        m.set_find_group(g as i32);
        self.find_follow();
        let Some(v) = self.active_view() else { return };
        let chosen = v.main_selection();
        let short = chosen.end() - chosen.start() <= 4 * MOST_CHOSEN;
        let chosen = if short { v.document().borrow().buffer().text(chosen.start(), chosen.end()) } else { String::new() };
        if !chosen.is_empty() && !chosen.contains(['\n', '\r']) && chosen.encode_utf16().count() <= MOST_CHOSEN {
            self.model().set_find_text(chosen.into());
        }
        let m = self.model();
        m.set_find_serial(m.get_find_serial() + 1);
        let finder = self.finder();
        self.on_text(|s, v| {
            s.set_finder(finder);
            s.anchor_here(v);
            s.count(v)
        });
    }
    pub fn close_find(&mut self) {
        let from = self.model().get_find_group();
        self.end_simple_find();
        self.leave_text();
        self.model().set_find_group(-1);
        match from {
            PREVIEW => self.focus(Place::Preview),
            TERMINAL => self.focus(Place::Terminal),
            _ => self.focus_editor(),
        }
        self.touch();
    }

    /// The bar lets go of the text it was on: nothing is marked there and nothing limited to a part.
    fn leave_text(&mut self) {
        self.finding.wait.stop();
        if self.finding.on.take().is_some() {
            for t in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
                t.view.set_highlights(vec![]);
                t.view.set_scope(None);
            }
            for g in &mut self.groups {
                g.dirty = true;
            }
        }
        self.finding.search = Search::default();
        self.model().set_find_selection(false);
    }

    /// Before the window is painted: the bar stands over the text that is being edited, and knows what became of it.
    pub fn find_follow(&mut self) {
        let m = self.model();
        let g = m.get_find_group();
        if !(0..=1).contains(&g) {
            let gone = g == PREVIEW && !m.get_show_preview() || g == TERMINAL && !m.get_show_terminal();
            if self.finding.on.is_some() {
                self.leave_text();
            }
            if gone {
                self.end_simple_find();
                self.model().set_find_group(-1);
            }
            return;
        }
        let g = self.active;
        if m.get_find_simple() != self.reads(g) || self.groups[g].current().is_none() {
            // A document that is read has a bar of its own.
            self.end_simple_find();
            self.leave_text();
            return self.model().set_find_group(-1);
        }
        if m.get_find_simple() {
            return;
        }
        if m.get_find_group() != g as i32 {
            m.set_find_group(g as i32);
        }
        let file = self.groups[g].current().unwrap().file.clone();
        if !self.finding.on.as_ref().is_some_and(|(at, f)| *at == g && Rc::ptr_eq(f, &file)) {
            self.leave_text();
            self.finding.on = Some((g, file));
            let finder = self.finder();
            return self.on_text(|s, v| {
                s.begin(v);
                s.set_finder(finder);
                s.count(v)
            });
        }
        let Some(v) = self.groups[g].view_mut() else { return };
        if self.finding.search.is_behind(v) {
            self.finding.search.follow(v);
            if v.document().borrow().buffer().len() > LONG {
                return self.find_later(|s, v| s.count(v));
            }
            self.on_text(|s, v| s.count(v));
        }
        let limited = self.finding.search.scope().is_some();
        self.model().set_find_selection(limited);
    }
    fn find_later(&mut self, what: fn(&mut Search, &mut View) -> Said) {
        self.finding.wait.start(TimerMode::SingleShot, Duration::from_millis(200), move || with(move |a| a.on_text(what)));
    }
    /// Does something with the text under the bar and shows what came of it.
    fn on_text(&mut self, what: impl FnOnce(&mut Search, &mut View) -> Said) {
        self.finding.wait.stop();
        let Some(g) = self.finding.on.as_ref().map(|o| o.0) else { return };
        let Some(v) = self.groups.get_mut(g).and_then(|g| g.view_mut()) else { return };
        let before = (v.document().borrow().revision(), v.main_selection());
        let said = what(&mut self.finding.search, v);
        let after = (v.document().borrow().revision(), v.main_selection());
        let limited = self.finding.search.scope().is_some();
        let m = self.model();
        m.set_find_result(said.text.into());
        m.set_find_error(said.error);
        m.set_find_selection(limited);
        self.groups[g].dirty = true;
        self.keep_clear(g);
        if before != after {
            self.edited(g);
        }
        self.touch_chrome();
    }
    /// The bar goes to the bottom while it would cover the match.
    fn keep_clear(&mut self, g: usize) {
        let (scale, m) = (self.scale(), self.model());
        let height = if m.get_find_replace() { 68.0 } else { 38.0 };
        let low = m.get_find_low();
        let (w, h) = self.groups[g].size;
        let Some(v) = self.groups[g].view_mut() else { return };
        let mut now = false;
        if v.has_selection() {
            let r = v.selection_rect();
            let r = Rect::new(r.x / scale - 3.0, r.y / scale - 2.0, r.w / scale + 6.0, r.h / scale + 2.0);
            let wide = (w - 24.0).max(360f32.min(w - 8.0)).min(460.0);
            let x = (w - wide - 18.0).max(4.0);
            let covers = |y: f32| Rect::new(x, y, wide, height).intersects(&r);
            let bottom = (h - height - 4.0).max(0.0);
            now = (covers(0.0) || low) && !covers(bottom);
        }
        self.model().set_find_low(now);
    }

    /// Looks for the text anew. `typed` goes to the first match from where the search began.
    pub fn find_again(&mut self, typed: bool) {
        if self.simple_find(None) {
            return;
        }
        self.find_follow();
        let finder = self.finder();
        self.finding.search.set_finder(finder);
        let long = self.active_view().is_some_and(|v| v.document().borrow().buffer().len() > LONG);
        match (typed, long) {
            (true, true) => self.find_later(|s, v| s.typed(v)),
            (true, false) => self.on_text(|s, v| s.typed(v)),
            _ => self.on_text(|s, v| s.count(v)),
        }
    }

    fn find_step(&mut self, forward: bool) {
        if !self.simple_find(Some(forward)) {
            self.find_follow();
            self.on_text(|s, v| s.step(v, forward));
        }
    }

    fn replace(&mut self, all: bool) {
        self.find_follow();
        let with = self.model().get_replace_text().to_string();
        self.on_text(|s, v| if all { s.replace_all(v, &with) } else { s.replace(v, &with) });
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
                self.find_follow();
                self.on_text(Search::bookmark);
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
            _ if m.get_find_simple() => return,
            _ => {
                self.find_follow();
                let on = !self.model().get_find_selection();
                return self.on_text(|s, v| s.limit(v, on));
            }
        }
        self.find_again(true);
    }
    /// The keys of the find bar beyond typing.
    pub fn find_key(&mut self, in_replace: bool, name: &str) -> bool {
        match name {
            "Ctrl+Alt+Enter" | "Ctrl+Shift+1" | "Alt+L" if self.model().get_find_simple() => {}
            "Down" if self.model().get_find_simple() => self.find_step(true),
            "Enter" if in_replace => self.replace(false),
            "Enter" => self.find_step(true),
            "Shift+Enter" => self.find_step(false),
            "Ctrl+Alt+Enter" if self.model().get_find_replace() => self.replace(true),
            "Ctrl+Shift+1" if self.model().get_find_replace() => self.replace(false),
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
