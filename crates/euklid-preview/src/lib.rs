//! Documents drawn without a browser: Markdown, HTML, diagrams, formulas and pictures.

pub mod delimited;
pub mod draw;
mod fields;
pub mod flow;
mod foreign;
pub mod format;
pub mod grid;
pub mod html;
pub mod image;
pub mod markdown;
pub mod openapi;
pub mod page;
pub mod pdf;
pub mod site;
pub mod stage;
pub mod structured;
pub mod tree;
pub mod yaml;
pub mod svg_style;
pub mod viewer;

pub use page::{Action, Look, Page, Theme};
