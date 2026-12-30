//! What a pane can show that is not a page of text: a PDF, a picture, a drawing.
use crate::Action;
use euklid_core::find::Finder;
use euklid_paint::{Canvas, Color};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

/// From where Find looks, and to where it went: more letters are looked for from the same place, not from the last match.
#[derive(Default)]
pub(crate) struct Origin(Option<(f64, f64)>);
impl Origin {
    /// The place to look from, when the view stands at `now`. A view that was moved since begins anew.
    pub(crate) fn of(&mut self, now: f64) -> f64 {
        let from = self.0.filter(|o| o.1 == now).map_or(now, |o| o.0);
        self.0 = Some((from, now));
        from
    }
    pub(crate) fn went(&mut self, to: f64) {
        if let Some(o) = &mut self.0 {
            o.1 = to;
        }
    }
    pub(crate) fn forget(&mut self) {
        self.0 = None;
    }
}

/// Called from other threads when there is something new to paint.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Colors {
    pub surface: Color,
    pub foreground: Color,
    pub accent: Color,
    pub error: Color,
    pub light: Color,
    pub dark: Color,
    pub checker: (Color, Color),
    pub data: DataColors,
}

/// What tables and trees are drawn with.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DataColors {
    pub background: Color,
    pub muted: Color,
    pub border: Color,
    pub subtle: Color,
    pub code: Color,
    pub selected: Color,
    pub selected_text: Color,
    pub focus: Color,
    /// Text, ground and edge of a warning.
    pub warning: [Color; 3],
    pub control: Color,
    pub control_text: Color,
    pub key: Color,
    pub sign: Color,
    pub bracket: Color,
    pub string: Color,
    pub number: Color,
    pub word: Color,
    pub null: Color,
    pub guide: Color,
    pub hover: Color,
    pub badge: Color,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pointer {
    #[default]
    Arrow,
    Hand,
    Text,
    Grab,
}

/// What stands behind a picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Back {
    #[default]
    Light,
    Dark,
    Grid,
}

/// How far a view goes and where it stands, in pixels.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Extent {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

/// `x` and `y` are pixels from the top left of the pane.
pub trait Viewer {
    /// `k` is pixels per CSS pixel, `zoom` what the user set for all previews.
    fn resize(&mut self, width: u32, height: u32, k: f32, zoom: f32);
    fn set_colors(&mut self, c: Colors);
    fn paint(&mut self, c: &mut Canvas);
    /// When to paint again though nothing happens.
    fn again(&self) -> Option<Duration> {
        None
    }
    fn extent(&self) -> Extent;
    fn scroll_to(&mut self, x: f64, y: f64);
    /// In steps of 10 %, around a point.
    fn zoom(&mut self, steps: f32, x: f32, y: f32);
    /// Around the middle, by a button or a key.
    fn zoom_step(&mut self, more: bool);
    fn zoom_reset(&mut self);
    /// Whether it has no scale of its own but follows the one of all pages.
    fn zooms_with_pages(&self) -> bool {
        false
    }
    fn press(&mut self, x: f32, y: f32, clicks: u32);
    fn drag(&mut self, x: f32, y: f32);
    fn release(&mut self, _x: f32, _y: f32) -> Option<Action> {
        None
    }
    fn pointer(&mut self, x: f32, y: f32) -> Pointer;
    /// The pointer went away.
    fn leave(&mut self) {}
    /// Whether the last move of the pointer changed the picture.
    fn restless(&mut self) -> bool {
        false
    }
    /// Shift and Ctrl, as they are held at the next press.
    fn hold(&mut self, _shift: bool, _ctrl: bool) {}
    /// A key that means something here, by its name. False leaves it to the pane, which scrolls.
    fn key(&mut self, _name: &str) -> bool {
        false
    }
    fn selected_text(&self) -> Option<String> {
        None
    }
    fn select_all(&mut self) {}
    fn clear_selection(&mut self) -> bool {
        false
    }
    /// Whether there is text to look through.
    fn has_text(&self) -> bool {
        false
    }
    /// Marks what is found. More may turn up while the rest is still read.
    fn find(&mut self, _f: Option<&Finder>) {}
    fn find_step(&mut self, _forward: bool) {}
    /// The current place, from 0, and how many there are.
    fn found(&self) -> (usize, usize) {
        (0, 0)
    }
    /// A few words for the status bar.
    fn facts(&self) -> String;
    /// The scale, whether it follows the window, and the background, when the user can choose them.
    fn stage(&self) -> Option<(f32, bool, Back)> {
        None
    }
    fn set_back(&mut self, _b: Back) {}
    /// One pixel of the picture to one of the screen.
    fn actual_size(&mut self) {}
}

pub fn word_around(t: &str, at: usize) -> Range<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let a = t[..at].char_indices().rev().take_while(|c| word(c.1)).last().map_or(at, |c| c.0);
    a..at + t[at..].chars().take_while(|c| word(*c)).map(char::len_utf8).sum::<usize>()
}
pub fn line_around(t: &str, at: usize) -> Range<usize> {
    t[..at].rfind('\n').map_or(0, |i| i + 1)..t[at..].find('\n').map_or(t.len(), |i| at + i)
}
