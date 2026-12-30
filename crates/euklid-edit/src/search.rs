//! What the find bar does to a text: it counts, goes from match to match, replaces, and may be limited to a part.
use crate::{Buffer, Edit, View};
use euklid_core::find::{Finder, MAX_REPLACEMENT};
use euklid_core::line_commands::{map_position, TextView};
use std::ops::Range;

/// More matches are counted as "9999+" and not marked.
pub const MOST_COUNTED: usize = 9999;
/// Replace All stops after so many, and Bookmark All after so many lines.
pub const MOST_CHANGED: usize = 100_000;

/// Every match in `within`, line by line, until there are `most`.
pub fn matches(b: &Buffer, f: &Finder, within: Range<usize>, most: usize) -> Vec<Range<usize>> {
    let mut out = vec![];
    let (first, last) = (b.line_at(within.start), b.line_at(within.end));
    // False when there are enough.
    let look = |l: usize, out: &mut Vec<Range<usize>>| {
        for r in on_line(b, f, l, &within) {
            out.push(r);
            if out.len() >= most {
                return false;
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

/// The matches of one line that lie wholly in `within`.
fn on_line(b: &Buffer, f: &Finder, line: usize, within: &Range<usize>) -> Vec<Range<usize>> {
    let start = b.line_start(line);
    f.ranges(&b.line_text(line)).into_iter().map(|r| start + r.start..start + r.end).filter(|r| r.start >= within.start && r.end <= within.end).collect()
}

/// What the bar says, and whether it is a complaint.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub text: String,
    pub error: bool,
}
fn said(text: impl Into<String>) -> Said {
    Said { text: text.into(), error: false }
}
fn wrong(text: impl Into<String>) -> Said {
    Said { text: text.into(), error: true }
}

pub struct Search {
    /// What is looked for; an error says why it is nothing, an empty one that nothing was asked for.
    finder: Result<Finder, String>,
    /// Where the text is looked through from while the query is typed.
    anchor: usize,
    /// The part of the text the bar is limited to.
    scope: Option<Range<usize>>,
    /// The first `MOST_COUNTED + 1` matches.
    all: Vec<Range<usize>>,
    counted: bool,
    /// Where the last search came to.
    found: Option<Range<usize>>,
    revision: u64,
}

impl Default for Search {
    fn default() -> Self {
        Self { finder: Err(String::new()), anchor: 0, scope: None, all: vec![], counted: false, found: None, revision: 0 }
    }
}

impl Search {
    /// Starts on a text: nothing is limited, and typing looks from the selection on.
    pub fn begin(&mut self, v: &mut View) {
        self.scope = None;
        v.set_highlights(vec![]);
        v.set_scope(None);
        self.revision = v.document().borrow().revision();
        self.anchor_here(v);
        self.forget();
    }
    pub fn anchor_here(&mut self, v: &View) {
        self.anchor = v.main_selection().start();
    }
    /// Another query, or other options for it.
    pub fn set_finder(&mut self, f: Result<Finder, String>) {
        self.finder = f;
        self.forget();
    }
    fn forget(&mut self) {
        self.all.clear();
        self.counted = false;
        self.found = None;
    }
    pub fn scope(&self) -> Option<&Range<usize>> {
        self.scope.as_ref()
    }
    /// Whether the text changed since the last look at it.
    pub fn is_behind(&self, v: &View) -> bool {
        self.revision != v.document().borrow().revision()
    }

    /// The part looked through, the matches and the start of a search move with the edits made since the last look.
    /// The matches are only where they were until they are counted anew.
    pub fn follow(&mut self, v: &mut View) {
        if !self.is_behind(v) {
            return;
        }
        let edits = v.document().borrow().edits_since(self.revision);
        self.revision = v.document().borrow().revision();
        self.counted = false;
        self.found = None;
        // A query typed before an edit must not move the caret behind it.
        self.anchor_here(v);
        let Some(edits) = edits else {
            // What happened to the text is not known any more, so neither is where the part went.
            self.scope = None;
            self.all.clear();
            v.set_scope(None);
            return v.set_highlights(vec![]);
        };
        for e in &edits {
            if let Some(s) = &mut self.scope {
                // What is put in at its end belongs to it, as the last replacement does.
                *s = map_position(s.start, &e.edits, true)..map_position(s.end, &e.edits, false);
            }
            if self.all.len() * e.edits.len() > 1_000_000 {
                self.all.clear();
            }
            for r in &mut self.all {
                *r = map_position(r.start, &e.edits, false)..map_position(r.end, &e.edits, true);
                r.end = r.end.max(r.start);
            }
        }
        v.set_scope(self.scope.clone());
        v.set_highlights(self.all.clone());
    }

    fn within(&self, b: &Buffer) -> Range<usize> {
        self.scope.as_ref().map_or(0..b.len(), |s| s.start.min(b.len())..s.end.min(b.len()))
    }
    /// The selection, when it is a match. A caret is one only where a search has put it.
    fn current(&self, v: &View, f: &Finder) -> Option<Range<usize>> {
        let s = v.main_selection();
        let r = s.start()..s.end();
        if r.is_empty() && self.found.as_ref() != Some(&r) {
            return None;
        }
        let doc = v.document().borrow();
        let b = doc.buffer();
        on_line(b, f, b.line_at(r.start), &self.within(b)).contains(&r).then_some(r)
    }

    /// Counts and marks every match, without moving the caret or the selection.
    pub fn count(&mut self, v: &mut View) -> Said {
        self.follow(v);
        let f = match &self.finder {
            Ok(f) => f,
            Err(e) => {
                v.set_highlights(vec![]);
                return Said { text: e.clone(), error: !e.is_empty() };
            }
        };
        if !self.counted {
            let doc = v.document().clone();
            let doc = doc.borrow();
            self.all = matches(doc.buffer(), f, self.within(doc.buffer()), MOST_COUNTED + 1);
            self.counted = true;
            v.set_highlights(self.all.clone());
        }
        let s = v.main_selection();
        let at = self.all.binary_search_by_key(&(s.start(), s.end()), |r| (r.start, r.end)).ok();
        said(match (self.all.len(), at) {
            (0, _) => "No results".into(),
            (n, Some(i)) if n > MOST_COUNTED => format!("{} of {MOST_COUNTED}+", i + 1),
            (n, None) if n > MOST_COUNTED => format!("{MOST_COUNTED}+ results"),
            (n, Some(i)) => format!("{} of {n}", i + 1),
            (1, None) => "1 result".into(),
            (n, None) => format!("{n} results"),
        })
    }

    /// The query was typed: the first match from where the search began, or the first of all.
    pub fn typed(&mut self, v: &mut View) -> Said {
        self.follow(v);
        if let Ok(f) = &self.finder {
            let found = {
                let doc = v.document().borrow();
                let b = doc.buffer();
                let all = self.within(b);
                let from = self.anchor.clamp(all.start, all.end);
                matches(b, f, from..all.end, 1).pop().or_else(|| matches(b, f, all, 1).pop())
            };
            self.found = found.clone();
            if let Some(r) = found {
                v.select(r.start, r.end);
                v.reveal_centered();
            }
        }
        self.count(v)
    }

    /// The next match in the order of the text, or the one before; round its ends.
    fn seek(&self, v: &View, f: &Finder, forward: bool) -> Option<Range<usize>> {
        let s = v.main_selection();
        let now = self.current(v, f);
        let doc = v.document().borrow();
        let b = doc.buffer();
        let all = self.within(b);
        let other = |r: &Range<usize>| now.as_ref() != Some(r);
        if forward {
            // From a match, an empty one too, the one behind it; from anything else the first that starts at its end.
            let from = if now.is_some() { s.start() } else { s.end() }.clamp(all.start, all.end);
            let next = matches(b, f, from..all.end, 2).into_iter().find(other);
            return next.or_else(|| matches(b, f, all, 1).pop());
        }
        let first = b.line_at(all.start);
        let here = b.line_at(s.start().clamp(all.start, all.end));
        let before = (first..=here).rev().find_map(|l| on_line(b, f, l, &all).into_iter().rev().find(|r| r.start < s.start()));
        before.or_else(|| (here..=b.line_at(all.end)).rev().find_map(|l| on_line(b, f, l, &all).pop()))
    }

    pub fn step(&mut self, v: &mut View, forward: bool) -> Said {
        self.follow(v);
        let next = match &self.finder {
            Err(e) if e.is_empty() => return said("Type to search"),
            Err(_) => return self.count(v),
            Ok(f) => self.seek(v, f, forward),
        };
        self.found = next.clone();
        if let Some(r) = next {
            self.anchor = r.start;
            v.select(r.start, r.end);
            v.reveal_centered();
        }
        self.count(v)
    }

    /// Limits the search to the selection, or to nothing.
    pub fn limit(&mut self, v: &mut View, on: bool) -> Said {
        self.follow(v);
        self.scope = None;
        self.forget();
        if on {
            let s = v.main_selection();
            if s.is_empty() {
                v.set_scope(None);
                return wrong("Select text first");
            }
            self.scope = Some(s.start()..s.end());
            self.anchor = s.start();
        }
        v.set_scope(self.scope.clone());
        self.count(v)
    }

    /// Replaces the selected match, or else the next one, and goes on to the one behind it.
    pub fn replace(&mut self, v: &mut View, with: &str) -> Said {
        self.follow(v);
        let Ok(f) = self.finder.clone() else { return self.step(v, true) };
        if self.current(v, &f).is_none() {
            let said = self.step(v, true);
            if self.current(v, &f).is_none() {
                return said;
            }
        }
        let s = v.main_selection();
        let (start, end) = (s.start(), s.end());
        // Matched again for its groups.
        let mut new = None;
        let mut budget = MAX_REPLACEMENT;
        {
            let doc = v.document().borrow();
            let b = doc.buffer();
            let line = b.line_at(start);
            let from = b.line_start(line);
            f.each(&b.line_text(line), |r, c| {
                if (from + r.start, from + r.end) == (start, end) {
                    new = Some(f.expand(with, c, false, &mut budget));
                }
                new.is_none()
            });
        }
        let new = match new {
            None => return wrong("Replacement failed"),
            Some(None) => return wrong("Replacement exceeds 16 MiB"),
            Some(Some(t)) => t,
        };
        let mut caret = start + new.len();
        if !v.replace_ranges(vec![Edit::new(start, end - start, new)]) {
            return self.count(v);
        }
        if start == end {
            // The caret moves on, or the same empty match would be found again.
            let next = {
                let doc = v.document().borrow();
                let b = doc.buffer();
                let line = b.line_at(caret);
                if caret < b.line_end(line) {
                    b.text(caret, b.line_end(line)).chars().next().map(|c| caret + c.len_utf8())
                } else {
                    (line + 1 < b.line_count()).then(|| b.line_start(line + 1))
                }
            };
            let Some(next) = next else {
                v.select(caret, caret);
                self.count(v);
                return said("Replaced 1 occurrence");
            };
            caret = next;
        }
        v.select(caret, caret);
        self.step(v, true)
    }

    /// Every match in one step of undo. What is put in is never looked through again.
    pub fn replace_all(&mut self, v: &mut View, with: &str) -> Said {
        self.follow(v);
        let f = match &self.finder {
            Err(e) if e.is_empty() => return said("Type to search"),
            Err(_) => return self.count(v),
            Ok(f) => f.clone(),
        };
        let mut edits: Vec<Edit> = vec![];
        let mut budget = MAX_REPLACEMENT;
        let mut too_much = false;
        {
            let doc = v.document().borrow();
            let b = doc.buffer();
            let within = self.within(b);
            let mut lines: Vec<usize> = matches(b, &f, within.clone(), MOST_CHANGED).iter().map(|r| b.line_at(r.start)).collect();
            lines.dedup();
            for l in lines {
                let start = b.line_start(l);
                f.each(&b.line_text(l), |r, c| {
                    let (a, z) = (start + r.start, start + r.end);
                    if a < within.start || z > within.end {
                        return true;
                    }
                    match f.expand(with, c, false, &mut budget) {
                        Some(t) => edits.push(Edit::new(a, z - a, t)),
                        None => too_much = true,
                    }
                    !too_much && edits.len() < MOST_CHANGED
                });
                if too_much {
                    return wrong("Replacement exceeds 16 MiB");
                }
                if edits.len() >= MOST_CHANGED {
                    break;
                }
            }
        }
        let n = edits.len();
        let Some(last) = edits.last() else { return self.count(v) };
        let growth: isize = edits.iter().map(|e| e.inserted.len() as isize - e.removed as isize).sum();
        let caret = ((last.position + last.removed) as isize + growth) as usize;
        if !v.replace_ranges(edits) {
            return self.count(v);
        }
        v.select(caret, caret);
        self.count(v);
        match n {
            MOST_CHANGED => wrong(format!("Stopped at the replacement safety limit ({n} edits)")),
            1 => said("Replaced 1 occurrence"),
            _ => said(format!("Replaced {n} occurrences")),
        }
    }

    /// Marks the line of every match, once.
    pub fn bookmark(&mut self, v: &mut View) -> Said {
        self.follow(v);
        let f = match &self.finder {
            Err(e) if e.is_empty() => return said("Type to search"),
            Err(_) => return self.count(v),
            Ok(f) => f,
        };
        let lines: Vec<usize> = {
            let doc = v.document().borrow();
            let b = doc.buffer();
            let mut lines: Vec<usize> = matches(b, f, self.within(b), usize::MAX).iter().map(|r| b.line_at(r.start)).collect();
            lines.dedup();
            lines.truncate(MOST_CHANGED);
            lines
        };
        let n = lines.len();
        if n > 0 {
            v.document().borrow_mut().add_bookmarks(lines);
        }
        match n {
            0 => said("No results"),
            1 => said("Bookmarked 1 line"),
            MOST_CHANGED => wrong(format!("Stopped at {n} bookmarked lines")),
            _ => said(format!("Bookmarked {n} lines")),
        }
    }
}
