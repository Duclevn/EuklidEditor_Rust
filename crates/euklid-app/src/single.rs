//! One window for each profile: a second start hands its files to the window that is open and ends before it loads anything.
//! `--wait` returns when the tabs of its files are closed, for `EDITOR` in the terminal.
use crate::app::{with, App};
use interprocess::local_socket::{prelude::*, ListenerOptions, Name, Stream};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LARGEST: usize = 1024 * 1024;
const MOST: usize = 4096;
/// How long a start tries to reach the open window, and how long that one takes to answer when it is busy.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Target {
    pub path: PathBuf,
    /// Line and column, both from 0.
    pub at: Option<(usize, usize)>,
}

#[derive(Serialize, Deserialize, Debug, Default)]
struct Request {
    targets: Vec<Target>,
    wait: bool,
}

/// A start that waits for the tabs of its files.
pub struct Waiting {
    files: Vec<PathBuf>,
    /// The other side sees its end when this is dropped.
    _line: BufReader<Stream>,
}

pub enum Start {
    /// This process is the window of its profile, as long as it holds the lock.
    First(File),
    /// The open window took the files.
    Handed,
    /// The window of the profile is open, or does not answer, and this one goes beside it.
    Beside,
    /// The window is open, and none of the names is one that a start may hand over.
    Refused,
}

fn name(config: &Path) -> std::io::Result<Name<'static>> {
    #[cfg(windows)]
    {
        let id = euklid_core::files::to_hex(&euklid_core::files::hash(config.to_string_lossy().to_lowercase().as_bytes()));
        format!("euklid-editor-{}", &id[..32]).to_ns_name::<interprocess::local_socket::GenericNamespaced>()
    }
    #[cfg(not(windows))]
    {
        config.join("window.sock").to_fs_name::<interprocess::local_socket::GenericFilePath>()
    }
}

/// What the arguments name, seen from the folder of this process. PowerShell hands `"my note.txt":3:2` on as two arguments,
/// so a `:3:2` alone belongs to the file before it.
pub fn targets(arguments: &[String], folder: &Path) -> Vec<Target> {
    let mut found: Vec<Target> = vec![];
    for a in arguments.iter().filter(|a| !a.is_empty()) {
        let whole = euklid_core::terminal::links::clean(&folder.join(a));
        if !whole.exists() {
            if let Some((start, at)) = place(a) {
                if start.is_empty() {
                    if let Some(last) = found.last_mut().filter(|t| t.at.is_none() && t.path.is_file()) {
                        last.at = Some(at);
                        continue;
                    }
                } else {
                    let path = euklid_core::terminal::links::clean(&folder.join(start));
                    if path.is_file() {
                        found.push(Target { path, at: Some(at) });
                        continue;
                    }
                }
            }
        }
        found.push(Target { path: whole, at: None });
    }
    found
}
/// `name:3` and `name:3:2`, counted from 1; the column 0 is the first one too.
fn place(a: &str) -> Option<(&str, (usize, usize))> {
    let number = |s: &str| s.parse::<usize>().ok().filter(|_| s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit()));
    let (rest, last) = a.rsplit_once(':')?;
    let last = number(last)?;
    let (name, line, column) = match rest.rsplit_once(':').and_then(|(name, line)| Some((name, number(line)?))) {
        Some((name, line)) => (name, line, last.max(1)),
        None => (rest, last, 1),
    };
    (line > 0).then(|| (name, (line - 1, column - 1)))
}

/// The files that a start may hand to the open window; the others are named on the console.
fn openable(targets: &[Target]) -> Vec<Target> {
    let (good, bad): (Vec<_>, Vec<_>) = targets.iter().cloned().partition(|t| euklid_core::local_path::is_openable(&t.path.to_string_lossy()));
    for t in bad {
        eprintln!("Cannot open: {}", t.path.display());
    }
    good
}

/// Becomes the window of the profile, or hands the files to the one that is.
pub fn start(config: &Path, targets: &[Target], wait: bool, beside: bool) -> Result<Start, String> {
    std::fs::create_dir_all(config).map_err(|e| format!("{}: {e}", config.display()))?;
    let lock = File::options().create(true).truncate(false).write(true).open(config.join("window.lock")).map_err(|e| e.to_string())?;
    let since = Instant::now();
    let mut request: Option<String> = None;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Start::First(lock)),
            // A disk without locks: every start gets a window of its own.
            Err(std::fs::TryLockError::Error(_)) => return Ok(Start::Beside),
            Err(std::fs::TryLockError::WouldBlock) if beside => return Ok(Start::Beside),
            Err(std::fs::TryLockError::WouldBlock) => {}
        }
        if request.is_none() {
            let good = openable(targets);
            if good.is_empty() && !targets.is_empty() {
                return Ok(Start::Refused);
            }
            let text = serde_json::to_string(&Request { targets: good, wait }).map_err(|e| e.to_string())?;
            // More than the open window takes: these files get a window of their own.
            if targets.len() > MOST || text.len() >= LARGEST {
                return Ok(Start::Beside);
            }
            request = Some(text + "\n");
        }
        // The other one may have just started, or may be ending.
        if let Ok(line) = name(config).and_then(Stream::connect) {
            // On a thread of its own: a program that hangs takes the connection and never says a word.
            let (done, taken) = std::sync::mpsc::channel();
            let given_up = Arc::new(AtomicBool::new(false));
            let (text, too_late) = (request.clone().unwrap_or_default(), given_up.clone());
            let other = std::thread::spawn(move || {
                let left = hand_over(line, &text, &too_late);
                let _ = done.send(left.is_ok());
                // Nothing more is written: the end comes with the last of the tabs, or with the window.
                if let (Ok(mut line), true) = (left, wait) {
                    let _ = line.read(&mut [0; 1]);
                }
            });
            match taken.recv_timeout(PATIENCE + Duration::from_secs(2)) {
                Ok(true) => {
                    let _ = other.join();
                    return Ok(Start::Handed);
                }
                Ok(false) => {}
                Err(_) => {
                    given_up.store(true, Ordering::Release);
                    return Ok(Start::Beside);
                }
            }
        }
        // The files are shown all the same.
        if since.elapsed() > PATIENCE {
            return Ok(Start::Beside);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The line stays open for as long as this start waits.
fn hand_over(line: Stream, request: &str, too_late: &AtomicBool) -> std::io::Result<BufReader<Stream>> {
    let mut line = BufReader::new(line);
    let mut hello = String::new();
    line.by_ref().take(100).read_line(&mut hello)?;
    let process: u32 = hello.trim().parse().map_err(|_| std::io::ErrorKind::InvalidData)?;
    if too_late.load(Ordering::Acquire) {
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    let_come_forward(process);
    line.get_mut().write_all(request.as_bytes())?;
    let mut answer = String::new();
    line.by_ref().take(100).read_line(&mut answer)?;
    if answer.trim() != "ok" {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(line)
}

/// Windows lets a window come to the front only when the program in front allows it.
fn let_come_forward(_process: u32) {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(_process);
    }
}

/// Takes the files of later starts, on a thread of its own.
pub fn listen(config: &Path) {
    #[cfg(not(windows))]
    let _ = std::fs::remove_file(config.join("window.sock"));
    let Ok(listener) = name(config).and_then(|n| ListenerOptions::new().name(n).create_sync()) else { return };
    let _ = std::thread::Builder::new().name("other starts".into()).spawn(move || {
        for line in listener.incoming().flatten() {
            // Each on its own, so that one that says nothing holds up no other.
            let _ = std::thread::Builder::new().name("another start".into()).spawn(move || take(line));
        }
    });
}

fn take(mut line: Stream) {
    let Ok(()) = line.write_all(format!("{}\n", std::process::id()).as_bytes()) else { return };
    let mut line = BufReader::new(line);
    let mut text = String::new();
    if line.by_ref().take(LARGEST as u64).read_line(&mut text).is_err() {
        return;
    }
    let Ok(mut r) = serde_json::from_str::<Request>(&text) else { return };
    r.targets.truncate(MOST);
    r.targets.retain(|t| euklid_core::local_path::is_openable(&t.path.to_string_lossy()));
    let files: Vec<_> = r.targets.iter().map(|t| t.path.clone()).collect();
    // The files count as taken once they are in their tabs: a window that is just ending takes nothing, and the start
    // that asked becomes the next window.
    let given_up = Arc::new(AtomicBool::new(false));
    let (done, taken) = std::sync::mpsc::channel();
    let too_late = given_up.clone();
    let asked = slint::invoke_from_event_loop(move || {
        with(move |a| {
            if !too_late.load(Ordering::Acquire) && a.take_targets(r.targets) {
                let _ = done.send(());
            }
        })
    });
    if asked.is_err() || taken.recv_timeout(PATIENCE).is_err() {
        return given_up.store(true, Ordering::Release);
    }
    if line.get_mut().write_all(b"ok\n").is_ok() && r.wait {
        let w = Waiting { files, _line: line };
        let _ = slint::invoke_from_event_loop(move || with(move |a| a.let_wait(w)));
    }
}

impl App {
    fn take_targets(&mut self, targets: Vec<Target>) -> bool {
        if self.closing {
            return false;
        }
        self.open_targets(targets);
        self.come_forward();
        true
    }
    fn let_wait(&mut self, mut w: Waiting) {
        w.files.iter_mut().for_each(|p| *p = crate::documents::tidy(p));
        // It waits for words to be written, a commit message for one, so they are shown as text.
        for g in &mut self.groups {
            for t in g.tabs.iter_mut().filter(|t| t.file.borrow().path.as_ref().is_some_and(|p| w.files.contains(p))) {
                t.as_text = true;
            }
            g.dirty = true;
        }
        self.waiting.push(w);
        self.say("The command that opened this file waits until its tab is closed.");
        self.end_waits();
    }
    pub fn open_targets(&mut self, targets: Vec<Target>) {
        let list: Vec<_> = targets.into_iter().map(|t| (t.path, t.at)).collect();
        if !list.is_empty() {
            self.open_paths(&list);
        }
    }
    /// Lets go of the starts whose files are all closed.
    pub fn end_waits(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        let open: Vec<PathBuf> = self.files().iter().filter_map(|f| f.borrow().path.clone()).collect();
        self.waiting.retain(|w| w.files.iter().any(|f| open.contains(f)));
    }
}

/// The commands `euklid` and `euklid-wait` for the terminal, as small scripts that start this program.
pub fn write_commands(config: &Path) -> Option<PathBuf> {
    let folder = config.join("bin");
    let program = std::env::current_exe().ok()?.to_string_lossy().into_owned();
    std::fs::create_dir_all(&folder).ok()?;
    for (name, wait) in [("euklid", ""), ("euklid-wait", " --wait")] {
        let (file, text) = if cfg!(windows) {
            // No ( ) block: a `)` in a file name would end it. No delayed expansion, so that `!` stays a character.
            // The terminal names the program: cmd.exe reads this file in an old code page, which has no `ề` for a folder's name.
            let program = program.replace('%', "%%");
            let lines = [
                "@echo off".to_owned(),
                "setlocal DisableDelayedExpansion".to_owned(),
                format!("if not defined EUKLID_PROGRAM set \"EUKLID_PROGRAM={program}\""),
                "if defined EUKLID_PROFILE goto :withprofile".to_owned(),
                format!("\"%EUKLID_PROGRAM%\"{wait} %*"),
                "exit /b %ERRORLEVEL%".to_owned(),
                ":withprofile".to_owned(),
                format!("\"%EUKLID_PROGRAM%\" --profile \"%EUKLID_PROFILE%\"{wait} %*"),
                "exit /b %ERRORLEVEL%".to_owned(),
            ];
            (folder.join(format!("{name}.cmd")), lines.join("\r\n") + "\r\n")
        } else {
            let quoted = program.replace('\'', "'\\''");
            (folder.join(name), format!("#!/bin/sh\nexec '{quoted}' ${{EUKLID_PROFILE:+--profile \"$EUKLID_PROFILE\"}}{wait} \"$@\"\n"))
        };
        if std::fs::read_to_string(&file).ok().as_deref() != Some(&text) {
            std::fs::write(&file, text).ok()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).ok()?;
            }
        }
    }
    Some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let d = tempfile::tempdir().unwrap();
        for f in ["a.md", "my note.txt", "b.md:7"] {
            if cfg!(unix) || !f.contains(':') {
                std::fs::write(d.path().join(f), "x").unwrap();
            }
        }
        let t = |a: &[&str]| {
            let list: Vec<String> = a.iter().map(|s| s.to_string()).collect();
            targets(&list, d.path()).into_iter().map(|t| (t.path.file_name().unwrap().to_string_lossy().into_owned(), t.at)).collect::<Vec<_>>()
        };
        assert_eq!(t(&["a.md"]), [("a.md".into(), None)]);
        assert_eq!(t(&["a.md:42", "./x/../a.md:42:5"]), [("a.md".into(), Some((41, 0))), ("a.md".into(), Some((41, 4)))]);
        assert_eq!(t(&["my note.txt", ":3:2", "new.md"]), [("my note.txt".into(), Some((2, 1))), ("new.md".into(), None)]);
        assert_eq!(t(&["gone.md:3", "a.md:0"]), [("gone.md:3".into(), None), ("a.md:0".into(), None)]);
        std::fs::create_dir(d.path().join("folder")).unwrap();
        // From test_open_files.cpp of the original: what is no place stays a name, and gives none to the file before it.
        assert_eq!(t(&["a.md:3:0"]), [("a.md".into(), Some((2, 0)))]);
        for a in ["a.md:x", "a.md:1:2:3", "a.md:-4", "a.md:+4", "a.md:1234567890", "a.md:0:5", "folder:3"] {
            assert_eq!(t(&[a]), [(a.into(), None)], "{a}");
        }
        let places = |a: &[&str]| t(a).into_iter().map(|t| t.1).collect::<Vec<_>>();
        assert_eq!(places(&["a.md", ":3:2", "my note.txt", ":9"]), [Some((2, 1)), Some((8, 0))]);
        assert_eq!(places(&["a.md:5", ":3:2"]), [Some((4, 0)), None]);
        for a in [&[":3:2"][..], &["missing.md", ":3"], &["folder", ":3"], &["a.md", ":0"], &["a.md", ":x", ":1:2:3", "3:2"]] {
            assert!(places(a).iter().all(Option::is_none) && places(a).len() == a.len(), "{a:?}");
        }
        if cfg!(unix) {
            assert_eq!(t(&["b.md:7"]), [("b.md:7".into(), None)]);
        }
    }

    #[test]
    fn only_one_is_first() {
        let d = tempfile::tempdir().unwrap();
        let Ok(Start::First(lock)) = start(d.path(), &[], false, false) else { panic!() };
        assert!(matches!(start(d.path(), &[], false, true), Ok(Start::Beside)));
        drop(lock);
        assert!(matches!(start(d.path(), &[], false, false), Ok(Start::First(_))));
    }
}
