//! With `EUKLID_STATE` set to a file, writes there after each frame what the window shows, in words. Its tests read it.
use crate::app::App;
use crate::Model;
use euklid_core::line_commands::TextView;
use serde_json::{json, Value};
use slint::{ComponentHandle, Model as _, ModelRc};
use std::path::PathBuf;
use std::sync::LazyLock;

static TO: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::var_os("EUKLID_STATE").map(PathBuf::from));

/// A dialog of the system cannot be driven by a test: beside the file of the state, `picked` holds what is chosen in the next one.
pub fn picked() -> Option<Vec<PathBuf>> {
    let from = TO.as_ref()?.with_file_name("picked");
    let text = std::fs::read_to_string(&from).ok()?;
    let _ = std::fs::remove_file(from);
    Some(text.lines().map(PathBuf::from).collect())
}

/// Texts longer than this are left out.
const SHORT: usize = 8 << 10;

fn each<T: Clone + 'static>(rows: ModelRc<T>, of: impl Fn(T) -> Value) -> Vec<Value> {
    rows.iter().take(200).map(of).collect()
}

impl App {
    pub fn tell_state(&self) {
        let Some(to) = &*TO else { return };
        thread_local! { static TIMER: slint::Timer = slint::Timer::default(); }
        TIMER.with(|t| {
            // Some things change without a frame, such as who has the keys.
            if !t.running() {
                t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), || crate::app::with(|a| a.tell_state()));
            }
        });
        let new = to.with_extension("new");
        if std::fs::write(&new, self.state().to_string()).is_ok() {
            let _ = std::fs::rename(new, to);
        }
    }

    fn state(&self) -> Value {
        let m = self.ui.global::<Model>();
        let groups: Vec<Value> = self
            .groups
            .iter()
            .enumerate()
            .zip(m.get_groups().iter())
            .map(|((g, group), info)| {
                let current = group.current().map(|t| {
                    let (file, doc) = (t.file.borrow(), t.view.document().clone());
                    let doc = doc.borrow();
                    let b = doc.buffer();
                    let place = |at: usize| (b.line_at(at) + 1, at - b.line_start(b.line_at(at)) + 1);
                    json!({
                        "path": file.path.as_ref().map(|p| p.to_string_lossy()),
                        "language": doc.language().id,
                        "format": file.format.label(),
                        "text": (b.len() <= SHORT).then(|| b.text(0, b.len())),
                        "selections": t.view.selections().iter().take(50).map(|s| (place(s.anchor), place(s.caret))).collect::<Vec<_>>(),
                        "readOnly": doc.read_only,
                    })
                });
                json!({
                    "current": group.current,
                    "tabs": each(info.tabs, |t| json!({ "title": t.title.as_str(), "tip": t.tip.as_str(), "modified": t.modified, "active": t.active })),
                    "live": group.tabs.iter().map(|t| t.live).collect::<Vec<_>>(),
                    "reads": self.reads(g),
                    "kind": info.kind,
                    "file": current,
                    "notice": info.notice.as_str(),
                    "actions": [info.notice_action.as_str(), info.notice_second.as_str()],
                    "nothing": [info.nothing.title.as_str(), info.nothing.detail.as_str()],
                    "badge": info.badge.as_str(),
                })
            })
            .collect();
        let alone = m.get_document_only();
        let terminal = self.terminals.get(self.terminal);
        let window = json!({
            "title": m.get_window_title().as_str(),
            "center": m.get_center_text().as_str(),
            "keys": format!("{:?}", self.place),
            "alone": alone,
            "zoom": m.get_zoom_text().as_str(),
            "readMode": self.settings.read_mode,
            "theme": self.settings.theme_name,
            "side": !alone && m.get_show_side() && !m.get_side_hidden(),
            "sideView": m.get_side_view(),
            "tree": each(m.get_tree(), |r| json!([r.depth, r.name.as_str(), r.selected])),
            "preview": !alone && m.get_show_preview() && !m.get_preview_hidden(),
            "previewTitle": m.get_preview_title().as_str(),
            "previewNothing": [m.get_preview_nothing().title.as_str(), m.get_preview_nothing().detail.as_str()],
            "editor": m.get_show_editor(),
            "active": self.active,
            "groups": groups,
            "terminal": !alone && m.get_show_terminal() && !m.get_terminal_hidden(),
            "terminalRight": m.get_terminal_right(),
            "terminalMaximized": m.get_terminal_maximized(),
            "terminalTabs": each(m.get_terminal_tabs(), |t| json!({ "title": t.title.as_str(), "active": t.active, "modified": t.modified })),
            "terminalText": terminal.map(|t| t.term.screen_text()),
            "terminalFolder": terminal.and_then(|t| t.folder.as_ref()).map(|f| f.to_string_lossy().into_owned()),
            "terminalLook": terminal.map(|t| json!({ "size": self.term_size, "cells": t.term.cells(), "grid": t.term.columns_rows(), "scroll": t.term.scroll_state(), "top": t.term.top_row(), "selection": t.term.selection(), "link": m.get_terminal_link(), "running": m.get_terminal_running(), "full": m.get_terminal_full() })),
            "taskbar": crate::terminals::overall(self.terminals.iter().map(|t| t.progress)),
            "terminalNotice": m.get_terminal_notice().as_str(),
            "terminalOffer": m.get_terminal_offer().as_str(),
        });
        let over = json!({
            "message": m.get_status_message().as_str(),
            "status": each(m.get_status_items(), |s| json!([s.id.as_str(), s.text.as_str()])),
            "find": (m.get_find_group() >= 0).then(|| json!({ "group": m.get_find_group(), "text": m.get_find_text().as_str(), "replace": m.get_find_replace(), "result": m.get_find_result().as_str(), "error": m.get_find_error() })),
            "search": {
                "text": m.get_search_text().as_str(), "message": m.get_search_message().as_str(), "note": m.get_search_note().as_str(), "error": m.get_search_error(),
                "busy": m.get_search_busy(), "canReplace": m.get_search_can_replace(), "bad": m.get_search_bad(), "showReplace": m.get_search_show_replace(), "showFiles": m.get_search_show_files(),
                "rows": each(m.get_search_rows(), |r| if r.file { json!([r.name.as_str(), r.number.as_str(), r.detail.as_str()]) } else { json!([r.number.as_str(), r.before.as_str(), r.hit.as_str(), r.after.as_str(), r.replacing.then(|| r.replacement.to_string())]) }),
            },
            "palette": m.get_palette_open().then(|| json!({ "text": m.get_palette_text().as_str(), "hint": m.get_palette_hint().as_str(), "footer": m.get_palette_footer().as_str(), "current": m.get_palette_current(),
                "rows": each(m.get_palette_rows(), |r| json!({ "text": r.text.as_str(), "detail": r.detail.as_str(), "note": r.note.as_str(), "checked": r.checked, "dotted": r.dotted })) })),
            "dialog": m.get_dialog_open().then(|| json!({ "title": m.get_dialog_title().as_str(), "text": m.get_dialog_text().as_str(), "buttons": each(m.get_dialog_buttons(), |b| json!(b.as_str())), "default": m.get_dialog_default() })),
            "recent": { "folders": each(m.get_recent_folders(), |r| json!(r.name.as_str())), "files": each(m.get_recent_files(), |r| json!(r.name.as_str())) },
            "startHint": m.get_start_hint().as_str(),
            "compare": m.get_compare_open().then(|| { let c = m.get_compare(); json!({ "title": c.title.as_str(), "left": c.left_title.as_str(), "right": c.right_title.as_str(), "summary": c.summary.as_str(), "notice": c.notice.as_str(), "review": c.review, "canAccept": c.can_accept, "places": [c.left_place.as_str(), c.right_place.as_str()] }) }),
            "settings": m.get_settings_open().then(|| json!({ "page": m.get_settings_page(), "rows": each(m.get_settings_rows(), |r| json!([r.id.as_str(), r.label.as_str(), r.text.as_str(), r.on])) })),
        });
        match (window, over) {
            (Value::Object(mut a), Value::Object(b)) => {
                a.extend(b);
                Value::Object(a)
            }
            (a, _) => a,
        }
    }
}
