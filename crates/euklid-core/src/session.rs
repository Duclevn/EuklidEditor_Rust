//! Tabs and unsaved text kept between two runs.
use crate::files;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const MAX_BACKUP: usize = 16 * 1024 * 1024;
const MAX_MANIFEST: u64 = 1024 * 1024;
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
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active_group: usize,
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
        s.tabs.truncate(MAX_TABS);
        let mut problem = Ok(());
        for t in &mut s.tabs {
            t.backup_id.clear();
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

    /// A tab whose text is lost keeps its file; without a file it is left out.
    pub fn read(&self) -> Session {
        let small = |p: &Path, most: u64| std::fs::metadata(p).ok().filter(|m| m.is_file() && m.len() <= most).and_then(|_| std::fs::read(p).ok());
        let Some(mut s) = small(&self.manifest(), MAX_MANIFEST).and_then(|b| serde_json::from_slice::<Session>(&b).ok()) else {
            return Session::default();
        };
        s.tabs.truncate(MAX_TABS);
        for t in &mut s.tabs {
            t.group = t.group.min(1);
            if is_id(&t.backup_id) {
                t.text = small(&self.backup(&t.backup_id), MAX_BACKUP as u64).and_then(|b| String::from_utf8(b).ok()).filter(|x| id_of(x) == t.backup_id);
            }
        }
        s.tabs.retain(|t| t.text.is_some() || (!t.file_path.is_empty() && Path::new(&t.file_path).is_absolute()));
        s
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
        let mut s = Session { tabs: vec![draft, file], active_group: 1 };
        store.write(&mut s).unwrap();
        assert_eq!(store.read(), s);
        let old = s.tabs[0].backup_id.clone();
        s.tabs[0].text = Some("khác".into());
        store.write(&mut s).unwrap();
        assert!(!store.backup(&old).exists() && store.read().tabs[0].text.as_deref() == Some("khác"));
        // One that is too large does not take the others with it.
        let large = SavedTab { untitled_name: "Untitled-2".into(), too_large: true, ..Default::default() };
        let mut with = Session { tabs: vec![large, s.tabs[0].clone()], active_group: 0 };
        assert!(store.write(&mut with).unwrap_err().starts_with("Untitled-2"));
        assert_eq!(store.read().tabs.iter().map(|t| t.text.as_deref()).collect::<Vec<_>>(), [Some("khác")]);
        store.write(&mut s).unwrap();
        // A damaged text is not taken for the real one.
        std::fs::write(store.backup(&s.tabs[0].backup_id), "???").unwrap();
        assert_eq!(store.read().tabs.len(), 1);
        store.clear();
        assert_eq!(store.read(), Session::default());
    }
}
