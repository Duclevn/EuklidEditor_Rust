//! Logic of Euklid Editor with no user interface in sight: a port of the C++ `core/` folder.
//! Text is UTF-8 throughout; positions are byte offsets unless a name says otherwise.

pub mod auto_close;
pub mod diff;
pub mod encoding;
pub mod files;
pub mod find;
pub mod globs;
pub mod preview_links;
pub mod search_files;
pub mod formatting;
pub mod fuzzy;
pub mod ide;
pub mod indentation;
pub mod keybindings;
pub mod languages;
pub mod line_commands;
pub mod local_path;
pub mod markdown_edit;
pub mod navigation;
pub mod outline;
mod pcre;
pub mod session;
pub mod settings;
pub mod terminal;
pub mod text_tools;
pub mod workspace;
