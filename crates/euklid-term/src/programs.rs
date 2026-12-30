//! The programs that a shell started and that still run, its children before theirs.
use euklid_core::terminal::agents::{is_script_host, Program};

const MOST: usize = 64;

/// Console hosts, the bridge to WSL and a second process of the shell itself are no work of the user.
fn is_command(image: &str, shell: &str) -> bool {
    let name = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    let n = name(image);
    !n.is_empty() && n != name(shell) && !["conhost.exe", "openconsole.exe", "wsl.exe", "wslhost.exe", "wslrelay.exe"].contains(&n.as_str())
}

#[cfg(target_os = "linux")]
pub fn started_by(shell: u32) -> Vec<Program> {
    use std::fs::read_to_string;
    let name = |id: u32| std::fs::read_link(format!("/proc/{id}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let own = name(shell);
    let mut children: std::collections::HashMap<u32, Vec<u32>> = Default::default();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(id) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        // `id (name) state parent …`; the name may hold anything.
        let parent = read_to_string(e.path().join("stat")).ok().and_then(|s| {
            let mut rest = s.rsplit_once(')')?.1.split_whitespace();
            (rest.next()? != "Z").then_some(())?;
            rest.next()?.parse().ok()
        });
        if let Some(p) = parent {
            children.entry(p).or_default().push(id);
        }
    }
    let mut found = vec![];
    let mut next = std::collections::VecDeque::from([shell]);
    let mut left = 4 * MOST;
    while let Some(id) = next.pop_front().filter(|_| found.len() < MOST && left > 0) {
        left -= 1;
        for &c in children.get(&id).into_iter().flatten() {
            next.push_back(c);
            let image = name(c);
            if is_command(&image, &own) {
                let host = is_script_host(&image) || image.is_empty();
                let command_line = if host { read_to_string(format!("/proc/{c}/cmdline")).unwrap_or_default().replace('\0', " ") } else { String::new() };
                found.push(Program { image, command_line });
            }
        }
    }
    found
}

/// Whether a process of the shell's job is work of the user.
#[cfg(windows)]
pub fn is_work(id: u32, shell: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    let image = |id| unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if h.is_null() {
            return String::new();
        }
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        if ok { String::from_utf16_lossy(&path[..n as usize]) } else { String::new() }
    };
    is_command(&image(id), &image(shell))
}

#[cfg(windows)]
pub fn started_by(shell: u32) -> Vec<Program> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    struct Open(HANDLE);
    impl Drop for Open {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
    let open = |id: u32| {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
        (!h.is_null()).then_some(Open(h))
    };
    let born = |p: &Open| {
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        let [a, b, c, d] = &mut t;
        let ok = unsafe { GetProcessTimes(p.0, a, b, c, d) } != 0;
        ok.then(|| (t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64)
    };
    let command_line = |p: &Open| -> Option<String> {
        type Query = unsafe extern "system" fn(HANDLE, u32, *mut u8, u32, *mut u32) -> i32;
        const COMMAND_LINE: u32 = 60;
        let f = unsafe { GetProcAddress(GetModuleHandleA(c"ntdll.dll".as_ptr().cast()), c"NtQueryInformationProcess".as_ptr().cast()) }?;
        let query: Query = unsafe { std::mem::transmute(f) };
        // u64, so that the text's descriptor at the start is aligned.
        let mut buffer = vec![0u64; 512];
        let mut needed = 0;
        let mut status = unsafe { query(p.0, COMMAND_LINE, buffer.as_mut_ptr().cast(), buffer.len() as u32 * 8, &mut needed) };
        if status < 0 && (4096..=256 * 1024).contains(&needed) {
            buffer.resize(needed as usize / 8 + 1, 0);
            status = unsafe { query(p.0, COMMAND_LINE, buffer.as_mut_ptr().cast(), buffer.len() as u32 * 8, &mut needed) };
        }
        #[repr(C)]
        struct Text {
            length: u16,
            room: u16,
            text: *const u16,
        }
        let t = unsafe { &*buffer.as_ptr().cast::<Text>() };
        let _ = t.room;
        (status >= 0 && !t.text.is_null()).then(|| String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(t.text, t.length as usize / 2) }))
    };

    let mut all: Vec<(u32, u32, String)> = vec![];
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return vec![];
        }
        let h = Open(h);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(h.0, &mut e) != 0;
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            more = Process32NextW(h.0, &mut e) != 0;
        }
    }
    let own = all.iter().find(|p| p.0 == shell).map(|p| p.2.clone()).unwrap_or_default();
    let mut found = vec![];
    let mut seen = vec![shell];
    let mut next = std::collections::VecDeque::from([(shell, open(shell).as_ref().and_then(born).unwrap_or(0))]);
    while let Some((id, since)) = next.pop_front().filter(|_| found.len() < MOST) {
        for (child, _, image) in all.iter().filter(|p| p.1 == id) {
            if seen.contains(child) {
                continue;
            }
            seen.push(*child);
            // Older than its parent: the parent's number was used again.
            let Some((p, at)) = open(*child).and_then(|p| born(&p).map(|b| (p, b))).filter(|(_, b)| *b >= since) else { continue };
            next.push_back((*child, at));
            if is_command(image, &own) {
                let command_line = is_script_host(image).then(|| command_line(&p)).flatten().unwrap_or_default();
                found.push(Program { image: image.clone(), command_line });
            }
        }
    }
    found
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn started_by(shell: u32) -> Vec<Program> {
    // `ps` lists every process with its parent; macOS has no /proc.
    let Ok(o) = std::process::Command::new("ps").args(["-axo", "pid=,ppid=,args="]).output() else { return vec![] };
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let all: Vec<(u32, u32, &str)> = text
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let (id, l) = l.split_once(char::is_whitespace)?;
            let (parent, line) = l.trim_start().split_once(char::is_whitespace)?;
            Some((id.parse().ok()?, parent.parse().ok()?, line.trim_start()))
        })
        .collect();
    let first = |l: &str| l.split_whitespace().next().unwrap_or("").trim_start_matches('-').to_owned();
    let own = all.iter().find(|p| p.0 == shell).map(|p| first(p.2)).unwrap_or_default();
    let mut found = vec![];
    let mut next = std::collections::VecDeque::from([shell]);
    let mut left = 4 * MOST;
    while let Some(id) = next.pop_front().filter(|_| found.len() < MOST && left > 0) {
        left -= 1;
        for (c, _, line) in all.iter().filter(|p| p.1 == id) {
            next.push_back(*c);
            let image = first(line);
            if is_command(&image, &own) {
                let command_line = if is_script_host(&image) { line.to_string() } else { String::new() };
                found.push(Program { image, command_line });
            }
        }
    }
    found
}
