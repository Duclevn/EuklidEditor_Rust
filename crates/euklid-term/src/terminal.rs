use crate::keys::{encode, encode_win32, encode_win32_text, Key, KeyEvent};
use crate::paint::TermTheme;
use crate::pty::{Pty, PtyEvent, ShellCommand};
use crate::scan::{Found, Scanner};
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
pub use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, Processor, Rgb};
use euklid_paint::cells::{CellMetrics, CellStyle};
use euklid_core::terminal::agents::Program;
use euklid_paint::with_page_text;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    pub font_size: f32,
    pub line_height: f32,
    pub cursor: CursorStyle,
    pub blink: bool,
    pub scrollback: usize,
    pub win32_input: bool,
    pub paste_guard: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self { font_size: 13.0, line_height: 1.2, cursor: CursorStyle::Block, blink: true, scrollback: 5000, win32_input: true, paste_guard: true }
    }
}

/// What happened in the terminal that the window wants to know.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Notice {
    Title(String),
    Bell,
    /// The shell's directory, as it wrote it.
    Directory(String),
    DirectoryUrl(String),
    /// State (0 none, 1 normal, 2 error, 3 indeterminate, 4 paused) and per cent.
    Progress(u8, u8),
    /// A program put this on the clipboard (OSC 52).
    Clipboard(String),
    CommandEnded(Option<i32>),
    Exit(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkKind {
    /// The prompt has no command that ended after it yet.
    Open,
    Success,
    Failure,
}

/// A prompt, by the number its line has since the terminal started.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub line: i64,
    pub kind: MarkKind,
}

#[derive(Clone, Default)]
pub(crate) struct Events(Rc<RefCell<VecDeque<Event>>>);

impl EventListener for Events {
    fn send_event(&self, e: Event) {
        self.0.borrow_mut().push_back(e);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Size {
    columns: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

pub struct Terminal {
    pub(crate) term: Term<Events>,
    parser: Processor,
    scanner: Scanner,
    events: Events,
    pty: Option<Pty>,
    size: Size,
    /// Lines that left the scrollback for good.
    trimmed: i64,
    pub(crate) marks: Vec<Mark>,
    /// Where the output of the running or last command starts.
    pub(crate) command: Option<i64>,
    /// A command was started and its end was not reported yet.
    running: bool,
    win32: bool,
    pub(crate) look: Appearance,
    pub(crate) theme: Rc<TermTheme>,
    pub(crate) scale: f32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) cell: CellMetrics,
    pub(crate) cell_w: f32,
    pub(crate) cell_h: f32,
    pub(crate) focused: bool,
    pub(crate) blink_off: bool,
    pub(crate) matches: Vec<Match>,
    pub(crate) current_match: usize,
    pub(crate) preedit: String,
    /// The link under the mouse with Ctrl down.
    pub(crate) hover: Option<Match>,
    mouse_down: Option<u8>,
    mouse_last: Point,
    selecting: bool,
    exited: bool,
    /// Something was typed since the last Enter.
    half_typed: bool,
    /// The program left too much unread to take what was typed or pasted last.
    refused: std::cell::Cell<bool>,
    /// The selection is a place that was shown, not one the user made.
    shown_range: bool,
    /// What came from the console, for the tests that look at it.
    #[cfg(test)]
    pub(crate) recorded: Option<Vec<u8>>,
    /// What went to the program.
    #[cfg(test)]
    pub(crate) said: RefCell<Vec<u8>>,
}

/// A line of the output, with the cell of each character.
pub struct OutputLine {
    pub text: String,
    cells: Vec<(usize, Point)>,
    end: Line,
}
impl OutputLine {
    /// The cell of the character at (or around) a byte of the text.
    pub fn cell(&self, byte: usize) -> Point {
        self.cells[self.cells.partition_point(|c| c.0 <= byte).saturating_sub(1)].1
    }
    /// Where the character of a cell starts in the text.
    pub fn byte(&self, p: Point) -> usize {
        self.cells.get(self.cells.partition_point(|c| c.1 <= p).saturating_sub(1)).map_or(0, |c| c.0)
    }
}

/// What Windows Terminal's reset without erasing undoes: the main screen, no mouse, paste or focus reports, usual cursor keys
/// and keypad, a visible cursor in the user's shape, plain colors, and no whole key events (a new console asks for them again).
const PROGRAM_LEFT: &str = "\x1b[?2026l\x1b[?1049l\x1b[?1047l\x1b[?47l\x1b[?9l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l\x1b[?2004l\x1b[?1004l\x1b[?1l\x1b>\x1b[?25h\x1b[0 q\x1b7\x1b[r\x1b8\x1b[<99u\x1b[0m\x1b[?9001l";
/// More of a paste is asked about, or goes no further.
const PASTE_ASKS: usize = 5 * 1024;
pub const MOST_PASTED: usize = 1 << 20;

const SLACK: usize = 4096;
/// Fed at once: fewer line breaks than `SLACK`.
const BITE: usize = 4096;
/// Left of the text; the other sides have half of it.
pub(crate) const PADDING: f32 = 8.0;
/// The room of the scroll bar.
const SCROLL_BAR: f32 = 14.0;

impl Terminal {
    pub fn new(look: Appearance, theme: Rc<TermTheme>) -> Self {
        let events = Events::default();
        let size = Size { columns: 80, rows: 24 };
        let mut term = Term::new(config(&look), &size, events.clone());
        // The console host of Windows knows its own screen only, and names the row of its cursor after each change.
        term.pulls_history = !cfg!(windows);
        let mut t = Self {
            term,
            parser: Processor::new(),
            scanner: Scanner::default(),
            events,
            pty: None,
            size,
            trimmed: 0,
            marks: vec![],
            command: None,
            running: false,
            win32: false,
            look,
            theme,
            scale: 1.0,
            width: 1,
            height: 1,
            cell: CellMetrics::default(),
            cell_w: 8.0,
            cell_h: 16.0,
            focused: false,
            blink_off: false,
            matches: vec![],
            current_match: 0,
            preedit: String::new(),
            hover: None,
            mouse_down: None,
            mouse_last: Point::new(Line(-1), Column(0)),
            selecting: false,
            exited: false,
            half_typed: false,
            refused: Default::default(),
            shown_range: false,
            #[cfg(test)]
            recorded: None,
            #[cfg(test)]
            said: Default::default(),
        };
        t.measure();
        t
    }

    pub fn start(&mut self, command: &ShellCommand, wake: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
        self.pty = Some(Pty::start(command, self.size.columns as u16, self.size.rows as u16, wake)?);
        self.exited = false;
        Ok(())
    }
    pub fn stop(&mut self) {
        self.pty = None;
        self.exited = true;
        self.running = false;
    }
    /// Undoes what a program that ended left behind (its own screen, the mouse, the shape of the cursor) and writes a line
    /// of the window: `[process stopped]`.
    pub fn say_ended(&mut self, text: &str) {
        self.feed(format!("{PROGRAM_LEFT}\r\n{text}\r\n").as_bytes(), &mut vec![]);
    }
    /// Pushes what is shown into the scrollback. A new console begins at the top left of an empty screen and counts its rows
    /// from there.
    pub fn fresh_screen(&mut self) {
        let lines = "\r\n".repeat(self.size.rows);
        self.feed(format!("{PROGRAM_LEFT}{lines}\x1b[H").as_bytes(), &mut vec![]);
        self.half_typed = false;
    }
    pub fn is_running(&self) -> bool {
        self.pty.is_some() && !self.exited
    }
    pub fn process_id(&self) -> Option<u32> {
        self.pty.as_ref().and_then(Pty::process)
    }
    /// Whether the shell runs a program now, as far as its marks or the system tell.
    pub fn has_running_command(&self) -> bool {
        self.is_running() && self.pty.as_ref().is_some_and(Pty::has_running_command)
    }

    // ---- Look and size ----

    pub(crate) fn style(&self) -> CellStyle {
        CellStyle::terminal(self.look.font_size * self.scale)
    }
    fn measure(&mut self) {
        let size = self.look.font_size * self.scale;
        self.cell = with_page_text(|t| t.cell_metrics(euklid_paint::FontKind::Terminal, size));
        self.cell_w = self.cell.width.max(1.0);
        // As a browser measures a font: whole pixels above and below the baseline.
        self.cell_h = ((self.cell.ascent.round() + self.cell.descent.round()) * self.look.line_height).floor().max(1.0);
        self.fit();
    }
    pub fn set_theme(&mut self, t: Rc<TermTheme>) {
        self.theme = t;
    }
    pub fn appearance(&self) -> &Appearance {
        &self.look
    }
    pub fn set_appearance(&mut self, a: Appearance) {
        self.term.set_options(config(&a));
        self.look = a;
        self.measure();
    }
    pub fn fonts_changed(&mut self) {
        self.measure();
    }
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        self.width = width.max(1);
        self.height = height.max(1);
        if self.scale != scale {
            self.scale = scale;
            self.measure();
        } else {
            self.fit();
        }
    }
    /// Where the first cell begins: from the left, from the top.
    pub(crate) fn inset(&self) -> (f32, f32) {
        ((PADDING * self.scale).round(), (PADDING * 0.5 * self.scale).round())
    }
    fn fit(&mut self) {
        let (left, pad) = self.inset();
        let right = pad + (SCROLL_BAR * self.scale).round();
        let size = Size {
            columns: (((self.width as f32 - left - right) / self.cell_w) as usize).clamp(2, 1000),
            rows: (((self.height as f32 - 2.0 * pad) / self.cell_h) as usize).clamp(1, 500),
        };
        if size == self.size {
            return;
        }
        let logical = (size.columns != self.size.columns).then(|| self.logical_marks());
        self.size = size;
        self.term.resize(size);
        if let Some(l) = logical {
            self.restore_marks(l);
        }
        self.matches.clear();
        if let Some(p) = &mut self.pty {
            p.resize(size.columns as u16, size.rows as u16);
        }
    }
    pub fn columns_rows(&self) -> (usize, usize) {
        (self.size.columns, self.size.rows)
    }
    pub fn set_focused(&mut self, on: bool) {
        if self.focused != on {
            self.focused = on;
            self.blink_off = false;
            if self.term.mode().contains(TermMode::FOCUS_IN_OUT) {
                self.write(if on { "\x1b[I" } else { "\x1b[O" });
            }
        }
    }
    /// The cursor's blinking: true when the picture changes.
    pub fn set_blink(&mut self, off: bool) -> bool {
        let off = off && self.focused && self.look.blink && self.term.mode().contains(TermMode::SHOW_CURSOR);
        std::mem::replace(&mut self.blink_off, off) != off
    }

    // ---- Lines counted from the start ----

    pub(crate) fn absolute(&self, l: Line) -> i64 {
        self.trimmed + self.term.grid().history_size() as i64 + l.0 as i64
    }
    pub(crate) fn line_of(&self, absolute: i64) -> Line {
        Line((absolute - self.trimmed - self.term.grid().history_size() as i64) as i32)
    }
    /// Marks as counts of whole lines, which stay the same when lines wrap anew.
    fn logical_marks(&self) -> Vec<(i64, Vec<usize>)> {
        let g = self.term.grid();
        let last = Column(g.columns() - 1);
        let top = -(g.history_size() as i32);
        let mut wanted: Vec<(i64, usize)> = self.marks.iter().enumerate().map(|(i, m)| (m.line, i)).collect();
        if let Some(c) = self.command {
            wanted.push((c, usize::MAX));
        }
        wanted.sort();
        let mut out: Vec<(i64, Vec<usize>)> = vec![];
        let mut n = 0i64;
        let mut w = wanted.into_iter().peekable();
        for l in top..g.screen_lines() as i32 {
            let a = self.absolute(Line(l));
            while let Some(&(line, i)) = w.peek() {
                if line > a {
                    break;
                }
                out.push((n, vec![i]));
                w.next();
            }
            if !g[Line(l)][last].flags.contains(Flags::WRAPLINE) {
                n += 1;
            }
        }
        out
    }
    fn restore_marks(&mut self, logical: Vec<(i64, Vec<usize>)>) {
        let g = self.term.grid();
        let last = Column(g.columns() - 1);
        let top = -(g.history_size() as i32);
        let mut w = logical.into_iter().peekable();
        let mut placed = vec![];
        let mut n = 0i64;
        let mut start = true;
        for l in top..g.screen_lines() as i32 {
            if start {
                while w.peek().is_some_and(|x| x.0 <= n) {
                    placed.push((self.absolute(Line(l)), w.next().unwrap().1[0]));
                }
            }
            start = !g[Line(l)][last].flags.contains(Flags::WRAPLINE);
            n += start as i64;
        }
        for (line, i) in placed {
            match self.marks.get_mut(i) {
                Some(m) => m.line = line,
                None => self.command = Some(line),
            }
        }
    }

    // ---- Output ----

    /// Takes in what the shell wrote, for at most `budget`. Returns whether anything changed and
    /// whether more is waiting.
    pub fn process(&mut self, budget: Duration, notices: &mut Vec<Notice>) -> (bool, bool) {
        let start = Instant::now();
        let mut changed = false;
        let mut more = false;
        while let Some(e) = self.pty.as_ref().and_then(Pty::try_read) {
            changed = true;
            match e {
                PtyEvent::Output(b) => {
                    #[cfg(test)]
                    if let Some(r) = &mut self.recorded {
                        r.extend_from_slice(&b);
                    }
                    self.feed(&b, notices)
                }
                PtyEvent::Exit(code) => {
                    self.exited = true;
                    self.running = false;
                    notices.push(Notice::Exit(code));
                }
            }
            if start.elapsed() > budget {
                more = true;
                break;
            }
        }
        // A program that began an update and did not end it in time.
        if self.parser.sync_timeout().sync_timeout().is_some_and(|t| t <= Instant::now()) {
            self.parser.stop_sync(&mut self.term);
            changed = true;
        }
        if changed {
            self.matches.clear();
        }
        (changed, more)
    }
    /// When a held-back update has to be shown at the latest.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// Output from the shell (or a test).
    pub fn feed(&mut self, bytes: &[u8], notices: &mut Vec<Notice>) {
        let mut found = vec![];
        self.scanner.feed(bytes, |i, f| found.push((i, f)));
        let mut from = 0;
        for (i, f) in found {
            self.advance(&bytes[from..i]);
            from = i;
            self.note(f, notices);
        }
        self.advance(&bytes[from..]);
        self.answer(notices);
    }

    fn advance(&mut self, bytes: &[u8]) {
        for b in bytes.chunks(BITE) {
            self.parser.advance(&mut self.term, b);
            let limit = self.look.scrollback;
            let n = self.term.grid().history_size();
            if n > limit + SLACK / 2 && !self.term.mode().contains(TermMode::ALT_SCREEN) {
                self.term.grid_mut().update_history(limit);
                self.term.grid_mut().update_history(limit + SLACK * 2);
                self.trimmed += (n - limit) as i64;
                let top = self.trimmed;
                self.marks.retain(|m| m.line >= top);
            }
        }
    }

    fn note(&mut self, f: Found, notices: &mut Vec<Notice>) {
        let here = self.absolute(self.term.grid().cursor.point.line);
        match f {
            Found::DirectoryUrl(u) => notices.push(Notice::DirectoryUrl(u)),
            Found::Directory(d) => notices.push(Notice::Directory(d)),
            Found::Progress(s, v) => notices.push(Notice::Progress(s, v)),
            Found::PromptStart => {
                self.running = false;
                if self.marks.last().is_none_or(|m| m.line != here) {
                    self.marks.push(Mark { line: here, kind: MarkKind::Open });
                }
                if self.marks.len() > 4000 {
                    self.marks.remove(0);
                }
            }
            Found::CommandLine => {}
            Found::CommandRuns => {
                self.running = true;
                self.command = Some(here);
            }
            Found::CommandEnd(code) => {
                let was = std::mem::take(&mut self.running) || self.command.is_some();
                if let Some(m) = self.marks.last_mut() {
                    m.kind = match code {
                        Some(0) => MarkKind::Success,
                        Some(_) => MarkKind::Failure,
                        None => MarkKind::Open,
                    };
                }
                if was {
                    notices.push(Notice::CommandEnded(code));
                }
            }
            Found::Win32Input(on) => self.win32 = on,
            Found::Cleared(history) => {
                // What the command writes starts at the top of the screen now, and no prompt is left on it.
                let top = self.absolute(Line(0));
                self.command = self.command.map(|_| top);
                self.marks.retain(|m| !history && m.line < top);
            }
        }
    }

    /// What the emulator asks of its surroundings.
    fn answer(&mut self, notices: &mut Vec<Notice>) {
        loop {
            let Some(e) = self.events.0.borrow_mut().pop_front() else { break };
            match e {
                Event::Title(t) => notices.push(Notice::Title(clean_title(&t))),
                Event::ResetTitle => notices.push(Notice::Title(String::new())),
                Event::Bell => notices.push(Notice::Bell),
                Event::ClipboardStore(_, t) => notices.push(Notice::Clipboard(t)),
                Event::PtyWrite(t) => drop(self.write(t)),
                Event::ColorRequest(i, f) => {
                    let c = self.theme.index(i);
                    let _ = self.write(f(Rgb { r: c.r, g: c.g, b: c.b }));
                }
                Event::TextAreaSizeRequest(f) => {
                    let s = WindowSize {
                        num_lines: self.size.rows as u16,
                        num_cols: self.size.columns as u16,
                        cell_width: self.cell_w as u16,
                        cell_height: self.cell_h as u16,
                    };
                    self.write(f(s));
                }
                // Reading the clipboard is not given to programs.
                _ => {}
            }
        }
    }

    // ---- Input ----

    /// Bytes for the program, as they are.
    pub fn write(&self, b: impl Into<Vec<u8>>) -> bool {
        let b = b.into();
        #[cfg(test)]
        self.said.borrow_mut().extend_from_slice(&b);
        self.pty.as_ref().is_some_and(|p| p.write(b))
    }
    /// The same for what the user typed.
    fn send(&self, b: impl Into<Vec<u8>>) {
        if !self.write(b) {
            self.refused.set(true);
        }
    }
    /// Whether something typed since the last call was not taken.
    pub fn take_refused(&self) -> bool {
        self.refused.take()
    }
    fn typed(&mut self) {
        self.blink_off = false;
        self.term.scroll_display(Scroll::Bottom);
        self.clear_selection();
    }
    fn windows_keys(&self) -> bool {
        self.win32 && self.look.win32_input
    }
    /// A key press, sent the way the program asked for.
    pub fn key(&mut self, e: &KeyEvent) {
        let b = if self.windows_keys() { encode_win32(e) } else { encode(e, *self.term.mode()) };
        if b.is_empty() {
            return;
        }
        let enter = e.key == Key::Named(crate::NamedKey::Enter);
        if enter && e.mods == crate::Mods::default() {
            self.command_typed();
        }
        // Ctrl+C ends a line too.
        let ends = enter || e.mods == crate::Mods { ctrl: true, ..Default::default() } && matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("c"));
        self.half_typed = !ends;
        self.typed();
        self.send(b);
    }
    /// Shift+Enter: the key itself for PowerShell's line editor, a new line for everything else. The console makes a plain Enter
    /// of the key for programs that read text (an agent's prompt), which would send the message.
    pub fn shift_enter(&mut self, at_powershell_prompt: bool) {
        self.typed();
        self.half_typed = true;
        let key = KeyEvent::named(crate::NamedKey::Enter, crate::Mods { shift: true, ..Default::default() });
        if !at_powershell_prompt {
            self.send("\n");
        } else if self.windows_keys() {
            self.send(encode_win32(&key));
        } else {
            self.send("\r");
        }
    }
    fn command_typed(&mut self) {
        if !self.term.mode().contains(TermMode::ALT_SCREEN) {
            self.mark_command();
        }
    }
    /// Text typed or committed by an input method.
    pub fn text(&mut self, t: &str) {
        self.preedit.clear();
        self.half_typed = true;
        self.typed();
        let b = if self.windows_keys() { encode_win32_text(t) } else { t.as_bytes().to_vec() };
        self.send(b);
    }
    /// Notes that a command starts on the line of the cursor: its output comes after it.
    pub fn mark_command(&mut self) {
        self.command = Some(self.absolute(self.term.grid().cursor.point.line) + 1);
    }
    pub fn set_preedit(&mut self, t: &str) {
        self.preedit = t.into();
    }

    /// What a paste from the clipboard gives: one line loses the white space and line breaks at its end, so that a copied
    /// command waits at the prompt.
    pub fn trimmed_paste(text: &str) -> &str {
        if pasted_lines(text) == 1 { text.trim_end() } else { text }
    }
    /// Whether a paste should be asked about first: lines and bytes. A shell that marks pasted
    /// text takes anything, and so does a full-screen program.
    pub fn guard(&self, text: &str) -> Option<(usize, usize)> {
        if !self.look.paste_guard || self.term.mode().intersects(TermMode::BRACKETED_PASTE | TermMode::ALT_SCREEN) {
            return None;
        }
        let lines = pasted_lines(text);
        (lines > 1 || text.len() > PASTE_ASKS).then_some((lines.max(1), text.len()))
    }
    pub fn paste(&mut self, text: &str) {
        // No escape can end the marks early, and line breaks are what Enter sends.
        let t = text.replace('\x1b', "").replace("\r\n", "\r").replace('\n', "\r");
        if t.is_empty() {
            return;
        }
        if t.contains('\r') {
            self.command_typed();
        }
        self.typed();
        self.half_typed = !t.ends_with('\r');
        self.send(if self.term.mode().contains(TermMode::BRACKETED_PASTE) { format!("\x1b[200~{t}\x1b[201~") } else { t });
    }

    /// Types a text of the window as it stands; a line break in it is Enter.
    pub fn type_in(&mut self, text: &str) {
        self.half_typed = !text.ends_with('\r');
        if text.contains('\r') {
            self.command_typed();
        }
        self.typed();
        self.send(text);
    }

    /// A full-screen program runs, or one that reads the mouse: it keeps its keys.
    pub fn full_screen_program(&self) -> bool {
        self.term.mode().intersects(TermMode::ALT_SCREEN | TermMode::MOUSE_MODE)
    }
    pub fn wants_mouse(&self) -> bool {
        self.term.mode().intersects(TermMode::MOUSE_MODE)
    }

    // ---- The mouse ----

    /// The cell at a point of the view, and which half of it.
    pub fn cell_at(&self, x: f32, y: f32) -> (Point, Side) {
        let (left, pad) = self.inset();
        let cx = ((x - left) / self.cell_w).max(0.0);
        let row = (((y - pad) / self.cell_h).max(0.0) as usize).min(self.size.rows - 1);
        let col = (cx as usize).min(self.size.columns - 1);
        let side = if cx - col as f32 > 0.5 { Side::Right } else { Side::Left };
        (Point::new(Line(row as i32 - self.term.grid().display_offset() as i32), Column(col)), side)
    }
    /// Tells the program about a button: 0 left, 1 middle, 2 right, 64 and 65 the wheel.
    fn report(&self, button: u8, p: Point, down: bool, motion: bool, mods: crate::Mods) {
        let row = p.line.0 + self.term.grid().display_offset() as i32;
        if row < 0 {
            return;
        }
        let code = button + 4 * mods.shift as u8 + 8 * mods.alt as u8 + 16 * mods.ctrl as u8 + if motion { 32 } else { 0 };
        if self.term.mode().contains(TermMode::SGR_MOUSE) {
            self.write(format!("\x1b[<{code};{};{}{}", p.column.0 + 1, row + 1, if down { 'M' } else { 'm' }));
        } else if p.column.0 < 223 && row < 223 {
            let code = if down { code } else { code & !3 | 3 };
            self.write(vec![0x1b, b'[', b'M', 32 + code, 33 + p.column.0 as u8, 33 + row as u8]);
        }
    }
    /// A press. With Shift, or when no program reads the mouse, it selects.
    pub fn mouse_down(&mut self, x: f32, y: f32, button: u8, clicks: u32, mods: crate::Mods) {
        let (p, side) = self.cell_at(x, y);
        if self.wants_mouse() && !mods.shift {
            self.mouse_down = Some(button);
            self.mouse_last = p;
            self.report(button, p, true, false, mods);
            return;
        }
        if button != 0 {
            return;
        }
        if mods.shift && self.term.selection.is_some() {
            if let Some(s) = &mut self.term.selection {
                s.update(p, side);
            }
        } else {
            let ty = match clicks {
                2 => SelectionType::Semantic,
                3 => SelectionType::Lines,
                _ if mods.alt => SelectionType::Block,
                _ => SelectionType::Simple,
            };
            self.term.selection = Some(Selection::new(ty, p, side));
        }
        self.selecting = true;
        self.shown_range = false;
    }
    pub fn mouse_move(&mut self, x: f32, y: f32, mods: crate::Mods) {
        if self.selecting {
            let pad = self.inset().1;
            if y < pad {
                self.term.scroll_display(Scroll::Delta(1));
            } else if y > self.height as f32 - pad {
                self.term.scroll_display(Scroll::Delta(-1));
            }
        }
        let (p, side) = self.cell_at(x, y);
        if self.selecting {
            if let Some(s) = &mut self.term.selection {
                s.update(p, side);
            }
            return;
        }
        if p == self.mouse_last {
            return;
        }
        let mode = *self.term.mode();
        if mods.shift || !(mode.contains(TermMode::MOUSE_MOTION) || (mode.contains(TermMode::MOUSE_DRAG) && self.mouse_down.is_some())) {
            return;
        }
        self.mouse_last = p;
        self.report(self.mouse_down.unwrap_or(3), p, true, true, mods);
    }
    pub fn mouse_up(&mut self, x: f32, y: f32, button: u8, mods: crate::Mods) {
        if std::mem::take(&mut self.selecting) {
            if self.term.selection.as_ref().is_some_and(|s| s.is_empty()) {
                self.term.selection = None;
            }
            return;
        }
        if self.mouse_down.take().is_some() {
            let p = self.cell_at(x, y).0;
            self.report(button, p, false, false, mods);
        }
    }
    pub fn is_selecting(&self) -> bool {
        self.selecting
    }
    /// The wheel, in lines (up is positive).
    pub fn wheel(&mut self, x: f32, y: f32, lines: i32, mods: crate::Mods) {
        if lines == 0 {
            return;
        }
        let mode = *self.term.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !mods.shift {
            let p = self.cell_at(x, y).0;
            for _ in 0..lines.unsigned_abs().min(20) {
                self.report(if lines > 0 { 64 } else { 65 }, p, true, false, mods);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !mods.shift {
            let k = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => "\x1bOA",
                (true, false) => "\x1b[A",
                (false, true) => "\x1bOB",
                (false, false) => "\x1b[B",
            };
            self.write(k.repeat(lines.unsigned_abs().min(20) as usize));
        } else {
            self.term.scroll_display(Scroll::Delta(lines));
        }
    }

    // ---- Scrolling ----

    pub fn scroll(&mut self, s: Scroll) {
        self.term.scroll_display(s);
    }
    /// Lines above the screen, and how far up the view is.
    pub fn scroll_state(&self) -> (usize, usize) {
        (self.term.grid().history_size(), self.term.grid().display_offset())
    }
    pub fn scroll_to_offset(&mut self, offset: usize) {
        let d = offset as i32 - self.term.grid().display_offset() as i32;
        self.term.scroll_display(Scroll::Delta(d));
    }
    /// To the prompt before (or after) the top of the view; after the last one, to the end. `false` when there is none that way.
    pub fn walk_marks(&mut self, forward: bool) -> bool {
        if self.marks.is_empty() || self.full_screen_program() {
            return false;
        }
        let top = self.absolute(Line(-(self.term.grid().display_offset() as i32)));
        let m = if forward { self.marks.iter().find(|m| m.line > top) } else { self.marks.iter().rev().find(|m| m.line < top) };
        match m.map(|m| m.line) {
            Some(line) => {
                let up = -(self.line_of(line).0);
                self.scroll_to_offset(up.max(0) as usize);
            }
            None if forward => self.scroll(Scroll::Bottom),
            None => return false,
        }
        true
    }
    /// Forgets everything but the line of the cursor, which becomes the first.
    pub fn clear(&mut self) {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        self.clear_selection();
        self.matches.clear();
        let (at, rows) = (self.term.grid().cursor.point.line, self.size.rows as i32);
        let g = self.term.grid_mut();
        if at.0 > 0 {
            g.scroll_up(&(Line(0)..Line(rows)), at.0 as usize);
        }
        g.cursor.point.line = Line(0);
        if rows > 1 {
            g.reset_region(Line(1)..Line(rows));
        }
        g.clear_history();
        self.trimmed = 0;
        self.marks.clear();
        self.command = self.command.map(|_| 1);
        self.term.scroll_display(Scroll::Bottom);
        if let Some(p) = &self.pty {
            p.clear();
        }
    }

    // ---- Text ----

    pub fn selection(&self) -> Option<String> {
        self.term.selection_to_string().filter(|s| !s.is_empty())
    }
    pub fn clear_selection(&mut self) {
        self.term.selection = None;
        self.shown_range = false;
    }
    /// A selection that the user made. A place that was shown is none: Ctrl+C still interrupts.
    pub fn own_selection(&self) -> Option<String> {
        self.selection().filter(|_| !self.shown_range)
    }
    pub fn select_all(&mut self) {
        let g = self.term.grid();
        let (a, b) = (Point::new(g.topmost_line(), Column(0)), Point::new(g.bottommost_line(), g.last_column()));
        let mut s = Selection::new(SelectionType::Simple, a, Side::Left);
        s.update(b, Side::Right);
        self.term.selection = Some(s);
    }
    pub(crate) fn text_between(&self, from: Line, to: Line) -> String {
        let g = self.term.grid();
        if from > to {
            return String::new();
        }
        let t = self.term.bounds_to_string(Point::new(from, Column(0)), Point::new(to, g.last_column()));
        t.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim_end().to_string()
    }
    /// Everything there is, scrollback included.
    pub fn all_text(&self) -> String {
        let g = self.term.grid();
        self.text_between(g.topmost_line(), g.bottommost_line())
    }
    pub fn screen_text(&self) -> String {
        self.text_between(Line(0), self.term.grid().bottommost_line())
    }
    /// What the last command wrote.
    pub fn last_output(&self) -> Option<String> {
        let g = self.term.grid();
        let from = self.line_of(self.command?).max(g.topmost_line());
        let end = self.marks.iter().rev().find(|m| Some(m.line) > self.command).map(|m| self.line_of(m.line) - 1);
        let t = self.text_between(from, end.unwrap_or(g.bottommost_line()).min(g.bottommost_line()));
        (!t.is_empty()).then_some(t)
    }
    /// The text of the line with the cursor.
    pub fn cursor_line(&self) -> String {
        self.line_at(self.term.grid().cursor.point).text.trim_end().to_owned()
    }
    /// The whole line of text (its wrapped rows joined) around a cell.
    pub fn line_at(&self, p: Point) -> OutputLine {
        let start = self.term.line_search_left(p);
        let end = self.term.line_search_right(p);
        let mut text = String::new();
        let mut cells = vec![];
        let mut q = start;
        let g = self.term.grid();
        // A line without an end (a program that writes no line break) is read in part.
        while q <= end && text.len() < 16 * 1024 {
            let c = &g[q];
            if !c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                cells.push((text.len(), q));
                text.push(c.c);
                text.extend(c.zerowidth().into_iter().flatten());
            }
            if q.column == g.last_column() {
                q = Point::new(q.line + 1, Column(0));
            } else {
                q.column += 1;
            }
        }
        text.truncate(text.trim_end().len());
        OutputLine { text, cells, end: end.line }
    }
    /// The lines that the last command wrote (everything when none was run), the newest `most` rows of them.
    pub fn output_lines(&self, most: usize) -> Vec<OutputLine> {
        let g = self.term.grid();
        let mut at = self.command.map_or(g.topmost_line(), |c| self.line_of(c)).max(g.topmost_line());
        let wraps = |l: Line| l >= g.topmost_line() && g[l][g.last_column()].flags.contains(Flags::WRAPLINE);
        // The command itself may go on below the row where Enter was pressed; it names files too.
        while self.command.is_some() && at <= g.bottommost_line() && wraps(at - 1) {
            at += 1;
        }
        at = at.max(g.bottommost_line() - most as i32);
        let mut lines = vec![];
        while at <= g.bottommost_line() {
            let l = self.line_at(Point::new(at, Column(0)));
            at = l.end + 1;
            if !l.text.is_empty() {
                lines.push(l);
            }
        }
        lines
    }
    /// The number a line keeps while the output goes on.
    pub fn number_of(&self, p: Point) -> i64 {
        self.absolute(p.line)
    }
    /// Selects cells and shows them in the middle of the view.
    pub fn show_range(&mut self, from: Point, to: Point) {
        let mut s = Selection::new(SelectionType::Simple, from, Side::Left);
        s.update(to, Side::Right);
        self.term.selection = Some(s);
        self.shown_range = true;
        let rows = self.term.screen_lines() as i32;
        self.scroll_to_offset((rows / 2 - from.line.0).max(0) as usize);
    }
    /// Whether the shell waits at a prompt with nothing typed: only then may the window type a command unasked.
    pub fn at_empty_prompt(&self) -> bool {
        if self.half_typed || self.full_screen_program() {
            return false;
        }
        let g = self.term.grid();
        let at = g.cursor.point;
        let row = |a: usize, b: usize| (a..b).map(|c| g[at.line][Column(c)].c).collect::<String>();
        euklid_core::terminal::links::is_empty_prompt(&row(0, at.column.0), &row(at.column.0, g.columns()))
    }
    /// The programs that the shell started and that run now.
    pub fn programs(&self) -> Vec<Program> {
        self.process_id().filter(|_| self.is_running()).map(crate::programs::started_by).unwrap_or_default()
    }
    /// The address of an OSC 8 link at a cell.
    pub fn hyperlink_at(&self, p: Point) -> Option<String> {
        self.term.grid()[p].hyperlink().map(|h| h.uri().to_string())
    }
    /// Marks cells as the link under the mouse; `None` for none.
    pub fn set_hover(&mut self, m: Option<Match>) -> bool {
        std::mem::replace(&mut self.hover, m.clone()) != m
    }

    // ---- Find ----

    /// Finds a text or a regular expression everywhere, at most a thousand places; returns how many. `None` for an expression
    /// that can't be read.
    pub fn find(&mut self, text: &str, case: bool, word: bool, regex: bool) -> Option<usize> {
        self.matches.clear();
        if text.is_empty() {
            return Some(0);
        }
        let mut pattern = String::from(if case { "(?-i)" } else { "(?i)" });
        if word {
            pattern.push_str(r"\b(?:");
        }
        for c in text.chars() {
            if !regex && !c.is_alphanumeric() && c != ' ' && c.is_ascii() {
                pattern.push('\\');
            }
            pattern.push(c);
        }
        if word {
            pattern.push_str(r")\b");
        }
        let mut r = RegexSearch::new(&pattern).ok()?;
        let g = self.term.grid();
        let (a, b) = (Point::new(g.topmost_line(), Column(0)), Point::new(g.bottommost_line(), g.last_column()));
        self.matches = RegexIter::new(a, b, Direction::Right, &self.term, &mut r).take(1000).collect();
        self.current_match = self.matches.len().saturating_sub(1);
        if !self.matches.is_empty() {
            self.show_match();
        }
        Some(self.matches.len())
    }
    pub fn match_count(&self) -> usize {
        self.matches.len()
    }
    /// The current match, counted from 0.
    pub fn match_at(&self) -> usize {
        self.current_match
    }
    pub fn find_next(&mut self, forward: bool) -> usize {
        let n = self.matches.len();
        if n > 0 {
            self.current_match = (self.current_match + if forward { 1 } else { n - 1 }) % n;
            self.show_match();
        }
        self.current_match
    }
    pub fn end_find(&mut self) {
        self.matches.clear();
    }
    fn show_match(&mut self) {
        let p = *self.matches[self.current_match].start();
        self.term.scroll_to_point(p);
    }

    pub(crate) fn cursor_shape(&self) -> CursorShape {
        let s = self.term.cursor_style();
        s.shape
    }
}

/// One line without control characters, or those that turn the reading direction.
fn clean_title(t: &str) -> String {
    t.chars().take(256).filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect::<String>().trim().to_owned()
}

/// The lines a paste would run: the line breaks inside it, not those at its end.
pub fn pasted_lines(text: &str) -> usize {
    let t = text.trim_end_matches(['\n', '\r']);
    if t.is_empty() { 0 } else { 1 + t.replace("\r\n", "\n").matches(['\n', '\r']).count() }
}

fn config(a: &Appearance) -> Config {
    Config {
        // More than is kept: `advance` trims, so that it knows how many lines went.
        scrolling_history: a.scrollback + SLACK * 2,
        default_cursor_style: alacritty_terminal::vte::ansi::CursorStyle {
            shape: match a.cursor {
                CursorStyle::Block => CursorShape::Block,
                CursorStyle::Bar => CursorShape::Beam,
                CursorStyle::Underline => CursorShape::Underline,
            },
            blinking: a.blink,
        },
        kitty_keyboard: true,
        osc52: Osc52::OnlyCopy,
        ..Default::default()
    }
}
