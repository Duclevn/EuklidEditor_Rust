//! Documents drawn: beside the text (Live preview) or in its place (Read mode, pictures, PDF).
//! Pane 0 stands beside the text; pane 1 and 2 are in the first and second editor group.
use crate::app::{with, App, Place};
use crate::board::Board;
use crate::documents::{FileRef, OpenFile};
use crate::commands::Item;
use crate::theme::Theme;
use crate::{Scroller, StageInfo};
use euklid_preview::draw::DiagramColors;
use euklid_core::line_commands::TextView;
use euklid_core::preview_links;
use euklid_core::find::Finder;
use euklid_preview::flow::{Align, Block, Kind, Rich};
use euklid_preview::format::{self, Format};
use euklid_preview::pdf::{self, view::PdfView};
use euklid_preview::stage::{Source, Stage};
use euklid_preview::viewer::{Back, Colors, Pointer, Viewer, Wake};
use euklid_preview::{html, markdown, structured, Action, Look, Page};
use slint::private_unstable_api::re_exports::KeyboardModifiers;
use slint::{Timer, TimerMode};
use std::rc::Rc;
use std::sync::Arc;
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

/// What a pane shows of one file.
struct Sight {
    file: Option<FileRef>,
    /// The revision of its text that is shown.
    revision: u64,
    page: Page,
    pdf: Option<PdfView>,
    stage: Option<Stage>,
}
/// How many files a pane keeps ready after another one took their place.
const KEPT: usize = 4;

pub struct Pane {
    index: usize,
    now: Sight,
    /// The last ones shown, the newest last, so that going back to a tab takes no time and finds its place.
    kept: Vec<Sight>,
    size: (f32, f32),
    board: Board,
    pub dirty: bool,
    /// What the status bar tells of a file that is no text.
    pub facts: String,
    refresh: Timer,
    work: Timer,
    /// The pane scrolls the text, not the other way round, until this moment.
    leads: Option<Instant>,
}

fn viewer_colors(t: &Theme) -> Colors {
    let c = |p: &str| t.document(p);
    Colors {
        surface: c("preview.background"),
        foreground: c("preview.foreground"),
        accent: c("preview.accent"),
        error: c("preview.errorForeground"),
        light: c("preview.artboardLight"),
        dark: c("preview.artboardDark"),
        checker: (c("preview.checkerboardLight"), c("preview.checkerboardDark")),
    }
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
        api_paper: c("preview.openApiPaperBackground"),
        api_border: c("preview.openApiPaperBorder"),
        selection: c("preview.selectedBackground").mix(c("preview.accent"), 0.18),
        error: c("preview.errorForeground"),
        alert_note: c("preview.link"),
        alert_good: c("preview.admonitionSuccess"),
        alert_careful: c("preview.admonitionWarning"),
        alert_danger: c("preview.admonitionDanger"),
        syntax: code.syntax,
        diagram: DiagramColors {
            background: c("preview.background"),
            text: c("preview.mermaid.text"),
            fill: c("preview.mermaid.nodeFill"),
            stroke: c("preview.mermaid.nodeStroke"),
            accent: c("preview.mermaid.primaryStroke"),
            line: c("preview.mermaid.line"),
        },
    }
}

/// What a reader makes of a document. A mistake in the reader costs the preview, not the window with the text in it.
pub fn blocks(f: Format, text: &str) -> Vec<Block> {
    std::panic::catch_unwind(|| read(f, text)).unwrap_or_else(|_| {
        let source = Kind::Code { language: String::new(), text: text.chars().take(64 << 10).collect() };
        vec![Block::new(Kind::Problem("This document could not be shown. This is its text.".into())), Block::new(source)]
    })
}
fn read(f: Format, text: &str) -> Vec<Block> {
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

/// What to show of a file.
enum Contents {
    Blocks(Vec<Block>),
    Pdf(Arc<Vec<u8>>),
    Stage(Source),
}
fn contents(f: &OpenFile) -> Contents {
    let problem = |t: String| Contents::Blocks(vec![Block::new(Kind::Problem(t))]);
    let d = f.doc.borrow();
    let Some(format) = format_of(f) else {
        let label = d.language().label;
        return Contents::Blocks(vec![Block::new(Kind::Paragraph(Rich::plain(&format!("Nothing to preview for {label}")), Align::Center))]);
    };
    if let Some(b) = &f.binary {
        return match format {
            _ if b.len() > 64 << 20 => problem("No preview: the file is larger than 64 MiB.".into()),
            Format::Pdf => Contents::Pdf(b.clone()),
            _ => Contents::Stage(Source::Picture(b.clone())),
        };
    }
    if d.buffer().len() > limit(format) {
        return problem(format!("No preview for {}: it is larger than {} MiB.", f.name(), limit(format) >> 20));
    }
    let text = d.text();
    match format {
        Format::Svg => Contents::Stage(Source::Drawing(text)),
        _ => Contents::Blocks(blocks(format, &text)),
    }
}

impl Sight {
    fn new(theme: &Theme, index: usize) -> Self {
        let wake = Self::wake(index);
        Self { file: None, revision: 0, page: Page::new(page_theme(theme), move || wake()), pdf: None, stage: None }
    }
    /// Another thread has something ready for the pane.
    fn wake(index: usize) -> Wake {
        Arc::new(move || {
            let _ = slint::invoke_from_event_loop(move || {
                with(move |a| a.pane_changed(index));
            });
        })
    }
    fn is(&self, f: &FileRef) -> bool {
        self.file.as_ref().is_some_and(|o| Rc::ptr_eq(o, f))
    }
    fn seen(&self) -> Option<&dyn Viewer> {
        match (&self.pdf, &self.stage) {
            (Some(v), _) => Some(v),
            (_, Some(v)) => Some(v),
            _ => None,
        }
    }
    fn viewer(&mut self) -> Option<&mut dyn Viewer> {
        match (&mut self.pdf, &mut self.stage) {
            (Some(v), _) => Some(v),
            (_, Some(v)) => Some(v),
            _ => None,
        }
    }
}

impl Pane {
    pub fn new(theme: &Theme, index: usize) -> Self {
        Self {
            index,
            now: Sight::new(theme, index),
            kept: vec![],
            size: (0.0, 0.0),
            board: Board::default(),
            dirty: true,
            facts: String::new(),
            refresh: Timer::default(),
            work: Timer::default(),
            leads: None,
        }
    }
    pub fn set_theme(&mut self, t: &Theme) {
        self.kept.clear();
        self.now.page.set_theme(page_theme(t));
        if let Some(v) = self.now.viewer() {
            v.set_colors(viewer_colors(t));
        }
        if self.now.stage.is_some() {
            // Drawings are made in the colours of the theme.
            self.now.revision = u64::MAX;
        }
        self.dirty = true;
    }
    /// Turns to another file, or to none. True when it is shown for the first time.
    fn turn_to(&mut self, file: Option<FileRef>, theme: &Theme, open: impl Fn(&FileRef) -> bool) -> bool {
        self.kept.retain(|s| s.file.as_ref().is_some_and(&open));
        let old = match file.as_ref().and_then(|f| self.kept.iter().position(|s| s.is(f))) {
            Some(i) => {
                let next = self.kept.remove(i);
                std::mem::replace(&mut self.now, next)
            }
            None => std::mem::replace(&mut self.now, Sight::new(theme, self.index)),
        };
        if let Some(f) = &old.file {
            if open(f) {
                self.kept.push(old);
                if self.kept.len() > KEPT {
                    self.kept.remove(0);
                }
            }
        }
        let new = self.now.file.is_none();
        self.now.file = file;
        new
    }

    // What follows is the same for a page of text and the other views.

    pub fn selected_text(&self) -> Option<String> {
        match self.now.seen() {
            Some(v) => v.selected_text(),
            None => self.now.page.selected_text(),
        }
    }
    pub fn select_all(&mut self) {
        match self.now.viewer() {
            Some(v) => v.select_all(),
            None => self.now.page.select_all(),
        }
    }
    pub fn has_text(&self) -> bool {
        self.now.seen().is_none_or(|v| v.has_text())
    }
    pub fn find(&mut self, f: Option<&Finder>) {
        match self.now.viewer() {
            Some(v) => v.find(f),
            None => {
                self.now.page.find(f);
                self.now.page.show_found();
            }
        }
    }
    pub fn find_step(&mut self, forward: bool) {
        match self.now.viewer() {
            Some(v) => v.find_step(forward),
            None => {
                self.now.page.find_step(forward);
            }
        }
    }
    /// The current match, from 0, and how many there are.
    pub fn found(&self) -> (usize, usize) {
        match self.now.seen() {
            Some(v) => v.found(),
            None => (self.now.page.found_at(), self.now.page.found_count()),
        }
    }
    pub fn stage(&self) -> StageInfo {
        match self.now.stage.as_ref().and_then(|s| s.stage()) {
            Some((scale, fits, back)) => StageInfo { shown: true, scale: if scale > 0.0 { slint::format!("{:.0} %", scale * 100.0) } else { "".into() }, fits, actual: (scale - 1.0).abs() < 0.001, back: back as i32, contents: false },
            None => StageInfo { contents: self.now.pdf.is_none() && self.now.stage.is_none() && self.now.page.look() == Look::Reader && !self.now.page.headings().is_empty(), ..Default::default() },
        }
    }
}

impl App {
    /// Whether the group shows its current file drawn, not as text.
    pub fn reads(&self, g: usize) -> bool {
        let Some(t) = self.groups.get(g).and_then(|g| g.current()) else { return false };
        let f = t.file.borrow();
        f.binary.is_some() || f.help || ((self.settings.read_mode || self.only()) && !t.as_text && f.path.is_some() && format_of(&f).is_some())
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
            0 if self.only() => None,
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
        if on {
            let m = self.model();
            m.set_side_asked(false);
            m.set_terminal_asked(false);
            self.leave_maximized();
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
            let file = self.pane_file(p);
            let same = match &file {
                Some(f) => self.panes[p].now.is(f),
                None => self.panes[p].now.file.is_none(),
            };
            if !same {
                let looked_in = self.found_pane() == Some(p);
                if looked_in {
                    self.panes[p].find(None);
                }
                let tabs: Vec<FileRef> = self.groups.iter().flat_map(|g| &g.tabs).map(|t| t.file.clone()).collect();
                let new = self.panes[p].turn_to(file.clone(), &self.theme, |f| tabs.iter().any(|t| Rc::ptr_eq(t, f)));
                self.pane_changed(p);
                let Some(file) = file else { continue };
                if new || self.panes[p].now.revision != file.borrow().doc.borrow().revision() {
                    self.fill_pane(p);
                }
                if p == 0 {
                    self.model().set_preview_title(file.borrow().name().as_str().into());
                    self.follow_text();
                }
                if looked_in {
                    self.find_again(false);
                }
                continue;
            }
            let Some(file) = file else { continue };
            let pane = &mut self.panes[p];
            if pane.now.revision != file.borrow().doc.borrow().revision() && !pane.refresh.running() {
                // Typing goes on: the page follows when it pauses.
                let long = file.borrow().doc.borrow().buffer().len() > 200_000;
                pane.refresh.start(TimerMode::SingleShot, Duration::from_millis(if long { 400 } else { 120 }), move || with(move |a| a.fill_pane(p)));
            }
        }
    }

    pub fn contents_toggle(&mut self, p: usize) {
        let m = self.model();
        if m.get_contents_pane() == p as i32 {
            return m.set_contents_pane(-1);
        }
        let rows: Vec<_> = self.panes[p].now.page.headings().into_iter().map(|(level, text, _)| crate::ContentsRow { text: text.into(), level: level as i32 }).collect();
        m.set_contents_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
        m.set_contents_pane(p as i32);
    }
    pub fn contents_pick(&mut self, i: usize) {
        let p = self.model().get_contents_pane();
        let Some(pane) = usize::try_from(p).ok().and_then(|p| self.panes.get_mut(p)) else { return };
        if let Some((_, _, id)) = pane.now.page.headings().into_iter().nth(i) {
            pane.now.page.go_to_anchor(&id);
        }
        self.pane_changed(p as usize);
    }
    pub fn refill_pane(&mut self, p: usize) {
        if self.panes[p].now.file.is_some() {
            self.fill_pane(p);
        }
    }
    fn fill_pane(&mut self, p: usize) {
        let Some(file) = self.panes[p].now.file.clone() else { return };
        let (what, revision, format, folder) = {
            let f = file.borrow();
            let revision = f.doc.borrow().revision();
            (contents(&f), revision, format_of(&f), f.path.as_ref().and_then(|p| p.parent().map(|p| p.to_owned())))
        };
        let colors = viewer_colors(&self.theme);
        let now = &mut self.panes[p].now;
        now.revision = revision;
        let what = match what {
            Contents::Pdf(bytes) => match pdf::Document::open(bytes) {
                Ok(d) => {
                    let mut v = PdfView::new(d, colors.clone(), Sight::wake(p));
                    if let Some(old) = &now.pdf {
                        v.stand_as(old);
                    }
                    now.pdf = Some(v);
                    None
                }
                Err(e) => {
                    now.pdf = None;
                    Some(Contents::Blocks(vec![Block::new(Kind::Problem(e))]))
                }
            },
            w => Some(w),
        };
        match what {
            Some(Contents::Stage(source)) => now.stage.get_or_insert_with(|| Stage::new(colors, Sight::wake(p))).show(source),
            Some(Contents::Blocks(b)) => {
                now.stage = None;
                now.page.set_folder(folder);
                now.page.set_look(match format {
                    Some(Format::Markdown) if euklid_preview::flow::draws(&b) => Look::Reader,
                    Some(Format::Markdown) => Look::Plain,
                    _ => Look::Page,
                });
                now.page.set_blocks(b);
            }
            _ => {}
        }
        self.pane_changed(p);
    }

    /// Paints a pane at a size in pixels: the picture and how it scrolls, down and across.
    pub fn draw_pane(&mut self, p: usize, w: u32, h: u32) -> (slint::ModelRc<crate::Strip>, Scroller, Scroller) {
        let k = self.scale();
        let zoom = self.page_zoom() as f32;
        let pane = &mut self.panes[p];
        pane.dirty = false;
        let mut news = false;
        let repaint = move || with(move |a| a.pane_changed(p));
        let result = if let Some(v) = pane.now.viewer() {
            v.resize(w, h, k, zoom);
            let strips = pane.board.paint_all(w, h, |c| v.paint(c));
            let facts = v.facts();
            news = pane.facts != facts;
            pane.facts = facts;
            let (e, again) = (v.extent(), v.again());
            if let Some(d) = again {
                pane.work.start(TimerMode::SingleShot, d, repaint);
            }
            let bar = |total: f64, room: u32, at: f64| Scroller { total: (total / k as f64) as f32, page: room as f32 / k, value: (at / k as f64) as f32 };
            (strips, bar(e.height, h, e.y), bar(e.width, w, e.x))
        } else {
            let page = &mut pane.now.page;
            page.resize(w, h, k * zoom);
            let more = page.work(Duration::from_millis(12));
            let strips = pane.board.paint(w, h, page.scroll(), |c| page.paint(c));
            if more && !pane.work.running() {
                pane.work.start(TimerMode::SingleShot, Duration::from_millis(1), repaint);
            }
            (strips, Scroller { total: (page.content_height() / k as f64) as f32, page: h as f32 / k, value: (page.scroll() / k as f64) as f32 }, Scroller::default())
        };
        if news {
            self.touch_chrome();
        }
        if self.found_pane() == Some(p) {
            // More may have been found meanwhile.
            self.show_pane_matches(p);
        }
        result
    }
    pub fn paint_preview(&mut self) {
        let k = self.scale();
        let s = self.panes[0].size;
        let (w, h) = ((s.0 * k).round() as u32, (s.1 * k).round() as u32);
        if w < 20 || h < 20 || !self.model().get_show_preview() {
            return;
        }
        let (strips, bar, across) = self.draw_pane(0, w, h);
        let stage = self.panes[0].stage();
        let m = self.model();
        m.set_preview_stage(stage);
        m.set_preview_horizontal(across);
        m.set_preview_strips(strips);
        m.set_preview_vertical(bar);
    }

    // ---- Together with the text ----

    /// The page goes to the first line the text shows.
    pub fn follow_text(&mut self) {
        if !self.settings.preview_scroll_sync || self.panes[0].leads.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        let Some(t) = self.active_tab() else { return };
        if !self.panes[0].now.is(&t.file) || t.file.borrow().doc.borrow().language().id != "markdown" {
            return;
        }
        let line = t.view.top_fraction();
        self.panes[0].now.page.scroll_to_line(line);
        self.pane_changed(0);
    }

    // ---- Events ----

    pub fn preview_resized(&mut self, w: f32, h: f32) {
        self.panes[0].size = (w, h);
        self.pane_changed(0);
    }
    pub fn preview_wheel(&mut self, p: usize, dx: f32, dy: f32, m: KeyboardModifiers) {
        let k = self.scale();
        let (x, y) = self.mouse;
        if m.control {
            if let Some(v) = self.panes[p].now.viewer() {
                v.zoom((dy / 120.0).clamp(-3.0, 3.0), x * k, y * k);
                return self.pane_changed(p);
            }
            return self.preview_zoom(p, if dy > 0.0 { 1 } else { -1 });
        }
        let (dx, dy) = if m.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        self.panes[p].leads = Some(Instant::now());
        match self.panes[p].now.viewer() {
            Some(v) => {
                let e = v.extent();
                v.scroll_to(e.x - (dx * k) as f64, e.y - (dy * k) as f64);
            }
            None => self.panes[p].now.page.scroll_by(x * k, y * k, -dx * k, -dy * k),
        }
        self.pane_changed(p);
    }
    pub fn preview_scrolled(&mut self, p: usize, across: bool, value: f32) {
        let k = self.scale() as f64;
        self.panes[p].leads = Some(Instant::now());
        let to = value as f64 * k;
        match self.panes[p].now.viewer() {
            Some(v) => {
                let e = v.extent();
                if across { v.scroll_to(to, e.y) } else { v.scroll_to(e.x, to) }
            }
            None => self.panes[p].now.page.scroll_to(to),
        }
        self.pane_changed(p);
    }
    /// The buttons over a picture: 0 fits it, 1 shows it at its size, 2 and 3 zoom out and in, 4 to 6 choose the background.
    pub fn stage_action(&mut self, p: usize, what: i32) {
        let Some(s) = self.panes[p].now.stage.as_mut() else { return };
        match what {
            0 => s.zoom_reset(),
            1 => s.actual_size(),
            2 => s.zoom_step(false),
            3 => s.zoom_step(true),
            4 => s.set_back(Back::Light),
            5 => s.set_back(Back::Dark),
            _ => s.set_back(Back::Grid),
        }
        self.pane_changed(p);
    }
    pub fn preview_zoom(&mut self, p: usize, by: i32) {
        if let Some(v) = self.panes[p].now.viewer() {
            match by {
                0 => v.zoom_reset(),
                _ => v.zoom_step(by > 0),
            }
            return self.pane_changed(p);
        }
        self.step_page_zoom(by);
    }
    /// Document Only keeps a zoom of its own, for its page and its text.
    pub fn page_zoom(&self) -> f64 {
        if self.only() { self.settings.view_zoom } else { self.settings.preview_zoom }
    }
    pub fn step_page_zoom(&mut self, by: i32) {
        const STEPS: [f64; 12] = [0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
        let now = self.page_zoom();
        let zoom = match by {
            0 => 1.0,
            1 => STEPS.iter().copied().find(|s| *s > now + 0.01).unwrap_or(3.0),
            _ => STEPS.iter().rev().copied().find(|s| *s < now - 0.01).unwrap_or(0.5),
        };
        if self.only() {
            self.settings.view_zoom = zoom;
        } else {
            self.settings.preview_zoom = zoom;
            self.say(format!("Preview zoom: {:.0} %", zoom * 100.0));
        }
        self.touch_chrome();
        for p in 0..self.panes.len() {
            self.pane_changed(p);
        }
        self.save_settings_soon();
    }

    /// Returns how the pointer looks after this.
    pub fn preview_pointer(&mut self, p: usize, place: Place, kind: i32, button: i32, x: f32, y: f32) -> i32 {
        let k = self.scale();
        let (px, py) = (x * k, y * k);
        self.mouse = (x, y);
        let held = self.drag.is_some_and(|d| d.0 == place);
        match (kind, button) {
            (0, 0) => {
                self.close_menu();
                let clicks = (self.count_click(x, y) - 1) % 3 + 1;
                let now = &mut self.panes[p].now;
                match now.viewer() {
                    Some(v) => v.press(px, py, clicks),
                    None => {
                        if let Some(a) = now.page.action_at(px, py) {
                            self.preview_action(p, a);
                            return Pointer::Hand as i32;
                        }
                        now.page.press(px, py, clicks);
                        if clicks == 2 && p == 0 {
                            self.go_to_source(py);
                        }
                    }
                }
                self.drag_at(place, x, y);
                self.pane_changed(p);
            }
            (0, 2) => {
                self.close_menu();
                self.pane_menu(p);
            }
            (2, _) if held => {
                self.drag = Some((place, x, y));
                self.drag_pane(p, px, py);
            }
            (1, 0) => {
                let now = &mut self.panes[p].now;
                let action = match now.viewer() {
                    Some(v) => v.release(px, py),
                    None => {
                        now.page.release();
                        None
                    }
                };
                self.drag_end();
                if let Some(a) = action {
                    self.preview_action(p, a);
                }
                self.pane_changed(p);
            }
            _ => {}
        }
        let now = &mut self.panes[p].now;
        if let Some(v) = now.viewer() {
            return v.pointer(px, py) as i32;
        }
        let pointer = match () {
            _ if now.page.action_at(px, py).is_some() => Pointer::Hand,
            _ if now.page.is_text(px, py) => Pointer::Text,
            _ => Pointer::Arrow,
        };
        pointer as i32
    }
    fn drag_pane(&mut self, p: usize, px: f32, py: f32) {
        let now = &mut self.panes[p].now;
        match now.viewer() {
            Some(v) => v.drag(px, py),
            None => {
                now.page.drag(px, py);
            }
        }
        self.pane_changed(p);
    }
    /// The pointer is held outside: the page goes on moving.
    pub fn preview_drag(&mut self, p: usize, x: f32, y: f32) {
        let k = self.scale();
        let height = if p == 0 { self.panes[0].size.1 } else { self.groups[p - 1].size.1 };
        if (y < 0.0 || y > height) && self.panes[p].now.stage.is_none() {
            self.drag_pane(p, x * k, y * k);
        }
    }
    /// What the menu over a page offers besides commands.
    pub fn preview_item(&mut self, what: &str) {
        let Some(p) = self.pane_in_use() else { return };
        match (what, self.tree_place.take()) {
            ("expandAll" | "collapseAll", _) => {
                self.panes[p].now.page.fold_all(what == "expandAll");
                self.pane_changed(p);
            }
            ("copyPath", Some((_, path))) => {
                self.say(format!("Copied {path}"));
                self.copy_text(path);
            }
            ("copyValue", Some((p, path))) => {
                let text = self.panes[p].now.file.as_ref().map(|f| f.borrow().doc.borrow().text());
                if let Some(v) = text.and_then(|t| structured::value_at(&t, &path)) {
                    self.copy_text(v);
                    self.say(format!("Copied the value of {path}"));
                }
            }
            _ => {}
        }
    }
    /// The lines of a Markdown text that are selected or in view on its page. Nothing while the page shows an older text.
    pub fn page_lines(&self) -> Option<(usize, usize, bool)> {
        let pane = &self.panes[self.pane_in_use()?];
        let now = &pane.now;
        let f = self.active_tab()?.file.clone();
        let f = f.borrow();
        let d = f.doc.borrow();
        let shows = now.file.as_ref().is_some_and(|o| o.borrow().id == f.id) && now.revision == d.revision();
        if !shows || self.only() || f.binary.is_some() || d.raw() || format_of(&f) != Some(Format::Markdown) {
            return None;
        }
        let (first, last, selected) = now.page.source_lines()?;
        let b = d.buffer();
        let mut last = last.min(b.line_count() - 1);
        while last > first && b.line_text(last).trim().is_empty() {
            last -= 1;
        }
        (first <= last).then_some((first, last, selected))
    }
    fn pane_menu(&mut self, p: usize) {
        let pane = &self.panes[p];
        let chosen = pane.selected_text().is_some();
        let has_text = pane.has_text();
        let mut items = vec![];
        if has_text {
            items.push(if chosen { Item::Command("edit.copy".into()) } else { Item::Disabled("Copy".into()) });
            items.extend(["edit.selectAll", "edit.find"].map(|c| Item::Command(c.into())));
            items.push(Item::Line);
        }
        let text_item = |id: &str, text: &str| Item::Text { id: id.into(), text: text.into(), checked: false };
        if self.panes[p].now.seen().is_none() {
            let page = &self.panes[p].now.page;
            self.tree_place = page.anchor_at(self.mouse.1 * self.scale()).filter(|a| a.starts_with('$')).map(|a| (p, a.to_owned()));
            if self.tree_place.is_some() {
                items.extend([text_item("preview.copyValue", "Copy Value"), text_item("preview.copyPath", "Copy Path"), Item::Line]);
            }
            if page.has_folds() {
                items.extend([text_item("preview.expandAll", "Expand All"), text_item("preview.collapseAll", "Collapse All"), Item::Line]);
            }
        }
        items.extend(["view.zoomIn", "view.zoomOut", "view.zoomReset"].map(|c| Item::Command(c.into())));
        if self.can_export() {
            items.extend([Item::Line, Item::Command("file.exportPdf".into())]);
        }
        if let Some((_, _, selected)) = self.page_lines() {
            items.extend(self.agent_items(if selected { "chosen" } else { "shown" }));
        }
        let (x, y) = self.mouse;
        let (dx, dy) = self.surface_origin();
        self.open_menu(items, x + dx, y + dy);
    }
    fn preview_action(&mut self, p: usize, a: Action) {
        match a {
            Action::Fold(id) => self.panes[p].now.page.fold(id),
            Action::Copy(t) => {
                self.copy_text(t);
                self.say("Copied.");
            }
            Action::Link(url) => self.follow_link(p, &url),
        }
        self.pane_changed(p);
    }
    /// A page opens in the browser of the system, once the user agrees.
    pub fn ask_open_address(&mut self, url: &str) {
        let Some(u) = preview_links::external_url(url) else { return self.say("Links of this kind are not opened.") };
        self.confirm_first("Open External Link", &preview_links::confirmation(&u), &["Open", "Cancel"], move |a, i| {
            if i == Some(0) {
                if let Err(e) = open::that_detached(u.as_str()) {
                    a.tell("The link could not be opened", &e.to_string());
                }
            }
        });
    }
    fn follow_link(&mut self, p: usize, url: &str) {
        if url.starts_with('#') {
            if !self.panes[p].now.page.go_to_anchor(url) {
                self.say(format!("There is no {url} in this document."));
            }
            return;
        }
        if preview_links::has_scheme(url) {
            return self.ask_open_address(url);
        }
        let anchor = url.split_once('#').map(|(_, a)| a.to_owned());
        let folder = self.panes[p].now.file.as_ref().and_then(|f| f.borrow().path.as_ref()?.parent().map(|p| p.to_owned()));
        // Only what lies below the document's own folder, and nothing through a link.
        let Some(path) = folder.and_then(|f| preview_links::local_file(&f, url)) else {
            return self.say(format!("{} is no file below the folder of this document.", url.split('#').next().unwrap_or("")));
        };
        self.open_file(&path, None);
        if let Some(a) = anchor {
            self.update_previews();
            if let Some(p) = self.pane_in_use() {
                self.panes[p].now.page.go_to_anchor(&a);
            }
        }
    }
    /// The text goes to the line that was double-clicked.
    fn go_to_source(&mut self, y: f32) {
        let Some(line) = self.panes[0].now.page.line_at(y) else { return };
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
        if name == "Esc" && self.only() && self.panes[p].selected_text().is_none() {
            self.run("view.toggleViewOnly");
            return true;
        }
        let k = self.scale();
        let height = if p == 0 { self.panes[0].size.1 } else { self.groups[p - 1].size.1 };
        let screen = (height * k - 40.0 * k) as f64;
        let line = 40.0 * k as f64;
        let now = &mut self.panes[p].now;
        let (x, y) = match now.viewer() {
            Some(v) => (v.extent().x, v.extent().y),
            None => (0.0, now.page.scroll()),
        };
        let to = match name {
            "Down" => (x, y + line),
            "Up" => (x, y - line),
            "Left" => (x - line, y),
            "Right" => (x + line, y),
            "PageDown" | "Space" => (x, y + screen),
            "PageUp" | "Shift+Space" => (x, y - screen),
            "Home" | "Ctrl+Home" => (x, 0.0),
            "End" | "Ctrl+End" => (x, f64::MAX),
            "Esc" => {
                match now.viewer() {
                    Some(v) => {
                        v.clear_selection();
                    }
                    None => now.page.clear_selection(),
                }
                (x, y)
            }
            _ => return false,
        };
        match now.viewer() {
            Some(v) => v.scroll_to(to.0, to.1),
            None => now.page.scroll_to(to.1),
        }
        self.panes[p].leads = Some(Instant::now());
        self.pane_changed(p);
        true
    }
}
