//! What a document in the preview may reach: web pages after a question, and files below its own folder.
use crate::files::plain;
use crate::terminal::links::{is_link, percent_decode};
use std::io::Read;
use std::path::{Path, PathBuf};
use url::Url;

/// The largest picture that a document shows.
pub const MAX_IMAGE: u64 = 16 << 20;

fn acceptable(href: &str) -> bool {
    !href.is_empty() && href.encode_utf16().count() <= 4096 && !href.chars().any(|c| c < ' ' || c == '\x7f')
}

/// `word:` at the start, so that no path of the folder is meant.
pub fn has_scheme(href: &str) -> bool {
    href.starts_with("//") || href.split_once(':').is_some_and(|(s, _)| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
}

/// A page on the web: `http` or `https`, with a host and without a name and a password in it.
pub fn external_url(href: &str) -> Option<Url> {
    let slashes = href.split_once(':').is_some_and(|(_, r)| r.starts_with("//") && !r.starts_with("///"));
    let u = Url::parse(href).ok().filter(|_| acceptable(href) && slashes)?;
    (matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty()) && u.username().is_empty() && u.password().is_none() && !href.contains('\\')).then_some(u)
}

/// What is asked before a page opens: the site on its own line (a foreign name as it is sent, so that a look-alike shows) and
/// the address, whose end stays visible.
pub fn confirmation(u: &Url) -> String {
    const START: usize = 110;
    const END: usize = 50;
    let mut address = u.as_str().to_owned();
    let n = address.chars().count();
    if n > START + END + 1 {
        address = address.chars().take(START).chain(['…']).chain(address.chars().skip(n - END)).collect();
    }
    format!("Open this link in your web browser?\n\nSite: {}\n\n{address}", u.host_str().unwrap_or(""))
}

/// The file that a relative link names: an ordinary file below the folder of the document. No other place, no way up, and
/// nothing through a symbolic link or a junction.
pub fn local_file(folder: &Path, href: &str) -> Option<PathBuf> {
    if folder.as_os_str().is_empty() || !acceptable(href) {
        return None;
    }
    let relative = percent_decode(href.split(['#', '?']).next().unwrap_or(""));
    if relative.starts_with('/') || relative.contains(['\\', ':']) || relative.chars().any(|c| c < ' ') {
        return None;
    }
    let base = std::fs::canonicalize(folder).ok()?;
    let mut path = base.clone();
    let mut any = false;
    for part in relative.split('/').filter(|p| !p.is_empty() && *p != ".") {
        // On Windows a name such as `nul` is a device wherever it stands.
        if part == ".." || (cfg!(windows) && crate::files::is_device_name(part)) {
            return None;
        }
        path.push(part);
        if is_link(&path) {
            return None;
        }
        any = true;
    }
    let real = std::fs::canonicalize(&path).ok().filter(|_| any && path.is_file())?;
    real.starts_with(&base).then(|| plain(real))
}

/// The bytes of a picture beside a document, under the same rule as its links.
pub fn local_image(folder: &Path, source: &str) -> Option<Vec<u8>> {
    let f = std::fs::File::open(local_file(folder, source)?).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.len() == 0 || m.len() > MAX_IMAGE {
        return None;
    }
    let mut bytes = vec![];
    f.take(MAX_IMAGE + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_IMAGE).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_on_the_web() {
        for yes in ["https://example.com/a?b#c", "http://example.com", "HTTPS://Example.com/ä"] {
            assert!(external_url(yes).is_some(), "{yes}");
        }
        let long = format!("https://example.com/{}", "a".repeat(5000));
        for no in [
            "javascript:alert(1)",
            "file:///C:/Windows/win.ini",
            "mailto:a@example.com",
            "ms-settings:privacy",
            "https:///path",
            "https:example.com",
            "https://user:pass@example.com",
            "https://user@example.com",
            "https://example.com\\@evil.test",
            "https://example.com/\x01",
            " https://example.com/\n",
            "//example.com",
            "",
            &long,
        ] {
            assert!(external_url(no).is_none(), "{no}");
        }
        let text = |u: &str| confirmation(&external_url(u).unwrap());
        assert_eq!(text("https://example.com/a"), "Open this link in your web browser?\n\nSite: example.com\n\nhttps://example.com/a");
        assert!(text("https://examplé.com/").contains("Site: xn--"));
        let t = text(&format!("https://example.com/{}/the-end", "a".repeat(3000)));
        assert!(t.chars().count() < 260 && t.contains('…') && t.ends_with("/the-end"), "{t}");
    }

    #[test]
    fn files_beside_a_document() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path();
        std::fs::create_dir_all(base.join("docs/sub")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        for f in ["docs/a.md", "docs/sub/b.md", "docs/Tiếng Việt.md", "outside.md", "outside/x.md"] {
            std::fs::write(base.join(f), "x").unwrap();
        }
        let docs = base.join("docs");
        let real = |f: &str| Some(plain(std::fs::canonicalize(base.join(f)).unwrap()));
        for (href, file) in [
            ("a.md", "docs/a.md"),
            ("./a.md", "docs/a.md"),
            ("sub/b.md#heading", "docs/sub/b.md"),
            ("sub/b.md?x=1", "docs/sub/b.md"),
            ("sub%2Fb.md", "docs/sub/b.md"),
            ("Ti%E1%BA%BFng%20Vi%E1%BB%87t.md", "docs/Tiếng Việt.md"),
        ] {
            assert_eq!(local_file(&docs, href), real(file), "{href}");
        }
        let full = docs.join("a.md").to_string_lossy().into_owned();
        for no in [
            "../outside.md", "sub/../../outside.md", "%2e%2e/outside.md", "sub/../a.md", "/a.md", &full, "a.md:stream", "sub\\b.md", "%5C%5Cserver%5Cshare%5Ca.md", "//server/share/a.md",
            "missing.md", "sub", ".", "", "a.md%0A", "file:a.md",
        ] {
            assert_eq!(local_file(&docs, no), None, "{no}");
            assert_eq!(local_image(&docs, no), None, "{no}");
        }
        assert_eq!(local_file(Path::new(""), "a.md"), None);
        assert_eq!(local_image(&docs, "a.md"), Some(b"x".to_vec()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(base.join("outside"), docs.join("escape")).unwrap();
            symlink(base.join("outside.md"), docs.join("s.md")).unwrap();
            assert_eq!(local_file(&docs, "escape/x.md"), None);
            assert_eq!(local_file(&docs, "s.md"), None);
            // The folder itself may be reached through a link: the user opened the document there.
            symlink(&docs, base.join("way")).unwrap();
            assert_eq!(local_file(&base.join("way"), "a.md"), real("docs/a.md"));
        }
    }
}
