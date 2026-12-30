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
    /// What the results were found with: the fields may say something else by now.
    finder: Option<Finder>,
    asked: Options,
    summary: Option<Summary>,
    /// All there is to find is listed.
    complete: bool,
    replacing: Option<std::thread::JoinHandle<()>>,
    wait: Timer,
    /// The place in the text that the last result opened.
    shown: Option<(u64, usize, usize)>,
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}
pub fn thousands(n: usize) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// The first names of a list, as in "a.txt, b.txt and 3 more".
fn names(list: &[String]) -> String {
    let shown = list.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > 3 { format!("{shown} and {} more", list.len() - 3) } else { shown }
}
fn short(t: &str, most: usize) -> String {
    match t.char_indices().nth(most) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t.into(),
    }
}

impl App {
    pub fn open_search(&mut self, replace: Option<bool>) {
        let mut seed = None;
        if !self.reads(self.active) && self.place != Place::Field(Field::Search) {
            if let Some(t) = self.active_tab() {
                let chosen = t.view.main_selection();
                // Coming back from a result keeps the list it is in.
                if self.search.shown != Some((t.file.borrow().id, chosen.start(), chosen.end())) {
                    seed = t.view.selected_texts().into_iter().next().filter(|t| !t.is_empty() && !t.contains(['\n', '\r']) && t.chars().count() <= 200);
                }
            }
        }
        let ui = self.ui.clone_strong();
        let m = ui.global::<crate::Model>();
        self.show_side(1);
        if let Some(r) = replace {
            m.set_search_show_replace(r && !self.only());
        }
        if self.explorer.root().is_none() {
            self.search_now();
        }
        if let Some(t) = seed.filter(|t| m.get_search_text() != t.as_str()) {
            m.set_search_text(t.into());
            self.search_now();
        }
        m.set_search_serial(m.get_search_serial() + 1);
        self.touch_chrome();
        // Known once the window is laid out anew.
        slint::Timer::single_shot(std::time::Duration::from_millis(60), || {
            with(|a| {
                if a.model().get_search_fills() {
                    a.say("Esc to return to the editor");
                }
            })
        });
    }
    /// The fields of the last time.
    pub fn restore_search_fields(&self) {
        let m = self.model();
        m.set_search_include(self.settings.search_include.as_str().into());
        m.set_search_exclude(self.settings.search_exclude.as_str().into());
        m.set_search_show_files(self.settings.search_details_visible);
    }
    /// Another folder is open, or none.
    pub fn search_folder_changed(&mut self) {
        self.search_now();
    }
    /// Results are being written: they are, whatever happens to the window.
    pub fn finish_replacing(&mut self) {
        if let Some(t) = self.search.replacing.take() {
            let _ = t.join();
        }
    }

    pub fn search_toggle(&mut self, which: i32) {
        let m = self.model();
        match which {
            0 => m.set_search_case(!m.get_search_case()),
            1 => m.set_search_word(!m.get_search_word()),
            2 => m.set_search_regex(!m.get_search_regex()),
            3 => {
                m.set_search_show_replace(!m.get_search_show_replace() && !self.only());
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
            _ => {
                m.set_search_show_files(!m.get_search_show_files());
                self.settings.search_details_visible = m.get_search_show_files();
                return self.save_settings_soon();
            }
        }
        self.search_now();
    }

    /// Typing in a field: the search starts when it pauses.
    pub fn search_edited(&mut self) {
        let ui = self.ui.clone_strong();
        let m = ui.global::<crate::Model>();
        let (include, exclude) = (m.get_search_include().to_string(), m.get_search_exclude().to_string());
        if include != self.settings.search_include || exclude != self.settings.search_exclude {
            (self.settings.search_include, self.settings.search_exclude) = (include, exclude);
            self.save_settings_soon();
        }
        if m.get_search_text().is_empty() {
            self.search_now();
        } else {
            self.search_soon(300);
        }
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
        self.search.stop = Arc::default();
        self.search.results.clear();
        self.search.current = None;
        self.search.summary = None;
        self.search.finder = None;
        self.search.complete = false;
        let ui = self.ui.clone_strong();
        let m = ui.global::<crate::Model>();
        m.set_search_busy(false);
        m.set_search_bad(0);
        self.search_says("", false);
        let text = m.get_search_text().to_string();
        let options = Options { case_sensitive: m.get_search_case(), whole_word: m.get_search_word(), regex: m.get_search_regex() };
        let Some(root) = self.explorer.root().map(|r| r.to_owned()) else {
            self.search_says("Open a folder to search its files.", false);
            return self.show_results();
        };
        if text.is_empty() {
            return self.show_results();
        }
        let wrong = |a: &mut Self, field: i32, e: String| {
            m.set_search_bad(field);
            a.search_says(&e, true);
            a.show_results();
        };
        match Finder::new(&text, options) {
            Ok(f) => self.search.finder = Some(f),
            Err(e) => return wrong(self, 1, e),
        }
        self.search.asked = options;
        let include = match Globs::parse(&m.get_search_include()) {
            Ok(g) => g,
            Err(e) => return wrong(self, 2, e),
        };
        let exclude = match Globs::parse(&m.get_search_exclude()) {
            Ok(g) => g,
            Err(e) => return wrong(self, 3, e),
        };
        m.set_search_busy(true);
        self.search_says("Searching…", false);
        let mut open = HashMap::new();
        for f in self.files() {
            let f = f.borrow();
            let d = f.doc.borrow();
            // An encoding that was chosen can give another text from the same bytes.
            if f.binary.is_some() || !(f.unsaved() || f.format.is_chosen_only()) || d.buffer().len() as u64 > search::MAX_FILE {
                continue;
            }
            if let Some(r) = f.path.as_ref().and_then(|p| files::below(&root, p)) {
                open.insert(r, d.text());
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
        let (matches, files) = self.search_left();
        match end {
            Some(Err(e)) => {
                self.model().set_search_busy(false);
                self.search_says(&e, true);
            }
            Some(Ok(s)) => {
                self.model().set_search_busy(false);
                self.search.complete = !s.result_limit && !s.cancelled;
                let mut t = if s.matches == 0 { format!("No results in {}", count(s.searched, "file", "files")) } else { format!("{} in {}", count(s.matches, "result", "results"), count(s.files, "file", "files")) };
                let mut notes = vec![];
                if s.result_limit {
                    notes.push(format!("Stopped at {} results; refine the search.", thousands(search::MAX_RESULTS)));
                }
                if s.file_limit {
                    notes.push(format!("Only the first {} files were searched.", thousands(search::MAX_FILES)));
                }
                if s.large > 0 {
                    notes.push(format!("{} over 2 MiB skipped.", count(s.large, "file", "files")));
                }
                if !notes.is_empty() {
                    t += &format!(". {}", notes.join(" "));
                }
                self.search_says(&t, false);
                self.search.summary = Some(s);
            }
            None => self.search_says(&format!("Searching… {} in {}", count(matches, "result", "results"), count(files, "file", "files")), false),
        }
        self.show_results();
    }
    fn search_says(&mut self, text: &str, error: bool) {
        self.model().set_search_message(text.into());
        self.model().set_search_error(error);
    }
    /// Matches and files that are listed.
    fn search_left(&self) -> (usize, usize) {
        let each = self.search.results.iter().map(|f| f.file.matches.len() - f.out.len());
        (each.clone().sum(), each.filter(|n| *n > 0).count())
    }

    fn show_results(&mut self) {
        let ui = self.ui.clone_strong();
        let m = ui.global::<crate::Model>();
        let replacing = m.get_search_show_replace();
        let keep_case = m.get_search_keep_case();
        let with_text = m.get_search_replace().to_string();
        let regex = self.search.asked.regex;
        let mut rows = vec![];
        let mut index = vec![];
        let mut widest = 1;
        let finder = self.search.finder.as_ref();
        for (i, f) in self.search.results.iter().enumerate() {
            let left = f.file.matches.len() - f.out.len();
            if left == 0 {
                continue;
            }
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
                    let mut expanded = None;
                    if let Some(f) = finder.filter(|_| regex) {
                        f.each(&x.preview, |r, c| {
                            if r == x.shown {
                                // As many as 5,000 rows: none keeps a very long text.
                                expanded = Some(f.expand(&with_text, c, false, &mut 1024).unwrap_or_else(|| "…".into()));
                            }
                            r.start < x.shown.start
                        });
                    }
                    to = expanded.unwrap_or_else(|| short(&with_text, 1024));
                    if keep_case {
                        to = euklid_core::find::preserve_case(hit, &to);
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
        let ready = self.search.complete && self.search.replacing.is_none() && !self.search.rows.is_empty() && !self.only();
        m.set_search_can_replace(ready);
        m.set_search_replace_tip(if self.search.summary.as_ref().is_some_and(|s| s.result_limit) { format!("Replace All needs fewer than {} results; refine the search.", thousands(search::MAX_RESULTS)).into() } else { "Replace All (Ctrl+Alt+Enter)".into() });
        // Matches that differ only in case cannot all take one typed text.
        let mut note = String::new();
        if replacing && !keep_case && !self.search.asked.case_sensitive && !with_text.is_empty() && self.search.complete {
            let all = self.search.results.iter().flat_map(|f| f.file.matches.iter().enumerate().filter(|(n, _)| !f.out.contains(n)).map(|(_, x)| &x.preview[x.shown.clone()]));
            if euklid_core::find::differs_only_in_case(all) {
                note = format!("Some matches differ in case, and all become \"{}\". Turn on Preserve Case (AB) to follow each match's case.", short(&with_text, 40));
            }
        }
        m.set_search_note(note.into());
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
                self.search_open(i, n);
            }
        }
    }
    fn search_open(&mut self, i: usize, n: usize) {
        let f = &self.search.results[i].file;
        let (path, x) = (self.search.root.join(&f.path), f.matches[n].clone());
        self.open_file(&path, Some((x.line, x.column)));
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
            let s = v.main_selection();
            self.search.shown = self.active_tab().map(|t| (t.file.borrow().id, s.start(), s.end()));
        }
        self.touch_all();
    }

    pub fn search_key(&mut self, name: &str) -> bool {
        let n = self.search.rows.len();
        let now = self.search.current;
        match name {
            "Enter" => match now.and_then(|r| self.search.rows.get(r).copied()) {
                Some((i, Some(m))) => self.search_open(i, m),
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
                if !self.model().get_search_show_replace() || self.search.replacing.is_some() || self.model().get_search_busy() {
                    return true;
                }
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
                let (matches, files) = self.search_left();
                let left = format!("{} in {} left in the replacement", count(matches, "result", "results"), count(files, "file", "files"));
                self.search_says(if matches == 0 { "All results were taken out of the replacement" } else { &left }, false);
            }
            "Alt+C" => self.search_toggle(0),
            "Alt+W" => self.search_toggle(1),
            "Alt+R" => self.search_toggle(2),
            "Esc" if self.model().get_search_busy() => {
                self.search.stop.store(true, Ordering::Relaxed);
                self.model().set_search_busy(false);
                let (matches, files) = self.search_left();
                self.search_says(&format!("Search stopped: {} in {}", count(matches, "result", "results"), count(files, "file", "files")), false);
            }
            "Esc" => self.focus_editor(),
            _ => return false,
        }
        true
    }

    // ---- Replace ----

    pub fn search_replace_all(&mut self) {
        // It changes what is listed and nothing else, so all has to be listed.
        if !self.model().get_search_show_replace() || !self.model().get_search_can_replace() {
            return;
        }
        let (matches, files) = self.search_left();
        let text = self.model().get_search_replace().to_string();
        let keep_case = self.model().get_search_keep_case();
        let what = match text.is_empty() {
            true => "Each match is deleted.".into(),
            false => format!("Each match becomes \"{}\"{}.", short(&text, 80), if keep_case { ", in the case of the text it replaces" } else { "" }),
        };
        let asked = self.search.stop.clone();
        self.confirm_first(
            &format!("Replace {} in {}?", count(matches, "match", "matches"), count(files, "file", "files")),
            &format!("{what}\n\nFiles that are not open are saved at once and this cannot be undone. Open files change in their editors and stay unsaved, so Undo works there."),
            &["Replace", "Cancel"],
            move |a, i| {
                // Not when the list became another one in the meantime.
                if i == Some(0) && Arc::ptr_eq(&asked, &a.search.stop) {
                    a.replace_files(text, keep_case);
                }
            },
        );
    }

    fn replace_files(&mut self, text: String, keep_case: bool) {
        let Some(finder) = self.search.finder.clone() else { return };
        let mut budget = euklid_core::find::MAX_REPLACEMENT;
        let mut outcomes = vec![];
        let mut closed = vec![];
        let mut open: Vec<(PathBuf, FileRef, usize, usize)> = vec![];
        for (g, group) in self.groups.iter().enumerate() {
            for (t, tab) in group.tabs.iter().enumerate() {
                let f = tab.file.borrow();
                if let Some(p) = f.path.as_ref().filter(|_| f.binary.is_none() && !open.iter().any(|o| Rc::ptr_eq(&o.1, &tab.file))) {
                    open.push((files::identity(p), tab.file.clone(), g, t));
                }
            }
        }
        for i in 0..self.search.results.len() {
            let f = &self.search.results[i];
            if f.out.len() == f.file.matches.len() {
                continue;
            }
            let (path, hash, was_open, skip) = (f.file.path.clone(), f.file.hash, f.file.open, f.out.clone());
            let id = files::identity(&self.search.root.join(&path));
            let Some((_, file, g, t)) = open.iter().find(|o| o.0 == id).cloned() else {
                if was_open {
                    outcomes.push((path, Outcome::Changed));
                } else {
                    closed.push((path, hash, skip));
                }
                continue;
            };
            let r = Replacement { text: &text, keep_case, skip: &skip };
            let outcome = {
                let f = file.borrow();
                let d = f.doc.borrow();
                let now = d.text();
                // The same text as was searched: that of the tab, or that of the file it was read from.
                let same = if was_open { files::hash(now.as_bytes()) == hash } else { !f.unsaved() && !f.format.is_chosen_only() && f.disk == Some(hash) };
                if d.read_only {
                    Err(Outcome::Failed("open read-only".into()))
                } else if !same {
                    Err(Outcome::Changed)
                } else {
                    match search::plan(&now, &finder, &r, &mut budget) {
                        None => Err(Outcome::TooLarge),
                        Some(e) if e.is_empty() => Err(Outcome::Nothing),
                        // Bytes shown one by one have room for no other letters.
                        Some(e) if f.format.kind == euklid_core::encoding::Kind::Raw && e.iter().any(|e| e.1.chars().any(|c| c > '\u{ff}')) => Err(Outcome::CannotEncode),
                        Some(e) => Ok(e),
                    }
                }
            };
            outcomes.push((
                path,
                match outcome {
                    Err(o) => o,
                    Ok(e) => {
                        let n = e.len();
                        let edits = e.into_iter().map(|(r, inserted)| Edit { position: r.start, removed: r.len(), inserted }).collect();
                        self.groups[g].tabs[t].view.replace_ranges(edits);
                        self.edited(g);
                        Outcome::Replaced(n)
                    }
                },
            ));
        }
        self.touch_all();
        let asked = self.search.stop.clone();
        if closed.is_empty() {
            return self.replaced(&asked, outcomes);
        }
        self.search_says("Replacing…", false);
        let root = self.search.root.clone();
        self.search.replacing = Some(std::thread::spawn(move || {
            for (path, hash, skip) in closed {
                let r = Replacement { text: &text, keep_case, skip: &skip };
                let o = search::replace_in_file(&root, &path, &hash, &finder, &r, &mut budget);
                outcomes.push((path, o));
            }
            let _ = slint::invoke_from_event_loop(move || {
                with(move |a| {
                    a.search.replacing = None;
                    a.replaced(&asked, outcomes);
                })
            });
        }));
        self.show_results();
    }

    fn replaced(&mut self, asked: &Arc<AtomicBool>, outcomes: Vec<(String, Outcome)>) {
        let (mut matches, mut written) = (0, 0);
        let (mut changed, mut unfit, mut large, mut failed) = (vec![], vec![], vec![], vec![]);
        let mut done = HashSet::new();
        for (path, o) in outcomes {
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            match o {
                Outcome::Replaced(n) => {
                    matches += n;
                    written += 1;
                    done.insert(path);
                }
                Outcome::Nothing => {
                    done.insert(path);
                }
                Outcome::Changed => changed.push(name),
                Outcome::TooLarge => large.push(name),
                Outcome::CannotEncode => unfit.push(name),
                Outcome::Failed(e) => failed.push(format!("{name} ({e})")),
            }
        }
        // What was replaced leaves the list; the rest stays so that it can be opened.
        if Arc::ptr_eq(asked, &self.search.stop) {
            self.search.results.retain(|f| !done.contains(&f.file.path));
            self.search.current = None;
        }
        let mut t = if matches == 0 { "Nothing was replaced".into() } else { format!("Replaced {} in {}", count(matches, "match", "matches"), count(written, "file", "files")) };
        let mut notes = vec![];
        let files = |l: &[String]| count(l.len(), "file", "files");
        if !changed.is_empty() {
            notes.push(format!("Skipped {} changed since the search: {}.", files(&changed), names(&changed)));
        }
        if !unfit.is_empty() {
            notes.push(format!("Skipped {} whose encoding cannot hold the new text: {}.", files(&unfit), names(&unfit)));
        }
        if !large.is_empty() {
            notes.push(format!("Skipped {} exceeding the 16 MiB replacement limit: {}. Refine the search.", files(&large), names(&large)));
        }
        if !failed.is_empty() {
            notes.push(format!("Could not write {}: {}.", files(&failed), names(&failed)));
        }
        if !notes.is_empty() {
            t += &format!(". {}", notes.join(" "));
        }
        self.search_says(&t, !failed.is_empty() || !large.is_empty());
        self.show_results();
        self.touch_all();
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
