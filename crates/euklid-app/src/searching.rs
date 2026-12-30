//! Search and replace in the open folder.
use crate::app::{with, App, Field, Place};
use crate::documents::FileRef;
use crate::SearchRow;
use euklid_core::files;
use euklid_core::find::{Finder, Options};
use euklid_core::globs::Globs;
use euklid_core::line_commands::TextView;
use euklid_core::search_files::{self as search, FileResult, Outcome, Query, Replacement, Summary};
use euklid_edit::Edit;
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Found {
    file: FileResult,
    closed: bool,
    /// Left out by the person: matches stay as they are.
    out: HashSet<usize>,
}

#[derive(Default)]
pub struct Search {
    root: PathBuf,
    results: Vec<Found>,
    /// What each row shows: a file, or one of its matches.
    rows: Vec<(usize, Option<usize>)>,
    current: Option<usize>,
    stop: Arc<AtomicBool>,
    finder: Option<Finder>,
    summary: Option<Summary>,
    wait: Timer,
}

impl App {
    pub fn open_search(&mut self, replace: bool) {
        if let Some(t) = self.active_view().and_then(|v| v.selected_texts().into_iter().next()) {
            if !t.is_empty() && t.len() < 1000 && !t.contains(['\n', '\r']) && self.place != Place::Field(Field::Search) {
                self.model().set_search_text(t.into());
            }
        }
        let m = self.model();
        m.set_show_side(true);
        m.set_side_view(1);
        m.set_search_show_replace(replace);
        m.set_search_serial(m.get_search_serial() + 1);
        if !m.get_search_text().is_empty() {
            self.search_soon(0);
        }
        self.touch_chrome();
    }

    pub fn search_toggle(&mut self, which: i32) {
        let m = self.model();
        match which {
            0 => m.set_search_case(!m.get_search_case()),
            1 => m.set_search_word(!m.get_search_word()),
            2 => m.set_search_regex(!m.get_search_regex()),
            3 => {
                m.set_search_show_replace(!m.get_search_show_replace());
                return self.show_results();
            }
            // Collapse All, then Clear Search Results.
            6 => {
                self.search.results.iter_mut().for_each(|f| f.closed = true);
                return self.show_results();
            }
            7 => m.set_search_text("".into()),
            5 => {
                m.set_search_keep_case(!m.get_search_keep_case());
                return self.show_results();
            }
            _ => return m.set_search_show_files(!m.get_search_show_files()),
        }
        self.search_soon(0);
    }

    /// Typing in a field: the search starts when it pauses.
    pub fn search_edited(&mut self) {
        self.search_soon(300);
    }
    pub fn search_replace_edited(&mut self) {
        self.show_results();
    }
    fn search_soon(&mut self, ms: u64) {
        self.search.wait.start(TimerMode::SingleShot, Duration::from_millis(ms), || with(|a| a.search_now()));
    }

    pub fn search_now(&mut self) {
        self.search.wait.stop();
        self.search.stop.store(true, Ordering::Relaxed);
        self.search.results.clear();
        self.search.current = None;
        self.search.summary = None;
        self.search.finder = None;
        let ui = self.ui.clone_strong();
        let m = ui.global::<crate::Model>();
        m.set_search_busy(false);
        m.set_search_message("".into());
        let text = m.get_search_text().to_string();
        let options = Options { case_sensitive: m.get_search_case(), whole_word: m.get_search_word(), regex: m.get_search_regex() };
        let Some(root) = self.explorer.root().map(|r| r.to_owned()) else {
            m.set_search_message("Open a folder to search in its files.".into());
            return self.show_results();
        };
        if text.is_empty() {
            return self.show_results();
        }
        let (include, exclude) = match (Globs::parse(&m.get_search_include()), Globs::parse(&m.get_search_exclude())) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                m.set_search_message(e.into());
                return self.show_results();
            }
        };
        match Finder::new(&text, options) {
            Ok(f) => self.search.finder = Some(f),
            Err(e) => {
                m.set_search_message(e.into());
                return self.show_results();
            }
        }
        m.set_search_busy(true);
        m.set_search_message("Searching…".into());
        let mut open = HashMap::new();
        for f in self.unsaved() {
            let f = f.borrow();
            if let Some(r) = f.path.as_ref().and_then(|p| p.strip_prefix(&root).ok()) {
                open.insert(r.to_string_lossy().replace('\\', "/"), f.doc.borrow().text());
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.search.stop = stop.clone();
        self.search.root = root.clone();
        self.show_results();
        std::thread::spawn(move || {
            let q = Query { text, options, include, exclude, open };
            let mut batch = vec![];
            let mut last = Instant::now();
            let send = |b: &mut Vec<FileResult>, end: Option<Result<Summary, String>>| {
                let (b, stop) = (std::mem::take(b), stop.clone());
                let _ = slint::invoke_from_event_loop(move || with(move |a| a.search_found(&stop, b, end)));
            };
            let end = search::run(&root, &q, &stop, |r| {
                batch.push(r);
                if last.elapsed() > Duration::from_millis(100) {
                    send(&mut batch, None);
                    last = Instant::now();
                }
            });
            send(&mut batch, Some(end));
        });
    }

    fn search_found(&mut self, stop: &Arc<AtomicBool>, found: Vec<FileResult>, end: Option<Result<Summary, String>>) {
        if !Arc::ptr_eq(stop, &self.search.stop) || stop.load(Ordering::Relaxed) {
            return;
        }
        self.search.results.extend(found.into_iter().map(|file| Found { file, closed: false, out: HashSet::new() }));
        match end {
            Some(Err(e)) => {
                self.model().set_search_busy(false);
                self.model().set_search_message(e.into());
            }
            Some(Ok(s)) => {
                self.model().set_search_busy(false);
                self.search.summary = Some(s);
            }
            None => {}
        }
        self.show_results();
    }

    fn show_results(&mut self) {
        let ui = self.ui.clone_strong();
        let m = ui.global::<crate::Model>();
        let replacing = m.get_search_show_replace();
        let keep_case = m.get_search_keep_case();
        let with_text = m.get_search_replace().to_string();
        let regex = m.get_search_regex();
        let mut rows = vec![];
        let mut index = vec![];
        let (mut files, mut matches, mut widest) = (0, 0, 1);
        let finder = self.search.finder.as_ref();
        for (i, f) in self.search.results.iter().enumerate() {
            let left = f.file.matches.len() - f.out.len();
            if left == 0 {
                continue;
            }
            files += 1;
            matches += left;
            let (folder, name) = f.file.path.rsplit_once('/').unwrap_or(("", &f.file.path));
            rows.push(SearchRow {
                file: true,
                icon: self.icons.side_file(name),
                name: name.into(),
                detail: folder.into(),
                expanded: !f.closed,
                number: left.to_string().into(),
                selected: self.search.current == Some(rows.len()),
                ..Default::default()
            });
            index.push((i, None));
            if f.closed {
                continue;
            }
            for (n, x) in f.file.matches.iter().enumerate().filter(|(n, _)| !f.out.contains(n)) {
                let hit = &x.preview[x.shown.clone()];
                // What a pattern's groups give is only known on the whole line; the shown part is near enough to look at.
                let mut to = String::new();
                if replacing {
                    to = with_text.clone();
                    if regex {
                        if let Some(f) = finder {
                            let mut budget = 10_000;
                            f.each(&x.preview, |r, c| {
                                if r.start == x.shown.start {
                                    to = f.expand(&with_text, c, keep_case, &mut budget).unwrap_or_default();
                                }
                                r.start < x.shown.start
                            });
                        }
                    }
                }
                widest = widest.max(x.line + 1);
                rows.push(SearchRow {
                    number: (x.line + 1).to_string().into(),
                    replacing,
                    before: x.preview[..x.shown.start].into(),
                    hit: hit.into(),
                    after: x.preview[x.shown.end..].into(),
                    replacement: to.into(),
                    selected: self.search.current == Some(rows.len()),
                    ..Default::default()
                });
                index.push((i, Some(n)));
            }
        }
        self.search.rows = index;
        m.set_search_gutter("0".repeat(widest.to_string().len()).into());
        m.set_search_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
        if let Some(s) = &self.search.summary {
            let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
            let mut t = if matches == 0 { format!("No results in {}", plural(s.files, "file", "files")) } else { format!("{} in {}", plural(matches, "result", "results"), plural(files, "file", "files")) };
            if s.result_limit {
                t += &format!(". Only the first {} are listed.", search::MAX_RESULTS);
            }
            if s.file_limit {
                t += &format!(". Only the first {} files were searched.", search::MAX_FILES);
            }
            if s.large > 0 {
                t += &format!(". {} over 2 MB not searched.", plural(s.large, "file", "files"));
            }
            m.set_search_message(t.into());
        }
    }

    pub fn search_click(&mut self, row: i32, kind: i32) {
        let Some(&(i, n)) = self.search.rows.get(row as usize) else { return };
        self.search.current = Some(row as usize);
        match n {
            // The x of a line takes it out of the replacement.
            _ if kind == 3 => {
                self.search_key("Delete");
            }
            None if kind == 0 => {
                self.search.results[i].closed ^= true;
                self.show_results();
            }
            None => {}
            Some(n) => {
                self.show_results();
                self.search_open(i, n, kind == 0);
            }
        }
    }
    fn search_open(&mut self, i: usize, n: usize, passing: bool) {
        let f = &self.search.results[i].file;
        let (path, x) = (self.search.root.join(&f.path), f.matches[n].clone());
        self.open_file_as(&path, Some((x.line, x.column)), passing);
        if let Some(v) = self.active_view() {
            let range = {
                let d = v.document().borrow();
                let b = d.buffer();
                if x.line >= b.line_count() {
                    return;
                }
                let (from, to) = (b.line_start(x.line), b.line_end(x.line));
                let text = b.text(from, to);
                let at = |c: usize| from + text.char_indices().nth(c).map_or(text.len(), |c| c.0);
                (at(x.column), at(x.column + x.length))
            };
            v.select(range.0, range.1);
        }
        self.touch_all();
    }

    pub fn search_key(&mut self, name: &str) -> bool {
        let n = self.search.rows.len();
        let now = self.search.current;
        match name {
            "Enter" => match now.and_then(|r| self.search.rows.get(r).copied()) {
                Some((i, Some(m))) => self.search_open(i, m, false),
                _ => self.search_now(),
            },
            "Ctrl+Alt+Enter" => self.search_replace_all(),
            "Down" if n > 0 => {
                self.search.current = Some(now.map_or(0, |r| (r + 1).min(n - 1)));
                self.show_results();
            }
            "Up" if now.is_some() => {
                self.search.current = now.and_then(|r| r.checked_sub(1));
                self.show_results();
            }
            "Delete" if now.is_some() => {
                let Some(&(i, m)) = self.search.rows.get(now.unwrap()) else { return false };
                let f = &mut self.search.results[i];
                match m {
                    Some(m) => {
                        f.out.insert(m);
                    }
                    None => f.out = (0..f.file.matches.len()).collect(),
                }
                self.show_results();
                let n = self.search.rows.len();
                self.search.current = (n > 0).then(|| now.unwrap().min(n - 1));
                self.show_results();
            }
            "Alt+C" => self.search_toggle(0),
            "Alt+W" => self.search_toggle(1),
            "Alt+R" => self.search_toggle(2),
            "Esc" => self.focus_editor(),
            _ => return false,
        }
        true
    }

    // ---- Replace ----

    pub fn search_replace_row(&mut self, row: i32) {
        let Some(&(i, n)) = self.search.rows.get(row as usize) else { return };
        let f = &self.search.results[i];
        let skip: HashSet<usize> = match n {
            None => f.out.clone(),
            Some(n) => (0..f.file.matches.len()).filter(|m| *m != n).collect(),
        };
        self.replace_files(vec![(i, skip)]);
    }

    pub fn search_replace_all(&mut self) {
        if self.model().get_search_busy() || !self.model().get_search_show_replace() {
            return;
        }
        let work: Vec<(usize, HashSet<usize>)> =
            self.search.results.iter().enumerate().filter(|(_, f)| f.out.len() < f.file.matches.len()).map(|(i, f)| (i, f.out.clone())).collect();
        if work.is_empty() {
            return;
        }
        let n: usize = self.search.results.iter().map(|f| f.file.matches.len() - f.out.len()).sum();
        let (one, files) = (if n == 1 { "match" } else { "matches" }, if work.len() == 1 { "file" } else { "files" });
        self.confirm(
            &format!("Replace {n} {one} in {} {files}?", work.len()),
            "Changes in open files can be undone. Files that are not open are saved right away, and that cannot be undone.",
            &["Replace", "Cancel"],
            move |a, i| {
                if i == Some(0) {
                    a.replace_files(work);
                }
            },
        );
    }

    fn open_at(&self, path: &std::path::Path) -> Option<(FileRef, usize, usize)> {
        self.groups.iter().enumerate().find_map(|(g, group)| {
            let i = group.tabs.iter().position(|t| t.file.borrow().path.as_deref() == Some(path))?;
            Some((group.tabs[i].file.clone(), g, i))
        })
    }

    fn replace_files(&mut self, work: Vec<(usize, HashSet<usize>)>) {
        let Some(finder) = self.search.finder.take() else { return };
        let text = self.model().get_search_replace().to_string();
        let keep_case = self.model().get_search_keep_case();
        let (mut done, mut problems) = (0, vec![]);
        for (i, skip) in work {
            let (path, hash) = (self.search.results[i].file.path.clone(), self.search.results[i].file.hash);
            let r = Replacement { text: &text, keep_case, skip: &skip };
            let full = self.search.root.join(&path);
            let outcome = match self.open_at(&full) {
                Some((file, g, t)) => {
                    let now = file.borrow().doc.borrow().text();
                    // An unchanged open file was read from the disk, as bytes.
                    let same = if self.search.results[i].file.open { files::hash(now.as_bytes()) == hash } else { !file.borrow().modified() && file.borrow().disk == Some(hash) };
                    match search::plan(&now, &finder, &r) {
                        _ if !same => Outcome::Changed,
                        None => Outcome::TooLarge,
                        Some(e) if e.is_empty() => Outcome::Nothing,
                        Some(e) => {
                            let n = e.len();
                            let edits = e.into_iter().map(|(r, inserted)| Edit { position: r.start, removed: r.len(), inserted }).collect();
                            self.groups[g].tabs[t].view.replace_ranges(edits);
                            self.edited(g);
                            Outcome::Replaced(n)
                        }
                    }
                }
                None => search::replace_in_file(&self.search.root, &path, &hash, &finder, &r),
            };
            match outcome {
                Outcome::Replaced(n) => done += n,
                Outcome::Nothing => {}
                Outcome::Changed => problems.push(format!("{path}: it changed after the search")),
                Outcome::TooLarge => problems.push(format!("{path}: the result would be too large")),
                Outcome::CannotEncode => problems.push(format!("{path}: its encoding has no such characters")),
                Outcome::Failed(e) => problems.push(format!("{path}: {e}")),
            }
        }
        self.search.finder = Some(finder);
        self.say(format!("Replaced {done} {}.", if done == 1 { "match" } else { "matches" }));
        if !problems.is_empty() {
            problems.truncate(12);
            self.tell("Some files were left as they are", &problems.join("\n"));
        }
        self.touch_all();
        self.search_soon(0);
    }
}

/// What stands before a match in a row `room` wide. When the match would end past it, the text is cut from its left, to a
/// third of the row at most.
pub fn before(text: &str, hit: &str, new: &str, room: f32) -> String {
    let style = euklid_paint::SpanStyle::new(euklid_paint::FontKind::Ui, 13.0, euklid_paint::Color::BLACK);
    euklid_paint::with_text(|t| {
        let mut wide = |s: &str| t.line(s, &[], style).full_width();
        let rest = wide(&format!("{hit}{new}")) + if new.is_empty() { 0.0 } else { 4.0 };
        if wide(text) + rest <= room {
            return text.into();
        }
        let most = (room / 3.0).min(room - rest).max(0.0);
        if wide("…") > most {
            return String::new();
        }
        // The longest end that fits.
        let starts: Vec<usize> = text.char_indices().map(|c| c.0).collect();
        let at = starts.partition_point(|&i| wide(&format!("…{}", &text[i..])) > most);
        format!("…{}", starts.get(at).map_or("", |&i| &text[i..]))
    })
}
