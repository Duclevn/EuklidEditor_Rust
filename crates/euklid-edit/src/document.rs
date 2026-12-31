use crate::Buffer;
use euklid_core::indentation::{guess, Guess};
use euklid_core::line_commands::{map_position, Edit, Selection, TextView};
use euklid_core::languages::{self, Language};
use euklid_syntax::{Fold, Folding, Last, Lexer, State, Token};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type DocumentRef = Rc<RefCell<Document>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Eol {
    #[default]
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    pub fn text(self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::CrLf => "CRLF",
            Eol::Cr => "CR",
        }
    }
    /// What most lines end with; CR LF, then LF, when it is even. `None` for one line.
    pub fn of(text: &str) -> Option<Eol> {
        let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
        let b = text.as_bytes();
        for i in memchr::memchr2_iter(b'\n', b'\r', b) {
            match b[i] {
                b'\n' if i > 0 && b[i - 1] == b'\r' => crlf += 1,
                b'\n' => lf += 1,
                _ if b.get(i + 1) != Some(&b'\n') => cr += 1,
                _ => {}
            }
        }
        match crlf + lf + cr {
            0 => None,
            _ if crlf > 0 && crlf >= lf && crlf >= cr => Some(Eol::CrLf),
            _ if cr > lf => Some(Eol::Cr),
            _ => Some(Eol::Lf),
        }
    }
}

/// Whether an edit may join the undo step before it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditKind {
    /// A step of its own.
    Step,
    /// Typing: letters in a row are undone together.
    Typing,
    /// Backspace or Delete held down.
    Deleting,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChangeKind {
    Added,
    Changed,
    Removed,
}

struct Change {
    at: usize,
    removed: String,
    inserted: String,
}

struct Step {
    /// Batches in the order they were made; the changes of one are ascending and belong to the
    /// same text.
    batches: Vec<Vec<Change>>,
    before: (Vec<Selection>, usize),
    after: (Vec<Selection>, usize),
    kind: EditKind,
}

/// The edits of one revision, for the views to follow.
#[derive(Clone)]
pub struct Logged {
    pub revision: u64,
    pub edits: Rc<Vec<Edit>>,
    /// Lines `first..=last` became `first..=last + delta`.
    pub first: usize,
    pub last: usize,
    pub delta: isize,
}

#[derive(Default)]
struct Syntax {
    lexer: Option<Arc<Lexer>>,
    /// The state at the start of line `i`; as many as are known.
    states: Vec<State>,
    folds: Vec<Fold>,
    /// After an edit, states from here on may still hold: (first line to look at, line where they start again).
    stale: Option<(usize, usize)>,
}

/// The level of the last line of some languages: 0, not counted from another line.
const GROUND: i32 = i32::MIN;

/// The lines after a line, for the lexers that look at them.
fn below(buf: &Buffer, line: usize) -> impl Fn(usize) -> Option<Vec<u8>> + '_ {
    move |n| {
        let l = line + n;
        (l < buf.line_count()).then(|| buf.rope().byte_slice(buf.line_start(l)..buf.line_end(l)).bytes().collect())
    }
}

pub struct Document {
    buf: Buffer,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The length of `undo` at the last save; `None` when that state is gone.
    saved: Option<usize>,
    revision: u64,
    log: VecDeque<Logged>,
    pub eol: Eol,
    pub read_only: bool,
    language: &'static Language,
    pub language_overridden: bool,
    /// The file the text is of: its name says what a comment looks like where the language does not.
    pub path: String,
    raw: bool,
    /// How the file was found to be indented; the user's own choice clears it.
    pub indentation: Guess,
    syntax: Syntax,
    bookmarks: BTreeMap<usize, ()>,
    changes: BTreeMap<usize, ChangeKind>,
    scratch: Vec<Token>,
}

const LOG: usize = 400;
/// Lexing done in one go before the screen waits for the rest.
pub(crate) const SLICE: Duration = Duration::from_millis(6);

impl Default for Document {
    fn default() -> Self {
        Self::new("")
    }
}

impl Document {
    pub fn new(text: &str) -> Self {
        Self {
            buf: Buffer::new(text),
            undo: vec![],
            redo: vec![],
            saved: Some(0),
            revision: 0,
            log: VecDeque::new(),
            eol: Eol::of(text).unwrap_or_default(),
            read_only: false,
            language: languages::plain_text(),
            language_overridden: false,
            path: String::new(),
            raw: false,
            indentation: guess(text.as_bytes()),
            syntax: Syntax::default(),
            bookmarks: BTreeMap::new(),
            changes: BTreeMap::new(),
            scratch: vec![],
        }
    }
    pub fn shared(self) -> DocumentRef {
        Rc::new(RefCell::new(self))
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buf
    }
    pub fn text(&self) -> String {
        self.buf.rope().to_string()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn is_modified(&self) -> bool {
        self.saved != Some(self.undo.len())
    }
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        if let Some(s) = self.undo.last_mut() {
            s.kind = EditKind::Step;
        }
        self.changes.clear();
    }
    /// The text counts as unsaved whatever undo says (a recovered file, a removed one).
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Replaces everything and forgets the history: a freshly opened file.
    pub fn reset(&mut self, text: &str) {
        let old = self.buf.len();
        let lang = self.language;
        let edit = Edit::new(0, old, "");
        let lines = self.buf.line_count();
        self.buf = Buffer::new(text);
        self.undo.clear();
        self.redo.clear();
        self.saved = Some(0);
        self.eol = Eol::of(text).unwrap_or(self.eol);
        self.indentation = guess(text.as_bytes());
        self.bookmarks.clear();
        self.changes.clear();
        self.push_log(vec![edit], 0, lines - 1, self.buf.line_count() as isize - lines as isize);
        self.set_language(lang);
    }

    /// Edits that no view made, as one step of Undo: carets, folds and bookmarks move along.
    pub fn change(&mut self, edits: &[Edit]) {
        self.apply(edits, (vec![], 0), (vec![], 0), EditKind::Step);
    }
    /// The text that another program wrote, as `edits` of this one. Undo brings the text of before back.
    pub fn reload(&mut self, edits: &[Edit]) {
        let read_only = std::mem::take(&mut self.read_only);
        self.change(edits);
        self.read_only = read_only;
        // The new text is a file of its own: its line ends and its indentation count.
        let text = self.text();
        self.eol = Eol::of(&text).unwrap_or(self.eol);
        self.indentation = guess(text.as_bytes());
        self.mark_saved();
    }

    fn push_log(&mut self, edits: Vec<Edit>, first: usize, last: usize, delta: isize) {
        self.revision += 1;
        self.log.push_back(Logged { revision: self.revision, edits: Rc::new(edits), first, last, delta });
        if self.log.len() > LOG {
            self.log.pop_front();
        }
    }

    /// The edits made after revision `since`, or `None` when they are no longer known.
    pub fn edits_since(&self, since: u64) -> Option<Vec<Logged>> {
        if since == self.revision {
            return Some(vec![]);
        }
        if since + 1 < self.log.front()?.revision {
            return None;
        }
        Some(self.log.iter().filter(|l| l.revision > since).cloned().collect())
    }

    // ---- Editing ----

    /// Applies ascending, non-overlapping edits as one undo step, or as part of the last one.
    pub fn apply(&mut self, edits: &[Edit], before: (Vec<Selection>, usize), after: (Vec<Selection>, usize), kind: EditKind) -> bool {
        let edits: Vec<Edit> = edits.iter().filter(|e| e.removed > 0 || !e.inserted.is_empty()).cloned().collect();
        if edits.is_empty() || self.read_only {
            return false;
        }
        let changes: Vec<Change> = edits
            .iter()
            .map(|e| Change { at: e.position, removed: self.buf.text(e.position, e.position + e.removed), inserted: e.inserted.clone() })
            .collect();
        self.change_text(&edits);
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        let joins = kind != EditKind::Step
            && self.saved != Some(self.undo.len())
            && self.undo.last().is_some_and(|s| s.kind == kind && s.after == before && !changes.iter().any(|c| c.inserted.contains(['\n', '\r'])));
        if joins {
            let s = self.undo.last_mut().unwrap();
            s.batches.push(changes);
            s.after = after;
        } else {
            self.undo.push(Step { batches: vec![changes], before, after, kind });
        }
        true
    }

    /// The last two undo steps become one.
    pub fn join_last(&mut self) {
        if let Some(last) = self.undo.pop() {
            match self.undo.last_mut() {
                Some(s) => {
                    s.batches.extend(last.batches);
                    s.after = last.after;
                }
                None => self.undo.push(last),
            }
        }
    }
    /// The next typed letter starts a new undo step (the caret moved, the focus left).
    pub fn seal(&mut self) {
        if let Some(s) = self.undo.last_mut() {
            s.kind = EditKind::Step;
        }
    }

    pub fn undo(&mut self) -> Option<(Vec<Selection>, usize)> {
        if self.read_only {
            return None;
        }
        let s = self.undo.pop()?;
        for b in s.batches.iter().rev() {
            let mut delta = 0isize;
            let edits: Vec<Edit> = b
                .iter()
                .map(|c| {
                    let e = Edit::new((c.at as isize + delta) as usize, c.inserted.len(), c.removed.clone());
                    delta += c.inserted.len() as isize - c.removed.len() as isize;
                    e
                })
                .collect();
            self.change_text(&edits);
        }
        let sel = s.before.clone();
        self.redo.push(s);
        Some(sel)
    }

    pub fn redo(&mut self) -> Option<(Vec<Selection>, usize)> {
        if self.read_only {
            return None;
        }
        let s = self.redo.pop()?;
        for b in &s.batches {
            let edits: Vec<Edit> = b.iter().map(|c| Edit::new(c.at, c.removed.len(), c.inserted.clone())).collect();
            self.change_text(&edits);
        }
        let sel = s.after.clone();
        self.undo.push(Step { kind: EditKind::Step, ..s });
        Some(sel)
    }

    /// Changes the text and everything that hangs on it.
    fn change_text(&mut self, edits: &[Edit]) {
        // Right after a CR the line before counts too: what is taken away there may bring its LF next to it.
        let after_cr = |b: &Buffer, at: usize| at > 0 && b.byte(at - 1) == Some(b'\r');
        let at = edits[0].position;
        let line = self.buf.line_at(at);
        let first = if at == self.buf.line_start(line) && after_cr(&self.buf, at) { line - 1 } else { line };
        let before = self.buf.line_count();
        let last_edit = edits.last().unwrap();
        let last_line = self.buf.line_at(last_edit.position + last_edit.removed);
        let has_marks = !self.bookmarks.is_empty() || !self.changes.is_empty();
        for e in edits.iter().rev() {
            let (mut l0, l1) = (self.buf.line_at(e.position), self.buf.line_at(e.position + e.removed));
            let mut at_start = e.position == self.buf.line_start(l0);
            let next = e.inserted.bytes().next().or_else(|| self.buf.byte(e.position + e.removed));
            if at_start && next == Some(b'\n') && after_cr(&self.buf, e.position) {
                // CR and LF become one end of line.
                (l0, at_start) = (l0 - 1, false);
            }
            let lines = self.buf.line_count();
            if e.removed > 0 {
                self.buf.remove(e.position, e.position + e.removed);
            }
            if !e.inserted.is_empty() {
                self.buf.insert(e.position, &e.inserted);
            }
            if has_marks {
                let delta = self.buf.line_count() as isize - lines as isize;
                if delta != 0 {
                    let moved = |l: usize| {
                        if l < l0 || (l == l0 && !(at_start && delta > 0 && e.removed == 0)) {
                            l
                        } else if l > l1 || (l == l1 && delta > 0) || l == l0 {
                            (l as isize + delta).max(0) as usize
                        } else {
                            l0
                        }
                    };
                    self.bookmarks = std::mem::take(&mut self.bookmarks).into_iter().map(|(l, v)| (moved(l), v)).collect();
                    self.changes = std::mem::take(&mut self.changes).into_iter().map(|(l, v)| (moved(l), v)).collect();
                }
            }
        }
        // States: those up to `first` stand; those after the edit move with their lines and are checked again.
        let delta = self.buf.line_count() as isize - before as isize;
        let s = &mut self.syntax;
        // Some languages look at the lines after a line: those before the edit are checked too.
        let from = first - s.lexer.as_ref().map_or(0, |l| l.reach()).min(first);
        if s.states.len() > first + 1 {
            if s.stale.is_some() || last_line + 1 >= s.states.len() {
                let good = from.min(s.stale.map_or(from, |x| x.0));
                s.states.truncate(good + 1);
                s.folds.truncate(good);
                s.stale = None;
            } else {
                let resume = (last_line as isize + 1 + delta) as usize;
                let fill = resume.saturating_sub(first + 1);
                s.states.splice(first + 1..last_line + 1, std::iter::repeat_n(State::default(), fill));
                s.folds.splice(first..last_line + 1, std::iter::repeat_n(Fold::default(), fill + 1));
                s.stale = Some((from, resume));
            }
        } else if s.states.len() > from + 1 {
            s.states.truncate(from + 1);
            s.folds.truncate(from);
            s.stale = s.stale.filter(|x| x.0 < from);
        }
        self.push_log(edits.to_vec(), first, last_line, delta);
    }

    // ---- Language ----

    pub fn language(&self) -> &'static Language {
        self.language
    }
    pub fn set_language(&mut self, l: &'static Language) {
        self.language = l;
        let shown = if l.listed { l.id } else { l.shown_as };
        self.syntax = Syntax { lexer: euklid_syntax::lexer(shown), states: vec![State::default()], ..Default::default() };
        // Views paint again.
        self.push_log(vec![], 0, 0, 0);
    }
    /// Bytes shown as one letter each: nothing is typed but what the keys say.
    pub fn raw(&self) -> bool {
        self.raw
    }
    pub fn set_raw(&mut self, raw: bool) {
        self.raw = raw;
        if raw {
            self.indentation = Guess::default();
            self.set_language(languages::plain_text());
        }
    }
    /// The language that goes with the file's name; bytes stay plain.
    pub fn set_file(&mut self, path: &str) {
        self.path = path.into();
        if !self.raw && !self.language_overridden {
            self.set_language(languages::shown_for_path(path));
        }
    }
    pub fn comment(&self) -> languages::Comment {
        languages::comment_for(self.language.label, &self.path)
    }
    pub fn lexer(&self) -> Option<&Arc<Lexer>> {
        self.syntax.lexer.as_ref()
    }

    /// Works out line states up to `line`, for at most `budget`. True when they are known.
    pub fn lex_to(&mut self, line: usize, budget: Duration) -> bool {
        let Some(lexer) = self.syntax.lexer.clone() else { return true };
        let line = line.min(self.buf.line_count());
        let mut toks = std::mem::take(&mut self.scratch);
        let start = Instant::now();
        let mut text = String::new();
        // First repair after an edit: until a state comes out as it was.
        while let Some((at, resume)) = self.syntax.stale {
            if at > line {
                break;
            }
            let info = self.lex_one(&lexer, at, &mut text, &mut toks);
            self.syntax.folds[at] = info.fold;
            let next = at + 1;
            if next + 1 >= self.syntax.states.len() {
                // The last state that is known: nothing after it to look at.
                self.syntax.states[next] = info.next;
                self.syntax.stale = None;
            } else if next >= resume && self.syntax.states[next] == info.next {
                self.syntax.stale = None;
            } else {
                self.syntax.states[next] = info.next;
                self.syntax.stale = Some((next, resume));
            }
            if at % 64 == 0 && start.elapsed() > budget {
                self.scratch = toks;
                return self.syntax.stale.is_none_or(|s| s.0 > line);
            }
        }
        if self.syntax.stale.is_none() && self.syntax.states.len() <= line {
            // On from the last known line, reading the rope in order.
            let mut at = self.syntax.states.len() - 1;
            let end = self.buf.line_count();
            let from = self.buf.line_start(at);
            let mut lines = self.buf.rope().byte_slice(from..).lines().map(|l| l.as_str().map_or_else(|| std::borrow::Cow::Owned(l.to_string()), std::borrow::Cow::Borrowed));
            let mut bytes = 0;
            while at < end && self.syntax.states.len() <= line {
                let Some(l) = lines.next() else { break };
                let t = l.trim_end_matches(['\n', '\r']);
                let info = lexer.line_before(self.syntax.states[at], t.as_bytes(), &below(&self.buf, at), &mut toks);
                self.syntax.folds.truncate(at);
                self.syntax.folds.push(info.fold);
                self.syntax.states.push(info.next);
                at += 1;
                bytes += l.len() + 16;
                if bytes > 64 * 1024 {
                    bytes = 0;
                    if start.elapsed() > budget {
                        break;
                    }
                }
            }
        }
        self.scratch = toks;
        self.syntax.states.len() > line.min(self.buf.line_count())
    }

    /// A little of the colouring that is still to do; false when there is none.
    pub fn idle(&mut self) -> bool {
        self.syntax.lexer.is_some() && !self.lex_to(self.buf.line_count(), SLICE)
    }
    pub fn is_lexed(&self) -> bool {
        self.syntax.lexer.is_none() || (self.syntax.stale.is_none() && self.syntax.states.len() > self.buf.line_count())
    }

    fn lex_one(&self, lexer: &Lexer, line: usize, text: &mut String, toks: &mut Vec<Token>) -> euklid_syntax::LineInfo {
        text.clear();
        for c in self.buf.rope().byte_slice(self.buf.line_start(line)..self.buf.line_end(line)).chunks() {
            text.push_str(c);
        }
        lexer.line_before(self.syntax.states[line], text.as_bytes(), &below(&self.buf, line), toks)
    }

    /// The tokens of a line, given its text; `lex_to` comes first. Below what is known yet, a
    /// line is coloured as if it started afresh.
    pub fn tokens(&mut self, line: usize, text: &str, out: &mut Vec<Token>) {
        out.clear();
        let Some(lexer) = self.syntax.lexer.clone() else { return };
        let state = self.syntax.states.get(line).copied().unwrap_or_default();
        lexer.line_before(state, text.as_bytes(), &below(&self.buf, line), out);
    }

    // ---- Folding ----

    /// The blanks before a line's text (a tab goes to the next eighth column), whether there is nothing else, and whether
    /// only a comment follows.
    fn indent_of(&self, line: usize, indented: bool) -> (i32, bool, bool) {
        let mut w = 0;
        for b in self.buf.rope().byte_slice(self.buf.line_start(line)..self.buf.line_end(line)).bytes() {
            match b {
                b' ' => w += 1,
                b'\t' => w += 8 - w % 8,
                b => return (w, false, b == b'#' && (indented || w == 0)),
            }
        }
        (w, true, false)
    }

    /// Hands on the lines from `from` with the level and the marks each has, until `f` says no; false when lines were
    /// missing. The levels count from that of `from` unless they are fixed.
    fn walk(&self, from: usize, mut f: impl FnMut(usize, i32, u8) -> bool) -> bool {
        let count = self.buf.line_count();
        let Some(lexer) = &self.syntax.lexer else { return true };
        match lexer.folding() {
            Folding::None => true,
            Folding::Levels(end) => {
                let mut level = 0i32;
                for i in from..count {
                    if i + 1 == count {
                        let empty = self.buf.line_start(i) == self.buf.line_end(i);
                        let own = match end {
                            Last::Blank if empty => Some((level, Fold::BLANK)),
                            Last::Level => Some((level, 0)),
                            Last::Ground if empty => Some((GROUND, 0)),
                            Last::AllGround => Some((GROUND, 0)),
                            _ => None,
                        };
                        if let Some((level, marks)) = own {
                            f(i, level, marks);
                            return true;
                        }
                    }
                    let Some(x) = self.syntax.folds.get(i) else { return false };
                    let base = if x.has(Fold::FIXED) { 0 } else { level };
                    if !f(i, base + x.own as i32, x.flags) {
                        return true;
                    }
                    level = base + x.next as i32;
                }
                true
            }
            Folding::Indentation { indented, to_text } => {
                let empty = to_text && count > 1 && self.buf.line_start(count - 1) == self.buf.line_end(count - 1);
                let last = count - 1 - empty as usize;
                let (mut at, (mut level, mut blank, comment)) = (from, self.indent_of(from, indented));
                if (blank || comment) && from > 0 {
                    return true;
                }
                loop {
                    // The next line with code decides about those between.
                    let mut to = at + 1;
                    let mut next = if to > last { (level, blank, false) } else { self.indent_of(to, indented) };
                    if to <= last && next.1 {
                        next.0 = level;
                    }
                    while to < last && (next.1 || next.2) {
                        to += 1;
                        next = self.indent_of(to, indented);
                    }
                    if !f(at, level, if blank { Fold::BLANK } else if level < next.0 { Fold::HEAD } else { 0 }) {
                        return true;
                    }
                    if to > last {
                        if empty && at < count - 1 {
                            f(count - 1, GROUND, 0);
                        }
                        return true;
                    }
                    let between: Vec<_> = (at + 1..to).map(|l| self.indent_of(l, indented)).collect();
                    let after = if to == last && !to_text {
                        between.iter().filter(|b| b.2).map(|b| b.0).fold(level, i32::min)
                    } else {
                        next.0
                    };
                    let deep = level.max(after);
                    let deeper = between.iter().rposition(|b| b.0 > after);
                    for (k, b) in between.iter().enumerate() {
                        let own = if deeper.is_some_and(|d| k <= d) { deep } else { after };
                        if !f(at + 1 + k, own, if b.1 { Fold::BLANK } else { 0 }) {
                            return true;
                        }
                    }
                    (at, level, blank) = (to, next.0, next.1);
                }
            }
        }
    }

    /// Whether `line` heads a region.
    pub fn is_fold_head(&self, line: usize) -> bool {
        if matches!(self.syntax.lexer.as_ref().map(|l| l.folding()), Some(Folding::Levels(_)))
            && !self.syntax.folds.get(line).is_some_and(|f| f.has(Fold::HEAD) || f.has(Fold::MAYBE))
        {
            return false;
        }
        let (mut own, mut marks, mut head) = (0, 0, None);
        self.walk(line, |l, level, m| {
            if l == line {
                (own, marks) = (level, m);
                return m & (Fold::HEAD | Fold::MAYBE) != 0;
            }
            head = Some(level > own || (level == GROUND && marks & Fold::HEAD != 0 && self.fold_level(line).is_some_and(|l| l < 0)) || (marks & Fold::HEAD != 0 && m & Fold::BLANK != 0));
            false
        });
        head.unwrap_or(marks & Fold::HEAD != 0 && line + 1 < self.buf.line_count())
    }

    /// The last line of the region that folds under `line`, when `line` heads one; `None` too while that is not known.
    pub fn fold_end(&self, line: usize) -> Option<usize> {
        if !self.is_fold_head(line) {
            return None;
        }
        let (mut own, mut end, mut blank) = (0, line, false);
        let mut after = None;
        let known = self.walk(line, |l, level, marks| {
            if l == line {
                own = level;
            } else if marks & Fold::BLANK != 0 || level > own || (level == GROUND && self.fold_level(line).is_some_and(|l| l < 0)) {
                (end, blank) = (l, marks & Fold::BLANK != 0);
            } else {
                after = Some(level);
                return false;
            }
            true
        });
        if !known {
            return None;
        }
        // A blank line before one that lies less deep belongs to a region around this one.
        if blank && after.is_some_and(|a| if a == GROUND { self.fold_level(line).is_some_and(|l| l > 0) } else { a < own }) {
            end -= 1;
        }
        (end > line).then_some(end)
    }

    /// The level of a line, from 0.
    fn fold_level(&self, line: usize) -> Option<i32> {
        let mut found = None;
        self.walk(0, |l, level, _| {
            if l == line {
                found = Some(level);
            }
            l < line
        });
        found
    }

    /// The lines that head a region, with the level of each, from 0.
    pub fn fold_heads(&self) -> Vec<(usize, i32)> {
        let mut heads = vec![];
        let mut maybe = None;
        self.walk(0, |l, level, marks| {
            if let Some(own) = maybe.take().filter(|own| level > *own) {
                heads.push((l - 1, own));
            }
            if marks & Fold::HEAD != 0 {
                heads.push((l, level));
            } else if marks & Fold::MAYBE != 0 {
                maybe = Some(level);
            }
            true
        });
        heads
    }

    /// The line that heads the region `line` lies in.
    pub fn fold_parent(&self, line: usize) -> Option<usize> {
        let (mut open, mut found): (Vec<(usize, i32)>, _) = (vec![], None);
        let mut maybe = None;
        self.walk(0, |l, level, marks| {
            if let Some(own) = maybe.take().filter(|own| level > *own) {
                open.push((l - 1, own));
            }
            if l == line {
                found = open.iter().rev().find(|h| h.1 < level).map(|h| h.0);
                return false;
            }
            if marks & Fold::HEAD != 0 {
                // What is not less deep can be nobody's parent any more.
                while open.last().is_some_and(|h| h.1 >= level) {
                    open.pop();
                }
                open.push((l, level));
            } else if marks & Fold::MAYBE != 0 {
                maybe = Some(level);
            }
            true
        });
        found
    }

    // ---- Marks ----

    pub fn bookmarks(&self) -> impl Iterator<Item = usize> + '_ {
        self.bookmarks.keys().copied()
    }
    pub fn has_bookmarks(&self) -> bool {
        !self.bookmarks.is_empty()
    }
    pub fn has_bookmark(&self, line: usize) -> bool {
        self.bookmarks.contains_key(&line)
    }
    pub fn toggle_bookmark(&mut self, line: usize) {
        if line < self.buf.line_count() && self.bookmarks.remove(&line).is_none() {
            self.bookmarks.insert(line, ());
        }
    }
    pub fn add_bookmarks(&mut self, lines: impl IntoIterator<Item = usize>) {
        let n = self.buf.line_count();
        self.bookmarks.extend(lines.into_iter().filter(|&l| l < n).map(|l| (l, ())));
    }
    pub fn clear_bookmarks(&mut self) {
        self.bookmarks.clear();
    }
    /// The next or previous bookmarked line from `line`, going round the ends.
    pub fn bookmark_from(&self, line: usize, forward: bool) -> Option<usize> {
        let b = &self.bookmarks;
        if forward {
            b.range(line + 1..).next().or(b.iter().next())
        } else {
            b.range(..line).next_back().or(b.iter().next_back())
        }
        .map(|(l, _)| *l)
    }
    pub fn change_mark(&self, line: usize) -> Option<ChangeKind> {
        self.changes.get(&line).copied()
    }
    pub fn has_change_marks(&self) -> bool {
        !self.changes.is_empty()
    }
    pub fn set_change_marks(&mut self, marks: impl IntoIterator<Item = (usize, ChangeKind)>) {
        let n = self.buf.line_count();
        self.changes = marks.into_iter().map(|(l, k)| (l.min(n - 1), k)).collect();
    }
}

/// Moves selections through the edits of another view.
pub fn map_selection(s: Selection, edits: &[Edit]) -> Selection {
    // What is put in just before a selection does not become part of it.
    Selection { anchor: map_position(s.anchor, edits, s.anchor >= s.caret), caret: map_position(s.caret, edits, s.caret >= s.anchor) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: usize) -> (Vec<Selection>, usize) {
        (vec![Selection::caret(p)], 0)
    }

    #[test]
    fn undo_joins_typing_and_knows_the_saved_state() {
        let mut d = Document::new("x");
        for (i, c) in ["a", "b", "c"].iter().enumerate() {
            d.apply(&[Edit::new(1 + i, 0, *c)], at(1 + i), at(2 + i), EditKind::Typing);
        }
        assert_eq!(d.text(), "xabc");
        assert!(d.is_modified());
        d.mark_saved();
        d.apply(&[Edit::new(4, 0, "d")], at(4), at(5), EditKind::Typing);
        assert_eq!(d.undo().unwrap(), at(4));
        assert!(!d.is_modified());
        assert_eq!(d.undo().unwrap(), at(1));
        assert_eq!(d.text(), "x");
        assert!(d.is_modified() && !d.can_undo());
        d.redo();
        assert!(!d.is_modified());
        d.undo();
        d.apply(&[Edit::new(0, 0, "z")], at(0), at(1), EditKind::Step);
        d.undo();
        assert!(d.is_modified());
    }

    #[test]
    fn many_edits_undo_as_one() {
        let mut d = Document::new("a b a b");
        d.apply(&[Edit::new(0, 1, "xx"), Edit::new(4, 1, "yyy")], at(0), at(0), EditKind::Step);
        assert_eq!(d.text(), "xx b yyy b");
        d.undo();
        assert_eq!(d.text(), "a b a b");
        d.redo();
        assert_eq!(d.text(), "xx b yyy b");
    }

    /// After any edit, repaired states are those of a fresh lexing.
    #[test]
    fn states_repair() {
        let src = "int a;\n/* c\nd */ int e;\nvoid f() {\n  \"s\";\n}\nint g;\n".repeat(20);
        let mut d = Document::new(&src);
        d.set_language(languages::by_id("cpp").unwrap());
        while d.idle() {}
        let mut x = 7u32;
        for _ in 0..300 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let p = (x >> 8) as usize % (d.buffer().len() + 1);
            let ins = ["/*", "*/", "\n", "{", "x", "", "a\nb\n"][(x >> 5) as usize % 7];
            let del = ((x >> 3) as usize % 5).min(d.buffer().len() - p);
            d.apply(&[Edit::new(p, del, ins)], at(p), at(p), EditKind::Step);
            if x & 64 != 0 {
                d.undo();
            }
            if x & 128 != 0 {
                continue; // edits pile up before the next lexing
            }
            while d.idle() {}
            let mut f = Document::new(&d.text());
            f.set_language(languages::by_id("cpp").unwrap());
            while f.idle() {}
            assert_eq!(f.syntax.states, d.syntax.states);
            assert_eq!(f.syntax.folds, d.syntax.folds);
        }
    }

    #[test]
    fn folds_and_marks() {
        let mut d = Document::new("void f() {\n  if (x) {\n  }\n}\nint a;");
        d.set_language(languages::by_id("cpp").unwrap());
        while d.idle() {}
        assert_eq!((d.fold_end(0), d.fold_end(1), d.fold_end(2)), (Some(3), Some(2), None));
        d.toggle_bookmark(4);
        d.apply(&[Edit::new(0, 0, "\n\n")], at(0), at(2), EditKind::Step);
        assert!(d.has_bookmark(6));
        d.undo();
        assert!(d.has_bookmark(4));
        let mut p = Document::new("def f():\n    a\n\n    b\nc");
        p.set_language(languages::by_id("python").unwrap());
        assert_eq!(p.fold_end(0), Some(3));
        let mut m = Document::new("# a\nx\n## b\ny\n# c");
        m.set_language(languages::by_id("markdown").unwrap());
        while m.idle() {}
        assert_eq!((m.fold_end(0), m.fold_end(2), m.fold_end(4)), (Some(3), Some(3), None));
    }
}
