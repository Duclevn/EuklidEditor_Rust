//! The shell and the pseudo-terminal it runs in. Output is read on a thread of its own into a
//! short queue; when the window falls behind, the shell waits, as it would in any terminal.
//!
//! What the shell started ends with it: on Windows every program is in one job, on Unix in one session. Programs are asked
//! to end first, so that an agent can keep its session, and are ended a moment later.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as system;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as system;

#[derive(Clone, Debug, Default)]
pub struct ShellCommand {
    pub program: String,
    pub arguments: Vec<String>,
    pub directory: Option<PathBuf>,
    /// Added to what the editor itself was started with.
    pub environment: Vec<(String, String)>,
}

#[derive(Debug)]
pub enum PtyEvent {
    Output(Vec<u8>),
    /// The shell ended with this code.
    Exit(u32),
}

pub struct Pty {
    shell: Option<system::Shell>,
    input: Arc<Input>,
    output: Option<Receiver<PtyEvent>>,
    size: (u16, u16),
}

const PIECE: usize = 32 * 1024;
/// With `PIECE`, the megabyte the original keeps at most.
const QUEUE: usize = 32;
/// Typed or pasted bytes that wait for a program to read them.
const MOST_INPUT: usize = crate::terminal::MOST_PASTED + 64;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What is typed goes out on its own thread: a program that does not read must not stop the window.
#[derive(Default)]
struct Input {
    waiting: Mutex<(VecDeque<Vec<u8>>, usize, bool)>,
    news: Condvar,
}
impl Input {
    /// `false` when a program has left too much unread, or is gone; nothing of the text is sent then.
    fn push(&self, bytes: Vec<u8>) -> bool {
        let mut w = lock(&self.waiting);
        if w.2 || w.1 + bytes.len() > MOST_INPUT {
            return false;
        }
        w.1 += bytes.len();
        w.0.push_back(bytes);
        self.news.notify_one();
        true
    }
    fn end(&self) {
        let mut w = lock(&self.waiting);
        *w = (VecDeque::new(), 0, true);
        self.news.notify_all();
    }
    fn next(&self) -> Option<Vec<u8>> {
        let mut w = lock(&self.waiting);
        loop {
            if w.2 {
                return None;
            }
            if let Some(b) = w.0.pop_front() {
                w.1 -= b.len();
                return Some(b);
            }
            w = self.news.wait(w).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Shells that are being ended.
static CLOSING: AtomicUsize = AtomicUsize::new(0);

/// Waits until every closed terminal has ended what ran in it: before the editor itself ends.
pub fn wait_for_closed(most: Duration) {
    let until = Instant::now() + most;
    while CLOSING.load(Ordering::Acquire) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Pty {
    /// Starts the shell. `wake` is called from another thread when there is something to read.
    pub fn start(command: &ShellCommand, columns: u16, rows: u16, wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let (out, output) = sync_channel(QUEUE);
        let input = Arc::new(Input::default());
        let shell = system::Shell::start(command, columns, rows, input.clone(), Out { to: out, wake: Arc::new(wake) })?;
        Ok(Self { shell: Some(shell), input, output: Some(output), size: (columns, rows) })
    }

    /// Bytes for the program; `false` when it has left too much unread, or is gone.
    pub fn write(&self, bytes: impl Into<Vec<u8>>) -> bool {
        let b = bytes.into();
        b.is_empty() || self.input.push(b)
    }
    pub fn try_read(&self) -> Option<PtyEvent> {
        self.output.as_ref()?.try_recv().ok()
    }
    pub fn resize(&mut self, columns: u16, rows: u16) {
        let size = (columns.max(1), rows.max(1));
        if size != self.size {
            self.size = size;
            if let Some(s) = &self.shell {
                s.resize(size.0, size.1);
            }
        }
    }
    /// Tells the console that the screen was cleared down to the line of the cursor.
    pub fn clear(&self) {
        #[cfg(windows)]
        if let Some(s) = &self.shell {
            s.clear();
        }
    }
    pub fn process(&self) -> Option<u32> {
        self.shell.as_ref().map(system::Shell::process)
    }
    /// Whether the shell runs something now, that closing would end. A shell that waits at its prompt runs nothing.
    pub fn has_running_command(&self) -> bool {
        self.shell.as_ref().is_some_and(system::Shell::has_running_command)
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.input.end();
        // The reader finds nobody listening and throws away what still comes.
        self.output = None;
        if let Some(s) = self.shell.take() {
            // It gives the programs time to end by themselves: not on the window's thread.
            CLOSING.fetch_add(1, Ordering::AcqRel);
            let s = Arc::new(Mutex::new(Some(s)));
            let mine = s.clone();
            let end = move || {
                if let Some(s) = lock(&mine).take() {
                    s.stop();
                }
                CLOSING.fetch_sub(1, Ordering::AcqRel);
            };
            if std::thread::Builder::new().name("terminal close".into()).spawn(end).is_err() {
                if let Some(s) = lock(&s).take() {
                    s.stop();
                }
                CLOSING.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
}

/// Where a shell's output goes.
#[derive(Clone)]
struct Out {
    to: SyncSender<PtyEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Out {
    /// Reads until the end. When nobody listens any more it reads on: a full pipe would hold the programs that write.
    fn drain(&self, mut read: impl FnMut(&mut [u8]) -> Option<usize>) {
        let mut buf = vec![0u8; PIECE];
        let mut heard = true;
        while let Some(n) = read(&mut buf).filter(|n| *n > 0) {
            if heard {
                heard = self.to.send(PtyEvent::Output(buf[..n].to_vec())).is_ok();
                if heard {
                    (self.wake)();
                }
            }
        }
    }
    fn exit(&self, code: u32) {
        if self.to.send(PtyEvent::Exit(code)).is_ok() {
            (self.wake)();
        }
    }
}
