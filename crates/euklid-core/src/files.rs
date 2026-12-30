//! Writing files so that nobody ever sees half of one.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// What a file held when it was read or written: the hash of its bytes.
pub type Hash = [u8; 32];

/// Whether Windows keeps a name for a device (`nul`, `COM1.txt`).
pub fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit())
}

pub fn hash(bytes: &[u8]) -> Hash {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).into()
}
pub fn to_hex(h: &Hash) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn from_hex(s: &str) -> Option<Hash> {
    let mut h = [0; 32];
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    for (i, b) in h.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(h)
}

/// The new bytes go to a temporary file beside the target, which then takes the target's name. A symbolic link is
/// written through; a file with several hard links is written in place, so that every name sees the change.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_checked(path, bytes, |_| true).map(|_| ())
}

/// Like [`write_atomically`], but `current` looks at the target once more just before it is replaced; false keeps it.
pub fn write_checked(path: &Path, bytes: &[u8], current: impl Fn(&Path) -> bool) -> io::Result<bool> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let old = fs::metadata(&target).ok();
    if let Some(m) = &old {
        if m.permissions().readonly() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The file is read-only."));
        }
        // The file's own rights count, not only the folder's.
        OpenOptions::new().append(true).open(&target)?;
        if links(&target, m) > 1 {
            if !current(&target) {
                return Ok(false);
            }
            let mut f = OpenOptions::new().write(true).open(&target)?;
            f.write_all(bytes)?;
            f.set_len(bytes.len() as u64)?;
            f.sync_all()?;
            return Ok(true);
        }
    }
    let (temp, mut f) = temporary(&target)?;
    let result = (|| {
        f.write_all(bytes)?;
        if let Some(m) = &old {
            // Rights are kept; on Windows the replace itself keeps them.
            #[cfg(unix)]
            f.set_permissions(m.permissions())?;
            let _ = m;
        }
        f.sync_all()?;
        drop(f);
        if !current(&target) {
            return Ok(false);
        }
        replace(&temp, &target, old.is_some()).map(|_| true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn temporary(target: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let p = folder.join(format!(".euklid-{}-{n}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => return Ok((p, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(unix)]
fn links(_: &Path, m: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(m)
}
#[cfg(unix)]
fn replace(from: &Path, to: &Path, _: bool) -> io::Result<()> {
    fs::rename(from, to)
}

#[cfg(windows)]
fn links(p: &Path, _: &fs::Metadata) -> u64 {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let Ok(f) = File::open(p) else { return 1 };
    // SAFETY: the handle is open for the call and the struct is plain data.
    unsafe {
        let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(f.as_raw_handle() as _, &mut i) != 0 { i.nNumberOfLinks as u64 } else { 1 }
    }
}
/// `ReplaceFileW` keeps the target's access list, creation time and attributes. Another program that looks at the file for
/// a moment (an indexer, an antivirus) is waited for.
#[cfg(windows)]
fn replace(from: &Path, to: &Path, exists: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
    if !exists {
        return fs::rename(from, to);
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from_w, to_w) = (wide(from), wide(to));
    let mut last = io::Error::last_os_error();
    for wait in [0, 10, 30, 60, 120, 250] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        // SAFETY: both strings end with a zero and live through the call.
        let ok = unsafe {
            ReplaceFileW(to_w.as_ptr(), from_w.as_ptr(), std::ptr::null(), REPLACEFILE_IGNORE_MERGE_ERRORS, std::ptr::null(), std::ptr::null())
        };
        if ok != 0 {
            return Ok(());
        }
        last = io::Error::last_os_error();
        // Sharing or lock violation, or access denied while another handle is open.
        if !matches!(last.raw_os_error(), Some(5 | 32 | 33 | 1175 | 1176)) {
            break;
        }
    }
    // Some file systems (network shares, FAT) do not support the call.
    fs::rename(from, to).map_err(|_| last)
}

/// `712 bytes`, `3.4 KB`, `12 MB`.
pub fn size_text(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} {}", if bytes == 1 { "byte" } else { "bytes" });
    }
    let (mut n, mut unit) = (bytes as f64 / 1024.0, "KB");
    for u in ["MB", "GB"] {
        if n >= 1000.0 {
            (n, unit) = (n / 1024.0, u);
        }
    }
    if n < 9.95 { format!("{n:.1} {unit}") } else { format!("{n:.0} {unit}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let t = [1, 712, 1024, 3500, 102_400, 1_023_500, 12 << 20, 3 << 30].map(size_text);
        assert_eq!(t, ["1 byte", "712 bytes", "1.0 KB", "3.4 KB", "100 KB", "1000 KB", "12 MB", "3.0 GB"].map(String::from));
    }
    #[test]
    fn replaces_whole_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        write_atomically(&p, b"one").unwrap();
        write_atomically(&p, b"two!").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two!");
        // A changed file is left alone.
        assert!(!write_checked(&p, b"three", |_| false).unwrap());
        assert_eq!(fs::read(&p).unwrap(), b"two!");
        // Every name of a file sees the change.
        let q = dir.path().join("b.txt");
        fs::hard_link(&p, &q).unwrap();
        write_atomically(&p, b"3").unwrap();
        assert_eq!(fs::read(&q).unwrap(), b"3");
        // Nothing is left behind.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        let h = hash(b"x");
        assert_eq!(from_hex(&to_hex(&h)), Some(h));
    }

    #[cfg(unix)]
    #[test]
    fn keeps_rights_and_links() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("run.sh");
        fs::write(&p, "a").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o750)).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        write_atomically(&link, b"b").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"b");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o750);
        fs::set_permissions(&p, fs::Permissions::from_mode(0o440)).unwrap();
        assert_eq!(write_atomically(&p, b"c").unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(&p).unwrap(), b"b");
    }
}
