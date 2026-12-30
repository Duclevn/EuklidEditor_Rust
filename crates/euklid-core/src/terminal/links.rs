//! Links in one line of output: web addresses and references to files (`path`, `path:line:column`, `path(line,column)`), the
//! file a reference names, and the folder a shell reports.
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Candidates of a file in one line, the longest path, the longest line that is read, the largest line number.
const FILES: usize = 16;
const PATH: usize = 1024;
const LINE: usize = 4096;
const POSITION: usize = 10_000_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Web,
    File {
        path: String,
        line: Option<usize>,
        column: Option<usize>,
        /// After an absolute path with spaces (`C:\My Project\src\a.ts:20`): where the whole path starts, and the path.
        wide: Option<(usize, String)>,
    },
}

/// A place in a line that may be a link; which files exist is for the caller to say.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub start: usize,
    pub end: usize,
    pub target: Target,
}

static WEB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\bhttps?://[^\s<>"'`\x00-\x1f\x7f]+"#).unwrap());
static FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"((?:[A-Za-z]:[\\/])?[^\s:*?"<>|'`()\[\]{},;=]+)(?::(\d+)(?::(\d+))?|\((\d+)(?:,\s*(\d+))?\))?"#).unwrap()
});
/// An absolute path with spaces that ends right before a relative one.
static BEFORE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[\s"'`(\[{<>=,;|])((?:[A-Za-z]:[\\/]|/)[^\s:*?"<>|'`()\[\]{},;=]*(?: [^\s:*?"<>|'`()\[\]{},;=]+)*) $"#).unwrap());
static EXTENSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^.+\.[A-Za-z0-9_+~-]{1,16}$").unwrap());

fn trim_address(mut url: &str) -> &str {
    while let Some(last) = url.chars().next_back() {
        let cut = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' => true,
            // A closing bracket belongs to the address only when the address opened it.
            ')' => url.matches('(').count() < url.matches(')').count(),
            ']' => url.matches('[').count() < url.matches(']').count(),
            '}' => url.matches('{').count() < url.matches('}').count(),
            _ => false,
        };
        if !cut {
            break;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
    url
}

fn last_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
fn looks_like_path(p: &str) -> bool {
    if p.is_empty() || p.len() > PATH || p.ends_with(['.', '/', '\\']) || p.starts_with("\\\\") || p.starts_with("//") {
        return false;
    }
    // Versions, addresses and times.
    let digits = p.strip_prefix(['v', 'V']).unwrap_or(p);
    if digits.chars().all(|c| c.is_ascii_digit() || c == '.') || p.chars().any(|c| c.is_control()) {
        return false;
    }
    p.contains(['/', '\\']) || EXTENSION.is_match(last_name(p))
}
fn has_drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
}
fn position(s: Option<regex::Match>) -> Option<usize> {
    s?.as_str().parse().ok().filter(|n| (1..=POSITION).contains(n))
}

pub fn candidates(line: &str) -> Vec<Candidate> {
    let mut to = line.len().min(LINE);
    while !line.is_char_boundary(to) {
        to -= 1;
    }
    let text = &line[..to];
    let mut found: Vec<Candidate> = vec![];
    if text.contains("://") {
        for m in WEB.find_iter(text) {
            let url = trim_address(m.as_str());
            if url.len() > url.find("//").map_or(usize::MAX, |i| i + 2) {
                found.push(Candidate { start: m.start(), end: m.start() + url.len(), target: Target::Web });
            }
        }
    }
    let mut files = 0;
    let mut at = 0;
    while files < FILES {
        let Some(c) = FILE.captures_at(text, at) else { break };
        let (all, name) = (c.get(0).unwrap(), c.get(1).unwrap());
        let start = name.start();
        // The middle of a longer word is no path.
        let fits = text[..start].chars().next_back().is_none_or(|c| c.is_whitespace() || "\"'`([{<>=,;|".contains(c));
        if !fits {
            at = name.end();
            continue;
        }
        at = all.end();
        let suffix = c.get(2).or(c.get(4));
        let mut path = name.as_str();
        if suffix.is_none() {
            path = path.trim_end_matches('.');
        }
        if !looks_like_path(path) {
            continue;
        }
        let line = position(suffix);
        let column = line.and(position(c.get(3).or(c.get(5))));
        let end = if line.is_some() { all.end() } else { start + path.len() };
        if found.iter().any(|o| start < o.end && end > o.start) {
            continue;
        }
        files += 1;
        let relative = !has_drive(path) && !path.starts_with(['\\', '/', '~']);
        let wide = relative.then(|| spaced(text, start)).flatten().map(|(s, before)| (s, format!("{before} {path}"))).filter(|w| w.1.len() <= PATH);
        found.push(Candidate { start, end, target: Target::File { path: path.into(), line, column, wide } });
    }
    found.sort_by_key(|c| c.start);
    found
}

fn spaced(text: &str, start: usize) -> Option<(usize, String)> {
    let before = text[..start].ends_with(' ').then(|| &text[..start])?;
    let m = BEFORE.captures(before)?.get(1)?;
    // `C:\out.log src\a.ts` are two paths.
    let last = m.as_str().rsplit(' ').next().unwrap_or("");
    (!EXTENSION.is_match(last_name(last)) && !last_name(last).starts_with('.')).then(|| (m.start(), m.as_str().to_owned()))
}

/// The candidates that are links: every address, and the files `is_file` knows. The whole path with spaces wins over its end.
pub fn choose(list: Vec<Candidate>, mut is_file: impl FnMut(&str) -> bool) -> Vec<Candidate> {
    let mut chosen: Vec<Candidate> = vec![];
    for mut c in list {
        if let Target::File { path, wide, .. } = &mut c.target {
            if let Some((start, whole)) = wide.take().filter(|w| is_file(&w.1)) {
                while chosen.last().is_some_and(|l| l.end > start) {
                    chosen.pop();
                }
                c.start = start;
                *path = whole;
            } else if !is_file(path) {
                continue;
            }
        }
        chosen.push(c);
    }
    chosen
}

/// Whether the text left of the cursor ends in a shell's prompt and nothing is right of it. A question of a script
/// (`Name: `), a line that goes on (`>> `) and typed text are not one.
pub fn is_empty_prompt(left: &str, right: &str) -> bool {
    let t = left.trim_end();
    right.trim().is_empty() && t != ">>" && t.ends_with(['>', '$', '#', '%', '❯', '➜', 'λ', '»'])
}

/// An address that may be opened: http(s), with a host, and with no user name, which would make
/// `https://bank.example@other.example` read as the wrong site.
pub fn web_address(s: &str) -> Option<&str> {
    let (scheme, rest) = s.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) || s.len() > 8192 {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = !host.is_empty() && !host.starts_with(':') && !host.contains(['@', '\\']) && !s.contains(|c: char| c.is_whitespace() || c.is_control());
    plain.then_some(s)
}

/// Where a relative path is looked for: the first of these that is a folder of this computer.
#[derive(Clone, Default, Debug)]
pub struct Folders {
    pub shell: Option<PathBuf>,
    pub start: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
}

fn is_remote(p: &str) -> bool {
    p.starts_with("\\\\") || p.starts_with("//")
}
fn is_forbidden(p: &str) -> bool {
    p.char_indices().any(|(i, c)| c.is_control() || "<>\"|?*".contains(c) || (c == ':' && !(i == 1 && has_drive(p))))
}
/// `/mnt/c/dir` as `C:/dir`.
fn from_wsl(p: &str) -> Option<String> {
    let rest = p.strip_prefix("/mnt/")?;
    let drive = rest.chars().next().filter(char::is_ascii_alphabetic)?;
    let rest = &rest[1..];
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{}:/{}", drive.to_ascii_uppercase(), rest.trim_start_matches('/')))
}

/// Without `.` and `..`, read from the text alone.
pub fn clean(p: &Path) -> PathBuf {
    use std::path::Component::*;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            CurDir => {}
            ParentDir if matches!(out.components().next_back(), Some(Normal(_))) => {
                out.pop();
            }
            ParentDir if matches!(out.components().next_back(), Some(RootDir | Prefix(_))) => {}
            c => out.push(c),
        }
    }
    out
}

/// Whether an entry is a symbolic link, or on Windows a junction or a mount point. One that is there and cannot be looked
/// at counts as one; one that is missing does not.
pub fn is_link(p: &Path) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let m = match std::fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) => return !matches!(e.kind(), NotFound | NotADirectory),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // A cloud file (OneDrive) is a reparse point too, but it can be read as a file.
        m.file_type().is_symlink() || (m.is_dir() && m.file_attributes() & 0x400 != 0 && std::fs::read_link(p).is_ok())
    }
    #[cfg(not(windows))]
    m.file_type().is_symlink()
}

/// The existing file `text` names. Never touches the network: looking for a path must not make Windows connect to a server
/// that the output names. A file of the workspace is not reached through a link, which could lead out of it.
pub fn resolve(text: &str, folders: &Folders) -> Option<PathBuf> {
    let p = text.trim();
    if p.is_empty() || p.len() > PATH || is_remote(p) || is_forbidden(p) {
        return None;
    }
    let absolute = if has_drive(p) && cfg!(windows) {
        PathBuf::from(p)
    } else if p.starts_with('/') {
        if cfg!(windows) {
            PathBuf::from(from_wsl(p)?)
        } else {
            PathBuf::from(p)
        }
    } else {
        let base = [&folders.shell, &folders.start, &folders.workspace]
            .into_iter()
            .flatten()
            .map(|d| crate::files::plain(d.clone()))
            .find(|d| d.is_absolute() && !is_remote(&d.to_string_lossy()) && d.is_dir())?;
        base.join(if cfg!(windows) { p.to_owned() } else { p.replace('\\', "/") })
    };
    let full = clean(&absolute);
    if cfg!(windows) && full.components().any(|c| matches!(c, std::path::Component::Normal(n) if crate::files::is_device_name(&n.to_string_lossy()))) {
        return None;
    }
    if !full.is_file() || is_link(&full) {
        return None;
    }
    if let Some(root) = &folders.workspace {
        if let Some(inside) = crate::files::strip(&clean(root), &full) {
            let mut at = clean(root);
            for part in inside {
                at.push(part);
                if is_link(&at) {
                    return None;
                }
            }
        }
    }
    Some(full)
}

/// The folder in a shell's report: a `file://` address (OSC 7) or a plain path, quotes allowed (OSC 9;9).
pub fn reported_folder(payload: &str) -> Option<PathBuf> {
    if payload.len() > PATH * 3 {
        return None;
    }
    let mut p = match payload.strip_prefix("file://") {
        Some(rest) => {
            let p = percent_decode(&rest[rest.find('/')?..]);
            if cfg!(windows) {
                if has_drive(&p[1..]) {
                    p[1..].to_owned()
                } else {
                    from_wsl(&p)?
                }
            } else {
                p
            }
        }
        None => payload.trim().to_owned(),
    };
    if p.len() >= 2 && p.starts_with('"') && p.ends_with('"') {
        p = p[1..p.len() - 1].to_owned();
    }
    if p.is_empty() || p.len() > PATH || is_remote(&p) || is_forbidden(&p) {
        return None;
    }
    let p = clean(Path::new(&p));
    p.is_absolute().then_some(p)
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().filter(|h| h.iter().all(u8::is_ascii_hexdigit));
        match code.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(line: &str) -> Vec<String> {
        candidates(line).iter().map(|c| line[c.start..c.end].to_owned()).collect()
    }
    fn parts(line: &str) -> (String, Option<usize>, Option<usize>) {
        match candidates(line).remove(0).target {
            Target::File { path, line, column, .. } => (path, line, column),
            Target::Web => panic!(),
        }
    }

    #[test]
    fn finds_files_and_addresses() {
        assert_eq!(parts("src/a.ts:12:5: error"), ("src/a.ts".into(), Some(12), Some(5)));
        assert_eq!(parts("a.cpp(7,2): warning"), ("a.cpp".into(), Some(7), Some(2)));
        assert_eq!(parts(r"C:\Dev\a.cs(7): x"), (r"C:\Dev\a.cs".into(), Some(7), None));
        assert_eq!(parts("  --> crates/x/src/lib.rs:3:9"), ("crates/x/src/lib.rs".into(), Some(3), Some(9)));
        assert_eq!(shown("see src/a.ts. Then b.md"), ["src/a.ts", "b.md"]);
        assert_eq!(shown("v1.2.3 10.0.0.1 12:30:01 word a:b"), Vec::<String>::new());
        assert_eq!(shown("file.ts:0"), ["file.ts"]);
        assert_eq!(shown(r"\\server\share\a.txt //server/a.txt"), Vec::<String>::new());
        assert_eq!(shown("go to https://e.com/a(b)/c.html). ok"), ["https://e.com/a(b)/c.html"]);
        assert_eq!(shown("(see https://e.com/x)"), ["https://e.com/x"]);
        assert_eq!(shown("báo cáo.md, thư mục/tệp.rs:4"), ["cáo.md", "mục/tệp.rs:4"]);
    }

    #[test]
    fn a_path_with_spaces_is_taken_whole_when_it_is_a_file() {
        let line = r"C:\My Project\src\a.ts:20 - error";
        let whole = r"C:\My Project\src\a.ts";
        let c = choose(candidates(line), |p| p == whole);
        assert_eq!((c.len(), &line[c[0].start..c[0].end]), (1, r"C:\My Project\src\a.ts:20"));
        let c = choose(candidates(line), |p| p == r"Project\src\a.ts");
        assert_eq!(&line[c[0].start..c[0].end], r"Project\src\a.ts:20");
        assert!(matches!(&candidates(r"C:\out.log src\a.ts")[1].target, Target::File { wide: None, .. }));
    }

    #[test]
    fn prompts() {
        for p in ["PS C:\\work> ", "C:\\work>", "user@host:~$ ", "% ", "❯ "] {
            assert!(is_empty_prompt(p, "  "), "{p}");
        }
        for p in ["Name: ", ">> ", "$ git", ""] {
            assert!(!is_empty_prompt(p, ""), "{p}");
        }
        assert!(!is_empty_prompt("$ ", "x"));
    }

    #[test]
    fn addresses_that_may_open() {
        for s in ["https://example.com/a", "http://example.com"] {
            assert!(web_address(s).is_some());
        }
        for s in ["https://bank.example:pw@other.example/", "https://bank.example@other.example/", "file:///C:/a.txt", "https:///path", "javascript:1"] {
            assert!(web_address(s).is_none(), "{s}");
        }
    }

    #[test]
    fn resolves_only_local_files() {
        let d = tempfile::tempdir().unwrap();
        let root = crate::files::plain(d.path().canonicalize().unwrap());
        let w = root.join("workspace");
        for f in ["workspace/top.txt", "workspace/shell/in-shell.txt", "workspace/start/in-start.txt", "workspace/src/main.cpp", "outside/secret.txt"] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "x").unwrap();
        }
        let all = Folders { shell: Some(w.join("shell")), start: Some(w.join("start")), workspace: Some(w.clone()) };
        let only = Folders { workspace: Some(w.clone()), ..Default::default() };
        assert_eq!(resolve("in-shell.txt", &all), Some(w.join("shell/in-shell.txt")));
        assert_eq!(resolve("in-start.txt", &all), None);
        assert_eq!(resolve("in-start.txt", &Folders { shell: Some(root.join("gone")), ..all.clone() }), Some(w.join("start/in-start.txt")));
        assert_eq!(resolve("src\\main.cpp", &only), Some(w.join("src/main.cpp")));
        assert_eq!(resolve("./src/../src/main.cpp", &only), Some(w.join("src/main.cpp")));
        assert_eq!(resolve("src/main.cpp", &Folders::default()), None);
        assert_eq!(resolve("../../outside/secret.txt", &Folders { start: Some(w.join("src")), ..Default::default() }), Some(root.join("outside/secret.txt")));
        for no in ["missing.txt", "src", "", "  ", "to\u{1}p.txt", "t*p.txt", "top.txt|x", r"\\server\share\a.txt", "//server/share/a.txt", r"\\?\C:\Windows\win.ini"] {
            assert_eq!(resolve(no, &only), None, "{no}");
        }
        assert!(resolve("top.txt\n", &only).is_some());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("outside"), w.join("out")).unwrap();
            assert_eq!(resolve("out/secret.txt", &only), None);
            assert!(resolve("out/secret.txt", &Folders { start: Some(w.clone()), ..Default::default() }).is_some());
            assert_eq!(reported_folder("file://host/home/a%20b"), Some("/home/a b".into()));
            assert_eq!(reported_folder("\"/home/me/\""), Some("/home/me".into()));
        }
        assert_eq!(reported_folder("relative"), None);
        assert_eq!(reported_folder("https://x/y"), None);
        assert_eq!(percent_decode("100%zz%41%"), "100%zzA%");
    }
}
