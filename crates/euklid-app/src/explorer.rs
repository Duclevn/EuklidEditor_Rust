//! The folder tree.
use crate::app::{App, Pick, Place};
use crate::commands::Item;
use crate::documents::tidy;
use crate::TreeRow;
use euklid_core::settings;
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
    pub depth: usize,
}

/// A name being typed: of a new thing in a folder, or a new name.
#[derive(Clone, Debug, PartialEq)]
enum Editing {
    New { folder: bool },
    Rename,
}

#[derive(Default)]
pub struct Explorer {
    root: Option<PathBuf>,
    open: HashSet<PathBuf>,
    pub nodes: Vec<Node>,
    pub current: Option<usize>,
    editing: Option<(usize, Editing)>,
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
                let mut take = |i: &mut dyn FnMut() -> Option<char>| {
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

fn list(folder: &Path, depth: usize) -> Vec<Node> {
    let Ok(d) = std::fs::read_dir(folder) else { return vec![] };
    let mut v: Vec<Node> = d
        .flatten()
        .map(|e| {
            let path = e.path();
            Node { name: e.file_name().to_string_lossy().into_owned(), folder: path.is_dir(), path, depth }
        })
        .collect();
    v.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| natural(&a.name, &b.name)));
    v
}

/// Why a name cannot be used, by the rules of Windows (so that a folder can be shared).
pub fn name_problem(name: &str) -> Option<&'static str> {
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    if name.trim().is_empty() || name == "." || name == ".." {
        Some("A name is needed.")
    } else if name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)) {
        Some("A name cannot hold < > : \" / \\ | ? *")
    } else if name.ends_with([' ', '.']) {
        Some("A name cannot end with a space or a dot.")
    } else if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit())
    {
        Some("Windows keeps this name for a device.")
    } else {
        None
    }
}

impl Explorer {
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }
    pub fn folder_name(&self) -> String {
        self.root.as_ref().map_or(String::new(), |r| r.file_name().map_or_else(|| r.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()))
    }
    fn fill(&self, folder: &Path, depth: usize, out: &mut Vec<Node>) {
        for n in list(folder, depth) {
            let open = n.folder && self.open.contains(&n.path);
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
        if !n.folder || self.open.contains(&n.path) == open {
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
                    icon: if n.folder { self.icons.folder(&n.name) } else { self.icons.file(&n.name) },
                    name: n.name.as_str().into(),
                    depth: n.depth as i32,
                    folder: n.folder,
                    expanded: self.explorer.open.contains(&n.path),
                    selected: self.explorer.current == Some(i),
                    editing: false,
                }
            })
            .collect();
        let m = &self.explorer.model;
        if m.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                let old = m.row_data(i).unwrap();
                if (&old.name, old.depth, old.folder, old.expanded, old.selected) != (&r.name, r.depth, r.folder, r.expanded, r.selected) {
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
    }

    pub fn open_folder(&mut self, path: PathBuf) {
        let path = tidy(&path);
        if !path.is_dir() {
            return self.tell("The folder could not be opened", &path.to_string_lossy());
        }
        self.explorer.open.clear();
        self.explorer.editing = None;
        self.explorer.current = None;
        self.explorer.root = Some(path.clone());
        self.explorer.reload();
        settings::remember(&mut self.settings.recent_folders, &path.to_string_lossy(), settings::MAX_RECENT);
        self.model().set_show_side(true);
        self.show_tree();
        self.recent_rows();
        self.touch_chrome();
        self.save_settings_soon();
    }
    pub fn close_folder(&mut self) {
        self.explorer.root = None;
        self.explorer.nodes.clear();
        self.explorer.current = None;
        self.show_tree();
        self.touch_chrome();
        self.save_settings_soon();
    }
    pub fn pick_folder(&mut self) {
        let mut d = rfd::FileDialog::new().set_title("Open Folder");
        if let Some(p) = self.explorer.root().and_then(Path::parent) {
            d = d.set_directory(p);
        }
        self.pick(d, Pick::Folder, |a, p| a.open_folder(p[0].clone()));
    }

    /// Opens the folders above a file and chooses its line.
    pub fn reveal_in_tree(&mut self, path: &Path) {
        let Some(root) = self.explorer.root.clone() else { return };
        if !path.starts_with(&root) {
            return;
        }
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
            if m.control && self.groups.len() == 1 {
                self.add_group();
                self.active = 1;
            }
            // One click shows the file; a double click keeps its tab.
            self.open_file_as(&n.path, None, kind == 0);
            if kind == 2 {
                if let Some(t) = self.groups[self.active].current_mut() {
                    t.passing = false;
                }
                self.touch_chrome();
            } else {
                self.focus(Place::Tree);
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
                    self.open_file_as(&node.path, None, name == "Space");
                    if name == "Space" {
                        self.focus(Place::Tree);
                    }
                }
            }
            "F2" => self.tree_rename(),
            "Delete" => self.tree_delete(),
            _ => return false,
        }
        self.show_tree();
        true
    }

    // ---- New files, names, deleting ----

    pub fn tree_new(&mut self, folder: bool) {
        let Some(root) = self.explorer.root.clone() else { return self.say("Open a folder first.") };
        self.model().set_show_side(true);
        self.model().set_side_view(0);
        // Inside the chosen folder, or beside the chosen file.
        let (at, depth, parent) = match self.explorer.current {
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
        self.explorer.nodes.insert(at, Node { path: parent, name: String::new(), folder, depth });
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
            result = match name_problem(text) {
                Some(p) => Err(p.into()),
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
                        // Only the case changes: the same file on Windows.
                        if p.exists() && !text.eq_ignore_ascii_case(&node.name) {
                            Err(format!("{text} already exists."))
                        } else {
                            std::fs::rename(&node.path, &p).map(|_| Some(p)).map_err(|e| e.to_string())
                        }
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
            if let Some(rest) = f.path.as_ref().and_then(|p| p.strip_prefix(from).ok()).map(Path::to_owned) {
                f.path = Some(if rest.as_os_str().is_empty() { to.to_owned() } else { to.join(rest) });
            }
        }
        if self.explorer.open.remove(from) {
            self.explorer.open.insert(to.to_owned());
        }
        self.touch_chrome();
    }
    pub fn tree_delete(&mut self) {
        let Some(n) = self.explorer.current.and_then(|i| self.explorer.nodes.get(i)).cloned() else { return };
        let what = if n.folder { "The folder and all it holds go" } else { "The file goes" };
        self.confirm(&format!("Delete {}?", n.name), &format!("{what} to the recycle bin."), &["Delete", "Cancel"], move |a, i| {
            if i == Some(0) {
                if let Err(e) = trash::delete(&n.path) {
                    a.tell(&format!("{} was not deleted", n.name), &e.to_string());
                }
                a.explorer.reload();
                a.show_tree();
                a.check_disk();
            }
            a.focus(Place::Tree);
        });
    }

    pub fn tree_menu(&mut self, i: i32, x: f32, y: f32) {
        if self.explorer.root.is_none() {
            return;
        }
        self.explorer.current = (i >= 0).then_some(i as usize);
        self.show_tree();
        let c = |id: &str| Item::Command(id.into());
        let t = |id: &str, text: &str| Item::Text { id: id.into(), text: text.into(), checked: false };
        let mut items = vec![c("workspace.newFile"), c("workspace.newFolder"), Item::Line];
        if i >= 0 {
            items.extend([t("tree.rename", "Rename…"), t("tree.delete", "Delete"), Item::Line, t("tree.copyPath", "Copy Path"), t("tree.copyRelativePath", "Copy Relative Path")]);
        }
        items.extend([t("tree.terminal", "Open in Terminal"), t("tree.system", "Show in File Manager"), Item::Line, t("tree.reload", "Refresh")]);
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
    fn names() {
        for bad in ["", "..", "a/b", "nul.txt", "COM1", "x.", "a:b"] {
            assert!(name_problem(bad).is_some(), "{bad}");
        }
        for good in ["a", ".gitignore", "tệp mới.md", "console", "com"] {
            assert!(name_problem(good).is_none(), "{good}");
        }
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
}
