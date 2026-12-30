//! `~/.claude/ide/PORT.lock`, by which Claude Code finds the editor. It holds the token, so only its user may read it.
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn lock_folder() -> Option<PathBuf> {
    let own = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".claude"));
    Some(own.or(home)?.join("ide"))
}

pub struct Lock {
    file: PathBuf,
    /// The folder was made for it, and goes with it when it is empty.
    made: bool,
}

impl Lock {
    pub fn write(folder: &Path, port: u16, name: &str, folders: &[PathBuf], token: &str) -> Result<Self, String> {
        let made = !folder.exists();
        fs::create_dir_all(folder).map_err(|e| format!("{} could not be made: {e}", folder.display()))?;
        let json = serde_json::json!({
            "pid": std::process::id(), "workspaceFolders": folders, "ideName": name, "transport": "ws",
            "runningInWindows": cfg!(windows), "authToken": token,
        });
        let file = folder.join(format!("{port}.lock"));
        // A file of that name is not opened: who may read it was not set here.
        let _ = fs::remove_file(&file);
        let written = private_file(&file).and_then(|mut f| f.write_all(json.to_string().as_bytes()));
        if let Err(e) = written {
            let _ = fs::remove_file(&file);
            return Err(e.to_string());
        }
        Ok(Self { file, made })
    }
    pub fn folder(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new(""))
    }
    /// Lets the file stand.
    pub fn forget(mut self) {
        self.file.clear();
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let _ = fs::remove_file(&self.file);
        if self.made {
            let _ = fs::remove_dir(self.folder());
        }
    }
}

/// Files that windows of this editor left behind when they were ended.
pub fn remove_stale(folder: &Path, name: &str) {
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "lock") || e.metadata().is_ok_and(|m| m.len() > 64 * 1024) {
            continue;
        }
        let Some(v) = fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { continue };
        let pid = v["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).unwrap_or(0);
        if v["ideName"].as_str().is_some_and(|n| n.starts_with(name)) && pid != 0 && pid != std::process::id() && !runs(pid) {
            let _ = fs::remove_file(p);
        }
    }
}

#[cfg(unix)]
fn private_file(p: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(p)
}
#[cfg(unix)]
fn runs(pid: u32) -> bool {
    // Without a library for signals: `kill -0` says it, and a user that may not signal it hears so.
    let o = std::process::Command::new("kill").args(["-0", &pid.to_string()]).output();
    o.map_or(true, |o| o.status.success() || String::from_utf8_lossy(&o.stderr).to_lowercase().contains("permitted"))
}

/// Made empty and closed to others first, so that the token never stands in a file that another account could read.
#[cfg(windows)]
fn private_file(p: &Path) -> std::io::Result<File> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W, SET_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_USER,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenUser, DACL_SECURITY_INFORMATION, NO_INHERITANCE, PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    drop(OpenOptions::new().write(true).create_new(true).open(p)?);
    let fail = || Err(std::io::Error::last_os_error());
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return fail();
        }
        // u64, so that the structure at the start is aligned.
        let mut user = [0u64; 64];
        let mut size = 0;
        let got = GetTokenInformation(token, TokenUser, user.as_mut_ptr().cast(), size_of_val(&user) as u32, &mut size);
        CloseHandle(token);
        if got == 0 {
            return fail();
        }
        let mut access: EXPLICIT_ACCESS_W = std::mem::zeroed();
        access.grfAccessPermissions = FILE_ALL_ACCESS;
        access.grfAccessMode = SET_ACCESS;
        access.grfInheritance = NO_INHERITANCE;
        access.Trustee.TrusteeForm = TRUSTEE_IS_SID;
        access.Trustee.TrusteeType = TRUSTEE_IS_USER;
        access.Trustee.ptstrName = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid.cast();
        let mut list = std::ptr::null_mut();
        let code = SetEntriesInAclW(1, &access, std::ptr::null(), &mut list);
        if code != 0 {
            return Err(std::io::Error::from_raw_os_error(code as i32));
        }
        let name: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        let code = SetNamedSecurityInfoW(name.as_ptr().cast_mut(), SE_FILE_OBJECT, what, std::ptr::null_mut(), std::ptr::null_mut(), list, std::ptr::null_mut());
        LocalFree(list.cast());
        if code != 0 {
            return Err(std::io::Error::from_raw_os_error(code as i32));
        }
    }
    OpenOptions::new().write(true).truncate(true).open(p)
}
#[cfg(windows)]
fn runs(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let runs = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_files_go() {
        let d = tempfile::tempdir().unwrap();
        let write = |n: &str, ide: &str, pid: u32| fs::write(d.path().join(n), serde_json::json!({"ideName": ide, "pid": pid}).to_string()).unwrap();
        write("1.lock", "Euklid Editor", 0x3fff_fffe);
        write("2.lock", "Another", 0x3fff_fffe);
        write("3.lock", "Euklid Editor", std::process::id());
        remove_stale(d.path(), "Euklid Editor");
        let left: Vec<bool> = [1, 2, 3].iter().map(|n| d.path().join(format!("{n}.lock")).exists()).collect();
        assert_eq!(left, [false, true, true]);
    }
}
