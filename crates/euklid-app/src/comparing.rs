//! Compare Files: two texts side by side over the editors, equal lines level with each other.
use crate::app::{with, App, Place};
use crate::board::Board;
use crate::documents::FileRef;
use crate::{CompareInfo, Model, Scroller};
use euklid_core::diff::{self, Difference, Kind, Stopped};
use euklid_core::encoding::{self, Format};
use euklid_core::languages;
use euklid_core::line_commands::TextView;
use euklid_edit::{DiffLines, DiffMark, Document, Mouse, View};
use slint::private_unstable_api::re_exports::KeyboardModifiers;
use slint::ComponentHandle;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Larger files aren't compared.
pub const MOST_BYTES: usize = 5 << 20;

/// One side: a text as it is here, or a file to read.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub title: String,
    pub path: Option<PathBuf>,
    pub unsaved: bool,
    pub text: Option<(String, Format)>,
    pub too_large: bool,
}

/// What the work in the background gives back.
struct Outcome {
    texts: [(String, Format); 2],
    result: Result<Laid, String>,
}
struct Laid {
    text: [String; 2],
    lines: [DiffLines; 2],
    starts: Vec<usize>,
    count: usize,
    removed: usize,
    added: usize,
    note: String,
}

pub struct Compare {
    /// Where the keys were before.
    back: Place,
    sources: [Source; 2],
    texts: Option<[(String, Format); 2]>,
    pub views: [View; 2],
    size: [(f32, f32); 2],
    boards: [Board; 2],
    starts: Vec<usize>,
    current: Option<usize>,
    ignore_spaces: bool,
    stop: Arc<AtomicBool>,
    summary: String,
    totals: String,
    notice: String,
    ready: bool,
    failed: bool,
    pub dirty: bool,
}

impl Drop for Compare {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn lines_of(n: usize) -> String {
    if n == 1 { "1 line".into() } else { format!("{n} lines") }
}

fn read(s: &Source) -> Result<(String, Format), String> {
    let large = || format!("{} is larger than 5 MiB; Compare Files handles smaller files.", s.title);
    if s.too_large {
        return Err(large());
    }
    let (text, format) = match (&s.text, &s.path) {
        (Some(t), _) => t.clone(),
        (None, Some(p)) => {
            let size = std::fs::metadata(p).map_err(|e| format!("{} could not be opened: {e}", s.title))?.len();
            if size > MOST_BYTES as u64 {
                return Err(large());
            }
            encoding::decode(std::fs::read(p).map_err(|e| format!("{} could not be read: {e}", s.title))?)
        }
        _ => Default::default(),
    };
    if format.kind == encoding::Kind::Raw {
        return Err(format!("{} is binary (or not valid text); open it in the editor to look at it.", s.title));
    }
    Ok((text, format))
}

fn lay_out(texts: &[(String, Format); 2], ignore_spaces: bool, stop: &AtomicBool) -> Result<Laid, String> {
    let (a, b) = (diff::split_lines(&texts[0].0), diff::split_lines(&texts[1].0));
    let d: Difference = diff::compare(&a, &b, ignore_spaces, Some(stop)).map_err(|e| match e {
        Stopped::TooDifferent => "The files are too different to compare line by line.".to_owned(),
        Stopped::Cancelled => String::new(),
    })?;
    let (rows, starts) = diff::rows(&d);
    let mut text = [String::with_capacity(texts[0].0.len()), String::with_capacity(texts[1].0.len())];
    let mut lines = [DiffLines::default(), DiffLines::default()];
    for (i, r) in rows.iter().enumerate() {
        let marks = match r.kind {
            Kind::Equal => [DiffMark::Same; 2],
            Kind::Changed => [DiffMark::Changed; 2],
            _ => [DiffMark::Removed, DiffMark::Added],
        };
        for (side, (at, all)) in [(r.left, &a), (r.right, &b)].into_iter().enumerate() {
            if i > 0 {
                text[side].push('\n');
            }
            text[side].push_str(at.map_or("", |l| all[l]));
            lines[side].numbers.push(at.map_or(0, |l| l as u32 + 1));
            lines[side].marks.push(if at.is_some() { marks[side] } else { DiffMark::Gap });
        }
    }
    let note = diff::other_differences(&texts[0].0, texts[0].1, &texts[1].0, texts[1].1);
    Ok(Laid { text, lines, starts, count: d.count, removed: d.removed, added: d.added, note })
}

impl App {
    /// The text of an open file, its unsaved changes included.
    pub fn compare_source(&self, f: &FileRef) -> Source {
        let f = f.borrow();
        let doc = f.doc.borrow();
        let b = doc.buffer();
        let too_large = b.len() > MOST_BYTES;
        Source {
            title: f.name(),
            path: f.path.clone(),
            unsaved: f.modified(),
            text: (!too_large).then(|| (b.text(0, b.len()), f.format)),
            too_large,
        }
    }
    fn source_of_path(&self, p: &std::path::Path) -> Source {
        match self.files().into_iter().find(|f| f.borrow().path.as_deref() == Some(p)) {
            Some(f) => self.compare_source(&f),
            None => Source { title: p.file_name().unwrap_or_default().to_string_lossy().into_owned(), path: Some(p.into()), ..Default::default() },
        }
    }

    /// The command: this file against another open one or one on disk.
    pub fn compare_files(&mut self) {
        let here = self.active_tab().map(|t| t.file.clone());
        match here {
            Some(f) if f.borrow().binary.is_none() => self.open_palette(crate::palette::Kind::Compare),
            _ => self.pick(self.dialog_at("Compare Files: choose the first file", None), crate::app::Pick::File, |a, first| {
                let left = a.source_of_path(&first[0]);
                a.compare_with_disk(left);
            }),
        }
    }
    pub fn compare_with_disk(&mut self, left: Source) {
        let d = self.dialog_at(&format!("Compare {} with", left.title), left.path.as_deref());
        self.pick(d, crate::app::Pick::File, move |a, p| {
            let mut right = a.source_of_path(&p[0]);
            if left.unsaved && left.path.as_ref().is_some_and(|l| euklid_core::files::identity(l) == euklid_core::files::identity(&p[0])) {
                // The same file with changes: what is here against what is on disk.
                right = Source { title: format!("{} (on disk)", left.title), path: Some(p[0].clone()), ..Default::default() };
            }
            a.open_compare(left, right);
        });
    }
    pub fn compare_before_reload(&mut self) {
        let Some(f) = self.active_tab().map(|t| t.file.clone()) else { return };
        let before = f.borrow().before_reload.clone();
        let Some(text) = before else { return self.say("Nothing to compare: this file has not been read again from disk.") };
        let left = Source { title: format!("{} before reload", f.borrow().name()), text: Some((*text).clone()), ..Default::default() };
        self.open_compare(left, self.compare_source(&f));
    }

    fn compare_options(&self) -> euklid_edit::Options {
        euklid_edit::Options { word_wrap: false, rulers: vec![], ..self.options() }
    }
    /// Another theme, font or tab width.
    pub fn compare_look(&mut self) {
        let options = self.compare_options();
        if let Some(c) = &mut self.compare {
            for v in &mut c.views {
                v.set_options(options.clone());
                v.set_theme(self.editor_theme.clone());
            }
            c.dirty = true;
        }
    }
    /// Whether both sides are here to be judged.
    pub fn compare_is_ready(&self) -> bool {
        self.compare.as_ref().is_some_and(|c| c.ready && !c.failed)
    }

    pub fn open_compare(&mut self, left: Source, right: Source) {
        let options = self.compare_options();
        let view = |s: &Source| {
            let mut doc = Document::new("");
            doc.set_language(languages::shown_for_path(&s.path.as_ref().map_or(s.title.clone(), |p| p.to_string_lossy().into_owned())));
            doc.read_only = true;
            let mut v = View::new(doc.shared(), options.clone(), self.editor_theme.clone());
            v.set_diff(DiffLines::default());
            v
        };
        let views = [view(&left), view(&right)];
        let size = self.compare.as_ref().map_or([(0.0, 0.0); 2], |c| c.size);
        let ignore_spaces = self.compare.as_ref().is_some_and(|c| c.ignore_spaces);
        let back = self.compare.as_ref().map_or(self.place, |c| c.back);
        self.compare = Some(Compare {
            boards: Default::default(),
            back,
            sources: [left, right],
            texts: None,
            views,
            size,
            starts: vec![],
            current: None,
            ignore_spaces,
            stop: Arc::default(),
            summary: "Comparing…".into(),
            totals: String::new(),
            notice: String::new(),
            ready: false,
            failed: false,
            dirty: true,
        });
        self.start_compare();
        self.ui.global::<Model>().set_compare_open(true);
        self.focus(Place::Compare(1));
    }

    fn start_compare(&mut self) {
        let Some(c) = &mut self.compare else { return };
        c.stop.store(true, Ordering::Relaxed);
        c.stop = Arc::new(AtomicBool::new(false));
        c.ready = false;
        let (stop, sources, texts, ignore) = (c.stop.clone(), c.sources.clone(), c.texts.take(), c.ignore_spaces);
        std::thread::spawn(move || {
            let texts = match texts {
                Some(t) => Ok(t),
                None => read(&sources[0]).and_then(|a| Ok([a, read(&sources[1])?])),
            };
            let out = match texts {
                Ok(texts) => Outcome { result: lay_out(&texts, ignore, &stop), texts },
                Err(e) => Outcome { texts: Default::default(), result: Err(e) },
            };
            let _ = slint::invoke_from_event_loop(move || with(move |a| a.compared(&stop, out)));
        });
        self.touch_compare();
    }

    fn compared(&mut self, stop: &Arc<AtomicBool>, out: Outcome) {
        let review = self.reviews() > 0;
        let Some(c) = self.compare.as_mut().filter(|c| Arc::ptr_eq(&c.stop, stop)) else { return };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        c.ready = true;
        c.starts.clear();
        c.current = None;
        c.notice.clear();
        c.totals.clear();
        match out.result {
            Err(e) => {
                c.failed = true;
                c.summary = e;
                for v in &mut c.views {
                    v.document().borrow_mut().reset("");
                    v.set_diff(DiffLines::default());
                }
            }
            Ok(l) => {
                c.texts = Some(out.texts);
                c.starts = l.starts;
                for ((v, text), lines) in c.views.iter_mut().zip(&l.text).zip(l.lines) {
                    v.document().borrow_mut().reset(text);
                    v.sync();
                    v.set_diff(lines);
                    v.scroll_to(0.0, 0.0);
                    v.select(0, 0);
                }
                c.totals = format!("{} removed, {} added in total", lines_of(l.removed), l.added);
                c.summary = match (l.count, l.note.is_empty()) {
                    (0, true) => "The files are identical".into(),
                    (0, false) => format!("No differences in the text. Only the {} differs", l.note),
                    _ => String::new(),
                };
                if !l.note.is_empty() && l.count > 0 {
                    c.notice = format!("The files also differ in their {}.", l.note);
                }
                if !review && c.sources[0].path.is_some() && c.sources[0].path == c.sources[1].path && !c.sources.iter().any(|s| s.unsaved) {
                    c.notice = "Both sides are the same file.".into();
                }
                if let Some(path) = c.sources[0].path.as_ref().filter(|_| review) {
                    c.notice = format!("Proposed change to {}. {}", path.display(), c.notice).trim_end().into();
                }
            }
        }
        self.go_to_difference(true);
        self.touch_compare();
    }

    pub fn touch_compare(&mut self) {
        if let Some(c) = &mut self.compare {
            c.dirty = true;
            self.touch();
        }
    }

    pub fn close_compare(&mut self) {
        // To close a review is to reject it, but not by a key that was meant for the terminal a moment ago.
        if self.reviews() > 0 {
            return if self.review_is_fresh() { self.touch_compare() } else { self.decide_review(false) };
        }
        self.end_compare();
    }
    pub fn end_compare(&mut self) {
        if let Some(c) = self.compare.take() {
            self.ui.global::<Model>().set_compare_open(false);
            if matches!(self.place, Place::Compare(_)) {
                // Whoever was typing in the Terminal goes on there, not in a file.
                match c.back {
                    Place::Terminal if self.model().get_show_terminal() => self.focus(Place::Terminal),
                    _ => self.focus_editor(),
                }
            }
        }
    }

    pub fn go_to_difference(&mut self, forward: bool) {
        let Some(c) = self.compare.as_mut().filter(|c| !c.starts.is_empty()) else { return };
        let n = c.starts.len();
        let i = match (c.current, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        c.current = Some(i);
        let row = c.starts[i];
        for v in &mut c.views {
            let at = v.document().borrow().buffer().line_start(row);
            v.select(at, at);
            // A few lines before it are in view too.
            v.scroll_to(0.0, row.saturating_sub(2) as f64 * v.line_height() as f64);
        }
        c.dirty = true;
        self.touch();
    }

    pub fn compare_option(&mut self) {
        if let Some(c) = &mut self.compare {
            c.ignore_spaces = !c.ignore_spaces;
        }
        self.start_compare();
    }

    pub fn paint_compare(&mut self) {
        let k = self.scale();
        let review = self.reviews() as i32;
        let can_accept = review > 0 && !self.review_is_fresh() && self.compare_is_ready();
        let Some(c) = &mut self.compare else { return };
        let mut pictures: Vec<slint::ModelRc<crate::Strip>> = vec![];
        for ((v, board), size) in c.views.iter_mut().zip(&mut c.boards).zip(c.size) {
            let (w, h) = ((size.0 * k).round() as u32, (size.1 * k).round() as u32);
            if w < 2 || h < 2 {
                pictures.push(Default::default());
                continue;
            }
            v.resize(w, h, k);
            let at = v.scroll().1;
            pictures.push(board.paint(w, h, at, |p| v.paint(p)));
        }
        let name = |s: &Source| slint::SharedString::from(if s.unsaved { format!("{} (unsaved)", s.title) } else { s.title.clone() });
        let place = |s: &Source| s.path.as_ref().map_or(String::new(), |p| p.to_string_lossy().into_owned()).into();
        let v = &c.views[0];
        let ((_, ch), (_, sy)) = (v.content_size(), v.scroll());
        let sx = c.views.iter().map(|v| v.scroll().0).fold(0.0, f32::max);
        let wide = c.views.iter().map(|v| v.content_size().0).fold(0.0, f32::max);
        let (w, h) = v.view_size();
        let summary = match c.current {
            Some(i) => format!("Difference {} of {}: {}", i + 1, c.starts.len(), c.totals),
            None => c.summary.clone(),
        };
        let right = pictures.pop().unwrap_or_default();
        let info = CompareInfo {
            title: match review {
                0 => slint::format!("Compare: {} ↔ {}", name(&c.sources[0]), name(&c.sources[1])),
                1 => slint::format!("Review: {} — change from Claude Code", c.sources[0].title),
                n => slint::format!("Review: {} — change from Claude Code, {} more waiting", c.sources[0].title, n - 1),
            },
            left: pictures.pop().unwrap_or_default(),
            right,
            left_title: name(&c.sources[0]),
            right_title: name(&c.sources[1]),
            left_place: place(&c.sources[0]),
            right_place: place(&c.sources[1]),
            summary: summary.into(),
            notice: c.notice.as_str().into(),
            ignore_spaces: c.ignore_spaces,
            review,
            can_accept,
            can_step: !c.starts.is_empty(),
            vertical: Scroller { total: (ch / k as f64) as f32, page: h as f32 / k, value: (sy / k as f64) as f32 },
            horizontal: Scroller { total: wide / k, page: w as f32 / k, value: sx / k },
        };
        let m = self.ui.global::<Model>();
        m.set_compare(info);
    }

    /// Both panes show the same rows; the one with shorter lines may stop sooner on the way right.
    fn scroll_compare(&mut self, x: f32, y: f64) {
        let Some(c) = &mut self.compare else { return };
        for v in &mut c.views {
            v.scroll_to(x, y);
        }
        self.touch_compare();
    }
    fn compare_place(&self) -> Option<(f32, f64)> {
        let v = &self.compare.as_ref()?.views;
        Some((v[0].scroll().0.max(v[1].scroll().0), v[0].scroll().1))
    }
    pub fn compare_size(&mut self, side: usize, w: f32, h: f32) {
        if let Some(c) = &mut self.compare {
            c.size[side.min(1)] = (w, h);
        }
        self.touch_compare();
    }
    pub fn compare_wheel(&mut self, dx: f32, dy: f32, m: KeyboardModifiers) {
        if m.control {
            return self.zoom(if dy > 0.0 { 1 } else { -1 });
        }
        let k = self.scale();
        let Some((x, y)) = self.compare_place() else { return };
        let (dx, dy) = if m.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        self.scroll_compare(x - dx * k, y - (dy * k) as f64);
    }
    pub fn compare_scroll(&mut self, across: bool, value: f32) {
        let k = self.scale();
        let Some((x, y)) = self.compare_place() else { return };
        if across { self.scroll_compare(value * k, y) } else { self.scroll_compare(x, value as f64 * k as f64) }
    }
    pub fn compare_pointer(&mut self, side: usize, kind: i32, button: i32, x: f32, y: f32, m: KeyboardModifiers) {
        let k = self.scale();
        let side = side.min(1);
        let clicks = if kind == 0 { self.count_click(button, x, y) } else { 0 };
        let dragging = self.drag.is_some_and(|d| d.0 == Place::Compare(side));
        let Some(c) = &mut self.compare else { return };
        let v = &mut c.views[side];
        match (kind, button) {
            (0, 0) => {
                v.mouse_down(Mouse { x: x * k, y: y * k, shift: m.shift, ctrl: false, alt: false, clicks: (clicks - 1) % 3 + 1 });
                self.drag_at(Place::Compare(side), x, y);
            }
            (2, _) if dragging => {
                if let Some(d) = &mut self.drag {
                    (d.1, d.2) = (x, y);
                }
                self.compare_drag(side, x, y);
            }
            (1, 0) => {
                v.mouse_up(x * k, y * k, true);
                self.drag_end();
            }
            _ => return,
        }
        self.touch_compare();
    }
    pub fn compare_drag(&mut self, side: usize, x: f32, y: f32) {
        let k = self.scale();
        let Some(c) = &mut self.compare else { return };
        c.views[side].mouse_drag(x * k, y * k);
        let (x, y) = c.views[side].scroll();
        c.views[1 - side].scroll_to(x, y);
        self.touch_compare();
    }

    pub fn compare_key(&mut self, side: usize, name: &str) -> bool {
        let Some((x, y)) = self.compare_place() else { return false };
        if name == "Ctrl+Enter" && self.reviews() > 0 {
            self.decide_review(true);
            return true;
        }
        let Some(c) = &mut self.compare else { return false };
        let v = &mut c.views[side.min(1)];
        let (line, page, end) = (v.line_height() as f64, v.view_size().1 as f64, v.content_size().1);
        let to = match name {
            "F7" | "Shift+F7" => {
                self.go_to_difference(name == "F7");
                return true;
            }
            "Esc" | "Ctrl+W" => {
                self.close_compare();
                return true;
            }
            "Ctrl+C" => {
                let t = v.selected_texts().join("\n");
                if !t.is_empty() {
                    self.copy_text(t);
                }
                return true;
            }
            "Ctrl+A" => {
                v.select_all();
                self.touch_compare();
                return true;
            }
            "Tab" | "Shift+Tab" => {
                self.focus(Place::Compare(1 - side.min(1)));
                return true;
            }
            "Up" => (x, y - line),
            "Down" => (x, y + line),
            "PageUp" => (x, y - page + line),
            "PageDown" | "Space" => (x, y + page - line),
            "Left" => (x - 40.0, y),
            "Right" => (x + 40.0, y),
            "Home" | "Ctrl+Home" => (0.0, 0.0),
            "End" | "Ctrl+End" => (x, end),
            _ => return false,
        };
        self.scroll_compare(to.0, to.1);
        true
    }
}
