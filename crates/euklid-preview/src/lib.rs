//! Documents drawn without a browser: Markdown, HTML, diagrams, formulas and pictures.

pub mod draw;
pub mod flow;
pub mod html;
pub mod image;
pub mod markdown;
pub mod page;

pub use page::{Action, Page, Theme};
