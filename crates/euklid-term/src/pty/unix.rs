use super::{Input, Out, ShellCommand};
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Between asking the programs to end and ending them.
const GRACE: Duration = Duration::from_millis(120);

pub struct Shell {
    master: Box<dyn MasterPty + Send>,
    /// The shell leads the session of everything it starts.
    leader: libc::pid_t,
    ended: Arc<AtomicBool>,
}

impl Shell {
    pub fn start(command: &ShellCommand, columns: u16, rows: u16, input: Arc<Input>, out: Out) -> Result<Self, String> {
        let size = PtySize { rows, cols: columns, pixel_width: 0, pixel_height: 0 };
        let pair = native_pty_system().openpty(size).map_err(|e| e.to_string())?;
        let mut c = CommandBuilder::new(&command.program);
        c.args(&command.arguments);
        if let Some(d) = &command.directory {
            c.cwd(d);
        }
        c.env("TERM", "xterm-256color");
        for (k, v) in &command.environment {
            c.env(k, v);
        }
        let mut child = pair.slave.spawn_command(c).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let leader = child.process_id().ok_or("it ended at once")? as libc::pid_t;
        let failed = |e: &dyn std::fmt::Display| {
            end_session(leader);
            e.to_string()
        };
        let mut reader = pair.master.try_clone_reader().map_err(|e| failed(&e))?;
        let mut writer = pair.master.take_writer().map_err(|e| failed(&e))?;
        let ended = Arc::new(AtomicBool::new(false));
        let typed = input.clone();
        std::thread::Builder::new()
            .name("terminal input".into())
            .spawn(move || {
                while let Some(b) = typed.next() {
                    if writer.write_all(&b).and_then(|_| writer.flush()).is_err() {
                        // Nothing reads there any more: what comes is refused, not lost.
                        return typed.end();
                    }
                }
            })
            .map_err(|e| failed(&e))?;
        let o = out.clone();
        let reading = std::thread::Builder::new().name("terminal output".into()).spawn(move || o.drain(|b| reader.read(b).ok())).map_err(|e| failed(&e))?;
        let done = ended.clone();
        std::thread::Builder::new()
            .name("terminal shell".into())
            .spawn(move || {
                let code = wait(leader);
                // What it left running in the terminal ends with it. The shell's number is not given out again before `wait`.
                end_session(leader);
                done.store(true, Ordering::Release);
                let _ = child.wait();
                // A program that left the session may hold the terminal open.
                let until = Instant::now() + Duration::from_millis(500);
                while !reading.is_finished() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                input.end();
                out.exit(code);
            })
            .map_err(|e| failed(&e))?;
        Ok(Self { master: pair.master, leader, ended })
    }
    pub fn resize(&self, columns: u16, rows: u16) {
        let _ = self.master.resize(PtySize { rows, cols: columns, pixel_width: 0, pixel_height: 0 });
    }
    pub fn process(&self) -> u32 {
        self.leader as u32
    }
    /// Job control gives the terminal to a command while it runs.
    pub fn has_running_command(&self) -> bool {
        !self.ended.load(Ordering::Acquire) && self.master.process_group_leader().is_some_and(|g| g > 0 && g != self.leader)
    }
    pub fn stop(self) {
        if !self.ended.load(Ordering::Acquire) {
            end_session(self.leader);
        }
    }
}

/// Waits for the shell and leaves it as a zombie, so that its number stays its own. A signal gives 128 and its number.
fn wait(leader: libc::pid_t) -> u32 {
    loop {
        let mut i: libc::siginfo_t = unsafe { std::mem::zeroed() };
        if unsafe { libc::waitid(libc::P_PID, leader as libc::id_t, &mut i, libc::WEXITED | libc::WNOWAIT) } == 0 {
            let status = unsafe { i.si_status() };
            return if i.si_code == libc::CLD_EXITED { status as u32 } else { 128 + status as u32 };
        }
        if std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            return 1;
        }
    }
}

/// The processes of a session that are no zombies.
fn members(session: libc::pid_t) -> Vec<libc::pid_t> {
    #[cfg(target_os = "linux")]
    let all: Vec<libc::pid_t> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .filter(|id: &libc::pid_t| {
            // `id (name) state …`; the name may hold anything.
            let stat = std::fs::read(format!("/proc/{id}/stat")).unwrap_or_default();
            stat.iter().rposition(|b| *b == b')').and_then(|i| stat.get(i + 2)).is_some_and(|s| !b"ZX".contains(s))
        })
        .collect();
    #[cfg(not(target_os = "linux"))]
    let all: Vec<libc::pid_t> = {
        let list = std::process::Command::new("ps").args(["-axo", "pid=,stat="]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        list.lines().filter(|l| !l.contains('Z')).filter_map(|l| l.split_whitespace().next()?.parse().ok()).collect()
    };
    let me = std::process::id() as libc::pid_t;
    all.into_iter().filter(|&id| id > 1 && id != me && unsafe { libc::getsid(id) } == session).collect()
}

/// Asks everything in the session to end, then ends it.
fn end_session(session: libc::pid_t) {
    if session <= 1 {
        return;
    }
    let tell = |signal| {
        let list = members(session);
        for &id in &list {
            unsafe { libc::kill(id, signal) };
        }
        !list.is_empty()
    };
    let rest = |most: Duration| {
        let until = Instant::now() + most;
        while Instant::now() < until && !members(session).is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    for signal in [libc::SIGHUP, libc::SIGTERM] {
        if !tell(signal) {
            return;
        }
        // A stopped program hears nothing before it goes on.
        tell(libc::SIGCONT);
        rest(GRACE);
    }
    for _ in 0..3 {
        if !tell(libc::SIGKILL) {
            return;
        }
        rest(Duration::from_millis(20));
    }
}
