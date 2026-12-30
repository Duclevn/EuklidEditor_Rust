//! Find and Replace in Files.
use crate::encoding::{self, Kind};
use crate::files::{self, Hash};
use crate::find::{Finder, Options};
use crate::globs::Globs;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_FILE: u64 = 2 * 1024 * 1024;
pub const MAX_RESULTS: usize = 5000;
pub const MAX_FILES: usize = 20_000;
/// A line is shown as at most this many characters.
const PREVIEW: usize = 200;
const LEAD: usize = 30;

pub struct Query {
    pub text: String,
    pub options: Options,
    pub include: Globs,
    pub exclude: Globs,
    /// Open files with changes: their text is searched instead of the file's, by relative path.
    pub open: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    /// From 0.
    pub line: usize,
    /// In characters.
    pub column: usize,
    pub length: usize,
    pub preview: String,
    /// The match in `preview`, in bytes.
    pub shown: Range<usize>,
}

#[derive(Clone, Debug)]
pub struct FileResult {
    /// With `/`.
    pub path: String,
    pub matches: Vec<Match>,
    /// Of what was searched: the file's bytes, or an open file's text.
    pub hash: Hash,
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub searched: usize,
    pub files: usize,
    pub matches: usize,
    pub binary: usize,
    pub large: usize,
    pub file_limit: bool,
    pub result_limit: bool,
    pub cancelled: bool,
}

/// Folders of downloaded or generated things that are never searched.
pub fn is_skipped(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(n.as_str(), ".git" | ".svn" | ".hg" | "node_modules" | "__pycache__" | ".venv" | ".vs" | ".idea")
}
/// Build folders: searched only when a pattern names them.
pub fn is_built(name: &str) -> bool {
    matches!(if cfg!(windows) { name.to_lowercase() } else { name.to_owned() }.as_str(), "build" | "out" | "dist" | "bin" | "obj" | "target")
}

/// Files below `root`, those of a folder before those in the folders under it, without following links.
/// `keep` gets a relative path and whether it is a folder.
pub fn walk(root: &Path, limit: usize, stop: &AtomicBool, keep: &dyn Fn(&str, bool) -> bool) -> (Vec<String>, bool) {
    let mut out = vec![];
    let mut folders = std::collections::VecDeque::from([(root.to_owned(), String::new())]);
    while let Some((dir, prefix)) = folders.pop_front() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        let mut inside: Vec<_> = list.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e)).collect();
        inside.sort_by_cached_key(|f| f.0.to_lowercase());
        for (name, e) in inside {
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() || is_junction(&e) {
                continue;
            }
            let relative = format!("{prefix}{name}");
            if t.is_dir() {
                if !is_skipped(&name) && keep(&relative, true) {
                    folders.push_back((e.path(), format!("{relative}/")));
                }
            } else if t.is_file() && keep(&relative, false) {
                if out.len() >= limit {
                    return (out, true);
                }
                out.push(relative);
            }
        }
    }
    (out, false)
}

#[cfg(windows)]
fn is_junction(e: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    e.metadata().is_ok_and(|m| m.file_attributes() & 0x400 != 0 && m.is_dir())
}
#[cfg(not(windows))]
fn is_junction(_: &std::fs::DirEntry) -> bool {
    false
}

/// Lines of a text with their place: CRLF, LF and a lone CR end one.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = Some(0);
    std::iter::from_fn(move || {
        let start = at?;
        let rest = &text[start..];
        match rest.find(['\n', '\r']) {
            None => {
                at = None;
                Some((start, rest))
            }
            Some(n) => {
                let two = rest[n..].starts_with("\r\n");
                at = Some(start + n + if two { 2 } else { 1 });
                Some((start, &rest[..n]))
            }
        }
    })
}

fn make_match(line: &str, number: usize, r: Range<usize>) -> Match {
    let first = line.len() - line.trim_start().len();
    let first = first.min(r.start);
    let mut from = first;
    if line[first..r.start].chars().count() > LEAD + 10 {
        from = line[..r.start].char_indices().rev().nth(LEAD - 1).map_or(first, |c| c.0);
    }
    let to = line[from..].char_indices().nth(PREVIEW).map_or(line.len(), |c| from + c.0);
    let lead = if from > first { "…" } else { "" };
    let preview = format!("{lead}{}{}", &line[from..to], if to < line.len() { "…" } else { "" });
    let start = lead.len() + r.start - from;
    let shown = start..(start + r.end.min(to).saturating_sub(r.start)).min(preview.len());
    Match { line: number, column: line[..r.start].chars().count(), length: line[r].chars().count(), preview, shown }
}

pub fn search_text(text: &str, f: &Finder, limit: usize, stop: &AtomicBool) -> Vec<Match> {
    let mut out = vec![];
    for (n, (_, line)) in lines(text).enumerate() {
        if out.len() >= limit || stop.load(Ordering::Relaxed) {
            break;
        }
        f.each(line, |r, _| {
            if !r.is_empty() {
                out.push(make_match(line, n, r));
            }
            out.len() < limit && !stop.load(Ordering::Relaxed)
        });
    }
    out
}

fn looks_binary(b: &[u8]) -> bool {
    let marked = b.starts_with(&[0xEF, 0xBB, 0xBF]) || b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) || b.starts_with(&[0, 0, 0xFE, 0xFF]);
    !marked && b[..b.len().min(8192)].contains(&0)
}

pub fn run(root: &Path, q: &Query, stop: &AtomicBool, mut found: impl FnMut(FileResult)) -> Result<Summary, String> {
    let finder = Finder::new(&q.text, q.options)?;
    let mut s = Summary::default();
    let keep = |path: &str, folder: bool| {
        if folder {
            let name = path.rsplit('/').next().unwrap_or(path);
            (!is_built(name) || q.include.names(name)) && !q.exclude.matches(path)
        } else {
            (q.include.is_empty() || q.include.matches(path)) && !q.exclude.matches(path)
        }
    };
    let (list, more) = walk(root, MAX_FILES, stop, &keep);
    s.file_limit = more;
    let key = |p: &str| if cfg!(windows) { p.to_lowercase() } else { p.to_owned() };
    let open: HashMap<String, (&String, &String)> = q.open.iter().map(|(p, t)| (key(p), (p, t))).collect();
    let mut seen = HashSet::new();
    let mut add = |s: &mut Summary, path: String, text: &str, hash: Hash, open: bool| {
        s.searched += 1;
        let matches = search_text(text, &finder, MAX_RESULTS - s.matches, stop);
        if matches.is_empty() || stop.load(Ordering::Relaxed) {
            return true;
        }
        s.matches += matches.len();
        s.files += 1;
        found(FileResult { path, matches, hash, open });
        s.result_limit = s.matches >= MAX_RESULTS;
        !s.result_limit
    };
    let mut go_on = true;
    for path in list {
        if stop.load(Ordering::Relaxed) || !go_on {
            break;
        }
        let k = key(&path);
        if let Some((_, text)) = open.get(&k) {
            seen.insert(k);
            go_on = add(&mut s, path, text, files::hash(text.as_bytes()), true);
            continue;
        }
        let file = root.join(&path);
        if std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX_FILE) {
            s.large += 1;
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else { continue };
        if bytes.len() as u64 > MAX_FILE {
            s.large += 1;
        } else if looks_binary(&bytes) {
            s.binary += 1;
        } else {
            let hash = files::hash(&bytes);
            let (text, _) = encoding::decode(bytes);
            go_on = add(&mut s, path, &text, hash, false);
        }
    }
    // Open files the walk did not reach, by the same rules.
    let mut rest: Vec<_> = open.iter().filter(|(k, (p, _))| !seen.contains(*k) && inside(p, &keep)).map(|(_, v)| *v).collect();
    rest.sort();
    for (path, text) in rest {
        if stop.load(Ordering::Relaxed) || !go_on {
            break;
        }
        go_on = add(&mut s, path.clone(), text, files::hash(text.as_bytes()), true);
    }
    s.cancelled = stop.load(Ordering::Relaxed);
    Ok(s)
}

fn inside(path: &str, keep: &dyn Fn(&str, bool) -> bool) -> bool {
    keep(path, false) && path.match_indices('/').all(|(i, _)| !is_skipped(path[..i].rsplit('/').next().unwrap_or("")) && keep(&path[..i], true))
}

// ---- Replace ----

pub struct Replacement<'a> {
    pub text: &'a str,
    pub keep_case: bool,
    /// Matches of the file, counted from 0, that stay as they are.
    pub skip: &'a HashSet<usize>,
}

/// The edits of one text: ranges of it in bytes, first to last, and what goes there.
/// `None` when it would insert more than `budget`, which it uses up otherwise.
pub fn plan(text: &str, f: &Finder, r: &Replacement, budget: &mut usize) -> Option<Vec<(Range<usize>, String)>> {
    let mut out = vec![];
    let (mut n, mut left, mut large) = (0, *budget, false);
    for (at, line) in lines(text) {
        f.each(line, |g, c| {
            if g.is_empty() {
                return true;
            }
            let skipped = r.skip.contains(&n);
            n += 1;
            if !skipped {
                match f.expand(r.text, c, r.keep_case, &mut left) {
                    Some(t) => out.push((at + g.start..at + g.end, t)),
                    None => large = true,
                }
            }
            !large
        });
        if large {
            return None;
        }
    }
    *budget = left;
    Some(out)
}

pub fn apply(text: &str, edits: &[(Range<usize>, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (r, t) in edits {
        out += &text[at..r.start];
        out += t;
        at = r.end;
    }
    out + &text[at..]
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Replaced(usize),
    /// The file is not what was searched any more.
    Changed,
    Nothing,
    TooLarge,
    CannotEncode,
    Failed(String),
}

/// Replaces in a file that is not open. It is written only while it still has the bytes that were searched.
pub fn replace_in_file(root: &Path, path: &str, hash: &Hash, f: &Finder, r: &Replacement, budget: &mut usize) -> Outcome {
    let file: PathBuf = root.join(path);
    let (Ok(real), Ok(base)) = (file.canonicalize(), root.canonicalize()) else { return Outcome::Changed };
    if !real.starts_with(&base) || std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
        return Outcome::Failed("The file is outside the folder.".into());
    }
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if &files::hash(&bytes) != hash {
        return Outcome::Changed;
    }
    let was_utf8 = std::str::from_utf8(&bytes).is_ok();
    let (text, format) = encoding::decode(bytes);
    let mut left = *budget;
    let Some(edits) = plan(&text, f, r, &mut left) else { return Outcome::TooLarge };
    if edits.is_empty() {
        return Outcome::Nothing;
    }
    // Bytes shown one by one that are UTF-8 all the same would be spoiled by a single Latin-1 byte.
    if format.kind == Kind::Raw && was_utf8 && edits.iter().any(|e| !e.1.is_ascii()) {
        return Outcome::CannotEncode;
    }
    let Ok(new) = encoding::encode(&apply(&text, &edits), format) else { return Outcome::CannotEncode };
    match files::write_checked(&file, &new, |p| std::fs::read(p).is_ok_and(|b| &files::hash(&b) == hash)) {
        Ok(true) => {
            *budget = left;
            Outcome::Replaced(edits.len())
        }
        Ok(false) => Outcome::Changed,
        Err(e) => Outcome::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str) -> Query {
        Query { text: text.into(), options: Options::default(), include: Globs::default(), exclude: Globs::default(), open: HashMap::new() }
    }
    fn folder() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (p, t) in [("a.md", "one Two\ntwo two\n"), ("src/b.rs", "// two\r\nfn two() {}\r\n"), ("build/c.md", "two"), ("node_modules/x.js", "two"), ("bin.dat", "two\0")] {
            let f = d.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        }
        d
    }
    fn all(root: &Path, q: &Query) -> (Vec<FileResult>, Summary) {
        let mut v = vec![];
        let s = run(root, q, &AtomicBool::new(false), |r| v.push(r)).unwrap();
        (v, s)
    }

    #[test]
    fn finds() {
        let d = folder();
        let (v, s) = all(d.path(), &query("two"));
        assert_eq!(v.iter().map(|f| (f.path.as_str(), f.matches.len())).collect::<Vec<_>>(), [("a.md", 3), ("src/b.rs", 2)]);
        assert_eq!((s.matches, s.files, s.binary, s.searched), (5, 2, 1, 2));
        assert_eq!((v[1].matches[1].line, v[1].matches[1].column), (1, 3));
        let mut q = query("two");
        q.include = Globs::parse("build/*.md").unwrap();
        assert_eq!(all(d.path(), &q).0[0].path, "build/c.md");
        let mut q = query("three");
        q.open.insert("a.md".into(), "three".into());
        q.open.insert("new.md".into(), "three".into());
        q.open.insert("node_modules/x.js".into(), "three".into());
        assert_eq!(all(d.path(), &q).0.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.md", "new.md"]);
    }

    #[test]
    fn previews() {
        let line = format!("  {}ệhit{}", "x".repeat(100), "y".repeat(300));
        let at = line.find("hit").unwrap();
        let m = make_match(&line, 0, at..at + 3);
        assert_eq!(&m.preview[m.shown.clone()], "hit");
        assert!(m.preview.starts_with('…') && m.preview.ends_with('…') && m.preview.chars().count() == 202);
        assert_eq!(m.column, 103);
    }

    #[test]
    fn replaces() {
        let d = folder();
        let (v, _) = all(d.path(), &query("two"));
        let f = Finder::new("two", Options::default()).unwrap();
        let skip = HashSet::from([1]);
        let r = Replacement { text: "ba", keep_case: true, skip: &skip };
        assert_eq!(replace_in_file(d.path(), "a.md", &v[0].hash, &f, &r, &mut 9999), Outcome::Replaced(2));
        assert_eq!(std::fs::read_to_string(d.path().join("a.md")).unwrap(), "one Ba\ntwo ba\n");
        assert_eq!(replace_in_file(d.path(), "a.md", &v[0].hash, &f, &r, &mut 9999), Outcome::Changed);
        let r = Replacement { text: "ba", keep_case: false, skip: &HashSet::new() };
        assert_eq!(replace_in_file(d.path(), "src/b.rs", &v[1].hash, &f, &r, &mut 9999), Outcome::Replaced(2));
        assert_eq!(std::fs::read(d.path().join("src/b.rs")).unwrap(), b"// ba\r\nfn ba() {}\r\n");
    }
}
