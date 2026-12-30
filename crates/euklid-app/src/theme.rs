//! The colour themes: the original's JSON files, unchanged.
use euklid_edit::EditorTheme;
use euklid_paint::Color;
use euklid_syntax::Class;
use euklid_term::TermTheme;
use serde_json::{Map, Value};
use std::rc::Rc;

const FILES: &[(&str, &str)] = &[
    ("default.json", include_str!("../assets/themes/default.json")),
    ("dark.json", include_str!("../assets/themes/dark.json")),
    ("light.json", include_str!("../assets/themes/light.json")),
];
const SCHEMES: &str = include_str!("../assets/themes/terminal-schemes.json");

#[derive(Clone)]
pub struct Theme {
    root: Rc<Map<String, Value>>,
    /// The theme of documents, when it is another one.
    preview: Option<Rc<Map<String, Value>>>,
}

fn file(name: &str) -> Map<String, Value> {
    let text = FILES.iter().find(|f| f.0 == name).map_or("{}", |f| f.1);
    match serde_json::from_str(text) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn merge(base: &mut Map<String, Value>, over: Map<String, Value>) {
    for (k, v) in over {
        match (base.get_mut(&k), v) {
            (Some(Value::Object(b)), Value::Object(o)) => merge(b, o),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

fn whole(name: &str) -> Map<String, Value> {
    let mut m = file(name);
    if let Some(Value::String(base)) = m.remove("extends") {
        let mut b = file(&base);
        merge(&mut b, m);
        m = b;
    }
    m
}

fn at(m: &Map<String, Value>, path: &str) -> Option<Color> {
    let (group, key) = path.split_once('.')?;
    let mut v = m.get(group)?;
    for k in key.split('.') {
        v = v.get(k)?;
    }
    Color::hex(v.as_str()?)
}

pub fn slint_color(c: Color) -> slint::Color {
    slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
}

impl Theme {
    pub fn load(name: &str) -> Self {
        let mut root = whole(match name {
            "Dark" => "dark.json",
            "Light" => "light.json",
            _ => "default.json",
        });
        let preview = root.remove("previewTheme").and_then(|v| v.as_str().map(|n| Rc::new(whole(n))));
        Self { root: Rc::new(root), preview }
    }

    pub fn color(&self, path: &str) -> Color {
        at(&self.root, path).unwrap_or(Color::rgb(255, 0, 255))
    }
    /// A colour of the page a document is shown on.
    pub fn document(&self, path: &str) -> Color {
        self.preview.as_ref().and_then(|p| at(p, path)).unwrap_or_else(|| self.color(path))
    }
    /// The theme that documents and their code are shown in.
    pub fn document_theme(&self) -> Theme {
        Theme { root: self.preview.clone().unwrap_or_else(|| self.root.clone()), preview: None }
    }

    pub fn editor(&self) -> EditorTheme {
        let c = |p: &str| self.color(p);
        let mut syntax = [c("editor.foreground"); Class::COUNT];
        for class in Class::all() {
            if let Some(t) = class.token() {
                syntax[class as usize] = c(&format!("syntax.{t}"));
            }
        }
        EditorTheme {
            background: c("editor.background"),
            foreground: c("editor.foreground"),
            gutter: c("editor.gutterBackground"),
            line_number: c("editor.lineNumber"),
            line_number_active: c("editor.lineNumberActive"),
            current_line: c("editor.currentLine"),
            selection: c("editor.selection"),
            caret: c("editor.caret"),
            indent_guide: c("editor.indentGuide"),
            fold_marker: c("editor.foldMarker"),
            whitespace: c("editor.whitespace"),
            ruler: c("editor.ruler"),
            bookmark: c("editor.bookmark"),
            accent: c("application.accent"),
            error: c("application.errorForeground"),
            added: c("diff.addedGutter"),
            changed: c("diff.changedGutter"),
            removed: c("diff.removedGutter"),
            added_line: c("diff.addedBackground"),
            changed_line: c("diff.changedBackground"),
            removed_line: c("diff.removedBackground"),
            gap_line: c("diff.fillerBackground"),
            syntax,
        }
    }

    pub fn terminal(&self, scheme: &str) -> TermTheme {
        let c = |p: &str| self.color(p);
        let mut t = TermTheme {
            background: c("terminal.background"),
            foreground: c("terminal.foreground"),
            cursor: c("terminal.cursor"),
            selection: c("terminal.selection"),
            accent: c("application.accent"),
            ..TermTheme::default()
        };
        if let Some(list) = self.root.get("terminal").and_then(|v| v.get("ansi")).and_then(Value::as_array) {
            for (slot, v) in t.ansi.iter_mut().zip(list) {
                *slot = v.as_str().and_then(Color::hex).unwrap_or(*slot);
            }
        }
        if let Some(s) = schemes().into_iter().find(|s| s.get("name").and_then(Value::as_str) == Some(scheme)) {
            const NAMES: [&str; 16] = [
                "black", "red", "green", "yellow", "blue", "purple", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow",
                "brightBlue", "brightPurple", "brightCyan", "brightWhite",
            ];
            let get = |k: &str| s.get(k).and_then(Value::as_str).and_then(Color::hex);
            for (slot, n) in t.ansi.iter_mut().zip(NAMES) {
                *slot = get(n).unwrap_or(*slot);
            }
            t.background = get("background").unwrap_or(t.background);
            t.foreground = get("foreground").unwrap_or(t.foreground);
            t.cursor = get("cursorColor").unwrap_or(t.foreground);
            t.selection = get("selectionBackground").unwrap_or_else(|| t.background.mix(t.foreground, 0.3));
        }
        t.success = t.ansi[2];
        t.failure = t.ansi[9];
        t
    }

    pub fn apply(&self, ui: &crate::MainWindow, terminal: &TermTheme) {
        use slint::ComponentHandle;
        let p = ui.global::<crate::Palette>();
        macro_rules! set {
            ($($f:ident $path:literal)*) => { $( p.$f(slint_color(self.color($path))); )* };
        }
        set! {
            set_background "application.background" set_surface "application.surface" set_raised "application.surfaceRaised"
            set_separator "application.separator" set_control_border "application.controlBorder" set_foreground "application.foreground"
            set_muted "application.mutedForeground" set_subtle "application.subtleForeground" set_icon "application.iconForeground"
            set_disabled "application.disabledForeground" set_accent "application.accent" set_accent_hover "application.accentHover"
            set_accent_pressed "application.accentPressed" set_accent_soft "application.accentSoft" set_accent_foreground "application.accentForeground"
            set_hover "application.hoverBackground" set_pressed "application.pressedBackground" set_selected "application.selectedBackground"
            set_focus "application.focusRing" set_shadow "application.shadow" set_scrollbar "application.scrollbar"
            set_scrollbar_hover "application.scrollbarHover" set_added "diff.addedGutter" set_removed "diff.removedGutter" set_error "application.errorForeground" set_warning "application.warningForeground"
            set_information "application.informationForeground" set_title_background "titleBar.background" set_title_foreground "titleBar.foreground" set_title_inactive "titleBar.inactiveForeground"
            set_close_hover "titleBar.closeHoverBackground" set_close_hover_foreground "titleBar.closeHoverForeground"
            set_rail_background "activityBar.background" set_rail_icon "activityBar.iconForeground" set_rail_active "activityBar.iconActiveForeground"
            set_rail_accent "activityBar.accent" set_side_background "explorer.background" set_side_foreground "explorer.foreground"
            set_side_muted "explorer.mutedForeground" set_side_row_hover "explorer.rowHover" set_side_row_selected "explorer.rowSelected"
            set_side_row_selected_foreground "explorer.rowSelectedForeground" set_side_icon "explorer.iconForeground"
            set_side_icon_active "explorer.iconActiveForeground" set_side_accent "explorer.accent" set_side_scrollbar "explorer.scrollbar"
            set_side_scrollbar_hover "explorer.scrollbarHover" set_side_control_hover "explorer.controlHover" set_side_control_pressed "explorer.controlPressed"
            set_side_accent_soft "explorer.accentSoft" set_side_input "explorer.inputBackground" set_side_input_border "explorer.inputBorder" set_side_error "explorer.errorForeground"
            set_tabs_background "tabs.background" set_tabs_active "tabs.activeBackground" set_tabs_active_foreground "tabs.activeForeground"
            set_tabs_foreground "tabs.inactiveForeground" set_tabs_dot "tabs.modifiedDot" set_tabs_hover "tabs.hoverBackground"
            set_editor_background "editor.background" set_status_background "status.background" set_status_foreground "status.foreground"
        }
        p.set_preview_foreground(slint_color(self.document("preview.foreground")));
        p.set_preview_muted(slint_color(self.document("preview.mutedForeground")));
        p.set_preview_border(slint_color(self.document("preview.border")));
        p.set_preview_link(slint_color(self.document("preview.link")));
        p.set_preview_hover(slint_color(self.document("preview.controlHoverBackground")));
        p.set_preview_control(slint_color(self.document("preview.controlBackground")));
        p.set_preview_control_foreground(slint_color(self.document("preview.controlForeground")));
        p.set_preview_control_border(slint_color(self.document("preview.controlBorder")));
        p.set_preview_selected(slint_color(self.document("preview.selectedBackground")));
        p.set_preview_background(slint_color(self.document("preview.background")));
        p.set_terminal_background(slint_color(terminal.background));
    }
}

fn schemes() -> Vec<Value> {
    serde_json::from_str::<Value>(SCHEMES).ok().and_then(|v| v.get("schemes").and_then(Value::as_array).cloned()).unwrap_or_default()
}
pub fn scheme_names() -> Vec<String> {
    schemes().iter().filter_map(|s| Some(s.get("name")?.as_str()?.to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_complete() {
        for name in ["Default", "Dark", "Light"] {
            let t = Theme::load(name);
            let e = t.editor();
            let missing = Color::rgb(255, 0, 255);
            assert!(e.syntax.iter().all(|&c| c != missing), "{name}");
            for c in [e.background, e.gutter, e.bookmark, e.added, t.document("preview.background"), t.color("explorer.inputBorder")] {
                assert_ne!(c, missing, "{name}");
            }
        }
        // Documents are light in the default theme, whose window is dark.
        let t = Theme::load("Default");
        assert!(t.document("preview.background").luma() > 200.0 && t.color("editor.background").luma() < 100.0);
        assert!(scheme_names().len() > 3);
        for s in scheme_names() {
            assert_ne!(t.terminal(&s).ansi[1], t.terminal(&s).ansi[2], "{s}");
        }
    }

    /// The contrast of WCAG 2: 4.5 for text, 3 for symbols and edges of fields.
    #[test]
    fn everything_can_be_read() {
        let light = |c: Color| {
            let v = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * v(c.r) + 0.7152 * v(c.g) + 0.0722 * v(c.b)
        };
        let mut bad = vec![];
        for name in ["Default", "Dark", "Light"] {
            let t = Theme::load(name);
            let mut check = |least: f64, on: &str, inks: &[&str]| {
                for ink in inks {
                    let (a, b) = (light(t.color(on)), light(t.color(ink)));
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    if ratio < least {
                        bad.push(format!("{name}: {ink} on {on} is {ratio:.2}, not {least}"));
                    }
                }
            };
            for on in ["application.background", "application.surface", "application.surfaceRaised"] {
                check(4.5, on, &["application.foreground", "application.mutedForeground", "application.errorForeground"]);
                check(3.0, on, &["application.iconForeground", "application.focusRing"]);
            }
            check(3.0, "application.surfaceRaised", &["application.controlBorder"]);
            check(4.5, "application.hoverBackground", &["application.foreground", "application.mutedForeground"]);
            check(4.5, "application.selectedBackground", &["application.foreground"]);
            for on in ["application.accent", "application.accentHover", "application.accentPressed"] {
                check(4.5, on, &["application.accentForeground"]);
            }
            check(4.5, "titleBar.background", &["titleBar.foreground", "application.mutedForeground"]);
            check(4.5, "status.background", &["status.foreground"]);
            check(4.5, "tabs.background", &["tabs.inactiveForeground", "tabs.activeForeground"]);
            check(4.5, "tabs.activeBackground", &["tabs.activeForeground"]);
            for on in ["explorer.background", "explorer.rowHover", "explorer.rowSelected"] {
                check(4.5, on, &["explorer.foreground"]);
            }
            check(4.5, "explorer.background", &["explorer.mutedForeground", "explorer.errorForeground"]);
            check(3.0, "explorer.background", &["explorer.iconForeground"]);
            check(3.0, "explorer.inputBackground", &["explorer.inputBorder"]);
            check(3.0, "activityBar.background", &["activityBar.iconForeground"]);
            check(4.5, "editor.background", &["editor.foreground"]);
            check(3.0, "editor.background", &["editor.lineNumber"]);
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
