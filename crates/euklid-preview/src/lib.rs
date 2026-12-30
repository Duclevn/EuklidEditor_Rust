//! Documents drawn without a browser: Markdown, HTML, diagrams, formulas and pictures.

pub mod draw;
pub mod flow;
pub mod format;
pub mod html;
pub mod image;
pub mod markdown;
pub mod page;
pub mod pdf;
pub mod structured;

pub use page::{Action, Page, Theme};
