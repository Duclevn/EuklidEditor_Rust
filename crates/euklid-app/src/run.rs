//! What each command does.
use crate::app::{with, App, Field, Pick, Place};
use crate::commands::Item;
use crate::documents::tidy;
use euklid_core::line_commands::{CaseTransform, LineTool};
use euklid_core::text_tools;
use euklid_edit::{Eol, LineCommand, View};
use std::path::Path;
use std::rc::Rc;

fn line_command(id: &str) -> Option<LineCommand> {
    use LineCommand::*;
    Some(match id {
        "edit.toggleLineComment" => ToggleComment,
        "edit.indentLines" => Indent,
        "edit.outdentLines" => Outdent,
        "edit.moveLinesUp" => MoveUp,
        "edit.moveLinesDown" => MoveDown,
        "edit.copyLinesUp" => CopyUp,
        "edit.copyLinesDown" => CopyDown,
        "edit.deleteLines" => Delete,
        "edit.insertLineAfter" => InsertBelow,
        "edit.insertLineBefore" => InsertAbove,
        "edit.expandLineSelection" => ExpandSelection,
        _ => return None,
    })
}
fn line_tool(id: &str) -> Option<LineTool> {
    use LineTool::*;
    Some(match id {
        "edit.sortLinesAscending" => SortAscending,
        "edit.sortLinesDescending" => SortDescending,
        "edit.sortLinesAscendingIgnoreCase" => SortAscendingIgnoreCase,
        "edit.sortLinesDescendingIgnoreCase" => SortDescendingIgnoreCase,
        "edit.sortLinesNumericAscending" => SortNumericAscending,
        "edit.sortLinesNumericDescending" => SortNumericDescending,
        "edit.sortLinesByLengthAscending" => SortByLengthAscending,
        "edit.sortLinesByLengthDescending" => SortByLengthDescending,
        "edit.reverseLines" => Reverse,
        "edit.joinLines" => Join,
        "edit.removeDuplicateLines" => RemoveDuplicates,
        "edit.removeConsecutiveDuplicateLines" => RemoveConsecutiveDuplicates,
        "edit.removeEmptyLines" => RemoveEmptyLines,
        "edit.removeBlankLines" => RemoveBlankLines,
        "edit.trimTrailingWhitespace" => TrimTrailing,
        "edit.trimLeadingWhitespace" => TrimLeading,
        "edit.trimWhitespace" => TrimBoth,
        _ => return None,
    })
}
fn case(id: &str) -> Option<CaseTransform> {
    Some(match id {
        "edit.transformToUppercase" => CaseTransform::Upper,
        "edit.transformToLowercase" => CaseTransform::Lower,
        "edit.transformToTitleCase" => CaseTransform::Title,
        "edit.transformToSentenceCase" => CaseTransform::Sentence,
        "edit.transformToInvertCase" => CaseTransform::Invert,
        _ => return None,
    })
}
fn text_tool(id: &str) -> Option<text_tools::Kind> {
    Some(match id {
        "tools.base64Encode" => text_tools::Kind::Base64Encode,
        "tools.base64Decode" => text_tools::Kind::Base64Decode,
        "tools.urlEncode" => text_tools::Kind::UrlEncode,
        "tools.urlDecode" => text_tools::Kind::UrlDecode,
        _ => return None,
    })
}

/// Document Only shows one document and changes nothing, so only these commands are left there.
const IN_DOCUMENT_ONLY: &[&str] = &[
    "view.toggleViewOnly", "file.open", "file.openRecent", "file.clearRecent", "file.copyPath", "file.exportPdf", "commandPalette.open",
    "theme.select", "view.zoomIn", "view.zoomOut", "view.zoomReset", "view.toggleWordWrap", "edit.copy", "edit.selectAll", "edit.find",
    "edit.goToLine", "help.about", "help.keyboardShortcuts", "help.documentation", "terminal.addToAgent",
];

impl App {
    pub fn only(&self) -> bool {
        self.model().get_document_only()
    }
    /// Whether a command can run now, and whether it is on.
    pub fn state_of(&self, id: &str) -> (bool, bool) {
        let tab = self.active_tab();
        let doc = tab.map(|t| t.view.document().borrow());
        let s = &self.settings;
        let m = self.model();
        let checked = match id {
            "view.toggleExplorer" => m.get_show_side(),
            "view.toggleTerminal" => m.get_show_terminal(),
            "view.toggleViewOnly" => m.get_document_only(),
            "view.togglePreview" => m.get_show_preview(),
            "view.toggleReading" => s.read_mode,
            "view.toggleWordWrap" => s.word_wrap,
            "view.toggleWhitespace" => s.show_whitespace,
            "view.toggleLineEndings" => s.show_line_endings,
            "view.layoutSingle" => self.groups.len() == 1,
            "view.layoutTwoColumns" => self.groups.len() == 2,
            "edit.convertLineEndingsToCrlf" => doc.as_ref().is_some_and(|d| d.eol == Eol::CrLf),
            "edit.convertLineEndingsToLf" => doc.as_ref().is_some_and(|d| d.eol == Eol::Lf),
            "edit.convertLineEndingsToCr" => doc.as_ref().is_some_and(|d| d.eol == Eol::Cr),
            _ => false,
        };
        let has_path = tab.is_some_and(|t| t.file.borrow().path.is_some());
        let reads = self.reads(self.active);
        let enabled = match id {
            _ if self.only() && !IN_DOCUMENT_ONLY.contains(&id) => false,
            "edit.replace" | "view.togglePreview" if self.only() => false,
            // The terminal is searched whether or not a file is open.
            "edit.find" if self.place == Place::Terminal && self.model().get_show_terminal() => true,
            "edit.copy" | "edit.selectAll" | "edit.find" | "edit.replace" | "edit.goToLine" => tab.is_some(),
            _ if reads && (id.starts_with("edit.") || id.starts_with("tools.base64") || id.starts_with("tools.url") || id == "language.select" || id == "file.saveWithEncoding" || id == "file.reopenWithEncoding") => false,
            "view.togglePreview" => tab.is_some_and(|t| t.live || crate::previews::can_render(&t.file.borrow())),
            "file.exportPdf" => self.can_export(),
            "edit.goToSymbol" => tab.is_some(),
            "tools.compare" => true,
            "tools.compareBeforeReload" => tab.is_some_and(|t| t.file.borrow().before_reload.is_some()),
            "edit.delete" => tab.is_some_and(|t| t.view.has_selection()),
            "edit.undo" => doc.is_some_and(|d| d.can_undo()),
            "edit.redo" => doc.is_some_and(|d| d.can_redo()),
            "edit.paste" if self.place == Place::Editor(0) => true,
            "edit.cut" | "edit.paste" => tab.is_some() || self.place == Place::Terminal || matches!(self.place, Place::Field(_)),
            "file.save" | "file.saveAs" | "file.close" | "file.closeAll" => tab.is_some(),
            "file.closeOthers" => self.groups[self.active].tabs.len() > 1,
            "file.closeRight" => tab.is_some() && self.groups[self.active].current + 1 < self.groups[self.active].tabs.len(),
            "file.closeSaved" => tab.is_some(),
            "view.backToReading" => self.could_read(self.active),
            "edit.formatDocument" => doc.is_some_and(|d| euklid_core::formatting::kind_of(d.language().id).is_some()),
            "file.revert" | "file.reopenWithEncoding" | "file.copyPath" | "file.revealInSystem" | "terminal.openActiveFileFolder" => has_path,
            "file.saveWithEncoding" => tab.is_some(),
            "file.reopenClosed" => !self.closed.is_empty(),
            "workspace.newFile" | "workspace.newFolder" | "workspace.collapse" => self.explorer.root().is_some(),
            "workspace.revealActiveFile" => has_path && self.explorer.root().is_some(),
            "go.back" => self.history.can_go_back(),
            "go.forward" => self.history.can_go_forward(),
            "language.select" | "view.splitEditor" | "view.showAllEditors" => tab.is_some(),
            "view.focusOtherEditorGroup" => self.groups.len() > 1,
            _ if id.starts_with("edit.") || id.starts_with("tools.") => tab.is_some(),
            "terminal.newTab" | "terminal.selectColorScheme" | "terminal.togglePlacement" | "terminal.toggleMaximized" | "terminal.openProfiles" => true,
            "terminal.runActiveFile" => tab.is_some_and(|t| t.file.borrow().path.as_ref().is_some_and(|p| euklid_core::terminal::typing::can_run(&p.to_string_lossy()))),
            "terminal.runSelection" => tab.is_some() && !self.reads(self.active),
            "terminal.addNote" => has_path && !reads,
            "terminal.insertFileReference" => has_path,
            "terminal.addToAgent" => tab.is_some(),
            _ if id.starts_with("terminal.") => !self.terminals.is_empty(),
            _ => true,
        };
        (enabled, checked)
    }

    pub fn recent_items(&self) -> Vec<Item> {
        let s = &self.settings;
        let line = |prefix: &str, p: &String| Item::Text { id: format!("{prefix}:{p}"), text: p.clone(), checked: false };
        let mut v: Vec<Item> = s.recent_folders.iter().map(|p| line("folder", p)).collect();
        if !v.is_empty() && !s.recent_files.is_empty() {
            v.push(Item::Line);
        }
        v.extend(s.recent_files.iter().map(|p| line("open", p)));
        if v.is_empty() {
            v.push(Item::Disabled("No Recent Items".into()));
        }
        v.extend([Item::Line, Item::Command("file.openRecent".into()), Item::Command("file.clearRecent".into())]);
        v
    }
    pub fn editor_menu(&mut self, _g: usize, x: f32, y: f32) {
        // The surface tells places inside itself; the menu wants the window's.
        let (dx, dy) = self.surface_origin();
        let mut items: Vec<Item> = "edit.undo edit.redo - edit.cut edit.copy edit.paste edit.delete - edit.selectAll - edit.formatDocument"
            .split(' ')
            .map(|w| if w == "-" { Item::Line } else { Item::Command(w.into()) })
            .collect();
        items.extend(self.agent_items("editor"));
        self.open_menu(items, x + dx, y + dy);
    }
    pub fn tab_menu(&mut self, x: f32, y: f32) {
        let short = |id: &str, text: &str| Item::Short(id.into(), text.into());
        let mut items = vec![
            short("file.close", "Close"),
            short("file.closeOthers", "Close Others"),
            short("file.closeRight", "Close to the Right"),
            short("file.closeSaved", "Close Saved"),
            Item::Line,
            short("file.copyPath", "Copy Path"),
            short("workspace.revealActiveFile", "Reveal in Explorer"),
            short("file.revealInSystem", "Reveal in File Manager"),
        ];
        items.extend(self.agent_items("tab"));
        self.open_menu(items, x, y);
    }
    pub fn terminal_menu(&mut self, x: f32, y: f32) {
        let short = |id: &str, text: &str| Item::Short(id.into(), text.into());
        let items = vec![
            short("terminal.renameTab", "Rename"),
            short("terminal.duplicateTab", "Duplicate"),
            Item::Line,
            short("terminal.closeTab", "Close"),
            short("terminal.closeOtherTabs", "Close Others"),
            short("terminal.closeAllTabs", "Close All"),
        ];
        self.open_menu(items, x, y);
    }

    /// The selected texts, or the whole document when nothing is selected, go through a conversion: all of them or none.
    fn text_tool(&mut self, kind: text_tools::Kind) {
        let g = self.active;
        let name = kind.label();
        let Some(v) = self.active_view() else { return };
        let whole = !v.has_selection();
        let (texts, raw, read_only) = {
            let d = v.document().borrow();
            (if whole { vec![d.text()] } else { v.selected_texts() }, d.raw(), d.read_only)
        };
        let n = texts.len();
        let said = match text_tools::convert_all(kind, &texts) {
            _ if read_only => format!("{name}: the document is read-only"),
            Err((failed, e)) => format!("{name}: nothing changed. {failed} of {n} {} could not be converted ({e})", if whole { "document" } else { "selections" }),
            Ok(new) if raw && new.iter().any(|t| t.chars().any(|c| c > '\u{ff}')) => format!("{name}: nothing changed. The result does not fit a raw-byte document"),
            Ok(new) if new == texts => format!("{name}: nothing to change"),
            Ok(mut new) if whole => {
                v.replace_ranges(vec![euklid_core::line_commands::Edit::new(0, texts[0].len(), new.remove(0))]);
                format!("{name}: converted the whole document")
            }
            Ok(new) => {
                v.transform_selections(new);
                format!("{name}: converted {n} selection(s)")
            }
        };
        self.edited(g);
        self.say(said);
    }

    fn markdown_command(&mut self, id: &str) {
        let name = crate::commands::find(id).map_or("", |c| c.name);
        let Some((markdown, locked)) = self.active_tab().map(|t| t.view.document().borrow()).map(|d| (d.language().id == "markdown", d.read_only || d.raw())) else { return };
        if !markdown {
            return self.say(format!("{name} works in Markdown documents."));
        }
        if locked {
            return;
        }
        let mut said = None;
        self.on_view(|v| match id {
            "edit.toggleTaskItem" => drop(v.markdown_toggle_tasks()),
            "edit.promoteHeading" => drop(v.markdown_shift_headings(-1)),
            "edit.demoteHeading" => drop(v.markdown_shift_headings(1)),
            _ => match v.markdown_format_table() {
                Ok(true) => {}
                Err(e) if !e.is_empty() => said = Some(e),
                _ => said = Some("No table at the caret, or it is already formatted.".into()),
            },
        });
        if let Some(s) = said {
            self.say(s);
        }
    }

    fn on_view(&mut self, f: impl FnOnce(&mut View)) {
        let g = self.active;
        if let Some(v) = self.active_view() {
            f(v);
            self.edited(g);
        }
    }

    /// Shows the Explorer or the search: it was asked for last, so another panel gives way to it where the window is small.
    pub fn show_side(&mut self, view: i32) {
        let m = self.model();
        m.set_side_view(view);
        m.set_show_side(true);
        m.set_side_asked(true);
        m.set_terminal_asked(false);
        self.settings.explorer_visible = true;
        self.leave_maximized();
    }
    pub fn leave_maximized(&mut self) {
        self.model().set_terminal_maximized(false);
    }

    fn toggle_side(&mut self, view: i32) {
        let m = self.model();
        // One that the window hides comes forward.
        let on = !(m.get_show_side() && m.get_side_view() == view) || m.get_side_hidden();
        if on {
            self.show_side(view);
        } else {
            m.set_show_side(false);
        }
        self.settings.explorer_visible = on;
        if on {
            self.show_tree();
            self.focus(Place::Tree);
        } else {
            self.focus_editor();
        }
        self.save_settings_soon();
    }

    fn next_pane(&mut self, forward: bool) {
        let m = self.model();
        let mut panes = vec![];
        if m.get_show_side() && !m.get_side_hidden() && !m.get_document_only() {
            panes.push(Place::Tree);
        }
        if self.only() { panes.push(Place::Editor(self.active)) } else { panes.extend((0..self.groups.len()).map(Place::Editor)) }
        if m.get_show_preview() && !m.get_preview_hidden() {
            panes.push(Place::Preview);
        }
        if m.get_show_terminal() && !m.get_terminal_hidden() && !m.get_document_only() {
            panes.push(Place::Terminal);
        }
        let n = panes.len();
        let from = if self.heard == Place::Field(Field::Search) { Place::Tree } else { self.place };
        let i = panes.iter().position(|p| *p == from).unwrap_or(0);
        match panes[if forward { (i + 1) % n } else { (i + n - 1) % n }] {
            Place::Tree if m.get_side_view() == 1 => m.set_search_serial(m.get_search_serial() + 1),
            p => self.focus(p),
        }
    }

    /// One that is gone leaves the list.
    pub fn open_recent(&mut self, path: &str, folder: bool) {
        let p = Path::new(path);
        if if folder { p.is_dir() } else { p.is_file() } {
            return if folder { self.open_folder(p.to_owned()) } else { self.open_file(p, None) };
        }
        let list = if folder { &mut self.settings.recent_folders } else { &mut self.settings.recent_files };
        list.retain(|x| x != path);
        self.recent_rows();
        self.save_settings_soon();
        self.tell("Open Recent", &format!("{path}\nwas not found, so it was removed from the recent list."));
    }

    fn cycle_tab(&mut self, forward: bool) {
        let g = self.active;
        let n = self.groups[g].tabs.len();
        if n > 1 {
            let i = self.groups[g].current;
            self.show_tab(g, if forward { (i + 1) % n } else { (i + n - 1) % n });
        }
    }

    pub fn run(&mut self, id: &str) {
        self.close_menu();
        if !self.state_of(id).0 && crate::commands::find(id).is_some() {
            return;
        }
        if let Some(what) = id.strip_prefix("preview.") {
            return self.preview_item(what);
        }
        if let Some((kind, rest)) = id.split_once(':') {
            match kind {
                "open" => return self.open_recent(rest, false),
                "folder" => return self.open_recent(rest, true),
                "setting" => return self.settings_chosen(rest),
                "shell" => return self.profile_chosen(rest.parse().unwrap_or(0)),
                "agent" => return self.agent_chosen(rest),
                _ => {}
            }
        }
        if let Some(c) = line_command(id) {
            return self.on_view(|v| {
                v.line_command(c);
            });
        }
        if let Some(t) = line_tool(id) {
            return self.on_view(|v| {
                v.line_tool(t);
            });
        }
        if let Some(c) = case(id) {
            return self.on_view(|v| {
                v.transform_case(c);
            });
        }
        if let Some(k) = text_tool(id) {
            return self.text_tool(k);
        }
        if self.run_file(id) || self.run_edit(id) || self.run_view(id) || self.run_tree(id) || self.run_terminal(id) {
            return;
        }
        match id {
            "commandPalette.open" => self.open_palette(crate::palette::Kind::Commands),
            "workspace.quickOpen" => self.open_palette(crate::palette::Kind::Files),
            "edit.goToLine" => self.open_palette(crate::palette::Kind::Line),
            "language.select" => self.open_palette(crate::palette::Kind::Languages),
            "theme.select" => self.open_palette(crate::palette::Kind::Themes),
            "terminal.selectColorScheme" => self.open_palette(crate::palette::Kind::Schemes),
            "edit.selectIndentation" => self.open_palette(crate::palette::Kind::Indentation),
            "file.reopenWithEncoding" => self.open_palette(crate::palette::Kind::Encodings { save: false }),
            "file.saveWithEncoding" => self.open_palette(crate::palette::Kind::Encodings { save: true }),
            "file.openRecent" => self.open_palette(crate::palette::Kind::Recent),
            "view.showAllEditors" => self.open_palette(crate::palette::Kind::Editors),
            "help.documentation" => self.open_help("User Guide", include_str!("../assets/USER-GUIDE.md")),
            "help.keyboardShortcuts" => self.open_palette(crate::palette::Kind::Keys),
            "help.about" => self.about(),
            _ => {}
        }
    }

    /// Files, folders, settings. False for a command of another kind; so for the ones below.
    fn run_file(&mut self, id: &str) -> bool {
        match id {
            "file.new" => self.new_file(""),
            "file.open" => {
                let d = self.dialog_at("Open File", None);
                self.pick(d, Pick::Files, |a, list| a.open_paths(&list.iter().map(|p| (p.clone(), None)).collect::<Vec<_>>()));
            }
            "workspace.openFolder" => self.pick_folder(),
            "file.clearRecent" => {
                self.settings.recent_files.clear();
                self.settings.recent_folders.clear();
                self.recent_rows();
                self.save_settings_soon();
                self.say("Cleared the recent files and folders");
            }
            "file.save" => {
                if let Some(f) = self.active_tab().map(|t| t.file.clone()) {
                    self.save_then(vec![f], |a| a.touch_chrome());
                }
            }
            "file.saveAs" => {
                if let Some(f) = self.active_tab().map(|t| t.file.clone()) {
                    self.save_as(f, |a| a.touch_chrome());
                }
            }
            "file.saveAll" => {
                let list = self.unsaved();
                self.save_then(list, |a| a.touch_chrome());
            }
            "file.revert" => {
                if let Some(f) = self.active_tab().map(|t| t.file.clone()) {
                    let name = f.borrow().name();
                    let done = format!("Reverted {name} to the version on disk");
                    if !f.borrow().modified() {
                        if self.revert(&f) {
                            self.say(done);
                        }
                        return true;
                    }
                    self.confirm_first("Revert File", &format!("Discard your unsaved changes to {name} and reload it from disk?"), &["Revert", "Cancel"], move |a, i| {
                        if i == Some(0) && a.revert(&f) {
                            a.say(done);
                        }
                    });
                }
            }
            "file.close" => self.close_tab(self.active, self.groups[self.active].current),
            "file.closeOthers" => {
                let Some(keep) = self.active_tab().map(|t| t.file.clone()) else { return true };
                let list = self.groups[self.active].tabs.iter().map(|t| t.file.clone()).filter(|f| !Rc::ptr_eq(f, &keep)).collect();
                self.close_tabs(list);
            }
            "file.closeRight" => {
                let g = &self.groups[self.active];
                let list = g.tabs.iter().skip(g.current + 1).map(|t| t.file.clone()).collect();
                self.close_tabs(list);
            }
            "file.closeSaved" => {
                let list = self.groups[self.active].tabs.iter().map(|t| t.file.clone()).filter(|f| !f.borrow().unsaved()).collect();
                self.close_tabs(list);
            }
            "status.folder" => {
                if self.explorer.root().is_none() {
                    self.run("workspace.openFolder");
                } else {
                    self.model().set_side_view(0);
                    self.run("view.focusExplorer");
                }
            }
            "terminal.stop" => self.stop_terminal(),
            "file.closeAll" => {
                self.close_all();
            }
            "file.reopenClosed" => {
                self.reopen_closed();
            }
            "file.copyPath" => {
                let p = self.active_tab().and_then(|t| t.file.borrow().path.clone());
                if let Some(p) = p {
                    self.copy_text(p.to_string_lossy().into_owned());
                }
            }
            "file.revealInSystem" => {
                if let Some(p) = self.active_tab().and_then(|t| t.file.borrow().path.clone()) {
                    show_in_system(&p);
                }
            }
            "edit.delete" => {
                self.on_view(|v| v.delete());
            }
            "file.exit" => self.request_close(),
            "settings.openKeybindings" => {
                let p = self.config.join("keybindings.json");
                if !p.exists() {
                    let list: Vec<_> = crate::commands::listed().map(|c| (c.id, c.name)).collect();
                    let text = euklid_core::keybindings::template(&list, &crate::commands::KeyMap::defaults());
                    let _ = std::fs::create_dir_all(&self.config);
                    if let Err(e) = std::fs::write(&p, text) {
                        self.tell("The file could not be made", &e.to_string());
                        return true;
                    }
                }
                self.open_file(&p, None);
            }
            "settings.reset" => self.ask_reset_settings(),
            "tools.compare" => self.compare_files(),
            "tools.compareBeforeReload" => self.compare_before_reload(),
            "edit.goToSymbol" => self.open_palette(crate::palette::Kind::Symbols),
            "file.exportPdf" => self.export_pdf(),
            "settings.open" => self.open_settings(0),
            _ => return false,
        }
        true
    }
    /// The text in use, or what is chosen in a preview or the terminal.
    fn run_edit(&mut self, id: &str) -> bool {
        let in_terminal = self.place == Place::Terminal;
        match id {
            "edit.undo" => self.on_view(|v| {
                v.undo();
            }),
            "edit.redo" => self.on_view(|v| {
                v.redo();
            }),
            "edit.cut" if !in_terminal => {
                let g = self.active;
                let block = self.active_view().is_some_and(|v| v.is_block());
                if let Some(t) = self.active_view().and_then(|v| v.cut()) {
                    self.block = block.then(|| t.clone());
                    self.copy_text(t);
                    self.edited(g);
                }
            }
            "edit.copy" if in_terminal => {
                if let Some(s) = self.terminals.get(self.terminal).and_then(|t| t.term.selection()) {
                    self.copy_text(s);
                }
            }
            "edit.copy" if self.pane_in_use().is_some() => {
                if let Some(t) = self.panes[self.pane_in_use().unwrap()].selected_text() {
                    self.copy_text(t);
                }
            }
            "edit.copy" => {
                if let Some(t) = self.active_view().and_then(|v| v.copy()) {
                    self.block = self.active_view().is_some_and(|v| v.is_block()).then(|| t.clone());
                    self.copy_text(t);
                }
            }
            "edit.paste" if in_terminal => self.terminal_paste(),
            "edit.paste" => {
                if let Some(t) = self.clipboard_text() {
                    // The rows of a rectangle that was copied here go under each other again.
                    self.leave_start_page();
                    let block = self.block.as_ref().is_some_and(|b| b.lines().eq(t.lines()));
                    self.on_view(|v| if block { v.paste_block(&t) } else { v.paste(&t) });
                }
            }
            "edit.formatDocument" => self.format_document(),
            "edit.selectAll" if in_terminal => {
                if let Some(t) = self.terminals.get_mut(self.terminal) {
                    t.term.select_all();
                    self.term_dirty = true;
                    self.touch();
                }
            }
            "edit.selectAll" if self.pane_in_use().is_some() => {
                let p = self.pane_in_use().unwrap();
                self.panes[p].select_all();
                self.pane_changed(p);
            }
            "edit.selectAll" => self.on_view(|v| v.select_all()),
            "edit.find" => self.open_find(false),
            "edit.replace" => self.open_find(true),
            "edit.addSelectionToNextFindMatch" => self.on_view(|v| v.add_next_occurrence()),
            "edit.selectAllOccurrences" => self.on_view(|v| v.select_all_occurrences()),
            "edit.insertCursorAbove" => self.on_view(|v| v.add_cursor_vertically(false)),
            "edit.insertCursorBelow" => self.on_view(|v| v.add_cursor_vertically(true)),
            "edit.insertCursorAtEndOfEachLine" => self.on_view(|v| v.add_cursors_at_line_ends()),
            "edit.cursorUndo" => self.on_view(|v| {
                v.remove_last_cursor();
            }),
            "edit.fold" => self.on_view(|v| v.fold_at_caret(true)),
            "edit.unfold" => self.on_view(|v| v.fold_at_caret(false)),
            "edit.foldAll" => self.on_view(|v| v.fold_all(true)),
            "edit.unfoldAll" => self.on_view(|v| v.fold_all(false)),
            "edit.foldLevel1" => self.on_view(|v| v.fold_to_level(1)),
            "edit.foldLevel2" => self.on_view(|v| v.fold_to_level(2)),
            "edit.foldLevel3" => self.on_view(|v| v.fold_to_level(3)),
            "edit.jumpToBracket" => self.on_view(|v| v.go_to_bracket(false)),
            "edit.toggleTaskItem" | "edit.promoteHeading" | "edit.demoteHeading" | "edit.formatTable" => self.markdown_command(id),
            "edit.toggleBookmark" => self.on_view(|v| {
                let line = v.caret_line_column().0;
                v.document().borrow_mut().toggle_bookmark(line);
            }),
            "edit.nextBookmark" | "edit.previousBookmark" => {
                let forward = id == "edit.nextBookmark";
                let mut there = false;
                self.on_view(|v| there = v.go_to_bookmark(forward));
                if !there {
                    self.say("No bookmarks in this file");
                }
            }
            "edit.clearBookmarks" => self.on_view(|v| v.document().borrow_mut().clear_bookmarks()),
            "edit.convertLineEndingsToCrlf" => self.set_eol(Eol::CrLf),
            "edit.convertLineEndingsToLf" => self.set_eol(Eol::Lf),
            "edit.convertLineEndingsToCr" => self.set_eol(Eol::Cr),
            _ => return false,
        }
        true
    }
    /// What is shown, and where the keys go.
    fn run_view(&mut self, id: &str) -> bool {
        match id {
            "view.toggleViewOnly" => {
                let on = !self.only();
                self.close_find();
                if !on {
                    self.drop_glances(true);
                }
                self.model().set_document_only(on);
                if on {
                    self.model().set_search_show_replace(false);
                }
                for f in self.files() {
                    let f = f.borrow();
                    f.doc.borrow_mut().read_only = on || f.help;
                }
                self.apply_options();
                self.touch_all();
                self.focus_editor();
            }
            "rail.explorer" => self.toggle_side(0),
            "view.toggleExplorer" => {
                let m = self.model();
                let on = !m.get_show_side() || m.get_side_hidden();
                if on { self.show_side(m.get_side_view()) } else { m.set_show_side(false) }
                self.settings.explorer_visible = on;
                if on { self.show_tree() } else { self.focus_editor() }
                self.touch_chrome();
                self.save_settings_soon();
            }
            "rail.search" => {
                let m = self.model();
                if m.get_show_side() && m.get_side_view() == 1 && !m.get_side_hidden() {
                    m.set_show_side(false);
                    self.focus_editor();
                    self.touch_chrome();
                } else {
                    self.open_search(None);
                }
            }
            "search.findInFiles" => self.open_search(None),
            "search.replaceInFiles" => self.open_search(Some(true)),
            "view.toggleTerminal" => {
                let on = !self.model().get_show_terminal();
                self.show_terminal(on);
            }
            "view.focusEditor" => self.focus_editor(),
            "view.focusExplorer" => {
                self.show_side(0);
                self.focus(Place::Tree);
            }
            "view.focusTerminal" => self.show_terminal(true),
            "view.togglePreview" => {
                let hidden = self.model().get_preview_hidden();
                let on = self.active_tab().is_some_and(|t| !t.live) || hidden;
                self.show_live(on);
            }
            "view.toggleReading" => {
                let on = !self.settings.read_mode;
                self.set_reading(on);
            }
            "view.backToReading" => self.show_as_text(false),
            "view.focusPreview" => {
                if self.pane_in_use().is_none() || self.model().get_preview_hidden() {
                    self.show_live(true);
                    self.update_previews();
                    self.focus(Place::Preview);
                }
            }
            "view.focusNextPane" => self.next_pane(true),
            "view.focusPreviousPane" => self.next_pane(false),
            "view.splitEditor" | "view.layoutTwoColumns" => {
                if self.groups.len() == 1 {
                    self.split();
                }
            }
            "view.layoutSingle" => self.single_group(),
            "view.moveEditorToOtherGroup" => self.move_to_other_group(),
            "view.focusOtherEditorGroup" => self.focus(Place::Editor(1 - self.active)),
            "view.toggleWordWrap" => {
                self.settings.word_wrap ^= true;
                self.apply_options();
            }
            "view.toggleWhitespace" => {
                self.settings.show_whitespace ^= true;
                self.apply_options();
            }
            "view.toggleLineEndings" => {
                self.settings.show_line_endings ^= true;
                self.apply_options();
            }
            "view.zoomIn" if self.pane_in_use().is_some() => self.preview_zoom(self.pane_in_use().unwrap(), 1),
            "view.zoomIn" => self.zoom(1),
            "view.zoomOut" if self.pane_in_use().is_some() => self.preview_zoom(self.pane_in_use().unwrap(), -1),
            "view.zoomOut" => self.zoom(-1),
            "view.zoomReset" if self.pane_in_use().is_some() => self.preview_zoom(self.pane_in_use().unwrap(), 0),
            "view.zoomReset" => self.zoom(0),

            "go.back" => self.travel(true),
            "go.forward" => self.travel(false),
            "view.nextEditor" => self.cycle_tab(true),
            "view.previousEditor" => self.cycle_tab(false),
            _ => return false,
        }
        true
    }
    /// The Explorer.
    fn run_tree(&mut self, id: &str) -> bool {
        match id {
            "workspace.revealActiveFile" => {
                let p = self.active_tab().and_then(|t| t.file.borrow().path.clone());
                self.show_side(0);
                if let Some(p) = p {
                    self.reveal_in_tree(&p);
                }
            }
            "workspace.newFile" => self.tree_new(false),
            "workspace.newFolder" => self.tree_new(true),
            "workspace.collapse" => self.tree_collapse(),
            "tree.open" => {
                if let Some(p) = self.tree_path() {
                    self.open_file(&p, None);
                }
            }
            "tree.rename" => self.tree_rename(),
            "tree.delete" => self.tree_delete(),
            "tree.reload" => {
                self.explorer.reload();
                self.show_tree();
            }
            "tree.copyPath" => {
                if let Some(p) = self.tree_path() {
                    self.copy_text(p.to_string_lossy().into_owned());
                }
            }
            "tree.copyRelativePath" => {
                if let (Some(p), Some(r)) = (self.tree_path(), self.explorer.root().map(Path::to_owned)) {
                    self.copy_text(p.strip_prefix(&r).unwrap_or(&p).to_string_lossy().into_owned());
                }
            }
            "tree.terminal" => {
                if let Some(p) = self.tree_path() {
                    let d = if p.is_dir() { p } else { p.parent().unwrap_or(&p).to_owned() };
                    self.open_in_terminal(d);
                }
            }
            "tree.cut" => self.tree_hold(true),
            "tree.copy" => self.tree_hold(false),
            "tree.paste" => self.tree_paste(),
            "tree.system" => {
                if let Some(p) = self.tree_path() {
                    show_in_system(&p);
                }
            }
            _ => return false,
        }
        true
    }
    /// The terminal.
    fn run_terminal(&mut self, id: &str) -> bool {
        match id {
            "terminal.newTab" => self.new_terminal(None, None),
            "terminal.closeTab" => self.close_terminal(self.terminal),
            "terminal.nextTab" => self.select_terminal((self.terminal + 1) % self.terminals.len()),
            "terminal.previousTab" => self.select_terminal((self.terminal + self.terminals.len() - 1) % self.terminals.len()),
            "terminal.duplicateTab" => {
                let t = &self.terminals[self.terminal];
                let (s, f) = (t.shell.clone(), t.here().cloned());
                self.new_terminal(Some(s), f);
            }
            "terminal.renameTab" => {
                if !self.model().get_show_terminal() {
                    self.show_terminal(true);
                }
                let t = &self.terminals[self.terminal];
                let name = if t.custom_title.is_empty() { self.terminal_label(self.terminal) } else { t.custom_title.clone() };
                self.renaming = None;
                self.model().set_terminal_renaming(-1);
                self.model().set_terminal_name(name.into());
                self.renaming = Some(self.terminals[self.terminal].id);
                self.touch_chrome();
            }
            "terminal.closeOtherTabs" => self.close_terminals(Some(self.terminals[self.terminal].id)),
            "terminal.closeAllTabs" => self.close_terminals(None),
            "terminal.restart" => self.restart_terminal(),
            "terminal.clear" => {
                self.terminals[self.terminal].term.clear();
                self.term_dirty = true;
                self.touch();
                self.focus(Place::Terminal);
            }
            "terminal.previousCommand" | "terminal.nextCommand" => {
                self.terminals[self.terminal].term.walk_marks(id == "terminal.nextCommand");
                self.term_dirty = true;
                self.touch();
            }
            "terminal.toggleMaximized" => {
                let m = self.model();
                let on = !m.get_terminal_maximized();
                if on && !m.get_show_terminal() {
                    self.show_terminal(true);
                }
                self.model().set_terminal_maximized(on);
                self.focus(Place::Terminal);
                self.save_settings_soon();
            }
            "terminal.togglePlacement" => {
                let right = !self.model().get_terminal_right();
                self.model().set_terminal_right(right);
                self.settings.terminal_placement = if right { "right" } else { "bottom" }.into();
                self.save_settings_soon();
            }
            "terminal.openActiveFileFolder" => {
                let p = self.active_tab().and_then(|t| t.file.borrow().path.as_ref()?.parent().map(Path::to_owned));
                if let Some(p) = p {
                    self.open_in_terminal(p);
                }
            }
            "terminal.runActiveFile" => self.run_active_file(),
            "terminal.runSelection" => self.run_selection(),
            "terminal.nextProblem" | "terminal.previousProblem" => self.go_to_problem(id == "terminal.nextProblem"),
            "terminal.openOutputInEditor" => self.output_to_editor(),
            "terminal.openProfiles" => self.open_profiles(),
            "terminal.insertFileReference" => self.insert_file_reference(),
            "terminal.addNote" => self.add_note(),
            "terminal.addToAgent" => self.add_to_agent(),
            "terminal.sendSelectionToClaude" => self.send_selection_to_claude(),
            _ => return false,
        }
        true
    }

    pub fn set_eol(&mut self, eol: Eol) {
        if self.reads(self.active) {
            return self.say("Edit shows the text whose line endings can be converted.");
        }
        if self.active_tab().is_some_and(|t| t.view.document().borrow().read_only) {
            return self.say("The document is read-only.");
        }
        let mut changed = false;
        self.on_view(|v| changed = v.convert_eol(eol));
        self.say(format!("Line endings {} {}", if changed { "converted to" } else { "were already" }, eol.label()));
    }

    /// The editor saved a file: its own settings files take effect.
    pub fn file_saved(&mut self, path: &Path) {
        let path = tidy(path);
        if path == tidy(&self.config.join("keybindings.json")) {
            let (keys, problems) = crate::commands::KeyMap::new(std::fs::read_to_string(&path).ok().as_deref());
            self.keys = keys;
            self.say(said_of("keybindings.json", &problems).unwrap_or_else(|| "Keyboard shortcuts updated".into()));
        }
        if path == tidy(&self.config.join("profiles.json")) {
            let said = said_of("profiles.json", &self.profiles().1);
            self.say(said.unwrap_or_else(|| "Terminal profiles updated".into()));
        }
        let known = self.explorer.nodes.iter().any(|n| n.path == path);
        if !known && self.explorer.root().is_some_and(|r| path.starts_with(r)) {
            self.explorer.reload();
            self.show_tree();
        }
    }

    pub fn status_click(&mut self, id: &str) {
        match id {
            "export.open" | "export.show" => {
                if let Some(p) = self.exporting.done.clone() {
                    if id == "export.open" {
                        self.open_file(&p, None);
                    } else {
                        show_in_system(&p);
                    }
                }
            }
            "review.show" => self.review_again(),
            "eol" => self.open_palette(crate::palette::Kind::Ends),
            "encoding" => self.open_palette(crate::palette::Kind::Encoding),
            _ => self.run(id),
        }
    }

    pub fn surface_origin(&self) -> (f32, f32) {
        let p = slint::ComponentHandle::global::<crate::Pressed>(&self.ui);
        (p.get_x(), p.get_y())
    }
}

/// The system's own file manager, with the file chosen where it can do that.
fn show_in_system(p: &Path) {
    use std::process::Command;
    let folder = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
    let _ = if cfg!(windows) {
        let mut c = Command::new("explorer.exe");
        if p.is_dir() {
            c.arg(p);
        } else {
            // One argument, quoted by hand: Explorer reads its command line itself.
            #[cfg(windows)]
            std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/select,\"{}\"", p.display()));
        }
        c.spawn()
    } else {
        Command::new("xdg-open").arg(folder).spawn()
    };
}

impl App {
    fn format_document(&mut self) {
        let g = self.active;
        let Some(t) = self.groups[g].current_mut() else { return };
        let id = t.file.borrow().id;
        let (text, kind, eol, label) = {
            let d = t.file.borrow().doc.clone();
            let d = d.borrow();
            (d.text(), euklid_core::formatting::kind_of(d.language().id), d.eol.text(), d.language().label)
        };
        let Some(kind) = kind else { return self.say(format!("No formatter for {label}")) };
        if t.file.borrow().format.kind == euklid_core::encoding::Kind::Raw {
            return self.say("Cannot format: the document is binary");
        }
        let unit = t.view.indent_unit();
        if text.len() <= 1 << 20 {
            let done = euklid_core::formatting::format(kind, &text, &unit, eol);
            return self.formatted(g, &text, done);
        }
        // A large one is written beside the window.
        self.say("Formatting…");
        std::thread::spawn(move || {
            let done = euklid_core::formatting::format(kind, &text, &unit, eol);
            let _ = slint::invoke_from_event_loop(move || {
                with(move |a| {
                    let found = a.groups.iter().position(|g| g.current().is_some_and(|t| t.file.borrow().id == id));
                    match found {
                        Some(g) if a.groups[g].current().is_some_and(|t| t.view.document().borrow().text() == text) => a.formatted(g, &text, done),
                        _ => a.say("The document changed while it was being formatted; nothing was changed"),
                    }
                })
            });
        });
    }

    fn formatted(&mut self, g: usize, text: &str, done: Result<String, euklid_core::formatting::Problem>) {
        let Some(t) = self.groups[g].current_mut() else { return };
        let name = t.file.borrow().name();
        match done {
            Ok(new) if new == text => self.say(format!("{name} is already formatted")),
            Ok(new) => {
                t.view.take_formatted(&new);
                self.edited(g);
                self.say(format!("Formatted {name}"));
            }
            Err(e) => {
                let mut place = String::new();
                if let Some(at) = e.at {
                    let line = text[..at].matches('\n').count();
                    let column = text[..at].rsplit('\n').next().unwrap_or("").chars().count();
                    place = format!(" at line {}, column {}", line + 1, column + 1);
                    t.view.go_to(line, column);
                }
                self.touch_all();
                self.say(format!("Cannot format: {}{place}", e.message));
            }
        }
    }
}

/// What is wrong with a settings file: the first thing and how many more.
pub fn said_of(file: &str, problems: &[String]) -> Option<String> {
    match problems {
        [] => None,
        [one] => Some(format!("{file}: {one}")),
        [first, more @ ..] => Some(format!("{file}: {first} (and {} more)", more.len())),
    }
}
