//! The link to Claude Code: a WebSocket on this computer only, behind a token, that speaks MCP. Claude Code finds it by the
//! lock file and by the environment of the terminal it runs in.
mod lock;
mod protocol;
mod socket;

pub use lock::lock_folder;
pub use protocol::{answer, notification, plain, result, saved, structured, wrong, Step};

use lock::Lock;
use socket::{Frame, Reader};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Programs that are let in at once, and those that have not shown the token yet.
const CLIENTS: usize = 4;
const KNOCKING: usize = 8;
/// How long a program may take to show the token.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Opened(u64),
    Message(u64, String),
    Closed(u64),
}

/// Connections that have not shown the token, the oldest first.
type Knocking = Arc<Mutex<Vec<(u64, TcpStream)>>>;

struct Client {
    id: u64,
    out: Sender<Vec<u8>>,
    stream: TcpStream,
}

pub struct Server {
    port: u16,
    token: String,
    lock: Lock,
    folders: Vec<PathBuf>,
    clients: Arc<Mutex<Vec<Client>>>,
    knocking: Knocking,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Listens and writes the lock file. `event` is called on the threads of the connections.
    pub fn start(folder: &Path, name: &str, folders: Vec<PathBuf>, event: impl Fn(Event) + Send + Sync + 'static) -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).map_err(|e| e.to_string())?;
        let token = crate::files::to_hex(&secret);
        lock::remove_stale(folder, name);
        let lock = Lock::write(folder, port, name, &folders, &token)?;
        let clients: Arc<Mutex<Vec<Client>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let knocking = Knocking::default();
        let (c, s, t, waiting) = (clients.clone(), stop.clone(), token.clone(), knocking.clone());
        let event = Arc::new(event);
        std::thread::Builder::new()
            .name("Claude Code".into())
            .spawn(move || {
                static NEXT: AtomicU64 = AtomicU64::new(1);
                for stream in listener.incoming() {
                    if s.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    if !stream.peer_addr().is_ok_and(|a| a.ip().is_loopback()) {
                        continue;
                    }
                    let Ok(copy) = stream.try_clone() else { continue };
                    let id = NEXT.fetch_add(1, Ordering::Relaxed);
                    {
                        // The oldest go first, so that a few that say nothing do not keep a real one out.
                        let mut w = waiting.lock().unwrap();
                        while w.len() >= KNOCKING {
                            let _ = w.remove(0).1.shutdown(Shutdown::Both);
                        }
                        w.push((id, copy));
                    }
                    let (c, t, e, k) = (c.clone(), t.clone(), event.clone(), waiting.clone());
                    let _ = std::thread::Builder::new().name("Claude Code client".into()).spawn(move || serve(stream, id, port, &t, &c, &k, &*e));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { port, token, lock, folders, clients, knocking, stop })
    }
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn set_folders(&mut self, folders: Vec<PathBuf>, name: &str) {
        if folders != self.folders {
            if let Ok(l) = Lock::write(self.lock.folder(), self.port, name, &folders, &self.token) {
                // The new file stands under the same name, so the old one must not take it away.
                std::mem::replace(&mut self.lock, l).forget();
            }
            self.folders = folders;
        }
    }
    pub fn send(&self, client: u64, message: &str) -> bool {
        let c = self.clients.lock().unwrap();
        c.iter().find(|c| c.id == client).is_some_and(|c| c.out.send(socket::text(message)).is_ok())
    }
    pub fn clients(&self) -> Vec<u64> {
        self.clients.lock().unwrap().iter().map(|c| c.id).collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the listener, so that it sees the end.
        let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_millis(200));
        for (_, s) in self.knocking.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
        for c in self.clients.lock().unwrap().drain(..) {
            let _ = c.out.send(socket::close(1000));
        }
    }
}

/// Reads the request for the connection and answers a wrong one. What came after it is given back as well.
fn knock(stream: &mut TcpStream, port: u16, token: &str) -> Option<(String, Vec<u8>)> {
    let until = Instant::now() + PATIENCE;
    let mut head = vec![];
    let mut piece = [0u8; 4096];
    let end = loop {
        if let Some(p) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
        if head.len() > socket::LONGEST_HEAD {
            let _ = stream.write_all(socket::refusal(431, "Request Header Fields Too Large").as_bytes());
            return None;
        }
        // For all of it: a letter now and then keeps nothing open.
        let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(&mut piece) {
            Ok(n) if n > 0 => head.extend_from_slice(&piece[..n]),
            _ => return None,
        }
    };
    match socket::handshake(&head[..end], token, port) {
        Ok(answer) => Some((answer, head.split_off(end))),
        Err(refusal) => {
            let _ = stream.write_all(refusal.as_bytes());
            None
        }
    }
}

fn serve(mut stream: TcpStream, id: u64, port: u16, token: &str, clients: &Mutex<Vec<Client>>, knocking: &Knocking, event: &dyn Fn(Event)) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let known = knock(&mut stream, port, token);
    {
        let mut k = knocking.lock().unwrap();
        let Some(i) = k.iter().position(|k| k.0 == id) else { return };
        k.remove(i);
    }
    let Some((answer, rest)) = known else { return };
    let (out, written) = channel::<Vec<u8>>();
    {
        let mut c = clients.lock().unwrap();
        let Some(copy) = (c.len() < CLIENTS).then(|| stream.try_clone().ok()).flatten() else {
            let _ = stream.write_all(socket::refusal(503, "Service Unavailable").as_bytes());
            return;
        };
        c.push(Client { id, out: out.clone(), stream: copy });
    }
    let Ok(mut writer) = stream.try_clone() else { return };
    let _ = out.send(answer.into_bytes());
    let _ = std::thread::Builder::new().name("Claude Code answers".into()).spawn(move || {
        while let Ok(b) = written.recv() {
            let last = socket::is_close(&b);
            if writer.write_all(&b).is_err() || last {
                break;
            }
        }
        let _ = writer.shutdown(Shutdown::Both);
    });
    let _ = stream.set_read_timeout(None);
    event(Event::Opened(id));
    let mut reader = Reader::new(rest);
    let mut piece = [0u8; 4096];
    'open: loop {
        loop {
            match reader.next() {
                Ok(Some(Frame::Text(t))) => event(Event::Message(id, t)),
                Ok(Some(Frame::Ping(p))) => drop(out.send(socket::pong(&p))),
                Ok(Some(Frame::Close(code))) => {
                    let _ = out.send(socket::close(code));
                    break 'open;
                }
                Ok(None) => break,
                Err(code) => {
                    let _ = out.send(socket::close(code));
                    break 'open;
                }
            }
        }
        match stream.read(&mut piece) {
            Ok(n) if n > 0 => reader.feed(&piece[..n]),
            _ => break,
        }
    }
    let mut c = clients.lock().unwrap();
    if let Some(i) = c.iter().position(|c| c.id == id) {
        let gone = c.remove(i);
        drop(gone.out);
        let _ = gone.stream.shutdown(Shutdown::Read);
    }
    drop(c);
    event(Event::Closed(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    fn started() -> (tempfile::TempDir, Server, Receiver<Event>) {
        let d = tempfile::tempdir().unwrap();
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let s = Server::start(&d.path().join("ide"), "Euklid Editor", vec!["/w".into()], move |e| drop(tx.lock().unwrap().send(e))).unwrap();
        (d, s, rx)
    }
    fn connect(s: &Server, token: &str, more: &str) -> (TcpStream, String) {
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, s.port())).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let head = format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: mcp\r\nx-claude-code-ide-authorization: {token}\r\n{more}\r\n",
            s.port()
        );
        c.write_all(head.as_bytes()).unwrap();
        let mut got = vec![];
        let mut b = [0];
        while !got.ends_with(b"\r\n\r\n") && c.read(&mut b).unwrap() > 0 {
            got.push(b[0]);
        }
        (c, String::from_utf8(got).unwrap())
    }

    #[test]
    fn talks_with_a_client_that_has_the_token() {
        let (d, s, events) = started();
        let lock = d.path().join(format!("ide/{}.lock", s.port()));
        let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&lock).unwrap()).unwrap();
        assert_eq!((json["ideName"].as_str(), json["transport"].as_str(), json["workspaceFolders"][0].as_str()), (Some("Euklid Editor"), Some("ws"), Some("/w")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&lock).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let token = json["authToken"].as_str().unwrap();
        let (mut c, hello) = connect(&s, token, "");
        assert!(hello.starts_with("HTTP/1.1 101") && hello.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n") && hello.contains("Protocol: mcp"));
        let Event::Opened(id) = events.recv().unwrap() else { panic!() };
        c.write_all(&socket::masked(1, "{\"xin\":\"chào\"}".as_bytes())).unwrap();
        assert_eq!(events.recv().unwrap(), Event::Message(id, "{\"xin\":\"chào\"}".into()));
        assert!(s.send(id, "ok") && !s.send(id + 1, "ok"));
        let mut b = [0; 4];
        c.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"\x81\x02ok");
        c.write_all(&socket::masked(8, &[3, 232])).unwrap();
        assert_eq!(events.recv().unwrap(), Event::Closed(id));
        assert!(s.clients().is_empty());
        drop(s);
        assert!(!lock.exists());
    }

    #[test]
    fn refuses_everyone_else() {
        let (_d, s, _) = started();
        assert!(connect(&s, "wrong", "").1.starts_with("HTTP/1.1 401"));
        let token = s.token.clone();
        assert!(connect(&s, &token, "Origin: https://example.com\r\n").1.starts_with("HTTP/1.1 403"));
        assert!(connect(&s, &token, "Upgrade: websocket\r\n").1.starts_with("HTTP/1.1 400"));
        assert!(connect(&s, &token, &format!("X: {}\r\n", "a".repeat(17_000))).1.starts_with("HTTP/1.1 431"));
        assert!(s.clients().is_empty());
    }

    #[test]
    fn those_that_say_nothing_keep_nobody_out() {
        let (_d, s, events) = started();
        let mut idle: Vec<TcpStream> = (0..20).map(|_| TcpStream::connect((Ipv4Addr::LOCALHOST, s.port())).unwrap()).collect();
        let token = s.token.clone();
        // A few letters of a request are no better than none.
        for c in &mut idle {
            let _ = c.write_all(b"GET / ");
        }
        let (mut c, hello) = connect(&s, &token, "");
        assert!(hello.starts_with("HTTP/1.1 101"), "{hello}");
        assert!(matches!(events.recv().unwrap(), Event::Opened(_)));
        assert!(s.knocking.lock().unwrap().len() <= KNOCKING);
        // The first ones were closed, and the last ones are after a while.
        let mut b = [0];
        idle[0].set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        assert!(!matches!(idle[0].read(&mut b), Ok(1..)));
        let from = Instant::now();
        idle[19].set_read_timeout(Some(PATIENCE * 2)).unwrap();
        while from.elapsed() < PATIENCE * 2 {
            let _ = idle[19].write_all(b"x");
            idle[19].set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            match idle[19].read(&mut b) {
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                _ => break,
            }
        }
        assert!(from.elapsed() < PATIENCE + Duration::from_secs(1), "{:?}", from.elapsed());
        // The one with the token is still served.
        c.write_all(&socket::masked(9, b"still there")).unwrap();
        let mut b = [0; 13];
        c.read_exact(&mut b).unwrap();
        assert_eq!(&b[2..], b"still there");
        // Only so many are.
        let more: Vec<_> = (0..CLIENTS).map(|_| connect(&s, &token, "")).collect();
        assert_eq!(more.iter().filter(|m| m.1.starts_with("HTTP/1.1 101")).count(), CLIENTS - 1);
        assert!(more[CLIENTS - 1].1.starts_with("HTTP/1.1 503"));
    }

    #[test]
    fn everyone_hears_of_the_end() {
        let (_d, s, events) = started();
        let token = s.token.clone();
        let (mut c, _) = connect(&s, &token, "");
        assert!(matches!(events.recv().unwrap(), Event::Opened(_)));
        let port = s.port();
        let mut idle = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        drop(s);
        let mut rest = vec![];
        c.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"\x88\x02\x03\xe8");
        idle.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        assert!(!matches!(idle.read(&mut [0]), Ok(1..)));
        assert!(TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(300)).is_err());
    }
}
