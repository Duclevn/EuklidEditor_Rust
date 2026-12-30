//! What the Explorer may touch: entries of the open folder, by the place they really have. Every check is made again just
//! before the act, since another program may put a link where a folder was.

use crate::terminal::links::is_link;
use std::path::{Path, PathBuf};

/// Where an entry lies, with every link above it followed and the entry itself left as it is.
fn place(entry: &Path) -> Option<PathBuf> {
    entry.symlink_metadata().ok()?;
    Some(entry.parent()?.canonicalize().ok()?.join(entry.file_name()?))
}

/// Whether an entry lies in the folder and is not the folder. A link is an entry, wherever it leads; what is reached through
/// a link to elsewhere is not. For renaming and deleting.
pub fn has(root: &Path, entry: &Path) -> bool {
    let (Ok(root), Some(at)) = (root.canonicalize(), place(entry)) else { return false };
    at != root && at.starts_with(&root)
}

/// Whether a folder is the open one or lies in it with no link on the way. For making things in it.
pub fn holds(root: &Path, folder: &Path) -> bool {
    let (Ok(real_root), Ok(real)) = (root.canonicalize(), folder.canonicalize()) else { return false };
    if !real.starts_with(&real_root) {
        return false;
    }
    match folder.strip_prefix(root) {
        // By its given name: a link inside that leads back inside is a link all the same.
        Ok(rest) => {
            let mut at = root.to_owned();
            rest.components().all(|c| {
                at.push(c);
                !is_link(&at)
            })
        }
        Err(_) => !is_link(folder),
    }
}

/// Deletes for good a file, a link itself or a folder with all it holds, and follows no link while it does.
pub fn remove(root: &Path, entry: &Path) -> std::io::Result<()> {
    let outside = || std::io::Error::other("It is not in the open folder.");
    if !has(root, entry) {
        return Err(outside());
    }
    let at = place(entry).ok_or_else(outside)?;
    if is_link(&at) {
        return std::fs::remove_file(&at).or_else(|e| std::fs::remove_dir(&at).map_err(|_| e));
    }
    if at.symlink_metadata()?.is_dir() { std::fs::remove_dir_all(&at) } else { std::fs::remove_file(&at) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A link to a folder: a junction on Windows, which needs no privilege.
    fn link(to: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(at).arg(to).status().unwrap().success());
    }

    #[test]
    fn only_what_is_inside() {
        let d = tempfile::tempdir().unwrap();
        let (work, out) = (d.path().join("làm việc"), d.path().join("ngoài"));
        fs::create_dir_all(work.join("a/b")).unwrap();
        fs::create_dir(&out).unwrap();
        fs::write(work.join("a/x.txt"), "x").unwrap();
        fs::write(out.join("keep.txt"), "keep").unwrap();
        link(&out, &work.join("elsewhere"));
        link(&out, &work.join("a/b/deep"));
        link(&work, &work.join("round"));
        link(&work.join("a"), &work.join("short"));

        assert!(holds(&work, &work) && holds(&work, &work.join("a/b")));
        for p in ["elsewhere", "a/b/deep", "round", "short", "short/b", "missing", "a/../../ngoài"] {
            assert!(!holds(&work, &work.join(p)), "{p}");
        }
        assert!(!holds(&work, &out) && !holds(&work, d.path()));

        for p in ["a", "a/x.txt", "a/b", "elsewhere", "a/b/deep", "round", "short"] {
            assert!(has(&work, &work.join(p)), "{p}");
        }
        for p in ["", "missing", "elsewhere/keep.txt", "a/b/deep/keep.txt", "../ngoài/keep.txt"] {
            assert!(!has(&work, &work.join(p)), "{p}");
            assert!(remove(&work, &work.join(p)).is_err(), "{p}");
        }
        assert!(!has(&work, &work) && !has(&work, &out) && !has(&work, d.path()) && remove(&work, &work).is_err() && remove(&work, &out).is_err());
        assert!(out.join("keep.txt").exists() && work.join("a/x.txt").exists());

        // A link goes itself, and a folder goes with the links in it, never with what they lead to.
        remove(&work, &work.join("elsewhere")).unwrap();
        remove(&work, &work.join("short")).unwrap();
        assert!(!is_link(&work.join("elsewhere")) && work.join("a/x.txt").exists());
        remove(&work, &work.join("a")).unwrap();
        assert!(!work.join("a").exists() && fs::read(out.join("keep.txt")).unwrap() == b"keep");
    }

    #[test]
    fn files_that_may_only_be_read_and_deep_folders_go() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("tree/a/only.txt");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "x").unwrap();
        let mut p = fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&f, p.clone()).unwrap();
        remove(d.path(), &d.path().join("tree")).unwrap();
        let one = d.path().join("one.txt");
        fs::write(&one, "x").unwrap();
        fs::set_permissions(&one, p).unwrap();
        remove(d.path(), &one).unwrap();
        assert!(!one.exists());

        let mut deep = crate::files::plain(d.path().canonicalize().unwrap()).join("deep");
        for _ in 0..200 {
            deep.push("d");
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("leaf.txt"), "x").unwrap();
        assert!(holds(d.path(), &deep) || cfg!(windows));
        remove(d.path(), &d.path().join("deep")).unwrap();
        assert!(!d.path().join("deep").exists());
    }
}
