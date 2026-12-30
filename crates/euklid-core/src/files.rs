//! Writing files so that nobody ever sees half of one.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// What a file held when it was read or written: the hash of its bytes.
pub type Hash = [u8; 32];

/// Whether Windows keeps a name for a device (`nul`, `COM1.txt`, `conout$`).
pub fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || stem.strip_prefix("COM").or(stem.strip_prefix("LPT")).is_some_and(|n| {
            let mut c = n.chars();
            c.next().is_some_and(|d| matches!(d, '1'..='9' | '¹' | '²' | '³')) && c.next().is_none()
        })
}

/// Why a name cannot be used for a file or folder. The rules of Windows hold everywhere, so that a folder can be shared.
pub fn name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("Provide a name.".into());
    }
    if name == "." || name == ".." {
        return Some("Provide a name, not a path.".into());
    }
    if name.chars().any(|c| c < ' ' || "<>:\"/\\|?*".contains(c)) {
        return Some("A name cannot contain control characters or any of < > : \" / \\ | ? *.".into());
    }
    if name.ends_with(['.', ' ']) {
        return Some("A name cannot end with a dot or a space on Windows.".into());
    }
    is_device_name(name).then(|| format!("\"{name}\" is a reserved name on Windows."))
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
    let target = follow_links(path);
    if target.is_dir() {
        return Err(io::Error::new(io::ErrorKind::IsADirectory, "A folder with this name already exists."));
    }
    sys::write(&target, bytes, &current)
}

/// Where a write to `path` goes: through symbolic links, also through one whose file is not there yet.
fn follow_links(path: &Path) -> PathBuf {
    let mut p = path.to_owned();
    for _ in 0..32 {
        let Ok(to) = fs::read_link(&p) else { break };
        p = p.parent().unwrap_or(Path::new("")).join(to);
    }
    p
}

fn denied(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, text)
}
const READ_ONLY: &str = "The file is read-only. Allow writing to it, or use Save As to save a copy.";
const NOT_YOURS: &str = "You do not have permission to change this file. Use Save As to save a copy somewhere else.";
const NOT_YOUR_FOLDER: &str = "You do not have permission to create files in this folder. Use Save As to save somewhere else.";

/// A new file beside `target` with a name of its own.
fn temporary(target: &Path, options: &OpenOptions) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let p = folder.join(format!(".euklid-{}-{n}.tmp", std::process::id()));
        match options.open(&p) {
            Ok(f) => return Ok((p, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(denied(NOT_YOUR_FOLDER)),
            Err(e) => return Err(e),
        }
    }
}

#[cfg(unix)]
mod sys {
    use super::*;
    use std::os::unix::fs::{fchown, MetadataExt, OpenOptionsExt};

    pub fn write(target: &Path, bytes: &[u8], current: &dyn Fn(&Path) -> bool) -> io::Result<bool> {
        let old = fs::metadata(target).ok();
        if let Some(m) = &old {
            if m.permissions().readonly() {
                return Err(denied(READ_ONLY));
            }
            // The file's own rights count, not only the folder's.
            let mut f = OpenOptions::new().write(true).open(target).map_err(|e| if e.kind() == io::ErrorKind::PermissionDenied { denied(NOT_YOURS) } else { e })?;
            if m.nlink() > 1 || !m.is_file() {
                if !current(target) {
                    return Ok(false);
                }
                let more = (bytes.len() as u64).saturating_sub(m.len());
                if m.is_file() && more > 0 {
                    // Room for all of it first: on a full disk the old text stays whole.
                    use std::os::fd::AsRawFd;
                    // SAFETY: the file is open for the call.
                    let e = unsafe { libc::posix_fallocate(f.as_raw_fd(), m.len() as _, more as _) };
                    if e != 0 && e != libc::EOPNOTSUPP && e != libc::EINVAL && e != libc::ENODEV {
                        let _ = f.set_len(m.len());
                        return Err(io::Error::from_raw_os_error(e));
                    }
                }
                f.write_all(bytes)?;
                if m.is_file() {
                    f.set_len(bytes.len() as u64)?;
                    f.sync_all()?;
                }
                return Ok(true);
            }
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        if old.is_some() {
            // Until it has the rights of the old file, nobody else reads it.
            options.mode(0o600);
        }
        let (temp, mut f) = temporary(target, &options)?;
        let result = (|| {
            f.write_all(bytes)?;
            if let Some(m) = &old {
                let new = f.metadata()?;
                if (new.uid(), new.gid()) != (m.uid(), m.gid()) {
                    let _ = fchown(&f, Some(m.uid()), Some(m.gid())).or_else(|_| fchown(&f, None, Some(m.gid())));
                }
                f.set_permissions(m.permissions())?;
            }
            f.sync_all()?;
            drop(f);
            if !current(target) {
                return Ok(false);
            }
            // Another file may have taken the name while this one was written.
            let same = |m: &fs::Metadata| old.as_ref().is_some_and(|o| (o.dev(), o.ino()) == (m.dev(), m.ino()));
            if old.is_some() && !fs::metadata(target).is_ok_and(|m| same(&m)) && !current(target) {
                return Ok(false);
            }
            fs::rename(&temp, target)?;
            // The name is on the disk too, where the file system can say so.
            if let Some(d) = target.parent().and_then(|p| File::open(p).ok()) {
                let _ = d.sync_all();
            }
            Ok(true)
        })();
        if !matches!(result, Ok(true)) {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

/// As the original does it: the rename goes over the target in one step, with the target's access list, creation time and
/// attributes on the new file. A step that cannot keep them stops the save instead.
#[cfg(windows)]
mod sys {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SetSecurityInfo, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::Storage::FileSystem::*;

    const IN_USE: &str = "Another program is using this file, so it could not be replaced. Close the file in that program, or wait a moment, and save again.";
    const REPLACE_IF_EXISTS: u32 = 1;
    const POSIX_SEMANTICS: u32 = 2;
    const ATTEMPTS: u32 = 12;
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(40);
    const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

    fn wide(p: &Path) -> Vec<u16> {
        // The long form has no limit of 260 characters.
        let full = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
        let s = full.to_string_lossy();
        let long = match s.strip_prefix(r"\\") {
            _ if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") => full.as_os_str().to_owned(),
            Some(rest) => format!(r"\\?\UNC\{rest}").into(),
            None => {
                let mut l = std::ffi::OsString::from(r"\\?\");
                l.push(&full);
                l
            }
        };
        long.encode_wide().chain([0]).collect()
    }
    fn code(e: &io::Error) -> u32 {
        e.raw_os_error().unwrap_or(0) as u32
    }
    fn busy(c: u32) -> bool {
        matches!(c, ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_USER_MAPPED_FILE)
    }
    fn details(f: &File) -> Option<BY_HANDLE_FILE_INFORMATION> {
        // SAFETY: the handle is open for the call and the struct is plain data.
        unsafe {
            let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            (GetFileInformationByHandle(f.as_raw_handle() as _, &mut i) != 0).then_some(i)
        }
    }

    /// The access list to carry over. `Err` when it cannot be read: the new file could then let in more people.
    struct Access {
        descriptor: PSECURITY_DESCRIPTOR,
        list: *mut ACL,
        protected: bool,
    }
    impl Drop for Access {
        fn drop(&mut self) {
            // SAFETY: the system allocated it and nothing else frees it.
            unsafe { LocalFree(self.descriptor as _) };
        }
    }
    fn access(target: &[u16]) -> Result<Option<Access>, ()> {
        // SAFETY: the name ends with a zero, the out pointers are ours, and entries are read inside the list the system returned.
        unsafe {
            let (mut descriptor, mut list) = (std::ptr::null_mut(), std::ptr::null_mut());
            if GetNamedSecurityInfoW(target.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, std::ptr::null_mut(), std::ptr::null_mut(), &mut list, std::ptr::null_mut(), &mut descriptor) != ERROR_SUCCESS {
                return Err(());
            }
            let mut a = Access { descriptor, list, protected: false };
            if list.is_null() {
                return Ok(None);
            }
            let (mut control, mut revision) = (0, 0);
            if GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) == 0 {
                return Err(());
            }
            a.protected = control & SE_DACL_PROTECTED != 0;
            let own = (0..(*list).AceCount as u32).any(|i| {
                let mut entry = std::ptr::null_mut();
                GetAce(list, i, &mut entry) != 0 && (*(entry as *const ACE_HEADER)).AceFlags as u32 & INHERITED_ACE == 0
            });
            // What the folder gives anyway needs no copy.
            Ok((a.protected || own).then_some(a))
        }
    }

    /// What a file carries beside its text: marks of a download, notes of other programs. A new file would come without them.
    fn copy_streams(from: &Path, to: &Path) -> io::Result<()> {
        // SAFETY: plain data; the name ends with a zero and lives through the call.
        let (find, mut data) = unsafe {
            let mut data: WIN32_FIND_STREAM_DATA = std::mem::zeroed();
            (FindFirstStreamW(wide(from).as_ptr(), FindStreamInfoStandard, &mut data as *mut _ as _, 0), data)
        };
        if find == INVALID_HANDLE_VALUE {
            // None at all, or a file system without them.
            return Ok(());
        }
        let mut result = Ok(());
        loop {
            let end = data.cStreamName.iter().position(|&c| c == 0).unwrap_or(data.cStreamName.len());
            // `:name:$DATA`, and `::$DATA` for the text itself.
            let name = String::from_utf16_lossy(&data.cStreamName[..end]);
            if let Some(n) = name.strip_suffix(":$DATA").filter(|n| n.len() > 1) {
                let at = |p: &Path| {
                    let mut s = p.as_os_str().to_owned();
                    s.push(n);
                    PathBuf::from(s)
                };
                result = (|| {
                    let mut from = OpenOptions::new().read(true).share_mode(SHARE_ALL).open(at(from))?;
                    let mut to = OpenOptions::new().write(true).create(true).truncate(true).share_mode(SHARE_ALL).open(at(to))?;
                    io::copy(&mut from, &mut to)
                })()
                .map(|_| ());
            }
            // SAFETY: the search is open and the data is ours.
            if result.is_err() || unsafe { FindNextStreamW(find, &mut data as *mut _ as _) } == 0 {
                break;
            }
        }
        // SAFETY: opened above.
        unsafe { FindClose(find) };
        result
    }

    fn rename_over(f: &File, target: &[u16], posix: bool) -> u32 {
        let name = &target[..target.len() - 1];
        let bytes = std::mem::size_of_val(name);
        let size = std::mem::size_of::<FILE_RENAME_INFO>() + bytes;
        let mut buffer = vec![0u64; size.div_ceil(8)];
        let info = buffer.as_mut_ptr() as *mut FILE_RENAME_INFO;
        // SAFETY: the buffer is large enough for the struct and the name behind it, and is aligned for it.
        unsafe {
            (*info).Anonymous.Flags = if posix { REPLACE_IF_EXISTS | POSIX_SEMANTICS } else { 1 };
            (*info).FileNameLength = bytes as u32;
            std::ptr::copy_nonoverlapping(name.as_ptr(), std::ptr::addr_of_mut!((*info).FileName) as *mut u16, name.len());
            let class = if posix { FileRenameInfoEx } else { FileRenameInfo };
            if SetFileInformationByHandle(f.as_raw_handle() as _, class, info as _, size as u32) != 0 { ERROR_SUCCESS } else { GetLastError() }
        }
    }

    fn write_in_place(target: &Path, bytes: &[u8], current: &dyn Fn(&Path) -> bool) -> io::Result<bool> {
        let open = OpenOptions::new().write(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(target);
        let mut f = open.map_err(|e| match code(&e) {
            ERROR_ACCESS_DENIED => denied(NOT_YOURS),
            c if busy(c) => io::Error::new(io::ErrorKind::ResourceBusy, IN_USE),
            _ => e,
        })?;
        if !current(target) {
            return Ok(false);
        }
        // Room for all of it first: on a full disk the old text stays whole.
        let old = f.metadata()?.len();
        if bytes.len() as u64 > old {
            if let Err(e) = f.set_len(bytes.len() as u64) {
                let _ = f.set_len(old);
                return Err(e);
            }
        }
        f.write_all(bytes)?;
        f.set_len(bytes.len() as u64)?;
        f.sync_all()?;
        Ok(true)
    }

    pub fn write(target: &Path, bytes: &[u8], current: &dyn Fn(&Path) -> bool) -> io::Result<bool> {
        let name = wide(target);
        // SAFETY: the name ends with a zero.
        let attributes = unsafe { GetFileAttributesW(name.as_ptr()) };
        let exists = attributes != INVALID_FILE_ATTRIBUTES;
        let (mut list, mut old) = (None, None);
        if exists {
            if attributes & FILE_ATTRIBUTE_READONLY != 0 {
                return Err(denied(READ_ONLY));
            }
            // A rename needs rights on the folder only, so the file's own are asked for first.
            if let Err(e) = OpenOptions::new().access_mode(FILE_WRITE_DATA | DELETE).share_mode(SHARE_ALL).open(target) {
                if code(&e) == ERROR_ACCESS_DENIED {
                    return Err(denied(NOT_YOURS));
                }
            }
            match access(&name) {
                Ok(l) => list = l,
                Err(()) => return write_in_place(target, bytes, current),
            }
            if attributes & FILE_ATTRIBUTE_ENCRYPTED != 0 {
                // A new file beside it would be in the clear.
                return write_in_place(target, bytes, current);
            }
            old = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(SHARE_ALL).open(target).ok().and_then(|f| details(&f));
            if old.is_some_and(|d| d.nNumberOfLinks > 1) {
                return write_in_place(target, bytes, current);
            }
        }
        let mut options = OpenOptions::new();
        options.access_mode(GENERIC_WRITE | DELETE | READ_CONTROL | WRITE_DAC).share_mode(0).write(true).create_new(true);
        let (temp, mut f) = temporary(target, &options)?;
        let result = (|| {
            f.write_all(bytes)?;
            if exists {
                copy_streams(target, &temp).map_err(|e| io::Error::new(e.kind(), format!("What the file carries beside its text could not be kept, so it was not replaced. {e}")))?;
            }
            f.sync_all()?;
            if let Some(d) = &old {
                let kept = d.dwFileAttributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED);
                // SAFETY: plain data; zero leaves a time as it is.
                let mut basic: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
                basic.CreationTime = (d.ftCreationTime.dwHighDateTime as i64) << 32 | d.ftCreationTime.dwLowDateTime as i64;
                if kept != 0 {
                    basic.FileAttributes = kept | FILE_ATTRIBUTE_ARCHIVE;
                }
                // SAFETY: the handle is open and the size is that of the struct.
                let ok = unsafe { SetFileInformationByHandle(f.as_raw_handle() as _, FileBasicInfo, &basic as *const _ as _, std::mem::size_of_val(&basic) as u32) };
                if ok == 0 {
                    let e = io::Error::last_os_error();
                    return Err(io::Error::new(e.kind(), format!("The file's attributes could not be kept, so it was not replaced. {e}")));
                }
            }
            if let Some(a) = &list {
                let what = DACL_SECURITY_INFORMATION | if a.protected { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
                // SAFETY: the list lives in `a` and the handle is open.
                let c = unsafe { SetSecurityInfo(f.as_raw_handle() as _, SE_FILE_OBJECT, what, std::ptr::null_mut(), std::ptr::null_mut(), a.list, std::ptr::null()) };
                if c != ERROR_SUCCESS {
                    let e = io::Error::from_raw_os_error(c as i32);
                    return Err(io::Error::new(e.kind(), format!("The file's permissions could not be kept, so it was not replaced. {e}")));
                }
            }
            // Other writers are kept out while the target is compared and replaced.
            let commit = |posix: bool| -> Option<u32> {
                if !exists {
                    return current(target).then(|| rename_over(&f, &name, posix));
                }
                let lock = match OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(target) {
                    Ok(l) => l,
                    Err(e) if busy(code(&e)) => return Some(code(&e)),
                    Err(_) => return current(target).then(|| rename_over(&f, &name, posix)),
                };
                let key = |d: BY_HANDLE_FILE_INFORMATION| (d.dwVolumeSerialNumber, d.nFileIndexHigh, d.nFileIndexLow);
                let same = old.map(key) == details(&lock).map(key);
                if !(same || old.is_none()) || !current(target) {
                    return None;
                }
                if !posix {
                    // The older rename does not go over an open file.
                    drop(lock);
                }
                Some(rename_over(&f, &name, posix))
            };
            let mut posix = true;
            let mut c = commit(posix);
            if matches!(c, Some(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION)) {
                // FAT and some shares know only the older rename.
                posix = false;
                c = commit(posix);
            }
            for _ in 1..ATTEMPTS {
                if !c.is_some_and(busy) {
                    break;
                }
                std::thread::sleep(PAUSE);
                c = commit(posix);
            }
            match c {
                None => Ok(false),
                Some(ERROR_SUCCESS) => Ok(true),
                Some(c) if exists && busy(c) => Err(io::Error::new(io::ErrorKind::ResourceBusy, IN_USE)),
                Some(c) => Err(io::Error::from_raw_os_error(c as i32)),
            }
        })();
        drop(f);
        if !matches!(result, Ok(true)) {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

/// Gives a file or folder another name, and never puts it over something that is there.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let taken = || io::Error::new(io::ErrorKind::AlreadyExists, format!("{} already exists.", to.file_name().unwrap_or_default().to_string_lossy()));
    if fs::symlink_metadata(to).is_ok() && !same_entry(from, to) {
        return Err(taken());
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput));
        let (a, b) = (c(from)?, c(to)?);
        // SAFETY: both names end with a zero and live through the call.
        if unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EEXIST) if !same_entry(from, to) => return Err(taken()),
            // An older kernel or a file system without it; the look above has to do.
            Some(libc::EINVAL | libc::ENOSYS | libc::EEXIST) => {}
            _ => return Err(e),
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let w = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
        let (a, b) = (w(from), w(to));
        // SAFETY: both names end with a zero and live through the call. Without flags an existing file is left alone.
        if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } != 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        return Err(if e.kind() == io::ErrorKind::AlreadyExists { taken() } else { e });
    }
    #[cfg(not(windows))]
    fs::rename(from, to)
}

/// The same entry under two spellings, as `a.txt` and `A.TXT` where case does not count.
fn same_entry(a: &Path, b: &Path) -> bool {
    let fold = |p: &Path| p.to_string_lossy().to_lowercase();
    a == b || (fold(a) == fold(b) && matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y))
}

/// What one open file is, whatever it is called: the path with its links resolved, in one case where case does not count.
pub fn identity(p: &Path) -> PathBuf {
    let full = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
    let real = fs::canonicalize(&full).unwrap_or_else(|_| {
        // A file that is not there yet: its folder says where it will be.
        match (full.parent().and_then(|d| fs::canonicalize(d).ok()), full.file_name()) {
            (Some(d), Some(n)) => d.join(n),
            _ => full.clone(),
        }
    });
    if cfg!(windows) { real.to_string_lossy().to_lowercase().into() } else { real }
}

/// `\\?\C:\a` as `C:\a`: the first is what Windows answers when a path is resolved, and nothing else writes it.
pub fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if s.as_bytes().get(1) == Some(&b':') => s.into(),
        _ => p,
    }
}

/// The names of `p` after those of `root`. Case counts only where the system says so.
pub(crate) fn strip(root: &Path, p: &Path) -> Option<Vec<String>> {
    let mut rest = p.components();
    for r in root.components() {
        let (a, b) = (r.as_os_str().to_string_lossy(), rest.next()?.as_os_str().to_string_lossy().into_owned());
        if a != b && !(cfg!(windows) && a.to_lowercase() == b.to_lowercase()) {
            return None;
        }
    }
    let names: Vec<_> = rest.map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    (!names.iter().any(|n| n == "..")).then_some(names)
}
/// A path below a folder, with `/`; either may be named through a link.
pub fn below(root: &Path, p: &Path) -> Option<String> {
    let below = |root: &Path, p: &Path| strip(root, p).filter(|n| !n.is_empty()).map(|n| n.join("/"));
    below(root, p).or_else(|| below(&fs::canonicalize(root).ok()?, &fs::canonicalize(p).ok()?))
}
/// Where a file is after `from`, itself or a folder above it, became `to`.
pub fn renamed(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    strip(from, p).map(|names| names.iter().fold(to.to_owned(), |p, n| p.join(n)))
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

    #[test]
    fn a_new_name_never_covers_a_file() {
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        fs::write(at("a.txt"), "a").unwrap();
        fs::write(at("b.txt"), "b").unwrap();
        assert_eq!(rename_new(&at("a.txt"), &at("b.txt")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!((fs::read(at("a.txt")).unwrap(), fs::read(at("b.txt")).unwrap()), (b"a".to_vec(), b"b".to_vec()));
        rename_new(&at("a.txt"), &at("A.TXT")).unwrap();
        assert_eq!(fs::read(at("A.TXT")).unwrap(), b"a");
        // Where case counts, the other file is another one.
        if fs::write(at("ế.txt"), "1").is_ok() && !at("Ế.txt").exists() {
            fs::write(at("Ế.txt"), "2").unwrap();
            assert!(rename_new(&at("ế.txt"), &at("Ế.txt")).is_err());
            assert_eq!(fs::read(at("Ế.txt")).unwrap(), b"2");
        }
        fs::create_dir(at("folder")).unwrap();
        assert!(rename_new(&at("b.txt"), &at("folder")).is_err() && rename_new(&at("folder"), &at("b.txt")).is_err());
        rename_new(&at("folder"), &at("other")).unwrap();
        assert!(rename_new(&at("none"), &at("x")).is_err());
    }

    #[test]
    fn a_file_is_the_same_by_any_of_its_names() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Tệp.txt");
        fs::write(&p, "").unwrap();
        assert_eq!(identity(&p), identity(&d.path().join(".").join("Tệp.txt")));
        assert_ne!(identity(&p), identity(&d.path().join("khác.txt")));
        // Not there yet, but its folder is.
        assert_eq!(identity(&d.path().join("new")), identity(&d.path().join("./new")));
        if cfg!(windows) {
            assert_eq!(identity(&p), identity(&d.path().join("TỆP.TXT")));
        }
    }

    /// Readers see the old text or the new one, whole, whenever they look; and a file that another writer changed is kept.
    #[test]
    fn nobody_sees_half_a_file() {
        use std::sync::atomic::AtomicBool;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("shared.txt");
        let text = |i: usize| format!("{i}\n").repeat(20_000 + i * 100).into_bytes();
        write_atomically(&p, &text(0)).unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            let reader = s.spawn(|| {
                let mut seen = 0;
                while !done.load(Ordering::Relaxed) {
                    // On Windows a reader may find the name taken for a moment.
                    let Ok(b) = fs::read(&p) else { continue };
                    let i: usize = std::str::from_utf8(&b).unwrap().lines().next().unwrap().parse().unwrap();
                    assert!(b == text(i), "half of {i}");
                    seen += 1;
                }
                seen
            });
            for i in 1..60 {
                write_atomically(&p, &text(i)).unwrap();
            }
            done.store(true, Ordering::Relaxed);
            assert!(reader.join().unwrap() > 0);
        });
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn what_cannot_be_written_says_so_and_stays() {
        let d = tempfile::tempdir().unwrap();
        assert!(write_atomically(&d.path().join("no/such/folder.txt"), b"x").is_err());
        assert_eq!(write_atomically(d.path(), b"x").unwrap_err().kind(), io::ErrorKind::IsADirectory);
        let p = d.path().join("ro.txt");
        fs::write(&p, "old").unwrap();
        let mut rights = fs::metadata(&p).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&p, rights.clone()).unwrap();
        assert_eq!(write_atomically(&p, b"new").unwrap_err().to_string(), READ_ONLY);
        assert_eq!(fs::read(&p).unwrap(), b"old");
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        fs::set_permissions(&p, rights).unwrap();
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }

    /// `/dev/full` takes a file and no byte, as a full disk does.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_is_not_a_success() {
        assert!(write_atomically(Path::new("/dev/full"), b"text").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_keeps_what_belongs_to_the_file() {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ẩn.txt");
        fs::write(&p, "old").unwrap();
        assert!(std::process::Command::new("attrib").arg("+h").arg(&p).status().unwrap().success());
        let made = fs::metadata(&p).unwrap().creation_time();
        // Only this user may read it: the new file must not take the folder's wider list.
        let user = std::env::var("USERNAME").unwrap();
        assert!(std::process::Command::new("icacls").arg(&p).args(["/inheritance:r", "/grant:r"]).arg(format!("{user}:F")).status().unwrap().success());
        let list = |p: &Path| String::from_utf8_lossy(&std::process::Command::new("icacls").arg(p).output().unwrap().stdout).into_owned();
        let before = list(&p);
        let beside = |n: &str| PathBuf::from(format!("{}:{n}", p.display()));
        fs::write(beside("ghi chú"), "một").unwrap();
        fs::write(beside("Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        write_atomically(&p, b"new").unwrap();
        assert_eq!(fs::read_to_string(beside("ghi chú")).unwrap(), "một");
        assert_eq!(fs::read_to_string(beside("Zone.Identifier")).unwrap(), "[ZoneTransfer]\r\nZoneId=3\r\n");
        let m = fs::metadata(&p).unwrap();
        assert_eq!((fs::read(&p).unwrap(), m.creation_time(), m.file_attributes() & 2), (b"new".to_vec(), made, 2));
        assert_eq!(list(&p), before);
        // A program that reads it and lets others delete does not stand in the way; one that keeps it does, and the text stays.
        let open = OpenOptions::new().read(true).share_mode(7).open(&p).unwrap();
        write_atomically(&p, b"newer").unwrap();
        drop(open);
        let held = OpenOptions::new().read(true).share_mode(1).open(&p).unwrap();
        let e = write_atomically(&p, b"never").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::ResourceBusy, "{e}");
        drop(held);
        assert_eq!(fs::read(&p).unwrap(), b"newer");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        // A long path, and one name of two.
        let mut deep = d.path().to_owned();
        for _ in 0..12 {
            deep = deep.join("một thư mục có tên khá dài để vượt giới hạn");
        }
        if fs::create_dir_all(format!(r"\\?\{}", deep.display())).is_ok() {
            write_atomically(&deep.join("a.txt"), b"1").unwrap();
            write_atomically(&deep.join("a.txt"), b"22").unwrap();
        }
    }

    /// `EUKLID_SMALL_DISK` names a folder on a disk of 64 KiB: `mount -t tmpfs -o size=64k tmpfs FOLDER`.
    #[test]
    fn the_old_text_outlives_a_full_disk() {
        let Some(d) = std::env::var_os("EUKLID_SMALL_DISK").map(PathBuf::from) else { return };
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        let old = "cũ ".repeat(1000).into_bytes();
        for linked in [false, true] {
            let _ = (fs::remove_file(&a), fs::remove_file(&b));
            fs::write(&a, &old).unwrap();
            if linked {
                fs::hard_link(&a, &b).unwrap();
            }
            assert!(write_atomically(&a, &vec![b'x'; 200_000]).is_err());
            assert_eq!(fs::read(&a).unwrap(), old, "linked: {linked}");
            assert_eq!(fs::read_dir(&d).unwrap().count(), 1 + usize::from(linked));
            write_atomically(&a, b"new").unwrap();
            assert_eq!(fs::read(&a).unwrap(), b"new");
        }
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
