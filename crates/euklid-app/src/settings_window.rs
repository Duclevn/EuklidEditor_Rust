//! The settings window: a draft of the settings, shown as lines of four kinds, that takes effect with Save.
use crate::app::{App, Pick};
use crate::commands::Item;
use crate::{Model, SettingRow};
use euklid_core::settings::{self, Settings};
use slint::{ComponentHandle, Model as _, ModelRc, VecModel};
use std::path::Path;
use std::rc::Rc;

pub const PAGES: [&str; 4] = ["General", "Editor", "Terminal", "Shell"];

pub struct Draft {
    s: Settings,
    page: usize,
    /// The numbers as they are typed; they become numbers with Save.
    typed: Vec<(&'static str, String)>,
    rows: Rc<VecModel<SettingRow>>,
}

struct Number {
    id: &'static str,
    unit: &'static str,
    step: i64,
    least: i64,
    most: i64,
}
impl Number {
    fn shown(&self, v: i64) -> String {
        if self.unit.is_empty() { v.to_string() } else { format!("{v} {}", self.unit) }
    }
}

/// The number in `14 px` or in what was typed.
fn read(typed: &str) -> Option<i64> {
    let t = typed.trim();
    let end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    t[..end].parse().ok()
}

const NUMBERS: [Number; 5] = [
    Number { id: "editorFontSize", unit: "px", step: 1, least: 8, most: 32 },
    Number { id: "tabWidth", unit: "", step: 1, least: 1, most: 16 },
    Number { id: "terminalFontSize", unit: "px", step: 1, least: 8, most: 32 },
    Number { id: "terminalLineHeight", unit: "%", step: 5, least: 100, most: 200 },
    Number { id: "terminalScrollback", unit: "lines", step: 1000, least: 100, most: 50_000 },
];

fn number_of(s: &Settings, id: &str) -> i64 {
    match id {
        "editorFontSize" => s.editor_font_size_px,
        "tabWidth" => s.tab_width,
        "terminalFontSize" => s.terminal_font_size,
        "terminalLineHeight" => (s.terminal_line_height * 100.0).round() as i64,
        _ => s.terminal_scrollback,
    }
}
fn set_number(s: &mut Settings, id: &str, v: i64) {
    match id {
        "editorFontSize" => s.editor_font_size_px = v,
        "tabWidth" => s.tab_width = v,
        "terminalFontSize" => s.terminal_font_size = v,
        "terminalLineHeight" => s.terminal_line_height = v as f64 / 100.0,
        _ => s.terminal_scrollback = v,
    }
}

fn switch<'a>(s: &'a mut Settings, id: &str) -> Option<&'a mut bool> {
    Some(match id {
        "previewScrollSync" => &mut s.preview_scroll_sync,
        "hotExit" => &mut s.hot_exit,
        "insertSpaces" => &mut s.insert_spaces,
        "wordWrap" => &mut s.word_wrap,
        "autoCloseBrackets" => &mut s.auto_close_brackets,
        "terminalSendKeys" => &mut s.terminal_send_keys_to_shell,
        "terminalWin32Input" => &mut s.terminal_win32_input,
        "terminalPasteGuard" => &mut s.terminal_paste_guard,
        "terminalShellIntegration" => &mut s.terminal_shell_integration,
        "claudeCodeLink" => &mut s.claude_code_link,
        _ => return None,
    })
}

const AUTOMATIC_FONT: &str = "Automatic";
const AUTOMATIC_PROFILE: &str = "Automatic (the first in the list)";
const FOLLOW_THEME: &str = "Follow color theme";

/// What a line of choices shows now.
fn chosen(s: &Settings, id: &str) -> String {
    let or = |v: &str, empty: &str| if v.trim().is_empty() { empty.to_owned() } else { v.to_owned() };
    match id {
        "theme" => s.theme_name.clone(),
        "editorFont" => or(&s.editor_font_family, AUTOMATIC_FONT),
        "terminalColorScheme" => or(&s.terminal_color_scheme, FOLLOW_THEME),
        "terminalProfile" => or(&s.terminal_default_profile, AUTOMATIC_PROFILE),
        _ => match s.terminal_cursor_style.as_str() {
            "bar" => "Bar".into(),
            "underline" => "Underline".into(),
            _ => "Block".into(),
        },
    }
}

impl Draft {
    fn new(s: &Settings) -> Self {
        let typed = NUMBERS.iter().map(|n| (n.id, n.shown(number_of(s, n.id)))).collect();
        Self { s: s.clone(), page: 0, typed, rows: Rc::default() }
    }
    fn typed(&self, id: &str) -> String {
        self.typed.iter().find(|t| t.0 == id).map(|t| t.1.clone()).unwrap_or_default()
    }
    fn row(&self, kind: i32, id: &str, label: &str, hint: &str, tip: &str) -> SettingRow {
        let text = match (kind, id) {
            (0, _) => chosen(&self.s, id),
            (2, _) => self.typed(id),
            (_, "rulers") => self.typed.iter().find(|t| t.0 == "rulers").map_or_else(
                || self.s.rulers.iter().map(i64::to_string).collect::<Vec<_>>().join(", "),
                |t| t.1.clone(),
            ),
            (_, "terminalFont") => self.s.terminal_font_family.clone(),
            (_, "terminalFolder") => self.s.terminal_default_directory.clone(),
            _ => String::new(),
        };
        let on = kind == 3 && switch(&mut self.s.clone(), id).is_some_and(|b| *b);
        SettingRow { id: id.into(), label: label.into(), kind, text: text.into(), hint: hint.into(), on, tip: tip.into() }
    }
    fn lines(&self) -> Vec<SettingRow> {
        let r = |kind, id: &str, label: &str, hint: &str, tip: &str| self.row(kind, id, label, hint, tip);
        let n = |id: &str, label: &str, tip: &str| {
            let unit = NUMBERS.iter().find(|n| n.id == id).map_or("", |n| n.unit);
            self.row(2, id, label, unit, tip)
        };
        match self.page {
            0 => vec![
                r(0, "theme", "Color theme", "", ""),
                r(3, "previewScrollSync", "Preview", "Scroll the Preview with the editor", "The Preview of a Markdown document follows the first visible line of the editor. Double-click in the Preview to move the editor to that line."),
                r(3, "hotExit", "On exit", "Keep unsaved changes and open tabs on exit", "Closing Euklid Editor does not ask to save. Unsaved edits up to 16 MiB per tab are backed up and reopened next time."),
            ],
            1 => vec![
                r(0, "editorFont", "Font family", "", "Only fonts whose letters all have one width are listed. Automatic takes the first of the usual code fonts found on this computer."),
                n("editorFontSize", "Font size", ""),
                n("tabWidth", "Tab width", ""),
                r(3, "insertSpaces", "Indentation", "Insert spaces instead of tabs", ""),
                r(3, "wordWrap", "Line wrap", "Wrap long lines", ""),
                r(3, "autoCloseBrackets", "Typing", "Close brackets and quotes as you type", "( [ { \" ' ` get their closing character. A selection is wrapped instead; typing the closing character in front of the same one steps over it; Backspace between an empty pair deletes both. A pair is not opened in front of a letter or digit, nor a quote after one (don't)."),
                r(1, "rulers", "Rulers", "None; for example 80, 120", "Columns where a vertical line is drawn in the editor, separated by commas or spaces (up to eight, from 1 to 500)."),
            ],
            2 => vec![
                r(1, "terminalFont", "Font", settings::TERMINAL_FONTS, "Font families in order, separated by commas, for example Cascadia Mono, Consolas, monospace. A prompt that draws icons (oh-my-posh, Starship) needs a Nerd Font installed here."),
                n("terminalFontSize", "Font size", ""),
                n("terminalLineHeight", "Line height", ""),
                r(0, "terminalColorScheme", "Color scheme", "", ""),
                r(0, "terminalCursor", "Cursor", "", ""),
                n("terminalScrollback", "Scrollback", "Lines kept above the screen. Each line costs about 24 bytes per column: 5,000 lines of 120 columns are about 14 MiB."),
            ],
            _ => vec![
                r(0, "terminalProfile", "Default profile", "", "The profile a new Terminal starts. Profiles are the shells found on this computer and the ones in profiles.json (Run > Open Terminal Profiles (JSON))."),
                r(4, "terminalFolder", "Start folder", "Automatic location", "New terminals use the active file's folder, then the workspace folder, then this default folder if configured. If none is available, they use the home folder. Enter a path or use Browse to choose this default."),
                r(3, "terminalSendKeys", "Keys", "Send all keys to the shell", "Off: Ctrl+P, Ctrl+B, F6 and the other window shortcuts work in the Terminal at the prompt (a full-screen program such as vim or tmux always keeps them). On: the shell gets them all; only the Terminal toggle and Focus Editor still leave the Terminal."),
                r(3, "terminalWin32Input", "Key events", "Full key events for console programs", "On: programs that ask for it (PSReadLine, Claude Code, Pi) see Shift+Enter, Ctrl+Space and key releases, as in Windows Terminal. Off: every key is sent as plain terminal text."),
                r(3, "terminalPasteGuard", "Paste", "Ask before pasting several lines", "On: a paste of more than one line, or of over 5 KiB, into a shell that does not mark pasted text (Command Prompt, for one) asks first, because each line runs as soon as it is typed."),
                r(3, "terminalShellIntegration", "Commands", "Mark commands in PowerShell", "On: PowerShell tabs started afterwards mark each prompt, so a bar shows whether the command succeeded and Ctrl+Up / Ctrl+Down jump between commands. A short script is passed on the command line; no profile file is changed."),
                r(3, "claudeCodeLink", "Claude Code", "Let Claude Code connect to this editor", "On: while a Terminal tab runs, Euklid Editor listens on this computer only (127.0.0.1, with a secret token in a lock file only you can read) so that Claude Code started in the Terminal can open files here and show its changes for you to accept or reject. Nothing leaves this computer. Applies to Terminal tabs started afterwards."),
            ],
        }
    }
    /// Shows the new values in the lines on the screen, which keep their focus.
    fn refresh(&self) {
        for (i, row) in self.lines().into_iter().enumerate() {
            if self.rows.row_data(i).as_ref() != Some(&row) {
                self.rows.set_row_data(i, row);
            }
        }
    }
    fn type_in(&mut self, id: &str, text: &str) {
        match id {
            "terminalFont" => self.s.terminal_font_family = text.into(),
            "terminalFolder" => self.s.terminal_default_directory = text.into(),
            "rulers" => {
                self.typed.retain(|t| t.0 != "rulers");
                self.typed.push(("rulers", text.into()));
            }
            _ => {
                if let Some(t) = self.typed.iter_mut().find(|t| t.0 == id) {
                    t.1 = text.into();
                }
            }
        }
    }
    fn step(&mut self, id: &str, by: i64) {
        if let Some(b) = switch(&mut self.s, id) {
            *b = !*b;
        }
        if let Some(n) = NUMBERS.iter().find(|n| n.id == id) {
            let now = read(&self.typed(id)).unwrap_or_else(|| number_of(&self.s, id));
            self.type_in(id, &n.shown((now + by * n.step).clamp(n.least, n.most)));
        }
    }
    fn choose(&mut self, id: &str, value: &str) {
        let v = value.to_owned();
        match id {
            "theme" => self.s.theme_name = v,
            "editorFont" => self.s.editor_font_family = v,
            "terminalColorScheme" => self.s.terminal_color_scheme = v,
            "terminalProfile" => self.s.terminal_default_profile = v,
            _ => self.s.terminal_cursor_style = v.to_lowercase(),
        }
    }
    /// `now` is what the settings are at Save: only the lines of this window are taken from the draft.
    fn finished(&self, now: &Settings) -> Settings {
        let mut s = now.clone();
        let d = &self.s;
        s.theme_name = d.theme_name.clone();
        s.editor_font_family = d.editor_font_family.clone();
        s.terminal_color_scheme = d.terminal_color_scheme.clone();
        s.terminal_default_profile = d.terminal_default_profile.clone();
        s.terminal_cursor_style = d.terminal_cursor_style.clone();
        s.terminal_font_family = settings::font_family(&d.terminal_font_family);
        s.terminal_default_directory = d.terminal_default_directory.trim().into();
        let mut from = d.clone();
        for id in ["previewScrollSync", "hotExit", "insertSpaces", "wordWrap", "autoCloseBrackets", "terminalSendKeys", "terminalWin32Input", "terminalPasteGuard", "terminalShellIntegration", "claudeCodeLink"] {
            if let (Some(to), Some(v)) = (switch(&mut s, id), switch(&mut from, id)) {
                *to = *v;
            }
        }
        for n in &NUMBERS {
            if let Some(v) = read(&self.typed(n.id)) {
                set_number(&mut s, n.id, v.clamp(n.least, n.most));
            }
        }
        if let Some(t) = self.typed.iter().find(|t| t.0 == "rulers") {
            s.rulers = settings::parse_rulers(&t.1);
        }
        s
    }
}

impl App {
    pub fn open_settings(&mut self, page: usize) {
        let m = self.ui.global::<Model>();
        if self.draft.is_none() {
            m.set_settings_pages(ModelRc::new(VecModel::from(PAGES.iter().map(|p| (*p).into()).collect::<Vec<_>>())));
            self.draft = Some(Draft::new(&self.settings));
        }
        self.settings_page(page);
        self.ui.global::<Model>().set_settings_open(true);
        self.hold_focus();
    }
    pub fn settings_page(&mut self, page: usize) {
        let Some(d) = &mut self.draft else { return };
        d.page = page.min(PAGES.len() - 1);
        d.rows = Rc::new(VecModel::from(d.lines()));
        let m = self.ui.global::<Model>();
        m.set_settings_page(d.page as i32);
        m.set_settings_rows(ModelRc::from(d.rows.clone()));
    }
    pub fn settings_edit(&mut self, id: &str, text: &str) {
        if let Some(d) = &mut self.draft {
            d.type_in(id, text);
            d.refresh();
        }
    }
    pub fn settings_step(&mut self, id: &str, by: i32) {
        if let Some(d) = &mut self.draft {
            d.step(id, by.into());
            d.refresh();
        }
    }
    /// The list under a line of choices, or the system's window for a folder.
    pub fn settings_choose(&mut self, id: &str, x: f32, y: f32) {
        let shells = if id == "terminalProfile" { self.profiles().0 } else { vec![] };
        let Some(d) = &self.draft else { return };
        if id == "terminalFolder" {
            let mut w = rfd::FileDialog::new().set_title("Default Terminal Folder");
            let now = d.s.terminal_default_directory.trim();
            if Path::new(now).is_dir() {
                w = w.set_directory(now);
            }
            return self.pick(w, Pick::Folder, |a, p| a.settings_edit("terminalFolder", &p[0].to_string_lossy()));
        }
        let mut list: Vec<(String, String)> = vec![];
        let mut add = |value: &str, text: &str| list.push((value.into(), text.into()));
        match id {
            "theme" => ["Default", "Dark", "Light"].iter().for_each(|t| add(t, t)),
            "terminalCursor" => ["Block", "Bar", "Underline"].iter().for_each(|t| add(t, t)),
            "terminalColorScheme" => {
                add("", FOLLOW_THEME);
                crate::theme::scheme_names().iter().for_each(|t| add(t, t));
            }
            "terminalProfile" => {
                add("", AUTOMATIC_PROFILE);
                shells.iter().for_each(|t| add(&t.name, &t.name));
                let now = &d.s.terminal_default_profile;
                if !now.is_empty() && !shells.iter().any(|t| t.name.eq_ignore_ascii_case(now)) {
                    add(now, now);
                }
            }
            _ => {
                add("", AUTOMATIC_FONT);
                let fonts = euklid_paint::with_text(|t| {
                    let all = t.family_names();
                    all.into_iter().filter(|f| t.is_fixed_pitch(f)).collect::<Vec<_>>()
                });
                fonts.iter().for_each(|t| add(t, t));
            }
        }
        let now = chosen(&d.s, id);
        let items = list.into_iter().map(|(v, text)| Item::Text { id: format!("setting:{id}={v}"), checked: text.eq_ignore_ascii_case(&now), text }).collect();
        self.open_menu(items, x, y);
    }
    pub fn settings_chosen(&mut self, choice: &str) {
        let Some((id, value)) = choice.split_once('=') else { return };
        if let Some(d) = &mut self.draft {
            d.choose(id, value);
            d.refresh();
        }
    }
    /// 0 leaves the settings as they were, 1 takes the draft, 2 asks about the defaults.
    pub fn settings_done(&mut self, how: i32) {
        if how == 2 {
            return self.ask_reset_settings();
        }
        let Some(d) = self.draft.take() else { return };
        self.ui.global::<Model>().set_settings_open(false);
        if how == 1 {
            self.take_settings(d.finished(&self.settings));
        }
        self.focus_editor();
    }
    pub fn settings_changed(&mut self) {
        let s = &self.settings;
        euklid_paint::with_text(|t| {
            t.set_code_family(&s.editor_font_family);
            t.set_terminal_families(&s.terminal_font_family);
        });
        self.apply_theme();
        self.apply_options();
        if !self.settings.claude_code_link {
            self.stop_claude();
        }
        self.apply_terminal_look();
        self.touch_all();
    }
    /// Work kept for the next start goes when that is switched off, and is kept at once when it is switched on.
    fn take_settings(&mut self, new: Settings) {
        let kept = std::mem::replace(&mut self.settings, new).hot_exit;
        self.settings_changed();
        match (kept, self.settings.hot_exit) {
            (true, false) if !self.beside => self.forget_session(),
            (false, true) => self.touch_all(),
            _ => {}
        }
    }
    pub fn ask_reset_settings(&mut self) {
        self.confirm_first(
            "Reset all settings to their defaults?",
            "Every setting returns to its default, for example the color theme, the editor font and options, all Terminal settings, rulers, bracket closing, Preview scroll sync, the Claude Code link, View only zoom, the panels and their sizes, and the window size (used from the next launch).\n\nKept: the open folder, the recent files and folders, the recently used commands, and the Find in Files include and exclude globs and whether their row shows. Open tabs, unsaved changes and their backups are also kept. Keyboard shortcuts in keybindings.json are not changed unless you choose to reset them too (the file is kept as keybindings.json.bak).",
            &["Reset", "Reset, Shortcuts Too", "Cancel"],
            |a, i| {
                if let Some(i) = i.filter(|i| *i < 2) {
                    a.reset_settings(i == 1);
                }
            },
        );
    }
    fn reset_settings(&mut self, keys_too: bool) {
        self.draft = None;
        self.bounds_reset = true;
        self.ui.global::<Model>().set_settings_open(false);
        self.take_settings(self.settings.reset());
        self.apply_layout();
        self.focus_editor();
        if keys_too {
            // The file is kept beside it as a backup rather than deleted.
            let path = self.config.join("keybindings.json");
            if path.exists() && std::fs::rename(&path, self.config.join("keybindings.json.bak")).is_err() {
                return self.say("Settings reset, but keybindings.json could not be moved aside");
            }
            self.keys = crate::commands::KeyMap::new(None).0;
        }
        self.say(if keys_too { "Settings and keyboard shortcuts reset to defaults" } else { "Settings reset to defaults" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_changes_only_its_own_lines() {
        let mut d = Draft::new(&Settings::default());
        d.step("editorFontSize", 1);
        d.type_in("tabWidth", " 40 ");
        d.type_in("terminalScrollback", "many");
        d.step("terminalLineHeight", -1);
        d.type_in("rulers", "120 80, 80, 900");
        d.step("wordWrap", 0);
        d.choose("terminalCursor", "Bar");
        d.type_in("terminalFont", "  ");
        let now = Settings { view_zoom: 2.0, word_wrap: false, ..Settings::default() };
        let s = d.finished(&now);
        assert_eq!((s.editor_font_size_px, s.tab_width, s.terminal_scrollback), (15, 16, 5000));
        assert!((s.terminal_line_height - 1.15).abs() < 1e-9);
        assert_eq!(s.rulers, settings::parse_rulers("120 80, 80, 900"));
        assert!(s.word_wrap);
        assert_eq!(s.terminal_cursor_style, "bar");
        assert_eq!(s.terminal_font_family, settings::TERMINAL_FONTS);
        assert_eq!(s.view_zoom, 2.0);
    }

    #[test]
    fn every_line_has_a_value() {
        let mut d = Draft::new(&Settings::default());
        for page in 0..PAGES.len() {
            d.page = page;
            for row in d.lines() {
                assert!(row.kind != 3 || switch(&mut d.s.clone(), &row.id).is_some(), "{}", row.id);
                assert!(row.kind != 2 || !row.text.is_empty(), "{}", row.id);
            }
        }
    }
}
