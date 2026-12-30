//! A program that is killed while it writes leaves the old file or the new one, whole. This test starts itself as that
//! program and kills it, again and again.
use euklid_core::files;
use euklid_core::session::{SavedTab, Session, Store};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const ROLE: &str = "EUKLID_TEST_WRITES";
const PLACE: &str = "EUKLID_TEST_PLACE";
const LINES: usize = 60_000;

fn text(n: usize) -> String {
    format!("{n} đã lưu\n").repeat(LINES)
}
/// Which text it is, when it is one from its first letter to its last.
fn number(t: &str) -> Option<usize> {
    let n = t.split(' ').next()?.parse().ok()?;
    (t == text(n)).then_some(n)
}
fn draft(name: &str, n: usize) -> SavedTab {
    SavedTab { untitled_name: name.into(), text: Some(text(n)), ..Default::default() }
}

/// Nothing by itself; the program to kill when the tests below start it.
#[test]
fn writer() {
    let (Ok(role), Ok(place)) = (std::env::var(ROLE), std::env::var(PLACE)) else { return };
    let place = Path::new(&place);
    let store = Store::new(place.join("Session"));
    let first = if role == "file" { number(&std::fs::read_to_string(place.join("a.txt")).unwrap()).unwrap() } else { 0 };
    for n in first + 1..usize::MAX {
        if role == "file" {
            files::write_atomically(&place.join("a.txt"), text(n).as_bytes()).unwrap();
        } else {
            let tabs = vec![draft("Untitled-1", n), draft("Untitled-2", n)];
            store.write(&mut Session { tabs, ..Default::default() }).unwrap();
        }
    }
}

struct Writer(Child);
impl Writer {
    fn start(role: &str, place: &Path) -> Self {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "writer", "--test-threads=1"]).env(ROLE, role).env(PLACE, place).stdout(Stdio::null()).stderr(Stdio::null());
        Self(c.spawn().unwrap())
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        // Not a signal it could answer: the end, wherever it is.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
/// How long each writer lives, in ms: other places in the work each time.
fn lives() -> impl Iterator<Item = Duration> {
    (0..40u64).map(|i| Duration::from_micros(30_000 + (i * 7919) % 60_000))
}

#[test]
fn a_file_is_the_old_or_the_new_one() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.txt");
    std::fs::write(&file, text(0)).unwrap();
    let mut last = 0;
    for life in lives() {
        let w = Writer::start("file", d.path());
        std::thread::sleep(life);
        drop(w);
        let now = std::fs::read_to_string(&file).unwrap();
        let n = number(&now).unwrap_or_else(|| panic!("neither old nor new: {} bytes after {last}", now.len()));
        assert!(n >= last, "{n} came after {last}");
        last = n;
    }
    assert!(last > 5, "it did write ({last})");
    let left = std::fs::read_dir(d.path()).unwrap().count() - 1;
    assert!(left <= 40, "{left} files are left beside it");
}

#[test]
fn unsaved_work_is_the_old_or_the_new_one() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(d.path().join("Session"));
    store.write(&mut Session { tabs: vec![draft("Untitled-1", 0), draft("Untitled-2", 0)], ..Default::default() }).unwrap();
    let mut wrote = false;
    for life in lives() {
        let w = Writer::start("session", d.path());
        std::thread::sleep(life);
        drop(w);
        let s = store.read();
        let texts: Vec<_> = s.tabs.iter().map(|t| number(t.text.as_deref().unwrap_or("")).expect("a whole text")).collect();
        assert!(!s.rescued && texts.len() == 2 && texts[0] == texts[1], "one session, not parts of two: {texts:?}");
        wrote |= texts[0] > 0;
    }
    assert!(wrote);
}
