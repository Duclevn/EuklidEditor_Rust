//! What Claude Code may ask of the editor over its link: open a file, read the selection, and show a change for review.
//!
//! - An accepted change goes through the document (one step of Undo) and the normal save.
//! - A document with unsaved changes is never touched, nor one that changed since the review was shown.
//! - Every review is answered: accepted, rejected, or rejected because its window closed. Claude waits for it.
//! - Only absolute paths of this computer count. Nothing that a client sends is written to a log.
use crate::app::{with, App, Place};
use crate::comparing::{Source, MOST_BYTES};
use euklid_core::encoding::{self, Format};
use euklid_core::files::{self, Hash};
use euklid_core::ide::{self, Event, Server, Step};
use euklid_core::line_commands::TextView;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const NAME: &str = "Euklid Editor";
const LONGEST_SELECTION: usize = 64 * 1024;
/// Reviews that wait at once.
const REVIEWS: usize = 16;
/// And from one Claude Code.
const REVIEWS_OF_ONE: usize = 8;
/// A review opens by itself, perhaps while something is typed in the terminal: for this long no key answers it.
const FRESH: Duration = Duration::from_millis(500);
/// How long Claude Code has to write an accepted change itself.
const WRITES: Duration = Duration::from_secs(3);
const STALE: &str = "the document changed while you reviewed it.";

pub struct Review {
    client: u64,
    /// Of the request that waits for the answer.
    id: Value,
    tab: String,
    path: PathBuf,
    /// What the file held when the review was shown; `None` for a new file.
    disk: Option<Hash>,
    format: Format,
    text: String,
    left: Source,
}

#[derive(Default)]
pub struct Claude {
    server: Option<Server>,
    /// The first one is shown.
    reviews: Vec<Review>,
    shown: Option<Value>,
    /// Since when it is shown.
    since: Option<Instant>,
    /// It was left without an answer, to look at something else; the status bar leads back to it.
    aside: bool,
    /// The programs that are connected, as they are named when one is to be chosen.
    names: Vec<(u64, usize, Instant)>,
    connected: usize,
}

/// An absolute path on a disk of this computer: a network path would make Windows sign in to another one.
fn local(p: &str) -> Option<PathBuf> {
    euklid_core::local_path::is_local(p).then(|| crate::documents::tidy(Path::new(p)))
}
fn failure(why: &str) -> Value {
    json!({"success": false, "message": why})
}
fn file_url(p: &Path) -> String {
    let mut u = String::from(if cfg!(windows) { "file:///" } else { "file://" });
    for b in p.to_string_lossy().replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            u.push(b as char);
        } else {
            u += &format!("%{b:02X}");
        }
    }
    u
}

impl App {
    /// For a shell that is about to start: the link runs, and these variables lead Claude Code to it.
    pub fn claude_environment(&mut self) -> Vec<(String, String)> {
        if !self.settings.claude_code_link {
            return vec![];
        }
        let mut folders: Vec<PathBuf> = self.explorer.root().map(|r| r.to_owned()).into_iter().collect();
        if let Some(f) = self.terminal_folder().filter(|f| !folders.contains(f)) {
            folders.push(f);
        }
        if let Some(s) = &mut self.claude.server {
            s.set_folders(folders, NAME);
        } else {
            let Some(folder) = ide::lock_folder() else { return vec![] };
            let started = Server::start(&folder, NAME, folders, |e| {
                let _ = slint::invoke_from_event_loop(move || with(move |a| a.claude_event(e)));
            });
            match started {
                Ok(s) => self.claude.server = Some(s),
                Err(e) => {
                    self.say(format!("The Claude Code link could not start: {e}"));
                    return vec![];
                }
            }
        }
        let port = self.claude.server.as_ref().map_or(0, Server::port);
        vec![("CLAUDE_CODE_SSE_PORT".into(), port.to_string()), ("ENABLE_IDE_INTEGRATION".into(), "true".into())]
    }
    /// The link is there only while a shell runs.
    pub fn claude_may_rest(&mut self) {
        if self.claude.server.is_some() && !self.terminals.iter().any(|t| t.term.is_running()) {
            self.stop_claude();
        }
    }
    pub fn stop_claude(&mut self) {
        while let Some(r) = self.claude.reviews.pop() {
            self.answer_review(&r, None);
        }
        self.show_review();
        self.claude.server = None;
        self.claude.names.clear();
    }

    fn claude_event(&mut self, e: Event) {
        match e {
            Event::Opened(client) => {
                self.claude.connected += 1;
                self.claude.names.push((client, self.claude.connected, Instant::now()));
                self.say("Claude Code connected to this window");
            }
            Event::Closed(client) => {
                self.claude.names.retain(|n| n.0 != client);
                self.claude.reviews.retain(|r| r.client != client);
                self.show_review();
                self.say("Claude Code disconnected");
            }
            Event::Message(client, text) => match ide::answer(&text) {
                Step::Nothing => {}
                Step::Reply(r) => self.claude_send(client, &r),
                Step::Tool { id, name, arguments } => self.claude_tool(client, id, &name, &arguments),
            },
        }
    }
    fn claude_send(&self, client: u64, text: &str) {
        if let Some(s) = &self.claude.server {
            s.send(client, text);
        }
    }

    fn claude_tool(&mut self, client: u64, id: Value, name: &str, a: &Value) {
        let path = a["filePath"].as_str().unwrap_or("");
        let reply = match name {
            "getWorkspaceFolders" => {
                let root = self.explorer.root();
                let folders: Vec<Value> = root.iter().map(|r| json!({"name": self.explorer.folder_name(), "uri": file_url(r), "path": r})).collect();
                ide::structured(&id, &json!({"success": true, "folders": folders, "rootPath": root.unwrap_or(Path::new(""))}))
            }
            "getOpenEditors" => {
                let active = self.active_tab().map(|t| t.file.borrow().id);
                let tabs: Vec<Value> = self
                    .files()
                    .iter()
                    .filter_map(|f| {
                        let f = f.borrow();
                        let p = f.path.as_ref()?;
                        let language = f.doc.borrow().language().id;
                        Some(json!({"uri": file_url(p), "isActive": Some(f.id) == active, "isPinned": false, "label": f.name(), "languageId": language, "isDirty": f.modified()}))
                    })
                    .collect();
                ide::structured(&id, &json!({"tabs": tabs}))
            }
            // Only what is selected now, never the file that happens to be open.
            "getCurrentSelection" | "getLatestSelection" => {
                // What was selected in a tab that is read now is hidden.
                let s = if self.reads(self.active) { None } else { self.claude_selection() }.filter(|s| s["selection"]["isEmpty"] == false);
                ide::structured(&id, &s.unwrap_or_else(|| failure("No text selected")))
            }
            "openFile" => {
                let done = self.claude_open(path, a);
                ide::plain(&id, &format!("{}: {path}", if done { "Opened file" } else { "Could not open file" }))
            }
            "checkDocumentDirty" => ide::structured(&id, &match local(path) {
                // A file that is not open has nothing unsaved.
                Some(p) => json!({"success": true, "filePath": path, "isDirty": self.file_at(&p).is_some_and(|f| f.borrow().modified()), "isUntitled": false}),
                None => failure("Only local absolute paths are known"),
            }),
            "saveDocument" => {
                let Some(p) = local(path) else { return self.claude_send(client, &ide::structured(&id, &failure("Only local absolute paths are known"))) };
                let file = self.file_at(&p);
                let saved = file.is_some_and(|f| {
                    if f.borrow().modified() {
                        self.save_to(&f, &p, Default::default(), Box::new(|_| {}));
                    }
                    let saved = !f.borrow().modified();
                    saved
                });
                let open = self.file_at(&p).is_some();
                ide::structured(&id, &json!({"success": saved || !open, "filePath": path, "saved": saved}))
            }
            "openDiff" => return self.review_asked(client, id, a),
            // It took its request back: only its own reviews.
            "close_tab" | "closeAllDiffTabs" => {
                let tab = (name == "close_tab").then(|| a["tab_name"].as_str().unwrap_or(""));
                let (gone, kept): (Vec<Review>, _) = std::mem::take(&mut self.claude.reviews).into_iter().partition(|r| r.client == client && tab.is_none_or(|t| r.tab == t));
                self.claude.reviews = kept;
                gone.iter().for_each(|r| self.answer_review(r, None));
                self.show_review();
                ide::plain(&id, "CLOSED")
            }
            _ => ide::wrong(&id, -32601, "Unknown tool"),
        };
        self.claude_send(client, &reply);
    }

    /// The open file at a path, also when it was opened by another name of the same file.
    pub fn file_at(&self, p: &Path) -> Option<crate::documents::FileRef> {
        let files = self.files();
        let same = files.iter().find(|f| f.borrow().path.as_deref() == Some(p)).cloned();
        same.or_else(|| {
            let id = files::identity(p);
            files.into_iter().find(|f| f.borrow().path.as_ref().is_some_and(|o| files::identity(o) == id))
        })
    }

    /// The selection of the text that is shown; lines and columns count from 0, columns in UTF-16.
    fn claude_selection(&self) -> Option<Value> {
        if self.only() {
            return None;
        }
        let t = self.active_tab()?;
        let f = t.file.borrow();
        let path = f.path.as_ref().filter(|_| f.binary.is_none())?;
        let d = f.doc.borrow();
        let b = d.buffer();
        let s = t.view.main_selection();
        let place = |at: usize| {
            let line = b.line_at(at);
            json!({"line": line, "character": b.text(b.line_start(line), at).encode_utf16().count()})
        };
        let mut end = s.end().min(s.start() + LONGEST_SELECTION);
        end = b.floor(end);
        Some(json!({"success": true, "text": b.text(s.start(), end), "filePath": path, "fileUrl": file_url(path),
            "selection": {"start": place(s.start()), "end": place(s.end()), "isEmpty": s.is_empty()}}))
    }

    /// Opens a file and leaves the keyboard where it is, most often in the terminal.
    fn claude_open(&mut self, path: &str, a: &Value) -> bool {
        let Some(p) = local(path).filter(|p| p.is_file() && !self.only()) else { return false };
        let place = self.place;
        self.open_file(&p, None);
        let opened = self.active_tab().is_some_and(|t| t.file.borrow().path.as_deref() == Some(&p));
        let start = a["startText"].as_str().unwrap_or("");
        if opened && !start.is_empty() {
            let g = self.active;
            let text = self.active_tab().map(|t| t.file.borrow().doc.borrow().text()).unwrap_or_default();
            if let Some(from) = text.find(start) {
                let mut to = from + start.len();
                let end = a["endText"].as_str().unwrap_or("");
                if let Some(e) = text[to..].find(end).filter(|_| !end.is_empty()) {
                    to += e + end.len();
                }
                if a["selectToEndOfLine"] == true {
                    to = text[to..].find('\n').map_or(text.len(), |e| to + e);
                }
                self.show_as_text(true);
                if let Some(v) = self.active_view() {
                    v.select(from, to);
                }
                self.edited(g);
            }
        }
        if place == Place::Terminal {
            self.focus(place);
        }
        opened
    }

    // ---- Reviews ----

    fn review_asked(&mut self, client: u64, id: Value, a: &Value) {
        let text = |k: &str| a[k].as_str().unwrap_or("").to_owned();
        let (old, new, tab, proposed) = (text("old_file_path"), text("new_file_path"), text("tab_name"), text("new_file_contents"));
        if self.claude.reviews.iter().filter(|r| r.client == client).count() >= REVIEWS_OF_ONE {
            return self.claude_send(client, &ide::wrong(&id, -32000, "Too many reviews are waiting for an answer"));
        }
        match self.review_of(client, id.clone(), &old, &new, tab.clone(), proposed) {
            Ok(r) => {
                self.claude.aside = false;
                self.claude.reviews.push(r);
                self.show_review();
            }
            Err(why) => {
                self.say(format!("Claude Code's change was refused: {why}"));
                self.claude_send(client, &ide::saved(&id, None, &tab));
            }
        }
    }
    fn review_of(&self, client: u64, id: Value, old: &str, new: &str, tab: String, text: String) -> Result<Review, String> {
        let path = local(old).filter(|_| new == old || local(new).is_some()).ok_or("it named a file that is not a local path.")?;
        if self.only() {
            return Err("the editor is in Document Only.".into());
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if self.claude.reviews.len() >= REVIEWS {
            return Err("too many reviews are open. Answer one of them, then ask again.".into());
        }
        if text.len() > MOST_BYTES {
            return Err(format!("{name} would be too large to review (over 5 MiB)."));
        }
        let (left, disk) = if let Some(f) = self.file_at(&path) {
            let left = self.compare_source(&f);
            let f = f.borrow();
            if f.binary.is_some() || f.format.kind == encoding::Kind::Raw {
                return Err(format!("{name} is open as raw bytes."));
            }
            if f.modified() {
                return Err(format!("{name} has unsaved changes. Save or revert it, then ask again."));
            }
            if left.too_large {
                return Err(format!("{name} is too large to review (over 5 MiB)."));
            }
            (left, f.disk)
        } else if path.is_file() {
            // Read as the editor would open it, so that its encoding is not taken for a change.
            if path.metadata().is_ok_and(|m| m.len() > MOST_BYTES as u64) {
                return Err(format!("{name} is too large to review (over 5 MiB)."));
            }
            let bytes = std::fs::read(&path).map_err(|e| format!("{name} could not be read: {e}"))?;
            let hash = files::hash(&bytes);
            let read = encoding::decode(bytes);
            if read.1.kind == encoding::Kind::Raw {
                return Err(format!("{name} is not text."));
            }
            (Source { title: name, path: Some(path.clone()), text: Some(read), ..Default::default() }, Some(hash))
        } else {
            (Source { title: format!("{name} (new file)"), path: Some(path.clone()), text: Some(Default::default()), ..Default::default() }, None)
        };
        let format = left.text.as_ref().map(|t| t.1).unwrap_or_default();
        Ok(Review { client, id, tab, path, disk, format, text, left })
    }

    /// Shows the first review that waits, or lets go of one that is no longer asked for.
    pub fn show_review(&mut self) {
        if self.claude.aside && !self.claude.reviews.is_empty() {
            return self.touch_chrome();
        }
        self.claude.aside = false;
        let first = self.claude.reviews.first().map(|r| r.id.clone());
        if first == self.claude.shown {
            self.touch_compare();
            return;
        }
        self.claude.shown = first;
        let Some(r) = self.claude.reviews.first() else { return self.end_compare() };
        let left = r.left.clone();
        // Line ends are the document's own business.
        let same = |t: &str, like: &str| if like.contains("\r\n") { t.replace("\r\n", "\n").replace('\n', "\r\n") } else { t.replace("\r\n", "\n") };
        let text = same(&r.text, left.text.as_ref().map_or("", |t| &t.0));
        let right = Source { title: "Proposed by Claude Code".into(), path: Some(r.path.clone()), text: Some((text, r.format)), ..Default::default() };
        self.open_compare(left, right);
        self.claude.since = Some(Instant::now());
        slint::Timer::single_shot(FRESH, || with(|a| a.touch_compare()));
        self.come_forward();
        self.touch_chrome();
    }
    /// The editors are wanted: the review waits, and nobody has answered it.
    pub fn review_aside(&mut self) {
        self.claude.aside = true;
        self.claude.shown = None;
        self.end_compare();
        self.touch_chrome();
    }
    pub fn review_again(&mut self) {
        self.claude.aside = false;
        self.show_review();
    }
    /// How many reviews wait out of sight.
    pub fn reviews_aside(&self) -> usize {
        if self.claude.aside { self.claude.reviews.len() } else { 0 }
    }
    pub fn review_is_fresh(&self) -> bool {
        self.claude.since.is_some_and(|t| t.elapsed() < FRESH)
    }
    /// How many reviews wait, when one is shown.
    pub fn reviews(&self) -> usize {
        self.claude.shown.as_ref().map_or(0, |_| self.claude.reviews.len())
    }
    pub fn decide_review(&mut self, accept: bool) {
        if self.reviews() == 0 || (accept && (self.review_is_fresh() || !self.compare_is_ready())) {
            return;
        }
        let r = self.claude.reviews.remove(0);
        let mut text = None;
        if accept {
            match self.accepted_text(&r) {
                Ok(t) => text = Some(t),
                Err(e) => self.not_applied(&e),
            }
        }
        self.answer_review(&r, text.as_deref());
        if text.is_some() {
            slint::Timer::single_shot(WRITES, move || with(move |a| a.write_accepted(&r)));
        }
        self.show_review();
        if self.reviews() == 0 && !self.terminals.is_empty() && self.model().get_show_terminal() {
            // Claude goes on there.
            self.focus(Place::Terminal);
        }
    }
    fn answer_review(&self, r: &Review, text: Option<&str>) {
        self.claude_send(r.client, &ide::saved(&r.id, text, &r.tab));
    }
    fn not_applied(&mut self, why: &str) {
        self.say(format!("Claude Code's change was not applied: {why}"));
    }
    /// What the file will hold once the change is in it, if it is still what was reviewed. The lines end as Claude Code
    /// counts them, with a line feed; whoever writes the file keeps the ends that it has.
    fn accepted_text(&self, r: &Review) -> Result<String, String> {
        if self.only() || std::fs::read(&r.path).ok().as_deref().map(files::hash) != r.disk {
            return Err(STALE.into());
        }
        if let Some(f) = self.file_at(&r.path) {
            let file = f.borrow();
            let doc = file.doc.borrow();
            if doc.is_modified() || (r.disk.is_some() && (file.disk != r.disk || file.format != r.format)) || doc.read_only {
                return Err(STALE.into());
            }
        }
        Ok(r.text.replace("\r\n", "\n").replace('\r', "\n"))
    }
    /// Claude Code writes an accepted change itself, as soon as it hears the answer, and takes a file that somebody else has
    /// written for one that changed under its hands. For a program that leaves it to the editor it is written here, a while later.
    fn write_accepted(&mut self, r: &Review) {
        if std::fs::read(&r.path).ok().as_deref().map(files::hash) == r.disk {
            if let Err(e) = self.apply_review(r) {
                self.not_applied(&e);
            }
        }
    }
    fn apply_review(&mut self, r: &Review) -> Result<(), String> {
        let unix = self.accepted_text(r)?;
        if r.disk.is_none() {
            if let Some(d) = r.path.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::File::create_new(&r.path).map_err(|e| e.to_string())?;
        }
        if self.file_at(&r.path).is_none() {
            self.open_file(&r.path, None);
        }
        let f = self.file_at(&r.path).ok_or("the file could not be opened.")?;
        {
            let file = f.borrow();
            let mut doc = file.doc.borrow_mut();
            if doc.is_modified() || (r.disk.is_some() && (file.disk != r.disk || file.format != r.format)) || doc.read_only {
                return Err(STALE.into());
            }
            let before = doc.text();
            let text = if before.is_empty() { unix } else { unix.replace('\n', doc.eol.text()) };
            doc.change(&crate::documents::edits_between(&before, &text));
        }
        // The normal save: when it asks or fails, the change stands in the editor.
        self.save_to(&f, &r.path, Default::default(), Box::new(|_| {}));
        if r.disk.is_none() {
            // It was opened empty, as a file to write in.
            self.show_as_text(false);
        }
        self.touch_all();
        if f.borrow().modified() {
            return Err("it stands in the editor but was not saved.".into());
        }
        Ok(())
    }

    /// Hands the file and the selected lines to Claude Code, as its own editors do.
    pub fn send_selection_to_claude(&mut self) {
        let clients = self.claude.server.as_ref().map(Server::clients).unwrap_or_default();
        if clients.is_empty() {
            return self.say("No Claude Code is connected to this window. Start it in the Terminal.");
        }
        let Some(s) = self.claude_selection() else { return self.say("Open a saved file to send it to Claude Code.") };
        let range = &s["selection"];
        let text = ide::notification("at_mentioned", json!({"filePath": s["filePath"], "lineStart": range["start"]["line"], "lineEnd": range["end"]["line"]}));
        if let [client] = clients.as_slice() {
            return self.send_mention(*client, &text);
        }
        let since = |t: Instant| match t.elapsed().as_secs() / 60 {
            0 => "connected just now".to_owned(),
            m if m < 60 => format!("connected {m} min ago"),
            m => format!("connected {} h ago", m / 60),
        };
        let there = self.claude.names.iter().filter(|n| clients.contains(&n.0));
        let names: Vec<(u64, String)> = there.map(|n| (n.0, format!("Claude Code #{}, {}", n.1, since(n.2)))).collect();
        let mut buttons: Vec<&str> = names.iter().map(|n| n.1.as_str()).collect();
        buttons.push("Cancel");
        let known: Vec<u64> = names.iter().map(|n| n.0).collect();
        self.question(
            "Send Selection to Claude Code",
            "Choose the connection that should receive the file path and line numbers.",
            &buttons,
            0,
            move |a, i| {
                if let Some(client) = i.and_then(|i| known.get(i)) {
                    a.send_mention(*client, &text);
                }
            },
        );
    }
    fn send_mention(&mut self, client: u64, text: &str) {
        if !self.claude.server.as_ref().is_some_and(|s| s.clients().contains(&client)) {
            return self.say("That Claude Code connection closed. Nothing was sent.");
        }
        self.claude_send(client, text);
        self.say("Sent the selection to Claude Code");
    }
}
