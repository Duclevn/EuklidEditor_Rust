//! The shell and the pseudo-terminal it runs in. Output is read on a thread of its own into a
//! short queue; when the window falls behind, the shell waits, as it would in any terminal.

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, Receiver, Sender, TryRecvError};

#[derive(Clone, Debug, Default)]
pub struct ShellCommand {
    pub program: String,
    pub arguments: Vec<String>,
    pub directory: Option<PathBuf>,
    /// Added to what the editor itself was started with.
    pub environment: Vec<(String, String)>,
    pub removed: Vec<String>,
}

pub enum PtyEvent {
    Output(Vec<u8>),
    /// The shell ended with this code.
    Exit(u32),
}

pub struct Pty {
    master: Option<Box<dyn MasterPty + Send>>,
    input: Option<Sender<Vec<u8>>>,
    output: Receiver<PtyEvent>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    process: Option<u32>,
    size: PtySize,
}

const PIECE: usize = 32 * 1024;
/// With `PIECE`, the megabyte the original keeps at most.
const QUEUE: usize = 32;

impl Pty {
    /// Starts the shell. `wake` is called from another thread when there is something to read.
    pub fn start(command: &ShellCommand, columns: u16, rows: u16, wake: impl Fn() + Send + Clone + 'static) -> Result<Self, String> {
        let size = PtySize { rows, cols: columns, pixel_width: 0, pixel_height: 0 };
        let pair = native_pty_system().openpty(size).map_err(|e| e.to_string())?;
        let mut c = CommandBuilder::new(&command.program);
        c.args(&command.arguments);
        if let Some(d) = &command.directory {
            c.cwd(d);
        }
        for n in &command.removed {
            c.env_remove(n);
        }
        if !cfg!(windows) {
            c.env("TERM", "xterm-256color");
        }
        c.env("COLORTERM", "truecolor");
        for (k, v) in &command.environment {
            c.env(k, v);
        }
        let mut child = pair.slave.spawn_command(c).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let killer = child.clone_killer();
        let process = child.process_id();
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let (out, output) = sync_channel(QUEUE);
        let (input, typed) = std::sync::mpsc::channel::<Vec<u8>>();
        // Input goes out on its own thread: a program that does not read must not stop the window.
        std::thread::Builder::new()
            .name("terminal input".into())
            .spawn(move || {
                while let Ok(b) = typed.recv() {
                    if writer.write_all(&b).and_then(|_| writer.flush()).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let (o, w) = (out.clone(), wake.clone());
        let reading = std::thread::Builder::new()
            .name("terminal output".into())
            .spawn(move || {
                let mut buf = vec![0u8; PIECE];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if o.send(PtyEvent::Output(buf[..n].to_vec())).is_err() {
                                break;
                            }
                            w();
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        std::thread::Builder::new()
            .name("terminal shell".into())
            .spawn(move || {
                let code = child.wait().map_or(1, |s| s.exit_code());
                // On Windows the pipe stays open until the console is closed, so do not wait for it for long.
                let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
                while !reading.is_finished() && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let _ = out.send(PtyEvent::Exit(code));
                wake();
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { master: Some(pair.master), input: Some(input), output, killer, process, size })
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let b = bytes.into();
        if let (Some(i), false) = (&self.input, b.is_empty()) {
            let _ = i.send(b);
        }
    }
    pub fn try_read(&self) -> Option<PtyEvent> {
        match self.output.try_recv() {
            Ok(e) => Some(e),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }
    pub fn resize(&mut self, columns: u16, rows: u16) {
        let size = PtySize { rows: rows.max(1), cols: columns.max(2), pixel_width: 0, pixel_height: 0 };
        if size != self.size {
            self.size = size;
            if let Some(m) = &self.master {
                let _ = m.resize(size);
            }
        }
    }
    pub fn process(&self) -> Option<u32> {
        self.process
    }
    /// Whether a program other than the shell has the terminal (Unix only).
    #[cfg(unix)]
    pub fn foreground_is_shell(&self) -> Option<bool> {
        let leader = self.master.as_ref()?.process_group_leader()?;
        Some(Some(leader as u32) == self.process)
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.killer.kill();
        // Closing the console may wait for its last output on Windows: not on the window's thread.
        self.input = None;
        if let Some(m) = self.master.take() {
            let _ = std::thread::Builder::new().name("terminal close".into()).spawn(move || drop(m));
        }
        while self.output.try_recv().is_ok() {}
    }
}
