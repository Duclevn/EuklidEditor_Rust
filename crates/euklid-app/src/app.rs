//! The window's state and what its events do to it.
use crate::board::Board;
use crate::commands::{self, Found, Item, KeyMap};
use crate::documents::Group;
use crate::explorer::Explorer;
use crate::keys::{self, Raw};
use crate::terminals::TermTab;
use crate::theme::Theme;
use crate::{Blink, MainWindow, MenuLevel, MenuRow, Model, StatusItem};
use euklid_core::navigation::History;
use euklid_core::settings::Settings;
use euklid_edit::EditorTheme;
use euklid_term::TermTheme;
use slint::private_unstable_api::re_exports::KeyEvent;
use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{Model as _, ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn install(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}
pub fn remove() -> Option<App> {
    APP.with(|a| a.borrow_mut().take())
}

fn a_fault() {
    log("a fault was caught");
    // Another turn of the loop, in case saying so is what fails.
    Timer::single_shot(Duration::ZERO, || with(|a| a.say("Something went wrong inside the editor. Your text is kept; crash.log in the settings folder names the place.")));
}

/// Runs one piece of work. A fault in it ends that piece and not the program: the texts are still there, and can be saved.
fn guarded<R>(app: &mut App, otherwise: R, f: impl FnOnce(&mut App) -> R) -> R {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(app))) {
        Ok(r) => r,
        Err(_) => {
            a_fault();
            otherwise
        }
    }
}

/// Runs `f` on the window's state; later, when the state is in use already (an event inside an event).
pub fn with(f: impl FnOnce(&mut App) + 'static) {
    let left = APP.with(|a| match a.try_borrow_mut() {
        Ok(mut a) => {
            if let Some(app) = a.as_mut() {
                guarded(app, (), f);
            }
            None
        }
        Err(_) => Some(f),
    });
    if let Some(f) = left {
        Timer::single_shot(Duration::ZERO, move || with(f));
    }
}
/// Like [`with`], for an answer that cannot wait.
pub fn ask<R>(otherwise: R, f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut a) => match a.as_mut() {
            Some(app) => guarded(app, otherwise, f),
            None => otherwise,
        },
        Err(_) => otherwise,
    })
}

/// Where the keys go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Editor(usize),
    Preview,
    Tree,
    Terminal,
    /// A side of Compare Files.
    Compare(usize),
    /// A line of text: the find bar, the search view, a dialog, the palette.
    Field(Field),
    /// None of them: the part that had the keys last is out of sight.
    Window,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Find { replace: bool },
    Search,
    Palette,
    Dialog,
    Settings,
}

type Answer = Box<dyn FnOnce(&mut App, Option<usize>, String)>;
type Picked = Box<dyn FnOnce(&mut App, Vec<PathBuf>)>;

pub struct Dialog {
    pub title: String,
    pub text: String,
    pub buttons: Vec<String>,
    pub input: Option<String>,
    pub warning: bool,
    /// Names and addresses under the text. A box that has some tells about the app and shows its icon.
    pub links: Vec<(String, String)>,
    pub answer: Answer,
    /// The button that Enter presses.
    pub default: usize,
}

#[derive(Clone)]
pub struct OpenMenu {
    title: Option<usize>,
    levels: Vec<Level>,
}
#[derive(Clone)]
struct Level {
    items: Vec<Item>,
    x: f32,
    y: f32,
    current: i32,
}

#[derive(Default)]
struct Clicks {
    at: Option<Instant>,
    place: (f32, f32),
    count: u32,
}

pub struct App {
    pub ui: MainWindow,
    pub settings: Settings,
    pub config: PathBuf,
    pub theme: Theme,
    pub editor_theme: Rc<EditorTheme>,
    pub term_theme: Rc<TermTheme>,
    pub keys: KeyMap,
    /// Ctrl, Alt and Shift as the window system has them.
    pub held: (bool, bool, bool),
    pub raw: Raw,
    chord: String,
    pub place: Place,
    /// What had the keys when the last one was pressed, fields included.
    pub heard: Place,
    pub groups: Vec<Group>,
    pub group_model: Rc<VecModel<crate::GroupInfo>>,
    pub active: usize,
    window_hears: bool,
    pub history: History,
    pub untitled: u32,
    /// Menus that have a title of their own in the bar.
    titles_shown: usize,
    /// The terminal whose name is typed now.
    pub renaming: Option<u64>,
    /// The window is under 700 px wide.
    compact: bool,
    pub closed: Vec<crate::documents::Closed>,
    pub terminals: Vec<TermTab>,
    pub terminal: usize,
    pub shells: crate::terminals::Shells,
    /// The menu beside the plus of the terminal, as it was opened.
    pub term_menu: Vec<euklid_core::terminal::profiles::Shell>,
    /// The size of the terminal's letters in this session, when it was changed with the keys or the wheel.
    pub term_font: Option<i64>,
    pub term_notice: Timer,
    pub agent_watch: Timer,
    pub term_size: (f32, f32),
    /// Another window has this profile: the tabs of this one are not remembered.
    pub beside: bool,
    pub profile: String,
    /// Starts that wait for the tabs of their files.
    pub waiting: Vec<crate::single::Waiting>,
    pub claude: crate::claude::Claude,
    pub watching: crate::watching::Watching,
    pub term_dirty: bool,
    /// Files dropped on the window a moment ago.
    dropped: Vec<PathBuf>,
    /// The mouse, as the window heard of it last.
    #[cfg_attr(windows, allow(dead_code))]
    pointer: Option<(f32, f32)>,
    /// The pane and the value of a tree that its menu is about.
    pub tree_place: Option<(String, String)>,
    /// The cell of the terminal whose link was looked for last.
    pub term_hover: Option<euklid_term::Point>,
    /// Where the mouse was over the terminal last.
    pub term_mouse: Option<(f32, f32)>,
    pub term_tabs: Rc<VecModel<crate::TabInfo>>,
    pub explorer: Explorer,
    pub menu: Option<OpenMenu>,
    /// What the settings window is about to change.
    pub draft: Option<crate::settings_window::Draft>,
    pub compare: Option<crate::comparing::Compare>,
    pub exporting: crate::exporting::Exporting,
    pub dialogs: Vec<Dialog>,
    /// Where the last dialog of the system ended.
    pub last_folder: Option<PathBuf>,
    picks: Option<Picked>,
    clipboard: Option<arboard::Clipboard>,
    /// The text of a rectangle copied from an editor.
    pub block: Option<String>,
    clicks: Clicks,
    pub drag: Option<(Place, f32, f32)>,
    /// Where the mouse last was in the preview.
    pub mouse: (f32, f32),
    drag_timer: Timer,
    pub chrome_dirty: bool,
    /// The settings were reset: the window keeps its place now, and the next start opens in the default one.
    pub bounds_reset: bool,
    scheduled: bool,
    blink: Timer,
    idle: Timer,
    message: Timer,
    pub message_text: String,
    save_later: Timer,
    pub focus_serial: i32,
    pub closing: bool,
    /// The line at the top of the text, for the preview beside it.
    followed: Option<f64>,
    pub icons: crate::icons::Icons,
    pub palette: Option<crate::palette::Palette>,
    pub panes: Vec<crate::previews::Pane>,
    pub search: crate::searching::Search,
    /// The last run's tabs are back, so this run's may be kept.
    pub restored: bool,
    /// The files of the open folder as Go to File found them last, and whether it looks for them now.
    /// Files opened from Go to File, the newest first.
    pub picked: Vec<PathBuf>,
    /// The scale and the width of the window that the menus' titles were made for.
    titled: (f32, u32),
    /// Where the terminal is painted.
    pub term_board: Board,
    pub listed: Option<(PathBuf, Vec<PathBuf>)>,
    pub listing: bool,
    /// The folder holds more files than are listed.
    pub listed_more: bool,
    /// What Go to Symbol says under its list.
    pub symbols_note: String,
    pub keep_later: Timer,
    /// A file that could not be read after a change is looked at once more.
    pub look_again: Timer,
    /// How often in a row unsaved work could not be kept.
    pub not_kept: u32,
    /// Counts the sessions that were written.
    pub kept: u64,
    /// Find in Selection.
    pub finding: crate::finding::Finding,
}

pub const MENU_ROW: f32 = 29.0;
/// The title of the menus that have no room in the bar.
const MORE: f32 = 28.0;

/// The commands whose place in a menu can carry a mark.
const IS_ON_OR_OFF: [&str; 13] = [
    "view.toggleExplorer", "view.toggleTerminal", "view.toggleViewOnly", "view.togglePreview", "view.toggleReading", "view.toggleWordWrap",
    "view.toggleWhitespace", "view.toggleLineEndings", "view.layoutSingle", "view.layoutTwoColumns", "edit.convertLineEndingsToCrlf",
    "edit.convertLineEndingsToLf", "edit.convertLineEndingsToCr",
];

impl App {
    pub fn new(ui: MainWindow, config: PathBuf) -> Self {
        let (settings, problem) = Settings::load(&config.join("settings.json"));
        let theme = Theme::load(&settings.theme_name);
        let editor_theme = Rc::new(theme.editor());
        let term_theme = Rc::new(theme.terminal(&settings.terminal_color_scheme));
        let (keys, problems) = KeyMap::new(std::fs::read_to_string(config.join("keybindings.json")).ok().as_deref());
        let problems: Vec<String> = crate::run::said_of("keybindings.json", &problems).into_iter().chain(problem).collect();
        let term_tabs = Rc::new(VecModel::default());
        ui.global::<Model>().set_terminal_tabs(term_tabs.clone().into());
        let group_model = Rc::new(VecModel::default());
        let panes = (0..3).map(|i| crate::previews::Pane::new(&theme, i)).collect();
        ui.global::<Model>().set_groups(group_model.clone().into());
        let mut app = Self {
            ui,
            settings,
            config,
            theme,
            editor_theme,
            term_theme,
            keys,
            held: (false, false, false),
            raw: Raw::default(),
            chord: String::new(),
            place: Place::Editor(0),
            heard: Place::Editor(0),
            groups: vec![],
            group_model,
            active: 0,
            window_hears: false,
            history: History::new(10, 100),
            untitled: 0,
            compact: false,
            renaming: None,
            titles_shown: commands::TITLES.len(),
            closed: vec![],
            terminals: vec![],
            terminal: 0,
            shells: Default::default(),
            term_menu: vec![],
            term_font: None,
            term_notice: Default::default(),
            agent_watch: Default::default(),
            term_size: (0.0, 0.0),
            beside: false,
            profile: String::new(),
            waiting: vec![],
            claude: Default::default(),
            watching: Default::default(),
            term_dirty: false,
            dropped: vec![],
            pointer: None,
            tree_place: None,
            term_hover: None,
            term_mouse: None,
            term_tabs,
            explorer: Explorer::default(),
            menu: None,
            dialogs: vec![],
            draft: None,
            compare: None,
            exporting: Default::default(),
            picks: None,
            last_folder: None,
            clipboard: None,
            block: None,
            clicks: Clicks::default(),
            drag: None,
            mouse: (0.0, 0.0),
            drag_timer: Timer::default(),
            chrome_dirty: true,
            bounds_reset: false,
            scheduled: false,
            blink: Timer::default(),
            idle: Timer::default(),
            message: Timer::default(),
            message_text: String::new(),
            save_later: Timer::default(),
            focus_serial: 0,
            closing: false,
            followed: None,
            icons: Default::default(),
            palette: None,
            panes,
            search: Default::default(),
            restored: false,
            picked: vec![],
            titled: (0.0, 0),
            term_board: Board::default(),
            listed: None,
            listing: false,
            listed_more: false,
            symbols_note: String::new(),
            keep_later: Timer::default(),
            look_again: Timer::default(),
            not_kept: 0,
            kept: 0,
            finding: Default::default(),
        };
        app.apply_theme();
        app.apply_layout();
        app.add_group();
        if !problems.is_empty() {
            app.say(problems.join(" "));
        }
        app
    }

    pub fn model(&self) -> Model<'_> {
        self.ui.global::<Model>()
    }
    pub fn scale(&self) -> f32 {
        self.ui.window().scale_factor()
    }

    // ---- Painting ----

    /// Paints what changed, once: after the events that are waiting, or before the window is drawn if that comes first.
    /// (A picture that came after the window was drawn would wait for the next frame of the screen.)
    pub fn touch(&mut self) {
        if !self.scheduled {
            self.scheduled = true;
            Timer::single_shot(Duration::ZERO, || {
                with(|a| {
                    if a.scheduled {
                        a.flush();
                    }
                })
            });
        }
    }
    pub fn touch_chrome(&mut self) {
        self.chrome_dirty = true;
        self.touch();
    }
    pub fn touch_all(&mut self) {
        for g in &mut self.groups {
            g.dirty = true;
        }
        self.term_dirty = true;
        if let Some(c) = &mut self.compare {
            c.dirty = true;
        }
        self.touch_chrome();
    }

    fn flush(&mut self) {
        self.scheduled = false;
        let _time = time::Part::new("flush");
        self.find_follow();
        self.scheduled = false;
        self.model().set_active_group(self.active as i32);
        for g in 0..self.groups.len() {
            if std::mem::take(&mut self.groups[g].dirty) {
                self.paint_group(g);
            }
        }
        if std::mem::take(&mut self.term_dirty) {
            self.paint_terminal();
        }
        if self.compare.as_mut().is_some_and(|c| std::mem::take(&mut c.dirty)) {
            self.paint_compare();
        }
        if std::mem::take(&mut self.chrome_dirty) {
            self.refresh_chrome();
            self.update_previews();
            self.sync_watches();
            self.keep_session_soon();
            self.leave_what_is_gone();
        }
        // However the text was scrolled: by the wheel, by the caret, by a search.
        let top = self.active_view().map(|v| v.top_fraction());
        if std::mem::replace(&mut self.followed, top) != top {
            self.follow_text();
        }
        if std::mem::take(&mut self.panes[0].dirty) {
            self.paint_preview();
        }
        self.start_idle();
    }

    /// The preview goes when its text is read in its place, and with the last tab: the keys then belong to the text.
    fn leave_what_is_gone(&mut self) {
        let m = self.model();
        let gone = match self.place {
            Place::Preview => !m.get_show_preview(),
            Place::Terminal => !m.get_show_terminal(),
            _ => false,
        };
        if gone {
            let bar = m.get_find_group();
            self.place = Place::Editor(self.active);
            self.find_follow();
            let m = self.model();
            let over = m.get_palette_open() || m.get_dialog_open() || m.get_settings_open();
            if !over && (bar < 0 || self.model().get_find_group() != bar) {
                self.focus(self.place);
            }
        }
    }

    /// Colours the rest of a long file while nothing else happens.
    fn start_idle(&mut self) {
        let waiting = self.groups.iter().any(|g| g.view().is_some_and(|v| v.pairing() || !v.document().borrow().is_lexed()));
        if waiting && !self.idle.running() {
            self.idle.start(TimerMode::Repeated, Duration::from_millis(8), || {
                with(|a| {
                    let mut more = false;
                    for g in &mut a.groups {
                        if let Some(v) = g.view_mut() {
                            let busy = !v.document().borrow().is_lexed();
                            if busy {
                                more |= v.document().borrow_mut().idle();
                                g.dirty = true;
                            } else if v.pairing() {
                                // Painting goes on with it.
                                more = true;
                                g.dirty = true;
                            }
                        }
                    }
                    if !more {
                        a.idle.stop();
                    }
                    a.touch();
                });
            });
        }
    }

    /// The carets are shown and start to blink anew.
    pub fn wake_caret(&mut self) {
        self.ui.global::<Blink>().set_on(true);
        if self.place == Place::Terminal {
            if let Some(t) = self.terminals.get_mut(self.terminal) {
                self.term_dirty |= t.term.set_blink(false);
            }
        }
        self.blink.start(TimerMode::Repeated, Duration::from_millis(530), || {
            with(|a| {
                let b = a.ui.global::<Blink>();
                let on = !b.get_on();
                b.set_on(on);
                if a.place == Place::Terminal {
                    if let Some(t) = a.terminals.get_mut(a.terminal) {
                        if t.term.set_blink(!on) {
                            a.term_dirty = true;
                            a.touch();
                        }
                    }
                }
            });
        });
    }

    pub fn apply_theme(&mut self) {
        self.theme = Theme::load(&self.settings.theme_name);
        self.editor_theme = Rc::new(self.theme.editor());
        self.term_theme = Rc::new(self.theme.terminal(&self.settings.terminal_color_scheme));
        self.icons.stand_on(self.theme.color("editor.background"), self.theme.color("explorer.background"));
        self.theme.apply(&self.ui, &self.term_theme);
        for g in &mut self.groups {
            for t in &mut g.tabs {
                t.view.set_theme(self.editor_theme.clone());
            }
        }
        for t in &mut self.terminals {
            t.term.set_theme(self.term_theme.clone());
        }
        for p in &mut self.panes {
            p.set_theme(&self.theme);
        }
        self.compare_look();
        self.touch_all();
    }

    pub fn apply_layout(&mut self) {
        let m = self.model();
        let s = &self.settings;
        m.set_show_side(s.explorer_visible);
        m.set_side_width(s.explorer_width as f32);
        m.set_show_terminal(s.terminal_visible);
        m.set_terminal_right(s.terminal_placement == "right");
        m.set_terminal_maximized(s.terminal_maximized && s.terminal_visible);
        m.set_terminal_height(s.terminal_height as f32);
        m.set_terminal_height_chosen(s.terminal_height > 0.0);
        // About 80 columns until the edge is dragged.
        m.set_terminal_width(if s.terminal_width > 0.0 { s.terminal_width } else { (s.terminal_font_size * 48 + 24) as f64 } as f32);
        m.set_preview_ratio(s.preview_ratio as f32);
        euklid_paint::with_text(|t| {
            t.set_code_family(&s.editor_font_family);
            t.set_terminal_families(&s.terminal_font_family);
        });
    }

    /// The title, the tabs and the status bar.
    fn refresh_chrome(&mut self) {
        self.refresh_tabs();
        if self.only() {
            for f in self.files() {
                f.borrow().doc.borrow_mut().read_only = true;
            }
        }
        self.refresh_terminal_tabs();
        if self.active_tab().is_none() {
            // The start page: files that were opened meanwhile, and keys as they are now.
            self.recent_rows();
        }
        let folder = self.explorer.folder_name();
        // The shown zoom, when it is not the usual one.
        let zoom = if self.only() { self.settings.view_zoom } else if self.reads(self.active) { self.settings.preview_zoom } else { self.settings.editor_font_size_px as f64 / 14.0 };
        self.model().set_zoom_text(if (zoom - 1.0).abs() > 0.001 { slint::format!("{:.0}%", zoom * 100.0) } else { "".into() });
        let (mut name, mut items) = (String::new(), vec![]);
        let waiting = self.reviews_aside();
        if waiting > 0 {
            let text = if waiting == 1 { "Review Claude Code's change".to_owned() } else { format!("Review {waiting} changes of Claude Code") };
            items.push(StatusItem { id: "review.show".into(), text: text.into(), tip: "Claude Code waits for your answer".into() });
        }
        let mut can_read = false;
        let active = self.active;
        let reading = self.reads(active);
        'items: {
            let Some(t) = self.groups[active].current_mut() else { break 'items };
            let file = t.file.borrow();
            name = file.name();
            let language = file.doc.borrow().language();
            can_read = crate::previews::can_render(&file);
            let format = file.format.label();
            let is_raw = file.format.kind == euklid_core::encoding::Kind::Raw;
            let bytes = file.binary.as_ref().map(|b| b.len());
            drop(file);
            let mut add = |id: &str, text: String, tip: &str| items.push(StatusItem { id: id.into(), text: text.into(), tip: tip.into() });
            if self.exporting.done.is_some() {
                add("export.open", "Open PDF".into(), "");
                add("export.show", "Show in Folder".into(), "");
            }
            if let Some(n) = bytes {
                // Lines, columns and an encoding mean nothing here.
                let facts = self.panes[active + 1].facts.clone();
                if !facts.is_empty() {
                    add("", facts, "");
                }
                add("", euklid_core::files::size_text(n as u64), "");
                break 'items;
            }
            // What a page asks for and does not get.
            let facts = [active + 1, 0].iter().filter_map(|&p| self.panes.get(p)).find_map(|p| p.of_a_page(&t.file));
            if let Some(facts) = facts {
                add("", facts, "What the preview leaves out");
            }
            let (line, column) = t.view.caret_line_column();
            let n = t.view.selections().len();
            let chosen: usize = t.view.selected_chars();
            let mut place = if reading { "Reading".to_owned() } else if n > 1 { format!("{n} cursors") } else { format!("Ln {}, Col {}", line + 1, column + 1) };
            if chosen > 0 {
                place += &format!(" ({chosen} selected)");
            }
            let (width, spaces) = t.view.indentation();
            let doc = t.view.document().borrow();
            add("edit.goToLine", place, "Go to Line");
            // A window under 700 px tells the place alone.
            if self.compact {
                break 'items;
            }
            let indent = if spaces { format!("Spaces: {width}") } else { format!("Tabs: {width}") };
            let tip = if doc.indentation.confident {
                let yours = if self.settings.insert_spaces { "Spaces" } else { "Tabs" };
                format!("Detected from this file: {indent}. Your setting is {yours}: {}. Click to choose an indentation", self.settings.tab_width)
            } else {
                "Select Indentation".into()
            };
            add("edit.selectIndentation", indent, &tip);
            let tip = format!("{format}: click to reopen or save with another encoding");
            add("encoding", if is_raw { "Raw 8-bit".into() } else { format }, &tip);
            add("eol", doc.eol.label().into(), &format!("{} line endings are kept when saving: click to convert them", doc.eol.label()));
            add("language.select", language.label.into(), "Language Mode");
        }
        let center_icon = if self.only() && !name.is_empty() { self.icons.file(&name) } else { Default::default() };
        let m = self.model();
        m.set_can_read(can_read);
        m.set_reading(self.settings.read_mode);
        m.set_folder_name(folder.as_str().into());
        m.set_folder_path(self.explorer.root().map_or(Default::default(), |p| p.to_string_lossy().as_ref().into()));
        let center = match (name.is_empty(), folder.is_empty()) {
            (false, false) => format!("{name} — {folder}"),
            (false, true) => name.clone(),
            (true, false) => folder.clone(),
            _ => "Euklid Editor".into(),
        };
        m.set_window_title(if center == "Euklid Editor" { center.as_str().into() } else { slint::format!("{center} — Euklid Editor") });
        // In place of a name on the start page: what the field does.
        let blank = self.groups[active].current().is_none();
        m.set_can_export(self.can_export());
        m.set_center_icon(center_icon);
        m.set_center_keys(if blank { self.keys.shown_key("workspace.quickOpen").into() } else { "".into() });
        let center = if self.only() { if name.is_empty() { "Document Only".into() } else { name } } else if blank { "Search files and commands".into() } else { center };
        m.set_center_text(center.into());
        if let Some(new) = put_rows(&m.get_status_items(), items) {
            m.set_status_items(new);
        }
        m.set_status_folder(self.message_text.is_empty() && !self.compact);
        let folder = if self.compact { String::new() } else if folder.is_empty() { "No folder".to_owned() } else { folder };
        m.set_status_message(if self.message_text.is_empty() { folder.into() } else { self.message_text.as_str().into() });
    }

    /// A line in the status bar for a while.
    pub fn say(&mut self, text: impl Into<String>) {
        self.message_text = text.into();
        self.exporting.done = None;
        self.message.start(TimerMode::SingleShot, Duration::from_secs(8), || {
            with(|a| {
                a.message_text.clear();
                a.exporting.done = None;
                a.touch_chrome();
            })
        });
        self.touch_chrome();
    }

    // ---- Settings ----

    pub fn save_settings_soon(&mut self) {
        self.save_later.start(TimerMode::SingleShot, Duration::from_millis(500), || with(|a| a.save_settings()));
    }
    pub fn save_settings(&mut self) {
        self.save_later.stop();
        let m = self.ui.global::<Model>();
        let s = &mut self.settings;
        s.explorer_width = m.get_side_width() as f64;
        // Zero is the share of the window that 1.1.1 begins with, until the line is dragged.
        s.terminal_height = if m.get_terminal_height_chosen() { m.get_terminal_height() as f64 } else { 0.0 };
        // Zero is about 80 columns, until the edge is dragged.
        let usual = (s.terminal_font_size * 48 + 24) as f64;
        let width = m.get_terminal_width() as f64;
        s.terminal_width = if s.terminal_width == 0.0 && (width - usual).abs() < 1.0 { 0.0 } else { width };
        s.terminal_maximized = m.get_terminal_maximized();
        s.preview_ratio = m.get_preview_ratio() as f64;
        s.terminal_visible = m.get_show_terminal();
        s.explorer_visible = m.get_show_side();
        s.workspace_path = self.explorer.root().map_or(String::new(), |p| p.to_string_lossy().into_owned());
        let w = self.ui.window();
        s.window_maximized = w.is_maximized() && !self.bounds_reset;
        if !w.is_maximized() && !w.is_fullscreen() && !w.is_minimized() {
            let k = w.scale_factor();
            let (p, z) = (w.position().to_logical(k), w.size().to_logical(k));
            if !self.bounds_reset {
                s.window_bounds = vec![p.x as f64, p.y as f64, z.width as f64, z.height as f64];
            }
        }
        s.normalize();
        let _ = std::fs::create_dir_all(&self.config);
        if let Err(e) = s.save(&self.config.join("settings.json")) {
            self.say(format!("The settings could not be saved: {e}"));
        }
    }

    // ---- Clipboard ----

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }
    pub fn copy_text(&mut self, text: String) {
        if let Some(c) = self.clipboard() {
            if c.set_text(text).is_err() {
                self.say("The clipboard is in use by another program.");
            }
        }
    }
    pub fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard()?.get_text().ok()
    }

    // ---- Focus ----

    pub fn focus(&mut self, p: Place) {
        log(&format!("focus goes to {p:?}"));
        if matches!(p, Place::Editor(_)) && self.compare.is_some() {
            // The editors are wanted: what lies over them goes.
            self.place = p;
            if self.reviews() > 0 {
                self.review_aside();
            } else {
                self.close_compare();
            }
        }
        let target = match p {
            Place::Editor(g) => {
                self.active = g.min(self.groups.len().saturating_sub(1));
                self.active as i32
            }
            Place::Tree => 10,
            Place::Preview => 11,
            Place::Terminal => 12,
            Place::Compare(side) => 13 + side.min(1) as i32,
            Place::Window => 20,
            Place::Field(_) => return,
        };
        self.focus_serial += 1;
        let m = self.model();
        m.set_active_group(self.active as i32);
        m.set_focus_target(target);
        m.set_focus_serial(self.focus_serial);
    }
    pub fn focus_editor(&mut self) {
        let m = self.model();
        // A search that fills a narrow window, and a maximized terminal, stand in front of the text.
        if m.get_search_fills() {
            m.set_show_side(false);
            self.settings.explorer_visible = false;
        }
        self.leave_maximized();
        self.focus(Place::Editor(self.active));
    }

    /// Something opens over the window and takes the keys: a move of the focus that is still under way is called off.
    pub fn hold_focus(&mut self) {
        self.model().set_focus_target(-1);
    }
    /// Whether a part of the window that is in sight has the keys.
    pub fn keys_are_heard(&self) -> bool {
        use i_slint_core::{item_tree::ParentItemTraversalMode::StopAtPopups, items::Flickable, window::WindowInner};
        let Some(item) = WindowInner::from_pub(self.ui.window()).focus_item.borrow().upgrade() else { return false };
        // What a list scrolled away keeps the keys.
        item.is_visible() || std::iter::successors(item.parent_item(StopAtPopups), |i| i.parent_item(StopAtPopups)).any(|i| i.downcast::<Flickable>().is_some())
    }
    /// Slint takes the keys from a part that is hidden or clipped away, and gives them to nobody. What stands in front gets
    /// them, or the part that had them last, or the window itself while that one is out of sight.
    /// Says whether it tried.
    pub fn hear_the_keys(&mut self) -> bool {
        if self.keys_are_heard() && !self.window_hears {
            return false;
        }
        log("nobody has the keys");
        let m = self.model();
        if m.get_dialog_open() {
            m.set_dialog_serial(m.get_dialog_serial() + 1);
        }
        // The window's own shortcuts stay out of reach under a box that asks something.
        if m.get_dialog_open() || m.get_palette_open() || m.get_settings_open() {
            return false;
        }
        self.focus(match self.place {
            Place::Field(_) => Place::Editor(self.active),
            // The side bar was closed or shows the search.
            Place::Tree if !m.get_show_side() || m.get_side_view() != 0 || self.explorer.root().is_none() => Place::Editor(self.active),
            p => p,
        });
        true
    }
    pub fn focus_changed(&mut self, p: Place, on: bool) {
        log(&format!("focus: {p:?} {on}"));
        if p == Place::Window {
            // The place stays what it was, and has the keys again when it is in sight.
            self.window_hears = on;
            return;
        }
        if on {
            // The Explorer and the fields leave the accent where it was.
            let pane = match p {
                Place::Editor(g) => g as i32,
                Place::Preview => 2,
                Place::Terminal => 3,
                _ => self.model().get_active_pane(),
            };
            self.model().set_active_pane(pane);
        }
        match p {
            Place::Editor(g) if g < self.groups.len() => {
                if on {
                    self.active = g;
                }
                if let Some(v) = self.groups[g].view_mut() {
                    v.set_focused(on);
                }
                self.groups[g].dirty = true;
            }
            Place::Compare(side) => {
                if let Some(c) = &mut self.compare {
                    c.views[side.min(1)].set_focused(on);
                }
                self.touch_compare();
            }
            Place::Terminal => {
                if let Some(t) = self.terminals.get_mut(self.terminal) {
                    t.term.set_focused(on);
                }
                self.term_dirty = true;
            }
            _ => {}
        }
        if on {
            self.place = p;
            self.chord.clear();
            self.wake_caret();
        }
        self.touch_chrome();
    }

    // ---- Keys ----

    /// Commands that a line of text does itself.
    fn field_keeps(id: &str) -> bool {
        matches!(id, "edit.undo" | "edit.redo" | "edit.cut" | "edit.copy" | "edit.paste" | "edit.selectAll")
    }

    /// Whether the key was used up.
    pub fn key(&mut self, place: Place, e: &KeyEvent) -> bool {
        if keys::is_modifier(&e.text) {
            return false;
        }
        // An input method on X11 keeps the press of Ctrl for itself while a word is being composed.
        let mut e = e.clone();
        if cfg!(target_os = "linux") {
            e.modifiers.control |= self.held.0;
            e.modifiers.alt |= self.held.1;
            e.modifiers.shift |= self.held.2;
        }
        let e = &e;
        self.heard = place;
        log(&format!("key {:?} in {place:?}, {:?}", e.text, self.raw));
        self.ui.global::<crate::Tips>().set_text("".into());
        self.wake_caret();
        if self.menu.is_some() {
            self.menu_key(e);
            return true;
        }
        let raw = self.raw.clone();
        let Some(name) = keys::name(e, &raw) else { return false };
        // In the tree F2 renames; elsewhere it goes to the next bookmark.
        if place == Place::Tree && self.chord.is_empty() && matches!(name.as_str(), "F2" | "Ctrl+X" | "Ctrl+C" | "Ctrl+V") {
            return self.tree_key(&name);
        }
        if place == Place::Field(Field::Settings) {
            let page = self.model().get_settings_page() as usize;
            match name.as_str() {
                "Ctrl+Tab" | "Ctrl+PageDown" => self.settings_page((page + 1) % 4),
                "Ctrl+Shift+Tab" | "Ctrl+PageUp" => self.settings_page((page + 3) % 4),
                _ => return self.field_key(Field::Settings, &name, e),
            }
            return true;
        }
        if let Place::Compare(side) = place {
            if self.chord.is_empty() && self.compare_key(side, &name) {
                return true;
            }
        }
        // The keys that switch editors switch the tabs of the Terminal while it has the keyboard, when there are several.
        if place == Place::Terminal && self.terminals.len() > 1 && self.chord.is_empty() && !self.program_has_keys() {
            let step = match name.as_str() {
                "Ctrl+Tab" | "Ctrl+PageDown" => "terminal.nextTab",
                "Ctrl+Shift+Tab" | "Ctrl+PageUp" => "terminal.previousTab",
                _ => "",
            };
            if !step.is_empty() {
                self.run(step);
                return true;
            }
        }
        let asks = matches!(place, Place::Field(Field::Dialog | Field::Palette));
        if !keys::is_alt_gr(e, &raw) && !(asks && self.chord.is_empty() && !name.contains("Ctrl+")) && !(place == Place::Terminal && self.terminal_keeps(&name)) {
            let whole = if self.chord.is_empty() { name.clone() } else { format!("{} {name}", self.chord) };
            let found = match self.keys.look_up(&whole) {
                // The sign that Shift writes: Ctrl and + on a keyboard that has it over the =.
                Found::Nothing if self.chord.is_empty() && e.modifiers.shift && keys::printable(&e.text) && !e.text.chars().all(char::is_alphanumeric) => {
                    self.keys.look_up(&name.replace(&format!("Shift+{}", raw.base), &e.text))
                }
                f => f,
            };
            match found {
                Found::Command(id) if matches!(place, Place::Field(_) | Place::Tree | Place::Compare(_) | Place::Window) && Self::field_keeps(&id) => {
                    let ends_a_chord = !std::mem::take(&mut self.chord).is_empty();
                    if ends_a_chord {
                        self.message_text.clear();
                        self.touch_chrome();
                    }
                    return ends_a_chord;
                }
                Found::Command(id) => {
                    if !self.chord.is_empty() {
                        self.chord.clear();
                        self.message_text.clear();
                        self.touch_chrome();
                    }
                    if place == Place::Field(Field::Dialog) {
                        return true;
                    }
                    self.run(&id);
                    return true;
                }
                Found::Chord => {
                    self.say(format!("{whole} was pressed. Waiting for the next key…"));
                    self.chord = whole;
                    return true;
                }
                Found::Nothing if !self.chord.is_empty() => {
                    self.chord.clear();
                    self.say(format!("{whole} is not a shortcut."));
                    return true;
                }
                Found::Nothing => {}
            }
            // Alt and the first letter of a menu's title. In a search it turns a switch: Alt+R is no way to Run there.
            let switch = matches!(place, Place::Field(Field::Find { .. } | Field::Search)) && matches!(name.as_str(), "Alt+C" | "Alt+W" | "Alt+R" | "Alt+L");
            if let Some(letter) = name.strip_prefix("Alt+").filter(|l| l.len() == 1 && !switch) {
                if let Some(i) = commands::TITLES.iter().position(|t| t.starts_with(letter)) {
                    self.open_title(i);
                    self.menu_step(1);
                    return true;
                }
            }
            if name == "F10" {
                self.open_title(0);
                self.menu_step(1);
                return true;
            }
        }
        match place {
            Place::Editor(g) => self.editor_key(g, &name, e),
            Place::Terminal => self.terminal_key(e, &raw),
            Place::Tree => self.tree_key(&name),
            Place::Preview => self.preview_key(0, &name),
            Place::Field(f) => self.field_key(f, &name, e),
            Place::Compare(_) | Place::Window => false,
        }
    }

    fn field_key(&mut self, f: Field, name: &str, _e: &KeyEvent) -> bool {
        match (f, name) {
            (Field::Dialog, "Esc") => self.answer_dialog(None),
            (Field::Dialog, "Enter") => {
                let i = self.model().get_dialog_default();
                self.answer_dialog(Some(i as usize));
            }
            (Field::Dialog, "Tab" | "Right" | "Shift+Tab" | "Left") => {
                let m = self.model();
                if m.get_dialog_has_input() && matches!(name, "Left" | "Right") {
                    return false;
                }
                let n = self.dialogs.last().map_or(1, |d| d.buttons.len()) as i32;
                let d = if matches!(name, "Tab" | "Right") { 1 } else { n - 1 };
                m.set_dialog_default((m.get_dialog_default() + d) % n);
            }
            (Field::Settings, "Esc") => self.settings_done(0),
            (Field::Settings, "Enter") => self.settings_done(1),
            (Field::Palette, _) => return self.palette_key(name),
            (Field::Search, _) => return self.search_key(name),
            (Field::Find { replace }, _) => return self.find_key(replace, name),
            _ => return false,
        }
        true
    }

    // ---- The mouse ----

    /// 1 for a click, 2 for a double click and so on.
    /// Only the left button makes a double click; another one in between ends it.
    pub fn count_click(&mut self, button: i32, x: f32, y: f32) -> u32 {
        if button != 0 {
            self.clicks.at = None;
            return 1;
        }
        let now = Instant::now();
        let c = &mut self.clicks;
        let again = c.at.is_some_and(|t| now - t < Duration::from_millis(500)) && (x - c.place.0).abs() < 5.0 && (y - c.place.1).abs() < 5.0;
        c.count = if again { c.count + 1 } else { 1 };
        c.at = Some(now);
        c.place = (x, y);
        c.count
    }

    /// Keeps a drag going while the mouse is held outside the view.
    pub fn drag_at(&mut self, p: Place, x: f32, y: f32) {
        self.drag = Some((p, x, y));
        if !self.drag_timer.running() {
            self.drag_timer.start(TimerMode::Repeated, Duration::from_millis(40), || {
                with(|a| match a.drag {
                    Some((Place::Editor(g), x, y)) => a.editor_drag(g, x, y),
                    Some((Place::Terminal, x, y)) => a.terminal_drag(x, y),
                    Some((Place::Preview, x, y)) => a.preview_drag(0, x, y),
                    Some((Place::Compare(side), x, y)) => a.compare_drag(side, x, y),
                    _ => a.drag_timer.stop(),
                })
            });
        }
    }
    pub fn drag_end(&mut self) {
        self.drag = None;
        self.drag_timer.stop();
    }

    // ---- Menus ----

    fn title_box(&self, i: usize) -> (f32, f32) {
        use slint::Model as _;
        self.model().get_menu_titles().row_data(i).map_or((40.0, 40.0), |t| (t.x, t.width))
    }
    /// The titles of the menus, as wide as their words: again when the window comes to a screen of another scale.
    pub fn make_titles(&mut self) {
        self.make_titles_for(self.ui.window().size().width);
    }

    fn make_titles_for(&mut self, width: u32) {
        self.titled = (self.scale(), width);
        // Qt rounds the middle of a row's text down the screen where it draws on whole pixels.
        self.model().set_text_drop(if self.titled.0 == 1.0 { 1.0 } else { 0.0 });
        let mut x = 34.0;
        let family = euklid_paint::SpanStyle::new(euklid_paint::FontKind::Ui, 13.0, euklid_paint::Color::BLACK);
        let mut titles: Vec<crate::MenuTitle> = commands::TITLES
            .iter()
            .map(|t| {
                let w = euklid_paint::with_text(|e| e.line(t, &[], family).width()).ceil() + 18.0;
                let title = crate::MenuTitle { text: (*t).into(), x, width: w };
                x += w;
                title
            })
            .collect();
        // Menus without room stand together in one, before the buttons of the window.
        let size = width as f32 / self.scale();
        let compact = size > 0.0 && size < 700.0;
        if compact != self.compact {
            self.compact = compact;
            self.refresh_chrome();
        }
        let room = if size > 0.0 { size - 150.0 } else { f32::MAX };
        self.titles_shown = if x <= room { titles.len() } else { titles.iter().filter(|t| t.x + t.width <= room - MORE).count() };
        if self.titles_shown < titles.len() {
            let x = titles[self.titles_shown].x;
            titles.truncate(self.titles_shown);
            titles.push(crate::MenuTitle { text: "…".into(), x, width: MORE });
        }
        self.model().set_menu_titles(ModelRc::new(VecModel::from(titles)));
    }

    /// Opens a menu by its number; one without a title of its own under the title of the rest.
    pub fn open_title(&mut self, i: usize) {
        let place = i.min(self.titles_shown);
        let (x, _) = self.title_box(place);
        let items = commands::menu(i, self.recent_items());
        self.menu = Some(OpenMenu { title: Some(place), levels: vec![Level { items, x, y: 30.0, current: -1 }] });
        self.show_menu();
    }
    /// A menu at a place in the window.
    pub fn open_menu(&mut self, items: Vec<Item>, x: f32, y: f32) {
        self.menu = Some(OpenMenu { title: None, levels: vec![Level { items, x, y, current: -1 }] });
        self.show_menu();
    }
    pub fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.show_menu();
        }
    }
    /// What a title in the bar opens: its menu, or those that have no room.
    fn open_place(&mut self, i: usize) {
        if i < self.titles_shown {
            return self.open_title(i);
        }
        let items = (self.titles_shown..commands::TITLES.len()).map(|t| Item::Sub(commands::TITLES[t].into(), commands::menu(t, self.recent_items()))).collect();
        let (x, _) = self.title_box(i);
        self.menu = Some(OpenMenu { title: Some(i), levels: vec![Level { items, x, y: 30.0, current: -1 }] });
        self.show_menu();
    }
    pub fn menu_title(&mut self, i: usize, pressed: bool) {
        let open = self.menu.as_ref().and_then(|m| m.title);
        match (pressed, open) {
            (true, Some(o)) if o == i => self.close_menu(),
            (true, _) => self.open_place(i),
            (false, Some(o)) if o != i => self.open_place(i),
            _ => {}
        }
    }

    fn row(&mut self, item: &Item) -> MenuRow {
        let mut r = MenuRow { enabled: true, ..Default::default() };
        match item {
            Item::Line => r.separator = true,
            Item::Disabled(t) => {
                r.text = t.as_str().into();
                r.enabled = false;
            }
            Item::Text { id, text, checked } => {
                r.text = text.as_str().into();
                match id.split_once(':') {
                    Some(("shell", n)) => {
                        r.has_icon = true;
                        r.line_icon = true;
                        r.icon = self.shell_menu_icon(n.parse().unwrap_or(0));
                    }
                    Some((kind @ ("folder" | "open"), path)) => {
                        let name = std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
                        r.has_icon = true;
                        r.icon = if kind == "folder" { self.icons.folder(&name) } else { self.icons.file(&name) };
                        let n = path.chars().count();
                        if n > 80 {
                            let cut: Vec<char> = path.chars().collect();
                            r.text = format!("{}…{}", cut[..30].iter().collect::<String>(), cut[n - 48..].iter().collect::<String>()).into();
                        }
                    }
                    _ => {}
                }
                r.checked = *checked;
            }
            Item::Sub(t, inner) => {
                r.text = t.as_str().into();
                r.submenu = true;
                r.enabled = !inner.is_empty();
            }
            Item::Command(id) => {
                r.text = commands::find(id).map_or(id.as_str(), |c| c.name).into();
                r.keys = self.keys.shown_key(id).into();
                (r.enabled, r.checked) = self.state_of(id);
                match id.as_str() {
                    "terminal.togglePlacement" if self.model().get_terminal_right() => r.text = "Move Terminal to the Bottom".into(),
                    "terminal.toggleMaximized" if self.model().get_terminal_maximized() => r.text = "Restore Terminal Size".into(),
                    _ => {}
                }
            }
            Item::Short(id, t) => {
                r.text = t.as_str().into();
                r.enabled = self.state_of(id).0;
                if id == "file.close" {
                    r.keys = self.keys.shown_key(id).into();
                }
            }
        }
        r
    }

    /// Hands the open menu to the window, each level inside its edges.
    fn show_menu(&mut self) {
        let ui = self.ui.clone_strong();
        let m = ui.global::<Model>();
        let k = self.scale();
        let size = self.ui.window().size().to_logical(k);
        let style = |s| euklid_paint::SpanStyle::new(euklid_paint::FontKind::Ui, s, euklid_paint::Color::BLACK);
        let mut out: Vec<MenuLevel> = vec![];
        let Some(menu) = self.menu.clone() else {
            m.set_open_menu(-1);
            m.set_menu_levels(ModelRc::default());
            return;
        };
        for (n, l) in menu.levels.iter().enumerate() {
            let rows: Vec<MenuRow> = l.items.iter().map(|i| self.row(i)).collect();
            let wide = |s: &str, size| euklid_paint::with_text(|e| e.line(s, &[], style(size)).width());
            // As Qt lays a menu out: the names, then the keys in a column of their own.
            // Something that can be on or off has a column for its mark, whether it is on or not.
            let marks = l.items.iter().any(|i| matches!(i, Item::Command(id) if IS_ON_OR_OFF.contains(&id.as_str())));
            let extra = if marks { 5.0 } else { 0.0 };
            let from = if rows.iter().any(|r| r.has_icon) { 32.0 } else if marks || rows.iter().any(|r| r.checked) { 26.0 } else { 12.0 };
            let names = rows.iter().map(|r| wide(&r.text, 13.0).ceil() + if r.keys.is_empty() { 0.0 } else { 12.0 }).fold(0.0, f32::max);
            let keys = rows.iter().map(|r| wide(&r.keys, 13.0).ceil()).fold(0.0, f32::max);
            let w = from + names + keys + 38.0 + if marks { 4.0 } else { 0.0 };
            let h = 10.0 + rows.iter().map(|r| if r.separator { 9.0 } else { MENU_ROW }).sum::<f32>();
            let (mut x, mut y) = (l.x, l.y);
            if n > 0 {
                // Beside the line it belongs to.
                let up = &out[n - 1];
                let above = &menu.levels[n - 1];
                let before = above.items[..above.current.max(0) as usize].iter().map(|i| if *i == Item::Line { 9.0 } else { MENU_ROW }).sum::<f32>();
                x = up.x + up.width - 3.0;
                y = up.y + before;
                if x + w > size.width {
                    x = up.x - w + 3.0;
                }
            }
            x = x.min(size.width - w - 4.0).max(4.0);
            // Under the bar, whatever the window's height: a longer menu is scrolled.
            y = y.min(size.height - h - 4.0).max(if menu.title.is_some() { 30.0 } else { 36.0 });
            out.push(MenuLevel { x, y, width: w, height: h.min(size.height - y - 4.0), current: l.current, keys: from + names - 2.0 + extra, mark: if marks { 10.0 } else { 7.0 }, text: from, rows: ModelRc::new(VecModel::from(rows)) });
        }
        m.set_open_menu(menu.title.map_or(-1, |t| t as i32));
        m.set_menu_levels(ModelRc::new(VecModel::from(out)));
    }

    pub fn menu_hover(&mut self, level: usize, row: usize) {
        let Some(menu) = &mut self.menu else { return };
        let open = menu.levels.len() > level + 1;
        let Some(l) = menu.levels.get_mut(level) else { return };
        if l.current == row as i32 && (open || !matches!(l.items.get(row), Some(Item::Sub(..)))) {
            return;
        }
        l.current = row as i32;
        let sub = match l.items.get(row) {
            Some(Item::Sub(_, inner)) if !inner.is_empty() => Some(inner.clone()),
            _ => None,
        };
        menu.levels.truncate(level + 1);
        if let Some(items) = sub {
            menu.levels.push(Level { items, x: 0.0, y: 0.0, current: -1 });
        }
        self.show_menu();
    }
    pub fn menu_pick(&mut self, level: usize, row: usize) {
        let Some(item) = self.menu.as_ref().and_then(|m| m.levels.get(level)).and_then(|l| l.items.get(row)).cloned() else { return };
        let id = match item {
            Item::Command(id) if self.state_of(&id).0 => id,
            Item::Text { id, .. } | Item::Short(id, _) => id,
            Item::Sub(..) => return self.menu_hover(level, row),
            _ => return,
        };
        self.close_menu();
        self.run(&id);
    }
    fn menu_step(&mut self, by: i32) {
        let Some(l) = self.menu.as_ref().and_then(|m| m.levels.last()) else { return };
        // As Qt does, it passes over what can't be chosen.
        let can: Vec<bool> = l.items.iter().map(|i| match i {
            Item::Line | Item::Disabled(_) => false,
            Item::Command(id) => self.state_of(id).0,
            _ => true,
        }).collect();
        let Some(l) = self.menu.as_mut().and_then(|m| m.levels.last_mut()) else { return };
        let n = l.items.len() as i32;
        let mut i = l.current;
        for _ in 0..n {
            i = if i < 0 && by < 0 { n - 1 } else { (i + by).rem_euclid(n) };
            if can[i as usize] {
                break;
            }
        }
        l.current = i;
        self.show_menu();
    }
    fn menu_key(&mut self, e: &KeyEvent) {
        let Some(m) = &self.menu else { return };
        let (depth, title) = (m.levels.len(), m.title);
        let l = m.levels.last().unwrap();
        let (current, is_sub) = (l.current, matches!(l.items.get(l.current.max(0) as usize), Some(Item::Sub(..))) && l.current >= 0);
        let n = self.model().get_menu_titles().row_count();
        match keys::special(&e.text).as_deref() {
            Some("Down") => self.menu_step(1),
            Some("Up") => self.menu_step(-1),
            Some("Enter" | "Space") if current >= 0 && !is_sub => self.menu_pick(depth - 1, current as usize),
            Some("Right" | "Enter" | "Space") if is_sub => {
                self.menu_hover(depth - 1, current as usize);
                self.menu_step(1);
            }
            Some("Right") => {
                if let Some(t) = title {
                    self.open_place((t + 1) % n);
                    self.menu_step(1);
                }
            }
            Some("Left") if depth > 1 => {
                self.menu.as_mut().unwrap().levels.pop();
                self.show_menu();
            }
            Some("Left") => {
                if let Some(t) = title {
                    self.open_place((t + n - 1) % n);
                    self.menu_step(1);
                }
            }
            Some("Esc") if depth > 1 => {
                self.menu.as_mut().unwrap().levels.pop();
                self.show_menu();
            }
            Some("Esc" | "F10" | "Tab") => self.close_menu(),
            None => {
                // The next line that starts with the letter.
                let want = e.text.to_lowercase();
                let texts: Vec<String> = self.menu.as_ref().unwrap().levels[depth - 1].items.clone().iter().map(|i| self.row(i).text.to_lowercase()).collect();
                let k = texts.len();
                if let Some(i) = (1..=k).map(|d| (current.max(-1) + d as i32).rem_euclid(k as i32) as usize).find(|&i| texts[i].starts_with(want.as_str())) {
                    self.menu.as_mut().unwrap().levels[depth - 1].current = i as i32;
                    self.show_menu();
                }
            }
            _ => {}
        }
    }

    // ---- Questions ----

    pub fn dialog(&mut self, d: Dialog) {
        self.close_menu();
        self.dialogs.push(d);
        self.show_dialog();
    }
    /// A question whose first button does the thing and whose last one does nothing.
    pub fn confirm(&mut self, title: &str, text: &str, buttons: &[&str], answer: impl FnOnce(&mut App, Option<usize>) + 'static) {
        self.question(title, text, buttons, 0, answer);
    }
    /// The same for what cannot be taken back: Enter does nothing.
    pub fn confirm_first(&mut self, title: &str, text: &str, buttons: &[&str], answer: impl FnOnce(&mut App, Option<usize>) + 'static) {
        self.question(title, text, buttons, buttons.len() - 1, answer);
    }
    pub fn question(&mut self, title: &str, text: &str, buttons: &[&str], default: usize, answer: impl FnOnce(&mut App, Option<usize>) + 'static) {
        self.dialog(Dialog {
            title: title.into(),
            text: text.into(),
            buttons: buttons.iter().map(|b| b.to_string()).collect(),
            input: None,
            warning: true,
            links: vec![],
            default,
            answer: Box::new(move |a, i, _| answer(a, i)),
        });
    }
    /// What the app is, and where it comes from.
    pub fn about(&mut self) {
        let site = env!("CARGO_PKG_REPOSITORY");
        let mut links = vec![("Website and source".to_owned(), site.to_owned()), ("Report an issue".into(), format!("{site}/issues"))];
        let notices = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("THIRD-PARTY-NOTICES.txt")));
        if let Some(n) = notices.filter(|n| n.is_file()) {
            links.push(("Third-party licenses".into(), n.to_string_lossy().into_owned()));
        }
        self.dialog(Dialog {
            default: 0,
            title: format!("Euklid Editor {} — Edit. Preview. Run.", env!("CARGO_PKG_VERSION")),
            text: format!(
                "A lightweight native editor built with Rust and Slint, without a browser inside.\n\nA port of Euklid Editor 1.1.1\n{}, {}\n\nCopyright © 2026 Duclevn.\nLicensed under the GNU General Public License v3.0 or later.",
                match std::env::consts::OS {
                    "windows" => "Windows",
                    "macos" => "macOS",
                    _ => "Linux",
                },
                std::env::consts::ARCH
            ),
            buttons: vec!["OK".into()],
            input: None,
            warning: false,
            links,
            answer: Box::new(|_, _, _| {}),
        });
    }
    /// Follows a link of the box that is open: an address outside, a file of the app inside.
    pub fn dialog_link(&mut self, i: usize) {
        let Some((_, to)) = self.dialogs.last().and_then(|d| d.links.get(i)).cloned() else { return };
        if !to.starts_with("https://") {
            self.answer_dialog(None);
            self.open_file(std::path::Path::new(&to), None);
        } else if let Err(e) = open::that_detached(&to) {
            self.tell("The link could not be opened", &e.to_string());
        }
    }
    pub fn tell(&mut self, title: &str, text: &str) {
        self.confirm(title, text, &["OK"], |_, _| {});
    }
    fn show_dialog(&mut self) {
        let m = self.ui.global::<Model>();
        let Some(d) = self.dialogs.last() else {
            m.set_dialog_open(false);
            return;
        };
        m.set_dialog_title(d.title.as_str().into());
        m.set_dialog_text(d.text.as_str().into());
        m.set_dialog_warning(d.warning);
        m.set_dialog_caption(if d.links.is_empty() { "Euklid Editor" } else { "About Euklid Editor" }.into());
        m.set_dialog_links(ModelRc::new(VecModel::from(d.links.iter().map(|l| SharedString::from(&l.0)).collect::<Vec<_>>())));
        m.set_dialog_has_input(d.input.is_some());
        m.set_dialog_input(d.input.as_deref().unwrap_or("").into());
        m.set_dialog_default(d.default as i32);
        m.set_dialog_buttons(ModelRc::new(VecModel::from(d.buttons.iter().map(SharedString::from).collect::<Vec<_>>())));
        // Built anew, so that it takes the keyboard.
        m.set_dialog_open(true);
        m.set_dialog_serial(m.get_dialog_serial() + 1);
        m.set_focus_target(-1);
    }
    pub fn answer_dialog(&mut self, i: Option<usize>) {
        let Some(d) = self.dialogs.pop() else { return };
        let text = self.model().get_dialog_input().to_string();
        let back = self.place;
        self.show_dialog();
        if self.dialogs.is_empty() {
            self.focus(if matches!(back, Place::Field(_)) { Place::Editor(self.active) } else { back });
        }
        (d.answer)(self, i, text);
    }

    // ---- File dialogs of the system ----

    /// A dialog of the system that starts beside `file` (or the active one), else in the workspace, else where the last one ended.
    pub fn dialog_at(&self, title: &str, file: Option<&Path>) -> rfd::FileDialog {
        let own = file.map(Path::to_owned).or_else(|| self.active_tab().and_then(|t| t.file.borrow().path.clone()));
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let folder = [own.as_deref().and_then(Path::parent).map(Path::to_owned), self.explorer.root().map(Path::to_owned), self.last_folder.clone(), home];
        let d = rfd::FileDialog::new().set_title(title);
        match folder.into_iter().flatten().find(|p| p.is_dir()) {
            Some(p) => d.set_directory(p),
            None => d,
        }
    }
    pub fn pick(&mut self, dialog: rfd::FileDialog, how: Pick, then: impl FnOnce(&mut App, Vec<PathBuf>) + 'static) {
        if self.picks.is_some() {
            return;
        }
        self.picks = Some(Box::new(then));
        let window = self.ui.window().window_handle();
        let dialog = dialog.set_parent(&window);
        // In a thread of its own: the system's dialog runs a loop, and the window keeps painting.
        std::thread::spawn(move || {
            let answered = crate::telling::picked();
            let got = match how {
                _ if answered.is_some() => answered.unwrap_or_default(),
                Pick::Files => dialog.pick_files().unwrap_or_default(),
                Pick::File => dialog.pick_file().into_iter().collect(),
                Pick::Folder => dialog.pick_folder().into_iter().collect(),
                Pick::Save => dialog.save_file().into_iter().collect(),
            };
            let _ = slint::invoke_from_event_loop(move || {
                with(move |a| {
                    let then = a.picks.take();
                    a.focus(a.place);
                    if let Some(p) = got.first() {
                        a.last_folder = if matches!(how, Pick::Folder) { Some(p.clone()) } else { p.parent().map(Path::to_owned) };
                    }
                    if let (Some(then), false) = (then, got.is_empty()) {
                        then(a, got);
                    }
                })
            });
        });
    }

    // ---- The window ----

    pub fn on_winit(&mut self, e: &winit::event::WindowEvent) {
        use winit::event::WindowEvent as E;
        if self.titled.0 != self.scale() {
            self.make_titles();
        }
        match e {
            E::Ime(i) if std::env::var_os("EUKLID_LOG").is_some() => eprintln!("{i:?}"),
            E::KeyboardInput { event, .. } => {
                if event.state.is_pressed() {
                    time::input();
                }
                self.raw = keys::raw(event);
            }
            E::MouseWheel { .. } => time::input(),
            // The mouse's own buttons for it walk the places that the caret was at.
            E::MouseInput { state, button: winit::event::MouseButton::Back | winit::event::MouseButton::Forward, .. } if state.is_pressed() => {
                let m = self.model();
                if !(m.get_dialog_open() || m.get_palette_open() || m.get_settings_open()) {
                    let back = matches!(e, E::MouseInput { button: winit::event::MouseButton::Back, .. });
                    self.travel(back);
                    self.touch_chrome();
                }
            }
            E::RedrawRequested => {
                // A window that is made in its last size never says that it was resized.
                if self.titled.1 != self.ui.window().size().width {
                    self.make_titles();
                }
                if self.scheduled {
                    self.flush();
                }
                time::frame();
                self.tell_state();
            }
            E::ModifiersChanged(m) => {
                let m = m.state();
                if self.held.0 != m.control_key() {
                    self.hover_terminal(self.term_mouse.filter(|_| m.control_key()));
                }
                self.held = (m.control_key(), m.alt_key(), m.shift_key());
            }
            E::Focused(on) => {
                self.model().set_active(*on);
                if *on {
                    self.watch_returned();
                    self.check_disk();
                } else {
                    self.close_menu();
                }
            }
            E::Resized(_) | E::Moved(_) => {
                let max = self.ui.window().is_maximized();
                self.model().set_maximized(max);
                self.close_menu();
                if let E::Resized(size) = e {
                    // The window itself hears of its size after this.
                    self.make_titles_for(size.width);
                }
                self.save_settings_soon();
            }
            E::ScaleFactorChanged { .. } => self.touch_all(),
            E::CursorMoved { position, .. } => {
                let k = self.scale() as f64;
                self.pointer = Some(((position.x / k) as f32, (position.y / k) as f32));
            }
            E::DroppedFile(p) => {
                // Each file of one drop comes by itself; they belong together.
                if self.dropped.is_empty() {
                    Timer::single_shot(Duration::from_millis(30), || with(|a| a.take_dropped()));
                }
                self.dropped.push(p.clone());
            }
            _ => {}
        }
    }
    /// Files dropped on the terminal are typed there; elsewhere they open.
    fn take_dropped(&mut self) {
        let files = std::mem::take(&mut self.dropped);
        let m = self.model();
        let over = m.get_show_terminal() && !m.get_document_only() && !self.terminals.is_empty() && self.pointer_in_window().is_some_and(|(x, y)| {
            let (x, y) = (x - m.get_terminal_x(), y - m.get_terminal_y());
            x >= 0.0 && y >= 0.0 && x < self.term_size.0 && y < self.term_size.1
        });
        if over {
            return self.drop_on_terminal(&files);
        }
        self.open_paths(&files.into_iter().map(|p| (p, None)).collect::<Vec<_>>());
    }
    /// While something is dragged over a window, its system does not tell the window where the mouse is.
    #[cfg(windows)]
    fn pointer_in_window(&self) -> Option<(f32, f32)> {
        use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: the call writes one POINT.
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return None;
        }
        let at = self.ui.window().with_winit_window(|w| w.inner_position().ok())??;
        let k = self.scale();
        Some(((p.x - at.x) as f32 / k, (p.y - at.y) as f32 / k))
    }
    #[cfg(not(windows))]
    fn pointer_in_window(&self) -> Option<(f32, f32)> {
        self.pointer
    }

    pub fn drag_window(&mut self) {
        if self.menu.is_some() {
            return self.close_menu();
        }
        self.ui.window().with_winit_window(|w| w.drag_window().ok());
    }
    pub fn toggle_maximize(&mut self) {
        let w = self.ui.window();
        w.set_maximized(!w.is_maximized());
        self.model().set_maximized(!self.model().get_maximized());
    }

    /// Every way to close the window ends here; it stays open while a question is.
    pub fn request_close(&mut self) {
        if self.closing {
            return;
        }
        // A shell at its prompt ends without a question, a command that runs does not.
        if self.terminals.iter().any(|t| t.term.has_running_command()) {
            return self.confirm_first("Command Running", "A command is still running in the Terminal. Close Euklid Editor and end it?", &["Close", "Cancel"], |a, i| {
                if i == Some(0) {
                    a.close_with_changes();
                }
            });
        }
        self.close_with_changes();
    }
    fn close_with_changes(&mut self) {
        let unsaved = self.unsaved();
        if unsaved.is_empty() || (self.remembers() && self.keep_session().is_ok()) {
            return self.quit();
        }
        self.ask_each(unsaved, Rc::new(|_: &mut App, _: &crate::documents::FileRef| {}), Box::new(|a| a.quit()));
    }
    /// Whether tabs and unsaved work come back at the next start.
    pub fn remembers(&self) -> bool {
        self.settings.hot_exit && !self.beside
    }
    pub fn come_forward(&mut self) {
        use slint::winit_030::WinitWindowAccessor;
        self.ui.window().with_winit_window(|w| {
            w.set_minimized(false);
            w.focus_window();
        });
    }
    fn quit(&mut self) {
        log("quit");
        self.closing = true;
        self.finish_replacing();
        self.stop_claude();
        self.keep_later.stop();
        if self.remembers() {
            let _ = self.keep_session();
        }
        self.save_settings();
        log("saved");
        let _ = self.ui.hide();
        log("hidden");
        let _ = slint::quit_event_loop();
    }
}

#[derive(Clone, Copy)]
pub enum Pick {
    Files,
    File,
    Folder,
    Save,
}


/// Puts `new` in a model without touching the rows that stay as they are: what is not touched is not laid out anew.
/// Returns the model to set when `model` is not one of ours yet.
pub fn put_rows<T: Clone + PartialEq + 'static>(model: &ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    let Some(rows) = model.as_any().downcast_ref::<VecModel<T>>() else { return Some(ModelRc::new(VecModel::from(new))) };
    while rows.row_count() > new.len() {
        rows.remove(rows.row_count() - 1);
    }
    for (i, r) in new.into_iter().enumerate() {
        match rows.row_data(i) {
            Some(old) if old == r => {}
            Some(_) => rows.set_row_data(i, r),
            None => rows.push(r),
        }
    }
    None
}

/// With `EUKLID_LOG` set to `frames`, says how long each frame took, and how long after the key or the wheel it was there.
mod time {
    use std::cell::Cell;
    use std::sync::LazyLock;
    use std::time::Instant;

    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var("EUKLID_LOG").is_ok_and(|v| v == "frames"));
    thread_local! { static INPUT: Cell<Option<Instant>> = const { Cell::new(None) }; }

    fn ms(t: Instant) -> f64 {
        t.elapsed().as_secs_f64() * 1000.0
    }
    pub fn input() {
        if *ON && INPUT.get().is_none() {
            INPUT.set(Some(Instant::now()));
        }
    }
    /// Called before the window is painted; what it posts runs when that is over.
    pub fn frame() {
        if !*ON {
            return;
        }
        let start = Instant::now();
        let _ = slint::invoke_from_event_loop(move || match INPUT.take() {
            Some(t) => super::log(&format!("frame {:.2} ms, {:.2} ms after the input", ms(start), ms(t))),
            None => super::log(&format!("frame {:.2} ms", ms(start))),
        });
    }
    /// Says how long its scope took.
    pub struct Part(&'static str);
    thread_local! { static PART: Cell<Option<Instant>> = const { Cell::new(None) }; }
    impl Part {
        pub fn new(name: &'static str) -> Part {
            PART.set(ON.then(Instant::now));
            Part(name)
        }
    }
    impl Drop for Part {
        fn drop(&mut self) {
            if let Some(t) = PART.take() {
                super::log(&format!("{} {:.2} ms", self.0, ms(t)));
            }
        }
    }
}

/// With `EUKLID_LOG` set, says on the error output when something happened.
pub fn log(what: &str) {
    use std::sync::LazyLock;
    use std::time::Instant;
    static START: LazyLock<Option<Instant>> = LazyLock::new(|| std::env::var_os("EUKLID_LOG").map(|_| Instant::now()));
    if let Some(t) = *START {
        eprintln!("{:>8} ms  {what}", t.elapsed().as_millis());
    }
}
