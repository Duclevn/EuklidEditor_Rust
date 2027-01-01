//! What the console host of Windows believes to be on its screen, against what this terminal shows of the same program, step
//! after step and through changes of the size. A program that asks the console where something stands (PowerShell's line
//! editor, far, vim) writes by that answer, so the two must agree.

use crate::tests::sized;
use crate::*;
use alacritty_terminal::index::Line;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Console::*;

const CLEAN: &str = "\x1b[?1049l\x1b[?6l\x1b[?7h\x1b[4l\x1b[r\x1b[0m\x1b(B\x0f\x1b[?25h\x1b[?5W\x1b[H\x1b[2J\x1b[3J";

/// Runs inside of the console, started by the test below: writes what it is given and says what stands on the screen then.
#[test]
fn inside_the_console() {
    let Ok(folder) = std::env::var("EUKLID_CONSOLE") else { return };
    let folder = PathBuf::from(folder);
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    unsafe {
        let mut mode = 0;
        GetConsoleMode(out, &mut mode);
        SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING | ENABLE_PROCESSED_OUTPUT | ENABLE_WRAP_AT_EOL_OUTPUT | DISABLE_NEWLINE_AUTO_RETURN);
        SetConsoleOutputCP(65001);
    }
    let started = Instant::now();
    for n in 0.. {
        let given = folder.join(format!("{n}.in"));
        while !given.exists() {
            if folder.join("end").exists() || started.elapsed() > Duration::from_secs(500) {
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let given: Value = serde_json::from_slice(&std::fs::read(given).unwrap()).unwrap();
        let size = (given["size"][0].as_i64().unwrap() as i16, given["size"][1].as_i64().unwrap() as i16);
        let since = Instant::now();
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
        loop {
            unsafe { GetConsoleScreenBufferInfo(out, &mut info) };
            let w = info.srWindow;
            if (w.Right - w.Left + 1, w.Bottom - w.Top + 1) == size || since.elapsed() > Duration::from_secs(3) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut o = std::io::stdout().lock();
        // As Windows hands them over: one write for each piece.
        for s in given["write"].as_array().unwrap() {
            o.write_all(s.as_str().unwrap().as_bytes()).unwrap();
            o.flush().unwrap();
        }
        drop(o);
        let said = folder.join(format!("{n}.tmp"));
        std::fs::write(&said, screen_of(out).to_string()).unwrap();
        std::fs::rename(said, folder.join(format!("{n}.out"))).unwrap();
    }
}

fn screen_of(out: windows_sys::Win32::Foundation::HANDLE) -> Value {
    unsafe {
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        GetConsoleScreenBufferInfo(out, &mut info);
        let w = info.srWindow;
        let (columns, rows) = ((w.Right - w.Left + 1) as usize, (w.Bottom - w.Top + 1) as usize);
        let mut cells: Vec<CHAR_INFO> = vec![std::mem::zeroed(); columns * rows];
        let mut region = w;
        ReadConsoleOutputW(out, cells.as_mut_ptr(), COORD { X: columns as i16, Y: rows as i16 }, COORD { X: 0, Y: 0 }, &mut region);
        let lines: Vec<String> = cells
            .chunks(columns)
            .map(|r| {
                let letters: Vec<u16> = r.iter().filter(|c| c.Attributes & COMMON_LVB_TRAILING_BYTE == 0).map(|c| if c.Char.UnicodeChar == 0 { 32 } else { c.Char.UnicodeChar }).collect();
                String::from_utf16_lossy(&letters).trim_end_matches(' ').to_owned()
            })
            .collect();
        json!({"size": [columns, rows], "x": info.dwCursorPosition.X - w.Left, "y": info.dwCursorPosition.Y - w.Top, "rows": lines})
    }
}

struct Inside {
    folder: PathBuf,
    n: usize,
    term: Terminal,
}
impl Inside {
    fn start(columns: usize, rows: usize) -> Self {
        let folder = std::env::temp_dir().join(format!("euklid-console-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut term = Terminal::new(Appearance { scrollback: 1000, ..Default::default() }, Rc::new(TermTheme::default()));
        sized(columns, rows, &mut term);
        term.recorded = Some(vec![]);
        let me = std::env::current_exe().unwrap();
        let c = ShellCommand {
            program: me.to_string_lossy().into_owned(),
            arguments: ["--exact", "console_tests::inside_the_console", "--nocapture", "--test-threads=1"].map(String::from).to_vec(),
            environment: vec![("EUKLID_CONSOLE".into(), folder.to_string_lossy().into_owned())],
            ..Default::default()
        };
        term.start(&c, || {}).unwrap();
        Self { folder, n: 0, term }
    }
    /// Writes in the console, and gives its screen, this terminal's and what went from one to the other.
    fn step(&mut self, write: &[&str]) -> (Value, Value, String) {
        let (columns, rows) = self.term.columns_rows();
        let name = |e: &str| self.folder.join(format!("{}.{e}", self.n));
        let (given, out) = (name("in"), name("out"));
        let half = name("half");
        std::fs::write(&half, json!({"size": [columns, rows], "write": write}).to_string()).unwrap();
        std::fs::rename(&half, &given).unwrap();
        self.n += 1;
        let start = Instant::now();
        let mut quiet = Instant::now();
        let mut there = false;
        while !there || quiet.elapsed() < Duration::from_millis(25) {
            let (changed, _) = self.term.process(Duration::from_millis(5), &mut vec![]);
            if changed {
                quiet = Instant::now();
            }
            if !there && out.exists() {
                there = true;
                quiet = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(1));
            assert!(start.elapsed() < Duration::from_secs(20), "the console does not answer\n{}", self.term.all_text());
        }
        let theirs = read(&out);
        let _ = (std::fs::remove_file(&given), std::fs::remove_file(&out));
        let mut ours = self.ours();
        // On a busy machine the console hands its screen over in parts, with a while between them.
        while ours != theirs && quiet.elapsed() < Duration::from_millis(400) {
            std::thread::sleep(Duration::from_millis(2));
            if self.term.process(Duration::from_millis(5), &mut vec![]).0 {
                ours = self.ours();
            }
        }
        let between = self.term.recorded.replace(vec![]).unwrap();
        (theirs, ours, String::from_utf8_lossy(&between).into_owned())
    }
    fn ours(&self) -> Value {
        let (columns, rows) = self.term.columns_rows();
        let p = self.term.term.grid().cursor.point;
        json!({"size": [columns, rows], "x": p.column.0, "y": p.line.0, "rows": (0..rows).map(|l| self.term.text_between(Line(l as i32), Line(l as i32))).collect::<Vec<_>>()})
    }
}
impl Drop for Inside {
    fn drop(&mut self) {
        let _ = std::fs::write(self.folder.join("end"), "");
        std::thread::sleep(Duration::from_millis(50));
        self.term.stop();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn read(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

/// Left out of the cases are the few where the console host errs itself: a wide character in the last column that it does not
/// hand over, rows that it puts in a wrong order when the screen becomes much smaller, a line written twice after a full-screen
/// program, a line break that it forgets after a letter in the last column.
/// `EUKLID_CONSOLE_REPORT=file` keeps every step, to look at it elsewhere.
#[test]
fn the_console_and_this_terminal_show_the_same() {
    let cases = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests-data/console.jsonl")).unwrap();
    let mut inside = Inside::start(80, 24);
    let mut report = String::new();
    let (mut steps, mut again, mut wrong) = (0, 0, vec![]);
    inside.step(&[CLEAN]);
    for (i, case) in cases.lines().enumerate() {
        let case: Value = serde_json::from_str(case).unwrap();
        // The console host draws in a thread of its own, and errs now and then when that wakes between leaving a full-screen
        // program and what is written next. What this terminal does wrong is wrong each time.
        for last in [false, false, true] {
            let (mut differs, mut astray) = (None, false);
            let mut size = (case["c"].as_u64().unwrap() as usize, case["r"].as_u64().unwrap() as usize);
            sized(size.0, size.1, &mut inside.term);
            inside.step(&[CLEAN]);
            for (k, group) in case["s"].as_array().unwrap().iter().enumerate() {
                let write: Vec<&str> = match group[0].as_u64() {
                    Some(c) => {
                        size = (c as usize, group[1].as_u64().unwrap() as usize);
                        sized(size.0, size.1, &mut inside.term);
                        vec![]
                    }
                    None => group.as_array().unwrap().iter().filter_map(Value::as_str).collect(),
                };
                let (theirs, ours, between) = inside.step(&write);
                steps += 1;
                // Where a hidden cursor went the host does not tell, and where one is in an empty row now and then only with what
                // it writes next: a place that is still wrong then counts.
                let astray_now = theirs != ours && theirs["rows"] == ours["rows"];
                let hidden = !inside.term.term.mode().contains(alacritty_terminal::term::TermMode::SHOW_CURSOR);
                let late = astray_now && (hidden || !astray);
                astray = astray_now && !hidden;
                let same = theirs == ours || late;
                report += &format!("{}\n", json!({"case": i, "step": k, "given": group, "same": same, "console": theirs, "ours": ours, "between": between}));
                if !same && differs.is_none() {
                    differs = Some(format!("case {i} step {k} {group}\n  console {theirs}\n  ours    {ours}\n  {between:?}"));
                }
            }
            match differs {
                None => break,
                Some(d) if last => wrong.push((i, d)),
                Some(_) => again += 1,
            }
        }
    }
    if let Ok(f) = std::env::var("EUKLID_CONSOLE_REPORT") {
        std::fs::write(f, report).unwrap();
    }
    println!("{steps} steps in {} cases, {again} looked at again, {} differ", cases.lines().count(), wrong.len());
    assert!(wrong.is_empty(), "{} of {} cases differ\n{}", wrong.len(), cases.lines().count(), wrong.iter().take(20).map(|w| w.1.as_str()).collect::<Vec<_>>().join("\n"));
}
