//! The code editor: a document (text, undo history, colours, marks) and views of it that take
//! keys and paint themselves. It knows nothing of Slint; the app hands it events and shows the
//! picture it paints.

mod brackets;
mod buffer;
mod document;
mod layout;
mod paint;
pub mod search;
mod view;

pub use buffer::Buffer;
pub use document::{ChangeKind, Document, DocumentRef, EditKind, Eol};
pub use euklid_core::line_commands::{Edit, Selection};
pub use paint::EditorTheme;
pub use view::{find, word_at, DiffLines, DiffMark, Hit, LineCommand, Motion, Mouse, Options, View};

#[cfg(test)]
mod tests;
