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
        one_of(&mut self.terminal_placement, &["bottom", "right"]);
        one_of(&mut self.terminal_follow_workspace, &["ask", "always", "never"]);
        self.terminal_cursor_style = self.terminal_cursor_style.trim().to_lowercase();
        one_of(&mut self.terminal_cursor_style, &["block", "bar", "underline"]);
        self.editor_font_size_px = self.editor_font_size_px.clamp(8, 32);
        self.tab_width = self.tab_width.clamp(1, 16);
        self.terminal_font_size = self.terminal_font_size.clamp(8, 32);
        self.terminal_line_height = finite(self.terminal_line_height, 1.2).clamp(1.0, 2.0);
        self.terminal_scrollback = self.terminal_scrollback.clamp(100, 50_000);
        self.rulers = rulers(std::mem::take(&mut self.rulers));
        self.view_zoom = finite(self.view_zoom, 1.0).clamp(0.5, 3.0);
        self.preview_zoom = finite(self.preview_zoom, 1.0).clamp(0.5, 3.0);
        self.preview_ratio = finite(self.preview_ratio, 0.4).clamp(0.1, 0.9);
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
        let Ok(bytes) = std::fs::read(path) else { return (Self::default(), None) };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let parsed = if bytes.len() > 1 << 20 {
            Err("it is larger than 1 MiB".to_owned())
        } else {
            std::str::from_utf8(&bytes).map_err(|_| "it is not UTF-8".to_owned()).and_then(Self::parse)
        };
        match parsed {
            Ok((s, wrong)) if wrong.is_empty() => (s, None),
            Ok((s, wrong)) => {
                let list = wrong.join(", ");
                (s, Some(format!("{name}: the default is used for {list}, because the value has the wrong type.")))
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
        std::fs::remove_dir(&dir).unwrap();
    }
}
