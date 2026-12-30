//! Follows the disk: the folders that the explorer shows open, and those of the open files. Never a whole tree, so that a
//! build that writes thousands of files elsewhere costs nothing.
use crate::app::{with, App};
use notify::event::{EventKind, ModifyKind};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use slint::{Timer, TimerMode};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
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
    waiting: bool,
}

#[derive(Default)]
pub struct Watching {
    watcher: Option<RecommendedWatcher>,
    folders: BTreeSet<PathBuf>,
    heard: Arc<Mutex<Heard>>,
    timer: Timer,
    since: Option<Instant>,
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
        w.folders = want;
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
        let (names, files) = {
            let mut h = self.watching.heard.lock().unwrap();
            (std::mem::take(&mut h.names), std::mem::take(&mut h.files))
        };
        let open = self.files().iter().any(|f| f.borrow().path.as_ref().is_some_and(|p| names.contains(p) || files.contains(p)));
        if open {
            self.check_disk();
        }
        // A name that is being typed in the tree stays where it is.
        let shown = |p: &PathBuf| p.parent().is_some_and(|d| Some(d) == self.explorer.root() || self.explorer.open.contains(d));
        if self.explorer.editing.is_none() && names.iter().any(shown) {
            self.explorer.reload();
            self.show_tree();
        }
    }
}
