//! Every command of the window: its id, its name, its default keys and its place in the menus. The ids are those of
//! Euklid Editor 1.1.1, so a `keybindings.json` written for it works here.
use euklid_core::keybindings::{self, Keys};
use std::collections::HashMap;

/// As Qt's own key for it on each system.
const CLOSE: &[&str] = if cfg!(windows) { &["Ctrl+F4", "Ctrl+W"] } else { &["Ctrl+W"] };

pub struct Command {
    pub id: &'static str,
    pub name: &'static str,
    pub keys: &'static [&'static str],
}

const fn c(id: &'static str, name: &'static str, keys: &'static [&'static str]) -> Command {
    Command { id, name, keys }
}

#[rustfmt::skip]
pub const COMMANDS: &[Command] = &[
    c("file.new", "New File", &["Ctrl+N"]),
    c("file.open", "Open File…", &["Ctrl+O"]),
    c("workspace.openFolder", "Open Folder…", &["Ctrl+K Ctrl+O"]),
    c("workspace.closeFolder", "Close Folder", &[]),
    c("file.openRecent", "Open Recent…", &["Ctrl+R"]),
    c("file.clearRecent", "Clear Recent Files and Folders", &[]),
    c("file.save", "Save", &["Ctrl+S"]),
    c("file.saveAs", "Save As…", &["Ctrl+Shift+S"]),
    c("file.saveAll", "Save All", &["Ctrl+Alt+S"]),
    c("file.exportPdf", "Export as PDF…", &[]),
    c("file.revert", "Revert File", &[]),
    c("file.reopenWithEncoding", "Reopen with Encoding…", &[]),
    c("file.saveWithEncoding", "Save with Encoding…", &[]),
    c("edit.convertLineEndingsToCrlf", "Convert Line Endings to CRLF", &[]),
    c("edit.convertLineEndingsToLf", "Convert Line Endings to LF", &[]),
    c("edit.convertLineEndingsToCr", "Convert Line Endings to CR", &[]),
    c("file.close", "Close Editor", CLOSE),
    c("file.closeOthers", "Close Other Editors", &[]),
    c("file.closeRight", "Close Editors to the Right", &[]),
    c("file.closeSaved", "Close Saved Editors", &[]),
    c("file.closeAll", "Close All Editors", &[]),
    c("file.reopenClosed", "Reopen Closed Editor", &["Ctrl+K Ctrl+Shift+T"]),
    c("settings.open", "Settings…", &["Ctrl+,"]),
    c("settings.openKeybindings", "Edit Keyboard Shortcuts (JSON)", &[]),
    c("settings.reset", "Reset Settings…", &[]),
    c("file.revealInSystem", "Reveal Active File in File Manager", &[]),
    c("file.exit", "Exit", &[]),

    c("edit.undo", "Undo", &["Ctrl+Z"]),
    c("edit.redo", "Redo", &["Ctrl+Y", "Ctrl+Shift+Z"]),
    c("edit.cut", "Cut", &["Ctrl+X", "Shift+Delete"]),
    c("edit.copy", "Copy", &["Ctrl+C", "Ctrl+Insert"]),
    c("edit.paste", "Paste", &["Ctrl+V", "Shift+Insert"]),
    c("edit.delete", "Delete", &[]),
    c("edit.selectAll", "Select All", &["Ctrl+A"]),
    c("edit.find", "Find", &["Ctrl+F"]),
    c("edit.replace", "Replace", &["Ctrl+H"]),
    c("search.findInFiles", "Find in Files", &["Ctrl+Shift+F"]),
    c("search.replaceInFiles", "Replace in Files", &["Ctrl+Shift+H"]),
    c("edit.toggleLineComment", "Toggle Line Comment", &["Ctrl+/"]),
    c("edit.indentLines", "Indent Line", &["Ctrl+]"]),
    c("edit.outdentLines", "Outdent Line", &["Ctrl+["]),
    c("edit.moveLinesUp", "Move Line Up", &["Alt+Up"]),
    c("edit.moveLinesDown", "Move Line Down", &["Alt+Down"]),
    c("edit.copyLinesUp", "Copy Line Up", &["Alt+Shift+Up"]),
    c("edit.copyLinesDown", "Copy Line Down", &["Alt+Shift+Down", "Ctrl+Shift+D"]),
    c("edit.deleteLines", "Delete Line", &["Ctrl+Shift+K"]),
    c("edit.insertLineAfter", "Insert Line Below", &["Ctrl+Enter"]),
    c("edit.insertLineBefore", "Insert Line Above", &["Ctrl+Shift+Enter"]),
    c("edit.sortLinesAscending", "Sort Lines Ascending", &[]),
    c("edit.sortLinesDescending", "Sort Lines Descending", &[]),
    c("edit.sortLinesAscendingIgnoreCase", "Sort Lines Ascending, Ignore Case", &[]),
    c("edit.sortLinesDescendingIgnoreCase", "Sort Lines Descending, Ignore Case", &[]),
    c("edit.sortLinesNumericAscending", "Sort Lines by Number, Ascending", &[]),
    c("edit.sortLinesNumericDescending", "Sort Lines by Number, Descending", &[]),
    c("edit.sortLinesByLengthAscending", "Sort Lines by Length, Shortest First", &[]),
    c("edit.sortLinesByLengthDescending", "Sort Lines by Length, Longest First", &[]),
    c("edit.reverseLines", "Reverse Lines", &[]),
    c("edit.joinLines", "Join Lines", &["Ctrl+J"]),
    c("edit.removeDuplicateLines", "Remove Duplicate Lines", &[]),
    c("edit.removeConsecutiveDuplicateLines", "Remove Consecutive Duplicate Lines", &[]),
    c("edit.removeEmptyLines", "Remove Empty Lines", &[]),
    c("edit.removeBlankLines", "Remove Blank Lines", &[]),
    c("edit.trimTrailingWhitespace", "Trim Trailing Whitespace", &["Ctrl+K Ctrl+X"]),
    c("edit.trimLeadingWhitespace", "Trim Leading Whitespace", &[]),
    c("edit.trimWhitespace", "Trim Whitespace", &[]),
    c("edit.expandLineSelection", "Expand Line Selection", &["Ctrl+L"]),
    c("edit.addSelectionToNextFindMatch", "Add Next Occurrence", &["Ctrl+D"]),
    c("edit.selectAllOccurrences", "Select All Occurrences", &["Ctrl+Shift+L", "Alt+F3"]),
    c("edit.insertCursorAbove", "Add Cursor Above", &["Ctrl+Alt+Up"]),
    c("edit.insertCursorBelow", "Add Cursor Below", &["Ctrl+Alt+Down"]),
    c("edit.insertCursorAtEndOfEachLine", "Add Cursors to Line Ends", &["Alt+Shift+I"]),
    c("edit.cursorUndo", "Remove Last Cursor", &["Ctrl+U"]),
    c("edit.transformToUppercase", "Transform to Uppercase", &["Ctrl+K Ctrl+U"]),
    c("edit.transformToLowercase", "Transform to Lowercase", &["Ctrl+K Ctrl+L"]),
    c("edit.transformToTitleCase", "Transform to Title Case", &[]),
    c("edit.transformToSentenceCase", "Transform to Sentence Case", &[]),
    c("edit.transformToInvertCase", "Invert Case", &[]),
    c("edit.fold", "Fold", &["Ctrl+Shift+["]),
    c("edit.unfold", "Unfold", &["Ctrl+Shift+]"]),
    c("edit.foldAll", "Fold All", &["Ctrl+K Ctrl+0"]),
    c("edit.unfoldAll", "Unfold All", &["Ctrl+K Ctrl+J"]),
    c("edit.foldLevel1", "Fold Level 1", &["Ctrl+K Ctrl+1"]),
    c("edit.foldLevel2", "Fold Level 2", &["Ctrl+K Ctrl+2"]),
    c("edit.foldLevel3", "Fold Level 3", &["Ctrl+K Ctrl+3"]),
    c("markdown.toggleTaskItem", "Toggle Task Item", &[]),
    c("markdown.formatTable", "Format Table", &[]),
    c("markdown.promoteHeading", "Promote Heading", &[]),
    c("markdown.demoteHeading", "Demote Heading", &[]),
    c("edit.toggleBookmark", "Toggle Bookmark", &["Ctrl+F2"]),
    c("edit.nextBookmark", "Next Bookmark", &["F2"]),
    c("edit.previousBookmark", "Previous Bookmark", &["Shift+F2"]),
    c("edit.clearBookmarks", "Clear All Bookmarks", &[]),
    c("edit.formatDocument", "Format Document", &["Alt+Shift+F"]),

    c("commandPalette.open", "Command Palette…", &["Ctrl+Shift+P"]),
    c("view.toggleReading", "Read Mode", &["Ctrl+Alt+R"]),
    c("view.togglePreview", "Live Preview", &["Ctrl+Shift+B"]),
    c("view.toggleViewOnly", "Document Only", &["Ctrl+Alt+V", "F11"]),
    c("view.backToReading", "Back to Reading", &[]),
    c("view.toggleExplorer", "Explorer", &["Ctrl+B"]),
    c("view.toggleTerminal", "Terminal", &["Ctrl+Shift+T", "Ctrl+`"]),
    c("view.focusEditor", "Focus Editor", &["Ctrl+1"]),
    c("view.focusExplorer", "Focus Explorer", &["Ctrl+Shift+E"]),
    c("view.focusPreview", "Focus Preview", &["Ctrl+2"]),
    c("view.focusTerminal", "Focus Terminal", &["Ctrl+3"]),
    c("view.focusNextPane", "Focus Next Pane", &["F6"]),
    c("view.focusPreviousPane", "Focus Previous Pane", &["Shift+F6"]),
    c("view.splitEditor", "Split Editor", &["Ctrl+\\"]),
    c("view.moveEditorToOtherGroup", "Move Editor to Other Group", &["Ctrl+Alt+Right", "Ctrl+Alt+Left"]),
    c("view.focusOtherEditorGroup", "Focus Other Editor Group", &["Ctrl+K Ctrl+Right", "Ctrl+K Ctrl+Left"]),
    c("view.showAllEditors", "Show All Editors", &["Ctrl+K Ctrl+P"]),
    c("view.layoutSingle", "Single", &["Alt+Shift+1"]),
    c("view.layoutTwoColumns", "Two Columns", &["Alt+Shift+2"]),
    c("view.toggleWordWrap", "Word Wrap", &["Alt+Z"]),
    c("view.toggleWhitespace", "Show Whitespace", &[]),
    c("view.toggleLineEndings", "Show Line Endings", &[]),
    c("view.zoomIn", "Zoom In", &["Ctrl++", "Ctrl+="]),
    c("view.zoomOut", "Zoom Out", &["Ctrl+-"]),
    c("view.zoomReset", "Reset Zoom", &["Ctrl+0"]),
    c("theme.select", "Color Theme…", &["Ctrl+K Ctrl+T"]),

    c("workspace.quickOpen", "Go to File…", &["Ctrl+P"]),
    c("edit.goToLine", "Go to Line…", &["Ctrl+G"]),
    c("edit.goToSymbol", "Go to Symbol in Editor…", &["Ctrl+Shift+O"]),
    c("edit.jumpToBracket", "Go to Bracket", &["Ctrl+Shift+\\"]),
    c("go.back", "Back", &["Alt+Left"]),
    c("go.forward", "Forward", &["Alt+Right"]),
    c("terminal.nextProblem", "Next Problem in Terminal Output", &["F8"]),
    c("terminal.previousProblem", "Previous Problem in Terminal Output", &["Shift+F8"]),
    c("view.nextEditor", "Next Editor", &["Ctrl+Tab", "Ctrl+PageDown"]),
    c("view.previousEditor", "Previous Editor", &["Ctrl+Shift+Tab", "Ctrl+PageUp"]),
    c("workspace.revealActiveFile", "Reveal Active File in Explorer", &[]),

    c("language.select", "Change Language Mode…", &["Ctrl+K M"]),
    c("edit.selectIndentation", "Change Indentation…", &[]),
    c("workspace.newFile", "New File in Folder…", &[]),
    c("workspace.newFolder", "New Folder…", &[]),
    c("file.copyPath", "Copy Path of Active File", &[]),

    c("terminal.runActiveFile", "Run Active File", &["F5"]),
    c("terminal.runSelection", "Run Selection", &["F9"]),
    c("terminal.openActiveFileFolder", "Open Active File's Folder in Terminal", &["Ctrl+Alt+T"]),
    c("terminal.openProfiles", "Open Terminal Profiles (JSON)", &[]),
    c("terminal.selectColorScheme", "Select Terminal Color Scheme…", &[]),
    c("terminal.newTab", "New Terminal Tab", &["Ctrl+Shift+`"]),
    c("terminal.closeTab", "Close Terminal Tab", &["Ctrl+Shift+W"]),
    c("terminal.nextTab", "Next Terminal Tab", &[]),
    c("terminal.previousTab", "Previous Terminal Tab", &[]),
    c("terminal.renameTab", "Rename Terminal Tab", &[]),
    c("terminal.duplicateTab", "Duplicate Terminal Tab", &[]),
    c("terminal.closeOtherTabs", "Close Other Terminal Tabs", &[]),
    c("terminal.closeAllTabs", "Close All Terminal Tabs", &[]),
    c("terminal.restart", "Restart Terminal", &[]),
    c("terminal.stop", "Stop Terminal", &[]),
    c("terminal.clear", "Clear Terminal", &[]),
    c("terminal.previousCommand", "Previous Terminal Command", &[]),
    c("terminal.nextCommand", "Next Terminal Command", &[]),
    c("terminal.openOutputInEditor", "Open Terminal Output in Editor", &[]),
    c("terminal.sendSelectionToClaude", "Send Selection to Claude Code in Terminal", &[]),
    c("terminal.insertFileReference", "Insert File Reference in Terminal", &[]),
    c("terminal.addNote", "Add Note to Terminal", &[]),
    c("terminal.addToAgent", "Add to Agent in Terminal", &["Ctrl+Alt+K"]),
    c("terminal.toggleMaximized", "Maximize Terminal", &["Ctrl+Shift+M"]),
    c("terminal.togglePlacement", "Move Terminal to the Right", &[]),

    c("tools.compare", "Compare Files…", &[]),
    c("tools.compareBeforeReload", "Compare with Version Before Reload", &[]),
    c("tools.base64Encode", "Base64 Encode", &[]),
    c("tools.base64Decode", "Base64 Decode", &[]),
    c("tools.urlEncode", "URL Encode", &[]),
    c("tools.urlDecode", "URL Decode", &[]),

    c("help.keyboardShortcuts", "Keyboard Shortcuts", &["Ctrl+K Ctrl+S"]),
    c("help.documentation", "User Guide", &["F1"]),
    c("help.about", "About Euklid Editor", &[]),
];

pub fn find(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// A line of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Command(String),
    /// A line of the moment, such as a recent file: its id (for `App::run`) and its text.
    Text { id: String, text: String, checked: bool },
    Disabled(String),
    /// A command under a shorter name, where the menu's place says the rest.
    Short(String, String),
    Sub(String, Vec<Item>),
    Line,
}

pub const TITLES: &[&str] = &["File", "Edit", "View", "Go", "Run", "Tools", "Help"];

fn list(s: &str) -> Vec<Item> {
    s.split_whitespace().map(|w| if w == "-" { Item::Line } else { Item::Command(w.into()) }).collect()
}
fn sub(name: &str, s: &str) -> Item {
    Item::Sub(name.into(), list(s))
}

/// The menu of a title. `recent` is the content of Open Recent.
pub fn menu(title: usize, recent: Vec<Item>) -> Vec<Item> {
    let mut m = vec![];
    match title {
        0 => {
            m.extend(list("file.new file.open workspace.openFolder"));
            m.push(Item::Sub("Open Recent".into(), recent));
            m.extend(list("- file.save file.saveAs file.saveAll file.exportPdf file.revert"));
            m.push(sub(
                "Encoding",
                "file.reopenWithEncoding file.saveWithEncoding - edit.convertLineEndingsToCrlf edit.convertLineEndingsToLf edit.convertLineEndingsToCr",
            ));
            m.extend(list("- file.close file.closeOthers file.reopenClosed - settings.open settings.openKeybindings - file.exit"));
        }
        1 => {
            m.extend(list("edit.undo edit.redo - edit.cut edit.copy edit.paste - edit.find edit.replace search.findInFiles search.replaceInFiles - edit.toggleLineComment edit.indentLines edit.outdentLines"));
            let mut lines = list("edit.moveLinesUp edit.moveLinesDown edit.copyLinesUp edit.copyLinesDown edit.deleteLines - edit.insertLineAfter edit.insertLineBefore -");
            lines.push(sub("Sort Lines", "edit.sortLinesAscending edit.sortLinesDescending edit.sortLinesAscendingIgnoreCase edit.sortLinesDescendingIgnoreCase edit.sortLinesNumericAscending edit.sortLinesNumericDescending edit.sortLinesByLengthAscending edit.sortLinesByLengthDescending"));
            lines.extend(list("edit.reverseLines edit.joinLines - edit.removeDuplicateLines edit.removeConsecutiveDuplicateLines edit.removeEmptyLines edit.removeBlankLines - edit.trimTrailingWhitespace edit.trimLeadingWhitespace edit.trimWhitespace"));
            m.push(Item::Sub("Line".into(), lines));
            m.push(sub("Selection", "edit.expandLineSelection - edit.addSelectionToNextFindMatch edit.selectAllOccurrences edit.insertCursorAbove edit.insertCursorBelow edit.insertCursorAtEndOfEachLine edit.cursorUndo - edit.transformToUppercase edit.transformToLowercase edit.transformToTitleCase edit.transformToSentenceCase edit.transformToInvertCase"));
            m.push(sub("Code Folding", "edit.fold edit.unfold - edit.foldAll edit.unfoldAll - edit.foldLevel1 edit.foldLevel2 edit.foldLevel3"));
            m.push(sub("Markdown", "markdown.toggleTaskItem markdown.formatTable - markdown.promoteHeading markdown.demoteHeading"));
            m.push(sub("Bookmarks", "edit.toggleBookmark edit.nextBookmark edit.previousBookmark - edit.clearBookmarks"));
            m.extend(list("- edit.formatDocument"));
        }
        2 => {
            m.extend(list("commandPalette.open view.toggleReading view.togglePreview view.toggleViewOnly view.backToReading - view.toggleExplorer view.toggleTerminal view.focusEditor view.focusExplorer view.focusPreview view.focusTerminal view.focusNextPane view.focusPreviousPane - view.splitEditor view.moveEditorToOtherGroup view.focusOtherEditorGroup view.showAllEditors"));
            m.push(sub("Editor Layout", "view.layoutSingle view.layoutTwoColumns"));
            m.extend(list("- view.toggleWordWrap view.toggleWhitespace view.toggleLineEndings"));
            m.push(sub("Zoom", "view.zoomIn view.zoomOut view.zoomReset"));
            m.extend(list("- theme.select"));
        }
        3 => m.extend(list("workspace.quickOpen edit.goToLine edit.goToSymbol edit.jumpToBracket go.back go.forward - terminal.nextProblem terminal.previousProblem - view.nextEditor view.previousEditor workspace.revealActiveFile")),
        4 => m.extend(list("terminal.runActiveFile terminal.runSelection - terminal.openActiveFileFolder view.toggleTerminal terminal.togglePlacement terminal.toggleMaximized terminal.newTab terminal.duplicateTab terminal.closeTab terminal.closeOtherTabs terminal.closeAllTabs terminal.nextTab terminal.previousTab terminal.renameTab terminal.previousCommand terminal.nextCommand terminal.openOutputInEditor terminal.insertFileReference terminal.addNote terminal.sendSelectionToClaude terminal.addToAgent - terminal.selectColorScheme terminal.openProfiles")),
        5 => m.extend(list("tools.compare tools.compareBeforeReload - tools.base64Encode tools.base64Decode - tools.urlEncode tools.urlDecode")),
        _ => m.extend(list("commandPalette.open help.keyboardShortcuts help.documentation - help.about")),
    }
    m
}

/// The palette says what a mark in the menu says.
pub fn palette_name(id: &str) -> &'static str {
    match id {
        "view.toggleReading" => "Toggle Read Mode",
        "view.togglePreview" => "Toggle Live Preview",
        "view.toggleViewOnly" => "Toggle Document Only",
        "view.toggleExplorer" => "Toggle Explorer",
        _ => find(id).map_or("", |c| c.name),
    }
}

/// The group a command is in, before its name in the palette.
pub fn category(id: &str) -> &'static str {
    match id.split('.').next().unwrap_or("") {
        "file" | "workspace" => "File",
        "edit" => "Edit",
        "go" => "Go",
        "search" => "Search",
        "view" | "commandPalette" => "View",
        "settings" | "theme" => "Preferences",
        "language" => "Editor",
        "terminal" => "Terminal",
        "preview" => "Preview",
        "tools" => "Tools",
        "help" => "Help",
        _ => "",
    }
}

/// A key as the original writes it.
pub fn key_text(keys: &str) -> String {
    let word = |k: &str| match k.rsplit_once('+') {
        Some((held, "`")) => format!("{held}+Backtick"),
        Some((held, "PageDown")) => format!("{held}+PgDown"),
        Some((held, "PageUp")) => format!("{held}+PgUp"),
        _ => k.to_owned(),
    };
    keys.split(' ').filter(|k| !k.is_empty()).map(word).collect::<Vec<_>>().join(", ")
}

/// The keys in force: commands by key, and the keys of each command.
pub struct KeyMap {
    pub keys: Keys,
    by_key: HashMap<String, String>,
}

/// The keys in use now, as a Markdown document.
pub fn shortcuts_page(keys: &KeyMap) -> String {
    const PARTS: [(&str, &str); 9] = [
        ("file.", "Files"),
        ("workspace.", "Folder"),
        ("edit.", "Editing"),
        ("markdown.", "Markdown"),
        ("search.", "Find in Files"),
        ("go.", "Going around"),
        ("view.", "View"),
        ("terminal.", "Terminal"),
        ("", "Other"),
    ];
    let mut text = String::from("# Keyboard Shortcuts\n\nThese are the keys in use now. To change one, choose **File → Edit Keyboard Shortcuts (JSON)** and use its command ID.\n\n");
    let part_of = |id: &str| PARTS.iter().position(|p| id.starts_with(p.0)).unwrap_or(PARTS.len() - 1);
    for (n, (_, title)) in PARTS.iter().enumerate() {
        let (with, without): (Vec<_>, Vec<_>) = COMMANDS.iter().filter(|c| part_of(c.id) == n).partition(|c| !keys.first_key(c.id).is_empty());
        if with.is_empty() && without.is_empty() {
            continue;
        }
        text += &format!("## {title}\n\n| Command | Keys | Command ID |\n|---|---|---|\n");
        for c in with.iter().chain(&without) {
            let shown: Vec<String> = keys.keys.get(c.id).into_iter().flatten().map(|k| {
                // A backtick needs two around it.
                let k = k.replace(' ', ", ");
                if k.contains('`') { format!("`` {k} ``") } else { format!("`{k}`") }
            }).collect();
            text += &format!("| {} | {} | `{}` |\n", c.name.trim_end_matches('…'), shown.join(" or ").replace('|', "\\|"), c.id);
        }
        text.push('\n');
    }
    text
}

pub enum Found {
    Command(String),
    /// The beginning of a chord.
    Chord,
    Nothing,
}

impl KeyMap {
    pub fn defaults() -> Keys {
        COMMANDS.iter().map(|c| (c.id.to_owned(), c.keys.iter().map(|k| k.to_string()).collect())).collect()
    }
    /// With the user's file laid over the defaults, and what is wrong in it.
    pub fn new(file: Option<&str>) -> (Self, Vec<String>) {
        let mut keys = Self::defaults();
        let mut problems = vec![];
        if let Some(text) = file {
            let (bindings, p) = keybindings::parse(text);
            problems = p;
            problems.extend(keybindings::apply(&mut keys, &bindings));
        }
        let by_key = keys.iter().flat_map(|(c, k)| k.iter().map(|k| (k.clone(), c.clone()))).collect();
        (Self { keys, by_key }, problems)
    }
    pub fn first_key(&self, id: &str) -> &str {
        self.keys.get(id).and_then(|k| k.first()).map_or("", |s| s)
    }
    /// The first key as the original writes it: chords apart, and the backtick in words.
    pub fn shown_key(&self, id: &str) -> String {
        key_text(self.first_key(id))
    }
    pub fn look_up(&self, keys: &str) -> Found {
        if let Some(c) = self.by_key.get(keys) {
            return Found::Command(c.clone());
        }
        let start = format!("{keys} ");
        if self.by_key.keys().any(|k| k.starts_with(&start)) { Found::Chord } else { Found::Nothing }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_well_formed_and_unique() {
        let mut seen = HashMap::new();
        for c in COMMANDS {
            for k in c.keys {
                assert_eq!(keybindings::normalize(k).as_deref(), Ok(*k), "{}", c.id);
                assert_eq!(seen.insert(*k, c.id), None, "{k}");
            }
        }
        // A chord's first key runs nothing by itself.
        for k in seen.keys() {
            if let Some((first, _)) = k.split_once(' ') {
                assert!(!seen.contains_key(first), "{k}");
            }
        }
    }

    #[test]
    fn menus_name_real_commands_once() {
        fn walk(items: &[Item], seen: &mut Vec<String>) {
            for i in items {
                match i {
                    Item::Command(id) => {
                        assert!(find(id).is_some(), "{id}");
                        seen.push(id.clone());
                    }
                    Item::Sub(_, inner) => walk(inner, seen),
                    _ => {}
                }
            }
        }
        for t in 0..TITLES.len() {
            let mut seen = vec![];
            walk(&menu(t, vec![]), &mut seen);
            let n = seen.len();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), n);
        }
    }

    #[test]
    fn user_keys_win() {
        let (m, p) = KeyMap::new(Some(r#"[{"key":"ctrl+n","command":"edit.find"},{"command":"-file.save"}]"#));
        assert!(p.is_empty());
        assert!(matches!(m.look_up("Ctrl+N"), Found::Command(c) if c == "edit.find"));
        assert!(matches!(m.look_up("Ctrl+S"), Found::Nothing));
        assert!(matches!(m.look_up("Ctrl+K"), Found::Chord));
        assert_eq!(m.first_key("edit.find"), "Ctrl+N");
    }
}
