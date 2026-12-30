//! What a shell of the terminal finds in its environment besides what the editor itself was started with.

/// What programs that ask for an editor start: it waits until the tab is closed.
pub const EDITOR: &str = "euklid-wait";

pub struct Input<'a> {
    /// The folder with the `euklid` command; nothing when it could not be made.
    pub commands: Option<&'a str>,
    /// `--profile` of this window; empty for the usual one.
    pub profile: &'a str,
    pub version: &'a str,
    /// What the terminal profile and the Claude Code link set. It wins over what was inherited.
    pub own: &'a [(String, String)],
    pub inherited: &'a [(String, String)],
    /// As on Windows: names ignore case, and `;` stands between folders.
    pub windows: bool,
}

/// Everything to add to `own`.
pub fn entries(i: &Input) -> Vec<(String, String)> {
    let same = |a: &str, b: &str| if i.windows { a.to_lowercase() == b.to_lowercase() } else { a == b };
    let value = |name: &str| {
        let find = |l: &[(String, String)]| l.iter().rev().find(|(n, _)| same(n, name)).map(|e| e.1.clone());
        find(i.own).or_else(|| find(i.inherited)).unwrap_or_default()
    };
    let mut all: Vec<(String, String)> = vec![("TERM_PROGRAM".into(), "EuklidEditor".into()), ("TERM_PROGRAM_VERSION".into(), i.version.into())];
    let Some(folder) = i.commands else { return all };
    for name in ["EDITOR", "VISUAL"] {
        if value(name).is_empty() {
            all.push((name.into(), EDITOR.into()));
        }
    }
    if !i.profile.is_empty() {
        all.push(("EUKLID_PROFILE".into(), i.profile.into()));
    }
    let between = if i.windows { ';' } else { ':' };
    let path = value("PATH");
    if !path.split(between).find(|p| !p.is_empty()).is_some_and(|first| same(first, folder)) {
        all.push(("PATH".into(), if path.is_empty() { folder.into() } else { format!("{folder}{between}{path}") }));
    }
    all
}

/// The folders of `current` in their order, then the ones only `fresh` has: programs installed since the editor was started.
pub fn merged_path(fresh: &str, current: &str, windows: bool) -> String {
    let between = if windows { ';' } else { ':' };
    let mut keys: Vec<String> = vec![];
    let mut out: Vec<&str> = vec![];
    for folder in current.split(between).chain(fresh.split(between)).map(str::trim) {
        let mut key = folder;
        while key.len() > 1 && key.ends_with(['\\', '/']) && !key.ends_with(":\\") {
            key = &key[..key.len() - 1];
        }
        let key = if windows { key.to_lowercase() } else { key.to_owned() };
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
            out.push(folder);
        }
    }
    out.join(&between.to_string())
}

/// A command among the folders of a PATH, whose entries are sometimes in quotes on Windows.
pub fn find_command(command: &str, path: &str, windows: bool, is_program: impl Fn(&str) -> bool) -> Option<String> {
    if command.is_empty() || command.contains(['/', '\\']) {
        return None;
    }
    let ends: &[&str] = if windows && !command.contains('.') { &[".exe", ".cmd", ".bat", ".com"] } else { &[""] };
    let (between, slash) = if windows { (';', '\\') } else { (':', '/') };
    path.split(between).find_map(|f| {
        let f = f.trim();
        let f = f.strip_prefix('"').and_then(|f| f.strip_suffix('"')).unwrap_or(f);
        let to = if f.is_empty() || f.ends_with(['/', '\\']) { String::new() } else { slash.to_string() };
        if f.is_empty() { None } else { ends.iter().map(|e| format!("{f}{to}{command}{e}")).find(|p| is_program(p)) }
    })
}
