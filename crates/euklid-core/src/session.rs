//! Tabs and unsaved text kept between two runs.
use crate::files;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const MAX_BACKUP: usize = 16 * 1024 * 1024;
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
/// Tabs without unsaved text past this many are left out. Unsaved text never is.
pub const MAX_TABS: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedTab {
    /// Empty for a file that has never been saved.
    pub file_path: String,
    pub untitled_name: String,
    /// The language, when the person chose it.
    pub language: String,
    pub encoding: String,
    /// The unsaved text: 32 hex digits, or empty.
    pub backup_id: String,
    pub disk_hash: String,
    pub group: usize,
    pub current: bool,
    pub live_preview: bool,
    #[serde(skip)]
    pub text: Option<String>,
    /// There is an unsaved text, but too large to keep.
    #[serde(skip)]
    pub too_large: bool,
    /// There was an unsaved text, and it cannot be read any more.
    #[serde(skip)]
    pub lost: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active_group: usize,
    /// The list of tabs was damaged; the texts that were found stand in tabs of their own.
    #[serde(skip)]
    pub rescued: bool,
}

impl Session {
    fn shorten(&mut self) {
        let mut room = MAX_TABS.saturating_sub(self.tabs.iter().filter(|t| t.text.is_some() || t.too_large || !t.backup_id.is_empty()).count());
        self.tabs.retain(|t| {
            let kept = t.text.is_some() || t.too_large || !t.backup_id.is_empty();
            if !kept {
                let fits = room > 0;
                room = room.saturating_sub(1);
                return fits;
            }
            true
        });
    }
}

pub struct Store(PathBuf);

fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The same text gets the same name, so a text that did not change is not written again.
fn id_of(text: &str) -> String {
    files::to_hex(&files::hash(text.as_bytes()))[..32].to_lowercase()
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }
    fn manifest(&self) -> PathBuf {
        self.0.join("session.json")
    }
    fn backup(&self, id: &str) -> PathBuf {
        self.0.join(format!("{id}.txt"))
    }

    /// A text that is too large is left out and said at the end; the others are kept.
    /// Texts first, then the list that names them, then what it no longer names goes.
    pub fn write(&self, s: &mut Session) -> Result<(), String> {
        let e = |e: std::io::Error| e.to_string();
        std::fs::create_dir_all(&self.0).map_err(e)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
        }
        s.tabs.iter_mut().for_each(|t| t.backup_id.clear());
        s.shorten();
        let mut problem = Ok(());
        for t in &mut s.tabs {
            if t.too_large {
                let name = Path::new(&t.file_path).file_name().map_or_else(|| t.untitled_name.clone(), |n| n.to_string_lossy().into_owned());
                problem = Err(format!("{name} is too large. Save it to keep the changes."));
                continue;
            }
            let Some(text) = &t.text else { continue };
            let id = id_of(text);
            if !self.backup(&id).is_file() {
                files::write_atomically(&self.backup(&id), text.as_bytes()).map_err(e)?;
            }
            t.backup_id = id;
        }
        let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
        if json.len() as u64 > MAX_MANIFEST {
            return Err("The list of open files is too long to keep.".into());
        }
        files::write_atomically(&self.manifest(), json.as_bytes()).map_err(e)?;
        self.sweep(&s.tabs.iter().map(|t| t.backup_id.clone()).collect());
        problem
    }

    fn sweep(&self, keep: &HashSet<String>) {
        for f in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if name.strip_suffix(".txt").is_some_and(|id| is_id(id) && !keep.contains(id)) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    /// A file of ours, read again when another program (an indexer, an antivirus) holds it for a moment.
    fn small(p: &Path, most: u64) -> Option<Vec<u8>> {
        for wait in [0, 20, 80, 200] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            match std::fs::metadata(p) {
                Ok(m) if m.is_file() && m.len() <= most => {}
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => continue,
                _ => return None,
            }
            if let Ok(b) = std::fs::read(p) {
                return Some(b);
            }
        }
        None
    }
    fn text(&self, id: &str) -> Option<String> {
        Self::small(&self.backup(id), MAX_BACKUP as u64).and_then(|b| String::from_utf8(b).ok()).filter(|x| id_of(x) == id)
    }

    /// A tab whose text is lost keeps its file and says so; without a file it is left out.
    pub fn read(&self) -> Session {
        if !self.manifest().exists() {
            // Texts without a list: the program ended between the two.
            let s = self.rescue();
            return if s.tabs.is_empty() { Session::default() } else { s };
        }
        let Some(mut s) = Self::small(&self.manifest(), MAX_MANIFEST).and_then(|b| serde_json::from_slice::<Session>(&b).ok()) else {
            return self.rescue();
        };
        for t in &mut s.tabs {
            t.group = t.group.min(1);
            if is_id(&t.backup_id) {
                t.text = self.text(&t.backup_id);
                t.lost = t.text.is_none();
                if t.lost {
                    // What is left of it stays for whoever wants to look; the next write would take it away.
                    let _ = std::fs::rename(self.backup(&t.backup_id), self.0.join(format!("damaged-{}.txt", t.backup_id)));
                }
            }
        }
        s.shorten();
        s.tabs.retain(|t| t.text.is_some() || t.lost || (!t.file_path.is_empty() && Path::new(&t.file_path).is_absolute()));
        s
    }
    /// The list is damaged: each text that is whole comes back as a new file.
    fn rescue(&self) -> Session {
        let _ = std::fs::rename(self.manifest(), self.0.join("session.json.bad"));
        let mut found: Vec<_> = std::fs::read_dir(&self.0).into_iter().flatten().flatten().collect();
        found.sort_by_key(|f| f.metadata().and_then(|m| m.modified()).ok());
        let ids = found.iter().filter_map(|f| f.file_name().to_str()?.strip_suffix(".txt").filter(|i| is_id(i)).map(str::to_owned));
        let texts = ids.filter_map(|id| self.text(&id));
        let tabs = texts.enumerate().map(|(i, t)| SavedTab { untitled_name: format!("Recovered-{}", i + 1), text: Some(t), ..Default::default() }).collect();
        Session { tabs, active_group: 0, rescued: true }
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(self.manifest());
        self.sweep(&HashSet::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_and_sweeps() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("Session"));
        assert_eq!(store.read(), Session::default());
        let draft = SavedTab { untitled_name: "Untitled-1".into(), text: Some("chưa lưu".into()), current: true, ..Default::default() };
        let file = SavedTab { file_path: std::env::temp_dir().join("x.md").to_string_lossy().into(), group: 1, ..Default::default() };
        let mut s = Session { tabs: vec![draft, file], active_group: 1, ..Default::default() };
        store.write(&mut s).unwrap();
        assert_eq!(store.read(), s);
        let old = s.tabs[0].backup_id.clone();
        s.tabs[0].text = Some("khác".into());
        store.write(&mut s).unwrap();
        assert!(!store.backup(&old).exists() && store.read().tabs[0].text.as_deref() == Some("khác"));
        // One that is too large does not take the others with it.
        let large = SavedTab { untitled_name: "Untitled-2".into(), too_large: true, ..Default::default() };
        let mut with = Session { tabs: vec![large, s.tabs[0].clone()], active_group: 0, ..Default::default() };
        assert!(store.write(&mut with).unwrap_err().starts_with("Untitled-2"));
        assert_eq!(store.read().tabs.iter().map(|t| t.text.as_deref()).collect::<Vec<_>>(), [Some("khác")]);
        store.write(&mut s).unwrap();
        // A damaged text is not taken for the real one, and is said to be lost.
        std::fs::write(store.backup(&s.tabs[0].backup_id), "???").unwrap();
        let read = store.read();
        assert_eq!(read.tabs.iter().map(|t| (t.lost, t.text.is_some())).collect::<Vec<_>>(), [(true, false), (false, false)]);
        store.clear();
        assert_eq!(store.read(), Session::default());
    }

    #[test]
    fn a_damaged_list_does_not_take_the_texts_with_it() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("Session"));
        let tab = |i: usize| SavedTab { untitled_name: format!("Untitled-{i}"), text: Some(format!("bản nháp {i}")), ..Default::default() };
        store.write(&mut Session { tabs: (0..3).map(tab).collect(), ..Default::default() }).unwrap();
        for broken in ["", "{\"tabs\": [", "[1, 2]", "\0\0\0\0"] {
            std::fs::write(store.manifest(), broken).unwrap();
            let mut s = store.read();
            let mut texts: Vec<_> = s.tabs.iter().map(|t| t.text.clone().unwrap()).collect();
            texts.sort();
            assert!(s.rescued && texts == ["bản nháp 0", "bản nháp 1", "bản nháp 2"], "{broken}: {texts:?}");
            store.write(&mut s).unwrap();
        }
    }

    #[test]
    fn texts_without_a_list_come_back() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("Session"));
        store.write(&mut Session { tabs: vec![SavedTab { untitled_name: "Untitled".into(), text: Some("bản nháp".into()), ..Default::default() }], ..Default::default() }).unwrap();
        std::fs::remove_file(store.manifest()).unwrap();
        let s = store.read();
        assert!(s.rescued && s.tabs.len() == 1 && s.tabs[0].text.as_deref() == Some("bản nháp"));
    }

    #[test]
    fn unsaved_texts_are_kept_whatever_their_number() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("Session"));
        let at = |i: usize| d.path().join(format!("{i}.txt")).to_string_lossy().into_owned();
        let mut tabs: Vec<_> = (0..300).map(|i| SavedTab { file_path: at(i), ..Default::default() }).collect();
        tabs.extend((0..250).map(|i| SavedTab { untitled_name: format!("Untitled-{i}"), text: Some(i.to_string()), ..Default::default() }));
        store.write(&mut Session { tabs, ..Default::default() }).unwrap();
        let read = store.read();
        assert_eq!(read.tabs.iter().filter(|t| t.text.is_some()).count(), 250);
        assert_eq!(read.tabs.len(), 250);
    }

    #[test]
    fn a_write_that_fails_leaves_the_last_session() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("Session"));
        let one = |t: &str| Session { tabs: vec![SavedTab { untitled_name: "Untitled-1".into(), text: Some(t.into()), ..Default::default() }], ..Default::default() };
        store.write(&mut one("cũ")).unwrap();
        // A folder stands where the text would go.
        std::fs::create_dir(store.backup(&id_of("mới"))).unwrap();
        assert!(store.write(&mut one("mới")).is_err());
        assert_eq!(store.read().tabs[0].text.as_deref(), Some("cũ"));
    }
}
