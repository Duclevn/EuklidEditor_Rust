//! Tabs and unsaved work that come back after a restart.
use crate::app::{with, App};
use crate::documents::{FileRef, OpenFile, Tab};
use euklid_core::encoding::{self, Format};
use euklid_core::files;
use euklid_core::line_commands::TextView;
use euklid_core::languages;
use euklid_core::session::{SavedTab, Session, Store, MAX_BACKUP};
use euklid_edit::{Document, View};
use slint::TimerMode;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

/// The number of the session that was written last. Held while one is written, so that an older one never lands later.
static WRITTEN: Mutex<u64> = Mutex::new(0);

fn write(store: &Store, turn: u64, mut s: Session) -> Result<(), String> {
    let mut last = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if *last > turn {
        return Ok(());
    }
    *last = turn;
    store.write(&mut s)
}

impl App {
    fn session_store(&self) -> Store {
        Store::new(self.config.join("Session"))
    }

    /// Called after changes: the session is written when they pause for a moment.
    pub fn keep_session_soon(&mut self) {
        if self.remembers() && self.restored && !self.keep_later.running() {
            self.keep_later.start(TimerMode::SingleShot, Duration::from_secs(2), || {
                with(|a| {
                    let (store, turn, session) = (a.session_store(), a.next_turn(), a.session());
                    // Large texts take a moment to write; the window does not wait for them.
                    std::thread::spawn(move || {
                        let done = write(&store, turn, session);
                        let _ = slint::invoke_from_event_loop(move || with(move |a| a.session_was_kept(done)));
                    });
                })
            });
        }
    }

    /// A write that failed is tried again, less and less often; the first time is said.
    fn session_was_kept(&mut self, done: Result<(), String>) {
        let Err(e) = done else {
            self.not_kept = 0;
            return;
        };
        if self.not_kept == 0 {
            self.say(format!("Unsaved work could not be kept: {e}"));
        }
        self.not_kept = (self.not_kept + 1).min(6);
        if !self.keep_later.running() {
            self.keep_later.start(TimerMode::SingleShot, Duration::from_secs(5 << self.not_kept), || with(|a| a.touch_chrome()));
        }
    }

    pub fn keep_session(&mut self) -> Result<(), String> {
        let turn = self.next_turn();
        write(&self.session_store(), turn, self.session())
    }
    /// The system is about to end the program: nothing may wait for a timer.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn keep_everything(&mut self) {
        if self.remembers() && self.restored {
            let _ = self.keep_session();
        }
        self.save_settings();
    }
    fn next_turn(&mut self) -> u64 {
        self.kept += 1;
        self.kept
    }
    fn session(&self) -> Session {
        let mut tabs = vec![];
        for (g, group) in self.groups.iter().enumerate() {
            for (i, t) in group.tabs.iter().enumerate() {
                let f = t.file.borrow();
                let d = f.doc.borrow();
                // Another view of a file: its text is kept once, with the first.
                let modified = f.unsaved();
                if f.help || f.glance || (f.path.is_none() && !modified) {
                    continue;
                }
                tabs.push(SavedTab {
                    file_path: f.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                    untitled_name: f.untitled.clone(),
                    language: if d.language_overridden { d.language().id.into() } else { String::new() },
                    encoding: f.format.spec(),
                    disk_hash: f.disk.as_ref().map(files::to_hex).unwrap_or_default(),
                    group: g,
                    current: i == group.current,
                    live_preview: t.live,
                    too_large: modified && d.buffer().len() > MAX_BACKUP,
                    text: (modified && d.buffer().len() <= MAX_BACKUP).then(|| d.text()),
                    ..Default::default()
                });
            }
        }
        Session { tabs, active_group: self.active, ..Default::default() }
    }
    pub fn forget_session(&mut self) {
        let mut last = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
        *last = self.next_turn();
        self.session_store().clear();
    }

    /// The tabs of the last run. What cannot be opened any more is named in one message.
    pub fn restore_session(&mut self) {
        self.restored = true;
        if self.beside {
            return;
        }
        if !self.settings.hot_exit {
            return self.forget_session();
        }
        let s = self.session_store().read();
        let (mut gone, mut changed) = (vec![], vec![]);
        if s.rescued && !s.tabs.is_empty() {
            gone.push("the list of tabs was damaged, so unsaved texts are in tabs named Recovered".to_owned());
        }
        let mut open: Vec<(String, FileRef)> = vec![];
        let mut current = [0, 0];
        for t in s.tabs {
            let name = if t.file_path.is_empty() { t.untitled_name.clone() } else { t.file_path.clone() };
            // Two outputs of one Terminal have the same name and are not the same text.
            let key = if t.file_path.is_empty() { format!("{name}/{}", t.backup_id) } else { name.clone() };
            if t.lost {
                gone.push(format!("the unsaved changes of {name} could not be read"));
                if t.file_path.is_empty() {
                    continue;
                }
            }
            let file = match open.iter().find(|o| o.0 == key) {
                Some(o) => o.1.clone(),
                None => match self.restore_file(&t) {
                    Ok(f) => {
                        if f.conflict == Some(crate::documents::Conflict::Changed) {
                            changed.push(f.name());
                        }
                        let f = Rc::new(RefCell::new(f));
                        open.push((key, f.clone()));
                        f
                    }
                    Err(e) => {
                        gone.push(format!("{name}: {e}"));
                        continue;
                    }
                },
            };
            let live = t.live_preview;
            if t.group == 1 && self.groups.len() == 1 {
                self.add_group();
            }
            let g = t.group;
            let view = View::new(file.borrow().doc.clone(), self.options(), self.editor_theme.clone());
            self.groups[g].tabs.push(Tab { file, view, live, as_text: false });
            if t.current {
                current[g] = self.groups[g].tabs.len() - 1;
            }
        }
        if self.groups.len() > 1 && self.groups[0].tabs.is_empty() {
            self.remove_group(0);
            current[0] = current[1];
        }
        for (g, c) in self.groups.iter_mut().zip(current) {
            g.current = c;
            g.dirty = true;
        }
        self.active = s.active_group.min(self.groups.len() - 1);
        if !gone.is_empty() {
            // A line that goes away after some seconds is too little for this.
            self.tell("Not everything came back", &gone.join("\n"));
        } else if !changed.is_empty() {
            self.say(format!("Restored unsaved changes; changed on disk since: {}", changed.join(", ")));
        }
        self.touch_all();
    }

    fn restore_file(&mut self, t: &SavedTab) -> Result<OpenFile, String> {
        let path = PathBuf::from(&t.file_path);
        let named = !t.file_path.is_empty();
        let mut f = match named.then(|| Self::read_file(&path)) {
            Some(Ok(f)) => f,
            // The file is gone and its unsaved text is here.
            Some(Err(_)) if t.text.is_some() => OpenFile { path: Some(path.clone()), disk: files::from_hex(&t.disk_hash), conflict: Some(crate::documents::Conflict::Gone), ..self.empty_file() },
            Some(Err(e)) => return Err(e),
            None => {
                let n = t.untitled_name.strip_prefix("Untitled").map_or(0, |n| n.trim().parse().unwrap_or(1));
                self.untitled = self.untitled.max(n);
                OpenFile { untitled: t.untitled_name.clone(), ..self.empty_file() }
            }
        };
        let format = Format::from_spec(&t.encoding);
        if let Some(text) = &t.text {
            let mut d = Document::new(text);
            d.mark_unsaved();
            d.set_raw(format.unwrap_or(f.format).kind == encoding::Kind::Raw);
            if named {
                d.set_file(&t.file_path);
                // The unsaved text belongs to a file that has changed since: saving asks before it goes over the newer one.
                if f.conflict.is_none() && f.disk.as_ref().map(files::to_hex).as_deref() != Some(&t.disk_hash) {
                    f.conflict = Some(crate::documents::Conflict::Changed);
                    f.disk = files::from_hex(&t.disk_hash).or(Some([0; 32]));
                }
            }
            f.doc = d.shared();
            f.format = format.unwrap_or(f.format);
        } else if let Some(x) = format.filter(|x| *x != f.format) {
            if let Ok((text, format)) = std::fs::read(Path::new(&path)).map_err(|e| e.to_string()).and_then(|b| encoding::decode_as(&b, x.kind)) {
                let mut d = Document::new(&text);
                d.set_raw(format.kind == encoding::Kind::Raw);
                d.set_file(&t.file_path);
                f.doc = d.shared();
                f.format = format;
            }
        }
        if let Some(l) = languages::by_id(&t.language) {
            let mut d = f.doc.borrow_mut();
            if !d.raw() {
                d.set_language(l);
                d.language_overridden = true;
            }
        }
        Ok(f)
    }
}
