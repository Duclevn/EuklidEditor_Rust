use crate::document::{map_selection, DocumentRef, EditKind, Eol};
use crate::layout::{LineLayout, Rows};
use crate::paint::EditorTheme;
use crate::Buffer;
use euklid_core::line_commands::{self, Edit, LineTool, Outcome, Selection, TextView};
use euklid_core::{auto_close, markdown_edit};
use euklid_paint::cells::{CellMetrics, CellStyle};
use euklid_paint::{with_text, Rect};
use euklid_syntax::{Class, Token};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;

pub const MAX_SELECTIONS: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// In pixels at 100 %.
    pub font_size: f32,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub show_line_endings: bool,
    pub rulers: Vec<usize>,
    pub auto_close: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            show_whitespace: false,
            show_line_endings: false,
            rulers: vec![],
            auto_close: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    /// The first letter of the line, then its start.
    Home,
    End,
    DocumentStart,
    DocumentEnd,
    PageUp,
    PageDown,
    ParagraphUp,
    ParagraphDown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineCommand {
    MoveUp,
    MoveDown,
    CopyUp,
    CopyDown,
    Delete,
    InsertBelow,
    InsertAbove,
    ExpandSelection,
    ToggleComment,
    Indent,
    Outdent,
}

/// What is under the mouse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Text(usize),
    LineNumber(usize),
    Bookmark(usize),
    Fold(usize),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Mouse {
    pub x: f32,
    pub y: f32,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// 1, 2 for a word, 3 for a line.
    pub clicks: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    /// The selection grows by letters, words (from this range) or lines.
    Letters,
    Words(usize, usize),
    Lines(usize),
    /// Row and cell where a rectangle starts.
    Rectangle(usize, f32),
    /// A press inside the selection: a drag moves the text, a release drops the caret here.
    Text { at: usize, moved: bool },
}

/// The margins left of the text, in pixels.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Gutter {
    pub numbers: f32,
    pub bookmarks: f32,
    pub folds: f32,
    pub changes: f32,
}

impl Gutter {
    pub fn width(&self) -> f32 {
        self.numbers + self.bookmarks + self.folds + self.changes
    }
}

/// What a line of a pane of Compare Files is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiffMark {
    Same,
    Added,
    Removed,
    Changed,
    /// A gap that keeps the other pane's lines level.
    Gap,
}

/// The lines of a pane of Compare Files: the number each has in its own file (0 for a gap) and what it is.
#[derive(Default, Debug)]
pub struct DiffLines {
    pub numbers: Vec<u32>,
    pub marks: Vec<DiffMark>,
}

/// One look at a document: its carets, scrolling and folds.
pub struct View {
    pub(crate) doc: DocumentRef,
    seen: u64,
    pub(crate) sels: Vec<Selection>,
    pub(crate) main: usize,
    /// The cell each caret aims for when it moves up and down.
    goals: Vec<Option<f32>>,
    rectangle: Option<((usize, f32), (usize, f32))>,
    pub(crate) options: Options,
    pub(crate) theme: Rc<EditorTheme>,
    pub(crate) scale: f32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) cell: CellMetrics,
    pub(crate) line_height: f32,
    pub(crate) ascent: f32,
    pub(crate) scroll_x: f32,
    pub(crate) scroll_y: f64,
    pub(crate) folded: BTreeMap<usize, usize>,
    pub(crate) rows: Rows,
    wrap_cells: usize,
    /// The width of a tab the rows were counted with.
    wrap_tab: usize,
    lines: HashMap<usize, Rc<LineLayout>>,
    lines_key: u64,
    /// The widest line painted so far, in cells.
    pub(crate) widest: f32,
    drag: Drag,
    pub(crate) gutter_hover: bool,
    pub(crate) focused: bool,
    pub(crate) preedit: Option<(String, usize)>,
    reveal_when_sized: bool,
    /// The word Ctrl+D chose from a caret: its matches are whole words.
    whole_word: Option<(usize, String)>,
    adjacent: Option<(usize, f32)>,
    pub(crate) highlights: Vec<Range<usize>>,
    pub(crate) scope: Option<Range<usize>>,
    pub(crate) diff: Option<Rc<DiffLines>>,
    pub(crate) pairs: crate::brackets::Brackets,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || (!c.is_ascii() && !c.is_whitespace() && !c.is_ascii_punctuation() && !is_symbol(c))
}
fn is_symbol(c: char) -> bool {
    matches!(c as u32, 0x2000..=0x206F | 0x2190..=0x2BFF | 0x3000..=0x3003 | 0x3008..=0x3020 | 0xFF01..=0xFF0F | 0xFF1A..=0xFF20 | 0x1F000..=0x1FAFF)
}
/// 0 white space, 1 word, 2 punctuation, 3 line break.
fn kind(c: char) -> u8 {
    match c {
        '\n' | '\r' => 3,
        c if c.is_whitespace() => 0,
        c if is_word(c) => 1,
        _ => 2,
    }
}

impl View {
    pub fn new(doc: DocumentRef, options: Options, theme: Rc<EditorTheme>) -> Self {
        let (seen, lines) = {
            let d = doc.borrow();
            (d.revision(), d.buffer().line_count())
        };
        let mut v = Self {
            doc,
            seen,
            sels: vec![Selection::caret(0)],
            main: 0,
            goals: vec![],
            rectangle: None,
            options,
            theme,
            scale: 1.0,
            width: 1,
            height: 1,
            cell: CellMetrics::default(),
            line_height: 18.0,
            ascent: 14.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            folded: BTreeMap::new(),
            rows: Rows::plain(lines),
            wrap_cells: 0,
            wrap_tab: 0,
            lines: HashMap::new(),
            lines_key: 0,
            widest: 0.0,
            drag: Drag::None,
            gutter_hover: false,
            focused: false,
            preedit: None,
            reveal_when_sized: false,
            whole_word: None,
            adjacent: None,
            highlights: vec![],
            scope: None,
            diff: None,
            pairs: Default::default(),
        };
        v.measure();
        v
    }

    pub fn document(&self) -> &DocumentRef {
        &self.doc
    }
    /// Shows another document from its top.
    pub fn set_document(&mut self, doc: DocumentRef) {
        *self = Self {
            scale: self.scale,
            width: self.width,
            height: self.height,
            focused: self.focused,
            ..Self::new(doc, self.options.clone(), self.theme.clone())
        };
        self.measure();
    }
    /// Takes the carets, folds and scrolling of another view of the same document.
    pub fn copy_state(&mut self, o: &View) {
        self.sels = o.sels.clone();
        self.main = o.main;
        self.folded = o.folded.clone();
        self.scroll_x = o.scroll_x;
        self.scroll_y = o.scroll_y;
        self.reflow();
    }

    // ---- Setup ----

    pub fn options(&self) -> &Options {
        &self.options
    }
    pub fn set_options(&mut self, o: Options) {
        if o != self.options {
            let top = self.top_line();
            self.options = o;
            self.measure();
            self.scroll_to_line(top);
        }
    }
    pub fn set_theme(&mut self, t: Rc<EditorTheme>) {
        self.theme = t;
    }
    /// The font family changed: everything is measured anew.
    pub fn fonts_changed(&mut self) {
        self.measure();
    }
    pub fn set_focused(&mut self, on: bool) {
        self.focused = on;
        if !on {
            self.doc.borrow_mut().seal();
            self.preedit = None;
        }
    }
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let old = (self.width, self.scale);
        self.width = width.max(1);
        self.height = height.max(1);
        if scale != self.scale {
            self.scroll_y *= (scale / self.scale) as f64;
            self.scroll_x *= scale / self.scale;
            self.scale = scale;
            self.measure();
        } else if old.0 != self.width && self.options.word_wrap {
            let top = self.top_line();
            self.reflow();
            self.scroll_to_line(top);
        }
        self.clamp_scroll();
        if std::mem::take(&mut self.reveal_when_sized) {
            self.reveal_centered();
        }
    }

    pub(crate) fn cell_style(&self) -> CellStyle {
        CellStyle::new(self.options.font_size * self.scale)
    }
    pub(crate) fn number_style(&self) -> CellStyle {
        CellStyle::new((self.options.font_size - 1.0).max(11.0) * self.scale)
    }

    fn measure(&mut self) {
        let size = self.options.font_size * self.scale;
        self.cell = with_text(|t| t.cell_metrics(euklid_paint::FontKind::Code, size));
        // 1.3 times the font size, but never less than the font needs; what is over stands half above the letters. All of
        // it in whole pixels of a screen at 100 %, as Scintilla counts.
        let k = self.scale;
        let (up, down) = ((self.cell.ascent / k).round(), (self.cell.descent / k).round());
        let more = ((self.options.font_size * 1.3).round() - up - down).max(0.0);
        self.line_height = (up + down + more) * k;
        self.ascent = ((up + (more / 2.0).floor()) * k).round();
        self.lines.clear();
        self.widest = 0.0;
        self.reflow();
    }

    /// The document's own indentation when it was recognised, else the user's.
    pub fn indentation(&self) -> (usize, bool) {
        let g = self.doc.borrow().indentation;
        let width = if g.confident && !g.tabs { g.width } else { self.options.tab_width };
        (width.clamp(1, 16), if g.confident { !g.tabs } else { self.options.insert_spaces })
    }
    pub fn indent_unit(&self) -> String {
        let (w, spaces) = self.indentation();
        if spaces { " ".repeat(w) } else { "\t".into() }
    }

    // ---- Following the document ----

    /// Takes in what happened to the document since this view last looked.
    pub fn sync(&mut self) {
        self.take_in();
        // The first bookmark, a tenth line or another tab width leaves the rows another width.
        if self.options.word_wrap && (self.wrap_cells, self.wrap_tab) != (self.cells_across(), self.indentation().0) {
            let top = self.top_line();
            self.lines.clear();
            self.reflow();
            self.scroll_to_line(top);
        }
    }
    fn take_in(&mut self) {
        let doc = self.doc.clone();
        let d = doc.borrow();
        if d.revision() == self.seen {
            return;
        }
        let steps = d.edits_since(self.seen);
        self.seen = d.revision();
        self.lines.clear();
        self.pairs.clear();
        let count = d.buffer().line_count();
        let Some(steps) = steps else {
            let len = d.buffer().len();
            for s in &mut self.sels {
                *s = Selection { anchor: d.buffer().floor(s.anchor.min(len)), caret: d.buffer().floor(s.caret.min(len)) };
            }
            self.folded.clear();
            drop(d);
            self.join_selections();
            self.reflow();
            return;
        };
        let mut heads = vec![];
        for l in &steps {
            for s in &mut self.sels {
                *s = map_selection(*s, &l.edits);
            }
            if !self.folded.is_empty() && !l.edits.is_empty() {
                let old = std::mem::take(&mut self.folded);
                for (a, b) in old {
                    let shift = |x: usize| (x as isize + l.delta) as usize;
                    if b < l.first {
                        self.folded.insert(a, b);
                    } else if a > l.last {
                        self.folded.insert(shift(a), shift(b));
                    } else if a >= l.first && l.first == l.last && l.delta == 0 && a == l.first {
                        self.folded.insert(a, b); // an edit in the line that is still shown
                        heads.push(a);
                    }
                }
            }
        }
        let len = d.buffer().len();
        for s in &mut self.sels {
            s.anchor = s.anchor.min(len);
            s.caret = s.caret.min(len);
        }
        self.join_selections();
        drop(d);
        // A closed region opens when its first line no longer heads just that.
        heads.retain(|a| self.folded.get(a).is_some_and(|b| self.fold_end(*a) != Some(*b)));
        for a in heads {
            self.folded.remove(&a);
        }
        let d = doc.borrow();
        let plain = !self.options.word_wrap && self.folded.is_empty();
        if plain {
            self.rows.set_plain(count);
            return;
        }
        if self.rows.is_plain() || steps.len() > 8 || !self.folded.is_empty() {
            drop(d);
            self.reflow();
            return;
        }
        let mut from = usize::MAX;
        for (i, l) in steps.iter().enumerate() {
            if l.edits.is_empty() {
                continue;
            }
            let last = (l.last + 1).min(self.rows.rows.len());
            let n = (last as isize + l.delta - l.first as isize).max(0) as usize;
            // The lines are measured in the text as it is now: right for the last step, and the
            // steps before it touch the same lines when they come together (typing).
            let new: Vec<u32> = (l.first..l.first + n).map(|x| if i + 1 == steps.len() && x < count { self.count_rows(d.buffer(), x) } else { 1 }).collect();
            self.rows.rows.splice(l.first.min(last)..last, new);
            from = from.min(l.first);
        }
        if steps.len() > 1 || self.rows.rows.len() != count {
            drop(d);
            self.reflow();
        } else if from != usize::MAX {
            self.rows.rebuild(from);
        }
    }

    fn count_rows(&self, b: &Buffer, line: usize) -> u32 {
        if !self.options.word_wrap {
            return 1;
        }
        let (a, e) = (b.line_start(line), b.line_end(line));
        if e - a <= self.wrap_cells && !b.rope().byte_slice(a..e).bytes().any(|c| c == b'\t' || c >= 0x80) {
            return 1;
        }
        self.layout_of(b.text(a, e)).wraps(self.wrap_cells).len() as u32 + 1
    }

    /// How many cells a wrapped row has, beside the gutter as it is now.
    pub(crate) fn cells_across(&self) -> usize {
        (((self.width as f32 - self.gutter().width() - self.px(6.0) - self.px(14.0)) / self.cell.width) as usize).max(8)
    }

    /// Works out the rows of every line again.
    pub fn reflow(&mut self) {
        let doc = self.doc.clone();
        let d = doc.borrow();
        let b = d.buffer();
        let count = b.line_count();
        self.wrap_cells = self.cells_across();
        self.wrap_tab = self.indentation().0;
        if !self.options.word_wrap && self.folded.is_empty() {
            self.rows.set_plain(count);
            return;
        }
        let mut rows = Vec::with_capacity(count);
        if self.options.word_wrap {
            for (i, l) in b.rope().lines().enumerate() {
                // Bytes bound the cells of a line without tabs from above.
                let quick = l.len_bytes() <= self.wrap_cells && !l.bytes().any(|c| c == b'\t');
                rows.push(if quick { 1 } else { self.count_rows(b, i) });
            }
        } else {
            rows.resize(count, 1);
        }
        for (&a, &e) in &self.folded {
            for r in rows.iter_mut().take(e + 1).skip(a + 1) {
                *r = 0;
            }
        }
        self.rows.rows = rows;
        self.rows.rebuild(0);
        drop(d);
        self.clamp_scroll();
    }

    pub(crate) fn px(&self, dip: f32) -> f32 {
        (dip * self.scale).round()
    }

    /// Makes this view a pane of Compare Files.
    pub fn set_diff(&mut self, lines: DiffLines) {
        self.diff = Some(Rc::new(lines));
    }
    pub(crate) fn gutter(&self) -> Gutter {
        let d = self.doc.borrow();
        let last = self.diff.as_ref().and_then(|d| d.numbers.iter().max().copied());
        let digits = last.map_or(d.buffer().line_count(), |n| n as usize).max(1).ilog10() as usize + 1;
        let w = with_text(|t| t.char_width(euklid_paint::FontKind::Code, self.number_style().size, 400));
        let numbers = ((w * digits.max(3) as f32 / self.scale).round() * self.scale).round() + self.px(8.0);
        if self.diff.is_some() {
            return Gutter { numbers: numbers + self.px(2.0), bookmarks: 0.0, folds: 0.0, changes: self.px(4.0) };
        }
        Gutter {
            numbers,
            bookmarks: if d.has_bookmarks() { self.px(18.0) } else { 0.0 },
            folds: self.px(14.0),
            changes: if d.has_change_marks() { self.px(4.0) } else { 0.0 },
        }
    }
    /// Where the text starts, before scrolling.
    pub(crate) fn text_x(&self) -> f32 {
        self.gutter().width() + self.px(6.0)
    }

    fn layout_of(&self, text: String) -> Rc<LineLayout> {
        LineLayout::new(text, self.indentation().0, self.cell_style(), self.cell.width)
    }
    pub(crate) fn line(&mut self, line: usize) -> Rc<LineLayout> {
        let key = self.indentation().0 as u64;
        if self.lines_key != key || self.lines.len() > 2000 {
            self.lines.clear();
            self.lines_key = key;
        }
        if let Some(l) = self.lines.get(&line) {
            return l.clone();
        }
        let text = self.doc.borrow().buffer().line_text(line);
        let l = self.layout_of(text);
        self.lines.insert(line, l.clone());
        l
    }
    /// The bytes where each row of a line starts.
    pub(crate) fn row_starts(&mut self, line: usize) -> Vec<u32> {
        let mut v = vec![0];
        if self.options.word_wrap {
            v.extend(self.line(line).wraps(self.wrap_cells));
        }
        v
    }

    // ---- Selections ----

    pub fn selections(&self) -> &[Selection] {
        &self.sels
    }
    pub fn main_selection(&self) -> Selection {
        self.sels[self.main]
    }
    pub fn main_index(&self) -> usize {
        self.main
    }
    pub fn has_selection(&self) -> bool {
        self.sels.iter().any(|s| !s.is_empty())
    }

    pub fn set_selections(&mut self, sels: Vec<Selection>, main: usize) {
        self.sync();
        self.put(sels, main);
        self.goals.clear();
        self.rectangle = None;
        self.adjacent = None;
        self.doc.borrow_mut().seal();
    }
    pub fn select(&mut self, anchor: usize, caret: usize) {
        let (a, c) = {
            let d = self.doc.borrow();
            (d.buffer().floor(anchor), d.buffer().floor(caret))
        };
        self.set_selections(vec![Selection::new(a, c)], 0);
        self.reveal();
    }

    /// Carets that an edit elsewhere brought to one place are one: a letter is typed once there.
    fn join_selections(&mut self) {
        if self.sels.len() > 1 {
            let sels = std::mem::take(&mut self.sels);
            self.put(sels, self.main);
        }
    }
    /// Selections that overlap become one; the order they were added in stays.
    fn put(&mut self, sels: Vec<Selection>, main: usize) {
        let main = main.min(sels.len().saturating_sub(1));
        if sels.len() <= 1 {
            self.sels = if sels.is_empty() { vec![Selection::caret(0)] } else { sels };
            self.main = 0;
            return;
        }
        let mut order: Vec<usize> = (0..sels.len()).collect();
        order.sort_by_key(|&i| (sels[i].start(), sels[i].end()));
        let mut merged: Vec<(Selection, usize)> = vec![]; // with the order it was added in
        let mut main_at = 0;
        for i in order {
            let s = sels[i];
            match merged.last_mut() {
                Some((m, first)) if s.start() < m.end() || (s.start() == m.end() && (s.is_empty() || m.is_empty())) => {
                    let (a, b) = (m.start().min(s.start()), m.end().max(s.end()));
                    let forward = if m.is_empty() { s.caret >= s.anchor } else { m.caret >= m.anchor };
                    *m = if forward { Selection::new(a, b) } else { Selection::new(b, a) };
                    *first = (*first).min(i);
                }
                _ => merged.push((s, i)),
            }
            if i == main {
                main_at = merged.len() - 1;
            }
        }
        let main_first = merged[main_at].1;
        merged.sort_by_key(|m| m.1);
        self.main = merged.iter().position(|m| m.1 == main_first).unwrap_or(0);
        self.sels = merged.into_iter().map(|m| m.0).collect();
    }

    /// The text of every selection in document order.
    pub fn selected_texts(&self) -> Vec<String> {
        let d = self.doc.borrow();
        let mut s: Vec<_> = self.sels.iter().filter(|s| !s.is_empty()).collect();
        s.sort_by_key(|s| s.start());
        s.iter().map(|s| d.buffer().text(s.start(), s.end())).collect()
    }
    /// How many characters are selected.
    pub fn selected_chars(&self) -> usize {
        let d = self.doc.borrow();
        let r = d.buffer().rope();
        self.sels.iter().map(|s| r.byte_to_char(s.end()) - r.byte_to_char(s.start())).sum()
    }
    /// Whether the selection is a rectangle, whose text is pasted as a block of columns.
    pub fn is_block(&self) -> bool {
        self.rectangle.is_some()
    }
    /// What Copy puts on the clipboard; `None` when nothing is selected.
    pub fn copy(&self) -> Option<String> {
        if self.is_block() && self.sels.iter().any(|s| !s.is_empty()) {
            // Every row counts, an empty one too.
            let d = self.doc.borrow();
            let mut s = self.sels.clone();
            s.sort_by_key(|s| s.start());
            return Some(s.iter().map(|s| d.buffer().text(s.start(), s.end()) + d.eol.text()).collect());
        }
        let t = self.selected_texts();
        (!t.is_empty()).then(|| t.join(self.doc.borrow().eol.text()))
    }

    pub fn caret_line_column(&mut self) -> (usize, usize) {
        self.sync();
        let caret = self.main_selection().caret;
        let (line, at) = self.line_and_offset(caret);
        (line, self.line(line).x_of(at).round() as usize)
    }
    fn line_and_offset(&self, pos: usize) -> (usize, usize) {
        let d = self.doc.borrow();
        let l = d.buffer().line_at(pos);
        (l, pos - d.buffer().line_start(l))
    }

    // ---- Rows and points ----

    /// The row of a position and its cell on that row.
    pub(crate) fn place(&mut self, pos: usize) -> (usize, f32) {
        let (line, at) = self.line_and_offset(pos);
        let starts = self.row_starts(line);
        let sub = starts.partition_point(|&s| s as usize <= at) - 1;
        let l = self.line(line);
        let first = self.rows.row_of(line);
        if self.rows.of(line) == 0 {
            return (first.saturating_sub(1), 0.0);
        }
        (first + sub, l.x_of(at) - l.x_of(starts[sub] as usize))
    }
    /// The position nearest to a cell of a row.
    fn position_at(&mut self, row: usize, cell: f32) -> usize {
        let (line, sub) = self.rows.line_at(row);
        let starts = self.row_starts(line);
        let sub = sub.min(starts.len() - 1);
        let l = self.line(line);
        let from = starts[sub] as usize;
        let mut at = l.byte_near(l.x_of(from) + cell.max(0.0)).max(from);
        if let Some(&next) = starts.get(sub + 1) {
            if at >= next as usize {
                // The end of a wrapped row is before its last letter's end, or the caret would show on the next one.
                at = self.doc.borrow().buffer().prev_grapheme(self.doc.borrow().buffer().line_start(line) + next as usize)
                    - self.doc.borrow().buffer().line_start(line);
            }
        }
        self.doc.borrow().buffer().line_start(line) + at
    }
    pub fn position_from_point(&mut self, x: f32, y: f32) -> usize {
        self.sync();
        let row = ((y as f64 + self.scroll_y) / self.line_height as f64).floor().max(0.0) as usize;
        if row >= self.rows.total() {
            let r = self.rows.total().saturating_sub(1);
            return self.position_at(r, if y as f64 + self.scroll_y > (r + 1) as f64 * self.line_height as f64 { (x - self.text_x() + self.scroll_x) / self.cell.width } else { 0.0 });
        }
        let cell = (x - self.text_x() + self.scroll_x) / self.cell.width;
        self.position_at(row, cell)
    }
    /// Whether text or a caret stands right of `x` between two heights.
    pub fn text_left(&self) -> f32 {
        self.gutter().width()
    }
    pub fn text_reaches(&mut self, x: f32, top: f32, bottom: f32) -> bool {
        self.sync();
        let row = |y: f32| ((y as f64 + self.scroll_y) / self.line_height as f64).max(0.0) as usize;
        for r in row(top)..=row(bottom).min(self.rows.total().saturating_sub(1)) {
            let line = self.rows.line_at(r).0;
            let (from, to) = (self.doc.borrow().buffer().line_start(line), self.doc.borrow().buffer().line_end(line));
            // Such a line is not laid out for this.
            if to - from > 65536 {
                return true;
            }
            let end = self.position_at(r, f32::MAX);
            let (_, cell) = self.place(end);
            if self.text_x() + cell * self.cell.width - self.scroll_x >= x {
                return true;
            }
        }
        self.visible_carets().iter().any(|c| c.x + c.w >= x && c.bottom() > top && c.y <= bottom)
    }
    pub fn hit(&mut self, x: f32, y: f32) -> Hit {
        self.sync();
        let g = self.gutter();
        if x >= g.width() {
            return Hit::Text(self.position_from_point(x, y));
        }
        let row = ((y as f64 + self.scroll_y) / self.line_height as f64).max(0.0) as usize;
        let line = self.rows.line_at(row).0;
        if x < g.numbers {
            Hit::LineNumber(line)
        } else if x < g.numbers + g.bookmarks {
            Hit::Bookmark(line)
        } else {
            Hit::Fold(line)
        }
    }
    /// The box of the caret, in pixels of the view.
    pub fn caret_rect(&mut self, index: usize) -> Rect {
        self.sync();
        let Some(s) = self.sels.get(index).copied() else { return Rect::new(0.0, 0.0, 0.0, 0.0) };
        self.rect_at(s.caret, index == self.main)
    }
    /// Where a caret at `pos` would stand; behind what is being composed with `composing`.
    fn rect_at(&mut self, pos: usize, composing: bool) -> Rect {
        let (row, mut cell) = self.place(pos);
        if composing {
            if let Some((t, cur)) = self.preedit.clone() {
                let l = self.layout_of(t);
                cell += l.x_of(cur);
            }
        }
        let x = self.text_x() + cell * self.cell.width - self.scroll_x;
        let y = row as f64 * self.line_height as f64 - self.scroll_y;
        {
            let top = y.round();
            Rect::new(x.round(), top as f32, self.px(2.0).max(1.0), ((y + self.line_height as f64).round() - top) as f32)
        }
    }
    /// The box around the main selection, in pixels of the view; as wide as the view when it goes over several rows.
    pub fn selection_rect(&mut self) -> Rect {
        self.sync();
        let s = self.main_selection();
        let (a, b) = (self.rect_at(s.start(), false), self.rect_at(s.end(), false));
        if a.y == b.y { Rect::new(a.x, a.y, b.x - a.x, a.h) } else { Rect::new(0.0, a.y, self.width as f32, b.bottom() - a.y) }
    }
    /// The carets on screen.
    pub fn visible_carets(&mut self) -> Vec<Rect> {
        self.sync();
        let gutter = self.gutter().width();
        let top = (self.scroll_y / self.line_height as f64) as usize;
        let rows = top..top + self.height as usize / self.line_height as usize + 2;
        let (w, h) = (self.width as f32, self.height as f32);
        (0..self.sels.len())
            .filter(|&i| {
                let line = self.line_and_offset(self.sels[i].caret).0;
                let r = self.rows.row_of(line);
                r < rows.end && r + self.rows.of(line).max(1) > rows.start
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|i| self.caret_rect(i))
            .filter(|r| r.x >= gutter && r.x < w && r.bottom() > 0.0 && r.y < h)
            .collect()
    }

    // ---- Scrolling ----

    pub fn scroll(&self) -> (f32, f64) {
        (self.scroll_x, self.scroll_y)
    }
    /// The size of all there is, in pixels: the text can be scrolled until its last line is the last one shown.
    pub fn content_size(&self) -> (f32, f64) {
        let w = if self.options.word_wrap { 0.0 } else { self.text_x() + (self.widest + 2.0) * self.cell.width };
        (w, self.rows.total() as f64 * self.line_height as f64)
    }
    /// The size that the text has beside the bars for scrolling, each of which is there when it is needed.
    pub fn room(&self) -> (f32, f64) {
        let (w, h) = self.content_size();
        let (width, height) = (self.width as f32, self.height as f64);
        let bar = if self.diff.is_some() { 0.0 } else { self.px(12.0) };
        let tall = h > height - if w > width { bar as f64 } else { 0.0 };
        let wide = w > width - if tall { bar } else { 0.0 };
        let tall = tall || wide && h > height - bar as f64;
        ((width - if tall { bar } else { 0.0 }).max(1.0), (height - if wide { bar as f64 } else { 0.0 }).max(1.0))
    }
    pub fn view_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn line_height(&self) -> f32 {
        self.line_height
    }
    pub fn scroll_to(&mut self, x: f32, y: f64) {
        self.scroll_x = x;
        self.scroll_y = y;
        self.clamp_scroll();
    }
    pub fn scroll_by(&mut self, dx: f32, dy: f32) {
        self.scroll_to(self.scroll_x + dx, self.scroll_y + dy as f64);
    }
    fn clamp_scroll(&mut self) {
        let (w, h) = self.content_size();
        let room = self.room();
        self.scroll_x = self.scroll_x.min(w - room.0).max(0.0).round();
        self.scroll_y = self.scroll_y.min(h - room.1).max(0.0).round();
    }
    pub fn top_line(&self) -> usize {
        self.rows.line_at((self.scroll_y / self.line_height as f64) as usize).0
    }
    /// The top line and how far into it the view starts, for scrolling another pane along.
    pub fn top_fraction(&self) -> f64 {
        let row = self.scroll_y / self.line_height as f64;
        let (line, sub) = self.rows.line_at(row as usize);
        line as f64 + (sub as f64 + row.fract()) / self.rows.of(line).max(1) as f64
    }
    pub fn scroll_to_line(&mut self, line: usize) {
        self.scroll_y = self.rows.row_of(line) as f64 * self.line_height as f64;
        self.clamp_scroll();
    }
    pub fn scroll_to_fraction(&mut self, line: f64) {
        let l = line.max(0.0) as usize;
        self.scroll_y = (self.rows.row_of(l) as f64 + line.fract() * self.rows.of(l) as f64) * self.line_height as f64;
        self.clamp_scroll();
    }
    /// Scrolls the main caret into view, by as little as possible.
    pub fn reveal(&mut self) {
        self.sync();
        self.unfold_carets();
        let (row, cell) = self.place(self.main_selection().caret);
        let lh = self.line_height as f64;
        let y = row as f64 * lh;
        let (w, h) = self.room();
        if y < self.scroll_y {
            self.scroll_y = y;
        } else if y + lh > self.scroll_y + h {
            self.scroll_y = y + lh - h;
        }
        let x = cell * self.cell.width;
        let room = (w - self.text_x()).max(self.cell.width * 4.0);
        let side = (self.cell.width * 4.0).min(room / 3.0);
        self.widest = self.widest.max(cell);
        if x - self.scroll_x < 0.0 {
            self.scroll_x = x - side;
        } else if x - self.scroll_x > room - side {
            self.scroll_x = x - room + side;
        }
        self.clamp_scroll();
    }
    /// Scrolls so that the main caret is well inside the view, when it is out of it.
    pub fn reveal_centered(&mut self) {
        self.sync();
        self.unfold_carets();
        let (row, _) = self.place(self.main_selection().caret);
        let y = row as f64 * self.line_height as f64;
        if y < self.scroll_y + self.line_height as f64 || y + 2.0 * self.line_height as f64 > self.scroll_y + self.height as f64 {
            self.scroll_y = y - self.height as f64 / 2.0;
            self.clamp_scroll();
        }
        self.reveal();
    }

    // ---- Folding ----

    fn unfold_carets(&mut self) {
        if self.folded.is_empty() {
            return;
        }
        let lines: Vec<usize> = self.sels.iter().map(|s| self.line_and_offset(s.caret).0).collect();
        let n = self.folded.len();
        self.folded.retain(|&a, &mut b| !lines.iter().any(|&l| l > a && l <= b));
        if self.folded.len() != n {
            self.reflow();
        }
    }
    pub fn is_folded(&self, line: usize) -> bool {
        self.folded.contains_key(&line)
    }
    pub fn toggle_fold(&mut self, line: usize) -> bool {
        self.sync();
        if self.folded.remove(&line).is_none() {
            let Some(end) = self.fold_end(line) else { return false };
            self.folded.insert(line, end);
            self.leave_folds();
        }
        self.reflow();
        true
    }
    fn fold_end(&self, line: usize) -> Option<usize> {
        let mut d = self.doc.borrow_mut();
        let to = (line + 20_000).min(d.buffer().line_count());
        d.lex_to(to, std::time::Duration::from_millis(200));
        loop {
            match d.fold_end(line) {
                // It goes on beyond what is known yet.
                None if d.is_fold_head(line) && d.idle() => {}
                end => return end,
            }
        }
    }
    /// Carets inside a closed region go to the end of the line that heads it.
    fn leave_folds(&mut self) {
        let d = self.doc.borrow();
        let b = d.buffer();
        let mut sels = self.sels.clone();
        for s in &mut sels {
            let l = b.line_at(s.caret);
            if let Some((&a, _)) = self.folded.iter().find(|(&a, &e)| l > a && l <= e) {
                *s = Selection::caret(b.line_end(a));
            }
        }
        drop(d);
        let m = self.main;
        self.put(sels, m);
    }
    /// Closes the region at the caret (the one around it when that is closed), or opens it.
    pub fn fold_at_caret(&mut self, fold: bool) {
        self.sync();
        let line = self.line_and_offset(self.main_selection().caret).0;
        if !fold {
            if self.folded.contains_key(&line) {
                self.toggle_fold(line);
            }
            return;
        }
        let target = if self.fold_end(line).is_some() && !self.folded.contains_key(&line) {
            line
        } else {
            let parent = self.doc.borrow().fold_parent(line);
            let Some(parent) = parent else { return };
            parent
        };
        if !self.folded.contains_key(&target) {
            self.toggle_fold(target);
        }
        self.reveal();
    }
    /// Closes the outermost regions, or opens all.
    pub fn fold_all(&mut self, fold: bool) {
        if fold {
            let mut done = 0;
            self.fold_where(|line, level, end| {
                if level != 0 || line < done {
                    return None;
                }
                done = end + 1;
                Some(true)
            });
        } else {
            self.sync();
            self.folded.clear();
            self.reflow();
            self.reveal();
        }
    }
    /// Closes the regions of one depth and opens the ones around them. Deeper ones stay as they are.
    pub fn fold_to_level(&mut self, level: usize) {
        self.fold_where(|_, own, _| (own < level as i32).then_some(own + 1 == level as i32));
    }
    /// `want` says for a region (line, level, last line) whether it is to be closed; `None` leaves it.
    fn fold_where(&mut self, mut want: impl FnMut(usize, i32, usize) -> Option<bool>) {
        self.sync();
        {
            while self.doc.borrow_mut().idle() {}
            let d = self.doc.borrow();
            for (line, level) in d.fold_heads() {
                let Some(end) = d.fold_end(line) else { continue };
                match want(line, level, end) {
                    Some(true) => {
                        self.folded.insert(line, end);
                    }
                    Some(false) => {
                        self.folded.remove(&line);
                    }
                    None => {}
                }
            }
        }
        self.leave_folds();
        self.reflow();
        self.reveal();
    }

    // ---- Moving ----

    pub fn move_carets(&mut self, m: Motion, extend: bool) {
        self.sync();
        self.doc.borrow_mut().seal();
        self.preedit = None;
        self.rectangle = None;
        self.adjacent = None;
        let vertical = matches!(m, Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown);
        let page = (self.height as usize / self.line_height as usize).saturating_sub(1).max(1);
        let mut sels = self.sels.clone();
        if self.goals.len() != sels.len() || !vertical {
            self.goals = vec![None; sels.len()];
        }
        for (i, s) in sels.iter_mut().enumerate() {
            let to = if vertical {
                let (row, cell) = self.place(s.caret);
                let goal = *self.goals[i].get_or_insert(cell);
                let target = match m {
                    Motion::Up => row.checked_sub(1),
                    Motion::Down => Some(row + 1),
                    Motion::PageUp => Some(row.saturating_sub(page)),
                    _ => Some(row + page),
                };
                let total = self.rows.total();
                match target {
                    None => 0,
                    Some(r) if r >= total && matches!(m, Motion::Down) => s.caret.max(self.doc.borrow().buffer().len()),
                    Some(r) => self.position_at(r.min(total - 1), goal),
                }
            } else if !extend && !s.is_empty() && matches!(m, Motion::Left | Motion::Right) {
                if m == Motion::Left { s.start() } else { s.end() }
            } else {
                self.target(m, s.caret)
            };
            s.caret = to;
            if !extend {
                s.anchor = to;
            }
        }
        if matches!(m, Motion::PageUp | Motion::PageDown) {
            let d = page as f32 * self.line_height;
            self.scroll_by(0.0, if m == Motion::PageUp { -d } else { d });
        }
        let (n, main) = (sels.len(), self.main);
        self.put(sels, main);
        if self.sels.len() != n {
            self.goals.clear();
        }
        self.reveal();
    }

    fn target(&mut self, m: Motion, at: usize) -> usize {
        let doc = self.doc.clone();
        match m {
            Motion::Home | Motion::End => {
                let (line, off) = self.line_and_offset(at);
                let starts = self.row_starts(line);
                let sub = starts.partition_point(|&s| s as usize <= off) - 1;
                let d = doc.borrow();
                let b = d.buffer();
                let start = b.line_start(line);
                if m == Motion::End {
                    return match starts.get(sub + 1) {
                        Some(&n) => b.prev_grapheme(start + n as usize),
                        None => b.line_end(line),
                    };
                }
                let row = start + starts[sub] as usize;
                if sub > 0 {
                    return row;
                }
                let t = b.line_text(line);
                let first = start + t.len() - t.trim_start_matches([' ', '\t']).len();
                if at == first { start } else { first }
            }
            _ => {
                let d = doc.borrow();
                let b = d.buffer();
                match m {
                    Motion::Left => {
                        // Over a closed fold in one go.
                        let to = b.prev_grapheme(at);
                        self.visible(b, to, false)
                    }
                    Motion::Right => {
                        let to = b.next_grapheme(at);
                        self.visible(b, to, true)
                    }
                    Motion::WordLeft => word_left(b, at),
                    Motion::WordRight => word_right(b, at),
                    Motion::DocumentStart => 0,
                    Motion::DocumentEnd => b.len(),
                    Motion::ParagraphUp | Motion::ParagraphDown => {
                        let blank = |l: usize| b.line_end(l) == b.line_start(l);
                        let mut l = b.line_at(at);
                        if m == Motion::ParagraphUp {
                            l = l.saturating_sub(1);
                            while l > 0 && blank(l) {
                                l -= 1;
                            }
                            while l > 0 && !blank(l - 1) {
                                l -= 1;
                            }
                            b.line_start(l)
                        } else {
                            let n = b.line_count();
                            while l < n && !blank(l) {
                                l += 1;
                            }
                            while l < n && blank(l) {
                                l += 1;
                            }
                            if l < n { b.line_start(l) } else { b.len() }
                        }
                    }
                    _ => at,
                }
            }
        }
    }
    fn visible(&self, b: &Buffer, to: usize, forward: bool) -> usize {
        if self.folded.is_empty() {
            return to;
        }
        let l = b.line_at(to);
        match self.folded.iter().find(|(&a, &e)| l > a && l <= e) {
            Some((_, &e)) if forward => if e + 1 < b.line_count() { b.line_start(e + 1) } else { to },
            Some((&a, _)) => b.line_end(a),
            None => to,
        }
    }

    pub fn select_all(&mut self) {
        let len = self.doc.borrow().buffer().len();
        self.set_selections(vec![Selection::new(0, len)], 0);
    }

    /// Grows a rectangle from the main caret by the keyboard.
    pub fn extend_rectangle(&mut self, m: Motion) {
        self.sync();
        let s = self.main_selection();
        let (from, mut to) = match self.rectangle {
            Some(r) => r,
            None => {
                let (a, c) = (self.place(s.anchor), self.place(s.caret));
                (a, c)
            }
        };
        match m {
            Motion::Up => to.0 = to.0.saturating_sub(1),
            Motion::Down => to.0 = (to.0 + 1).min(self.rows.total() - 1),
            Motion::Left => to.1 = (to.1 - 1.0).max(0.0),
            Motion::Right => to.1 += 1.0,
            _ => return,
        }
        self.set_rectangle(from, to);
        self.reveal();
    }
    fn set_rectangle(&mut self, from: (usize, f32), to: (usize, f32)) {
        let (a, b) = (from.0.min(to.0), from.0.max(to.0));
        let mut sels = vec![];
        for row in a..=b.min(a + MAX_SELECTIONS) {
            sels.push(Selection::new(self.position_at(row, from.1), self.position_at(row, to.1)));
        }
        let main = if to.0 >= from.0 { sels.len() - 1 } else { 0 };
        self.goals.clear();
        // Each line keeps its own caret. The end of a wrapped row and the start of the next are one place.
        self.put(sels, main);
        self.rectangle = Some((from, to));
        self.doc.borrow_mut().seal();
    }

    // ---- The mouse ----

    pub fn mouse_down(&mut self, m: Mouse) {
        let hit = self.hit(m.x, m.y);
        self.doc.borrow_mut().seal();
        self.goals.clear();
        self.adjacent = None;
        self.drag = Drag::None;
        let pos = match hit {
            Hit::Bookmark(l) => {
                self.doc.borrow_mut().toggle_bookmark(l);
                return;
            }
            Hit::Fold(l) => {
                self.toggle_fold(l);
                return;
            }
            Hit::LineNumber(l) => {
                let (a, b) = {
                    let d = self.doc.borrow();
                    (d.buffer().line_start(l), d.buffer().line_next(l))
                };
                self.rectangle = None;
                if m.shift {
                    let anchor = self.main_selection().anchor;
                    let from = self.line_and_offset(anchor).0;
                    self.drag = Drag::Lines(from);
                    self.drag_lines(from, l);
                } else {
                    let s = Selection::new(a, b);
                    if m.ctrl { self.add(s) } else { self.put(vec![s], 0) }
                    self.drag = Drag::Lines(l);
                }
                return;
            }
            Hit::Text(p) => p,
        };
        if m.alt {
            let from = if m.shift { self.rectangle.map(|r| r.0) } else { None }.unwrap_or_else(|| self.cell_at(m.x, m.y));
            let to = self.cell_at(m.x, m.y);
            self.set_rectangle(from, to);
            self.drag = Drag::Rectangle(from.0, from.1);
            return;
        }
        self.rectangle = None;
        match m.clicks {
            0 | 1 => {
                if m.shift {
                    let mut s = self.main_selection();
                    s.caret = pos;
                    self.put(vec![s], 0);
                    self.drag = Drag::Letters;
                } else if m.ctrl {
                    // A click on a caret that is there takes it away.
                    if let Some(i) = self.sels.iter().position(|s| s.is_empty() && s.caret == pos) {
                        if self.sels.len() > 1 {
                            self.sels.remove(i);
                            self.main = self.sels.len() - 1;
                            return;
                        }
                    }
                    self.add(Selection::caret(pos));
                    self.drag = Drag::Letters;
                } else if self.sels.iter().any(|s| pos > s.start() && pos < s.end()) {
                    self.drag = Drag::Text { at: pos, moved: false };
                } else {
                    self.put(vec![Selection::caret(pos)], 0);
                    self.drag = Drag::Letters;
                }
            }
            2 => {
                let (a, b) = word_at(self.doc.borrow().buffer(), pos);
                let s = Selection::new(a, b);
                if m.ctrl { self.add(s) } else { self.put(vec![s], 0) }
                self.drag = Drag::Words(a, b);
            }
            _ => {
                let l = self.line_and_offset(pos).0;
                self.drag_lines(l, l);
                self.drag = Drag::Lines(l);
            }
        }
    }
    fn add(&mut self, s: Selection) {
        if self.sels.len() < MAX_SELECTIONS {
            let mut v = std::mem::take(&mut self.sels);
            v.push(s);
            let n = v.len() - 1;
            self.put(v, n);
        }
    }
    fn cell_at(&mut self, x: f32, y: f32) -> (usize, f32) {
        let row = ((y as f64 + self.scroll_y) / self.line_height as f64).max(0.0) as usize;
        let cell = ((x - self.text_x() + self.scroll_x) / self.cell.width).round().max(0.0);
        (row.min(self.rows.total().saturating_sub(1)), cell)
    }
    fn drag_lines(&mut self, from: usize, to: usize) {
        let s = {
            let d = self.doc.borrow();
            let b = d.buffer();
            if to >= from { Selection::new(b.line_start(from), b.line_next(to)) } else { Selection::new(b.line_next(from), b.line_start(to)) }
        };
        self.put(vec![s], 0);
    }
    /// The mouse moved with the button down; it may be outside the view, which then scrolls.
    pub fn mouse_drag(&mut self, x: f32, y: f32) {
        self.sync();
        if self.drag == Drag::None {
            return;
        }
        let lh = self.line_height;
        if y < 0.0 {
            self.scroll_by(0.0, -(lh.max(-y / 4.0)));
        } else if y > self.height as f32 {
            self.scroll_by(0.0, lh.max((y - self.height as f32) / 4.0));
        }
        if !matches!(self.drag, Drag::Lines(_)) {
            let left = self.gutter().width();
            if x > self.width as f32 {
                self.scroll_by(self.cell.width * 2.0, 0.0);
            } else if x < left && self.scroll_x > 0.0 {
                self.scroll_by(-self.cell.width * 2.0, 0.0);
            }
        }
        let y = y.min(self.height as f32 - 1.0).max(0.0);
        let pos = self.position_from_point(x, y);
        match self.drag {
            Drag::Letters => {
                let i = self.main;
                let mut v = self.sels.clone();
                v[i].caret = pos;
                self.put(v, i);
            }
            Drag::Words(a, b) => {
                let (wa, wb) = word_at(self.doc.borrow().buffer(), pos);
                let i = self.main;
                let mut v = self.sels.clone();
                v[i] = if pos < a { Selection::new(b, wa) } else { Selection::new(a, wb.max(b)) };
                self.put(v, i);
            }
            Drag::Lines(from) => {
                let l = self.line_and_offset(pos).0;
                self.drag_lines(from, l);
            }
            Drag::Rectangle(r, c) => {
                let to = self.cell_at(x, y);
                self.set_rectangle((r, c), to);
            }
            Drag::Text { at, .. } => {
                if pos != at {
                    self.drag = Drag::Text { at, moved: true };
                }
            }
            Drag::None => {}
        }
    }
    /// Where dragged text would land, for the caret the app shows there.
    pub fn drop_caret(&mut self, x: f32, y: f32) -> Option<Rect> {
        if !matches!(self.drag, Drag::Text { moved: true, .. }) {
            return None;
        }
        let pos = self.position_from_point(x, y);
        let (row, cell) = self.place(pos);
        let left = self.text_x() + cell * self.cell.width - self.scroll_x;
        Some(Rect::new(left, (row as f64 * self.line_height as f64 - self.scroll_y) as f32, self.px(2.0), self.line_height))
    }
    pub fn mouse_up(&mut self, x: f32, y: f32, copy: bool) {
        if let Drag::Text { at, moved } = self.drag {
            if moved {
                let to = self.position_from_point(x, y);
                self.drop_text(to, copy);
            } else {
                self.put(vec![Selection::caret(at)], 0);
            }
        }
        self.drag = Drag::None;
    }
    pub fn is_dragging(&self) -> bool {
        self.drag != Drag::None
    }
    /// Moves or copies the main selection's text to `to`.
    fn drop_text(&mut self, to: usize, copy: bool) {
        let s = self.main_selection();
        if to > s.start() && to < s.end() || s.is_empty() || self.doc.borrow().read_only {
            return;
        }
        let text = self.doc.borrow().buffer().text(s.start(), s.end());
        let n = text.len();
        let mut edits = vec![Edit::new(to, 0, text)];
        let mut at = to;
        if !copy {
            edits.push(Edit::new(s.start(), n, ""));
            edits.sort_by_key(|e| e.position);
            if s.start() < to {
                at -= n;
            }
        }
        self.commit(edits, vec![Selection::new(at, at + n)], 0, EditKind::Step);
    }
    pub fn set_gutter_hover(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.gutter_hover, on) != on
    }

    // ---- Editing ----

    fn editable(&self) -> bool {
        !self.doc.borrow().read_only
    }

    fn commit(&mut self, edits: Vec<Edit>, sels: Vec<Selection>, main: usize, kind: EditKind) -> bool {
        self.sync();
        let before = (self.sels.clone(), self.main);
        let changed = {
            let mut d = self.doc.borrow_mut();
            d.apply(&edits, before, (sels.clone(), main), kind)
        };
        if !changed {
            return false;
        }
        self.sync();
        self.put(sels, main);
        self.goals.clear();
        self.rectangle = None;
        self.adjacent = None;
        self.whole_word = None;
        self.reveal();
        true
    }
    fn commit_outcome(&mut self, o: Outcome) -> bool {
        if o.edits.is_empty() {
            let moved = o.selections != self.sels;
            if moved {
                self.put(o.selections, o.main);
                self.reveal();
            }
            return moved;
        }
        self.commit(o.edits, o.selections, o.main, EditKind::Step)
    }

    /// One edit for each selection: the range it replaces, the new text and the caret within that.
    fn edit_each(&mut self, kind: EditKind, f: impl Fn(&Buffer, Selection) -> (usize, usize, String, usize)) -> bool {
        self.sync();
        if !self.editable() {
            return false;
        }
        let mut each: Vec<(usize, usize, String, usize, usize)> = {
            let d = self.doc.borrow();
            self.sels.iter().enumerate().map(|(i, s)| { let (a, b, t, c) = f(d.buffer(), *s); (a, b, t, c, i) }).collect()
        };
        each.sort_by_key(|e| (e.0, e.1));
        let mut edits = Vec::with_capacity(each.len());
        let mut sels = vec![Selection::default(); each.len()];
        let mut delta = 0isize;
        let mut end = 0;
        for (a, b, t, c, i) in each {
            // Deletions that meet do not delete the same text twice.
            let a = a.max(end);
            let b = b.max(a);
            end = b;
            let at = (a as isize + delta) as usize;
            sels[i] = Selection::caret(at + c.min(t.len()));
            delta += t.len() as isize - (b - a) as isize;
            edits.push(Edit::new(a, b - a, t));
        }
        let main = self.main;
        if self.commit(edits, sels.clone(), main, kind) {
            return true;
        }
        self.put(sels, main);
        self.reveal();
        false
    }

    /// Typed or committed text, at every caret.
    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.preedit = None;
        self.sync();
        let mut it = text.chars();
        let single = it.next().filter(|_| it.next().is_none());
        if let Some(c) = single {
            if self.pairs() && auto_close::handles(c) && self.type_pair(c) {
                return;
            }
        }
        let plain = !text.contains(['\n', '\r']) && !self.has_selection();
        self.edit_each(if plain { EditKind::Typing } else { EditKind::Step }, |_, s| (s.start(), s.end(), text.into(), text.len()));
        if let Some(c) = single {
            self.reindent_after(c);
        }
    }

    /// Brackets close themselves, but never among raw bytes.
    fn pairs(&self) -> bool {
        self.options.auto_close && !self.doc.borrow().raw()
    }
    fn type_pair(&mut self, c: char) -> bool {
        let doc = self.doc.clone();
        let d = doc.borrow();
        if d.read_only {
            return false;
        }
        let b = d.buffer();
        let act = |s: &Selection| auto_close::decide(c, b.char_before(s.start()), b.char_after(s.end()), !s.is_empty());
        if self.sels.iter().all(|s| act(s) == auto_close::Action::None) {
            return false;
        }
        let mut order: Vec<usize> = (0..self.sels.len()).collect();
        order.sort_by_key(|&i| self.sels[i].start());
        let mut edits = vec![];
        let mut sels = self.sels.clone();
        let mut delta = 0usize;
        let mut minus = 0usize;
        for i in order {
            let s = self.sels[i];
            let at = s.start() + delta - minus;
            match act(&s) {
                auto_close::Action::None => {
                    edits.push(Edit::new(s.start(), s.end() - s.start(), c));
                    sels[i] = Selection::caret(at + c.len_utf8());
                    delta += c.len_utf8();
                    minus += s.end() - s.start();
                }
                auto_close::Action::InsertPair => {
                    edits.push(Edit::new(s.start(), 0, format!("{c}{}", auto_close::closer_for(c).unwrap_or(c))));
                    sels[i] = Selection::caret(at + 1);
                    delta += 2;
                }
                auto_close::Action::Wrap => {
                    edits.push(Edit::new(s.start(), 0, c));
                    edits.push(Edit::new(s.end(), 0, auto_close::closer_for(c).unwrap_or(c)));
                    let n = s.end() - s.start();
                    sels[i] = if s.anchor <= s.caret { Selection::new(at + 1, at + 1 + n) } else { Selection::new(at + 1 + n, at + 1) };
                    delta += 2;
                }
                auto_close::Action::StepOver => sels[i] = Selection::caret(at + 1),
            }
        }
        drop(d);
        let main = self.main;
        if edits.is_empty() {
            self.put(sels, main);
            self.reveal();
        } else {
            self.commit(edits, sels, main, EditKind::Step);
        }
        true
    }

    /// Enter: a new line indented like the ones before it, or the next item of a Markdown list.
    pub fn new_line(&mut self) {
        self.sync();
        if !self.editable() {
            return;
        }
        let eol = self.doc.borrow().eol.text();
        if self.doc.borrow().raw() {
            self.edit_each(EditKind::Step, |_, s| (s.start(), s.end(), eol.into(), eol.len()));
            return;
        }
        if self.doc.borrow().language().id == "markdown" && self.markdown_enter() {
            return;
        }
        let split = self.pairs();
        let indents: HashMap<usize, String> = self.sels.iter().map(|s| (s.start(), self.next_indent(s.start()))).collect();
        self.edit_each(EditKind::Step, |b, s| {
            let ind = &indents[&s.start()];
            let head = format!("{eol}{ind}");
            // The blanks after the caret would push the rest of the line in further.
            let line_end = b.line_end(b.line_at(s.end()));
            let rest = b.text(s.end(), line_end.min(s.end() + 400));
            let blanks = if ind.is_empty() { 0 } else { rest.len() - rest.trim_start_matches([' ', '\t']).len() };
            let n = head.len();
            if split && s.is_empty() && matches!(b.char_before(s.start()), Some('{' | '[' | '(')) && auto_close::is_empty_pair(b.char_before(s.start()), b.char_after(s.end())) {
                let line = b.line_text(b.line_at(s.start()));
                let own = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
                return (s.start(), s.end(), format!("{head}{eol}{own}"), n);
            }
            (s.start(), s.end() + blanks, head, n)
        });
    }

    fn indent_text(&self, cells: usize, (w, spaces): (usize, bool)) -> String {
        if spaces { " ".repeat(cells) } else { "\t".repeat(cells / w) + &" ".repeat(cells % w) }
    }
    /// The indentation of the line that Enter starts at `at`.
    fn next_indent(&self, at: usize) -> String {
        let style = self.indentation();
        let doc = self.doc.clone();
        let mut d = doc.borrow_mut();
        let line = d.buffer().line_at(at);
        let head = d.buffer().text(d.buffer().line_start(line), at);
        let blocks = d.lexer().and_then(|l| l.blocks());
        if blocks.is_none() {
            // The nearest line before with any text in it.
            if !head.is_empty() {
                return head[..head.len() - head.trim_start_matches([' ', '\t']).len()].into();
            }
            let l = (0..line).rev().find(|&l| d.buffer().line_end(l) > d.buffer().line_start(l));
            return l.map(|l| d.buffer().line_text(l)).map_or(String::new(), |t| t[..t.len() - t.trim_start_matches([' ', '\t']).len()].into());
        }
        if head.is_empty() {
            return String::new();
        }
        let cells = block_indent(&mut d, line, Some(&head), style.0);
        self.indent_text(cells, style)
    }

    /// A closing brace alone on its line steps out; an opening one under an `if` steps back in line with it.
    fn reindent_after(&mut self, c: char) {
        let style = self.indentation();
        let doc = self.doc.clone();
        let edit = {
            let mut d = doc.borrow_mut();
            let Some(b) = d.lexer().and_then(|l| l.blocks()) else { return };
            if self.sels.len() != 1 || d.read_only {
                return;
            }
            let is = |s: &str| s.len() == 1 && s.starts_with(c);
            if !is(b.start) && !is(b.end) {
                return;
            }
            let at = self.main_selection().caret;
            let line = d.buffer().line_at(at);
            let start = d.buffer().line_start(line);
            let head = d.buffer().text(start, at - c.len_utf8());
            if line == 0 || !head.chars().all(|c| c == ' ' || c == '\t') {
                return;
            }
            let before = d.buffer().line_text(line - 1);
            if is(b.start) && !matches!(block_state(&mut d, line - 1, &before), Block::Keyword) {
                return;
            }
            let want = block_indent(&mut d, line - 1, None, style.0).saturating_sub(style.0);
            let new = self.indent_text(want, style);
            if new == head {
                return;
            }
            (Edit::new(start, head.len(), new.clone()), start + new.len() + c.len_utf8())
        };
        // Part of the same keystroke.
        self.commit(vec![edit.0], vec![Selection::caret(edit.1)], 0, EditKind::Typing);
    }

    pub fn backspace(&mut self) {
        let pairs = self.pairs();
        let unit = self.indentation().0;
        self.edit_each(EditKind::Deleting, |b, s| {
            if !s.is_empty() {
                return (s.start(), s.end(), String::new(), 0);
            }
            if pairs && auto_close::is_empty_pair(b.char_before(s.caret), b.char_after(s.caret)) {
                return (s.caret - 1, s.caret + 1, String::new(), 0);
            }
            // In the indentation a press takes a whole level of spaces.
            let start = b.line_start(b.line_at(s.caret));
            let head = b.text(start, s.caret);
            if !head.is_empty() && head.bytes().all(|c| c == b' ') {
                let n = match head.len() % unit {
                    0 => unit,
                    n => n,
                };
                return (s.caret - n, s.caret, String::new(), 0);
            }
            (back(b, s.caret), s.caret, String::new(), 0)
        });
    }
    pub fn delete(&mut self) {
        self.edit_each(EditKind::Deleting, |b, s| {
            let end = if s.is_empty() { b.next_grapheme(s.caret) } else { s.end() };
            (s.start(), end, String::new(), 0)
        });
    }
    /// Deletes from each caret to where the motion leads.
    pub fn delete_to(&mut self, m: Motion) {
        self.sync();
        let targets: HashMap<usize, usize> = self
            .sels
            .clone()
            .iter()
            .map(|s| {
                let t = if m == Motion::Home {
                    let d = self.doc.borrow();
                    d.buffer().line_start(d.buffer().line_at(s.caret))
                } else {
                    self.target(m, s.caret)
                };
                (s.caret, t)
            })
            .collect();
        self.edit_each(EditKind::Step, |_, s| {
            let t = if s.is_empty() { targets[&s.caret] } else { s.anchor };
            (s.caret.min(t), s.caret.max(t), String::new(), 0)
        });
    }
    pub fn cut(&mut self) -> Option<String> {
        let t = self.copy()?;
        self.edit_each(EditKind::Step, |_, s| (s.start(), s.end(), String::new(), 0));
        Some(t)
    }
    pub fn paste(&mut self, text: &str) {
        // Pasted line breaks become the document's own.
        let eol = self.doc.borrow().eol.text();
        let clean = text.replace("\r\n", "\n").replace('\r', "\n");
        let clean = if eol == "\n" { clean } else { clean.replace('\n', eol) };
        let lines: Vec<&str> = clean.split(eol).collect();
        // As many lines as there are carets: one for each.
        if self.sels.len() > 1 && lines.len() == self.sels.len() {
            let mut starts: Vec<usize> = self.sels.iter().map(|s| s.start()).collect();
            starts.sort();
            let of: HashMap<usize, &str> = starts.into_iter().zip(lines).collect();
            self.edit_each(EditKind::Step, |_, s| (s.start(), s.end(), of[&s.start()].into(), of[&s.start()].len()));
        } else {
            self.edit_each(EditKind::Step, |_, s| (s.start(), s.end(), clean.clone(), clean.len()));
        }
    }
    /// Pastes the rows of a rectangle under each other, each at the column of the caret.
    pub fn paste_block(&mut self, text: &str) {
        self.sync();
        if !self.editable() {
            return;
        }
        let cleared = self.sels.iter().any(|s| !s.is_empty());
        let first = self.sels.iter().map(|s| s.start()).min().unwrap_or(0);
        if cleared {
            self.edit_each(EditKind::Step, |_, s| (s.start(), s.end(), String::new(), 0));
        }
        let (top, at) = self.line_and_offset(first);
        let cell = self.line(top).x_of(at);
        let (count, eol, len) = {
            let d = self.doc.borrow();
            (d.buffer().line_count(), d.eol.text(), d.buffer().len())
        };
        let clean = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut edits = vec![];
        let mut below = String::new();
        for (i, row) in clean.trim_end_matches('\n').split('\n').enumerate() {
            let line = top + i;
            let pad = |have: f32| if row.is_empty() { String::new() } else { " ".repeat((cell - have).max(0.0).round() as usize) };
            if line >= count {
                below += &format!("{eol}{}{row}", pad(0.0));
                continue;
            }
            let l = self.line(line);
            let o = if i == 0 { at } else { l.byte_near(cell) };
            let start = self.doc.borrow().buffer().line_start(line);
            edits.push(Edit::new(start + o, 0, format!("{}{row}", pad(l.x_of(o)))));
        }
        if !below.is_empty() {
            match edits.last_mut().filter(|e| e.position == len) {
                Some(e) => e.inserted += &below,
                None => edits.push(Edit::new(len, 0, below)),
            }
        }
        if self.commit(edits, vec![Selection::caret(first)], 0, EditKind::Step) && cleared {
            self.doc.borrow_mut().join_last();
        }
    }
    /// Tab: indents the lines of a selection that spans lines, else goes to the next stop.
    pub fn tab(&mut self) {
        self.sync();
        let spans = {
            let d = self.doc.borrow();
            self.sels.iter().any(|s| d.buffer().line_at(s.start()) != d.buffer().line_at(s.end()))
        };
        if spans {
            self.line_command(LineCommand::Indent);
            return;
        }
        let (w, spaces) = self.indentation();
        let cells: HashMap<usize, usize> = self
            .sels
            .clone()
            .iter()
            .map(|s| {
                let (l, o) = self.line_and_offset(s.start());
                (s.start(), self.line(l).x_of(o).round() as usize)
            })
            .collect();
        self.edit_each(EditKind::Step, |_, s| {
            let t = if spaces { " ".repeat(w - cells[&s.start()] % w) } else { "\t".to_string() };
            let n = t.len();
            (s.start(), s.end(), t, n)
        });
    }
    pub fn undo(&mut self) -> bool {
        self.sync();
        let r = self.doc.borrow_mut().undo();
        self.after_history(r)
    }
    pub fn redo(&mut self) -> bool {
        self.sync();
        let r = self.doc.borrow_mut().redo();
        self.after_history(r)
    }
    fn after_history(&mut self, r: Option<(Vec<Selection>, usize)>) -> bool {
        let Some((s, m)) = r else { return false };
        self.preedit = None;
        self.sync();
        // A reload has no carets of its own: they stayed where they were.
        if !s.is_empty() {
            self.put(s, m);
        }
        self.goals.clear();
        self.rectangle = None;
        self.reveal();
        true
    }

    /// The text being composed by an input method, shown at the main caret until it is committed.
    pub fn set_preedit(&mut self, text: &str, cursor: usize) {
        self.sync();
        if text.is_empty() {
            self.preedit = None;
            return;
        }
        if self.has_selection() {
            self.edit_each(EditKind::Step, |_, s| (s.start(), s.end(), String::new(), 0));
        }
        let mut c = cursor.min(text.len());
        while !text.is_char_boundary(c) {
            c -= 1;
        }
        self.preedit = Some((text.into(), c));
        self.reveal();
    }

    // ---- Commands ----

    pub fn line_command(&mut self, c: LineCommand) -> bool {
        self.sync();
        if !self.editable() && c != LineCommand::ExpandSelection {
            return false;
        }
        let unit = self.indent_unit();
        let o = {
            let d = self.doc.borrow();
            let (b, s, m, eol) = (d.buffer(), &self.sels[..], self.main, d.eol.text());
            match c {
                LineCommand::MoveUp => line_commands::move_lines(b, s, m, false),
                LineCommand::MoveDown => line_commands::move_lines(b, s, m, true),
                LineCommand::CopyUp => line_commands::copy_lines(b, s, m, false, eol),
                LineCommand::CopyDown => line_commands::copy_lines(b, s, m, true, eol),
                LineCommand::Delete => line_commands::delete_lines(b, s, m),
                LineCommand::InsertBelow => line_commands::insert_line(b, s, m, false, eol),
                LineCommand::InsertAbove => line_commands::insert_line(b, s, m, true, eol),
                LineCommand::ExpandSelection => line_commands::expand_line_selection(b, s, m),
                LineCommand::ToggleComment => line_commands::toggle_comment(b, s, m, &d.comment()),
                LineCommand::Indent => line_commands::indent_lines(b, s, m, &unit),
                LineCommand::Outdent => line_commands::outdent_lines(b, s, m, self.indentation().0),
            }
        };
        self.commit_outcome(o)
    }
    pub fn line_tool(&mut self, t: LineTool) -> bool {
        self.sync();
        if !self.editable() {
            return false;
        }
        let o = line_commands::line_tool(self.doc.borrow().buffer(), &self.sels, self.main, t);
        self.commit_outcome(o)
    }

    /// Replaces every non-empty selection by a transformed copy; the selections keep covering it.
    pub fn transform_selections(&mut self, texts: Vec<String>) -> bool {
        self.sync();
        let mut order: Vec<usize> = (0..self.sels.len()).filter(|&i| !self.sels[i].is_empty()).collect();
        order.sort_by_key(|&i| self.sels[i].start());
        if order.len() != texts.len() || !self.editable() {
            return false;
        }
        let mut sels = self.sels.clone();
        let mut edits = vec![];
        let mut delta = 0isize;
        for (&i, t) in order.iter().zip(texts) {
            let s = self.sels[i];
            let at = (s.start() as isize + delta) as usize;
            sels[i] = if s.anchor <= s.caret { Selection::new(at, at + t.len()) } else { Selection::new(at + t.len(), at) };
            delta += t.len() as isize - (s.end() - s.start()) as isize;
            if self.doc.borrow().buffer().text(s.start(), s.end()) != t {
                edits.push(Edit::new(s.start(), s.end() - s.start(), t));
            }
        }
        let m = self.main;
        self.commit(edits, sels, m, EditKind::Step)
    }
    pub fn transform_case(&mut self, mode: line_commands::CaseTransform) -> bool {
        let t = self.selected_texts().iter().map(|t| line_commands::transform_case(mode, t)).collect();
        self.transform_selections(t)
    }

    /// Several replacements as one step (Replace All, a formatter). The main caret keeps its text.
    pub fn replace_ranges(&mut self, edits: Vec<Edit>) -> bool {
        self.sync();
        if !self.editable() {
            return false;
        }
        let sels: Vec<Selection> = self.sels.iter().map(|s| map_selection(*s, &edits)).collect();
        let m = self.main;
        self.commit(edits, sels, m, EditKind::Step)
    }

    /// The text as a formatter wrote it, as one step. The caret stays by the letter it is at, and at its height in the view.
    pub fn take_formatted(&mut self, new: &str) -> bool {
        let old = self.doc.borrow().text();
        let same = |a: &mut dyn Iterator<Item = (char, char)>| a.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>();
        let head = same(&mut old.chars().zip(new.chars()));
        let tail = same(&mut old[head..].chars().rev().zip(new[head..].chars().rev()));
        if head + tail == old.len() && old.len() == new.len() {
            return false;
        }
        let blank = |b: u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n');
        let moved = |at: usize| {
            let count = old.as_bytes()[..at].iter().filter(|b| !blank(**b)).count();
            let bytes = new.as_bytes();
            let mut to = match count {
                0 => 0,
                n => bytes.iter().enumerate().filter(|(_, b)| !blank(**b)).nth(n - 1).map_or(new.len(), |(i, _)| i + 1),
            };
            if at == 0 || blank(old.as_bytes()[at - 1]) {
                to += bytes[to..].iter().take_while(|b| blank(**b)).count();
            }
            to
        };
        let s = self.main_selection();
        let (anchor, caret) = (moved(s.anchor), moved(s.caret));
        self.sync();
        let above = self.place(s.caret).0 as f64 * self.line_height as f64 - self.scroll_y;
        if !self.replace_ranges(vec![Edit::new(head, old.len() - head - tail, &new[head..new.len() - tail])]) {
            return false;
        }
        self.select(anchor, caret);
        self.sync();
        self.scroll_y = self.place(self.main_selection().caret).0 as f64 * self.line_height as f64 - above;
        self.clamp_scroll();
        self.reveal();
        true
    }

    /// Every line break becomes `eol`, as one step; new lines use it from now on.
    pub fn convert_eol(&mut self, eol: Eol) -> bool {
        let edits: Vec<Edit> = {
            let d = self.doc.borrow();
            let b = d.buffer();
            (0..b.line_count())
                .filter_map(|l| {
                    let (end, next) = (b.line_end(l), b.line_next(l));
                    (next > end && b.text(end, next) != eol.text()).then(|| Edit::new(end, next - end, eol.text()))
                })
                .collect()
        };
        if !self.editable() {
            return false;
        }
        self.doc.borrow_mut().eol = eol;
        !edits.is_empty() && self.replace_ranges(edits)
    }

    // ---- Several cursors ----

    fn find_from(&self, needle: &str, whole: bool, from: usize, to: usize) -> Option<usize> {
        let d = self.doc.borrow();
        let b = d.buffer();
        find(b, needle, from, to, |p| {
            !whole || (!b.char_before(p).is_some_and(is_word) && !b.char_after(p + needle.len()).is_some_and(is_word))
        })
    }
    /// Ctrl+D: the word at the caret, then its next occurrence.
    pub fn add_next_occurrence(&mut self) {
        self.sync();
        let s = self.main_selection();
        if s.is_empty() {
            let (a, b) = word_at(self.doc.borrow().buffer(), s.caret);
            let t = self.doc.borrow().buffer().text(a, b);
            if t.is_empty() || !t.chars().all(is_word) {
                return;
            }
            let i = self.main;
            let mut v = self.sels.clone();
            v[i] = Selection::new(a, b);
            self.put(v, i);
            self.whole_word = Some((a, t));
            return;
        }
        let needle = self.doc.borrow().buffer().text(s.start(), s.end());
        if self.sels.len() == 1 && self.whole_word != Some((s.start(), needle.clone())) {
            self.whole_word = None;
        }
        if self.sels.len() >= MAX_SELECTIONS {
            return;
        }
        let whole = self.whole_word.is_some();
        let taken: std::collections::HashSet<usize> = self.sels.iter().map(|s| s.start()).collect();
        let len = self.doc.borrow().buffer().len();
        for (from, to) in [(s.end(), len), (0, s.end())] {
            let mut p = from;
            while let Some(f) = self.find_from(&needle, whole, p, to) {
                if !taken.contains(&f) {
                    let keep = self.whole_word.take();
                    self.add(Selection::new(f, f + needle.len()));
                    self.whole_word = keep;
                    self.reveal();
                    return;
                }
                p = f + needle.len().max(1);
            }
        }
    }
    pub fn select_all_occurrences(&mut self) {
        self.sync();
        if self.main_selection().is_empty() {
            self.add_next_occurrence();
            if self.main_selection().is_empty() {
                return;
            }
        }
        let s = self.main_selection();
        let needle = self.doc.borrow().buffer().text(s.start(), s.end());
        let whole = self.whole_word == Some((s.start(), needle.clone()));
        let len = self.doc.borrow().buffer().len();
        let (mut v, mut p, mut main) = (vec![], 0, 0);
        while let Some(f) = self.find_from(&needle, whole, p, len) {
            if f == s.start() {
                main = v.len();
            }
            v.push(Selection::new(f, f + needle.len()));
            p = f + needle.len();
            if v.len() >= MAX_SELECTIONS {
                break;
            }
        }
        if !v.is_empty() {
            self.set_selections(v, main);
        }
    }
    /// Takes away the cursor added last; false when only one is left.
    pub fn remove_last_cursor(&mut self) -> bool {
        if self.sels.len() <= 1 {
            return false;
        }
        self.sels.pop();
        self.main = self.sels.len() - 1;
        self.goals.clear();
        self.rectangle = None;
        self.reveal();
        true
    }
    /// Escape: back to one cursor, then to no selection. False when there was nothing to do.
    pub fn escape(&mut self) -> bool {
        let s = self.main_selection();
        if self.sels.len() > 1 {
            self.set_selections(vec![s], 0);
        } else if !s.is_empty() {
            self.set_selections(vec![Selection::caret(s.caret)], 0);
        } else {
            return false;
        }
        true
    }
    pub fn add_cursor_vertically(&mut self, down: bool) {
        self.sync();
        let caret = self.main_selection().caret;
        let (line, at) = self.line_and_offset(caret);
        let count = self.doc.borrow().buffer().line_count();
        let target = if down { line + 1 } else { line.wrapping_sub(1) };
        if target >= count {
            return;
        }
        let cell = match self.adjacent {
            Some((p, c)) if p == caret => c,
            _ => self.line(line).x_of(at),
        };
        let l = self.line(target);
        let pos = self.doc.borrow().buffer().line_start(target) + l.byte_near(cell);
        match self.sels.iter().position(|s| s.caret == pos) {
            Some(i) => self.main = i,
            None => self.add(Selection::caret(pos)),
        }
        self.goals.clear();
        self.reveal();
        self.adjacent = Some((pos, cell));
    }
    pub fn add_cursors_at_line_ends(&mut self) {
        self.sync();
        let (v, main) = {
            let d = self.doc.borrow();
            let b = d.buffer();
            let (mut v, mut main) = (vec![], 0);
            for (i, s) in self.sels.iter().enumerate() {
                let first = b.line_at(s.start());
                let mut last = b.line_at(s.end());
                if last > first && s.end() == b.line_start(last) {
                    last -= 1;
                }
                for l in first..=last {
                    if v.len() >= MAX_SELECTIONS {
                        break;
                    }
                    let e = b.line_end(l);
                    if i == self.main {
                        main = v.len();
                    }
                    v.push(Selection::caret(if l == last && !s.is_empty() { e.min(s.end()) } else { e }));
                }
            }
            (v, main)
        };
        self.set_selections(v, main);
    }

    pub(crate) fn seen(&self) -> u64 {
        self.seen
    }
    /// The cell a position stands in, counted from the start of its line.
    pub(crate) fn cell_of(&mut self, pos: usize) -> usize {
        let (line, at) = self.line_and_offset(pos);
        self.line(line).x_of(at).round() as usize
    }
    /// How far a line is indented, in cells.
    pub(crate) fn indent_cells(&mut self, line: usize) -> usize {
        if line >= self.doc.borrow().buffer().line_count() {
            return 0;
        }
        let l = self.line(line);
        l.x_of(l.text.len() - l.text.trim_start_matches([' ', '\t']).len()).round() as usize
    }

    // ---- Markdown ----

    fn markdown_enter(&mut self) -> bool {
        let s = self.main_selection();
        if self.sels.len() != 1 || !s.is_empty() {
            return false;
        }
        let (start, end, line, fence, eol) = {
            let d = self.doc.borrow();
            let b = d.buffer();
            let l = b.line_at(s.caret);
            let (a, e) = (b.line_start(l), b.line_end(l));
            if s.caret != e && !b.text(s.caret, e).trim().is_empty() && s.caret == a {
                return false;
            }
            (a, e, b.text(a, s.caret), markdown_edit::ends_inside_fence(&b.text(0, a)), d.eol.text())
        };
        match markdown_edit::enter_at(&line, fence) {
            markdown_edit::Enter::None => false,
            markdown_edit::Enter::EndList if s.caret == end => self.commit(vec![Edit::new(start, end - start, "")], vec![Selection::caret(start)], 0, EditKind::Step),
            markdown_edit::Enter::EndList => false,
            markdown_edit::Enter::Continue(m) => {
                let t = format!("{eol}{m}");
                let at = s.caret + t.len();
                self.commit(vec![Edit::new(s.caret, 0, t)], vec![Selection::caret(at)], 0, EditKind::Step)
            }
        }
    }
    /// The lines the main selection touches.
    fn selected_lines(&self) -> (usize, usize) {
        let s = self.main_selection();
        let d = self.doc.borrow();
        let b = d.buffer();
        let first = b.line_at(s.start());
        let mut last = b.line_at(s.end());
        if last > first && s.end() == b.line_start(last) {
            last -= 1;
        }
        (first, last)
    }
    /// Rewrites whole lines; the caret keeps its distance from the end of its line.
    fn rewrite_lines(&mut self, first: usize, new: Vec<String>) -> bool {
        let caret = self.main_selection().caret;
        let (edits, at) = {
            let d = self.doc.borrow();
            let b = d.buffer();
            let line = b.line_at(caret);
            let from_end = b.line_end(line) - caret;
            let mut edits = vec![];
            let mut delta = 0isize;
            let mut at = caret;
            for (i, t) in new.iter().enumerate() {
                let l = first + i;
                let (a, e) = (b.line_start(l), b.line_end(l));
                let old = e - a;
                if l == line {
                    let mut p = t.len().saturating_sub(from_end);
                    while !t.is_char_boundary(p) {
                        p -= 1;
                    }
                    at = (a as isize + delta) as usize + p;
                }
                if b.text(a, e) != *t {
                    edits.push(Edit::new(a, old, t.clone()));
                    delta += t.len() as isize - old as isize;
                }
            }
            if line >= first + new.len() {
                at = (caret as isize + delta) as usize;
            }
            (edits, at)
        };
        self.commit(edits, vec![Selection::caret(at)], 0, EditKind::Step)
    }
    fn map_lines(&mut self, f: impl Fn(&str) -> String) -> bool {
        self.sync();
        if self.doc.borrow().language().id != "markdown" || !self.editable() {
            return false;
        }
        let (a, b) = self.selected_lines();
        let new = (a..=b).map(|l| f(&self.doc.borrow().buffer().line_text(l))).collect();
        self.rewrite_lines(a, new)
    }
    pub fn markdown_toggle_tasks(&mut self) -> bool {
        self.map_lines(markdown_edit::toggle_task)
    }
    pub fn markdown_shift_headings(&mut self, delta: i32) -> bool {
        self.map_lines(|l| markdown_edit::shift_heading(l, delta))
    }
    /// `Err` with a reason when the table was left alone, empty when there is none at the caret.
    pub fn markdown_format_table(&mut self) -> Result<bool, String> {
        self.sync();
        let line = self.line_and_offset(self.main_selection().caret).0;
        let lines: Vec<String> = {
            let d = self.doc.borrow();
            (0..d.buffer().line_count()).map(|l| d.buffer().line_text(l)).collect()
        };
        let t = markdown_edit::format_table(&lines, line)?;
        Ok(self.rewrite_lines(t.first, t.lines))
    }

    // ---- Search highlights and bookmarks ----

    /// Ranges shown as matches of the Find bar.
    pub fn set_highlights(&mut self, r: Vec<Range<usize>>) {
        self.highlights = r;
    }
    /// The part of the text the Find bar is limited to.
    pub fn set_scope(&mut self, r: Option<Range<usize>>) {
        self.scope = r;
    }
    pub fn go_to_bookmark(&mut self, forward: bool) -> bool {
        self.sync();
        let line = self.line_and_offset(self.main_selection().caret).0;
        let Some(l) = self.doc.borrow().bookmark_from(line, forward) else { return false };
        let at = self.doc.borrow().buffer().line_start(l);
        self.select(at, at);
        self.reveal_centered();
        true
    }
    pub fn go_to(&mut self, line: usize, column: usize) {
        // Before the first size there is no place to scroll to.
        self.reveal_when_sized = self.width <= 1;
        self.sync();
        let at = {
            let d = self.doc.borrow();
            let b = d.buffer();
            let l = line.min(b.line_count() - 1);
            let t = b.line_text(l);
            b.line_start(l) + t.char_indices().nth(column).map_or(t.len(), |c| c.0)
        };
        self.select(at, at);
        self.reveal_centered();
    }
}

fn indent_cells(text: &str, w: usize) -> usize {
    text.chars().take_while(|c| matches!(c, ' ' | '\t')).fold(0, |x, c| if c == '\t' { (x / w + 1) * w } else { x + 1 })
}

/// The indentation of what follows `line` (whose text up to the caret may be given).
fn block_indent(d: &mut crate::Document, line: usize, head: Option<&str>, unit: usize) -> usize {
    d.lex_to(line, crate::document::SLICE);
    for l in (line.saturating_sub(20)..=line).rev() {
        let text = match head {
            Some(h) if l == line => h.to_string(),
            _ => d.buffer().line_text(l),
        };
        match block_state(d, l, &text) {
            Block::None => continue,
            Block::Start => return indent_cells(&text, unit) + unit,
            Block::End => return indent_cells(&text, unit),
            Block::Keyword => return indent_cells(&text, unit) + if l == line { unit } else { 0 },
        }
    }
    indent_cells(&head.map_or_else(|| d.buffer().line_text(line), str::to_string), unit)
}

enum Block {
    None,
    Start,
    End,
    Keyword,
}

/// Whether a line opens or closes a block, going by what is code in it.
fn block_state(d: &mut crate::Document, line: usize, text: &str) -> Block {
    let Some(bl) = d.lexer().and_then(|l| l.blocks()) else { return Block::None };
    let mut toks: Vec<Token> = vec![];
    d.tokens(line, text, &mut toks);
    let t = text.as_bytes();
    let is_words = bl.start.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
    let want = if is_words { Class::Keyword } else { Class::Operator };
    let last = |w: &str| -> Option<usize> {
        if w.is_empty() {
            return None;
        }
        toks.iter()
            .filter(|k| k.class == want)
            .flat_map(|k| {
                let s = &t[k.start as usize..k.end as usize];
                let base = k.start as usize;
                (0..s.len()).filter(move |&i| s[i..].starts_with(w.as_bytes()) && (!is_words || s.len() == w.len())).map(move |i| base + i)
            })
            .last()
    };
    let (start, end) = (last(bl.start), last(bl.end));
    if let (Some(s), true) = (start, bl.end.is_empty()) {
        // Python's colon counts only at the end of the code of its line.
        let rest = toks.iter().any(|k| k.start as usize > s && k.class != Class::Comment);
        let plain = text[s + 1..].split('#').next().is_some_and(|r| !r.trim().is_empty());
        return if rest || plain { Block::None } else { Block::Start };
    }
    match (start, end) {
        (Some(a), Some(b)) => if a > b { Block::Start } else { Block::End },
        (Some(_), None) => Block::Start,
        (None, Some(_)) => Block::End,
        _ => {
            let word = toks.iter().any(|k| k.class == Class::Keyword && bl.keywords.split(' ').any(|w| w.as_bytes() == &t[k.start as usize..k.end as usize]));
            if word { Block::Keyword } else { Block::None }
        }
    }
}

/// What Backspace takes: one character, so that input methods which send Backspace can take back
/// a mark on its own; an emoji goes whole.
fn back(b: &Buffer, at: usize) -> usize {
    let g = b.prev_grapheme(at);
    let one = b.prev_char(at);
    if g == one {
        return g;
    }
    let mark = b.char_before(at).is_some_and(|c| matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x0E31..=0x0E4E));
    if mark { one } else { g }
}

/// The word, the run of blanks or the punctuation around a position.
pub fn word_at(b: &Buffer, at: usize) -> (usize, usize) {
    let line = b.line_at(at);
    let (start, end) = (b.line_start(line), b.line_end(line));
    let at = at.min(end);
    let after = if at < end { b.char_after(at).map(kind) } else { None };
    let before = if at > start { b.char_before(at).map(kind) } else { None };
    let k = match (before, after) {
        (Some(1), a) if a != Some(1) => 1,
        (_, Some(a)) => a,
        (Some(b), None) => b,
        _ => return (at, at),
    };
    let (mut a, mut e) = (at, at);
    while a > start && b.char_before(a).map(kind) == Some(k) {
        a = b.prev_char(a);
    }
    while e < end && b.char_after(e).map(kind) == Some(k) {
        e = b.next_char(e);
    }
    (a, e)
}

fn word_right(b: &Buffer, mut at: usize) -> usize {
    let Some(k) = b.char_after(at).map(kind) else { return at };
    if k == 3 {
        at = b.next_char(at);
    } else if k != 0 {
        while b.char_after(at).map(kind) == Some(k) {
            at = b.next_grapheme(at);
        }
    }
    while b.char_after(at).map(kind) == Some(0) {
        at = b.next_char(at);
    }
    at
}
fn word_left(b: &Buffer, mut at: usize) -> usize {
    if b.char_before(at).map(kind) == Some(3) {
        return b.prev_char(at);
    }
    while b.char_before(at).map(kind) == Some(0) {
        at = b.prev_char(at);
    }
    let Some(k) = b.char_before(at).map(kind).filter(|&k| k != 3) else { return at };
    while b.char_before(at).map(kind) == Some(k) {
        at = b.prev_grapheme(at);
    }
    at
}

/// The first place in `from..to` where `needle` stands and `ok` holds.
pub fn find(b: &Buffer, needle: &str, from: usize, to: usize, ok: impl Fn(usize) -> bool) -> Option<usize> {
    let n = needle.as_bytes();
    if n.is_empty() || from >= to {
        return None;
    }
    // Over chunk edges by keeping the tail of the chunk before.
    let mut tail: Vec<u8> = vec![];
    let mut at = from;
    for c in b.rope().byte_slice(from..to).chunks() {
        let c = c.as_bytes();
        if !tail.is_empty() {
            let base = at - tail.len();
            let mut join = tail.clone();
            join.extend_from_slice(&c[..c.len().min(n.len() - 1)]);
            let mut i = 0;
            while i + n.len() <= join.len() && i < tail.len() {
                if join[i..].starts_with(n) && ok(base + i) {
                    return Some(base + i);
                }
                i += 1;
            }
        }
        let mut i = 0;
        while let Some(p) = c[i..].iter().position(|&x| x == n[0]) {
            i += p;
            if c[i..].starts_with(n) && ok(at + i) {
                return Some(at + i);
            }
            i += 1;
        }
        at += c.len();
        tail.extend_from_slice(c);
        let keep = tail.len().min(n.len() - 1);
        tail.drain(..tail.len() - keep);
    }
    None
}
