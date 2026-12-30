//! Which paths another program may name to this one. A list of the forms that are meant, looked at after the separators are
//! made alike: Windows reads `/` and `\` alike, so a test for one spelling of a network or device path misses the mixed ones.

const LONGEST: usize = 4096;

fn sound(p: &str) -> bool {
    !p.is_empty() && p.encode_utf16().count() <= LONGEST && !p.contains('\0')
}
/// `C:/…` and no other colon: one more names an alternate data stream, and `C:name` depends on the drive's current folder.
fn on_a_drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/' && !p[2..].contains(':')
}
/// `//server/share…`, and not the devices of `//?/` and `//./`.
fn on_a_server(p: &str) -> bool {
    let Some((server, share)) = p.strip_prefix("//").and_then(|r| r.split_once('/')) else { return false };
    !p.contains(':') && !["", "?", "."].contains(&server) && !share.is_empty() && !share.starts_with('/')
}

fn is_local_on(windows: bool, p: &str) -> bool {
    sound(p) && if windows { on_a_drive(&p.replace('\\', "/")) } else { p.starts_with('/') && !p.starts_with("//") }
}
fn is_openable_on(windows: bool, p: &str) -> bool {
    let q = p.replace('\\', "/");
    sound(p) && if windows { on_a_drive(&q) || on_a_server(&q) } else { p.starts_with('/') }
}

/// On a disk of this computer. Never a network path, which would make Windows sign in to another computer, nor a device.
/// For Claude Code, which names files on its own.
pub fn is_local(p: &str) -> bool {
    is_local_on(cfg!(windows), p)
}
/// What a later start may hand to the open window: also a file on a server, which is an ordinary thing to open.
pub fn is_openable(p: &str) -> bool {
    is_openable_on(cfg!(windows), p)
}
/// Two separators at the start, in any spelling: a server or a device.
pub fn is_remote(p: &str) -> bool {
    let mut c = p.chars();
    let mut one = || c.next().is_some_and(|c| c == '/' || c == '\\');
    one() && one()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables of the original's test_open_files.
    #[test]
    fn forms() {
        for p in ["C:\\work\\a.txt", "c:/work/Tiếng Việt.txt"] {
            assert!(is_local_on(true, p) && is_openable_on(true, p), "{p}");
        }
        let long = format!("C:/{}", "a".repeat(LONGEST));
        let neither = ["/\\srv\\share\\f:x", "\\??\\UNC\\srv\\share\\f", "\\\\?\\UNC\\srv\\share\\f", "\\\\?\\C:\\a", "\\\\.\\C:\\a", "/\\.\\pipe\\x", "C:foo", "C:\\a.txt:stream", "C:", "relative\\a", "\\rooted", "/rooted", ":/resource", "", "C:\\a\0b", "//?/C:/a", "/\\?\\UNC\\srv\\share\\f", "//./C:/a", "\\\\.\\pipe\\x", "\\??\\C:\\a", "//server/share/a.txt:stream", "//server", "//server/", "///share/x", "é:/a", &long];
        for p in neither {
            assert!(!is_local_on(true, p) && !is_openable_on(true, p), "{p:.40}");
        }
        for p in ["\\\\srv\\share\\f", "//srv/share/f", "/\\srv\\share\\f", "\\/srv\\share\\f"] {
            assert!(!is_local_on(true, p) && is_openable_on(true, p) && is_remote(p), "{p}");
        }
        assert!(is_local_on(false, "/home/a.txt") && is_openable_on(false, "/home/a:b.txt"));
        assert!(!is_local_on(false, "//srv/a") && !is_local_on(false, "relative/a") && !is_local_on(false, "") && !is_openable_on(false, "relative/a"));
        assert!(!is_remote("/home") && !is_remote("C:\\\\a") && !is_remote("/"));
    }
}
