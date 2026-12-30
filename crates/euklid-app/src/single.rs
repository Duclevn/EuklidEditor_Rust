//! One window for each profile: a second start hands its files to the window that is open and ends before it loads anything.
//! `--wait` returns when the tabs of its files are closed, for `EDITOR` in the terminal.
use crate::app::{with, App};
use interprocess::local_socket::{prelude::*, ListenerOptions, Name, Stream};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LARGEST: u64 = 1024 * 1024;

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
    /// The window of the profile is open and this one goes beside it.
    Beside,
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
/// `name:3` and `name:3:2`, counted from 1.
fn place(a: &str) -> Option<(&str, (usize, usize))> {
    let number = |s: &str| s.parse::<usize>().ok().filter(|n| s.len() <= 9 && *n > 0 && s.bytes().all(|b| b.is_ascii_digit()));
    let (rest, last) = a.rsplit_once(':')?;
    let last = number(last)?;
    match rest.rsplit_once(':').and_then(|(name, line)| Some((name, number(line)?))) {
        Some((name, line)) => Some((name, (line - 1, last - 1))),
        None => Some((rest, (last - 1, 0))),
    }
}

/// Becomes the window of the profile, or hands the files to the one that is.
pub fn start(config: &Path, targets: &[Target], wait: bool, beside: bool) -> Result<Start, String> {
    std::fs::create_dir_all(config).map_err(|e| format!("{}: {e}", config.display()))?;
    let lock = File::options().create(true).truncate(false).write(true).open(config.join("window.lock")).map_err(|e| e.to_string())?;
    let since = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Start::First(lock)),
            // A disk without locks: every start gets a window of its own.
            Err(std::fs::TryLockError::Error(_)) => return Ok(Start::Beside),
            Err(std::fs::TryLockError::WouldBlock) if beside => return Ok(Start::Beside),
            Err(std::fs::TryLockError::WouldBlock) => {}
        }
        // The other one may have just started, or may be ending.
        if let Ok(line) = name(config).and_then(Stream::connect) {
            if hand_over(line, targets, wait).is_ok() {
                return Ok(Start::Handed);
            }
        }
        if since.elapsed() > Duration::from_secs(10) {
            return Err("The open window does not answer.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn hand_over(line: Stream, targets: &[Target], wait: bool) -> std::io::Result<()> {
    let mut line = BufReader::new(line);
    let mut hello = String::new();
    line.by_ref().take(100).read_line(&mut hello)?;
    let process: u32 = hello.trim().parse().map_err(|_| std::io::ErrorKind::InvalidData)?;
    let_come_forward(process);
    let mut text = serde_json::to_string(&Request { targets: targets.to_vec(), wait })?;
    text.push('\n');
    line.get_mut().write_all(text.as_bytes())?;
    let mut answer = String::new();
    line.by_ref().take(100).read_line(&mut answer)?;
    if answer.trim() != "ok" {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    if wait {
        // Nothing more is written: the end comes with the last of the tabs, or with the window.
        let _ = line.read(&mut [0; 1]);
    }
    Ok(())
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
    if line.by_ref().take(LARGEST).read_line(&mut text).is_err() {
        return;
    }
    let Ok(r) = serde_json::from_str::<Request>(&text) else { return };
    if line.get_mut().write_all(b"ok\n").is_err() {
        return;
    }
    let waiting = r.wait.then(|| Waiting { files: r.targets.iter().map(|t| t.path.clone()).collect(), _line: line });
    let _ = slint::invoke_from_event_loop(move || with(move |a| a.take_targets(r.targets, waiting)));
}

impl App {
    fn take_targets(&mut self, targets: Vec<Target>, waiting: Option<Waiting>) {
        self.open_targets(targets);
        if let Some(mut w) = waiting {
            w.files.iter_mut().for_each(|p| *p = crate::documents::tidy(p));
            self.waiting.push(w);
            self.say("The command that opened this file waits until its tab is closed.");
            self.end_waits();
        }
        self.come_forward();
    }
    pub fn open_targets(&mut self, targets: Vec<Target>) {
        for t in targets {
            if t.path.is_dir() {
                self.open_folder(t.path);
            } else {
                self.open_file(&t.path, t.at);
            }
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
