//! What a pane can show that is not a page of text: a PDF, a picture, a drawing.
use crate::Action;
use euklid_core::find::Finder;
use euklid_paint::{Canvas, Color};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

/// Called from other threads when there is something new to paint.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    pub surface: Color,
    pub foreground: Color,
    pub accent: Color,
    pub error: Color,
    pub light: Color,
    pub dark: Color,
    pub checker: (Color, Color),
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
    fn press(&mut self, x: f32, y: f32, clicks: u32);
    fn drag(&mut self, x: f32, y: f32);
    fn release(&mut self, _x: f32, _y: f32) -> Option<Action> {
        None
    }
    fn pointer(&mut self, x: f32, y: f32) -> Pointer;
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
