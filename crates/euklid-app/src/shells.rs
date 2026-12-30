//! The shells of this computer, as 1.1.1 finds and names them, and the coding agents on the PATH.
use euklid_core::terminal::agents::AGENTS;
use euklid_core::terminal::environment::find_command;
use euklid_core::terminal::profiles::Shell;
use std::path::Path;

fn is_program(p: &str) -> bool {
    let p = Path::new(p);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    p.is_file()
}
pub fn on_path(command: &str) -> Option<String> {
    if Path::new(command).is_absolute() {
        return is_program(command).then(|| command.to_owned());
    }
    find_command(command, &std::env::var_os("PATH")?.to_string_lossy(), cfg!(windows), is_program)
}

fn shell(name: &str, program: String, arguments: &[&str], icon: &str) -> Shell {
    Shell { name: name.into(), program, arguments: arguments.iter().map(|a| a.to_string()).collect(), icon: icon.into(), ..Default::default() }
}

/// The agents found, each in its own profile. On Windows a shell runs them, which stays when the agent ends.
fn agents(runner: Option<(&str, &[&str])>) -> Vec<Shell> {
    AGENTS
        .iter()
        .filter_map(|a| {
            let program = on_path(a.command)?;
            Some(match runner {
                Some((shell_program, start)) => shell(a.title, shell_program.into(), &[start, &[a.command]].concat(), "square-terminal"),
                None => shell(a.title, program, &[], "square-terminal"),
            })
        })
        .collect()
}

#[cfg(not(windows))]
pub fn detect() -> Vec<Shell> {
    let mut v = vec![];
    let own = std::env::var("SHELL").ok().filter(|s| is_program(s));
    let own_name = own.as_ref().and_then(|s| Some(Path::new(s).file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
    if let Some(s) = own {
        v.push(shell(&format!("{own_name} (default)"), s, &[], "terminal"));
    }
    for (program, name) in [("zsh", "Zsh"), ("bash", "Bash"), ("fish", "Fish"), ("sh", "sh")] {
        if program != own_name {
            v.extend(on_path(program).map(|p| shell(name, p, &[], "terminal")));
        }
    }
    v.extend(agents(None));
    v
}
#[cfg(not(windows))]
pub fn refresh_path() {}
#[cfg(not(windows))]
pub fn developer_prompts(_found: &[Shell]) -> Vec<Shell> {
    vec![]
}

#[cfg(windows)]
pub use windows::{detect, developer_prompts, refresh_path};

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::System::Registry::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn text(w: &[u16]) -> String {
        let end = w.iter().position(|c| *c == 0).unwrap_or(w.len());
        std::ffi::OsString::from_wide(&w[..end]).to_string_lossy().into_owned()
    }
    fn read(root: HKEY, key: &str, name: &str) -> Option<String> {
        let (key, name) = (wide(key), wide(name));
        let kinds = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
        let mut bytes = 0;
        // SAFETY: the first call writes the size, the second at most that many bytes.
        unsafe {
            if RegGetValueW(root, key.as_ptr(), name.as_ptr(), kinds, std::ptr::null_mut(), std::ptr::null_mut(), &mut bytes) != 0 || bytes == 0 || bytes > 256 * 1024 {
                return None;
            }
            let mut w = vec![0u16; bytes as usize / 2 + 1];
            (RegGetValueW(root, key.as_ptr(), name.as_ptr(), kinds, std::ptr::null_mut(), w.as_mut_ptr().cast(), &mut bytes) == 0).then(|| text(&w))
        }
    }
    fn expand(s: &str) -> String {
        let s = wide(s);
        // SAFETY: the length is asked for first.
        unsafe {
            let n = ExpandEnvironmentStringsW(s.as_ptr(), std::ptr::null_mut(), 0);
            let mut out = vec![0u16; n as usize + 1];
            ExpandEnvironmentStringsW(s.as_ptr(), out.as_mut_ptr(), out.len() as u32);
            text(&out)
        }
    }

    /// Takes in folders that an installer added to the system's PATH while the editor runs.
    pub fn refresh_path() {
        let machine = read(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path");
        let user = read(HKEY_CURRENT_USER, "Environment", "Path");
        let fresh: Vec<String> = [machine, user].into_iter().flatten().map(|p| expand(&p)).collect();
        let now = std::env::var_os("PATH").unwrap_or_default().to_string_lossy().into_owned();
        let merged = euklid_core::terminal::environment::merged_path(&fresh.join(";"), &now, true);
        if merged != now {
            // SAFETY: on Windows the system guards its own list.
            unsafe { std::env::set_var("PATH", merged) };
        }
    }

    /// The names of the WSL distributions, without the two that Docker Desktop keeps for itself.
    /// Nothing when there is none: `wsl.exe` alone only tells how to install one.
    fn distributions() -> Option<Vec<String>> {
        const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
        let mut key: HKEY = std::ptr::null_mut();
        let mut names: Vec<String> = vec![];
        let mut any = false;
        // SAFETY: the key is closed, and the names have room for the longest that a key may have.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide(LXSS).as_ptr(), 0, KEY_READ, &mut key) != 0 {
                return None;
            }
            for i in 0.. {
                let mut w = [0u16; 256];
                if RegEnumKeyW(key, i, w.as_mut_ptr(), w.len() as u32) != 0 {
                    break;
                }
                any = true;
                let name = read(HKEY_CURRENT_USER, &format!(r"{LXSS}\{}", text(&w)), "DistributionName").unwrap_or_default().trim().to_owned();
                if !name.is_empty() && !name.to_lowercase().starts_with("docker-desktop") && !names.contains(&name) {
                    names.push(name);
                }
            }
            RegCloseKey(key);
        }
        any.then_some(names)
    }

    fn folder(name: &str) -> Option<PathBuf> {
        std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
    }
    fn file(p: PathBuf) -> Option<String> {
        p.is_file().then(|| p.to_string_lossy().into_owned())
    }

    pub fn detect() -> Vec<Shell> {
        let mut v = vec![];
        let mut program_files: Vec<PathBuf> = vec![];
        for f in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(folder) {
            if !program_files.contains(&f) {
                program_files.push(f);
            }
        }
        let system = |p: &str| folder("SystemRoot").and_then(|r| file(r.join("System32").join(p)));
        let newest = || program_files.iter().flat_map(|f| ["7", "7-preview"].map(|e| f.join("PowerShell").join(e).join("pwsh.exe"))).find_map(file);
        let pwsh = on_path("pwsh.exe").or_else(newest);
        let powershell = on_path("powershell.exe").or_else(|| system(r"WindowsPowerShell\v1.0\powershell.exe"));
        let prompt = folder("ComSpec").and_then(file).or_else(|| system("cmd.exe"));
        v.extend(pwsh.clone().map(|p| shell("PowerShell 7", p, &[], "terminal")));
        v.extend(powershell.clone().map(|p| shell("Windows PowerShell", p, &[], "terminal")));
        v.extend(prompt.clone().map(|p| shell("Command Prompt", p, &[], "terminal")));
        let git = program_files.iter().map(|f| f.join(r"Git\bin\bash.exe")).chain(folder("LOCALAPPDATA").map(|f| f.join(r"Programs\Git\bin\bash.exe"))).find_map(file);
        v.extend(git.map(|p| shell("Git Bash", p, &["--login", "-i"], "terminal")));
        if let (Some(wsl), Some(names)) = (on_path("wsl.exe").or_else(|| system("wsl.exe")), distributions()) {
            if names.is_empty() {
                v.push(shell("WSL", wsl.clone(), &[], "terminal"));
            }
            v.extend(names.iter().map(|n| shell(n, wsl.clone(), &["-d", n], "square-terminal")));
        }
        let runner = match (pwsh.or(powershell), prompt) {
            (Some(p), _) => Some((p, &["-NoExit", "-Command"][..])),
            (None, Some(p)) => Some((p, &["/k"][..])),
            _ => None,
        };
        if let Some((p, start)) = runner {
            v.extend(agents(Some((&p, start))));
        }
        v
    }

    /// Visual Studio's developer prompts. Its own program finds them, which takes a while: not on the window's thread.
    pub fn developer_prompts(found: &[Shell]) -> Vec<Shell> {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let Some(vswhere) = folder("ProgramFiles(x86)").and_then(|f| file(f.join(r"Microsoft Visual Studio\Installer\vswhere.exe"))) else { return vec![] };
        let mut c = std::process::Command::new(vswhere);
        c.args(["-all", "-prerelease", "-products", "*", "-format", "json", "-utf8"]).creation_flags(NO_WINDOW);
        c.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).stdout(std::process::Stdio::piped());
        let Ok(mut child) = c.spawn() else { return vec![] };
        let Some(mut out) = child.stdout.take() else { return vec![] };
        let (send, text) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = std::io::Read::read_to_string(&mut out, &mut s);
            let _ = send.send(s);
        });
        let text = text.recv_timeout(std::time::Duration::from_secs(6)).unwrap_or_default();
        let _ = child.kill();
        let _ = child.wait();
        prompts_of(&text, found, |p| Path::new(p).is_file())
    }

    pub(super) fn prompts_of(json: &str, found: &[Shell], is_file: impl Fn(&str) -> bool) -> Vec<Shell> {
        let program = |name: &str| found.iter().find(|s| s.name == name).map(|s| s.program.clone());
        let list: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
        let mut v = vec![];
        for i in &list {
            let get = |k: &str| i[k].as_str().unwrap_or("").trim().to_owned();
            let (path, name, id) = (get("installationPath").replace('/', "\\"), get("displayName"), get("instanceId"));
            if path.is_empty() || name.is_empty() {
                continue;
            }
            let tools = format!(r"{path}\Common7\Tools");
            if let Some(p) = program("Command Prompt").filter(|_| is_file(&format!(r"{tools}\VsDevCmd.bat"))) {
                v.push(shell(&format!("Developer Command Prompt for {name}"), p, &["/k", &format!("\"{tools}\\VsDevCmd.bat\"")], "wrench"));
            }
            let module = format!(r"{tools}\Microsoft.VisualStudio.DevShell.dll");
            if let Some(p) = program("Windows PowerShell").filter(|_| !id.is_empty() && is_file(&module)) {
                let start = format!("& {{ Import-Module \"{module}\"; Enter-VsDevShell {id} -SkipAutomaticLocation }}");
                v.push(shell(&format!("Developer PowerShell for {name}"), p, &["-NoExit", "-Command", &start], "wrench"));
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_here() {
        let v = detect();
        assert!(!v.is_empty());
        for s in &v {
            assert!(is_program(&s.program), "{s:?}");
        }
        let mut names: Vec<&String> = v.iter().map(|s| &s.name).collect();
        names.dedup();
        assert_eq!(names.len(), v.len());
        if cfg!(windows) {
            assert!(names.iter().any(|n| *n == "Windows PowerShell") && names.iter().any(|n| *n == "Command Prompt"));
        }
        assert_eq!(on_path("no-such-command-here"), None);
    }

    #[cfg(windows)]
    #[test]
    fn developer_prompts_from_vswhere() {
        let found = [shell("Windows PowerShell", "ps.exe".into(), &[], ""), shell("Command Prompt", "cmd.exe".into(), &[], "")];
        let json = r#"[{"instanceId":"ab12","installationPath":"C:\\VS","displayName":"Visual Studio 2022"},{"installationPath":"C:\\Other","displayName":""}]"#;
        let v = windows::prompts_of(json, &found, |_| true);
        assert_eq!(v.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Developer Command Prompt for Visual Studio 2022", "Developer PowerShell for Visual Studio 2022"]);
        assert_eq!(v[0].arguments, ["/k", r#""C:\VS\Common7\Tools\VsDevCmd.bat""#]);
        assert!(v[1].arguments[2].contains("Enter-VsDevShell ab12 -SkipAutomaticLocation"));
        assert!(windows::prompts_of("nonsense", &found, |_| true).is_empty());
        refresh_path();
        assert!(on_path("cmd.exe").is_some());
        println!("{:#?}", detect());
        println!("{:#?}", developer_prompts(&detect()));
    }
}
