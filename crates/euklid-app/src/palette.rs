//! The box at the top that finds things by a few letters: commands, files, lines, languages and the like.
use crate::app::{with, App, Place};
use crate::commands::COMMANDS;
use crate::{KeyCap, PaletteRow, Piece};
use euklid_core::encoding::{Format, Kind as Enc, CODE_PAGES};
use euklid_core::line_commands::TextView;
use euklid_core::{fuzzy, languages, outline, settings};
use slint::{ModelRc, VecModel};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Commands,
    Files,
    Line,
    Languages,
    Themes,
    Schemes,
    Indentation,
    Encodings { save: bool },
    Encoding,
    Ends,
    Recent,
    Editors,
    Symbols,
    Compare,
    /// Every command that has keys.
    Keys,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Command(String),
    File(PathBuf),
    Folder(PathBuf),
    Line(usize, usize),
    Language(&'static str),
    Theme(String),
    Scheme(String),
    Indent(usize, bool),
    Encoding(Format),
    Editor(usize, usize),
    CompareWith(usize, usize),
    CompareDisk,
    Next(Kind),
}

struct Entry {
    what: What,
    text: String,
    detail: String,
    /// Folder and name with `/`, for files.
    path: String,
    keys: String,
    icon: Option<slint::Image>,
    /// The one in use now.
    checked: bool,
    modified: bool,
}

pub struct Palette {
    kind: Kind,
    all: Vec<Entry>,
    shown: Vec<usize>,
    /// The letters of each shown name that were typed.
    marks: Vec<Vec<usize>>,
    /// The last query and everything it found: a longer one finds nothing else.
    found: (String, Vec<usize>),
    current: usize,
    /// The theme or scheme before the list was opened; a line only looked at is not kept.
    before: String,
    back: Place,
}

/// Files listed at most: a folder with more is searched as far as this.
const MOST_FILES: usize = 20_000;

fn entry(what: What, text: impl Into<String>) -> Entry {
    Entry { what, text: text.into(), detail: String::new(), path: String::new(), keys: String::new(), icon: None, checked: false, modified: false }
}

impl Entry {
    /// How well the typed letters fit, and which letters of the name they are.
    fn fits(&self, query: &str, recent: &[String]) -> Option<(i32, Vec<usize>)> {
        let by_name = fuzzy::find(query, &self.text);
        // By a longer text that ends with the name.
        let longer = |all: &str, m: fuzzy::Match| {
            let before = all.chars().count() - self.text.chars().count();
            (m.score, m.positions.into_iter().filter(|&p| p >= before).map(|p| p - before).collect::<Vec<_>>())
        };
        let mut best = by_name.map(|m| (m.score, m.positions));
        let mut take = |other: Option<(i32, Vec<usize>)>| {
            if other.as_ref().is_some_and(|o| best.as_ref().is_none_or(|b| o.0 > b.0)) {
                best = other;
            }
        };
        match &self.what {
            What::Command(id) => {
                let all = format!("{}: {}", crate::commands::category(id), self.text);
                take(fuzzy::find(query, &all).map(|m| longer(&all, m)));
                take(fuzzy::find(query, id).map(|m| (m.score, vec![])));
                let used = recent.iter().position(|r| r == id).map_or(0, |i| (100 - i as i32).max(0) * 4);
                best.map(|(s, at)| (s + used, at))
            }
            What::File(_) | What::Folder(_) => {
                let all = if self.path.is_empty() { format!("{}/{}", self.detail.replace('\\', "/"), self.text) } else { self.path.clone() };
                let named = best.is_some();
                best = best.map(|(s, at)| (s * 2 + 200 - (all.chars().count().min(100) as i32), at));
                if named { best } else { fuzzy::find(query, &all).map(|m| longer(&all, m)) }
            }
            _ => best,
        }
    }
}

/// A name cut where typed letters begin and end.
fn pieces(text: &str, at: &[usize]) -> Vec<Piece> {
    let mut out: Vec<(String, bool)> = vec![];
    for (i, c) in text.chars().enumerate() {
        let found = at.contains(&i);
        match out.last_mut() {
            Some((s, f)) if *f == found => s.push(c),
            _ => out.push((c.into(), found)),
        }
    }
    out.into_iter().map(|(s, found)| Piece { text: s.into(), found }).collect()
}

/// `Ctrl+K, Ctrl+O` as keys.
fn caps(keys: &str) -> Vec<KeyCap> {
    let mut out = vec![];
    for (n, press) in keys.split(", ").filter(|p| !p.is_empty()).enumerate() {
        for (i, k) in press.split('+').enumerate() {
            out.push(KeyCap { text: if k.is_empty() { "+" } else { k }.into(), apart: n > 0 && i == 0 });
        }
    }
    out
}

impl App {
    fn entries(&mut self, kind: &Kind) -> Vec<Entry> {
        let mut v = vec![];
        match kind {
            Kind::Commands => {
                let recent = self.settings.recent_commands.clone();
                let mut ids: Vec<&str> = recent.iter().map(|s| s.as_str()).filter(|id| crate::commands::find(id).is_some()).collect();
                ids.extend(COMMANDS.iter().map(|c| c.id).filter(|id| !recent.iter().any(|r| r == id)));
                for id in ids {
                    if !self.state_of(id).0 {
                        continue;
                    }
                    let mut e = entry(What::Command(id.into()), crate::commands::palette_name(id));
                    e.keys = self.keys.shown_key(id);
                    v.push(e);
                }
            }
            Kind::Keys => {
                let mut bound: Vec<Entry> = COMMANDS
                    .iter()
                    .filter_map(|c| {
                        let keys = self.keys.shown_key(c.id);
                        let (category, name) = (crate::commands::category(c.id), crate::commands::palette_name(c.id));
                        let mut e = entry(What::Command(c.id.into()), if category.is_empty() { name.to_string() } else { format!("{category}: {name}") });
                        e.keys = keys;
                        (!e.keys.is_empty()).then_some(e)
                    })
                    .collect();
                bound.sort_by_key(|e| e.text.to_lowercase());
                let mut first = entry(What::Command("settings.openKeybindings".into()), "Customize Keyboard Shortcuts…");
                first.detail = "keybindings.json".into();
                v.push(first);
                v.extend(bound);
            }
            Kind::Files => {
                let root = self.explorer.root().map(Path::to_owned);
                let mut files = vec![];
                if let Some(r) = &root {
                    // The list of before stands until the folder was read again.
                    if let Some((_, l)) = self.listed.as_ref().filter(|l| l.0 == *r) {
                        // What was opened from here before comes first.
                        files.extend(self.picked.iter().filter(|p| l.contains(p)).cloned());
                        files.extend(l.iter().filter(|p| !self.picked.contains(p)).cloned());
                    }
                }
                if root.is_none() {
                    // Without a folder, the files that are open.
                    files.extend(self.files().iter().filter_map(|f| f.borrow().path.clone()));
                }
                for p in files {
                    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let folder = p.parent().unwrap_or(Path::new(""));
                    let shown = root.as_ref().and_then(|r| folder.strip_prefix(r).ok()).unwrap_or(folder);
                    let mut e = entry(What::File(p.clone()), name);
                    e.detail = shown.to_string_lossy().into_owned();
                    e.icon = None;
                    e.path = if e.detail.is_empty() { e.text.clone() } else { format!("{}/{}", e.detail.replace('\\', "/"), e.text) };
                    v.push(e);
                }
            }
            Kind::Recent => {
                for p in self.settings.recent_folders.clone() {
                    let path = PathBuf::from(&p);
                    let name = path.file_name().map_or(p.clone(), |n| n.to_string_lossy().into_owned());
                    let mut e = entry(What::Folder(path), &name);
                    e.icon = Some(self.icons.folder(&name));
                    e.detail = p;
                    v.push(e);
                }
                for p in self.settings.recent_files.clone() {
                    let path = PathBuf::from(&p);
                    let name = path.file_name().map_or(p.clone(), |n| n.to_string_lossy().into_owned());
                    let mut e = entry(What::File(path), &name);
                    e.detail = p;
                    v.push(e);
                }
            }
            Kind::Line => {}
            Kind::Languages => {
                let now = self.active_tab().map(|t| t.view.document().borrow().language().id);
                for l in languages::ALL.iter().filter(|l| l.listed) {
                    let mut e = entry(What::Language(l.id), l.label);
                    let some: Vec<_> = l.extensions.split(' ').filter(|x| !x.is_empty()).take(4).map(|x| format!(".{}", x.trim_start_matches('.'))).collect();
                    e.detail = if some.is_empty() { l.file_names.split(' ').next().unwrap_or("").into() } else { some.join(" ") };
                    e.checked = now == Some(l.id);
                    v.push(e);
                }
            }
            Kind::Themes => {
                for (n, about) in [("Default", "Warm charcoal with a light Preview"), ("Dark", "Warm charcoal, Monokai-inspired"), ("Light", "Warm paper, Monokai Light-inspired")] {
                    let mut e = entry(What::Theme(n.into()), n);
                    e.detail = about.into();
                    e.checked = self.settings.theme_name == n;
                    v.push(e);
                }
            }
            Kind::Schemes => {
                let now = self.settings.terminal_color_scheme.clone();
                let mut e = entry(What::Scheme(String::new()), "Follow Color Theme");
                e.detail = format!("The Terminal colors of {}", self.settings.theme_name);
                e.checked = now.is_empty();
                v.push(e);
                for n in crate::theme::scheme_names() {
                    let mut e = entry(What::Scheme(n.clone()), &n);
                    e.checked = now == n;
                    v.push(e);
                }
            }
            Kind::Indentation => {
                let now = self.active_tab().map(|t| t.view.indentation());
                for spaces in [true, false] {
                    for n in [2, 4, 8] {
                        let mut e = entry(What::Indent(n, spaces), format!("Indent Using {}: {n}", if spaces { "Spaces" } else { "Tabs" }));
                        e.detail = if spaces { "Insert spaces" } else { "Insert tab characters" }.into();
                        e.checked = now == Some((n, spaces));
                        v.push(e);
                    }
                }
            }
            Kind::Encodings { save } => {
                let now = self.active_tab().map(|t| t.file.borrow().format);
                let mut add = |f: Format, name: String, detail: &str| {
                    let mut e = entry(What::Encoding(f), name);
                    e.detail = detail.into();
                    e.checked = now == Some(f);
                    v.push(e);
                };
                let marked = if *save { "Unicode, with a byte order mark" } else { "Unicode" };
                add(Format::new(Enc::Utf8, false), "UTF-8".into(), if *save { "Unicode, no byte order mark" } else { "Unicode" });
                if *save {
                    add(Format::new(Enc::Utf8, true), "UTF-8 with BOM".into(), marked);
                }
                for (k, name) in [(Enc::Utf16Le, "UTF-16 LE"), (Enc::Utf16Be, "UTF-16 BE"), (Enc::Utf32Le, "UTF-32 LE"), (Enc::Utf32Be, "UTF-32 BE")] {
                    add(Format::new(k, *save), name.into(), marked);
                }
                for (id, name, _) in CODE_PAGES {
                    add(Format::new(Enc::CodePage(*id), false), (*name).into(), &format!("Code page {id}"));
                }
                if !save {
                    add(Format::RAW, Format::RAW.label(), "");
                }
            }
            Kind::Encoding => {
                for (save, name, about) in [(false, "Reopen with Encoding…", "Read the file on disk again as another encoding"), (true, "Save with Encoding…", "Save this text in another encoding")] {
                    let mut e = entry(What::Next(Kind::Encodings { save }), name);
                    e.detail = about.into();
                    v.push(e);
                }
            }
            Kind::Ends => {
                let now = self.active_tab().map(|t| t.view.document().borrow().eol);
                use euklid_edit::Eol;
                for (id, name, about, eol) in [
                    ("edit.convertLineEndingsToCrlf", "CRLF", "Windows line endings", Eol::CrLf),
                    ("edit.convertLineEndingsToLf", "LF", "Unix and macOS line endings", Eol::Lf),
                    ("edit.convertLineEndingsToCr", "CR", "Classic Mac line endings", Eol::Cr),
                ] {
                    let mut e = entry(What::Command(id.into()), name);
                    e.detail = about.into();
                    e.checked = now == Some(eol);
                    v.push(e);
                }
            }
            Kind::Symbols => {
                let Some((text, name, language)) = self.active_tab().map(|t| {
                    let f = t.file.borrow();
                    let d = f.doc.borrow();
                    let b = d.buffer();
                    let end = b.floor(b.len().min(outline::MOST_BYTES + 4));
                    (b.text(0, end), f.name(), d.language())
                }) else {
                    return v;
                };
                let syntax = outline::syntax_for(&name, language);
                let found = outline::extract(&text, syntax);
                self.symbols_note = match () {
                    _ if found.symbols.is_empty() && syntax == outline::Syntax::None => format!("{} files have no symbols.", language.label),
                    _ if found.symbols.is_empty() => "No symbols found in this file.".into(),
                    _ if found.truncated => "Showing the symbols near the start of a large file.".into(),
                    _ => String::new(),
                };
                for s in found.symbols {
                    let mut e = entry(What::Line(s.line, 0), s.name);
                    let kind = if s.container.is_empty() { s.kind } else { format!("{} · {}", s.kind, s.container) };
                    e.detail = format!("{kind} · Ln {}", s.line + 1);
                    v.push(e);
                }
            }
            Kind::Compare => {
                let here = self.active_tab().map(|t| t.file.clone());
                let mut seen = vec![];
                for g in 0..self.groups.len() {
                    for i in 0..self.groups[g].tabs.len() {
                        let f = self.groups[g].tabs[i].file.clone();
                        let id = f.borrow().id;
                        if here.as_ref().is_some_and(|h| h.borrow().id == id) || f.borrow().binary.is_some() || seen.contains(&id) {
                            continue;
                        }
                        seen.push(id);
                        let f = f.borrow();
                        let mut e = entry(What::CompareWith(g, i), f.name());
                        e.detail = f.path.as_ref().and_then(|p| p.parent()).map_or(String::new(), |p| p.to_string_lossy().into_owned());
                        e.icon = Some(self.icons.file(&f.name()));
                        v.push(e);
                    }
                }
                let mut e = entry(What::CompareDisk, "Browse for a file…");
                e.detail = format!("Compare {} with a file on disk", self.active_tab().map(|t| t.file.borrow().name()).unwrap_or_default());
                v.push(e);
            }
            Kind::Editors => {
                for g in 0..self.groups.len() {
                    for i in 0..self.groups[g].tabs.len() {
                        let f = self.groups[g].tabs[i].file.clone();
                        let f = f.borrow();
                        let mut e = entry(What::Editor(g, i), f.name());
                        e.detail = f.path.as_ref().and_then(|p| p.parent()).map_or(String::new(), |p| p.to_string_lossy().into_owned());
                        e.icon = Some(self.icons.file(&f.name()));
                        e.checked = g == self.active && self.groups[g].current == i;
                        e.modified = f.modified();
                        v.push(e);
                    }
                }
            }
        }
        v
    }

    pub fn open_palette(&mut self, kind: Kind) {
        if kind == Kind::Files {
            self.list_files();
        }
        let all = self.entries(&kind);
        let name = || self.active_tab().map(|t| t.file.borrow().name()).unwrap_or_default();
        let hint = match &kind {
            Kind::Commands => "Type a command…".to_owned(),
            Kind::Files => "Search files by name (> commands, : line, @ symbol)".into(),
            Kind::Line => "Type a line number".into(),
            Kind::Languages => "Select Language Mode".into(),
            Kind::Themes => "Select Color Theme".into(),
            Kind::Schemes => "Select Terminal Color Scheme".into(),
            Kind::Indentation => "Select Indentation".into(),
            Kind::Encoding => format!("Encoding: {}", self.active_tab().map(|t| t.file.borrow().format.label()).unwrap_or_default()),
            Kind::Encodings { save: true } => "Save with Encoding".into(),
            Kind::Encodings { save: false } => "Reopen with Encoding".into(),
            Kind::Ends => "Convert Line Endings".into(),
            Kind::Recent => "Open Recent".into(),
            Kind::Editors => "Select an open editor".into(),
            Kind::Symbols => "Go to a symbol in the editor".into(),
            Kind::Compare => format!("Compare {} with…", name()),
            Kind::Keys => "Keyboard Shortcuts (Enter runs the command)".into(),
        };
        let before = match &kind {
            Kind::Themes => self.settings.theme_name.clone(),
            Kind::Schemes => self.settings.terminal_color_scheme.clone(),
            _ => String::new(),
        };
        let back = self.palette.take().map_or(self.place, |p| p.back);
        let back = if matches!(back, Place::Field(_)) { Place::Editor(self.active) } else { back };
        let current = all.iter().position(|e| e.checked && kind != Kind::Commands).unwrap_or(0);
        self.palette = Some(Palette { kind, all, shown: vec![], marks: vec![], found: Default::default(), current, before, back });
        let m = self.model();
        m.set_palette_hint(hint.into());
        m.set_palette_text("".into());
        m.set_palette_open(true);
        self.hold_focus();
        let m = self.model();
        m.set_palette_serial(m.get_palette_serial() + 1);
        self.filter_palette("", true);
    }

    /// Reads the folder for Go to File in a thread; an open list takes what it finds.
    fn list_files(&mut self) {
        let Some(root) = self.explorer.root().map(Path::to_owned) else { return };
        if self.listing {
            return;
        }
        self.listing = true;
        std::thread::spawn(move || {
            let (names, more) = euklid_core::search_files::walk(&root, MOST_FILES, &Default::default(), &|_, _| true);
            let files: Vec<PathBuf> = names.iter().map(|n| root.join(n)).collect();
            let _ = slint::invoke_from_event_loop(move || {
                with(move |a| {
                    a.listing = false;
                    if a.explorer.root() != Some(&root) {
                        // Another folder was opened meanwhile.
                        if a.palette.as_ref().is_some_and(|p| p.kind == Kind::Files) {
                            a.list_files();
                        }
                        return;
                    }
                    let same = a.listed.as_ref().is_some_and(|l| l.0 == root && l.1 == files);
                    a.listed = Some((root, files));
                    a.listed_more = more;
                    if a.palette.as_ref().is_some_and(|p| p.kind == Kind::Files) {
                        if !same {
                            let all = a.entries(&Kind::Files);
                            let p = a.palette.as_mut().unwrap();
                            let on = p.shown.get(p.current).filter(|_| p.current > 0).map(|&i| p.all[i].what.clone());
                            p.all = all;
                            p.found = Default::default();
                            let text = a.model().get_palette_text().to_string();
                            a.filter_palette(&text, false);
                            a.palette_back_to(on);
                        } else {
                            let text = a.model().get_palette_text().to_string();
                            a.filter_palette(&text, true);
                        }
                    }
                })
            });
        });
    }
    /// The line that was chosen before the list changed is chosen again, unless it was the first.
    fn palette_back_to(&mut self, what: Option<What>) {
        let Some(p) = &mut self.palette else { return };
        let at = what.and_then(|w| p.shown.iter().position(|&i| p.all[i].what == w)).unwrap_or(0);
        p.current = at;
        self.model().set_palette_current(at as i32);
    }

    pub fn palette_edited(&mut self, text: &str) {
        // The box for files leads to the others.
        let from = self.palette.as_ref().map(|p| p.kind.clone());
        if matches!(from, Some(Kind::Files | Kind::Commands | Kind::Line)) {
            for (start, kind) in [(">", Kind::Commands), (":", Kind::Line), ("@", Kind::Symbols)] {
                let leads = match kind {
                    Kind::Commands => from == Some(Kind::Files),
                    Kind::Line => from != Some(Kind::Line),
                    _ => true,
                };
                if let Some(rest) = text.strip_prefix(start).filter(|_| leads) {
                    self.open_palette(kind);
                    self.model().set_palette_text(rest.into());
                    return self.filter_palette(rest, false);
                }
            }
        }
        self.filter_palette(text, false);
    }

    fn filter_palette(&mut self, text: &str, keep: bool) {
        let Some(mut p) = self.palette.take() else { return };
        let mut footer = String::new();
        let text = text.trim();
        p.marks.clear();
        if p.kind == Kind::Line {
            let lines = self.active_tab().map_or(1, |t| t.view.document().borrow().buffer().line_count());
            let (l, c) = text.split_once([':', ',']).unwrap_or((text, "1"));
            p.all = match (l.trim().parse::<usize>(), c.trim().parse::<usize>().unwrap_or(1)) {
                (Ok(l), c) if (1..=lines).contains(&l) => vec![entry(What::Line(l - 1, c.max(1) - 1), format!("Go to line {l}"))],
                _ => vec![],
            };
            if p.all.is_empty() {
                let now = self.active_view().map_or(1, |v| v.caret_line_column().0 + 1);
                footer = format!("Current line: {now}. Type a line number between 1 and {lines}.");
            }
            p.shown = (0..p.all.len()).collect();
        } else if text.is_empty() {
            p.shown = (0..p.all.len()).take(500).collect();
        } else {
            // `name:12` is a file and a line of it.
            let query = match p.kind {
                Kind::Files => outline::line_suffix(text).map_or(text.strip_suffix(':').unwrap_or(text), |s| s.0).replace('\\', "/").replace(' ', ""),
                Kind::Commands => text.strip_prefix('>').unwrap_or(text).trim().to_owned(),
                _ => text.to_owned(),
            };
            let pool = if !p.found.0.is_empty() && query.starts_with(&p.found.0) { std::mem::take(&mut p.found.1) } else { (0..p.all.len()).collect() };
            let recent = &self.settings.recent_commands;
            let mut hits: Vec<(i32, usize, Vec<usize>)> = pool.into_iter().filter_map(|i| p.all[i].fits(&query, recent).map(|(s, at)| (s, i, at))).collect();
            p.found = (query, hits.iter().map(|h| h.1).collect());
            hits.sort_by_key(|&(s, i, _)| (-s, i));
            hits.truncate(200);
            p.shown = hits.iter().map(|h| h.1).collect();
            p.marks = hits.into_iter().map(|h| h.2).collect();
            if p.shown.is_empty() {
                footer = match p.kind {
                    Kind::Commands => "No matching commands",
                    Kind::Files => "No matching files",
                    Kind::Symbols => "No matching symbols",
                    Kind::Recent if p.all.is_empty() => "No recent files or folders",
                    _ => "No matching items",
                }
                .into();
            }
        }
        match p.kind {
            Kind::Symbols if p.all.is_empty() || footer.is_empty() => footer = self.symbols_note.clone(),
            Kind::Files if self.explorer.root().is_none() => footer = "Open a folder to search all of its files. Showing open editors.".into(),
            Kind::Files if self.listed.as_ref().map(|l| l.0.as_path()) != self.explorer.root() => footer = "Indexing workspace files…".into(),
            Kind::Files if self.listed_more => footer = format!("Showing the first {MOST_FILES} files of a large workspace."),
            Kind::Files if p.all.is_empty() => footer = "No files in this workspace".into(),
            _ => {}
        }
        if !keep {
            p.current = 0;
        }
        // Commands used before stand first while nothing is typed, with a line under them.
        let recent = p.shown.iter().take_while(|&&i| matches!(&p.all[i].what, What::Command(id) if self.settings.recent_commands.contains(id))).count();
        let parted = p.kind == Kind::Commands && text.is_empty() && recent > 0;
        let rows: Vec<PaletteRow> = p
            .shown
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let e = &p.all[i];
                let icon = e.icon.clone().or_else(|| match &e.what {
                    What::File(_) => Some(self.icons.file(&e.text)),
                    _ => None,
                });
                let prefix = match (&p.kind, &e.what) {
                    (Kind::Commands, What::Command(id)) => match crate::commands::category(id) {
                        "" => String::new(),
                        c => format!("{c}: "),
                    },
                    _ => String::new(),
                };
                PaletteRow {
                    text: e.text.as_str().into(),
                    prefix: prefix.into(),
                    pieces: ModelRc::new(VecModel::from(pieces(&e.text, p.marks.get(n).map_or(&[], |m| m)))),
                    detail: e.detail.as_str().into(),
                    caps: ModelRc::new(VecModel::from(caps(&e.keys))),
                    note: match n {
                        0 if parted => "recently used",
                        _ if parted && n == recent => "other commands",
                        _ => "",
                    }
                    .into(),
                    has_icon: icon.is_some(),
                    icon: icon.unwrap_or_default(),
                    checked: e.checked,
                    dotted: e.modified,
                }
            })
            .collect();
        self.model().set_palette_line(if parted && recent < rows.len() { recent as i32 } else { -1 });
        let m = self.model();
        m.set_palette_rows(ModelRc::new(VecModel::from(rows)));
        m.set_palette_footer(footer.into());
        m.set_palette_current(p.current as i32);
        self.palette = Some(p);
    }

    fn palette_move(&mut self, to: usize) {
        let Some(p) = &mut self.palette else { return };
        p.current = to;
        let what = p.shown.get(to).map(|&i| p.all[i].what.clone());
        self.model().set_palette_current(to as i32);
        // Themes are tried on while the list is walked through.
        self.try_on(what.as_ref());
    }
    fn try_on(&mut self, what: Option<&What>) {
        match what {
            Some(What::Theme(n)) => self.settings.theme_name = n.clone(),
            Some(What::Scheme(n)) => self.settings.terminal_color_scheme = n.clone(),
            _ => return,
        }
        self.apply_theme();
    }

    pub fn palette_key(&mut self, name: &str) -> bool {
        let Some(p) = &self.palette else { return false };
        let n = p.shown.len();
        let i = p.current;
        match name {
            "Esc" => self.close_palette(),
            "Enter" => self.palette_pick(i),
            _ if n == 0 => return false,
            "Down" => self.palette_move((i + 1) % n),
            "Up" => self.palette_move((i + n - 1) % n),
            "PageDown" => self.palette_move((i + 10).min(n - 1)),
            "PageUp" => self.palette_move(i.saturating_sub(10)),
            _ => return false,
        }
        true
    }
    pub fn close_palette(&mut self) {
        let Some(p) = self.palette.take() else { return };
        match p.kind {
            Kind::Themes => self.try_on(Some(&What::Theme(p.before))),
            Kind::Schemes => self.try_on(Some(&What::Scheme(p.before))),
            _ => {}
        }
        self.model().set_palette_open(false);
        self.focus(p.back);
    }
    pub fn palette_pick(&mut self, i: usize) {
        let Some(p) = self.palette.take() else { return };
        let typed = self.model().get_palette_text();
        self.model().set_palette_open(false);
        self.focus(p.back);
        self.place = p.back;
        let Some(what) = p.shown.get(i).map(|&i| p.all[i].what.clone()) else { return };
        match what {
            What::Command(id) => {
                settings::remember(&mut self.settings.recent_commands, &id, settings::MAX_RECENT_COMMANDS);
                self.save_settings_soon();
                self.run(&id);
            }
            What::File(f) => {
                let at = if p.kind == Kind::Files { outline::line_suffix(&typed) } else { None };
                if p.kind == Kind::Files {
                    self.picked.retain(|p| *p != f);
                    self.picked.insert(0, f.clone());
                    self.picked.truncate(20);
                }
                if p.kind == Kind::Recent {
                    return self.open_recent(&f.to_string_lossy(), false);
                }
                self.open_file(&f, at.map(|(_, l, c)| (l - 1, c.max(1) - 1)));
            }
            What::CompareWith(g, i) => {
                let Some(here) = self.active_tab().map(|t| self.compare_source(&t.file)) else { return };
                let there = self.compare_source(&self.groups[g].tabs[i].file);
                self.open_compare(here, there);
            }
            What::CompareDisk => {
                if let Some(here) = self.active_tab().map(|t| self.compare_source(&t.file)) {
                    self.compare_with_disk(here);
                }
            }
            What::Folder(p) => self.open_recent(&p.to_string_lossy(), true),
            What::Line(l, c) => {
                let from = self.location();
                let g = self.active;
                if let Some(v) = self.active_view() {
                    v.go_to(l, c);
                    self.show_as_text(true);
                }
                self.note_jump(from);
                self.edited(g);
                self.focus_editor();
            }
            What::Language(id) => {
                if let (Some(t), Some(l)) = (self.active_tab(), languages::by_id(id)) {
                    let mut d = t.view.document().borrow_mut();
                    d.set_language(l);
                    d.language_overridden = true;
                }
                self.touch_all();
            }
            What::Theme(_) | What::Scheme(_) => {
                self.try_on(Some(&what));
                self.save_settings_soon();
            }
            What::Next(k) => self.open_palette(k),
            What::Indent(n, spaces) => {
                (self.settings.insert_spaces, self.settings.tab_width) = (spaces, n as i64);
                // For this document too, whatever its lines said when it was opened.
                if let Some(v) = self.active_view() {
                    v.document().borrow_mut().indentation = Default::default();
                }
                self.apply_options();
            }
            What::Encoding(f) => self.use_encoding(f, p.kind == Kind::Encodings { save: true }),
            What::Editor(g, i) => self.show_tab(g, i),
        }
    }

    fn use_encoding(&mut self, f: Format, save: bool) {
        let Some(file) = self.active_tab().map(|t| t.file.clone()) else { return };
        if save {
            if file.borrow().format.kind == euklid_core::encoding::Kind::Raw {
                return self.say("A raw-byte document is not text: reopen it with an encoding first.");
            }
            let path = file.borrow().path.clone();
            let done: crate::documents::Then = Box::new(move |a: &mut App| {
                a.touch_all();
                a.say(format!("Saved as {}", f.label()));
            });
            let how = crate::documents::Save { format: Some(f), ..Default::default() };
            return match path {
                Some(p) => self.save_to(&file, &p, how, done),
                None => self.save_as_in(file, how, done),
            };
        }
        let path = file.borrow().path.clone();
        let Some(path) = path else { return self.say("Save the document first: there is no file on disk to read again.") };
        let at = crate::documents::stamp(&path);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return self.tell("Reopen Failed", &e.to_string()),
        };
        let read = euklid_core::encoding::decode_as(&bytes, f.kind);
        match read {
            Err(e) => self.tell("Reopen Failed", &e),
            Ok((text, format)) => {
                let (name, label) = (path.file_name().unwrap_or_default().to_string_lossy().into_owned(), f.label());
                let go = move |a: &mut App| {
                    {
                        let mut o = file.borrow_mut();
                        o.format = format;
                        (o.conflict, o.stamp) = (None, at);
                        o.disk = Some(euklid_core::files::hash(&bytes));
                        let mut d = o.doc.borrow_mut();
                        d.reset(&text);
                        d.set_raw(format.kind == euklid_core::encoding::Kind::Raw);
                        d.set_file(&path.to_string_lossy());
                    }
                    a.touch_all();
                };
                let modified = self.active_tab().is_some_and(|t| t.file.borrow().modified());
                if modified {
                    self.confirm_first("Unsaved Changes", &format!("Reopening {name} as {label} reads the file on disk again and discards the changes you have not saved."), &["Discard and Reopen", "Cancel"], move |a, i| {
                        if i == Some(0) {
                            go(a);
                        }
                    });
                } else {
                    go(self);
                }
            }
        }
    }
}
