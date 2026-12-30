//! ConPTY, as 1.1.1 uses it.
use super::{lock, Input, Out, ShellCommand};
use std::collections::BTreeMap;
use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::core::HRESULT;
use windows_sys::Win32::Foundation::{CloseHandle, FreeLibrary, GetLastError, LocalFree, ERROR_MORE_DATA, ERROR_PROCESS_ABORTED, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{SetConsoleCtrlHandler, COORD, HPCON};
use windows_sys::Win32::System::Diagnostics::Debug::{FormatMessageW, FORMAT_MESSAGE_ALLOCATE_BUFFER, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;

/// How long programs may take to end by themselves when a terminal is closed.
const GRACE: Duration = Duration::from_millis(1500);
/// How long the output of an ended terminal is still waited for.
const READER: Duration = Duration::from_millis(300);

type Create = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut HPCON) -> HRESULT;
type Resize = unsafe extern "system" fn(HPCON, COORD) -> HRESULT;
type Close = unsafe extern "system" fn(HPCON);
type Clear = unsafe extern "system" fn(HPCON, i32) -> HRESULT;

#[derive(Clone, Copy)]
struct Host {
    create: Create,
    resize: Resize,
    close: Close,
    /// Only the newer one has it.
    clear: Option<Clear>,
}

/// A newer console host beside the program (`conpty\conpty.dll` with `OpenConsole.exe`, Microsoft's own package) passes the
/// mouse on to full-screen programs; the one in Windows keeps it to itself. Windows' own is used when the other is not
/// there or may not start.
struct Hosts {
    bundled: Option<Host>,
    system: Option<Host>,
    failed: AtomicBool,
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn host(module: *mut c_void, prefix: &str) -> Option<Host> {
    let find = |name: &str| unsafe { GetProcAddress(module, format!("{prefix}{name}\0").as_ptr()) };
    unsafe {
        Some(Host {
            create: std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(find("CreatePseudoConsole")?),
            resize: std::mem::transmute::<unsafe extern "system" fn() -> isize, Resize>(find("ResizePseudoConsole")?),
            close: std::mem::transmute::<unsafe extern "system" fn() -> isize, Close>(find("ClosePseudoConsole")?),
            clear: find("ClearPseudoConsole").map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Clear>(f)),
        })
    }
}

fn hosts() -> &'static Hosts {
    static HOSTS: OnceLock<Hosts> = OnceLock::new();
    HOSTS.get_or_init(|| {
        let bundled = std::env::current_exe().ok().and_then(|e| {
            let folder = e.parent()?.join("conpty");
            let dll = folder.join("conpty.dll");
            if !folder.join("OpenConsole.exe").is_file() || !dll.is_file() {
                return None;
            }
            let m = unsafe { LoadLibraryExW(wide(dll).as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
            if m.is_null() {
                return None;
            }
            let h = host(m, "Conpty");
            if h.is_none() {
                unsafe { FreeLibrary(m) };
            }
            h
        });
        let kernel = unsafe { GetModuleHandleW(wide("kernel32.dll").as_ptr()) };
        let system = if kernel.is_null() { None } else { host(kernel, "") };
        Hosts { bundled, system, failed: AtomicBool::new(false) }
    })
}

/// A handle that is closed when it goes.
struct Handle(HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct Console(HPCON, Host);
unsafe impl Send for Console {}
impl Console {
    fn open(size: COORD, input: HANDLE, output: HANDLE) -> Result<Self, String> {
        let hosts = hosts();
        let open = |h: Host| {
            let mut c: HPCON = 0;
            let r = unsafe { (h.create)(size, input, output, 0, &mut c) };
            if r >= 0 && c != 0 { Ok(Console(c, h)) } else { Err(r) }
        };
        if let Some(h) = hosts.bundled.filter(|_| !hosts.failed.load(Ordering::Acquire)) {
            match open(h) {
                Ok(c) => return Ok(c),
                // A policy or a virus scanner keeps it from starting.
                Err(_) => hosts.failed.store(true, Ordering::Release),
            }
        }
        let h = hosts.system.ok_or("This version of Windows has no pseudo console (ConPTY).")?;
        open(h).map_err(|r| describe("CreatePseudoConsole", r as u32, true))
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        unsafe { (self.1.close)(self.0) };
    }
}

/// `The directory name is invalid. (CreateProcess, error 267)`
fn describe(step: &str, code: u32, hex: bool) -> String {
    let mut text: *mut u16 = null_mut();
    let flags = FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS;
    let n = unsafe { FormatMessageW(flags, null(), code, 0, (&raw mut text).cast(), 0, null()) };
    let message = if text.is_null() { String::new() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, n as usize) }) };
    if !text.is_null() {
        unsafe { LocalFree(text.cast()) };
    }
    let message = if message.trim().is_empty() { "Unknown error." } else { message.trim() };
    if hex { format!("{message} ({step}, error 0x{code:08X})") } else { format!("{message} ({step}, error {code})") }
}
fn last(step: &str) -> String {
    describe(step, unsafe { GetLastError() }, false)
}

fn quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '\n', '\x0b', '"']) {
        return a.into();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out += &"\\".repeat(slashes * 2 + 1);
                out.push('"');
                slashes = 0;
            }
            c => {
                out += &"\\".repeat(slashes);
                out.push(c);
                slashes = 0;
            }
        }
    }
    out + &"\\".repeat(slashes * 2) + "\""
}

pub(crate) fn command_line(program: &str, arguments: &[String]) -> String {
    let program = if program.is_empty() { "cmd.exe" } else { program };
    let mut line = quote(program);
    let prompt = program.to_ascii_lowercase().ends_with("cmd.exe");
    for (i, a) in arguments.iter().enumerate() {
        line.push(' ');
        if prompt && ["/c", "/k"].contains(&a.to_ascii_lowercase().as_str()) {
            // cmd.exe takes the rest as it stands.
            line += &arguments[i..].join(" ");
            break;
        }
        line += &quote(a);
    }
    line
}

/// The environment of this process with `more` laid over it, in the order Windows wants.
fn environment(more: &[(String, String)]) -> Vec<u16> {
    let mut all: BTreeMap<String, (OsString, OsString)> = BTreeMap::new();
    let key = |n: &OsStr| n.to_string_lossy().to_uppercase();
    for (n, v) in std::env::vars_os() {
        all.insert(key(&n), (n, v));
    }
    for (n, v) in more {
        if !n.is_empty() && !n.contains(['=', '\0']) && !v.contains('\0') {
            all.insert(key(OsStr::new(n)), (n.into(), v.into()));
        }
    }
    let mut block = vec![];
    for (n, v) in all.values() {
        block.extend(n.encode_wide());
        block.push(b'=' as u16);
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// What the threads and the window share.
struct Inner {
    console: Mutex<Option<Console>>,
    job: Mutex<Option<Handle>>,
    process: Handle,
    /// Kept until the programs have ended: a console host that loses it ends them at once.
    input: Handle,
    output: Handle,
    stopping: AtomicBool,
}

impl Inner {
    fn close_console(&self) {
        // Not under the lock: the host may wait for its output to be read, and the window goes on.
        let c = lock(&self.console).take();
        drop(c);
    }
    fn ended(&self, wait: u32) -> bool {
        unsafe { WaitForSingleObject(self.process.0, wait) != WAIT_TIMEOUT }
    }
    fn wait_for_job(&self, most: Duration) {
        let until = Instant::now() + most;
        loop {
            let empty = match &*lock(&self.job) {
                None => self.ended(0),
                Some(j) => {
                    let mut a: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
                    if unsafe { QueryInformationJobObject(j.0, JobObjectBasicAccountingInformation, (&raw mut a).cast(), size_of_val(&a) as u32, null_mut()) } == 0 {
                        return;
                    }
                    a.ActiveProcesses == 0
                }
            };
            if empty || Instant::now() >= until {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub struct Shell {
    inner: Arc<Inner>,
    id: u32,
    typing: Option<JoinHandle<()>>,
    reading: Option<Arc<JoinHandle<()>>>,
    waiting: Option<JoinHandle<()>>,
}

impl Shell {
    pub fn start(command: &ShellCommand, columns: u16, rows: u16, input: Arc<Input>, out: Out) -> Result<Self, String> {
        let size = COORD { X: columns.clamp(1, 32767) as i16, Y: rows.clamp(1, 32767) as i16 };
        let pipe = || {
            let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
            if unsafe { CreatePipe(&mut r, &mut w, null(), 0) } == 0 { Err(last("CreatePipe")) } else { Ok((Handle(r), Handle(w))) }
        };
        let (typed_out, typed_in) = pipe()?;
        let (output, shown) = pipe()?;
        let console = Console::open(size, typed_out.0, shown.0)?;
        // The console host holds its own ends now.
        drop((typed_out, shown));

        // The child is made without running and joins its job before it can start anything.
        let job = Handle(unsafe { CreateJobObjectW(null(), null()) });
        if job.0.is_null() {
            return Err(last("CreateJobObject"));
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe { SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32) } == 0 {
            return Err(last("SetInformationJobObject"));
        }
        let made = create(command, console.0);
        let (process, thread, id) = match made {
            Ok(p) => p,
            Err(e) => {
                // The output first: older hosts wait until it was read.
                drop(output);
                return Err(e);
            }
        };
        let give_up = |e: String| {
            unsafe { TerminateProcess(process.0, ERROR_PROCESS_ABORTED) };
            Err(e)
        };
        if unsafe { AssignProcessToJobObject(job.0, process.0) } == 0 {
            drop(output);
            return give_up(last("AssignProcessToJobObject"));
        }

        let inner = Arc::new(Inner { console: Mutex::new(Some(console)), job: Mutex::new(Some(job)), process, input: typed_in, output, stopping: AtomicBool::new(false) });
        let mut shell = Self { inner: inner.clone(), id, typing: None, reading: None, waiting: None };
        let started = (|| {
            let (o, i) = (out.clone(), inner.clone());
            let reading = std::thread::Builder::new().name("terminal output".into()).spawn(move || {
                o.drain(|b| {
                    let mut n = 0;
                    (unsafe { ReadFile(i.output.0, b.as_mut_ptr(), b.len() as u32, &mut n, null_mut()) } != 0).then_some(n as usize)
                });
            })?;
            let reading = Arc::new(reading);
            shell.reading = Some(reading.clone());
            let (i, typed) = (inner.clone(), input.clone());
            shell.typing = Some(std::thread::Builder::new().name("terminal input".into()).spawn(move || {
                while let Some(b) = typed.next() {
                    let mut rest = &b[..];
                    while !rest.is_empty() {
                        let mut n = 0;
                        let ok = unsafe { WriteFile(i.input.0, rest.as_ptr(), rest.len().min(64 * 1024) as u32, &mut n, null_mut()) };
                        if ok == 0 || n == 0 || i.stopping.load(Ordering::Acquire) {
                            // The host reads no more: what comes is refused, not lost.
                            return typed.end();
                        }
                        rest = &rest[n as usize..];
                    }
                }
            })?);
            let i = inner.clone();
            shell.waiting = Some(std::thread::Builder::new().name("terminal shell".into()).spawn(move || {
                i.ended(INFINITE);
                let mut code = u32::MAX;
                unsafe { GetExitCodeProcess(i.process.0, &mut code) };
                // The output does not end by itself with the shell: the console is closed, and what it still says is read.
                // While `stop` runs, programs may still be keeping their work; it ends the job itself.
                if !i.stopping.load(Ordering::Acquire) {
                    lock(&i.job).take();
                }
                i.close_console();
                while !reading.is_finished() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                input.end();
                if !i.stopping.load(Ordering::Acquire) {
                    out.exit(code);
                }
            })?);
            std::io::Result::Ok(())
        })();
        if started.is_err() {
            shell.stop();
            return Err("The terminal could not start its worker threads.".into());
        }
        if unsafe { ResumeThread(thread.0) } == u32::MAX {
            let e = last("ResumeThread");
            shell.stop();
            return Err(e);
        }
        Ok(shell)
    }

    pub fn resize(&self, columns: u16, rows: u16) {
        if let Some(c) = &*lock(&self.inner.console) {
            unsafe { (c.1.resize)(c.0, COORD { X: columns.clamp(1, 32767) as i16, Y: rows.clamp(1, 32767) as i16 }) };
        }
    }
    pub fn clear(&self) {
        if let Some(c) = &*lock(&self.inner.console) {
            if let Some(clear) = c.1.clear {
                unsafe { clear(c.0, 1) };
            }
        }
    }
    pub fn process(&self) -> u32 {
        self.id
    }

    /// Looks among the programs that the shell started, and those of its job whose parent has ended.
    pub fn has_running_command(&self) -> bool {
        if self.inner.ended(0) {
            return false;
        }
        if !crate::programs::started_by(self.id).is_empty() {
            return true;
        }
        let job = lock(&self.inner.job);
        let Some(j) = &*job else { return false };
        const MOST: usize = 256;
        let mut buffer = vec![0usize; 2 + MOST];
        let list = buffer.as_mut_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
        unsafe {
            (*list).NumberOfAssignedProcesses = MOST as u32;
            if QueryInformationJobObject(j.0, JobObjectBasicProcessIdList, list.cast(), size_of_val(&buffer[..]) as u32, null_mut()) == 0 {
                return GetLastError() == ERROR_MORE_DATA;
            }
            let n = (*list).NumberOfProcessIdsInList as usize;
            let ids = std::slice::from_raw_parts((&raw const (*list).ProcessIdList).cast::<usize>(), n.min(MOST));
            ids.iter().any(|&id| id as u32 != self.id && crate::programs::is_work(id as u32, self.id))
        }
    }

    /// Ends the shell and everything in its job. Programs hear that the console closes and have a moment for it.
    pub fn stop(mut self) {
        let i = self.inner.clone();
        i.stopping.store(true, Ordering::Release);
        if let Some(t) = self.typing.take() {
            // It may wait for a full pipe.
            while !t.is_finished() {
                unsafe { CancelSynchronousIo(t.as_raw_handle().cast()) };
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = t.join();
        }
        let mut closer = None;
        if !i.ended(0) {
            let c = i.clone();
            // The host may hold this call until its programs have gone.
            closer = std::thread::Builder::new().spawn(move || c.close_console()).ok();
            i.wait_for_job(GRACE);
            let ended = lock(&i.job).as_ref().is_some_and(|j| unsafe { TerminateJobObject(j.0, ERROR_PROCESS_ABORTED) } != 0);
            if !ended || !i.ended(2000) {
                unsafe { TerminateProcess(i.process.0, ERROR_PROCESS_ABORTED) };
                i.ended(2000);
            }
        }
        // Whatever outlived the shell goes with the job.
        lock(&i.job).take();
        i.close_console();
        i.ended(2000);
        if let Some(r) = self.reading.take() {
            // A host told to close waits on its own clock and holds the pipe that long. Nobody reads it any more.
            let until = Instant::now() + READER;
            while !r.is_finished() {
                if Instant::now() >= until {
                    unsafe { CancelSynchronousIo(r.as_raw_handle().cast()) };
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        for t in [closer, self.waiting.take()].into_iter().flatten() {
            let _ = t.join();
        }
    }
}

/// The suspended shell: its process, its thread and its number.
fn create(command: &ShellCommand, console: HPCON) -> Result<(Handle, Handle, u32), String> {
    let mut line: Vec<u16> = command_line(&command.program, &command.arguments).encode_utf16().collect();
    if line.contains(&0) {
        return Err("The shell path or an argument is not valid text.".into());
    }
    line.push(0);
    let folder = command.directory.as_ref().map(wide);
    let env = environment(&command.environment);

    let mut bytes = 0;
    unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes) };
    let mut room = vec![0usize; bytes.div_ceil(size_of::<usize>()).max(1)];
    let attributes: LPPROC_THREAD_ATTRIBUTE_LIST = room.as_mut_ptr().cast();
    unsafe {
        if InitializeProcThreadAttributeList(attributes, 1, 0, &mut bytes) == 0 {
            return Err(last("InitializeProcThreadAttributeList"));
        }
        if UpdateProcThreadAttribute(attributes, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, console as *const c_void, size_of::<HPCON>(), null_mut(), null()) == 0 {
            let e = last("UpdateProcThreadAttribute");
            DeleteProcThreadAttributeList(attributes);
            return Err(e);
        }
        // Whoever started the editor may have made it deaf to Ctrl+C, and that would be handed on to the shell's programs.
        SetConsoleCtrlHandler(None, 0);
        let mut s: STARTUPINFOEXW = std::mem::zeroed();
        s.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        // Empty standard handles: the editor's own, redirected somewhere, are not for the shell.
        s.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        s.lpAttributeList = attributes;
        let mut p: PROCESS_INFORMATION = std::mem::zeroed();
        let made = CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            env.as_ptr().cast(),
            folder.as_ref().map_or(null(), |f| f.as_ptr()),
            &s.StartupInfo,
            &mut p,
        );
        let error = if made == 0 { Some(last("CreateProcess")) } else { None };
        DeleteProcThreadAttributeList(attributes);
        match error {
            Some(e) => Err(e),
            None => Ok((Handle(p.hProcess), Handle(p.hThread), p.dwProcessId)),
        }
    }
}

