//! The terminal: a real pseudo-terminal, a VT emulator (alacritty's) and our own painting.
//! No web page takes part in it.

mod keys;
mod paint;
mod programs;
mod pty;
mod scan;
mod terminal;

pub use keys::{Key, KeyEvent, Mods, NamedKey};
pub use paint::TermTheme;
pub use pty::{wait_for_closed, Pty, PtyEvent, ShellCommand};
pub use alacritty_terminal::index::Point;
pub use terminal::{OutputLine, Appearance, CursorStyle, MarkKind, Notice, Scroll, Terminal, MOST_PASTED};

#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
mod console_tests;
