//! The terminal panel.
use crate::app::{with, App, Place};
use crate::commands::Item;
use crate::documents::update_tabs;
use crate::keys::{self, Raw};
use crate::{Scroller, SurfaceBox, TabInfo};
use crate::shells::on_path;
use euklid_core::terminal::agents::{self, Agent, Program};
use euklid_core::terminal::links::reported_folder;
use euklid_core::terminal::typing::{shell_kind, ShellKind};
use euklid_core::terminal::profiles::Shell;
use euklid_term::{Appearance, CursorStyle, NamedKey, Notice, Scroll, ShellCommand, Terminal};
use slint::private_unstable_api::re_exports::{KeyEvent, KeyboardModifiers};
use slint::Timer;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Tabs at once.
const MOST_TABS: usize = 10;
/// Characters of a tab's name.
const LABEL: usize = 28;
/// How long an answer about the programs of a tab holds, and how long after Enter an agent may still be starting.
const AGENT_KNOWN: Duration = Duration::from_millis(1500);
const COMMAND_KNOWN: Duration = Duration::from_millis(500);
const AGENT_STARTS: Duration = Duration::from_secs(15);
/// How long written files are offered.
pub const OFFERED: Duration = Duration::from_secs(60);

pub struct TermTab {
    pub id: u64,
    pub term: Terminal,
    pub shell: Shell,
    /// What the program calls itself.
    pub title: String,
    /// What the user calls it.
    pub custom_title: String,
    /// Where the shell says it is, and where it was started.
    pub folder: Option<PathBuf>,
    pub started_in: Option<PathBuf>,
    pub bell: bool,
    /// How far a program is: state (0 none, 1 usual, 2 error, 3 working, 4 paused) and per cent.
    pub progress: (u8, u8),
    /// The shell ended; Enter starts it again.
    pub ended: bool,
    /// The coding agent that runs here, and when that was looked up.
    pub agent: Option<&'static Agent>,
    agent_at: Option<Instant>,
    agent_until: Option<Instant>,
    command: Option<(Instant, bool)>,
    /// Waits for the size of the panel before it starts.
    pub waits_for_size: bool,
    /// The place of the problem that was shown last.
    pub problem: Option<(i64, usize)>,
    /// When the shell was started, and when it wrote last since then.
    pub started: Option<Instant>,
    pub wrote: Option<Instant>,
    /// When the last command was started, and the names in its output that were looked at.
    pub command_at: std::time::SystemTime,
    pub seen: std::collections::HashSet<String>,
    /// Files that it wrote and that a preview can show.
    pub offer: Vec<PathBuf>,
    pub offered: Option<Instant>,
    looking: bool,
    /// Wheel movement that did not make a whole line yet.
    wheel: f32,
    scheduled: bool,
}

/// Once the output has rested, the files it names are looked at.
fn look_when_quiet(id: u64) {
    const QUIET: Duration = Duration::from_millis(800);
    Timer::single_shot(QUIET, move || {
        with(move |a| {
            let Some(t) = a.terminals.iter_mut().find(|t| t.id == id) else { return };
            if t.wrote.is_some_and(|w| w.elapsed() < QUIET) {
                return look_when_quiet(id);
            }
            t.looking = false;
            a.look_for_written_files(id);
        })
    });
}

impl TermTab {
    fn new(id: u64, term: Terminal, shell: Shell) -> Self {
        Self {
            id,
            term,
            shell,
            title: String::new(),
            custom_title: String::new(),
            folder: None,
            started_in: None,
            bell: false,
            progress: (0, 0),
            ended: false,
            agent: None,
            agent_at: None,
            agent_until: None,
            command: None,
            waits_for_size: false,
            problem: None,
            started: None,
            wrote: None,
            command_at: std::time::SystemTime::now(),
            seen: Default::default(),
            offer: vec![],
            offered: None,
            looking: false,
            wheel: 0.0,
            scheduled: false,
        }
    }
    pub fn command_started(&mut self) {
        self.problem = None;
        self.command_at = std::time::SystemTime::now();
        self.seen.clear();
        self.offer.clear();
    }
    /// Enter, Ctrl+C or Ctrl+D: what is known of the programs in the tab may be old, and an agent may be starting.
    pub fn command_may_have_changed(&mut self) {
        self.command = None;
        self.agent_at = None;
        self.agent_until = Some(Instant::now() + AGENT_STARTS);
    }
    /// Where the shell is, as far as is known.
    pub fn here(&self) -> Option<&PathBuf> {
        self.folder.as_ref().or(self.started_in.as_ref())
    }
    /// The user's name for the tab, else the program's title, else the profile and the folder the shell is in.
    fn base_label(&self) -> String {
        let mut s = match (self.custom_title.as_str(), self.title.as_str()) {
            ("", "") => match self.folder.as_ref().and_then(|f| f.file_name()) {
                Some(f) => format!("{} · {}", self.shell.name, f.to_string_lossy()),
                None => self.shell.name.clone(),
            },
            ("", t) => t.to_owned(),
            (own, _) => own.to_owned(),
        };
        if s.chars().count() > LABEL {
            s = s.chars().take(LABEL - 1).chain(['…']).collect();
        }
        s
    }
    fn is_automatic(&self) -> bool {
        self.custom_title.is_empty() && self.title.is_empty()
    }
    /// Whether a command runs; asking the system takes a few milliseconds, so the answer is kept for a moment.
    fn runs_command(&mut self) -> bool {
        match self.command {
            Some((at, running)) if at.elapsed() < COMMAND_KNOWN => running,
            _ => {
                let running = self.term.has_running_command();
                self.command = Some((Instant::now(), running));
                running
            }
        }
    }
    /// The coding agent at the prompt of this tab.
    pub fn find_agent(&mut self, fresh: bool) -> Option<&'static Agent> {
        if !self.term.is_running() {
            self.agent = None;
        } else if fresh || self.agent_at.is_none_or(|t| t.elapsed() >= AGENT_KNOWN) {
            // The shell may be the agent itself, when a profile starts it directly.
            let own = Path::new(&self.shell.program).file_name().unwrap_or_default().to_string_lossy().into_owned();
            let started = self.term.programs();
            let unknown = started.is_empty();
            let mut all = vec![Program { image: own, command_line: self.shell.arguments.join(" ") }];
            all.extend(started);
            self.agent = agents::detect(&all);
            // Where the system does not list what runs, a tab started for an agent that runs something runs that agent.
            if self.agent.is_none() && unknown && self.term.has_running_command() {
                self.agent = agents::AGENTS.iter().find(|a| a.title == self.shell.name);
            }
            self.agent_at = Some(Instant::now());
        }
        self.agent
    }
}

/// The names of the tabs, in which those with an automatic name are told apart by a number.
fn labels(tabs: &[TermTab]) -> Vec<String> {
    let mut seen: Vec<String> = vec![];
    tabs.iter()
        .map(|t| {
            let label = t.base_label();
            if !t.is_automatic() {
                return label;
            }
            let n = 1 + seen.iter().filter(|s| **s == label).count();
            seen.push(label.clone());
            if n > 1 { format!("{label} ({n})") } else { label }
        })
        .collect()
}

/// The most telling of all the tabs: an error, then a usual one, a paused one, one at work; the furthest of those.
pub(crate) fn overall(all: impl Iterator<Item = (u8, u8)>) -> (u8, u8) {
    let rank = |s: u8| [0, 3, 4, 1, 2].get(s as usize).copied().unwrap_or(0);
    all.max_by_key(|&(s, v)| (rank(s), v)).unwrap_or_default()
}

fn size_of_text(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..10240 => format!("{:.1} KiB", bytes as f64 / 1024.0),
        _ => format!("{:.0} KiB", bytes as f64 / 1024.0),
    }
}

impl App {
    pub fn appearance(&self) -> Appearance {
        let s = &self.settings;
        Appearance {
            font_size: self.term_font.unwrap_or(s.terminal_font_size) as f32,
            line_height: s.terminal_line_height as f32,
            cursor: match s.terminal_cursor_style.as_str() {
                "bar" => CursorStyle::Bar,
                "underline" => CursorStyle::Underline,
                _ => CursorStyle::Block,
            },
            blink: true,
            scrollback: s.terminal_scrollback as usize,
            win32_input: s.terminal_win32_input,
            paste_guard: s.terminal_paste_guard,
        }
    }

    /// Where a new shell starts: the active file's folder, the open folder, the chosen folder, home.
    pub fn terminal_folder(&self) -> Option<PathBuf> {
        let file = self.active_tab().and_then(|t| t.file.borrow().path.as_ref()?.parent().map(Path::to_owned));
        let chosen = Some(PathBuf::from(&self.settings.terminal_default_directory)).filter(|p| !p.as_os_str().is_empty());
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        [file, self.explorer.root().map(Path::to_owned), chosen, home].into_iter().flatten().find(|p| p.is_dir())
    }

    pub fn show_terminal(&mut self, on: bool) {
        if on && !self.model().get_show_terminal() {
            self.model().set_terminal_asked(true);
        }
        self.model().set_show_terminal(on);
        self.settings.terminal_visible = on;
        if on {
            if self.terminals.is_empty() {
                self.new_terminal(None, None);
            }
            self.term_dirty = true;
            self.focus(Place::Terminal);
        } else {
            self.model().set_terminal_maximized(false);
            self.focus_editor();
        }
        self.touch_chrome();
        self.save_settings_soon();
    }

    pub fn new_terminal(&mut self, shell: Option<Shell>, folder: Option<PathBuf>) {
        if self.terminals.len() >= MOST_TABS {
            return self.say("The Terminal already has 10 tabs, the most it can hold.");
        }
        let list = self.profiles().0;
        let wanted = self.settings.terminal_default_profile.trim().to_lowercase();
        let chosen = shell.or_else(|| list.iter().find(|s| s.name.to_lowercase() == wanted).cloned());
        if chosen.is_none() && !wanted.is_empty() && self.shells_wanted(folder.clone()) {
            // The profile may be one of the developer prompts, which are still looked for.
            return;
        }
        let Some(shell) = chosen.or_else(|| list.first().cloned()) else { return self.say("No supported shell was found on this system.") };
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut term = Terminal::new(self.appearance(), self.term_theme.clone());
        let k = self.scale();
        let sized = self.term_size.0 > 10.0 && self.model().get_show_terminal();
        if sized {
            term.resize((self.term_size.0 * k) as u32, (self.term_size.1 * k) as u32, k);
        }
        self.end_terminal_find();
        self.terminals.push(TermTab::new(id, term, shell));
        self.terminal = self.terminals.len() - 1;
        self.prepare_shell(self.terminal, folder);
        if sized {
            self.start_shell(self.terminal);
        } else {
            // A program draws its first screen for the size it is started at: that of the panel, once it is known.
            self.terminals[self.terminal].waits_for_size = true;
            Timer::single_shot(Duration::from_millis(500), move || with(move |a| a.start_waiting_shell(id)));
        }
        if !self.model().get_show_terminal() {
            self.model().set_show_terminal(true);
            self.model().set_terminal_asked(true);
        }
        self.show_offer();
        self.focus(Place::Terminal);
        self.term_dirty = true;
        self.touch_chrome();
    }
    fn start_waiting_shell(&mut self, id: u64) {
        if let Some(i) = self.terminals.iter().position(|t| t.id == id && t.waits_for_size) {
            self.start_shell(i);
        }
    }
    /// Where the shell of a tab starts: the folder asked for, the profile's own, the window's.
    fn prepare_shell(&mut self, i: usize, folder: Option<PathBuf>) {
        let own = Some(PathBuf::from(&self.terminals[i].shell.folder)).filter(|p| !p.as_os_str().is_empty() && p.is_dir());
        let folder = folder.filter(|p| p.is_dir()).or(own).or_else(|| self.terminal_folder());
        let t = &mut self.terminals[i];
        t.started_in = folder;
        t.folder = None;
        t.title.clear();
        t.progress = (0, 0);
        t.ended = false;
    }

    pub fn start_shell(&mut self, i: usize) {
        crate::shells::refresh_path();
        let marks = self.settings.terminal_shell_integration;
        let commands = crate::single::write_commands(&self.config).map(|p| p.to_string_lossy().into_owned());
        let profile = self.profile.clone();
        let claude = self.claude_environment();
        let t = &mut self.terminals[i];
        (t.problem, t.wrote, t.started, t.waits_for_size) = (None, None, Some(Instant::now()), false);
        let id = t.id;
        let mut environment = t.shell.environment.clone();
        environment.extend(claude);
        let inherited: Vec<(String, String)> = std::env::vars_os().map(|(n, v)| (n.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).collect();
        environment.extend(euklid_core::terminal::environment::entries(&euklid_core::terminal::environment::Input {
            commands: commands.as_deref(),
            profile: &profile,
            version: env!("CARGO_PKG_VERSION"),
            own: &environment,
            inherited: &inherited,
            windows: cfg!(windows),
        }));
        if let Ok(p) = std::env::current_exe() {
            environment.push(("EUKLID_PROGRAM".into(), p.to_string_lossy().into_owned()));
        }
        let mut arguments = t.shell.arguments.clone();
        if marks {
            arguments.extend(euklid_core::terminal::profiles::powershell_marks(&t.shell));
        }
        let program = on_path(&t.shell.program).unwrap_or_else(|| t.shell.program.clone());
        let command = ShellCommand { program, arguments, directory: t.started_in.clone(), environment };
        let wake = move || {
            let _ = slint::invoke_from_event_loop(move || with(move |a| a.terminal_output(id)));
        };
        match t.term.start(&command, wake) {
            // An agent's profile starts it with no Enter typed.
            Ok(()) => t.command_may_have_changed(),
            Err(e) => {
                t.ended = true;
                self.terminal_notice(format!("The selected shell could not be started. {e}"));
            }
        }
        self.watch_agents();
        self.term_dirty = true;
        self.touch_chrome();
    }

    /// While an agent runs in a tab, or may be starting, the tabs are looked at every two seconds: it keeps its keys.
    pub fn watch_agents(&mut self) {
        let now = Instant::now();
        let watched = |t: &TermTab| t.agent.is_some() || t.agent_until.is_some_and(|u| u > now);
        if !self.terminals.iter().any(watched) {
            return self.agent_watch.stop();
        }
        if !self.agent_watch.running() {
            self.agent_watch.start(slint::TimerMode::Repeated, Duration::from_secs(2), || {
                with(|a| {
                    let now = Instant::now();
                    for t in &mut a.terminals {
                        if t.agent.is_some() || t.agent_until.is_some_and(|u| u > now) {
                            t.find_agent(false);
                        }
                    }
                    a.watch_agents();
                })
            });
        }
    }

    /// A line over the terminal for five seconds.
    pub fn terminal_notice(&mut self, text: impl Into<String>) {
        let text: String = text.into().chars().take(512).collect();
        self.model().set_terminal_notice(text.into());
        self.term_notice.start(slint::TimerMode::SingleShot, Duration::from_secs(5), || with(|a| a.model().set_terminal_notice("".into())));
    }
    /// Says so when a program did not take what was typed.
    fn tell_refused(&mut self) {
        if self.terminals.get(self.terminal).is_some_and(|t| t.term.is_running() && t.term.take_refused()) {
            self.terminal_notice("Input was not accepted: start the terminal or wait for its input queue to drain.");
        }
    }
    /// Copies a text of the terminal; one that is too large stays selected, so that it can be made smaller.
    fn copy_from_terminal(&mut self, text: String) -> bool {
        const MOST: usize = 1_300_000;
        if text.len() > MOST {
            self.terminal_notice("The selection is too large to copy (about 1 MB at most).");
            return false;
        }
        self.copy_text(text);
        true
    }

    /// The shell wrote something.
    pub fn terminal_output(&mut self, id: u64) {
        let Some(i) = self.terminals.iter().position(|t| t.id == id) else { return };
        let mut notices = vec![];
        let shown = i == self.terminal;
        let t = &mut self.terminals[i];
        // Small bites, so that keys and the mouse are answered while a program writes a lot.
        let (changed, more) = t.term.process(Duration::from_millis(8), &mut notices);
        if changed {
            t.wrote = Some(Instant::now());
        }
        if changed && !t.looking && t.seen.len() < 32 {
            t.looking = true;
            look_when_quiet(id);
        }
        if more && !t.scheduled {
            t.scheduled = true;
            Timer::single_shot(Duration::ZERO, move || {
                with(move |a| {
                    if let Some(t) = a.terminals.iter_mut().find(|t| t.id == id) {
                        t.scheduled = false;
                    }
                    a.terminal_output(id);
                })
            });
        }
        if let Some(at) = t.term.sync_deadline() {
            Timer::single_shot(at.saturating_duration_since(Instant::now()), move || with(move |a| a.terminal_output(id)));
        }
        if changed && shown {
            self.term_dirty = true;
            self.touch();
        }
        let in_sight = self.model().get_show_terminal() && self.model().get_active();
        for n in notices {
            let t = &mut self.terminals[i];
            match n {
                Notice::Title(s) => t.title = s,
                Notice::Bell => {
                    if !(shown && in_sight) {
                        t.bell = true;
                        if !self.model().get_active() {
                            crate::taskbar::blink(slint::ComponentHandle::window(&self.ui));
                        }
                    }
                }
                Notice::Directory(d) | Notice::DirectoryUrl(d) => t.folder = reported_folder(&d).or(t.folder.take()),
                Notice::Clipboard(s) if s.is_empty() => {}
                Notice::Clipboard(s) => {
                    // A program may write to the clipboard, never read it, and that is said.
                    let n = s.chars().count();
                    if s.len() > 1_300_000 {
                        self.terminal_notice("A program tried to copy more than the clipboard limit (about 1 MB); it was ignored.");
                    } else {
                        self.copy_text(s);
                        self.terminal_notice(format!("A program copied {} characters to the clipboard.", crate::searching::thousands(n)));
                    }
                }
                Notice::Exit(code) => {
                    // The number as a program returns it, and as Windows writes its errors.
                    let shown_code = if cfg!(windows) { (code as i32).to_string() } else { code.to_string() };
                    t.term.say_ended(&format!("[process exited with code {shown_code} (0x{code:08X})] Press Enter to restart"));
                    (t.ended, t.progress) = (true, (0, 0));
                    self.term_dirty |= shown;
                    self.claude_may_rest();
                    self.show_progress();
                }
                Notice::Progress(state, percent) => {
                    t.progress = (state, percent.min(100));
                    self.show_progress();
                }
                Notice::CommandEnded(_) => {}
            }
            self.touch_chrome();
        }
    }

    fn show_progress(&mut self) {
        let (state, percent) = overall(self.terminals.iter().map(|t| t.progress));
        crate::taskbar::show_progress(slint::ComponentHandle::window(&self.ui), state, percent);
    }

    pub fn paint_terminal(&mut self) {
        let k = self.scale();
        let (w, h) = ((self.term_size.0 * k).round() as u32, (self.term_size.1 * k).round() as u32);
        if w < 10 || h < 10 || !self.model().get_show_terminal() {
            return;
        }
        let Some(t) = self.terminals.get_mut(self.terminal) else { return };
        t.term.resize(w, h, k);
        let strips = self.term_board.paint(w, h, 0.0, |c| t.term.paint(c));
        let r = t.term.cursor_rect();
        let line = t.term.cursor_line();
        let (history, offset) = t.term.scroll_state();
        let rows = t.term.columns_rows().1;
        let (background, foreground) = (crate::theme::slint_color(t.term.background()), crate::theme::slint_color(t.term.foreground()));
        let m = self.model();
        m.set_terminal_line(line.into());
        m.set_terminal_strips(strips);
        m.set_terminal_spot(SurfaceBox { x: r.x / k, y: r.y / k, width: r.w / k, height: r.h / k });
        m.set_terminal_scroll(Scroller { total: (history + rows) as f32, page: rows as f32, value: (history - offset) as f32 });
        let p = slint::ComponentHandle::global::<crate::Palette>(&self.ui);
        p.set_terminal_background(background);
        p.set_terminal_foreground(foreground);
    }

    fn shell_icon(&self, name: &str) -> slint::Image {
        let i = slint::ComponentHandle::global::<crate::Icons>(&self.ui);
        match name {
            "square-terminal" => i.get_square_terminal(),
            "server" => i.get_server(),
            "git-branch" => i.get_git_branch(),
            "code" => i.get_code(),
            "package" => i.get_package(),
            "container" => i.get_container(),
            "cloud" => i.get_cloud(),
            "database" => i.get_database(),
            "wrench" => i.get_wrench(),
            _ => i.get_terminal(),
        }
    }
    /// The icon of a line of the menu beside the plus.
    pub fn shell_menu_icon(&self, n: usize) -> slint::Image {
        self.shell_icon(self.term_menu.get(n).map_or("", |s| &s.icon))
    }
    pub fn terminal_label(&self, i: usize) -> String {
        labels(&self.terminals).swap_remove(i)
    }
    /// The name typed in the tab itself; an empty one gives back the shell's own title.
    pub fn name_terminal(&mut self, text: &str, keep: bool, back: bool) {
        // Taking the field away tells that it lost the focus.
        let Some(id) = self.renaming.take() else { return };
        if let Some(t) = self.terminals.iter_mut().find(|t| t.id == id).filter(|_| keep) {
            t.custom_title = text.trim().chars().take(28).collect();
        }
        self.touch_chrome();
        if back {
            self.focus(Place::Terminal);
        }
    }
    pub fn refresh_terminal_tabs(&mut self) {
        let infos = self
            .terminals
            .iter()
            .zip(labels(&self.terminals))
            .enumerate()
            .map(|(i, (t, label))| {
                let bell = if t.bell { "● " } else { "" };
                let progress = match t.progress {
                    (1 | 4, n) => format!(" {n}%"),
                    (2, n) => format!(" ⚠ {n}%"),
                    (3, _) => " …".into(),
                    _ => String::new(),
                };
                TabInfo {
                    title: slint::format!("{bell}{label}{progress}"),
                    tip: t.folder.as_ref().map_or_else(|| t.shell.name.clone(), |f| format!("{}\n{}", t.shell.name, f.display())).into(),
                    active: i == self.terminal,
                    icon: self.shell_icon(&t.shell.icon),
                    has_icon: true,
                    line_icon: true,
                    ..Default::default()
                }
            })
            .collect();
        update_tabs(&self.term_tabs, infos);
        let m = self.model();
        let renaming = self.renaming.and_then(|id| self.terminals.iter().position(|t| t.id == id));
        m.set_terminal_renaming(renaming.map_or(-1, |i| i as i32));
        m.set_terminal_named(self.terminals.iter().any(|t| !t.custom_title.is_empty()));
        m.set_terminal_full(self.terminals.len() >= MOST_TABS);
        m.set_terminal_running(self.terminals.get(self.terminal).is_some_and(|t| t.term.is_running()));
    }

    pub fn select_terminal(&mut self, i: usize) {
        if i < self.terminals.len() {
            if i != self.terminal {
                self.end_terminal_find();
            }
            self.terminal = i;
            self.terminals[i].bell = false;
            self.term_dirty = true;
            self.show_offer();
            self.touch_chrome();
            self.focus(Place::Terminal);
        }
    }
    pub fn close_terminal(&mut self, i: usize) {
        let Some(t) = self.terminals.get(i) else { return };
        if t.term.has_running_command() {
            let id = t.id;
            let what = format!("A command is still running in \"{}\". Close the tab and end it?", self.terminal_label(i));
            self.confirm_first("Command Running", &what, &["Close", "Cancel"], move |a, r| {
                if let (Some(0), Some(i)) = (r, a.terminals.iter().position(|t| t.id == id)) {
                    a.drop_terminal(i);
                }
            });
            return;
        }
        self.drop_terminal(i);
    }
    /// Closes every tab but one; asks once when programs run in them.
    pub fn close_terminals(&mut self, keep: Option<u64>) {
        let close = move |a: &mut App| {
            while let Some(i) = a.terminals.iter().position(|t| Some(t.id) != keep) {
                a.drop_terminal(i);
            }
        };
        let busy = self.terminals.iter().filter(|t| Some(t.id) != keep && t.term.has_running_command()).count();
        if busy == 0 {
            return close(self);
        }
        let what = if busy == 1 {
            "A command is still running in one of the tabs. Close the tabs and end it?".into()
        } else {
            format!("Commands are still running in {busy} of the tabs. Close the tabs and end them?")
        };
        self.confirm_first("Commands Running", &what, &["Close", "Cancel"], move |a, i| {
            if i == Some(0) {
                close(a);
            }
        });
    }
    pub fn drop_terminal(&mut self, i: usize) {
        if i == self.terminal {
            self.end_terminal_find();
        }
        let mut t = self.terminals.remove(i);
        t.term.stop();
        if self.terminal > i || self.terminal >= self.terminals.len() {
            self.terminal = self.terminal.saturating_sub(1);
        }
        self.claude_may_rest();
        self.show_progress();
        self.show_offer();
        self.term_dirty = true;
        if self.terminals.is_empty() {
            self.show_terminal(false);
        }
        self.touch_chrome();
    }
    /// Ends the shell and keeps the tab with what it wrote.
    pub fn stop_terminal(&mut self) {
        let Some(t) = self.terminals.get_mut(self.terminal).filter(|t| t.term.is_running()) else { return };
        t.term.stop();
        t.term.say_ended("[process stopped] Press Enter to restart");
        (t.ended, t.progress) = (true, (0, 0));
        self.claude_may_rest();
        self.show_progress();
        self.term_dirty = true;
        self.touch_chrome();
    }
    pub fn terminal_more(&mut self, x: f32, y: f32) {
        let on = self.terminals.get(self.terminal).is_some_and(|t| t.term.is_running());
        let short = |id: &str, text: &str| Item::Short(id.into(), text.into());
        let first = if on { short("terminal.stop", "Stop Terminal") } else { short("terminal.restart", "Start Terminal") };
        self.open_menu(vec![first, short("terminal.restart", "Restart Terminal"), short("terminal.clear", "Clear Terminal Output")], x, y);
    }
    /// The same shell anew in its tab. What was written stays in the scrollback.
    pub fn restart_terminal(&mut self) {
        let i = self.terminal;
        let Some(t) = self.terminals.get_mut(i) else { return self.new_terminal(None, None) };
        // Windows' console counts rows from the top of an empty screen; the shells of other systems go on where the cursor is.
        if t.term.is_running() || cfg!(windows) {
            t.term.fresh_screen();
        }
        t.term.stop();
        self.prepare_shell(i, None);
        self.start_shell(i);
        self.focus(Place::Terminal);
    }

    // ---- Keys and the mouse ----

    /// A full-screen program or an agent has the terminal in front.
    fn full_program(&self) -> bool {
        self.terminals.get(self.terminal).is_some_and(|t| t.term.full_screen_program() || t.agent.is_some())
    }
    /// Such a program keeps the window's keys, and so does a shell when the settings say so.
    pub fn program_has_keys(&self) -> bool {
        self.settings.terminal_send_keys_to_shell || self.full_program()
    }
    /// Keys that stay with the shell although they are shortcuts of the window: what a line editor uses, and everything
    /// while a full-screen program runs. The keys that lead out of the terminal always work.
    pub fn terminal_keeps(&self, name: &str) -> bool {
        const LEAVE: [&str; 5] = ["view.toggleTerminal", "view.focusEditor", "terminal.newTab", "terminal.closeTab", "terminal.toggleMaximized"];
        if LEAVE.iter().any(|id| self.keys.keys.get(*id).is_some_and(|k| k.iter().any(|k| k == name))) {
            return false;
        }
        // The size of the letters is the terminal's own.
        if ZOOM.iter().any(|z| z.contains(&name)) {
            return true;
        }
        let full = self.full_program();
        // Find opens at the prompt whatever the setting says, as in 1.1.1.
        if !full && self.keys.keys.get("edit.find").is_some_and(|k| k.iter().any(|k| k == name)) {
            return false;
        }
        if self.settings.terminal_send_keys_to_shell || full {
            return true;
        }
        // Plain keys, Ctrl and a letter of the line editor, Alt and a letter.
        const SHELL: [&str; 21] = [
            "Ctrl+A", "Ctrl+C", "Ctrl+D", "Ctrl+E", "Ctrl+H", "Ctrl+J", "Ctrl+K", "Ctrl+L", "Ctrl+N", "Ctrl+R", "Ctrl+S", "Ctrl+T", "Ctrl+U",
            "Ctrl+V", "Ctrl+W", "Ctrl+X", "Ctrl+Y", "Ctrl+Z", "Ctrl+[", "Ctrl+]", "Ctrl+\\",
        ];
        (!name.contains('+') && !name.starts_with('F')) || SHELL.contains(&name) || (name.starts_with("Alt+") && !name.contains("Shift+")) || name == "Shift+Enter" || name == "Ctrl+Enter"
    }

    pub fn terminal_key(&mut self, e: &KeyEvent, raw: &Raw) -> bool {
        let Some(name) = keys::name(e, raw) else { return false };
        if let Some(step) = ZOOM.iter().position(|z| z.contains(&name.as_str())) {
            self.zoom_terminal([1, -1, 0][step]);
            return true;
        }
        let i = self.terminal;
        let Some(t) = self.terminals.get_mut(i) else { return false };
        if let (Some(text), "Ctrl+C" | "Ctrl+Shift+C" | "Ctrl+Insert") = (t.term.own_selection(), name.as_str()) {
            if self.copy_from_terminal(text) {
                self.terminals[i].term.clear_selection();
            }
            self.term_dirty = true;
            self.touch();
            return true;
        }
        if !t.term.is_running() {
            if name == "Enter" && t.ended {
                self.restart_terminal();
            }
            return true;
        }
        match name.as_str() {
            "Ctrl+Shift+C" | "Ctrl+Insert" => {}
            "Ctrl+V" | "Ctrl+Shift+V" | "Shift+Insert" => self.terminal_paste(),
            "Shift+PageUp" => t.term.scroll(Scroll::PageUp),
            "Shift+PageDown" => t.term.scroll(Scroll::PageDown),
            // From prompt to prompt, where a shell marks them; without marks the keys are the shell's.
            "Ctrl+Up" | "Ctrl+Down" if !t.term.full_screen_program() && t.term.walk_marks(name == "Ctrl+Down") => {}
            "Shift+Enter" => {
                let prompt = shell_kind(&t.shell.program) == ShellKind::PowerShell && !t.runs_command();
                t.term.shift_enter(prompt);
            }
            _ => {
                let Some(k) = keys::terminal(e, raw) else { return false };
                if matches!(k.key, euklid_term::Key::Named(NamedKey::Enter)) && k.mods == Default::default() && !t.term.full_screen_program() {
                    t.command_started();
                    self.model().set_terminal_offer("".into());
                }
                let t = &mut self.terminals[i];
                t.term.key(&k);
                if matches!(name.as_str(), "Enter" | "Ctrl+C" | "Ctrl+D") {
                    t.command_may_have_changed();
                    self.watch_agents();
                }
            }
        }
        self.tell_refused();
        self.term_dirty = true;
        self.touch();
        true
    }
    pub fn terminal_typed(&mut self, text: &str) {
        if let Some(t) = self.terminals.get_mut(self.terminal) {
            t.term.set_preedit("");
            if t.term.is_running() {
                t.term.text(text);
            }
            self.tell_refused();
            self.term_dirty = true;
            self.touch();
        }
    }
    pub fn terminal_composing(&mut self, text: &str) {
        if let Some(t) = self.terminals.get_mut(self.terminal) {
            t.term.set_preedit(text);
            self.term_dirty = true;
            self.touch();
        }
    }
    pub fn terminal_paste(&mut self) {
        let Some(text) = self.clipboard_text().filter(|t| !t.is_empty()) else { return };
        if text.len() > euklid_term::MOST_PASTED {
            return self.terminal_notice("The clipboard text exceeds the 1 MiB terminal input limit and was not pasted.");
        }
        let Some(t) = self.terminals.get_mut(self.terminal).filter(|t| t.term.is_running()) else { return };
        let text = Terminal::trimmed_paste(&text).to_owned();
        let id = t.id;
        match t.term.guard(&text) {
            None => self.paste_into(id, &text),
            Some((lines, bytes)) => {
                let what = if lines > 1 { format!("{lines} lines") } else { "a large text".into() };
                let what = format!("Paste {what} ({})? This shell does not mark pasted text, so each line runs as soon as it arrives.", size_of_text(bytes));
                self.confirm_first("Paste Into Terminal", &what, &["Paste", "Cancel"], move |a, i| {
                    if i == Some(0) {
                        a.paste_into(id, &text);
                    }
                    a.focus(Place::Terminal);
                });
            }
        }
    }
    fn paste_into(&mut self, id: u64, text: &str) {
        let Some(t) = self.terminals.iter_mut().find(|t| t.id == id && t.term.is_running()) else { return };
        if text.contains(['\r', '\n']) && !t.term.full_screen_program() {
            t.command_started();
        }
        t.command_may_have_changed();
        t.term.paste(text);
        self.watch_agents();
        self.show_offer();
        self.tell_refused();
        self.term_dirty = true;
        self.touch();
    }

    pub fn terminal_resized(&mut self, w: f32, h: f32) {
        self.term_size = (w, h);
        if w > 10.0 && h > 10.0 {
            let k = self.scale();
            for i in 0..self.terminals.len() {
                if self.terminals[i].waits_for_size {
                    self.terminals[i].term.resize((w * k) as u32, (h * k) as u32, k);
                    self.start_shell(i);
                }
            }
        }
        self.term_dirty = true;
        self.touch();
    }
    pub fn terminal_pointer(&mut self, kind: i32, button: i32, x: f32, y: f32, m: KeyboardModifiers) {
        let k = self.scale();
        let mods = keys::mods(&m);
        let clicks = if kind == 0 { self.count_click(button, x, y) } else { 1 };
        if kind == 0 && button == 0 && m.control && self.open_terminal_link(x, y) {
            return self.hover_terminal(None);
        }
        if kind == 2 {
            self.term_mouse = Some((x, y));
            self.hover_terminal((m.control && self.drag.is_none()).then_some((x, y)));
        }
        let Some(t) = self.terminals.get_mut(self.terminal) else { return };
        let (px, py) = (x * k, y * k);
        match (kind, button) {
            (0, 2) if !t.term.wants_mouse() || m.shift => {
                // As in Windows Terminal: copies the selection, or pastes.
                match t.term.selection() {
                    Some(s) => {
                        if self.copy_from_terminal(s) {
                            self.terminals[self.terminal].term.clear_selection();
                        }
                    }
                    None => self.terminal_paste(),
                }
            }
            (0, b) => {
                t.term.mouse_down(px, py, b as u8, (clicks - 1) % 3 + 1, mods);
                if b == 0 {
                    self.drag_at(Place::Terminal, x, y);
                }
            }
            (2, _) => {
                t.term.mouse_move(px, py, mods);
                if let Some(d) = &mut self.drag {
                    (d.1, d.2) = (x, y);
                }
                if self.drag.is_none() && !self.terminals[self.terminal].term.wants_mouse() {
                    return;
                }
            }
            (1, b) => {
                t.term.mouse_up(px, py, b as u8, mods);
                self.drag_end();
            }
            _ => {}
        }
        self.term_dirty = true;
        self.touch();
    }
    pub fn terminal_left(&mut self) {
        self.term_mouse = None;
        self.hover_terminal(None);
    }
    pub fn terminal_drag(&mut self, x: f32, y: f32) {
        let k = self.scale();
        let height = self.term_size.1;
        let Some(t) = self.terminals.get_mut(self.terminal) else { return self.drag_end() };
        if t.term.is_selecting() && (y < 0.0 || y > height) {
            t.term.scroll(Scroll::Delta(if y < 0.0 { 1 } else { -1 }));
            t.term.mouse_move(x * k, y.min(height - 1.0).max(0.0) * k, Default::default());
            self.term_dirty = true;
            self.touch();
        }
    }
    pub fn terminal_wheel(&mut self, dy: f32, x: f32, y: f32, m: KeyboardModifiers) {
        if m.control {
            return self.zoom_terminal(if dy > 0.0 { 1 } else { -1 });
        }
        let k = self.scale();
        let Some(t) = self.terminals.get_mut(self.terminal) else { return };
        t.wheel += dy * k / t.term.line_height();
        let lines = t.wheel.trunc();
        t.wheel -= lines;
        t.term.wheel(x * k, y * k, lines as i32, keys::mods(&m));
        self.term_dirty = true;
        self.touch();
    }
    pub fn terminal_scrolled(&mut self, value: f32) {
        if let Some(t) = self.terminals.get_mut(self.terminal) {
            let (history, _) = t.term.scroll_state();
            t.term.scroll_to_offset(history.saturating_sub(value.round() as usize));
            self.term_dirty = true;
            self.touch();
        }
    }
    /// The size of the letters for this session; 0 goes back to the one of the settings.
    pub fn zoom_terminal(&mut self, step: i64) {
        let now = self.term_font.unwrap_or(self.settings.terminal_font_size);
        self.term_font = (step != 0).then(|| (now + step).clamp(8, 32));
        self.look_of_terminals();
    }
    fn look_of_terminals(&mut self) {
        let a = self.appearance();
        for t in &mut self.terminals {
            t.term.set_appearance(a.clone());
        }
        self.term_dirty = true;
        self.touch();
    }
    pub fn apply_terminal_look(&mut self) {
        self.term_font = None;
        self.look_of_terminals();
        self.save_settings_soon();
    }
    /// The menu beside the plus. What was installed since the last time is in it.
    pub fn terminal_profiles(&mut self, x: f32, y: f32) {
        self.refresh_shells();
        self.term_menu = self.profiles().0;
        let mut items: Vec<Item> = self.term_menu.iter().enumerate().map(|(i, s)| Item::Text { id: format!("shell:{i}"), text: s.name.clone(), checked: false }).collect();
        items.push(Item::Line);
        items.push(Item::Command("terminal.openProfiles".into()));
        self.open_menu(items, x, y);
    }
    pub fn profile_chosen(&mut self, n: usize) {
        if let Some(s) = self.term_menu.get(n).cloned() {
            self.new_terminal(Some(s), None);
        }
    }

    // ---- The shells of this computer ----

    /// Looks for shells and agents anew. The developer prompts of Visual Studio are asked for once, in a thread.
    pub fn refresh_shells(&mut self) {
        crate::shells::refresh_path();
        let quick = crate::shells::detect();
        if self.shells.developer.is_none() && !self.shells.looking {
            self.shells.looking = true;
            let found = quick.clone();
            std::thread::spawn(move || {
                let more = crate::shells::developer_prompts(&found);
                let _ = slint::invoke_from_event_loop(move || with(move |a| a.shells_found(more)));
            });
        }
        self.shells.found = quick;
    }
    fn shells_found(&mut self, more: Vec<Shell>) {
        self.shells.looking = false;
        self.shells.developer = Some(more);
        for folder in std::mem::take(&mut self.shells.waiting) {
            self.new_terminal(None, folder);
        }
    }
    /// Whether a new tab has to wait for the developer prompts; it is opened when they are known.
    fn shells_wanted(&mut self, folder: Option<PathBuf>) -> bool {
        if self.shells.looking {
            self.shells.waiting.push(folder);
        }
        self.shells.looking
    }
}

/// What was found on this computer.
#[derive(Default)]
pub struct Shells {
    pub found: Vec<Shell>,
    pub developer: Option<Vec<Shell>>,
    looking: bool,
    waiting: Vec<Option<PathBuf>>,
}

/// Larger, smaller, as in the settings.
const ZOOM: [&[&str]; 3] = [&["Ctrl+=", "Ctrl++", "Ctrl+Shift+=", "Ctrl+Shift++"], &["Ctrl+-", "Ctrl+Shift+-", "Ctrl+_"], &["Ctrl+0"]];

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn tab(name: &str, title: &str, custom: &str, folder: &str) -> TermTab {
        let term = Terminal::new(Appearance::default(), Rc::new(Default::default()));
        let mut t = TermTab::new(1, term, Shell { name: name.into(), ..Default::default() });
        (t.title, t.custom_title) = (title.into(), custom.into());
        t.folder = (!folder.is_empty()).then(|| PathBuf::from(folder));
        t
    }

    #[test]
    fn names_of_tabs() {
        let tabs = [
            tab("PowerShell 7", "", "", ""),
            tab("PowerShell 7", "", "", "/home/x/dự án"),
            tab("PowerShell 7", "", "", ""),
            tab("PowerShell 7", "vim", "", "/x"),
            tab("PowerShell 7", "vim", "", "/x"),
            tab("PowerShell 7", "vim", "máy chủ", "/x"),
            tab("PowerShell 7", "", "", ""),
            tab("bash", "a title that is longer than fits here", "", ""),
        ];
        let want = ["PowerShell 7", "PowerShell 7 · dự án", "PowerShell 7 (2)", "vim", "vim", "máy chủ", "PowerShell 7 (3)", "a title that is longer than…"];
        assert_eq!(labels(&tabs), want);
        assert_eq!(want[7].chars().count(), LABEL);
    }

    #[test]
    fn the_most_telling_progress() {
        for (all, one) in [(vec![], (0, 0)), (vec![(1, 20), (1, 60), (3, 0)], (1, 60)), (vec![(1, 90), (2, 5)], (2, 5)), (vec![(3, 0), (4, 10)], (4, 10)), (vec![(0, 0), (3, 0)], (3, 0))] {
            assert_eq!(overall(all.into_iter()), one);
        }
    }

    #[test]
    fn sizes_in_words() {
        assert_eq!([40, 1024, 1536, 10239, 10240, 1 << 20].map(size_of_text), ["40 bytes", "1.0 KiB", "1.5 KiB", "10.0 KiB", "10 KiB", "1024 KiB"]);
    }
}
