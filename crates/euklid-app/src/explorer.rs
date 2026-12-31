//! The folder tree.
use crate::app::{with, App, Pick, Place};
use crate::commands::Item;
use crate::documents::tidy;
use crate::TreeRow;
use euklid_core::files::rename_new;
use euklid_core::settings;
use euklid_core::terminal::links::is_link;
use euklid_core::workspace;
use slint::private_unstable_api::re_exports::KeyboardModifiers;
use slint::{Model as _, ModelRc, VecModel};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub path: PathBuf,
    pub name: String,
    pub folder: bool,
    /// A folder that is a link or a junction stands for another place: it is shown and not browsed, like in the original.
    pub link: bool,
    pub depth: usize,
}

/// A name being typed: of a new thing in a folder, or a new name.
#[derive(Clone, Debug, PartialEq)]
pub enum Editing {
    New { folder: bool },
    Rename,
}

#[derive(Default)]
pub struct Explorer {
    root: Option<PathBuf>,
    pub open: HashSet<PathBuf>,
    /// Cut or copied, for Paste.
    held: Option<(PathBuf, bool)>,
    pub nodes: Vec<Node>,
    pub current: Option<usize>,
    pub editing: Option<(usize, Editing)>,
    model: Rc<VecModel<TreeRow>>,
}

/// `file2` before `file10`, without regard to case.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().flat_map(char::to_lowercase).peekable(), b.chars().flat_map(char::to_lowercase).peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let take = |i: &mut dyn FnMut() -> Option<char>| {
                    let mut s = String::new();
                    while let Some(c) = i() {
                        s.push(c);
                    }
                    s
                };
                let n = take(&mut || x.next_if(char::is_ascii_digit));
                let m = take(&mut || y.next_if(char::is_ascii_digit));
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                if p != q {
                    return p.cmp(&q);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Said when something is no longer where it was, as behind a link that came in between.
const OUTSIDE: &str = "The Explorer changes only what lies in the open folder.";

fn list(folder: &Path, depth: usize) -> Vec<Node> {
    let Ok(d) = std::fs::read_dir(folder) else { return vec![] };
    let mut v: Vec<Node> = d
        .flatten()
        .map(|e| {
            let path = e.path();
            {
                let folder = path.is_dir();
                Node { name: e.file_name().to_string_lossy().into_owned(), folder, link: folder && is_link(&path), path, depth }
            }
        })
        .collect();
    v.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| natural(&a.name, &b.name)));
    v
}

/// `name copy.txt`, `name copy 2.txt` and so on, the first that is free.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let (stem, end) = match name.rfind('.').filter(|i| *i > 0) {
        Some(i) => name.split_at(i),
        None => (name, ""),
    };
    (1..).map(|n| folder.join(if n == 1 { format!("{stem} copy{end}") } else { format!("{stem} copy {n}{end}") })).find(|p| !p.exists()).unwrap()
}
/// Copies a file, or a folder with all it holds, and never goes over what is there. Links are left out and counted.
fn copy_all(from: &Path, to: &Path, left: &mut usize) -> std::io::Result<()> {
    if !from.is_dir() {
        std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
        // The system's own copy takes along what a file carries beside its text.
        let done = std::fs::copy(from, to).and_then(|_| match std::fs::OpenOptions::new().write(true).open(to) {
            Ok(f) => f.sync_all(),
            // A copy that is read-only as the first is.
            Err(_) => Ok(()),
        });
        if done.is_err() {
            // Half a file is worse than none.
            let _ = std::fs::remove_file(to);
        }
        return done;
    }
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if is_link(&e.path()) {
            *left += 1;
        } else {
            copy_all(&e.path(), &to.join(e.file_name()), left)?;
        }
    }
    Ok(())
}
/// Every file of a folder, or the one file, with its time and size.
fn state(at: &Path, out: &mut Vec<(PathBuf, Option<(std::time::SystemTime, u64)>)>) {
    if at.is_dir() && !is_link(at) {
        out.push((at.to_owned(), None));
        std::fs::read_dir(at).into_iter().flatten().flatten().for_each(|e| state(&e.path(), out));
    } else {
        out.push((at.to_owned(), crate::documents::stamp(at)));
    }
}
/// Copies to another disk, and takes the original away only when every part of it stands there.
fn move_across(from: &Path, to: &Path) -> std::io::Result<()> {
    if is_link(from) {
        return Err(std::io::Error::other("A link cannot be moved to another disk."));
    }
    let now = || {
        let mut all = vec![];
        state(from, &mut all);
        all.sort();
        all
    };
    let (before, mut left) = (now(), 0);
    copy_all(from, to, &mut left)?;
    if now() != before {
        return Err(std::io::Error::other("It changed while it was copied, so the original stays where it is, beside the copy."));
    }
    if left > 0 {
        return Err(std::io::Error::other(format!("It holds {left} links that cannot be copied, so the original stays where it is, beside the copy.")));
    }
    if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) }
}

impl Explorer {
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }
    /// Whether an entry still lies in the open folder.
    fn has(&self, entry: &Path) -> bool {
        self.root().is_some_and(|r| workspace::has(r, entry))
    }
    pub fn folder_name(&self) -> String {
        self.root.as_ref().map_or(String::new(), |r| r.file_name().map_or_else(|| r.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()))
    }
    fn fill(&self, folder: &Path, depth: usize, out: &mut Vec<Node>) {
        for n in list(folder, depth) {
            let open = n.folder && !n.link && self.open.contains(&n.path);
            let path = n.path.clone();
            out.push(n);
            if open {
                self.fill(&path, depth + 1, out);
            }
        }
    }
    /// Reads the open folders again, keeping the chosen line.
    pub fn reload(&mut self) {
        let chosen = self.current.and_then(|i| self.nodes.get(i)).map(|n| n.path.clone());
        let mut nodes = vec![];
        if let Some(r) = self.root.clone() {
            self.fill(&r, 0, &mut nodes);
        }
        self.nodes = nodes;
        self.current = chosen.and_then(|p| self.nodes.iter().position(|n| n.path == p));
    }
    fn toggle(&mut self, i: usize, open: bool) {
        let n = self.nodes[i].clone();
        if !n.folder || n.link || self.open.contains(&n.path) == open {
            return;
        }
        if open {
            self.open.insert(n.path.clone());
            let mut inner = vec![];
            self.fill(&n.path, n.depth + 1, &mut inner);
            let count = inner.len();
            self.nodes.splice(i + 1..i + 1, inner);
            if let Some(c) = self.current.as_mut().filter(|c| **c > i) {
                *c += count;
            }
        } else {
            self.open.remove(&n.path);
            let end = self.end_of(i);
            self.nodes.drain(i + 1..end);
            if let Some(c) = self.current.as_mut().filter(|c| **c > i) {
                *c = if *c < end { i } else { *c - (end - i - 1) };
            }
        }
    }
    fn end_of(&self, i: usize) -> usize {
        let d = self.nodes[i].depth;
        (i + 1..self.nodes.len()).find(|&j| self.nodes[j].depth <= d).unwrap_or(self.nodes.len())
    }
}

impl App {
    pub fn show_tree(&mut self) {
        let rows: Vec<TreeRow> = (0..self.explorer.nodes.len())
            .map(|i| {
                let n = &self.explorer.nodes[i];
                TreeRow {
                    icon: if n.folder { self.icons.side_folder(&n.name) } else { self.icons.side_file(&n.name) },
                    name: n.name.as_str().into(),
                    depth: n.depth as i32,
                    folder: n.folder,
                    expanded: self.explorer.open.contains(&n.path),
                    selected: self.explorer.current == Some(i),
                    editing: false,
                    tip: if n.link { format!("{}\nLink to another folder: not browsed here", n.path.display()).into() } else { "".into() },
                }
            })
            .collect();
        let m = &self.explorer.model;
        if m.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                let old = m.row_data(i).unwrap();
                if (&old.name, &old.tip, old.depth, old.folder, old.expanded, old.selected) != (&r.name, &r.tip, r.depth, r.folder, r.expanded, r.selected) {
                    m.set_row_data(i, r);
                }
            }
        } else {
            m.set_vec(rows);
        }
        let ui = self.model();
        if ui.get_tree().row_count() == 0 && m.row_count() > 0 || self.explorer.root.is_none() {
            ui.set_tree(ModelRc::from(m.clone()));
        }
        ui.set_tree_editing(self.explorer.editing.as_ref().map_or(-1, |e| e.0 as i32));
        ui.set_tree_current(self.explorer.current.map_or(-1, |c| c as i32));
        self.sync_watches();
    }

    pub fn open_folder(&mut self, path: PathBuf) {
        let path = tidy(&path);
        if self.only() {
            return self.say(format!("Folders are not opened in Document Only: {}", path.display()));
        }
        if !path.is_dir() {
            return self.tell("Open Folder Failed", &format!("The selected folder could not be opened.\n{}", path.display()));
        }
        self.explorer.open.clear();
        self.explorer.editing = None;
        self.explorer.current = None;
        self.explorer.root = Some(path.clone());
        self.explorer.reload();
        self.search_folder_changed();
        settings::remember(&mut self.settings.recent_folders, &path.to_string_lossy(), settings::MAX_RECENT);
        self.show_side(self.model().get_side_view());
        self.model().set_tree_open(true);
        self.show_tree();
        self.recent_rows();
        self.touch_chrome();
        self.save_settings_soon();
        self.follow_workspace();
    }
    pub fn close_folder(&mut self) {
        self.explorer.root = None;
        self.explorer.nodes.clear();
        self.search_folder_changed();
        self.explorer.current = None;
        self.show_tree();
        self.touch_chrome();
        self.save_settings_soon();
    }
    pub fn pick_folder(&mut self) {
        let d = self.dialog_at("Open Folder", None);
        self.pick(d, Pick::Folder, |a, p| a.open_folder(p[0].clone()));
    }

    /// Opens the folders above a file and chooses its line.
    pub fn reveal_in_tree(&mut self, path: &Path) {
        let Some(root) = self.explorer.root.clone() else { return };
        if !path.starts_with(&root) {
            return;
        }
        self.model().set_tree_open(true);
        let mut above: Vec<PathBuf> = path.ancestors().skip(1).take_while(|p| *p != root).map(Path::to_owned).collect();
        above.reverse();
        for p in above {
            if let Some(i) = self.explorer.nodes.iter().position(|n| n.path == p) {
                self.explorer.toggle(i, true);
            }
        }
        self.explorer.current = self.explorer.nodes.iter().position(|n| n.path == path);
        self.show_tree();
    }

    pub fn tree_click(&mut self, i: usize, kind: i32, m: KeyboardModifiers) {
        let Some(n) = self.explorer.nodes.get(i).cloned() else { return };
        self.explorer.current = Some(i);
        if n.folder {
            if kind == 0 {
                let open = self.explorer.open.contains(&n.path);
                self.explorer.toggle(i, !open);
            }
            self.show_tree();
        } else {
            self.show_tree();
            // With Ctrl or Shift a click only marks the row.
            if !m.control && !m.shift {
                self.open_file(&n.path, None);
                if kind == 0 {
                    self.focus(Place::Tree);
                }
            }
        }
    }

    pub fn tree_key(&mut self, name: &str) -> bool {
        let n = self.explorer.nodes.len();
        if n == 0 {
            return false;
        }
        let i = self.explorer.current.unwrap_or(0);
        let node = self.explorer.nodes[i].clone();
        let open = self.explorer.open.contains(&node.path);
        let page = 15;
        match name {
            "Down" => self.explorer.current = Some(self.explorer.current.map_or(0, |i| (i + 1).min(n - 1))),
            "Up" => self.explorer.current = Some(i.saturating_sub(1)),
            "Home" => self.explorer.current = Some(0),
            "End" => self.explorer.current = Some(n - 1),
            "PageDown" => self.explorer.current = Some((i + page).min(n - 1)),
            "PageUp" => self.explorer.current = Some(i.saturating_sub(page)),
            "Right" if node.folder && !open => self.explorer.toggle(i, true),
            "Right" => self.explorer.current = Some((i + 1).min(n - 1)),
            "Left" if node.folder && open => self.explorer.toggle(i, false),
            "Left" => {
                if let Some(p) = (0..i).rev().find(|&j| self.explorer.nodes[j].depth < node.depth) {
                    self.explorer.current = Some(p);
                }
            }
            "Enter" | "Space" => {
                if node.folder {
                    self.explorer.toggle(i, !open);
                } else {
                    self.open_file(&node.path, None);
                    if name == "Space" {
                        self.focus(Place::Tree);
                    }
                }
            }
            "Ctrl+X" => self.tree_hold(true),
            "Ctrl+C" => self.tree_hold(false),
            "Ctrl+V" => self.tree_paste(),
            "F2" => self.tree_rename(),
            "Delete" => self.tree_delete(),
            _ => return false,
        }
        self.show_tree();
        true
    }

    // ---- Moving and copying ----

    pub fn tree_hold(&mut self, cut: bool) {
        let Some(n) = self.explorer.current.and_then(|i| self.explorer.nodes.get(i)) else { return };
        let text = format!("{} {}. Paste it into a folder.", n.name, if cut { "is cut" } else { "is copied" });
        self.explorer.held = Some((n.path.clone(), cut));
        self.say(text);
    }
    pub fn tree_paste(&mut self) {
        let Some((from, cut)) = self.explorer.held.clone() else { return self.say("Nothing was cut or copied in the Explorer.") };
        let chosen = self.explorer.current.and_then(|i| self.explorer.nodes.get(i));
        let folder = match chosen {
            Some(n) if n.folder => n.path.clone(),
            Some(n) => n.path.parent().unwrap_or(&n.path).to_owned(),
            None => match self.explorer.root() {
                Some(r) => r.to_owned(),
                None => return,
            },
        };
        if cut {
            self.explorer.held = None;
        }
        self.tree_put(&from, &folder, cut);
    }
    /// A row was dragged over another, or let go there.
    pub fn tree_drag(&mut self, from: usize, over: i32, done: bool) {
        let Some(node) = self.explorer.nodes.get(from).cloned() else { return };
        let Some(root) = self.explorer.root().map(Path::to_owned) else { return };
        // Onto a file is into its folder; below the last row is the open folder.
        let folder = match usize::try_from(over).ok() {
            None => None,
            Some(i) => match self.explorer.nodes.get(i) {
                Some(n) if n.folder => Some(n.path.clone()),
                Some(n) => n.path.parent().map(Path::to_owned),
                None => Some(root.clone()),
            },
        };
        let folder = folder.filter(|f| node.path.parent() != Some(f) && !f.starts_with(&node.path));
        let row = folder.as_ref().map_or(-2, |f| self.explorer.nodes.iter().position(|n| n.path == *f).map_or(-1, |i| i as i32));
        self.model().set_tree_drop(if done { -2 } else { row });
        let Some(folder) = folder else { return };
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !done {
            return self.say(format!("Move {} into {name}", node.name));
        }
        self.say("");
        self.confirm(&format!("Move {} into {name}?", node.name), "", &["Move", "Cancel"], move |a, i| {
            if i == Some(0) {
                a.tree_put(&node.path, &folder, true);
            }
            a.focus(Place::Tree);
        });
    }
    fn tree_put(&mut self, from: &Path, folder: &Path, cut: bool) {
        let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if folder.starts_with(from) {
            return self.tell(&format!("{name} stays where it is"), "A folder cannot go into itself.");
        }
        if is_link(folder) || (!cut && is_link(from)) {
            return self.tell(&format!("{name} stays where it is"), "A link stands for another place, which the Explorer leaves alone.");
        }
        let mut to = folder.join(&name);
        if cut && to == from {
            return;
        }
        if !workspace::holds(&self.explorer.root.clone().unwrap_or_default(), folder) || (cut && !self.explorer.has(from)) {
            return self.tell(&format!("{name} stays where it is"), OUTSIDE);
        }
        if to.exists() {
            if cut {
                return self.tell(&format!("{name} was not moved"), "The folder already has something of this name.");
            }
            to = free_name(folder, &name);
        }
        if cut {
            match rename_new(from, &to) {
                Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
                r => return self.tree_landed(&name, from, &to, cut, r),
            }
        }
        // A large folder takes a while. Another disk takes a copy, and the first goes only when the copy stands.
        self.say(format!("{} {name}…", if cut { "Moving" } else { "Copying" }));
        let from = from.to_owned();
        std::thread::spawn(move || {
            let r = if cut { move_across(&from, &to) } else { copy_all(&from, &to, &mut 0) };
            let _ = slint::invoke_from_event_loop(move || with(move |a| a.tree_landed(&name, &from, &to, cut, r)));
        });
    }
    fn tree_landed(&mut self, name: &str, from: &Path, to: &Path, cut: bool, r: std::io::Result<()>) {
        self.say("");
        self.explorer.reload();
        if let Err(e) = r {
            self.show_tree();
            return self.tell(&format!("{name} was not {} whole", if cut { "moved" } else { "copied" }), &e.to_string());
        }
        if cut {
            self.path_moved(from, to);
        }
        self.reveal_in_tree(to);
        self.focus(Place::Tree);
    }

    // ---- New files, names, deleting ----

    pub fn tree_new(&mut self, folder: bool) {
        let Some(root) = self.explorer.root.clone() else { return self.say("Open a folder first.") };
        self.show_side(0);
        if !self.model().get_tree_open() {
            self.model().set_tree_open(true);
            self.explorer.current = None;
        }
        // Inside the chosen folder, or beside the chosen file.
        let (at, depth, parent) = match self.explorer.current {
            Some(i) if self.explorer.nodes[i].link => return self.say("This folder is a link to another place. Open that folder to work in it."),
            Some(i) if self.explorer.nodes[i].folder => {
                self.explorer.toggle(i, true);
                (i + 1, self.explorer.nodes[i].depth + 1, self.explorer.nodes[i].path.clone())
            }
            Some(i) => {
                let n = &self.explorer.nodes[i];
                let first = (0..=i).rev().take_while(|&j| self.explorer.nodes[j].depth >= n.depth).last().unwrap_or(0);
                (first, n.depth, n.path.parent().unwrap_or(&root).to_owned())
            }
            None => (0, 0, root),
        };
        self.explorer.nodes.insert(at, Node { path: parent, name: String::new(), folder, link: false, depth });
        self.explorer.current = Some(at);
        self.explorer.editing = Some((at, Editing::New { folder }));
        self.model().set_tree_edit_text("".into());
        self.show_tree();
    }
    pub fn tree_rename(&mut self) {
        let Some(i) = self.explorer.current else { return };
        self.explorer.editing = Some((i, Editing::Rename));
        self.model().set_tree_edit_text(self.explorer.nodes[i].name.as_str().into());
        self.show_tree();
    }
    /// The name was typed (or given up).
    pub fn tree_commit(&mut self, text: &str, accept: bool) {
        let Some((i, what)) = self.explorer.editing.take() else { return };
        let node = self.explorer.nodes[i].clone();
        let text = text.trim();
        let mut result: Result<Option<PathBuf>, String> = Ok(None);
        if accept && !text.is_empty() && text != node.name {
            let root = self.explorer.root.clone().unwrap_or_default();
            let inside = if what == Editing::Rename { workspace::has(&root, &node.path) } else { workspace::holds(&root, &node.path) };
            result = match euklid_core::files::name_problem(text) {
                Some(p) => Err(p),
                None if !inside => Err(OUTSIDE.into()),
                None => match what {
                    Editing::New { folder } => {
                        let p = node.path.join(text);
                        if p.exists() {
                            Err(format!("{text} already exists."))
                        } else if folder {
                            std::fs::create_dir(&p).map(|_| Some(p)).map_err(|e| e.to_string())
                        } else {
                            std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map(|_| Some(p)).map_err(|e| e.to_string())
                        }
                    }
                    Editing::Rename => {
                        let p = node.path.with_file_name(text);
                        rename_new(&node.path, &p).map(|_| Some(p)).map_err(|e| e.to_string())
                    }
                },
            };
        }
        self.explorer.reload();
        match result {
            Ok(Some(p)) => {
                if what == Editing::Rename {
                    self.path_moved(&node.path, &p);
                }
                self.explorer.reload();
                self.reveal_in_tree(&p);
                if what == (Editing::New { folder: false }) {
                    self.open_file(&p, None);
                } else {
                    self.focus(Place::Tree);
                }
            }
            Ok(None) => self.focus(Place::Tree),
            Err(e) => self.tell("The name could not be used", &e),
        }
        self.show_tree();
    }
    /// Open files follow a file or folder that got another name here.
    fn path_moved(&mut self, from: &Path, to: &Path) {
        for f in self.files() {
            let mut f = f.borrow_mut();
            if let Some(new) = f.path.as_ref().and_then(|p| euklid_core::files::renamed(p, from, to)) {
                f.doc.borrow_mut().set_file(&new.to_string_lossy());
                f.path = Some(new);
            }
        }
        if self.explorer.open.remove(from) {
            self.explorer.open.insert(to.to_owned());
        }
        self.touch_chrome();
    }
    pub fn tree_delete(&mut self) {
        const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
        let Some(n) = self.explorer.current.and_then(|i| self.explorer.nodes.get(i)).cloned() else { return };
        self.confirm("Delete", &format!("Move “{}” to the {TRASH}?", n.name), &["Yes", "Cancel"], move |a, i| {
            if i == Some(0) {
                if n.path.symlink_metadata().is_ok() && !a.explorer.has(&n.path) {
                    return a.tell(&format!("“{}” was not deleted", n.name), OUTSIDE);
                }
                match trash::delete(&n.path) {
                    Ok(()) => a.tree_deleted(),
                    // A network drive or a stick has none, and some things are too large for it.
                    Err(e) if n.path.symlink_metadata().is_ok() => a.delete_for_good(&n, &e.to_string()),
                    Err(_) => a.tree_deleted(),
                }
            }
            a.focus(Place::Tree);
        });
    }

    fn tree_deleted(&mut self) {
        self.explorer.reload();
        self.show_tree();
        self.check_disk();
    }
    fn delete_for_good(&mut self, n: &Node, why: &str) {
        const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
        let (path, name) = (n.path.clone(), n.name.clone());
        self.confirm_first("Delete Permanently", &format!("“{name}” cannot be moved to the {TRASH} ({why}). Delete it permanently? This cannot be undone."), &["Yes", "Cancel"], move |a, i| {
            if i == Some(0) {
                let done = workspace::remove(&a.explorer.root.clone().unwrap_or_default(), &path);
                if let Err(e) = done {
                    a.tell(&format!("{name} was not deleted whole"), &e.to_string());
                }
                a.tree_deleted();
            }
            a.focus(Place::Tree);
        });
        // The answer that does nothing is the one that Enter gives.
    }

    pub fn tree_menu(&mut self, i: i32, x: f32, y: f32) {
        if self.explorer.root.is_none() {
            return;
        }
        self.explorer.current = (i >= 0).then_some(i as usize);
        self.show_tree();
        let short = |id: &str, text: &str| Item::Short(id.into(), text.into());
        let t = |id: &str, text: &str| Item::Text { id: id.into(), text: text.into(), checked: false };
        let mut items = vec![];
        if self.explorer.nodes.get(i.max(0) as usize).is_some_and(|n| i >= 0 && !n.folder) {
            items.push(t("tree.open", "Open"));
        }
        items.extend([short("workspace.newFile", "New File…"), short("workspace.newFolder", "New Folder…")]);
        if i >= 0 {
            items.extend([t("tree.rename", "Rename…"), t("tree.delete", "Delete…")]);
        }
        items.extend([Item::Line, t("tree.copyPath", "Copy Path"), t("tree.copyRelativePath", "Copy Relative Path"), Item::Line]);
        let link = i >= 0 && self.explorer.nodes.get(i as usize).is_some_and(|n| is_link(&n.path));
        items.push(t("tree.system", "Reveal in File Manager"));
        // A terminal or an agent there would be in a place that is not shown here.
        if !link {
            items.push(t("tree.terminal", "Open in Terminal"));
        }
        if i >= 0 && !link {
            items.extend(self.agent_items("tree"));
        }
        self.open_menu(items, x, y);
    }
    /// The chosen line's path, or the open folder.
    pub fn tree_path(&self) -> Option<PathBuf> {
        self.explorer.current.and_then(|i| self.explorer.nodes.get(i)).map(|n| n.path.clone()).or_else(|| self.explorer.root.clone())
    }
    pub fn tree_collapse(&mut self) {
        self.explorer.open.clear();
        self.explorer.reload();
        self.show_tree();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["b10", "B2", "a", "b2a", "b002", "c"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a", "B2", "b002", "b2a", "b10", "c"]);
    }

    #[test]
    fn folders_open_and_close() {
        let d = tempfile::tempdir().unwrap();
        for p in ["a/x/1.txt", "a/2.txt", "b/3.txt", "z.txt"] {
            let p = d.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let mut e = Explorer { root: Some(d.path().into()), ..Default::default() };
        e.reload();
        let names = |e: &Explorer| e.nodes.iter().map(|n| format!("{}{}", n.depth, n.name)).collect::<Vec<_>>().join(" ");
        assert_eq!(names(&e), "0a 0b 0z.txt");
        e.current = Some(2);
        e.toggle(0, true);
        e.toggle(1, true);
        assert_eq!(names(&e), "0a 1x 21.txt 12.txt 0b 0z.txt");
        assert_eq!(e.current, Some(5));
        e.reload();
        assert_eq!(e.current, Some(5));
        e.current = Some(2);
        e.toggle(0, false);
        assert_eq!((names(&e).as_str(), e.current), ("0a 0b 0z.txt", Some(0)));
    }

    #[test]
    fn copies() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        std::fs::create_dir_all(p.join("a/b")).unwrap();
        std::fs::write(p.join("a/b/x.txt"), "x").unwrap();
        copy_all(&p.join("a"), &p.join("c"), &mut 0).unwrap();
        assert_eq!(std::fs::read_to_string(p.join("c/b/x.txt")).unwrap(), "x");
        assert_eq!(free_name(&p.join("a/b"), "x.txt"), p.join("a/b/x copy.txt"));
        std::fs::write(p.join("a/b/x copy.txt"), "").unwrap();
        assert_eq!(free_name(&p.join("a/b"), "x.txt"), p.join("a/b/x copy 2.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_shown_and_not_entered() {
        let d = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("secret.txt"), "x").unwrap();
        let root = d.path().join("root");
        std::fs::create_dir_all(root.join("in")).unwrap();
        std::os::unix::fs::symlink(other.path(), root.join("in/away")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("in/loop")).unwrap();
        let mut e = Explorer { root: Some(root.clone()), ..Default::default() };
        e.reload();
        e.toggle(0, true);
        for i in 1..3 {
            assert!(e.nodes[i].link, "{:?}", e.nodes[i]);
            e.toggle(i, true);
        }
        assert_eq!(e.nodes.len(), 3);
        // A copy leaves them out and says how many; a move to another disk then keeps the original.
        let mut left = 0;
        copy_all(&root, &d.path().join("copy"), &mut left).unwrap();
        assert_eq!(left, 2);
        assert!(move_across(&root, &d.path().join("moved")).is_err());
        assert!(root.join("in/away/secret.txt").exists() && other.path().join("secret.txt").exists());
        std::fs::write(d.path().join("f"), "1").unwrap();
        move_across(&d.path().join("f"), &d.path().join("g")).unwrap();
        assert!(!d.path().join("f").exists());
        // Nothing is written over.
        std::fs::write(d.path().join("h"), "2").unwrap();
        assert!(copy_all(&d.path().join("h"), &d.path().join("g"), &mut 0).is_err());
        assert_eq!(std::fs::read_to_string(d.path().join("g")).unwrap(), "1");
    }
}
