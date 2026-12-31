//! Follows the disk: the folders that the explorer shows open, and those of the open files. Never a whole tree, so that a
//! build that writes thousands of files elsewhere costs nothing.
use crate::app::{with, App};
use notify::event::{EventKind, ModifyKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use slint::{Timer, TimerMode};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Writes come in groups; they are looked at when this much time brought no more, or at the latest after `LATEST`.
const QUIET: Duration = Duration::from_millis(120);
const LATEST: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Heard {
    /// Something came or went here.
    names: HashSet<PathBuf>,
    /// Written, or anything else.
    files: HashSet<PathBuf>,
    /// More happened than the system could tell.
    all: bool,
    waiting: bool,
}

#[derive(Default)]
pub struct Watching {
    watcher: Option<RecommendedWatcher>,
    folders: BTreeSet<PathBuf>,
    /// Those that were taken away while they were watched. One that comes back under its name needs a new watch.
    gone: BTreeSet<PathBuf>,
    heard: Arc<Mutex<Heard>>,
    timer: Timer,
    since: Option<Instant>,
}

impl Watching {
    /// This folder is not there: it needs a new watch once it comes back.
    pub fn miss(&mut self, folder: &Path) {
        if self.folders.contains(folder) {
            self.gone.insert(folder.to_owned());
        }
    }
}

impl App {
    /// Watches what is shown now. Cheap when nothing changed.
    pub fn sync_watches(&mut self) {
        let mut want: BTreeSet<PathBuf> = self.files().iter().filter_map(|f| f.borrow().path.as_ref()?.parent().map(|p| p.to_owned())).collect();
        if let Some(r) = self.explorer.root() {
            want.insert(r.to_owned());
            want.extend(self.explorer.open.iter().cloned());
        }
        let w = &mut self.watching;
        if want == w.folders {
            return;
        }
        if w.watcher.is_none() {
            let heard = w.heard.clone();
            w.watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
                let Ok(e) = e else { return };
                let mut h = heard.lock().unwrap();
                h.all |= e.need_rescan();
                match e.kind {
                    EventKind::Access(_) => return,
                    EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) | EventKind::Any => h.names.extend(e.paths),
                    _ => h.files.extend(e.paths),
                }
                if !std::mem::replace(&mut h.waiting, true) {
                    let _ = slint::invoke_from_event_loop(|| with(|a| a.disk_spoke()));
                }
            })
            .ok();
        }
        let Some(watcher) = &mut w.watcher else { return };
        for old in w.folders.difference(&want) {
            let _ = watcher.unwatch(old);
        }
        for new in want.difference(&w.folders) {
            // A folder that can't be watched is still looked at when the window gets the focus.
            let _ = watcher.watch(new, RecursiveMode::NonRecursive);
        }
        w.gone.retain(|g| want.contains(g));
        w.folders = want;
    }
    /// Watches folders again that went away and came back, as a change of branch does it.
    pub fn watch_returned(&mut self) {
        let w = &mut self.watching;
        let Some(watcher) = &mut w.watcher else { return };
        w.gone.retain(|g| {
            if !g.is_dir() {
                return true;
            }
            let _ = watcher.unwatch(g);
            watcher.watch(g, RecursiveMode::NonRecursive).is_err()
        });
    }

    fn disk_spoke(&mut self) {
        let w = &mut self.watching;
        w.heard.lock().unwrap().waiting = false;
        let since = *w.since.get_or_insert_with(Instant::now);
        let wait = QUIET.min(LATEST.saturating_sub(since.elapsed()));
        w.timer.start(TimerMode::SingleShot, wait, || with(|a| a.follow_disk()));
    }

    fn follow_disk(&mut self) {
        self.watching.since = None;
        let (names, files, all) = {
            let mut h = self.watching.heard.lock().unwrap();
            (std::mem::take(&mut h.names), std::mem::take(&mut h.files), std::mem::take(&mut h.all))
        };
        let gone: Vec<_> = names.intersection(&self.watching.folders.iter().cloned().collect()).cloned().collect();
        let all = all || !gone.is_empty();
        self.watching.gone.extend(gone);
        self.watch_returned();
        let open = all || self.files().iter().any(|f| f.borrow().path.as_ref().is_some_and(|p| names.contains(p) || files.contains(p)));
        if open {
            self.check_disk();
        }
        // A name that is being typed in the tree stays where it is.
        let shown = |p: &PathBuf| p.parent().is_some_and(|d| Some(d) == self.explorer.root() || self.explorer.open.contains(d));
        if self.explorer.editing.is_none() && (all || names.iter().any(shown)) {
            self.explorer.reload();
            self.show_tree();
        }
    }
}
