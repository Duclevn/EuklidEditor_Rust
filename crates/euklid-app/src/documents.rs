//! Open files, their tabs and the editor's own events.
use crate::app::{with, App, Pick, Place};
use crate::board::Board;
use crate::{keys, tab_strip, GroupInfo, Scroller, SurfaceBox, TabInfo};
use euklid_core::diff;
use euklid_core::encoding::{self, Format};
use euklid_core::files::{self, Hash};
use euklid_core::languages;
use euklid_core::line_commands::{Edit, TextView};
use euklid_core::navigation::Location;
use euklid_core::settings;
use euklid_edit::{ChangeKind, Document, DocumentRef, Motion, Mouse, Options, View};
use slint::private_unstable_api::re_exports::{KeyEvent, KeyboardModifiers};
use slint::{Model as _, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

/// The original's limit for a file opened for editing.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub struct OpenFile {
    pub id: u64,
    pub doc: DocumentRef,
    pub path: Option<PathBuf>,
    pub untitled: String,
    pub format: Format,
    /// What the file on disk held when it was read or saved.
    pub disk: Option<Hash>,
    pub stamp: Option<(SystemTime, u64)>,
    /// A long file that changed is being read.
    pub reading: bool,
    /// How often in a row the file could not be read after a change.
    pub misses: u32,
    /// The file on disk changed, or is gone, while the text here has changes of its own.
    pub conflict: Option<Conflict>,
    /// A picture or a PDF: it is shown and has no text.
    pub binary: Option<Arc<Vec<u8>>>,
    /// The text before it was last read again from disk, for Compare Files.
    pub before_reload: Option<std::rc::Rc<(String, Format)>>,
    /// A page of the help: it is read, and never written or remembered.
    pub help: bool,
    /// Opened in Document Only, to be looked at: it goes when the next one comes, and the next start does not bring it back.
    pub glance: bool,
}
/// How a file is written.
#[derive(Clone, Copy, Default)]
pub struct Save {
    /// The person has agreed that what is on disk is replaced.
    pub force: bool,
    /// The person has agreed that raw bytes are written.
    pub raw_agreed: bool,
    /// Another encoding than the document has now.
    pub format: Option<Format>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conflict {
    Changed,
    Gone,
}
pub type FileRef = Rc<RefCell<OpenFile>>;
/// What follows once a file is written.
pub type Then = Box<dyn FnOnce(&mut App)>;

impl OpenFile {
    pub fn name(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()),
            None => self.untitled.clone(),
        }
    }
    pub fn modified(&self) -> bool {
        self.doc.borrow().is_modified()
    }
    /// The text here is nowhere else: it has changes, or its file is gone.
    pub fn unsaved(&self) -> bool {
        self.modified() || (self.conflict == Some(Conflict::Gone) && self.binary.is_none())
    }
}

/// A file whose last tab was closed, and where it was read.
pub struct Closed {
    path: PathBuf,
    at: (usize, usize),
    scroll: (f32, f64),
}
const MAX_CLOSED: usize = 20;

pub struct Tab {
    pub file: FileRef,
    pub view: View,
    /// Live preview stands beside the text of this tab.
    pub live: bool,
    /// Shown as text for now, though Read mode is on.
    pub as_text: bool,
}

pub struct Group {
    pub tabs: Vec<Tab>,
    pub current: usize,
    /// In logical pixels.
    pub size: (f32, f32),
    pub dirty: bool,
    tab_model: Rc<VecModel<TabInfo>>,
    strip: Rc<VecModel<crate::TabStrip>>,
    board: Board,
    carets: Rc<VecModel<SurfaceBox>>,
    spot: Rc<VecModel<SurfaceBox>>,
    /// Down and across.
    bars: Rc<VecModel<Scroller>>,
    line: Rc<VecModel<slint::SharedString>>,
}

impl Group {
    pub fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.current)
    }
    pub fn current_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.current)
    }
    pub fn view(&self) -> Option<&View> {
        self.current().map(|t| &t.view)
    }
    pub fn view_mut(&mut self) -> Option<&mut View> {
        self.current_mut().map(|t| &mut t.view)
    }
}

fn floor(b: &euklid_edit::Buffer, at: usize) -> usize {
    b.floor(at.min(b.len()))
}

pub fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// One spelling per file, without the `\\?\` that Windows puts before a resolved path.
pub fn tidy(p: &Path) -> PathBuf {
    let full = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
    let real = std::fs::canonicalize(&full).unwrap_or_else(|_| full.clone());
    plain(real, full)
}
/// `full` is the same place as it was named. A letter for a network drive keeps its name.
fn plain(real: PathBuf, full: PathBuf) -> PathBuf {
    let Some(s) = real.to_str().and_then(|s| s.strip_prefix(r"\\?\")) else { return real };
    match s.strip_prefix(r"UNC\") {
        None => PathBuf::from(s),
        Some(_) if full.to_str().is_some_and(|f| f.as_bytes().get(1) == Some(&b':')) => full,
        Some(rest) => PathBuf::from(format!(r"\\{rest}")),
    }
}
/// The bytes of a file and the stamp that goes with them; `None` while another program writes it.
fn read_steady(p: &Path) -> std::io::Result<Option<(Vec<u8>, (SystemTime, u64))>> {
    let before = stamp(p);
    let bytes = std::fs::read(p)?;
    let after = stamp(p);
    Ok(after.filter(|a| before == after && a.1 == bytes.len() as u64).map(|a| (bytes, a)))
}
/// The file has gone, not only out of reach for a moment.
fn is_gone(p: &Path) -> bool {
    use std::io::ErrorKind::*;
    std::fs::metadata(p).is_err_and(|e| matches!(e.kind(), NotFound | NotADirectory))
}

/// Two lists of tabs are drawn the same.
fn same(a: &TabInfo, b: &TabInfo) -> bool {
    a.title == b.title && a.tip == b.tip && a.active == b.active && a.modified == b.modified && a.width == b.width && a.has_icon == b.has_icon && a.line_icon == b.line_icon
}
/// Changes only the rows that differ, so that a tab under the mouse stays the same element.
/// Makes the rows of a model these, and tells only of those that differ.
fn fill<T: Clone + PartialEq + 'static>(model: &VecModel<T>, new: Vec<T>) {
    while model.row_count() > new.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, r) in new.into_iter().enumerate() {
        put(model, i, r);
    }
}
fn put<T: Clone + PartialEq + 'static>(model: &VecModel<T>, i: usize, r: T) {
    match model.row_data(i) {
        None => model.push(r),
        Some(old) if old != r => model.set_row_data(i, r),
        _ => {}
    }
}

pub fn update_tabs(model: &VecModel<TabInfo>, new: Vec<TabInfo>) {
    while model.row_count() > new.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, t) in new.into_iter().enumerate() {
        match model.row_data(i) {
            None => model.push(t),
            Some(old) if !same(&old, &t) => model.set_row_data(i, t),
            _ => {}
        }
    }
}

/// What another program changed, as edits and as marks of lines. `None` for texts that are too large or too different.
fn changes_of(before: &str, after: &str) -> Option<(Vec<Edit>, Vec<(usize, ChangeKind)>)> {
    const LINES: usize = 200_000;
    let (a, b) = (diff::split_lines(before), diff::split_lines(after));
    if a.len() > LINES || b.len() > LINES {
        return None;
    }
    let blocks = diff::compare_within(&a, &b, false, None, 20_000_000).ok()?.blocks;
    let mut marks = vec![];
    for block in &blocks {
        let kind = match block.kind {
            diff::Kind::Equal => continue,
            diff::Kind::Added => ChangeKind::Added,
            diff::Kind::Changed => ChangeKind::Changed,
            diff::Kind::Removed => ChangeKind::Removed,
        };
        let first = block.right.start;
        marks.extend((first..block.right.end.max(first + 1)).map(|l| (l, kind)));
    }
    Some((diff::as_edits(before, after, &a, &b, &blocks)?, marks))
}

/// What changed between the text of a document and a long new one, as one edit of whole lines: fast at any length.
/// `None` when so much changed that the old text is not worth keeping for Undo.
fn one_edit(b: &euklid_edit::Buffer, after: &str) -> Option<Edit> {
    let new = after.as_bytes();
    let same = |a: &[u8], b: &[u8]| a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let mut start = 0;
    for c in b.rope().chunks() {
        let c = c.as_bytes();
        let rest = &new[start..];
        let n = c.len().min(rest.len());
        if c[..n] != rest[..n] {
            start += same(&c[..n], &rest[..n]);
            break;
        }
        start += n;
        if n < c.len() {
            break;
        }
    }
    // A last line without a break may go on, and CR LF is not to be cut.
    let start = b.line_start(b.line_at(start));
    let most = b.len().min(new.len()) - start;
    let mut tail = 0;
    let mut chunks = b.rope().chunks_at_byte(b.len()).0;
    while let Some(c) = chunks.prev() {
        let c = c.as_bytes();
        let n = c.len().min(most - tail);
        let (x, y) = (&c[c.len() - n..], &new[new.len() - tail - n..new.len() - tail]);
        if x != y {
            tail += x.iter().rev().zip(y.iter().rev()).take_while(|(x, y)| x == y).count();
            break;
        }
        tail += n;
        if n < c.len() {
            break;
        }
    }
    let end = b.line_next(b.line_at(b.len() - tail)).max(start);
    let to = (new.len() + end).checked_sub(b.len()).filter(|&t| t >= start)?;
    let (end, to) = if after.is_char_boundary(to) && new[to..].len() == b.len() - end { (end, to) } else { (b.len(), new.len()) };
    const MOST: usize = 32 << 20;
    (end - start <= MOST && to - start <= MOST).then(|| Edit::new(start, end - start, &after[start..to]))
}

/// One text made into the other, with as little changed as can be.
pub fn edits_between(before: &str, after: &str) -> Vec<Edit> {
    changes_of(before, after).map_or_else(|| vec![Edit::new(0, before.len(), after)], |c| c.0)
}

impl App {
    pub fn options(&self) -> Options {
        let s = &self.settings;
        Options {
            font_size: s.editor_font_size_px as f32 * if self.only() { s.view_zoom as f32 } else { 1.0 },
            tab_width: s.tab_width as usize,
            insert_spaces: s.insert_spaces,
            word_wrap: s.word_wrap,
            show_whitespace: s.show_whitespace,
            show_line_endings: s.show_line_endings,
            rulers: s.rulers.iter().map(|&r| r as usize).collect(),
            auto_close: s.auto_close_brackets,
        }
    }
    pub fn apply_options(&mut self) {
        let o = self.options();
        for g in &mut self.groups {
            for t in &mut g.tabs {
                t.view.set_options(o.clone());
            }
        }
        self.compare_look();
        self.touch_all();
        self.save_settings_soon();
    }

    pub fn add_group(&mut self) {
        let g = Group { tabs: vec![], current: 0, size: (800.0, 600.0), dirty: true, tab_model: Rc::default(), board: Board::default(), carets: Rc::default(), spot: Rc::default(), bars: Rc::default(), line: Rc::default(), strip: Rc::default() };
        self.group_model.clone().push(GroupInfo {
            tabs: g.tab_model.clone().into(),
            carets: g.carets.clone().into(),
            spot: g.spot.clone().into(),
            bars: g.bars.clone().into(),
            line: g.line.clone().into(),
            strip: g.strip.clone().into(),
            kind: 1,
            ..Default::default()
        });
        self.groups.push(g);
        self.touch_chrome();
    }
    pub fn remove_group(&mut self, i: usize) {
        self.groups.remove(i);
        self.group_model.clone().remove(i);
        self.active = self.active.min(self.groups.len() - 1);
        for g in &mut self.groups {
            g.dirty = true;
        }
        self.touch_chrome();
    }

    pub fn paint_group(&mut self, i: usize) {
        let k = self.scale();
        let model = self.group_model.clone();
        let Some(mut info) = model.row_data(i) else { return };
        let reads = self.reads(i);
        let waits = !reads && self.could_read(i);
        let drawn = i == self.active && !self.only() && !self.model().get_show_preview() && self.groups[i].current().is_some_and(|t| crate::previews::can_render(&t.file.borrow()));
        let g = &mut self.groups[i];
        let (w, h) = ((g.size.0 * k).round() as u32, (g.size.1 * k).round() as u32);
        let Some(t) = g.tabs.get_mut(g.current) else {
            if info.kind != 1 {
                info.kind = 1;
                info.strips = Default::default();
                info.notice = "".into();
                g.carets.set_vec(vec![]);
                model.set_row_data(i, info);
            }
            return;
        };
        if w < 2 || h < 2 {
            return;
        }
        if reads {
            let (strips, bar, across) = self.draw_pane(i + 1, w, h);
            info.stage = self.panes[i + 1].stage();
            info.data = self.panes[i + 1].data();
            let alone = self.only();
            info.nothing = self.panes[i + 1].nothing(&mut self.icons, alone);
            info.strips = strips;
            fill(&self.groups[i].bars, vec![bar, across]);
            info.kind = 2;
            info.badge = "".into();
            info.notice = "".into();
            fill(&self.groups[i].carets, vec![]);
            put(&model, i, info);
            return;
        }
        let v = &mut t.view;
        v.resize(w, h, k);
        let at = v.scroll().1;
        info.strips = g.board.paint(w, h, at, |c| v.paint(c));
        let place = |r: euklid_paint::Rect| SurfaceBox { x: r.x / k, y: r.y / k, width: r.w / k, height: r.h / k };
        let new: Vec<_> = v.visible_carets().into_iter().map(place).collect();
        fill(&g.carets, new);
        let main = v.main_index();
        fill(&g.spot, vec![place(v.caret_rect(main))]);
        let ((cw, ch), (sx, sy), room) = (v.content_size(), v.scroll(), v.room());
        let down = Scroller { total: (ch / k as f64) as f32, page: room.1 as f32 / k, value: (sy / k as f64) as f32 };
        let across = Scroller { total: cw / k, page: room.0 / k, value: sx / k };
        fill(&g.bars, vec![down, across]);
        info.kind = 0;
        // Where no text stands under it.
        let offers = waits || drawn;
        let label = if waits { "Back to reading" } else { "Live preview" };
        let from = w as f32 - (22.0 + 44.0 + 78.0) * k;
        info.badge = if offers && from > v.text_left() && !v.text_reaches(from, 8.0 * k, 34.0 * k) { label.into() } else { "".into() };
        // A very long line is not something to listen to.
        let (line, _) = v.caret_line_column();
        let spoken = {
            let d = v.document().borrow();
            let (start, end) = (d.buffer().line_start(line), d.buffer().line_end(line));
            d.buffer().text(start, d.buffer().floor(end.min(start + 2000)))
        };
        fill(&g.line, vec![spoken.as_str().into()]);
        let file = t.file.borrow();
        let (notice, first, second) = match (file.conflict, file.format.kind) {
            (Some(Conflict::Changed), _) => (format!("{} changed on disk. Your changes here are not saved.", file.name()), "Revert", "Keep My Changes"),
            (Some(Conflict::Gone), _) => (format!("{} is no longer on disk.", file.name()), "Save", "Close"),
            (None, encoding::Kind::Raw) => {
                let text = if encoding::raw_looks_like_text(&file.doc.borrow().buffer().text(0, floor(file.doc.borrow().buffer(), 65536))) {
                    "This file is not UTF-8. It is shown byte by byte and saves unchanged."
                } else {
                    "This is a binary file, shown byte by byte."
                };
                (text.into(), "Reopen with Encoding…", "")
            }
            _ => Default::default(),
        };
        info.notice = notice.into();
        info.notice_action = first.into();
        info.notice_second = second.into();
        drop(file);
        put(&model, i, info);
    }

    pub fn refresh_tabs(&mut self) {
        let root = self.explorer.root().map(Path::to_owned);
        let area = self.groups.iter().map(|g| g.size.0).sum();
        for g in 0..self.groups.len() {
            let reads = self.reads(g);
            let reader = self.icons.reader();
            let names: Vec<String> = self.groups[g].tabs.iter().map(|t| self.tab_title(&t.file.borrow(), root.as_deref())).collect();
            let strip = tab_strip::lay(&names, self.groups[g].size.0, g + 1 == self.groups.len(), self.groups.len(), area, &tab_strip::measure);
            let infos: Vec<TabInfo> = (0..self.groups[g].tabs.len())
                .map(|i| {
                    let t = &self.groups[g].tabs[i];
                    let f = t.file.borrow();
                    let name = f.name();
                    // A document that is read carries the reader's sign.
                    let read = reads && i == self.groups[g].current && f.binary.is_none() && !f.help;
                    TabInfo {
                        line_icon: read,
                        icon: if read { reader.clone() } else { self.icons.file(&name) },
                        has_icon: true,
                        active: i == self.groups[g].current,
                        modified: f.unsaved(),
                        tip: f.path.as_ref().map_or_else(|| name.clone(), |p| p.to_string_lossy().into_owned()).into(),
                        title: strip.names[i].as_str().into(),
                        width: strip.widths[i],
                        title_x: strip.starts[i],
                    }
                })
                .collect();
            update_tabs(&self.groups[g].tab_model, infos);
            let info = crate::TabStrip { scrolls: strip.scrolls, plus: strip.plus, split: strip.split, list: strip.list, total: strip.widths.iter().sum() };
            put(&self.groups[g].strip, 0, info);
        }
    }
    pub fn scroll_tabs(&mut self, g: usize, right: bool, at: f32, room: f32) -> f32 {
        let widths: Vec<f32> = self.groups.get(g).map_or(vec![], |g| g.tab_model.iter().map(|t| t.width).collect());
        tab_strip::scrolled(&widths, at, room, right)
    }
    pub fn wheel_tabs(&mut self, g: usize, back: bool) {
        let Some(group) = self.groups.get(g) else { return };
        let to = if back { group.current.checked_sub(1) } else { Some(group.current + 1).filter(|i| *i < group.tabs.len()) };
        if let Some(i) = to {
            self.show_tab(g, i);
        }
    }
    /// The name, with its folder when two open files share it.
    fn tab_title(&self, f: &OpenFile, _root: Option<&Path>) -> String {
        let name = f.name();
        let twin = self.files().iter().any(|o| o.try_borrow().is_ok_and(|o| o.id != f.id && o.name() == name && o.path != f.path));
        match f.path.as_ref().and_then(|p| p.parent()).and_then(|p| p.file_name()) {
            Some(folder) if twin => format!("{name} — {}", folder.to_string_lossy()),
            _ => name,
        }
    }

    // ---- Files ----

    /// Every open file, once.
    pub fn files(&self) -> Vec<FileRef> {
        let mut v: Vec<FileRef> = vec![];
        for t in self.groups.iter().flat_map(|g| &g.tabs) {
            if !v.iter().any(|f| Rc::ptr_eq(f, &t.file)) {
                v.push(t.file.clone());
            }
        }
        v
    }
    pub fn unsaved(&self) -> Vec<FileRef> {
        self.files().into_iter().filter(|f| f.borrow().unsaved()).collect()
    }
    pub fn active_tab(&self) -> Option<&Tab> {
        self.groups[self.active].current()
    }
    pub fn active_view(&mut self) -> Option<&mut View> {
        self.groups[self.active].view_mut()
    }

    fn next_id() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    pub fn empty_file(&self) -> OpenFile {
        OpenFile {
            id: Self::next_id(),
            doc: Document::new("").shared(),
            path: None,
            untitled: String::new(),
            format: Format::default(),
            disk: None,
            stamp: None,
            reading: false,
            misses: 0,
            conflict: None,
            binary: None,
            before_reload: None,
            help: false,
            glance: false,
        }
    }

    pub fn new_file(&mut self, text: &str) {
        self.untitled += 1;
        let name = if self.untitled == 1 { "Untitled".into() } else { format!("Untitled {}", self.untitled) };
        self.new_file_named(text, &name);
    }
    pub fn new_file_named(&mut self, text: &str, name: &str) {
        let untitled = name.to_owned();
        let file = Rc::new(RefCell::new(OpenFile { untitled, doc: Document::new(text).shared(), ..self.empty_file() }));
        if !text.is_empty() {
            file.borrow().doc.borrow_mut().mark_unsaved();
        }
        self.add_tab(file);
    }

    pub fn read_file(path: &Path) -> Result<OpenFile, String> {
        let m = std::fs::metadata(path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "The file was not found.".into() } else { e.to_string() })?;
        // Reading a pipe or a device could last for ever.
        if !m.is_file() {
            return Err("The selected path is not a regular file.".into());
        }
        if m.len() > MAX_BYTES {
            return Err(format!("It has {} MiB; the editor opens files up to {} MiB.", m.len() >> 20, MAX_BYTES >> 20));
        }
        // Taken before the bytes: a file written meanwhile is then read again.
        let stamp = stamp(path);
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let disk = files::hash(&bytes);
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if matches!(euklid_preview::format::detect(&name, "", false, ""), Some(euklid_preview::format::Format::Image | euklid_preview::format::Format::Pdf)) {
            return Ok(OpenFile {
                reading: false,
                misses: 0,
                id: Self::next_id(),
                doc: Document::new("").shared(),
                path: Some(path.to_owned()),
                untitled: String::new(),
                format: Format::default(),
                disk: Some(disk),
                stamp,
                conflict: None,
                binary: Some(Arc::new(bytes)),
                before_reload: None,
            help: false,
            glance: false,
            });
        }
        let (text, format) = encoding::decode(bytes);
        let mut doc = Document::new(&text);
        doc.set_raw(format.kind == encoding::Kind::Raw);
        doc.set_file(&path.to_string_lossy());
        Ok(OpenFile {
                reading: false,
                misses: 0,
            id: Self::next_id(),
            doc: doc.shared(),
            path: Some(path.to_owned()),
            untitled: String::new(),
            format,
            disk: Some(disk),
            stamp,
            conflict: None,
            binary: None,
            before_reload: None,
            help: false,
            glance: false,
        })
    }

    /// Shows a page of the help in a tab, or goes to the tab that has it.
    pub fn open_help(&mut self, title: &str, text: &str) {
        let open = self.groups.iter().enumerate().find_map(|(g, x)| x.tabs.iter().position(|t| t.file.borrow().help && t.file.borrow().untitled == title).map(|i| (g, i)));
        if let Some((g, i)) = open {
            return self.show_tab(g, i);
        }
        let mut doc = Document::new(text);
        doc.set_language(languages::by_id("markdown").unwrap_or(languages::plain_text()));
        doc.read_only = true;
        let file = Rc::new(RefCell::new(OpenFile { untitled: title.into(), doc: doc.shared(), help: true, ..self.empty_file() }));
        self.add_tab(file);
    }

    /// Opens a file, or shows the tab of this group that holds it. One that is open in the other group gets a second view here.
    pub fn open_file(&mut self, path: &Path, at: Option<(usize, usize)>) {
        if let Err(e) = self.try_open(path, at) {
            self.tell("Open Failed", &format!("{}\n{e}", path.display()));
        }
    }
    /// Several at once: what cannot be opened is told in one message, and the last folder among them is opened.
    pub fn open_paths(&mut self, paths: &[(PathBuf, Option<(usize, usize)>)]) {
        const LISTED: usize = 10;
        if let [(p, at)] = paths {
            return if p.is_dir() { self.open_folder(p.clone()) } else { self.open_file(p, *at) };
        }
        let mut failed = vec![];
        for (p, at) in paths.iter().filter(|(p, _)| !p.is_dir()) {
            if let Err(e) = self.try_open(p, *at) {
                failed.push(format!("{}\n{e}", p.display()));
            }
        }
        if let Some((folder, _)) = paths.iter().rev().find(|(p, _)| p.is_dir()) {
            self.open_folder(folder.clone());
        }
        let n = failed.len();
        if n > 0 {
            failed.truncate(LISTED);
            if n > LISTED {
                failed.push(format!("…and {} more.", n - LISTED));
            }
            let head = if n == 1 { "1 file could not be opened:".into() } else { format!("{n} files could not be opened:") };
            self.tell("Open Failed", &format!("{head}\n\n{}", failed.join("\n\n")));
        }
    }
    fn try_open(&mut self, path: &Path, at: Option<(usize, usize)>) -> Result<(), String> {
        let path = tidy(path);
        let from = self.location();
        let open = self.file_at(&path);
        match open {
            Some(f) => {
                let here = self.active;
                match self.groups[here].tabs.iter().position(|t| Rc::ptr_eq(&t.file, &f)) {
                    Some(i) => self.show_tab(here, i),
                    None => self.add_tab(f),
                }
            }
            None => {
                let mut f = Self::read_file(&path)?;
                f.glance = self.only();
                self.add_tab(Rc::new(RefCell::new(f)));
                settings::remember(&mut self.settings.recent_files, &path.to_string_lossy(), settings::MAX_RECENT);
                self.save_settings_soon();
            }
        }
        if self.only() {
            self.drop_glances(false);
        }
        if let (Some((line, column)), Some(v)) = (at, self.active_view()) {
            v.go_to(line, column);
            self.show_as_text(true);
        }
        self.note_jump(from);
        self.reveal_in_tree(&path);
        self.focus_editor();
        Ok(())
    }

    /// Closes the files that Document Only showed before the one in front. Once it ends, the last one is a tab like others.
    pub fn drop_glances(&mut self, ends: bool) {
        let front = self.active_tab().map(|t| t.file.clone());
        for f in self.files() {
            if front.as_ref().is_some_and(|o| Rc::ptr_eq(o, &f)) {
                f.borrow_mut().glance &= !ends;
            } else if f.borrow().glance && !f.borrow().modified() {
                self.drop_view(&f);
            }
        }
    }
    /// The start page takes text as a new file does, which it says.
    pub fn leave_start_page(&mut self) {
        if self.groups.len() == 1 && self.groups[0].tabs.is_empty() && !self.only() {
            self.new_file("");
        }
    }

    fn add_tab(&mut self, file: FileRef) {
        let mut view = View::new(file.borrow().doc.clone(), self.options(), self.editor_theme.clone());
        let g = &mut self.groups[self.active];
        view.set_focused(self.place == Place::Editor(self.active));
        // An empty file waits to be written, not read.
        let as_text = file.borrow().doc.borrow().buffer().len() == 0;
        let tab = Tab { file, view, live: false, as_text };
        // An untouched new file gives way.
        let blank = (g.tabs.len() == 1).then_some(0).filter(|_| {
            let f = g.tabs[0].file.borrow();
            f.path.is_none() && !f.modified() && f.doc.borrow().buffer().len() == 0 && tab.file.borrow().path.is_some()
        });
        match blank {
            Some(i) => {
                g.tabs[i] = tab;
                g.current = i;
            }
            None => {
                g.tabs.push(tab);
                g.current = g.tabs.len() - 1;
            }
        }
        g.dirty = true;
        self.touch_chrome();
        self.focus_editor();
    }

    pub fn show_tab(&mut self, g: usize, i: usize) {
        let from = self.location();
        self.active = g;
        if self.groups[g].current != i {
            if let Some(v) = self.groups[g].view_mut() {
                v.set_focused(false);
            }
            self.groups[g].current = i;
        }
        for t in &mut self.groups[g].tabs {
            t.as_text = false;
        }
        self.groups[g].dirty = true;
        if let Some(p) = self.groups[g].current().and_then(|t| t.file.borrow().path.clone()) {
            self.reveal_in_tree(&p);
        }
        self.note_jump(from);
        self.focus(Place::Editor(g));
        self.touch_chrome();
    }

    /// A second tab on the same text, in the other group.
    pub fn split(&mut self) {
        let Some(t) = self.active_tab() else { return };
        let (file, state) = (t.file.clone(), &t.view);
        let mut view = View::new(file.borrow().doc.clone(), self.options(), self.editor_theme.clone());
        view.copy_state(state);
        if self.groups.len() == 1 {
            self.add_group();
        }
        let other = 1 - self.active;
        let g = &mut self.groups[other];
        match g.tabs.iter().position(|t| Rc::ptr_eq(&t.file, &file)) {
            Some(i) => g.current = i,
            None => {
                g.tabs.push(Tab { file, view, live: false, as_text: false });
                g.current = g.tabs.len() - 1;
            }
        }
        g.dirty = true;
        self.focus(Place::Editor(other));
        self.touch_chrome();
    }
    pub fn move_to_other_group(&mut self) {
        if self.groups[self.active].tabs.is_empty() || (self.groups.len() == 1 && self.groups[0].tabs.len() < 2) {
            return;
        }
        if self.groups.len() == 1 {
            self.add_group();
        }
        let (from, to) = (self.active, 1 - self.active);
        let i = self.groups[from].current;
        let tab = self.groups[from].tabs.remove(i);
        self.groups[from].current = i.min(self.groups[from].tabs.len().saturating_sub(1));
        let g = &mut self.groups[to];
        match g.tabs.iter().position(|t| Rc::ptr_eq(&t.file, &tab.file)) {
            Some(i) => g.current = i,
            None => {
                g.tabs.push(tab);
                g.current = g.tabs.len() - 1;
            }
        }
        self.active = to;
        if self.groups[from].tabs.is_empty() {
            self.remove_group(from);
        }
        self.touch_all();
        self.focus_editor();
    }
    /// The tabs of the right group follow those of the left. A file that both show keeps the left tab, which takes the carets
    /// and the place of the right one when that had the keyboard.
    pub fn single_group(&mut self) {
        if self.groups.len() < 2 {
            return;
        }
        let front = self.active_tab().map(|t| t.file.clone());
        let tabs = std::mem::take(&mut self.groups[1].tabs);
        for t in tabs {
            let twin = self.groups[0].tabs.iter_mut().find(|o| Rc::ptr_eq(&o.file, &t.file));
            match twin {
                Some(o) if self.active == 1 && front.as_ref().is_some_and(|f| Rc::ptr_eq(f, &t.file)) => o.view.copy_state(&t.view),
                Some(_) => {}
                None => self.groups[0].tabs.push(t),
            }
        }
        self.remove_group(1);
        if let Some(i) = front.and_then(|f| self.groups[0].tabs.iter().position(|t| Rc::ptr_eq(&t.file, &f))) {
            self.show_tab(0, i);
        }
        self.focus(Place::Editor(0));
    }

    pub fn move_tab(&mut self, g: usize, from: usize, to: usize) {
        let g = &mut self.groups[g];
        if from < g.tabs.len() && to < g.tabs.len() {
            let t = g.tabs.remove(from);
            g.tabs.insert(to, t);
            if g.current == from {
                g.current = to;
            }
            self.touch_chrome();
        }
    }

    /// Closes a tab, after asking when it is the last view of changes that are not saved.
    pub fn close_tab(&mut self, g: usize, i: usize) {
        let Some(t) = self.groups.get(g).and_then(|g| g.tabs.get(i)) else { return };
        let file = t.file.clone();
        let views = self.groups.iter().flat_map(|g| &g.tabs).filter(|t| Rc::ptr_eq(&t.file, &file)).count();
        if views == 1 && file.borrow().unsaved() {
            return self.ask_each(vec![file], Rc::new(|a: &mut App, f: &FileRef| a.drop_view(f)), Box::new(|_| {}));
        }
        self.drop_tab(g, i);
    }
    fn drop_view(&mut self, f: &FileRef) {
        for g in (0..self.groups.len()).rev() {
            if let Some(i) = self.groups.get(g).and_then(|g| g.tabs.iter().position(|t| Rc::ptr_eq(&t.file, f))) {
                self.drop_tab(g, i);
            }
        }
    }
    fn drop_tab(&mut self, g: usize, i: usize) {
        let mut t = self.groups[g].tabs.remove(i);
        if !self.groups.iter().flat_map(|g| &g.tabs).any(|o| Rc::ptr_eq(&o.file, &t.file)) {
            if let Some(p) = &t.file.borrow().path {
                let id = files::identity(p);
                self.closed.retain(|c| files::identity(&c.path) != id);
                self.closed.push(Closed { path: p.clone(), at: t.view.caret_line_column(), scroll: t.view.scroll() });
                let over = self.closed.len().saturating_sub(MAX_CLOSED);
                self.closed.drain(..over);
            }
            self.history.remove_document(t.file.borrow().id);
        }
        let group = &mut self.groups[g];
        if group.current > i || group.current >= group.tabs.len() {
            group.current = group.current.saturating_sub(1);
        }
        group.dirty = true;
        if group.tabs.is_empty() && self.groups.len() > 1 {
            self.remove_group(g);
        }
        self.end_waits();
        self.touch_chrome();
        self.focus_editor();
    }
    /// Opens the file closed last that is still there, where it was left.
    pub fn reopen_closed(&mut self) {
        while let Some(c) = self.closed.pop() {
            if !c.path.is_file() {
                continue;
            }
            let was_open = self.file_at(&c.path).is_some();
            self.open_file(&c.path, None);
            if let (false, Some(v)) = (was_open, self.active_view()) {
                v.go_to(c.at.0, c.at.1);
                v.scroll_to(c.scroll.0, c.scroll.1);
            }
            break;
        }
    }

    /// Closes some tabs of the group in front. Only the last view of unsaved text asks.
    pub fn close_tabs(&mut self, files: Vec<FileRef>) {
        let g = self.active;
        self.close_views(files.into_iter().map(|f| (g, f)).collect());
    }
    /// Every tab of every group.
    pub fn close_all(&mut self) {
        let all = self.groups.iter().enumerate().flat_map(|(g, x)| x.tabs.iter().map(move |t| (g, t.file.clone()))).collect();
        self.close_views(all);
    }
    fn close_views(&mut self, views: Vec<(usize, FileRef)>) {
        let left = |f: &FileRef| {
            let all = self.groups.iter().flat_map(|g| &g.tabs).filter(|t| Rc::ptr_eq(&t.file, f)).count();
            all > views.iter().filter(|(_, o)| Rc::ptr_eq(o, f)).count()
        };
        let asks: Vec<bool> = views.iter().map(|(_, f)| f.borrow().unsaved() && !left(f)).collect();
        let mut dirty: Vec<FileRef> = vec![];
        // From the right, so that a group that goes away leaves the numbers of those still to come.
        for ((g, f), asks) in views.into_iter().zip(asks).rev() {
            if asks {
                if !dirty.iter().any(|o| Rc::ptr_eq(o, &f)) {
                    dirty.insert(0, f);
                }
            } else if let Some(i) = self.groups.get(g).and_then(|g| g.tabs.iter().position(|t| Rc::ptr_eq(&t.file, &f))) {
                self.drop_tab(g, i);
            }
        }
        if dirty.is_empty() {
            return;
        }
        self.ask_each(dirty, Rc::new(|a: &mut App, f: &FileRef| a.drop_view(f)), Box::new(|_| {}));
    }
    /// Asks about the changes of each file in turn. `each` follows once a file is saved or its changes are given up, `then` once
    /// all are; Cancel, or a file that is not saved, ends it there.
    pub fn ask_each(&mut self, mut files: Vec<FileRef>, each: Rc<dyn Fn(&mut App, &FileRef)>, then: Then) {
        if files.is_empty() {
            return then(self);
        }
        let file = files.remove(0);
        let text = format!("Save changes to {} before closing?", file.borrow().name());
        self.confirm("Unsaved Changes", &text, &["Save", "Discard", "Cancel"], move |a, answer| match answer {
            Some(0) => a.save_then(vec![file.clone()], move |a| {
                each(a, &file);
                a.ask_each(files, each, then);
            }),
            Some(1) => {
                each(a, &file);
                a.ask_each(files, each, then);
            }
            _ => {}
        });
    }

    // ---- Saving ----

    pub fn save_then(&mut self, mut files: Vec<FileRef>, then: impl FnOnce(&mut App) + 'static) {
        self.save_list(files.drain(..).rev().collect(), Box::new(then));
    }
    /// Saves from the end of the list; stops at the first file that is not saved.
    fn save_list(&mut self, mut files: Vec<FileRef>, then: Then) {
        let Some(f) = files.pop() else { return then(self) };
        let path = f.borrow().path.clone();
        match path {
            Some(p) => self.save_to(&f, &p, Save::default(), Box::new(move |a| a.save_list(files, then))),
            None => self.save_as(f, move |a| a.save_list(files, then)),
        }
    }
    pub fn save_as(&mut self, f: FileRef, then: impl FnOnce(&mut App) + 'static) {
        self.save_as_in(f, Save::default(), Box::new(then));
    }
    pub fn save_as_in(&mut self, f: FileRef, how: Save, then: Then) {
        let (name, path) = (f.borrow().name(), f.borrow().path.clone());
        let d = self.dialog_at("Save As", path.as_deref()).set_file_name(name);
        self.pick(d, Pick::Save, move |a, got| {
            let Some(p) = got.first().cloned() else { return };
            // The system's dialog has asked about replacing a file.
            a.save_to(&f, &p, Save { force: true, ..how }, then);
        });
    }

    /// Writes the text. A file that changed on disk since it was read is not overwritten without a question.
    /// Nothing about the document changes unless the file is written.
    pub fn save_to(&mut self, f: &FileRef, path: &Path, how: Save, then: Then) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let id = files::identity(path);
        let own = f.borrow().path.as_ref().is_some_and(|p| files::identity(p) == id);
        if self.files().iter().any(|o| !Rc::ptr_eq(o, f) && o.borrow().path.as_ref().is_some_and(|p| files::identity(p) == id)) {
            return self.tell("Save Failed", "That file is already open in another tab.");
        }
        let format = how.format.unwrap_or(f.borrow().format);
        if format.kind == encoding::Kind::Raw && f.borrow().modified() && !how.raw_agreed {
            let text = if encoding::raw_looks_like_text(&f.borrow().doc.borrow().text()) {
                "This file is not valid UTF-8, so it is open as raw bytes. Saving writes exactly these bytes with your edit; nothing is re-encoded. To edit it in a known encoding such as Windows-1252 instead, cancel and use Reopen with Encoding (click the encoding in the status bar). Save these bytes?"
            } else {
                "This document is in raw-byte mode. Editing PDF, image, archive, or other binary data can corrupt its structure. Save these edited bytes?"
            };
            let (f, path) = (f.clone(), path.to_owned());
            return self.confirm_first("Save Raw Bytes", text, &["Save", "Cancel"], move |a, i| {
                if i == Some(0) {
                    a.save_to(&f, &path, Save { raw_agreed: true, ..how }, then);
                }
            });
        }
        let encoded = encoding::encode(&f.borrow().doc.borrow().text(), format);
        let bytes = match encoded {
            Ok(b) => b,
            Err(e) if how.format.is_some() => return self.tell(&format!("Cannot Save as {}", format.label()), &e),
            Err(e) => return self.tell("Save Failed", &e),
        };
        let known = f.borrow().disk.filter(|_| own && !how.force);
        let written = files::write_checked(path, &bytes, |p| known.is_none_or(|k| std::fs::read(p).is_ok_and(|b| files::hash(&b) == k)));
        match written {
            Ok(true) => {
                {
                    let mut file = f.borrow_mut();
                    let moved = file.path.as_deref() != Some(path);
                    file.path = Some(tidy(path));
                    file.format = format;
                    file.disk = Some(files::hash(&bytes));
                    // The next look reads it once more: another program may have written it right after.
                    file.stamp = None;
                    file.conflict = None;
                    file.misses = 0;
                    let mut doc = file.doc.borrow_mut();
                    doc.mark_saved();
                    if moved {
                        doc.set_file(&path.to_string_lossy());
                    }
                }
                settings::remember(&mut self.settings.recent_files, &path.to_string_lossy(), settings::MAX_RECENT);
                self.file_saved(path);
                self.end_waits();
                self.touch_all();
                then(self);
            }
            Ok(false) => {
                let gone = is_gone(path);
                let (text, buttons, default) = if gone {
                    (format!("{name} was deleted or moved on disk.\n\nSave your version there again, or as another file?"), &["Save", "Save As…", "Cancel"][..], 1)
                } else {
                    (
                        format!("{name} changed on disk after it was opened or last saved.\n\nOverwrite it with your version, revert to the version on disk (your unsaved changes are lost), or save your version as another file?"),
                        &["Overwrite", "Revert", "Save As…", "Cancel"][..],
                        2,
                    )
                };
                let (f, path) = (f.clone(), path.to_owned());
                self.question("File Changed on Disk", &text, buttons, default, move |a, i| match (i, gone) {
                    (Some(0), _) => a.save_to(&f, &path, Save { force: true, raw_agreed: true, ..how }, then),
                    (Some(1), false) => {
                        a.revert(&f);
                    }
                    (Some(1), true) | (Some(2), false) => a.save_as_in(f, how, then),
                    _ => {}
                });
            }
            Err(e) => self.tell("Save Failed", &e.to_string()),
        }
    }

    /// Looks at the open files on disk: unchanged tabs take the new text, changed ones ask.
    pub fn check_disk(&mut self) {
        self.look_at_files();
        // Nothing is heard of a file whose folder went with it, so it is looked for as long as it is missed.
        if self.files().iter().any(|f| f.borrow().conflict == Some(Conflict::Gone)) && !self.look_again.running() {
            self.look_again.start(slint::TimerMode::SingleShot, std::time::Duration::from_secs(3), || {
                with(|a| {
                    a.watch_returned();
                    a.check_disk();
                })
            });
        }
    }
    fn look_at_files(&mut self) {
        for f in self.files() {
            let (path, old, chosen) = {
                let file = f.borrow();
                let Some(p) = file.path.clone() else { continue };
                (p, file.stamp, file.format.is_chosen_only().then_some(file.format.kind))
            };
            let now = stamp(&path);
            if f.borrow().reading || (now == old && now.is_some()) {
                continue;
            }
            let Some(at) = now else {
                if let Some(d) = path.parent().filter(|d| !d.is_dir()) {
                    self.watching.miss(d);
                }
                if is_gone(&path) && f.borrow().conflict != Some(Conflict::Gone) {
                    let mut file = f.borrow_mut();
                    (file.stamp, file.conflict) = (None, Some(Conflict::Gone));
                    drop(file);
                    self.touch_all();
                }
                continue;
            };
            if at.1 < 1 << 20 {
                self.disk_was_read(&f, read_steady(&path).map(|r| r.map(|(b, s)| (files::hash(&b), b, s))), chosen);
                continue;
            }
            // A long log that grows is read beside the window, one time after the other.
            f.borrow_mut().reading = true;
            let (id, known) = (f.borrow().id, f.borrow().disk);
            std::thread::spawn(move || {
                let read = read_steady(&path).map(|r| r.map(|(b, s)| (files::hash(&b), b, s)));
                let _ = slint::invoke_from_event_loop(move || {
                    with(move |a| {
                        let Some(f) = a.files().into_iter().find(|f| f.borrow().id == id) else { return };
                        f.borrow_mut().reading = false;
                        // Other bytes, stamp or path: it was saved from here meanwhile, and what was read may be older.
                        let current = f.borrow().stamp == old && f.borrow().disk == known && f.borrow().path.as_ref() == Some(&path);
                        if current {
                            a.disk_was_read(&f, read, chosen);
                        }
                        if !current || f.borrow().misses == 0 {
                            a.check_disk();
                        }
                    })
                });
            });
        }
    }
    fn disk_was_read(&mut self, f: &FileRef, read: std::io::Result<Option<(Hash, Vec<u8>, (SystemTime, u64))>>, chosen: Option<encoding::Kind>) {
        let Ok(Some((hash, bytes, at))) = read else {
            // Another program holds it or still writes it. The stamp stays the old one, so the next look tries again.
            let misses = f.borrow().misses;
            f.borrow_mut().misses = misses + 1;
            let wait = std::time::Duration::from_millis(250 << misses.min(7));
            return self.look_again.start(slint::TimerMode::SingleShot, wait, || with(|a| a.check_disk()));
        };
        {
            let mut file = f.borrow_mut();
            (file.misses, file.stamp) = (0, Some(at));
            if file.disk == Some(hash) {
                if file.conflict.take().is_some() {
                    drop(file);
                    self.touch_all();
                }
                return;
            }
        }
        if f.borrow().modified() {
            f.borrow_mut().conflict = Some(Conflict::Changed);
        } else {
            self.take_bytes(f, bytes, hash, chosen);
            let name = f.borrow().name();
            if f.borrow().binary.is_none() {
                self.say(format!("Reloaded {name}: it changed on disk. Tools > Compare with Version Before Reload shows what changed."));
            }
        }
        self.touch_all();
    }
    fn take_bytes(&mut self, f: &FileRef, bytes: Vec<u8>, hash: files::Hash, chosen: Option<encoding::Kind>) {
        let mut file = f.borrow_mut();
        file.disk = Some(hash);
        if file.binary.is_some() {
            file.binary = Some(Arc::new(bytes));
            file.conflict = None;
            // Panes look at the number to see that there is something new.
            file.doc = Document::new("").shared();
            drop(file);
            for p in 0..self.panes.len() {
                self.refill_pane(p);
            }
            return;
        }
        let kept = chosen.and_then(|k| encoding::decode_as(&bytes, k).ok());
        let lost = chosen.is_some() && kept.is_none();
        let (text, format) = kept.unwrap_or_else(|| encoding::decode(bytes));
        {
            let doc = file.doc.borrow();
            let b = doc.buffer();
            let old = (b.len() <= crate::comparing::MOST_BYTES).then(|| (b.text(0, b.len()), file.format));
            drop(doc);
            file.before_reload = old.map(std::rc::Rc::new);
        }
        let was = std::mem::replace(&mut file.format, format);
        file.conflict = None;
        let changes = file.before_reload.as_ref().and_then(|b| changes_of(&b.0, &text));
        let mut doc = file.doc.borrow_mut();
        match changes {
            Some((edits, marks)) => {
                doc.reload(&edits);
                doc.set_change_marks(marks);
            }
            None => match one_edit(doc.buffer(), &text) {
                Some(e) => doc.reload(&[e]),
                None => doc.reset(&text),
            },
        }
        doc.set_raw(format.kind == encoding::Kind::Raw);
        if doc.raw() || was.kind == encoding::Kind::Raw {
            let path = doc.path.clone();
            doc.set_file(&path);
        }
        drop(doc);
        let name = file.name();
        drop(file);
        if lost {
            self.say(format!("{name} no longer reads as {}; it was read again as {}.", was.label(), format.label()));
        }
    }
    /// Reads the file again and drops the changes here.
    /// Reads the file again; false when that failed.
    pub fn revert(&mut self, f: &FileRef) -> bool {
        let Some(p) = f.borrow().path.clone() else { return false };
        let at = stamp(&p);
        match std::fs::read(&p) {
            Ok(b) => {
                let format = f.borrow().format;
                let hash = files::hash(&b);
                self.take_bytes(f, b, hash, format.is_chosen_only().then_some(format.kind));
                f.borrow_mut().stamp = at;
                self.touch_all();
                true
            }
            Err(e) => {
                self.tell("Revert Failed", &format!("{} could not be reloaded. {e}", f.borrow().name()));
                false
            }
        }
    }
    pub fn notice_action(&mut self, g: usize, second: bool) {
        let Some(f) = self.groups.get(g).and_then(Group::current).map(|t| t.file.clone()) else { return };
        let conflict = f.borrow().conflict;
        match (conflict, second) {
            (Some(Conflict::Changed), false) => {
                self.revert(&f);
            }
            (Some(Conflict::Changed), true) => {
                // Saving asks once more, as the file still differs from the one that was read.
                f.borrow_mut().conflict = None;
                self.touch_all();
            }
            (Some(Conflict::Gone), false) => {
                let p = f.borrow().path.clone().unwrap();
                // Another program may have put a file there again since.
                self.save_to(&f, &p, Save { force: is_gone(&p), ..Save::default() }, Box::new(|_| {}));
            }
            (Some(Conflict::Gone), true) if f.borrow().modified() => self.ask_each(vec![f], Rc::new(|a: &mut App, f: &FileRef| a.drop_view(f)), Box::new(|_| {})),
            (Some(Conflict::Gone), true) => self.drop_view(&f),
            (None, _) if self.settings.read_mode && self.groups[g].current().is_some_and(|t| t.as_text) => {
                self.active = g;
                self.show_as_text(false);
            }
            (None, _) => self.run("file.reopenWithEncoding"),
        }
    }

    // ---- Places visited ----

    pub fn location(&mut self) -> Option<Location> {
        let t = self.groups[self.active].current_mut()?;
        let id = t.file.borrow().id;
        let (line, column) = t.view.caret_line_column();
        Some(Location { document: id, line, column })
    }
    pub fn note_jump(&mut self, from: Option<Location>) {
        if let (Some(a), Some(b)) = (from, self.location()) {
            self.history.note_move(a, b);
        }
    }
    pub fn travel(&mut self, back: bool) {
        let Some(here) = self.location() else { return };
        let to = if back { self.history.go_back(here) } else { self.history.go_forward(here) };
        let Some(to) = to else { return };
        let found = (0..self.groups.len()).find_map(|g| self.groups[g].tabs.iter().position(|t| t.file.borrow().id == to.document).map(|i| (g, i)));
        if let Some((g, i)) = found {
            self.active = g;
            self.groups[g].current = i;
            if let Some(v) = self.active_view() {
                v.go_to(to.line, to.column);
            }
            self.touch_all();
            self.focus_editor();
        }
    }

    // ---- Events of the text ----

    /// After anything that may have changed the text or the carets of a group.
    pub fn edited(&mut self, g: usize) {
        self.wake_caret();
        let Some(t) = self.groups[g].current_mut() else { return };
        let file = t.file.clone();
        for o in &mut self.groups {
            if o.current().is_some_and(|t| Rc::ptr_eq(&t.file, &file)) {
                o.dirty = true;
            }
        }
        self.touch_chrome();
    }

    pub fn editor_resized(&mut self, g: usize, w: f32, h: f32) {
        if let Some(g) = self.groups.get_mut(g) {
            let wider = g.size.0 != w;
            g.size = (w, h);
            g.dirty = true;
            self.touch();
            if wider {
                self.touch_chrome();
            }
        }
    }

    pub fn editor_key(&mut self, g: usize, name: &str, e: &KeyEvent) -> bool {
        if self.reads(g) {
            return self.preview_key(g + 1, name);
        }
        let raw = self.raw.clone();
        let typed = keys::printable(&e.text) && ((!e.modifiers.control && !e.modifiers.alt && !e.modifiers.meta) || keys::is_alt_gr(e, &raw));
        if typed || matches!(name, "Enter" | "Tab") {
            self.leave_start_page();
        }
        let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) else { return false };
        let shift = e.modifiers.shift;
        let bare = name.replace("Shift+", "");
        let motion = match bare.as_str() {
            "Left" => Some(Motion::Left),
            "Right" => Some(Motion::Right),
            "Up" => Some(Motion::Up),
            "Down" => Some(Motion::Down),
            "Home" => Some(Motion::Home),
            "End" => Some(Motion::End),
            "PageUp" => Some(Motion::PageUp),
            "PageDown" => Some(Motion::PageDown),
            "Ctrl+Left" => Some(Motion::WordLeft),
            "Ctrl+Right" => Some(Motion::WordRight),
            "Ctrl+Home" => Some(Motion::DocumentStart),
            "Ctrl+End" => Some(Motion::DocumentEnd),
            _ => None,
        };
        if let Some(m) = motion {
            v.move_carets(m, shift);
            self.edited(g);
            return true;
        }
        let rectangle = match name {
            "Ctrl+Alt+Shift+Left" => Some(Motion::Left),
            "Ctrl+Alt+Shift+Right" => Some(Motion::Right),
            "Ctrl+Alt+Shift+Up" => Some(Motion::Up),
            "Ctrl+Alt+Shift+Down" => Some(Motion::Down),
            "Ctrl+Alt+Shift+PageUp" => Some(Motion::PageUp),
            "Ctrl+Alt+Shift+PageDown" => Some(Motion::PageDown),
            _ => None,
        };
        if let Some(m) = rectangle {
            v.extend_rectangle(m);
            self.edited(g);
            return true;
        }
        let line = v.line_height();
        match name {
            "Enter" | "Shift+Enter" => v.new_line(),
            "Backspace" | "Shift+Backspace" => v.backspace(),
            "Delete" => v.delete(),
            "Ctrl+Backspace" => v.delete_to(Motion::WordLeft),
            "Ctrl+Delete" => v.delete_to(Motion::WordRight),
            "Ctrl+Shift+Backspace" => v.delete_to(Motion::Home),
            "Ctrl+Shift+Delete" => v.delete_to(Motion::End),
            "Tab" => v.tab(),
            "Shift+Tab" => {
                v.line_command(euklid_edit::LineCommand::Outdent);
            }
            "Ctrl+Up" => v.scroll_by(0.0, -line),
            "Ctrl+Down" => v.scroll_by(0.0, line),
            "Esc" => {
                if !v.escape() {
                    if self.model().get_find_group() >= 0 {
                        self.close_find();
                        return true;
                    }
                    if self.model().get_document_only() {
                        self.run("view.toggleViewOnly");
                    }
                    return true;
                }
            }
            _ if typed => {
                v.insert_text(&e.text);
            }
            _ => return false,
        }
        self.edited(g);
        true
    }

    /// Text from an input method.
    pub fn editor_typed(&mut self, g: usize, text: &str) {
        if self.reads(g) {
            return;
        }
        if !text.is_empty() {
            self.leave_start_page();
        }
        if let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) {
            v.set_preedit("", 0);
            v.insert_text(text);
            self.edited(g);
        }
    }
    pub fn editor_composing(&mut self, g: usize, text: &str) {
        if self.reads(g) {
            return;
        }
        if !text.is_empty() {
            self.leave_start_page();
        }
        if let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) {
            v.set_preedit(text, text.len());
            self.edited(g);
        }
    }

    pub fn editor_pointer(&mut self, g: usize, kind: i32, button: i32, x: f32, y: f32, m: KeyboardModifiers) {
        let k = self.scale();
        if g >= self.groups.len() {
            return;
        }
        if self.reads(g) {
            if kind == 0 {
                self.active = g;
                self.touch_chrome();
            }
            self.hold_keys(g + 1, m);
            let pointer = self.preview_pointer(g + 1, Place::Editor(g), kind, button, x, y);
            if self.group_model.row_data(g).is_some_and(|i| i.pointer != pointer) {
                let mut i = self.group_model.row_data(g).unwrap();
                i.pointer = pointer;
                self.group_model.set_row_data(g, i);
            }
            return;
        }
        let from = (kind == 0 && button == 0).then(|| self.location()).flatten();
        let (px, py) = (x * k, y * k);
        match (kind, button) {
            (0, 0) => {
                self.close_menu();
                self.active = g;
                let clicks = self.count_click(button, x, y);
                if let Some(v) = self.groups[g].view_mut() {
                    v.mouse_down(Mouse { x: px, y: py, shift: m.shift, ctrl: m.control, alt: m.alt, clicks: (clicks - 1) % 3 + 1 });
                }
                self.drag_at(Place::Editor(g), x, y);
                self.note_jump(from);
                self.edited(g);
            }
            (0, 2) => {
                self.active = g;
                if let Some(v) = self.groups[g].view_mut() {
                    let at = v.position_from_point(px, py);
                    let s = v.main_selection();
                    if at < s.start() || at > s.end() || s.is_empty() {
                        v.select(at, at);
                    }
                    self.edited(g);
                    self.editor_menu(g, x, y);
                }
            }
            (2, _) => {
                if let Some(d) = &mut self.drag {
                    if d.0 == Place::Editor(g) {
                        (d.1, d.2) = (x, y);
                        self.editor_drag(g, x, y);
                    }
                } else if let Some(v) = self.groups[g].view_mut() {
                    let on = !matches!(v.hit(px, py), euklid_edit::Hit::Text(_));
                    if v.set_gutter_hover(on) {
                        self.groups[g].dirty = true;
                        self.touch();
                    }
                }
            }
            (1, 0) => {
                self.drag_end();
                if let Some(v) = self.groups[g].view_mut() {
                    v.mouse_up(px, py, m.control);
                }
                self.edited(g);
            }
            _ => {}
        }
    }
    pub fn editor_drag(&mut self, g: usize, x: f32, y: f32) {
        let k = self.scale();
        if self.reads(g) {
            return self.preview_drag(g + 1, x, y);
        }
        let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) else { return self.drag_end() };
        if v.is_dragging() {
            v.mouse_drag(x * k, y * k);
            self.edited(g);
        }
    }
    pub fn editor_wheel(&mut self, g: usize, dx: f32, dy: f32, m: KeyboardModifiers) {
        if self.reads(g) {
            return self.preview_wheel(g + 1, dx, dy, m);
        }
        if m.control {
            return self.zoom(if dy > 0.0 { 1 } else { -1 });
        }
        let k = self.scale();
        if let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) {
            let (dx, dy) = if m.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
            v.scroll_by(-dx * k, -dy * k);
            self.groups[g].dirty = true;
            self.touch();
        }
    }
    pub fn editor_scroll(&mut self, g: usize, across: bool, value: f32) {
        if self.reads(g) {
            return self.preview_scrolled(g + 1, across, value);
        }
        let k = self.scale();
        if let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) {
            let (x, y) = v.scroll();
            if across { v.scroll_to(value * k, y) } else { v.scroll_to(x, value as f64 * k as f64) }
            self.groups[g].dirty = true;
            self.touch();
        }
    }
    pub fn editor_left(&mut self, g: usize) {
        if let Some(v) = self.groups.get_mut(g).and_then(Group::view_mut) {
            if v.set_gutter_hover(false) {
                self.groups[g].dirty = true;
                self.touch();
            }
        }
    }
    pub fn zoom(&mut self, by: i64) {
        if self.only() {
            self.step_page_zoom(by as i32);
            return self.apply_options();
        }
        let size = if by == 0 { 14 } else { (self.settings.editor_font_size_px + by).clamp(8, 32) };
        if size != self.settings.editor_font_size_px {
            self.settings.editor_font_size_px = size;
            self.apply_options();
            self.say(format!("Editor font size: {size} px"));
        }
    }

    pub fn recent_rows(&mut self) {
        let row = |a: &mut App, p: &str, folder: bool| {
            let path = Path::new(p);
            let name = path.file_name().map_or(p.into(), |n| n.to_string_lossy().into_owned());
            crate::RecentRow {
                icon: if folder { a.icons.folder(&name) } else { a.icons.file(&name) },
                name: SharedString::from(&name),
                place: path.parent().map_or(String::new(), |p| p.to_string_lossy().into_owned()).into(),
            }
        };
        let folders: Vec<_> = self.settings.recent_folders.clone().iter().take(3).map(|p| row(self, p, true)).collect();
        let files: Vec<_> = self.settings.recent_files.clone().iter().take(5).map(|p| row(self, p, false)).collect();
        self.model().set_recent_folders(ModelRc::new(VecModel::from(folders)));
        self.model().set_recent_files(ModelRc::new(VecModel::from(files)));
        let key = |id: &str, what: &str| Some(self.keys.shown_key(id)).filter(|k| !k.is_empty()).map(|k| format!("{k} {what}"));
        let hints = if self.only() {
            vec![Some("Or drop a file here".to_owned()), key("file.open", "to open"), key("view.toggleViewOnly", "to return")]
        } else {
            vec![Some("Start typing for a new file".to_owned()), key("workspace.quickOpen", "to go to a file"), key("commandPalette.open", "for all commands")]
        };
        self.model().set_start_hint(hints.into_iter().flatten().collect::<Vec<_>>().join("  ·  ").into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_change_in_one_place() {
        let text: String = (0..4000).map(|i| format!("dòng {i} của tệp{}", ["\n", "\r\n", "\r"][i % 3])).collect();
        let line = |n: usize| text.match_indices("dòng").nth(n).unwrap().0;
        let with = |a: usize, b: usize, t: &str| format!("{}{t}{}", &text[..a], &text[b..]);
        let cases = [
            text.clone(),
            format!("{text}thêm\nhai dòng"),
            with(line(5), line(6), ""),
            with(line(5), line(5), "mới\r\n"),
            with(line(1500) + 8, line(1502) + 9, "x"),
            with(0, 0, "đầu "),
            with(line(3999), text.len(), ""),
            with(line(3999) + 3, text.len(), "é"),
            with(0, text.len() - 1, ""),
            text.replace("\r\n", "\n"),
            String::new(),
            "é".into(),
        ];
        for (i, after) in cases.iter().enumerate() {
            for (from, to) in [(&text, after), (after, &text)] {
                let b = euklid_edit::Buffer::new(from);
                let e = one_edit(&b, to).unwrap();
                let mut got = from.clone();
                got.replace_range(e.position..e.position + e.removed, &e.inserted);
                assert!(got == *to, "case {i}");
                if (1..5).contains(&i) {
                    assert!(e.removed + e.inserted.len() < 200, "case {i}: {} {}", e.removed, e.inserted.len());
                }
            }
        }
    }
}
