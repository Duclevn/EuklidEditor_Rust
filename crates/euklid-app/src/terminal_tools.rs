//! What the window does with the terminal: links and problems in its output, running files and selections, notes and
//! references for the coding agents that run there.
use crate::app::{with, App, Dialog, Place};
use crate::commands::Item;
use euklid_core::terminal::agents::{self, Agent};
use euklid_core::terminal::links::{self, Candidate, Folders, Target};
use euklid_core::terminal::profiles::Shell;
use euklid_core::terminal::typing::{self, shell_kind, Typed};
use euklid_core::line_commands::TextView;
use euklid_term::{OutputLine, Point};
use slint::Timer;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Rows of output that are read for problems, and paths that are looked for on the disk.
const ROWS: usize = 5000;
const PATHS: usize = 128;

pub enum Link {
    Web(String),
    File { path: PathBuf, line: Option<usize>, column: Option<usize> },
}

/// What an agent is given: a file, lines of it (from 1), or a text that is not on the disk.
#[derive(Default)]
struct Given {
    path: String,
    first: usize,
    last: usize,
    text: Option<(String, String, String)>,
}

/// The first and the last line (from 1) of a selection; one that ends at the start of a line leaves that line out.
fn lines_of(b: &euklid_edit::Buffer, start: usize, end: usize) -> (usize, usize) {
    let (first, last) = (b.line_at(start), b.line_at(end));
    let last = if last > first && b.line_start(last) == end { last - 1 } else { last };
    (first + 1, last + 1)
}

/// Lines of a file that is not on the disk as it is shown: their text, and where it stands.
fn quoted_lines(f: &crate::documents::OpenFile, first: usize, last: usize, text: String, language: &str) -> Given {
    let lines = if first == last { format!("line {first}") } else { format!("lines {first}-{last}") };
    let state = if f.path.is_some() { "with unsaved changes" } else { "not saved" };
    Given { text: Some((format!("{}, {lines} ({state})", f.name()), text, language.into())), ..Default::default() }
}

impl App {
    fn terminal_folders(&self) -> Folders {
        let t = self.terminals.get(self.terminal);
        Folders { shell: t.and_then(|t| t.folder.clone()), start: t.and_then(|t| t.started_in.clone()), workspace: self.explorer.root().map(Path::to_owned) }
    }

    // ---- Links ----

    fn link_at(&self, p: Point) -> Option<(Link, Point, Point)> {
        let t = &self.terminals.get(self.terminal)?.term;
        if let Some(u) = t.hyperlink_at(p) {
            // The cells around it with the same address.
            let line = t.line_at(p);
            let same = |b: usize| t.hyperlink_at(line.cell(b)).as_deref() == Some(&u);
            let starts: Vec<usize> = line.text.char_indices().map(|c| c.0).collect();
            let at = starts.iter().position(|b| line.cell(*b) == line.cell(line.byte(p)))?;
            let first = (0..=at).rev().take_while(|i| same(starts[*i])).last()?;
            let last = (at..starts.len()).take_while(|i| same(starts[*i])).last()?;
            let web = links::web_address(&u)?.to_owned();
            return Some((Link::Web(web), line.cell(starts[first]), line.cell(starts[last])));
        }
        let line = t.line_at(p);
        let at = line.byte(p);
        if at >= line.text.len() {
            return None;
        }
        let near: Vec<Candidate> = links::candidates(&line.text).into_iter().filter(|c| {
            let from = if let Target::File { wide: Some(w), .. } = &c.target { w.0.min(c.start) } else { c.start };
            from <= at && at < c.end
        }).collect();
        if near.is_empty() {
            return None;
        }
        let folders = self.terminal_folders();
        let c = links::choose(near, |p| links::resolve(p, &folders).is_some()).into_iter().find(|c| c.start <= at && at < c.end)?;
        let link = match &c.target {
            Target::Web => Link::Web(links::web_address(&line.text[c.start..c.end])?.to_owned()),
            Target::File { path, line, column, .. } => Link::File { path: links::resolve(path, &folders)?, line: *line, column: *column },
        };
        let last = line.text[..c.end].char_indices().next_back()?.0;
        Some((link, line.cell(c.start), line.cell(last)))
    }
    /// The mouse is at a place with Ctrl down (or not): the link there is underlined.
    pub fn hover_terminal(&mut self, at: Option<(f32, f32)>) {
        let k = self.scale();
        let p = at.and_then(|(x, y)| Some(self.terminals.get(self.terminal)?.term.cell_at(x * k, y * k).0));
        if p == self.term_hover {
            return;
        }
        self.term_hover = p;
        let found = p.and_then(|p| self.link_at(p));
        self.model().set_terminal_link(found.is_some());
        if let Some(t) = self.terminals.get_mut(self.terminal) {
            if t.term.set_hover(found.map(|(_, a, b)| a..=b)) {
                self.term_dirty = true;
                self.touch();
            }
        }
    }
    /// Opens the link at a place; `false` when there is none.
    pub fn open_terminal_link(&mut self, x: f32, y: f32) -> bool {
        let k = self.scale();
        let Some(p) = self.terminals.get(self.terminal).map(|t| t.term.cell_at(x * k, y * k).0) else { return false };
        match self.link_at(p).map(|l| l.0) {
            Some(Link::Web(u)) => self.ask_open_address(&u),
            Some(Link::File { path, line, column }) => self.open_file(&path, line.map(|l| (l - 1, column.unwrap_or(1) - 1))),
            None => return false,
        }
        true
    }

    // ---- Problems ----

    /// Goes through the files with a line number that the last command wrote.
    pub fn go_to_problem(&mut self, forward: bool) {
        let folders = self.terminal_folders();
        let Some(t) = self.terminals.get(self.terminal) else {
            return self.say("Run a command in the Terminal first: F8 goes through the files it names with a line number.");
        };
        let mut known: std::collections::HashMap<String, Option<PathBuf>> = Default::default();
        let mut places: Vec<((i64, usize), Point, Point, PathBuf, usize, usize)> = vec![];
        let lines: Vec<OutputLine> = t.term.output_lines(ROWS);
        for l in &lines {
            let list = links::candidates(&l.text).into_iter().filter(|c| matches!(c.target, Target::File { line: Some(_), .. })).collect();
            let mut look = |p: &str| {
                if !known.contains_key(p) && known.len() >= PATHS {
                    return false;
                }
                known.entry(p.to_owned()).or_insert_with(|| links::resolve(p, &folders)).is_some()
            };
            for c in links::choose(list, &mut look) {
                let Target::File { path, line: Some(line), column, .. } = c.target else { continue };
                let Some(Some(file)) = known.get(&path) else { continue };
                let last = l.text[..c.end].char_indices().next_back().map_or(c.start, |c| c.0);
                let (a, b) = (l.cell(c.start), l.cell(last));
                places.push(((t.term.number_of(a), a.column.0), a, b, file.clone(), line, column.unwrap_or(1)));
            }
        }
        if places.is_empty() {
            return self.say("No file with a line number in the last command's output.");
        }
        let now = t.problem;
        let i = match (now, forward) {
            (None, true) => 0,
            (None, false) => places.len() - 1,
            (Some(n), true) => places.iter().position(|p| p.0 > n).unwrap_or(0),
            (Some(n), false) => places.iter().rposition(|p| p.0 < n).unwrap_or(places.len() - 1),
        };
        let total = places.len();
        let (at, a, b, file, line, column) = places.swap_remove(i);
        let t = &mut self.terminals[self.terminal];
        t.problem = Some(at);
        t.term.show_range(a, b);
        self.term_dirty = true;
        self.touch();
        self.open_file(&file, Some((line - 1, column - 1)));
        self.say(format!("Problem {} of {total}", i + 1));
    }

    // ---- Written files ----

    /// Offers the files that the last command wrote and named, when a preview can show them.
    pub fn look_for_written_files(&mut self, id: u64) {
        let folders = self.terminal_folders();
        let Some(t) = self.terminals.iter_mut().find(|t| t.id == id) else { return };
        if t.term.full_screen_program() {
            return;
        }
        for l in t.term.output_lines(ROWS) {
            for c in links::candidates(&l.text) {
                let Target::File { path, line: None, .. } = c.target else { continue };
                if t.seen.len() >= 32 || t.seen.contains(&path) || euklid_preview::format::detect(&path, euklid_core::languages::shown_for_path(&path).id, false, "").is_none() {
                    continue;
                }
                t.seen.insert(path.clone());
                let Some(file) = links::resolve(&path, &folders) else { continue };
                // File systems keep times in steps of up to two seconds.
                let since = t.command_at - Duration::from_secs(2);
                if file.metadata().and_then(|m| m.modified()).is_ok_and(|m| m >= since) && !t.offer.contains(&file) {
                    t.offer.push(file);
                }
            }
        }
        if let Some(t) = self.terminals.iter_mut().find(|t| t.id == id && !t.offer.is_empty()) {
            t.offered = Some(Instant::now());
            Timer::single_shot(crate::terminals::OFFERED, move || {
                with(move |a| {
                    if let Some(t) = a.terminals.iter_mut().find(|t| t.id == id && t.offered.is_some_and(|o| o.elapsed() >= crate::terminals::OFFERED)) {
                        t.offer.clear();
                        a.show_offer();
                    }
                })
            });
        }
        self.show_offer();
    }
    /// The strip that offers the written files of the shown tab.
    pub fn show_offer(&mut self) {
        let text = match self.terminals.get(self.terminal).map(|t| t.offer.as_slice()) {
            Some([.., last]) => {
                let name = last.file_name().unwrap_or_default().to_string_lossy();
                match self.terminals[self.terminal].offer.len() - 1 {
                    0 => format!("{name} was written."),
                    n => format!("{name} and {n} more were written."),
                }
            }
            _ => String::new(),
        };
        self.model().set_terminal_offer(text.into());
    }
    pub fn answer_offer(&mut self, open: bool) {
        let Some(t) = self.terminals.get_mut(self.terminal) else { return };
        let file = t.offer.pop();
        t.offer.clear();
        self.show_offer();
        match file.filter(|_| open) {
            Some(f) => {
                self.open_file(&f, None);
                if !self.settings.read_mode && !self.model().get_show_preview() {
                    self.run("view.togglePreview");
                }
            }
            None => self.focus(Place::Terminal),
        }
    }

    // ---- Typing into the shell ----

    /// Shows the terminal, starts a shell when none runs, and goes on once that shell waits for text.
    fn when_shell_ready(&mut self, then: impl FnOnce(&mut App, u64) + 'static) {
        if !self.model().get_show_terminal() {
            self.show_terminal(true);
        }
        if self.terminals.is_empty() {
            self.new_terminal(None, None);
        }
        let Some(t) = self.terminals.get(self.terminal) else { return };
        let id = t.id;
        if !t.term.is_running() && !t.waits_for_size {
            self.restart_terminal();
        }
        self.wait_for_shell(id, Instant::now(), Box::new(then));
    }
    fn wait_for_shell(&mut self, id: u64, since: Instant, then: Box<dyn FnOnce(&mut App, u64)>) {
        let Some(t) = self.terminals.iter().find(|t| t.id == id) else { return };
        // A new shell first writes its greeting and its prompt. One that never rests is typed into after a while.
        let rests = t.wrote.is_some_and(|w| w.elapsed() >= Duration::from_millis(300));
        let started = t.started.map_or(Duration::ZERO, |s| s.elapsed());
        if t.term.is_running() && (rests || started >= Duration::from_secs(6)) {
            return then(self, id);
        }
        if since.elapsed() > Duration::from_secs(30) || t.ended {
            return self.say("The Terminal could not start a shell.");
        }
        Timer::single_shot(Duration::from_millis(50), move || with(move |a| a.wait_for_shell(id, since, then)));
    }
    /// Types a command; a program that runs would read it, so that is asked first.
    fn type_command(&mut self, id: u64, text: String, keep_keys: bool) {
        let Some(t) = self.terminals.iter_mut().find(|t| t.id == id) else { return };
        let write = move |a: &mut App| {
            if let Some(t) = a.terminals.iter_mut().find(|t| t.id == id) {
                t.command_started();
                t.command_may_have_changed();
                t.term.type_in(&text);
                if t.term.take_refused() {
                    return a.say("The Terminal did not accept the input.");
                }
            }
            a.watch_agents();
            a.show_offer();
            a.term_dirty = true;
            a.touch();
            if keep_keys {
                a.focus_editor();
            } else {
                a.focus(Place::Terminal);
            }
        };
        if t.term.has_running_command() {
            self.confirm_first(
                "Command Running",
                "The Terminal is running a command. What you run now is typed into that command.",
                &["Type Anyway", "Cancel"],
                move |a, i| {
                    if i == Some(0) {
                        write(a);
                    }
                },
            );
        } else {
            write(self);
        }
    }
    fn say_or(&mut self, t: Typed) -> Option<String> {
        t.map_err(|e| self.say(e)).ok()
    }

    pub fn run_active_file(&mut self) {
        let Some(file) = self.active_tab().map(|t| t.file.clone()) else { return };
        let Some(path) = file.borrow().path.clone() else { return self.say("Save the file first to run it.") };
        if !typing::can_run(&path.to_string_lossy()) {
            return self.say("Files of this type cannot be run.");
        }
        // The shell runs what is on the disk.
        let start = move |a: &mut App| {
            a.when_shell_ready(move |a, id| {
                let Some(t) = a.terminals.iter().find(|t| t.id == id) else { return };
                let command = typing::run_file(&path.to_string_lossy(), shell_kind(&t.shell.program)).and_then(|c| typing::input(&c));
                if let Some(c) = a.say_or(command) {
                    a.type_command(id, c, false);
                }
            })
        };
        if file.borrow().modified() {
            self.save_then(vec![file], start);
        } else {
            start(self);
        }
    }

    /// The selection, else the block of shell commands around the caret in Markdown, else the line.
    pub fn run_selection(&mut self) {
        if self.reads(self.active) {
            return;
        }
        let Some(v) = self.active_view() else { return };
        let selected = v.selected_texts();
        let text = if selected.is_empty() {
            let d = v.document().borrow();
            let b = d.buffer();
            let line = b.line_at(v.main_selection().caret);
            let block = (d.language().id == "markdown").then(|| typing::shell_block(&d.text(), line)).flatten();
            block.unwrap_or_else(|| b.text(b.line_start(line), b.line_end(line)))
        } else {
            selected.join("\n")
        };
        if let Some(text) = self.say_or(typing::input(&text)) {
            self.when_shell_ready(move |a, id| a.type_command(id, text, true));
        }
    }

    pub fn open_in_terminal(&mut self, folder: PathBuf) {
        if !folder.is_dir() {
            return self.say("That folder does not exist.");
        }
        if self.terminals.get(self.terminal).is_none_or(|t| !t.term.is_running()) {
            return self.new_terminal(None, Some(folder));
        }
        self.when_shell_ready(move |a, id| {
            let Some(t) = a.terminals.iter().find(|t| t.id == id) else { return };
            let command = typing::change_folder(&folder.to_string_lossy(), shell_kind(&t.shell.program)).and_then(|c| typing::input(&c));
            if let Some(c) = a.say_or(command) {
                a.type_command(id, c, false);
            }
        });
    }

    /// After another folder was opened: the tabs that wait at a prompt elsewhere may go there too.
    pub fn follow_workspace(&mut self) {
        let Some(root) = self.explorer.root().map(Path::to_owned) else { return };
        let away: Vec<u64> = self
            .terminals
            .iter()
            .filter(|t| t.term.is_running() && !t.term.has_running_command() && t.here().is_some_and(|f| f != &root && euklid_core::files::below(&root, f).is_none()))
            .map(|t| t.id)
            .collect();
        if away.is_empty() {
            return;
        }
        match self.settings.terminal_follow_workspace.as_str() {
            "never" => {}
            "always" => self.change_folders(&away, &root),
            _ => {
                let what = if away.len() == 1 { "Change the Terminal to the new folder?".into() } else { format!("Change the {} Terminal tabs waiting at a prompt to the new folder?", away.len()) };
                self.confirm("Change Terminal Folder", &format!("{what}\n{}", root.display()), &["Change Folder", "Every Time", "Never", "Not Now"], move |a, i| {
                    let always = match i {
                        Some(1) => "always",
                        Some(2) => "never",
                        _ => "",
                    };
                    if !always.is_empty() {
                        a.settings.terminal_follow_workspace = always.into();
                        a.save_settings_soon();
                    }
                    if matches!(i, Some(0 | 1)) {
                        a.change_folders(&away, &root);
                    }
                });
            }
        }
    }
    fn change_folders(&mut self, ids: &[u64], root: &Path) {
        let (mut changed, mut busy, mut problem) = (0, 0, None);
        for t in self.terminals.iter_mut().filter(|t| ids.contains(&t.id)) {
            // No program runs is not enough: a script may ask something, or half a command may stand there.
            if t.term.has_running_command() || !t.term.at_empty_prompt() {
                busy += 1;
                continue;
            }
            match typing::change_folder(&root.to_string_lossy(), shell_kind(&t.shell.program)).and_then(|c| typing::input(&c)) {
                Ok(c) => {
                    t.term.type_in(&c);
                    t.command_started();
                    t.command_may_have_changed();
                    t.folder = Some(root.to_owned());
                    changed += 1;
                }
                Err(e) => problem = Some(e),
            }
        }
        self.touch_chrome();
        self.say(match (problem, changed, busy) {
            (Some(e), ..) => e,
            (_, 0, _) => "The Terminal is not at an empty prompt; its folder was left as it is.".into(),
            (_, 1, 0) => "The Terminal changed to the new folder.".into(),
            (_, n, 0) => format!("{n} Terminal tabs changed to the new folder."),
            (_, n, b) => format!("{n} Terminal tabs changed to the new folder; {b} not at an empty prompt kept theirs."),
        });
    }

    // ---- References, notes, output ----

    /// The file, the open folder and the lines that a note or a reference is about.
    fn place_in_file(&mut self, caret_line: bool) -> Option<(String, String, usize, usize)> {
        let root = self.explorer.root().map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
        let reads = self.reads(self.active);
        let t = self.active_tab()?;
        let path = t.file.borrow().path.as_ref()?.to_string_lossy().into_owned();
        let d = t.view.document().borrow();
        let s = t.view.main_selection();
        let (a, b) = if (s.is_empty() && !caret_line) || reads { (0, 0) } else { lines_of(d.buffer(), s.start(), s.end()) };
        Some((path, root, a, b))
    }
    /// The names are typed where the program in the terminal reads, a shell or not, and nothing is run.
    pub fn drop_on_terminal(&mut self, files: &[PathBuf]) {
        let Some(t) = self.terminals.get(self.terminal).filter(|t| t.term.is_running()) else { return };
        let names: Vec<String> = files.iter().filter(|f| f.as_os_str().len() <= 1024).take(16).map(|f| f.to_string_lossy().into_owned()).collect();
        let Some(text) = self.say_or(typing::dropped_paths(&names, shell_kind(&t.shell.program))) else { return };
        let now = self.terminal;
        self.terminals[now].term.type_in(&text);
        self.focus(Place::Terminal);
    }
    fn write_at_prompt(&mut self, text: Typed) {
        let Some(text) = self.say_or(text) else { return };
        let write = move |a: &mut App, id: u64| {
            if let Some(t) = a.terminals.iter_mut().find(|t| t.id == id) {
                t.term.type_in(&text);
                if t.term.take_refused() {
                    a.say("The Terminal did not accept the input.");
                }
            }
            a.focus(Place::Terminal);
        };
        // A shell that runs takes it at once: an agent at work never rests.
        match self.terminals.get(self.terminal).filter(|t| t.term.is_running()).map(|t| t.id) {
            Some(id) if self.model().get_show_terminal() => write(self, id),
            _ => self.when_shell_ready(write),
        }
    }
    pub fn insert_file_reference(&mut self) {
        let Some((path, root, a, b)) = self.place_in_file(false) else { return self.say("Open a saved file to insert a reference to it.") };
        self.write_at_prompt(typing::file_reference(&path, &root, a, b));
    }
    pub fn add_note(&mut self) {
        let Some((path, root, a, b)) = self.place_in_file(true) else { return self.say("Open a saved file and select the lines to add a note about.") };
        let lines = match (a, b) {
            (0, _) => "this file".into(),
            (a, b) if a == b => format!("line {a}"),
            (a, b) => format!("lines {a} to {b}"),
        };
        self.dialog(Dialog {
            default: 0,
            title: format!("Note about {lines}"),
            text: "It is written at the prompt of the Terminal, and you send it.".into(),
            buttons: vec!["Add Note".into(), "Cancel".into()],
            input: Some(String::new()),
            warning: false,
            links: vec![],
            answer: Box::new(move |app, i, text| {
                if i != Some(0) {
                    return;
                }
                match typing::note(&path, &root, a, b, &text) {
                    // Nothing was typed, or something that cannot be: the field stays, and the reason is said.
                    Err(e) => {
                        app.say(e);
                        app.add_note();
                    }
                    t => app.write_at_prompt(t),
                }
            }),
        });
    }
    /// The selection of the terminal, else everything it holds, as a new document.
    pub fn output_to_editor(&mut self) {
        const MOST: usize = 1_300_000;
        let Some(t) = self.terminals.get(self.terminal) else { return self.say("The Terminal has no output to open yet.") };
        let selected = t.term.own_selection();
        let chosen = selected.is_some();
        let mut text = selected.unwrap_or_else(|| t.term.all_text());
        if text.trim().is_empty() {
            return self.say("The Terminal has no output to open.");
        }
        let cut = text.len() > MOST;
        if cut && chosen {
            text.truncate(text.floor_char_boundary(MOST));
        } else if cut {
            // What came last matters most; it starts with a whole line.
            let from = text.ceil_char_boundary(text.len() - MOST);
            text = text[from..].split_once('\n').map_or("", |s| s.1).to_owned();
        }
        let name = format!("{} output", self.terminal_label(self.terminal));
        self.new_file_named(&text, &name);
        self.say(match (cut, chosen) {
            (false, true) => "Opened the selection in a new document.",
            (false, false) => "Opened the Terminal output in a new document.",
            (true, true) => "Opened the beginning of the selection; the rest was too long (about 1 MB at most) and was left out.",
            (true, false) => "Opened the last part of the output; the earlier part was too long (about 1 MB at most) and was left out.",
        });
    }

    // ---- Agents ----

    /// The tabs in which an agent runs, the shown one first.
    fn agent_tabs(&mut self) -> Vec<(u64, &'static Agent, String)> {
        let shown = self.terminals.get(self.terminal).map(|t| t.id);
        let names: Vec<String> = (0..self.terminals.len()).map(|i| self.terminal_label(i)).collect();
        let mut v: Vec<_> = self.terminals.iter_mut().zip(names).filter_map(|(t, n)| Some((t.id, t.find_agent(false)?, n))).collect();
        v.sort_by_key(|t| Some(t.0) != shown);
        v
    }
    /// The lines of a menu that give something to a running agent: `what` is `editor`, `tab` or `tree`.
    pub fn agent_items(&mut self, what: &str) -> Vec<Item> {
        let tabs = self.agent_tabs();
        let selected = what == "editor" && self.active_tab().is_some_and(|t| t.view.has_selection());
        let add = match what {
            "chosen" => "Add Selection to",
            "shown" => "Add Shown Lines to",
            _ if selected => "Add Selection to",
            _ => "Add to",
        };
        let many = tabs.len() > 1;
        let mut items: Vec<Item> = tabs
            .into_iter()
            .map(|(id, a, label)| {
                let text = if many && label != a.title { format!("{add} {} ({label})", a.title) } else { format!("{add} {}", a.title) };
                Item::Text { id: format!("agent:{id}:{what}"), text, checked: false }
            })
            .collect();
        if !items.is_empty() {
            items.insert(0, Item::Line);
        }
        items
    }
    pub fn agent_chosen(&mut self, rest: &str) {
        let Some((id, what)) = rest.split_once(':') else { return };
        let given = match what {
            "tree" => self.tree_path().map(|p| Given { path: p.to_string_lossy().into_owned(), ..Default::default() }),
            "chosen" | "shown" => self.given_from_page(),
            w => self.given_from_editor(w == "editor"),
        };
        if let Some(g) = given {
            self.give_to_agent(id.parse().unwrap_or(0), g);
        }
    }
    pub fn add_to_agent(&mut self) {
        let Some(g) = self.given_from_editor(true) else { return self.say("Open a saved file, or select text, to add it to an agent.") };
        match self.agent_tabs().first().map(|t| t.0) {
            Some(id) => self.give_to_agent(id, g),
            None => self.say("No coding agent is running in the Terminal. Start Claude Code, Codex or another agent in a Terminal tab."),
        }
    }
    /// Selected lines of a file that is saved go by name; other selected text goes as a quote.
    fn given_from_editor(&self, selection: bool) -> Option<Given> {
        let reads = self.reads(self.active);
        let t = self.active_tab()?;
        let f = t.file.borrow();
        if f.binary.is_some() || f.doc.borrow().raw() {
            return None;
        }
        let path = f.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let s = t.view.main_selection();
        if !selection || reads || s.is_empty() {
            return path.map(|path| Given { path, ..Default::default() });
        }
        let d = f.doc.borrow();
        let (first, last) = lines_of(d.buffer(), s.start(), s.end());
        if let Some(path) = path.filter(|_| !d.is_modified()) {
            return Some(Given { path, first, last, text: None });
        }
        let language = if d.language().id == "plaintext" { "" } else { d.language().id };
        Some(quoted_lines(&f, first, last, d.buffer().text(s.start(), s.end()), language))
    }
    fn given_from_page(&self) -> Option<Given> {
        let (first, last, _) = self.page_lines()?;
        let f = self.active_tab()?.file.clone();
        let f = f.borrow();
        let d = f.doc.borrow();
        if let Some(path) = f.path.as_ref().filter(|_| !d.is_modified()) {
            return Some(Given { path: path.to_string_lossy().into_owned(), first: first + 1, last: last + 1, text: None });
        }
        let b = d.buffer();
        Some(quoted_lines(&f, first + 1, last + 1, b.text(b.line_start(first), b.line_end(last)), "markdown"))
    }
    fn give_to_agent(&mut self, id: u64, g: Given) {
        let Some(i) = self.terminals.iter().position(|t| t.id == id) else { return };
        // The menu may have stood open for a while: the text must not go to the shell that the agent left.
        let Some(agent) = self.terminals[i].find_agent(true) else {
            return self.say("The agent is no longer running in that Terminal tab; nothing was added.");
        };
        let folder = self.terminals[i].here().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let (text, name) = match &g.text {
            Some((source, text, language)) => (agents::quoted(source, text, language), "the selection".to_owned()),
            None => {
                let r = agent.reference(&g.path, &folder, g.first, g.last);
                let name = r.as_deref().unwrap_or("").trim().to_owned();
                (r, name)
            }
        };
        let Some(text) = text else {
            return self.say(if g.text.is_some() { "The selection is blank or larger than 64 KB; nothing was added." } else { "This name cannot be typed at a prompt; nothing was added." });
        };
        if !self.model().get_show_terminal() {
            self.show_terminal(true);
        }
        self.select_terminal(i);
        self.terminals[i].term.paste(&text);
        self.say(format!("Added {name} to {}", agent.title));
    }

    // ---- Profiles ----

    pub fn open_profiles(&mut self) {
        let p = self.config.join("profiles.json");
        if !p.exists() {
            let names: Vec<String> = self.found_shells().into_iter().map(|s| s.name).collect();
            let _ = std::fs::create_dir_all(&self.config);
            if let Err(e) = std::fs::write(&p, euklid_core::terminal::profiles::template(&names)) {
                return self.tell("The file could not be made", &e.to_string());
            }
        }
        self.open_file(&p, None);
    }
    fn found_shells(&mut self) -> Vec<Shell> {
        if self.shells.found.is_empty() {
            self.refresh_shells();
        }
        self.shells.found.iter().chain(self.shells.developer.iter().flatten()).cloned().collect()
    }
    /// The shells of this computer and the user's own profiles, with what is wrong in their file.
    pub fn profiles(&mut self) -> (Vec<Shell>, Vec<String>) {
        use euklid_core::terminal::profiles::{merge, parse, Parsed};
        let mut problems = vec![];
        let parsed = match std::fs::read_to_string(self.config.join("profiles.json")) {
            Ok(s) => parse(&s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Parsed::default(),
            Err(e) => Parsed { problems: vec![e.to_string()], ..Default::default() },
        };
        problems.extend(parsed.problems.iter().cloned());
        (merge(self.found_shells(), &parsed, &mut problems), problems)
    }
}
