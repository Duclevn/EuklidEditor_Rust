//! Documents drawn: beside the text (Live preview) or in its place (Read mode, pictures, PDF).
//! Pane 0 stands beside the text; pane 1 and 2 are in the first and second editor group.
use crate::app::{with, App, Place};
use crate::documents::{FileRef, OpenFile};
use crate::theme::Theme;
use crate::Scroller;
use euklid_paint::Color;
use euklid_preview::draw::DiagramColors;
use euklid_core::line_commands::TextView;
use euklid_preview::flow::{Align, Block, Bytes, Kind, Pages, Rich};
use euklid_preview::format::{self, Format};
use euklid_preview::{html, markdown, structured, Action, Page};
use slint::private_unstable_api::re_exports::KeyboardModifiers;
use slint::{Timer, TimerMode};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Text over this is not previewed: 1 MiB of Markdown, 5 MiB of the rest.
pub fn limit(f: Format) -> usize {
    if f == Format::Markdown { 1 << 20 } else { 5 << 20 }
}

/// What a file is shown as; `None` when there is nothing to preview.
pub fn format_of(f: &OpenFile) -> Option<Format> {
    let d = f.doc.borrow();
    let b = d.buffer();
    format::detect(&f.name(), d.language().id, &b.text(0, b.floor(b.len().min(256 * 1024))))
}

pub struct Pane {
    pub page: Page,
    /// What is shown: the file and the revision of its text.
    file: Option<FileRef>,
    revision: u64,
    size: (f32, f32),
    pub dirty: bool,
    refresh: Timer,
    work: Timer,
    /// The pane scrolls the text, not the other way round, until this moment.
    leads: Option<Instant>,
}

pub fn page_theme(t: &Theme) -> euklid_preview::Theme {
    let c = |p: &str| t.document(p);
    let code = t.document_theme().editor();
    euklid_preview::Theme {
        background: c("preview.background"),
        foreground: c("preview.foreground"),
        muted: c("preview.mutedForeground"),
        link: c("preview.link"),
        accent: c("preview.accent"),
        code_background: c("preview.codeBackground"),
        border: c("preview.border"),
        rule: c("preview.hrBackground"),
        quote: c("preview.blockquote"),
        subtle: c("preview.subtleBackground"),
        paper: c("preview.paperBackground"),
        paper_border: c("preview.paperBorder"),
        selection: c("preview.selectedBackground").mix(c("preview.accent"), 0.18),
        error: c("preview.errorForeground"),
        alert_note: c("preview.link"),
        alert_tip: c("preview.admonitionSuccess"),
        alert_important: Color::hex("#6A4DB8").unwrap(),
        alert_warning: c("preview.admonitionWarning"),
        alert_caution: c("preview.admonitionDanger"),
        syntax: code.syntax,
        diagram: DiagramColors {
            background: c("preview.paperBackground"),
            text: c("preview.mermaid.text"),
            fill: c("preview.mermaid.nodeFill"),
            stroke: c("preview.mermaid.nodeStroke"),
            accent: c("preview.mermaid.primaryStroke"),
            line: c("preview.mermaid.line"),
        },
    }
}

pub fn blocks(f: Format, text: &str) -> Vec<Block> {
    let diagram = |language: &str| vec![Block::new(Kind::Diagram { language: language.into(), source: text.into() })];
    match f {
        Format::Markdown => markdown::parse(text),
        Format::Html => html::parse(text),
        Format::Mermaid => diagram("mermaid"),
        Format::PlantUml => diagram("plantuml"),
        Format::Svg => diagram("svg"),
        Format::Yaml => structured::yaml(text),
        Format::OpenApi => structured::openapi(text),
        Format::Csv => structured::table(text, b','),
        Format::Tsv => structured::table(text, b'\t'),
        _ => vec![Block::new(Kind::Problem("This kind of document has no preview in this version yet.".into()))],
    }
}

/// What a file looks like, as blocks.
fn contents(f: &OpenFile, name: &str) -> Vec<Block> {
    let d = f.doc.borrow();
    let Some(format) = format_of(f) else {
        let label = d.language().label;
        return vec![Block::new(Kind::Paragraph(Rich::plain(&format!("Nothing to preview for {label}")), Align::Center))];
    };
    if let Some(b) = &f.binary {
        return binary(format, b);
    }
    if d.buffer().len() > limit(format) {
        return vec![Block::new(Kind::Problem(format!("No preview for {name}: it is larger than {} MiB.", limit(format) >> 20)))];
    }
    blocks(format, &d.text())
}
fn binary(f: Format, bytes: &std::sync::Arc<Vec<u8>>) -> Vec<Block> {
    match f {
        _ if bytes.len() > 16 << 20 => vec![Block::new(Kind::Problem("No preview: the file is larger than 16 MiB.".into()))],
        Format::Pdf => match euklid_preview::pdf::Document::open(bytes.clone()) {
            Ok(d) => (0..d.pages.len()).map(|index| Block::new(Kind::PdfPage { document: Pages(d.clone()), index })).collect(),
            Err(e) => vec![Block::new(Kind::Problem(e))],
        },
        Format::Image => vec![Block::new(Kind::Picture(Bytes(bytes.clone())))],
        _ => vec![Block::new(Kind::Problem("This kind of document has no preview in this version yet.".into()))],
    }
}

impl Pane {
    pub fn new(theme: &Theme, index: usize) -> Self {
        let page = Page::new(page_theme(theme), move || {
            let _ = slint::invoke_from_event_loop(move || {
                with(move |a| a.pane_changed(index));
            });
        });
        Self {
            page,
            file: None,
            revision: 0,
            size: (0.0, 0.0),
            dirty: true,
            refresh: Timer::default(),
            work: Timer::default(),
            leads: None,
        }
    }
}

impl App {
    /// Whether the group shows its current file drawn, not as text.
    pub fn reads(&self, g: usize) -> bool {
        let Some(t) = self.groups.get(g).and_then(|g| g.current()) else { return false };
        let f = t.file.borrow();
        f.binary.is_some() || f.help || (self.settings.read_mode && !t.as_text && f.path.is_some() && format_of(&f).is_some())
    }
    /// Whether the file of a group would be read, but for its text being asked for.
    pub fn could_read(&self, g: usize) -> bool {
        self.groups.get(g).and_then(|g| g.current()).is_some_and(|t| self.settings.read_mode && t.as_text && format_of(&t.file.borrow()).is_some())
    }
    /// The pane that has the keys.
    pub fn pane_in_use(&self) -> Option<usize> {
        match self.place {
            Place::Preview => Some(0),
            Place::Editor(g) if self.reads(g) => Some(g + 1),
            _ => None,
        }
    }
    /// The file a pane should show.
    fn pane_file(&self, p: usize) -> Option<FileRef> {
        match p {
            0 => self.active_tab().filter(|t| t.live && !self.reads(self.active)).map(|t| t.file.clone()),
            _ => self.groups.get(p - 1)?.current().filter(|_| self.reads(p - 1)).map(|t| t.file.clone()),
        }
    }
    pub fn pane_changed(&mut self, p: usize) {
        self.panes[p].dirty = true;
        if let Some(g) = p.checked_sub(1).and_then(|g| self.groups.get_mut(g)) {
            g.dirty = true;
        }
        self.touch();
    }

    pub fn set_reading(&mut self, on: bool) {
        self.settings.read_mode = on;
        for t in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
            t.as_text = false;
            t.live &= !on;
        }
        if self.model().get_find_group() >= 0 {
            self.close_find();
        }
        self.touch_all();
        self.save_settings_soon();
    }
    /// Shows the text of a file that is being read, for a search or a line; until the tab is left.
    pub fn show_as_text(&mut self, on: bool) {
        let g = self.active;
        if let Some(t) = self.groups[g].current_mut() {
            t.as_text = on;
            self.touch_all();
        }
    }
    pub fn show_live(&mut self, on: bool) {
        if on && self.settings.read_mode {
            self.set_reading(false);
        }
        let g = self.active;
        if let Some(t) = self.groups[g].current_mut() {
            t.live = on;
        }
        if !on && self.place == Place::Preview {
            self.focus_editor();
        }
        self.touch_all();
    }

    /// Called whenever a text, a tab or the theme may have changed.
    pub fn update_previews(&mut self) {
        let live = self.pane_file(0).is_some();
        self.model().set_show_preview(live);
        for p in 0..self.panes.len() {
            let Some(file) = self.pane_file(p) else {
                if self.panes[p].file.take().is_some() {
                    self.panes[p].page.set_blocks(vec![]);
                }
                continue;
            };
            let revision = file.borrow().doc.borrow().revision();
            let pane = &mut self.panes[p];
            let new = pane.file.as_ref().is_none_or(|f| !Rc::ptr_eq(f, &file));
            if new {
                pane.file = Some(file);
                self.fill_pane(p);
                self.panes[p].page.scroll_to(0.0);
                if p == 0 {
                    self.follow_text();
                }
            } else if pane.revision != revision && !pane.refresh.running() {
                // Typing goes on: the page follows when it pauses.
                let long = file.borrow().doc.borrow().buffer().len() > 200_000;
                pane.refresh.start(TimerMode::SingleShot, Duration::from_millis(if long { 400 } else { 120 }), move || with(move |a| a.fill_pane(p)));
            }
        }
    }

    pub fn refill_pane(&mut self, p: usize) {
        if self.panes[p].file.is_some() {
            self.fill_pane(p);
        }
    }
    fn fill_pane(&mut self, p: usize) {
        let Some(file) = self.panes[p].file.clone() else { return };
        let (blocks, revision, folder, name) = {
            let f = file.borrow();
            let d = f.doc.borrow();
            let name = f.name();
            let folder = f.path.as_ref().and_then(|p| p.parent().map(|p| p.to_owned()));
            (contents(&f, &name), d.revision(), folder, name)
        };
        let pane = &mut self.panes[p];
        pane.revision = revision;
        pane.page.set_folder(folder);
        pane.page.set_blocks(blocks);
        if p == 0 {
            self.model().set_preview_title(name.as_str().into());
        }
        self.pane_changed(p);
    }

    /// Paints a pane at a size in pixels: the picture and how it scrolls.
    pub fn draw_pane(&mut self, p: usize, w: u32, h: u32) -> (slint::Image, Scroller) {
        let k = self.scale();
        let zoom = self.settings.preview_zoom as f32;
        let pane = &mut self.panes[p];
        pane.dirty = false;
        pane.page.resize(w, h, k * zoom);
        let more = pane.page.work(Duration::from_millis(12));
        let picture = App::picture(w, h, |c| pane.page.paint(c));
        let (total, scroll) = (pane.page.content_height(), pane.page.scroll());
        if more && !pane.work.running() {
            pane.work.start(TimerMode::SingleShot, Duration::from_millis(1), move || with(move |a| a.pane_changed(p)));
        }
        (picture, Scroller { total: (total / k as f64) as f32, page: h as f32 / k, value: (scroll / k as f64) as f32 })
    }
    pub fn paint_preview(&mut self) {
        let k = self.scale();
        let s = self.panes[0].size;
        let (w, h) = ((s.0 * k).round() as u32, (s.1 * k).round() as u32);
        if w < 20 || h < 20 || !self.model().get_show_preview() {
            return;
        }
        let (picture, bar) = self.draw_pane(0, w, h);
        let m = self.model();
        m.set_preview_picture(picture);
        m.set_preview_vertical(bar);
    }

    // ---- Together with the text ----

    /// The page goes to the first line the text shows.
    pub fn follow_text(&mut self) {
        if !self.settings.preview_scroll_sync || self.panes[0].leads.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        let Some(t) = self.active_tab() else { return };
        if self.panes[0].file.as_ref().is_none_or(|f| !Rc::ptr_eq(f, &t.file)) || t.file.borrow().doc.borrow().language().id != "markdown" {
            return;
        }
        let line = t.view.top_fraction();
        self.panes[0].page.scroll_to_line(line);
        self.pane_changed(0);
    }

    // ---- Events ----

    pub fn preview_resized(&mut self, w: f32, h: f32) {
        self.panes[0].size = (w, h);
        self.pane_changed(0);
    }
    pub fn preview_wheel(&mut self, p: usize, dx: f32, dy: f32, m: KeyboardModifiers) {
        if m.control {
            return self.preview_zoom(if dy > 0.0 { 1 } else { -1 });
        }
        let k = self.scale();
        let (x, y) = self.mouse;
        let (dx, dy) = if m.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        self.panes[p].leads = Some(Instant::now());
        self.panes[p].page.scroll_by(x * k, y * k, -dx * k, -dy * k);
        self.pane_changed(p);
    }
    pub fn preview_scrolled(&mut self, p: usize, value: f32) {
        let k = self.scale() as f64;
        self.panes[p].leads = Some(Instant::now());
        self.panes[p].page.scroll_to(value as f64 * k);
        self.pane_changed(p);
    }
    pub fn preview_zoom(&mut self, by: i32) {
        const STEPS: [f64; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
        let now = self.settings.preview_zoom;
        self.settings.preview_zoom = match by {
            0 => 1.0,
            1 => STEPS.iter().copied().find(|s| *s > now + 0.01).unwrap_or(3.0),
            _ => STEPS.iter().rev().copied().find(|s| *s < now - 0.01).unwrap_or(0.5),
        };
        self.say(format!("Preview zoom: {:.0} %", self.settings.preview_zoom * 100.0));
        for p in 0..self.panes.len() {
            self.pane_changed(p);
        }
        self.save_settings_soon();
    }

    /// Whether the pointer should be a hand after this.
    pub fn preview_pointer(&mut self, p: usize, place: Place, kind: i32, button: i32, x: f32, y: f32) -> bool {
        let k = self.scale();
        let (px, py) = (x * k, y * k);
        self.mouse = (x, y);
        match (kind, button) {
            (0, 0) => {
                self.close_menu();
                if let Some(a) = self.panes[p].page.action_at(px, py) {
                    self.preview_action(p, a);
                    return true;
                }
                let clicks = (self.count_click(x, y) - 1) % 3 + 1;
                self.panes[p].page.press(px, py, clicks);
                if clicks == 2 && p == 0 {
                    self.go_to_source(py);
                }
                self.drag_at(place, x, y);
            }
            (2, _) => {
                if self.drag.is_none_or(|d| d.0 != place) {
                    return self.panes[p].page.action_at(px, py).is_some();
                }
                self.drag = Some((place, x, y));
                self.panes[p].page.drag(px, py);
            }
            (1, 0) => {
                self.panes[p].page.release();
                self.drag_end();
            }
            _ => return false,
        }
        self.pane_changed(p);
        false
    }
    /// The pointer is held outside: the page goes on moving.
    pub fn preview_drag(&mut self, p: usize, x: f32, y: f32) {
        let k = self.scale();
        let height = if p == 0 { self.panes[0].size.1 } else { self.groups[p - 1].size.1 };
        if (y < 0.0 || y > height) && self.panes[p].page.drag(x * k, y * k) {
            self.pane_changed(p);
        }
    }
    fn preview_action(&mut self, p: usize, a: Action) {
        match a {
            Action::Fold(id) => self.panes[p].page.fold(id),
            Action::Copy(t) => {
                self.copy_text(t);
                self.say("Copied.");
            }
            Action::Link(url) => self.follow_link(p, &url),
        }
        self.pane_changed(p);
    }
    /// A page or a mail address opens in the program of the system for it, once the user agrees.
    pub fn ask_open_address(&mut self, url: &str) {
        let u = url.to_owned();
        self.confirm("Open this link outside Euklid Editor?", url, &["Open", "Cancel"], move |a, i| {
            if i == Some(0) {
                if let Err(e) = open::that_detached(&u) {
                    a.tell("The link could not be opened", &e.to_string());
                }
            }
        });
    }
    fn follow_link(&mut self, p: usize, url: &str) {
        if url.starts_with('#') {
            if !self.panes[p].page.go_to_anchor(url) {
                self.say(format!("There is no {url} in this document."));
            }
            return;
        }
        let web = url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:");
        if web {
            return self.ask_open_address(url);
        }
        if url.contains("://") {
            return self.say("Links of this kind are not opened.");
        }
        let (path, anchor) = url.split_once('#').map_or((url, None), |(p, a)| (p, Some(a.to_owned())));
        let folder = self.panes[p].file.as_ref().and_then(|f| f.borrow().path.as_ref()?.parent().map(|p| p.to_owned()));
        let path = PathBuf::from(euklid_core::terminal::links::percent_decode(path));
        let path = if path.is_absolute() { path } else { folder.unwrap_or_default().join(path) };
        if !path.is_file() {
            return self.say(format!("{} was not found.", path.display()));
        }
        self.open_file(&path, None);
        if let Some(a) = anchor {
            self.update_previews();
            if let Some(p) = self.pane_in_use() {
                self.panes[p].page.go_to_anchor(&a);
            }
        }
    }
    /// The text goes to the line that was double-clicked.
    fn go_to_source(&mut self, y: f32) {
        let Some(line) = self.panes[0].page.line_at(y) else { return };
        self.panes[0].leads = Some(Instant::now());
        let g = self.active;
        if let Some(t) = self.groups[g].current_mut() {
            t.view.go_to(line, 0);
            self.edited(g);
        }
    }

    pub fn preview_key(&mut self, p: usize, name: &str) -> bool {
        if name == "Esc" && self.model().get_find_group() >= 0 {
            self.close_find();
            return true;
        }
        let k = self.scale();
        let height = if p == 0 { self.panes[0].size.1 } else { self.groups[p - 1].size.1 };
        let screen = (height * k - 40.0 * k) as f64;
        let line = 40.0 * k as f64;
        let page = &mut self.panes[p].page;
        let now = page.scroll();
        match name {
            "Down" => page.scroll_to(now + line),
            "Up" => page.scroll_to(now - line),
            "PageDown" | "Space" => page.scroll_to(now + screen),
            "PageUp" | "Shift+Space" => page.scroll_to(now - screen),
            "Home" | "Ctrl+Home" => page.scroll_to(0.0),
            "End" | "Ctrl+End" => page.scroll_to(f64::MAX),
            "Esc" => page.clear_selection(),
            _ => return false,
        }
        self.panes[p].leads = Some(Instant::now());
        self.pane_changed(p);
        true
    }
}
