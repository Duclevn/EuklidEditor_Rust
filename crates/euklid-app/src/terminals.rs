//! The terminal panel.
use crate::app::{with, App, Place};
use crate::commands::Item;
use crate::documents::update_tabs;
use crate::keys::{self, Raw};
use crate::{Scroller, SurfaceBox, TabInfo};
use euklid_core::terminal::links::reported_folder;
use euklid_core::terminal::profiles::Shell;
use euklid_term::{Appearance, CursorStyle, NamedKey, Notice, Scroll, ShellCommand, Terminal};
use slint::private_unstable_api::re_exports::{KeyEvent, KeyboardModifiers};
use slint::Timer;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct TermTab {
    pub id: u64,
    pub term: Terminal,
    pub shell: Shell,
    pub title: String,
    pub custom_title: String,
    pub folder: Option<PathBuf>,
    /// Where the shell was started; `folder` is where it is now.
    pub started_in: Option<PathBuf>,
    pub bell: bool,
    /// The place of the problem that was shown last.
    pub problem: Option<(i64, usize)>,
    /// When the shell wrote last, and whether it was quiet after its start.
    pub wrote: Option<Instant>,
    pub ready: bool,
    /// When the last command was started, and the names in its output that were looked at.
    pub command_at: std::time::SystemTime,
    pub seen: std::collections::HashSet<String>,
    /// Files that it wrote and that a preview can show.
    pub offer: Vec<PathBuf>,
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
    pub fn command_started(&mut self) {
        self.problem = None;
        self.command_at = std::time::SystemTime::now();
        self.seen.clear();
        self.offer.clear();
    }
    /// What the tab is called: the user's own name for it, else the title that the program set.
    pub fn label(&self) -> &str {
        if self.custom_title.is_empty() {
            &self.title
        } else {
            &self.custom_title
        }
    }
}

pub fn on_path(program: &str) -> Option<PathBuf> {
    let p = Path::new(program);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_owned());
    }
    // Windows finds `claude` as `claude.exe` or `claude.cmd`.
    let ends: &[&str] = if cfg!(windows) && p.extension().is_none() { &[".exe", ".cmd", ".bat"] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|d| ends.iter().map(|e| d.join(format!("{program}{e}"))).find(|f| f.is_file()))
}

/// The shells on this computer, the best one first.
pub fn shells() -> Vec<Shell> {
    let mut v: Vec<Shell> = vec![];
    let mut add = |name: &str, program: &str, arguments: &[&str]| {
        let icon = match name {
            "Git Bash" => "git-branch",
            "WSL" => "container",
            "PowerShell" | "Windows PowerShell" => "square-terminal",
            _ => "terminal",
        };
        if let Some(p) = on_path(program) {
            if !v.iter().any(|s| s.name == name) {
                v.push(Shell { name: name.into(), program: p.to_string_lossy().into_owned(), arguments: arguments.iter().map(|a| a.to_string()).collect(), icon: icon.into(), ..Default::default() });
            }
        }
    };
    if cfg!(windows) {
        add("PowerShell", "pwsh.exe", &["-NoLogo"]);
        add("Windows PowerShell", "powershell.exe", &["-NoLogo"]);
        add("Command Prompt", "cmd.exe", &[]);
        for root in ["ProgramFiles", "LocalAppData"] {
            if let Ok(r) = std::env::var(root) {
                add("Git Bash", &format!("{r}\\Git\\bin\\bash.exe"), &["--login", "-i"]);
                add("Git Bash", &format!("{r}\\Programs\\Git\\bin\\bash.exe"), &["--login", "-i"]);
            }
        }
        add("WSL", "wsl.exe", &[]);
    } else {
        if let Ok(s) = std::env::var("SHELL") {
            let name = Path::new(&s).file_name().unwrap_or_default().to_string_lossy().into_owned();
            add(&name, &s, &[]);
        }
        for s in ["bash", "zsh", "fish", "pwsh", "sh"] {
            add(s, s, &[]);
        }
    }
    v
}

impl App {
    pub fn appearance(&self) -> Appearance {
        let s = &self.settings;
        Appearance {
            font_size: s.terminal_font_size as f32,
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
        [self.explorer.root().map(Path::to_owned), file, chosen, home].into_iter().flatten().find(|p| p.is_dir())
    }

    pub fn show_terminal(&mut self, on: bool) {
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
        let list = self.profiles().0;
        let wanted = self.settings.terminal_default_profile.to_lowercase();
        let shell = shell.or_else(|| list.iter().find(|s| s.name.to_lowercase() == wanted).cloned()).or_else(|| list.first().cloned());
        let Some(shell) = shell else { return self.say("No shell was found on this computer.") };
        let own = Some(PathBuf::from(&shell.folder)).filter(|p| !shell.folder.is_empty() && p.is_dir());
        let folder = folder.or(own).or_else(|| self.terminal_folder());
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut term = Terminal::new(self.appearance(), self.term_theme.clone());
        let k = self.scale();
        if self.term_size.0 > 10.0 {
            term.resize((self.term_size.0 * k) as u32, (self.term_size.1 * k) as u32, k);
        }
        let tab = TermTab { id, term, title: shell.name.clone(), custom_title: String::new(), started_in: folder.clone(), folder, shell, bell: false, problem: None, wrote: None, ready: false, command_at: std::time::SystemTime::now(), seen: Default::default(), offer: vec![], looking: false, wheel: 0.0, scheduled: false };
        self.terminals.push(tab);
        self.terminal = self.terminals.len() - 1;
        self.start_shell(self.terminal);
        if !self.model().get_show_terminal() {
            self.model().set_show_terminal(true);
        }
        self.focus(Place::Terminal);
        self.term_dirty = true;
        self.touch_chrome();
    }

    pub fn start_shell(&mut self, i: usize) {
        let marks = self.settings.terminal_shell_integration;
        let commands = crate::single::write_commands(&self.config);
        let profile = self.profile.clone();
        let claude = self.claude_environment();
        let t = &mut self.terminals[i];
        (t.problem, t.wrote, t.ready) = (None, None, false);
        let id = t.id;
        let version = env!("CARGO_PKG_VERSION");
        let mut environment: Vec<(String, String)> =
            [("TERM_PROGRAM", "EuklidEditor"), ("TERM_PROGRAM_VERSION", version), ("COLORTERM", "truecolor")].map(|(a, b)| (a.into(), b.into())).into();
        if !cfg!(windows) {
            environment.push(("TERM".into(), "xterm-256color".into()));
        }
        // `euklid file` opens in this window, and programs that ask for an editor get a tab of it.
        if let Some(bin) = commands {
            for name in ["EDITOR", "VISUAL"] {
                if std::env::var_os(name).is_none_or(|v| v.is_empty()) {
                    environment.push((name.into(), "euklid-wait".into()));
                }
            }
            let path = std::env::var_os("PATH").unwrap_or_default();
            let all = std::iter::once(bin.clone()).chain(std::env::split_paths(&path).filter(|p| *p != bin));
            if let Ok(p) = std::env::join_paths(all) {
                environment.push(("PATH".into(), p.to_string_lossy().into_owned()));
            }
        }
        if !profile.is_empty() {
            environment.push(("EUKLID_PROFILE".into(), profile));
        }
        environment.extend(claude);
        environment.extend(t.shell.environment.iter().cloned());
        let mut arguments = t.shell.arguments.clone();
        if marks {
            arguments.extend(euklid_core::terminal::profiles::powershell_marks(&t.shell));
        }
        let program = on_path(&t.shell.program).map_or_else(|| t.shell.program.clone(), |p| p.to_string_lossy().into_owned());
        let command = ShellCommand {
            program,
            arguments,
            directory: t.folder.clone(),
            environment,
            removed: vec![],
        };
        let wake = move || {
            let _ = slint::invoke_from_event_loop(move || with(move |a| a.terminal_output(id)));
        };
        if let Err(e) = t.term.start(&command, wake) {
            let text = format!("\r\n\x1b[31m{} could not be started: {e}\x1b[0m\r\n", t.shell.name);
            t.term.feed(text.as_bytes(), &mut vec![]);
        }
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
        for n in notices {
            let t = &mut self.terminals[i];
            match n {
                Notice::Title(s) => t.title = if s.trim().is_empty() { t.shell.name.clone() } else { s },
                Notice::Bell => t.bell = !shown,
                Notice::Directory(d) | Notice::DirectoryUrl(d) => t.folder = reported_folder(&d).filter(|p| p.is_dir()).or(t.folder.take()),
                Notice::Clipboard(s) => self.copy_text(s),
                Notice::Exit(code) => {
                    let text = format!("\r\n\x1b[2m[The shell ended with code {code}. Press Enter to start it again.]\x1b[0m\r\n");
                    t.term.feed(text.as_bytes(), &mut vec![]);
                    self.term_dirty |= shown;
                    self.claude_may_rest();
                }
                Notice::Progress(..) | Notice::CommandEnded(_) => {}
            }
            self.touch_chrome();
        }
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
        let (list, _) = self.profiles();
        let agents = crate::terminal_tools::agent_shells(&list);
        self.shell_icon(list.iter().chain(&agents).nth(n).map_or("", |s| &s.icon))
    }
    pub fn refresh_terminal_tabs(&mut self) {
        let infos = self
            .terminals
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let title = t.label();
                // A path as a title says most at its end.
                let short = title.rsplit(['\\', '/']).next().filter(|s| !s.is_empty() && title.len() > 28).unwrap_or(title);
                TabInfo {
                    title: short.into(),
                    tip: t.folder.as_ref().map_or_else(|| title.to_owned(), |f| format!("{title}\n{}", f.display())).into(),
                    active: i == self.terminal,
                    modified: t.bell,
                    icon: self.shell_icon(&t.shell.icon),
                    has_icon: true,
                    line_icon: true,
                    ..Default::default()
                }
            })
            .collect();
        update_tabs(&self.term_tabs, infos);
        self.model().set_terminal_running(self.terminals.get(self.terminal).is_some_and(|t| t.term.is_running()));
    }

    pub fn select_terminal(&mut self, i: usize) {
        if i < self.terminals.len() {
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
        if t.term.is_running() && t.term.has_running_command() {
            let id = t.id;
            self.confirm("Close the terminal?", "A program is still running in it. Closing the terminal ends it.", &["Close", "Cancel"], move |a, r| {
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
        let busy = self.terminals.iter().filter(|t| Some(t.id) != keep && t.term.is_running() && t.term.has_running_command()).count();
        if busy == 0 {
            return close(self);
        }
        let what = if busy == 1 { "A program is still running in one of them. Closing ends it.".into() } else { format!("Programs are still running in {busy} of them. Closing ends them.") };
        self.confirm("Close the terminals?", &what, &["Close", "Cancel"], move |a, i| {
            if i == Some(0) {
                close(a);
            }
        });
    }
    pub fn drop_terminal(&mut self, i: usize) {
        let mut t = self.terminals.remove(i);
        t.term.stop();
        if self.terminal > i || self.terminal >= self.terminals.len() {
            self.terminal = self.terminal.saturating_sub(1);
        }
        self.claude_may_rest();
        self.term_dirty = true;
        if self.terminals.is_empty() {
            self.show_terminal(false);
        }
        self.touch_chrome();
    }
    /// Ends the shell and keeps the tab with what it wrote.
    pub fn stop_terminal(&mut self) {
        if let Some(t) = self.terminals.get_mut(self.terminal) {
            t.term.stop();
            self.term_dirty = true;
            self.touch_chrome();
        }
    }
    pub fn terminal_more(&mut self, x: f32, y: f32) {
        let on = self.terminals.get(self.terminal).is_some_and(|t| t.term.is_running());
        let short = |id: &str, text: &str| Item::Short(id.into(), text.into());
        let first = if on { short("terminal.stop", "Stop") } else { short("terminal.restart", "Start") };
        self.open_menu(vec![first, short("terminal.restart", "Restart"), short("terminal.clear", "Clear")], x, y);
    }
    pub fn restart_terminal(&mut self) {
        let i = self.terminal;
        if let Some(t) = self.terminals.get_mut(i) {
            t.term.stop();
            let mut fresh = Terminal::new(t.term.appearance().clone(), self.term_theme.clone());
            let k = self.scale();
            fresh.resize((self.term_size.0 * k) as u32, (self.term_size.1 * k) as u32, k);
            self.terminals[i].term = fresh;
            self.start_shell(i);
            self.term_dirty = true;
            self.touch_chrome();
            self.focus(Place::Terminal);
        }
    }

    // ---- Keys and the mouse ----

    /// Keys that stay with the shell although they are shortcuts of the window: what a line editor uses, and everything
    /// while a full-screen program runs. The keys that lead out of the terminal always work.
    pub fn terminal_keeps(&self, name: &str) -> bool {
        const LEAVE: [&str; 5] = ["view.toggleTerminal", "view.focusEditor", "terminal.newTab", "terminal.closeTab", "terminal.toggleMaximized"];
        if LEAVE.iter().any(|id| self.keys.keys.get(*id).is_some_and(|k| k.iter().any(|k| k == name))) {
            return false;
        }
        let full = self.terminals.get(self.terminal).is_some_and(|t| t.term.full_screen_program());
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
        let i = self.terminal;
        let Some(t) = self.terminals.get_mut(i) else { return false };
        if !t.term.is_running() {
            if name == "Enter" {
                self.start_shell(i);
            }
            return true;
        }
        match name.as_str() {
            "Ctrl+C" if t.term.selection().is_some() => {
                let s = t.term.selection().unwrap();
                t.term.clear_selection();
                self.copy_text(s);
            }
            "Ctrl+Shift+C" | "Ctrl+Insert" => {
                if let Some(s) = t.term.selection() {
                    self.copy_text(s);
                }
            }
            "Ctrl+V" | "Ctrl+Shift+V" | "Shift+Insert" => self.terminal_paste(),
            "Ctrl+Shift+A" => t.term.select_all(),
            "Shift+PageUp" => t.term.scroll(Scroll::PageUp),
            "Shift+PageDown" => t.term.scroll(Scroll::PageDown),
            "Shift+Home" => t.term.scroll(Scroll::Top),
            "Shift+End" => t.term.scroll(Scroll::Bottom),
            "Esc" if t.term.selection().is_some() => t.term.clear_selection(),
            _ => {
                let Some(k) = keys::terminal(e, raw) else { return false };
                if matches!(k.key, euklid_term::Key::Named(NamedKey::Enter)) {
                    t.command_started();
                    self.model().set_terminal_offer("".into());
                }
                let Some(t) = self.terminals.get_mut(i) else { return false };
                t.term.scroll(Scroll::Bottom);
                t.term.key(&k);
            }
        }
        self.term_dirty = true;
        self.touch();
        true
    }
    pub fn terminal_typed(&mut self, text: &str) {
        if let Some(t) = self.terminals.get_mut(self.terminal) {
            t.term.set_preedit("");
            t.term.scroll(Scroll::Bottom);
            t.term.text(text);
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
        let Some(t) = self.terminals.get_mut(self.terminal) else { return };
        match t.term.guard(&text) {
            None => t.term.paste(&text),
            Some((lines, bytes)) => {
                let id = t.id;
                let start: String = text.lines().take(6).map(|l| l.chars().take(80).collect::<String>()).collect::<Vec<_>>().join("\n");
                let what = if lines > 1 { format!("Each of the {lines} lines runs as soon as it is pasted.") } else { format!("The text has {bytes} bytes.") };
                self.confirm("Paste into the terminal?", &format!("{what}\n\n{start}"), &["Paste", "Cancel"], move |a, i| {
                    if let (Some(0), Some(t)) = (i, a.terminals.iter_mut().find(|t| t.id == id)) {
                        t.term.paste(&text);
                    }
                    a.focus(Place::Terminal);
                });
            }
        }
    }

    pub fn terminal_resized(&mut self, w: f32, h: f32) {
        self.term_size = (w, h);
        self.term_dirty = true;
        self.touch();
    }
    pub fn terminal_pointer(&mut self, kind: i32, button: i32, x: f32, y: f32, m: KeyboardModifiers) {
        let k = self.scale();
        let mods = keys::mods(&m);
        let clicks = if kind == 0 { self.count_click(x, y) } else { 1 };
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
                        t.term.clear_selection();
                        self.copy_text(s);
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
            t.term.mouse_move(x * k, y.clamp(0.0, height - 1.0) * k, Default::default());
            self.term_dirty = true;
            self.touch();
        }
    }
    pub fn terminal_wheel(&mut self, dy: f32, x: f32, y: f32, m: KeyboardModifiers) {
        if m.control {
            let s = self.settings.terminal_font_size + if dy > 0.0 { 1 } else { -1 };
            self.settings.terminal_font_size = s.clamp(8, 32);
            return self.apply_terminal_look();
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
    pub fn apply_terminal_look(&mut self) {
        let a = self.appearance();
        for t in &mut self.terminals {
            t.term.set_appearance(a.clone());
        }
        self.term_dirty = true;
        self.touch();
        self.save_settings_soon();
    }
    pub fn terminal_profiles(&mut self, x: f32, y: f32) {
        let (list, _) = self.profiles();
        let agents = crate::terminal_tools::agent_shells(&list);
        let first_agent = list.len();
        let mut items: Vec<Item> = list.iter().chain(&agents).enumerate().map(|(i, s)| Item::Text { id: format!("shell:{i}"), text: s.name.clone(), checked: false }).collect();
        if !agents.is_empty() {
            items.insert(first_agent, Item::Line);
        }
        items.push(Item::Line);
        items.push(Item::Command("terminal.openProfiles".into()));
        self.open_menu(items, x, y);
    }
}
