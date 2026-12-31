//! The user's settings, in the same `settings.json` keys as Euklid Editor 1.1.1.
//!
//! A value of the wrong type falls back to its default and is reported; a file that is not JSON is kept as
//! `settings.json.bad`, so the next save does not lose a hand edit.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme_name: String,
    pub editor_font_family: String,
    pub editor_font_size_px: i64,
    pub tab_width: i64,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub show_line_endings: bool,
    pub auto_close_brackets: bool,
    pub rulers: Vec<i64>,
    pub hot_exit: bool,
    pub preview_scroll_sync: bool,
    pub read_mode: bool,
    pub terminal_font_family: String,
    pub terminal_font_size: i64,
    pub terminal_line_height: f64,
    pub terminal_cursor_style: String,
    pub terminal_scrollback: i64,
    pub terminal_send_keys_to_shell: bool,
    pub terminal_win32_input: bool,
    pub terminal_paste_guard: bool,
    pub terminal_shell_integration: bool,
    pub terminal_default_profile: String,
    pub claude_code_link: bool,
    /// This version's own: x, y, width, height in logical pixels, and whether the window was maximized.
    pub window_bounds: Vec<f64>,
    pub window_maximized: bool,
    pub workspace_path: String,
    pub terminal_default_directory: String,
    pub explorer_width: f64,
    pub preview_ratio: f64,
    pub terminal_height: f64,
    pub terminal_width: f64,
    pub terminal_placement: String,
    pub terminal_follow_workspace: String,
    pub terminal_color_scheme: String,
    pub terminal_maximized: bool,
    pub explorer_visible: bool,
    pub preview_visible: bool,
    pub terminal_visible: bool,
    pub view_zoom: f64,
    pub preview_zoom: f64,
    pub recent_files: Vec<String>,
    pub recent_folders: Vec<String>,
    pub recent_commands: Vec<String>,
    pub search_include: String,
    pub search_exclude: String,
    pub search_details_visible: bool,
    /// Keys of other versions, written back as they were.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

pub const TERMINAL_FONTS: &str = "Cascadia Mono, Consolas, monospace";
pub const MAX_RECENT: usize = 10;
pub const MAX_RECENT_COMMANDS: usize = 20;

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme_name: "Default".into(),
            editor_font_family: String::new(),
            editor_font_size_px: 14,
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            show_whitespace: false,
            show_line_endings: false,
            auto_close_brackets: false,
            rulers: vec![],
            hot_exit: true,
            preview_scroll_sync: true,
            read_mode: true,
            terminal_font_family: TERMINAL_FONTS.into(),
            terminal_font_size: 13,
            terminal_line_height: 1.2,
            terminal_cursor_style: "block".into(),
            terminal_scrollback: 5000,
            terminal_send_keys_to_shell: false,
            terminal_win32_input: true,
            terminal_paste_guard: true,
            terminal_shell_integration: false,
            terminal_default_profile: String::new(),
            claude_code_link: true,
            window_bounds: vec![],
            window_maximized: false,
            workspace_path: String::new(),
            terminal_default_directory: String::new(),
            explorer_width: 232.0,
            preview_ratio: 0.4,
            terminal_height: 0.0,
            terminal_width: 0.0,
            terminal_placement: "bottom".into(),
            terminal_follow_workspace: "ask".into(),
            terminal_color_scheme: String::new(),
            terminal_maximized: false,
            explorer_visible: true,
            preview_visible: false,
            terminal_visible: false,
            view_zoom: 1.0,
            preview_zoom: 1.0,
            recent_files: vec![],
            recent_folders: vec![],
            recent_commands: vec![],
            search_include: String::new(),
            search_exclude: String::new(),
            search_details_visible: false,
            other: Map::new(),
        }
    }
}

impl Settings {
    /// From the text of a settings file, with what was wrong in it.
    pub fn parse(text: &str) -> Result<(Self, Vec<String>), String> {
        let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        let Value::Object(mut root) = root else { return Err("it is not a JSON object".into()) };
        let defaults = match serde_json::to_value(Settings::default()) {
            Ok(Value::Object(m)) => m,
            _ => unreachable!(),
        };
        // Lists that were edited by hand lose only the entries that are none.
        for (key, most) in [("recentFiles", MAX_RECENT), ("recentFolders", MAX_RECENT), ("recentCommands", MAX_RECENT_COMMANDS), ("rulers", 8)] {
            if let Some(v) = root.get_mut(key) {
                let list = v.as_array().map(Vec::as_slice).unwrap_or(&[]);
                *v = if key == "rulers" { list.iter().filter(|v| v.is_i64()).cloned().collect() } else { recent(list, most).into() };
            }
        }
        // Before the share was kept there were the two widths.
        if !root.contains_key("previewRatio") {
            if let Some([a, b]) = root.get("previewSplitterSizes").and_then(Value::as_array).map(Vec::as_slice) {
                if let (Some(a), Some(b)) = (a.as_f64().filter(|v| *v > 0.0), b.as_f64().filter(|v| *v > 0.0)) {
                    root.insert("previewRatio".into(), (b / (a + b)).into());
                }
            }
        }
        let mut wrong = vec![];
        for (key, wanted) in &defaults {
            let Some(v) = root.get_mut(key) else { continue };
            // 14.0 is a fine whole number for a person.
            if wanted.is_i64() {
                if let Some(n) = v.as_f64().filter(|n| n.fract() == 0.0 && n.abs() < 1e12) {
                    *v = Value::from(n as i64);
                }
            }
            let mut probe = defaults.clone();
            probe.insert(key.clone(), v.clone());
            if serde_json::from_value::<Settings>(Value::Object(probe)).is_err() {
                wrong.push(key.clone());
                root.remove(key);
            }
        }
        // Before version 3 the stored 13 was the old default.
        if root.get("version").and_then(Value::as_i64).unwrap_or(0) < 3 && root.get("editorFontSizePx") == Some(&Value::from(13)) {
            root.insert("editorFontSizePx".into(), Value::from(14));
        }
        root.remove("version");
        // 1.1.0 called Read mode `openInReading`.
        if let Some(old) = root.remove("openInReading") {
            if old.is_boolean() && !root.contains_key("readMode") {
                root.insert("readMode".into(), old);
            }
        }
        let mut s: Settings = serde_json::from_value(Value::Object(root)).map_err(|e| e.to_string())?;
        // This one listens for connections: a value that does not clearly say "on" leaves it off.
        if wrong.iter().any(|k| k == "claudeCodeLink") {
            s.claude_code_link = false;
        }
        s.normalize();
        Ok((s, wrong))
    }

    pub fn normalize(&mut self) {
        let one_of = |v: &mut String, allowed: &[&str]| {
            if !allowed.contains(&v.as_str()) {
                *v = allowed[0].into();
            }
        };
        one_of(&mut self.theme_name, &["Default", "Dark", "Light"]);
        self.terminal_placement = self.terminal_placement.trim().to_lowercase();
        one_of(&mut self.terminal_placement, &["bottom", "right"]);
        self.terminal_follow_workspace = self.terminal_follow_workspace.trim().to_lowercase();
        one_of(&mut self.terminal_follow_workspace, &["ask", "always", "never"]);
        self.terminal_cursor_style = self.terminal_cursor_style.trim().to_lowercase();
        one_of(&mut self.terminal_cursor_style, &["block", "bar", "underline"]);
        self.editor_font_size_px = self.editor_font_size_px.clamp(8, 32);
        self.tab_width = self.tab_width.clamp(1, 16);
        self.terminal_font_size = self.terminal_font_size.clamp(8, 32);
        self.terminal_line_height = finite(self.terminal_line_height, 1.2).clamp(1.0, 2.0);
        self.terminal_scrollback = self.terminal_scrollback.clamp(100, 50_000);
        self.rulers = rulers(std::mem::take(&mut self.rulers));
        let zoom = |z: f64| if (0.5..=3.0).contains(&z) { z } else { 1.0 };
        self.view_zoom = zoom(self.view_zoom);
        self.preview_zoom = zoom(self.preview_zoom);
        self.preview_ratio = if self.preview_ratio > 0.0 && self.preview_ratio < 1.0 { self.preview_ratio } else { 0.4 };
        self.explorer_width = finite(self.explorer_width, 232.0).clamp(180.0, 480.0);
        // 240 is what the first builds wrote without any drag.
        let height = finite(self.terminal_height, 0.0);
        self.terminal_height = if height <= 0.0 || height == 240.0 { 0.0 } else { height.clamp(100.0, 4000.0) };
        let width = finite(self.terminal_width, 0.0);
        self.terminal_width = if width <= 0.0 { 0.0 } else { width.clamp(280.0, 4000.0) };
        self.terminal_font_family = font_family(&self.terminal_font_family);
        self.recent_files.truncate(MAX_RECENT);
        self.recent_folders.truncate(MAX_RECENT);
        self.recent_commands.truncate(MAX_RECENT_COMMANDS);
        if self.window_bounds.len() != 4 || self.window_bounds.iter().any(|v| !v.is_finite()) {
            self.window_bounds.clear();
        }
    }

    pub fn to_json(&self) -> String {
        let mut root = Map::new();
        root.insert("version".into(), Value::from(3));
        if let Ok(Value::Object(m)) = serde_json::to_value(self) {
            root.extend(m);
        }
        serde_json::to_string_pretty(&root).unwrap_or_default() + "\n"
    }

    /// Reads the file. The message says what a person should know about a file that is not right.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let mut read = std::fs::read(path);
        // An indexer or an antivirus holds it for a moment. Taken for missing, it would be written over with the defaults.
        for wait in [20, 80, 200, 400] {
            if read.as_ref().is_ok() || read.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(wait));
            read = std::fs::read(path);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let parsed = match read {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => Err(e.to_string()),
            Ok(b) if b.len() > 1 << 20 => Err("it is larger than 1 MiB".to_owned()),
            Ok(b) => std::str::from_utf8(&b).map_err(|_| "it is not UTF-8".to_owned()).and_then(Self::parse),
        };
        match parsed {
            Ok((s, wrong)) if wrong.is_empty() => (s, None),
            Ok((s, wrong)) => {
                let list = wrong.join(", ");
                let off = if wrong.iter().any(|k| k == "claudeCodeLink") { " The Claude Code link is off." } else { "" };
                (s, Some(format!("{name}: {list} ignored because the value has the wrong type.{off}")))
            }
            Err(reason) => {
                let bad = PathBuf::from(format!("{}.bad", path.display()));
                let kept = std::fs::rename(path, &bad).is_ok() || std::fs::copy(path, &bad).is_ok();
                let tail = if kept { format!(" It was kept as {name}.bad.") } else { String::new() };
                (Self::default(), Some(format!("{name} could not be read ({reason}), so the defaults are used.{tail}")))
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::files::write_atomically(path, self.to_json().as_bytes())
    }

    /// Everything back to its default, except what belongs to the session and the history.
    pub fn reset(&self) -> Self {
        Self {
            workspace_path: self.workspace_path.clone(),
            recent_files: self.recent_files.clone(),
            recent_folders: self.recent_folders.clone(),
            recent_commands: self.recent_commands.clone(),
            search_include: self.search_include.clone(),
            search_exclude: self.search_exclude.clone(),
            search_details_visible: self.search_details_visible,
            other: self.other.clone(),
            ..Self::default()
        }
    }
}

/// Texts without repeats, each a plausible path or name.
fn recent(list: &[Value], most: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in list.iter().filter_map(Value::as_str).filter(|t| !t.is_empty() && t.len() <= 4096) {
        if out.len() < most && !out.iter().any(|o| if cfg!(windows) { o.to_lowercase() == t.to_lowercase() } else { o == t }) {
            out.push(t.to_owned());
        }
    }
    out
}

fn finite(v: f64, or: f64) -> f64 {
    if v.is_finite() { v } else { or }
}

/// A CSS family list without the characters that could end the value.
pub fn font_family(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control() && !"{};<>\\".contains(*c)).collect();
    let clean: String = clean.trim().chars().take(256).collect();
    if clean.trim().is_empty() { TERMINAL_FONTS.into() } else { clean.trim().into() }
}

pub fn rulers(mut v: Vec<i64>) -> Vec<i64> {
    v.retain(|c| (1..=500).contains(c));
    v.sort_unstable();
    v.dedup();
    v.truncate(8);
    v
}

/// "80, 120" or "80 120": the numbers in the text.
pub fn parse_rulers(text: &str) -> Vec<i64> {
    rulers(text.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(i64::MAX)).collect())
}

/// Moves `item` to the front of a history.
pub fn remember(list: &mut Vec<String>, item: &str, most: usize) {
    list.retain(|e| if cfg!(windows) { e.to_lowercase() != item.to_lowercase() } else { e != item });
    list.insert(0, item.to_owned());
    list.truncate(most);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let s = Settings { theme_name: "Light".into(), rulers: vec![80, 120], word_wrap: true, ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_json()).unwrap(), (s, vec![]));
    }

    #[test]
    fn wrong_values_fall_back_alone() {
        let (s, wrong) = Settings::parse(
            r#"{"version":3,"wordWrap":"true","tabWidth":99,"editorFontSizePx":16.0,"themeName":"Pink","rulers":[120,0,80,80],"later":{"a":1}}"#,
        )
        .unwrap();
        assert_eq!(wrong, ["wordWrap"]);
        assert!(!s.word_wrap);
        assert_eq!((s.tab_width, s.editor_font_size_px), (16, 16));
        assert_eq!(s.theme_name, "Default");
        assert_eq!(s.rulers, [80, 120]);
        // A key of a later version survives a save.
        assert!(s.to_json().contains("\"later\""));
        // The default size of old files.
        assert_eq!(Settings::parse(r#"{"editorFontSizePx":13}"#).unwrap().0.editor_font_size_px, 14);
    }

    #[test]
    fn what_a_hand_or_an_older_version_wrote() {
        let read = |t: &str| Settings::parse(t).unwrap();
        // What listens for connections is on only where the file says so.
        let (s, wrong) = read(r#"{"claudeCodeLink":"false","wordWrap":"yes","tabWidth":"8","workspacePath":7,"terminalPasteGuard":true}"#);
        assert!(!s.claude_code_link && !s.word_wrap && s.tab_width == 4 && s.workspace_path.is_empty() && s.terminal_paste_guard);
        assert_eq!(wrong.len(), 4);
        for (t, want) in [
            (r#"{"previewSplitterSizes":[600,400]}"#, 0.4),
            (r#"{"previewSplitterSizes":[700,300]}"#, 0.3),
            (r#"{"previewSplitterSizes":[3220,280]}"#, 0.08),
            (r#"{"previewSplitterSizes":[600,400],"previewRatio":0.7}"#, 0.7),
            (r#"{"previewRatio":0}"#, 0.4),
            (r#"{"previewRatio":1}"#, 0.4),
            (r#"{"previewRatio":-1}"#, 0.4),
            (r#"{"previewRatio":"bad"}"#, 0.4),
        ] {
            assert!((read(t).0.preview_ratio - want).abs() < 1e-9, "{t}");
        }
        for t in [r#"{"previewZoom":9}"#, r#"{"viewZoom":9}"#, r#"{"viewZoom":0.1}"#, r#"{"viewZoom":"big"}"#, r#"{"viewOnly":"yes"}"#] {
            let s = read(t).0;
            assert_eq!((s.view_zoom, s.preview_zoom), (1.0, 1.0), "{t}");
        }
        let many: String = (0..30).map(|i| format!(",\"C:/f{i}.txt\"")).collect();
        let (s, wrong) = read(&format!(r#"{{"recentFiles":["C:/a.md","C:/a.md",7,"",null{many}],"recentFolders":"C:/x","recentCommands":["file.open","{}"]}}"#, "x".repeat(5000)));
        assert_eq!((s.recent_files.len(), s.recent_files[0].as_str(), s.recent_files[1].as_str()), (MAX_RECENT, "C:/a.md", "C:/f0.txt"));
        assert!(s.recent_folders.is_empty() && s.recent_commands == ["file.open"] && wrong.is_empty());
        for (t, want) in [("{}", 14), (r#"{"version":2,"editorFontSizePx":13}"#, 14), (r#"{"version":2,"editorFontSizePx":16}"#, 16), (r#"{"version":3,"editorFontSizePx":13}"#, 13)] {
            assert_eq!(read(t).0.editor_font_size_px, want, "{t}");
        }
        let s = read(r#"{"terminalFontSize":999,"terminalLineHeight":0.2,"terminalScrollback":5,"terminalCursorStyle":" Underline ","terminalFontFamily":"Fira Code; background:red}\u0007, monospace"}"#).0;
        assert_eq!((s.terminal_font_size, s.terminal_line_height, s.terminal_scrollback, s.terminal_cursor_style.as_str()), (32, 1.0, 100, "underline"));
        assert_eq!(s.terminal_font_family, "Fira Code background:red, monospace");
        assert!(!read(r#"{"openInReading":false}"#).0.read_mode && read(r#"{"openInReading":false,"readMode":true}"#).0.read_mode);
        let mut list: Vec<String> = ["one", "two", "three"].map(String::from).into();
        remember(&mut list, "three", 3);
        remember(&mut list, "four", 3);
        assert_eq!(list, ["four", "three", "one"]);
    }

    #[test]
    fn rulers_from_text() {
        assert_eq!(parse_rulers("120, 80 x9999 80"), [80, 120]);
        assert_eq!(font_family(" a{};, 'B C' \n"), "a, 'B C'");
        assert_eq!(font_family(" "), TERMINAL_FONTS);
    }

    #[test]
    fn a_broken_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("euklid-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ \"wordWrap\": tru").unwrap();
        let (s, note) = Settings::load(&path);
        assert_eq!(s, Settings::default());
        assert!(note.unwrap().contains("kept as settings.json.bad"));
        assert!(dir.join("settings.json.bad").exists() && !path.exists());
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), (s, None));
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(dir.join("settings.json.bad")).unwrap();
        // What cannot be read is not taken for missing.
        assert_eq!(Settings::load(&path).1, None);
        std::fs::create_dir(&path).unwrap();
        assert!(Settings::load(&path).1.is_some_and(|n| n.contains("kept as")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
