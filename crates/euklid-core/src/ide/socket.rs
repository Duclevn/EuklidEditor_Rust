//! As much of RFC 6455 as a server needs: the handshake with its checks, and frames.
use crate::text_tools::{base64_decode_bytes, base64_encode_bytes};
use sha1::Digest;

pub const LONGEST_HEAD: usize = 16 * 1024;
/// A message holds a whole file that is proposed, written as JSON.
const LARGEST: usize = 16 * 1024 * 1024;

pub fn refusal(status: u16, text: &str) -> String {
    format!("HTTP/1.1 {status} {text}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

/// Looks at every byte, so that the time tells nothing about how much of a guess is right.
fn same(a: &[u8], b: &[u8]) -> bool {
    let n = a.len().max(b.len());
    (0..n).fold(a.len() ^ b.len(), |d, i| d | (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as usize) == 0
}

/// The answer that opens the connection, or the refusal.
pub fn handshake(head: &[u8], token: &str, port: u16) -> Result<String, String> {
    let bad = || refusal(400, "Bad Request");
    if head.len() > LONGEST_HEAD {
        return Err(refusal(431, "Request Header Fields Too Large"));
    }
    let text = std::str::from_utf8(head).map_err(|_| bad())?;
    let mut lines = text.split("\r\n");
    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    if !matches!(first[..], ["GET", _, "HTTP/1.1"]) {
        return Err(bad());
    }
    let mut headers: Vec<(String, &str)> = vec![];
    for l in lines.filter(|l| !l.is_empty()) {
        let (name, value) = l.split_once(':').ok_or_else(bad)?;
        let name = name.to_lowercase();
        // A name that stands twice could be read in two ways.
        if name.is_empty() || name.contains([' ', '\t']) || headers.iter().any(|h| h.0 == name) {
            return Err(bad());
        }
        headers.push((name, value.trim()));
    }
    let get = |n: &str| headers.iter().find(|h| h.0 == n).map(|h| h.1);
    let has = |n: &str, word: &str| get(n).is_some_and(|v| v.split(',').any(|p| p.trim().eq_ignore_ascii_case(word)));
    // A page in a browser always sends its origin; Claude Code is no browser.
    let host = get("host").unwrap_or("").to_lowercase();
    if get("origin").is_some() || (host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}")) {
        return Err(refusal(403, "Forbidden"));
    }
    if !has("upgrade", "websocket") || !has("connection", "upgrade") || get("sec-websocket-version") != Some("13") {
        return Err(refusal(426, "Upgrade Required"));
    }
    let key = get("sec-websocket-key").filter(|k| k.len() == 24 && base64_decode_bytes(k).is_ok_and(|b| b.len() == 16)).ok_or_else(bad)?;
    if token.is_empty() || !same(get("x-claude-code-ide-authorization").unwrap_or("").as_bytes(), token.as_bytes()) {
        return Err(refusal(401, "Unauthorized"));
    }
    let accept = base64_encode_bytes(&sha1::Sha1::digest(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11")));
    let protocol = if has("sec-websocket-protocol", "mcp") { "Sec-WebSocket-Protocol: mcp\r\n" } else { "" };
    Ok(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n{protocol}\r\n"))
}

fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![0x80 | kind];
    match body.len() {
        n @ 0..=125 => v.push(n as u8),
        n @ 126..=65535 => {
            v.push(126);
            v.extend((n as u16).to_be_bytes());
        }
        n => {
            v.push(127);
            v.extend((n as u64).to_be_bytes());
        }
    }
    v.extend(body);
    v
}
pub fn text(s: &str) -> Vec<u8> {
    frame(1, s.as_bytes())
}
pub fn pong(b: &[u8]) -> Vec<u8> {
    frame(10, b)
}
pub fn close(code: u16) -> Vec<u8> {
    frame(8, &code.to_be_bytes())
}
pub fn is_close(frame: &[u8]) -> bool {
    frame.first() == Some(&0x88)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    Text(String),
    Ping(Vec<u8>),
    Close(u16),
}

/// Puts frames together from pieces of any size.
pub struct Reader {
    held: Vec<u8>,
    at: usize,
    /// The pieces so far of a message that came in several.
    message: Option<Vec<u8>>,
}

const PROTOCOL: u16 = 1002;
const NOT_TEXT: u16 = 1007;
const REFUSED: u16 = 1003;
const TOO_BIG: u16 = 1009;

impl Reader {
    pub fn new(held: Vec<u8>) -> Self {
        Self { held, at: 0, message: None }
    }
    pub fn feed(&mut self, b: &[u8]) {
        self.held.drain(..std::mem::take(&mut self.at));
        self.held.extend_from_slice(b);
    }
    /// The next whole message; the code to close with when the other side breaks the rules.
    pub fn next(&mut self) -> Result<Option<Frame>, u16> {
        loop {
            let b = &self.held[self.at..];
            let &[one, two, ..] = b else { return Ok(None) };
            let (last, kind, length) = (one & 0x80 != 0, one & 15, two & 127);
            // A client masks what it sends, and no extension was agreed on.
            if one & 0x70 != 0 || two & 0x80 == 0 || (kind >= 8 && (!last || length > 125)) {
                return Err(PROTOCOL);
            }
            let (length, start) = match length {
                126 => match b.get(2..4) {
                    Some(n) => (u16::from_be_bytes(n.try_into().unwrap()) as u64, 4),
                    None => return Ok(None),
                },
                127 => match b.get(2..10) {
                    Some(n) => (u64::from_be_bytes(n.try_into().unwrap()), 10),
                    None => return Ok(None),
                },
                n => (n as u64, 2),
            };
            if length > LARGEST as u64 || self.message.as_ref().map_or(0, Vec::len) as u64 + length > LARGEST as u64 {
                return Err(TOO_BIG);
            }
            let end = start + 4 + length as usize;
            let Some(whole) = b.get(start..end) else { return Ok(None) };
            let (mask, body) = whole.split_at(4);
            let body: Vec<u8> = body.iter().enumerate().map(|(i, c)| c ^ mask[i % 4]).collect();
            self.at += end;
            match (kind, self.message.is_some()) {
                (0, true) | (1, false) => {
                    let m = self.message.get_or_insert_default();
                    m.extend(body);
                    if last {
                        let m = self.message.take().unwrap();
                        return String::from_utf8(m).map(|t| Some(Frame::Text(t))).map_err(|_| NOT_TEXT);
                    }
                }
                (2, _) => return Err(REFUSED),
                (8, _) => {
                    let code = body.get(..2).map_or(1000, |c| u16::from_be_bytes([c[0], c[1]]));
                    return Ok(Some(Frame::Close(code)));
                }
                (9, _) => return Ok(Some(Frame::Ping(body))),
                (10, _) => {}
                _ => return Err(PROTOCOL),
            }
        }
    }
}

/// A frame as a client sends it.
#[cfg(test)]
pub fn masked(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut v = frame(kind, body);
    let at = v.len() - body.len();
    v[1] |= 0x80;
    let mask = [1, 2, 3, 4];
    for (i, b) in v[at..].iter_mut().enumerate() {
        *b ^= mask[i % 4];
    }
    v.splice(at..at, mask);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_in_any_pieces() {
        let long = "dài ".repeat(20_000);
        let mut all = masked(1, b"one");
        let mut first = masked(1, "h\u{1ed9}".as_bytes()[..2].as_ref());
        first[0] &= 0x7f;
        all.extend(first);
        all.extend(masked(9, b"p"));
        all.extend(masked(0, "h\u{1ed9}".as_bytes()[2..].as_ref()));
        all.extend(masked(1, long.as_bytes()));
        for size in [1, 7, 4096, all.len()] {
            let mut r = Reader::new(vec![]);
            let mut got = vec![];
            for p in all.chunks(size) {
                r.feed(p);
                while let Some(f) = r.next().unwrap() {
                    got.push(f);
                }
            }
            assert_eq!(got, [Frame::Text("one".into()), Frame::Ping(b"p".into()), Frame::Text("hộ".into()), Frame::Text(long.clone())]);
        }
    }

    #[test]
    fn breaks_off_on_bad_frames() {
        let next = |b: Vec<u8>| Reader::new(b).next();
        assert_eq!(next(text("not masked")), Err(PROTOCOL));
        assert_eq!(next(masked(2, b"x")), Err(REFUSED));
        assert_eq!(next(masked(0, b"x")), Err(PROTOCOL));
        assert_eq!(next(masked(1, b"\xff")), Err(NOT_TEXT));
        assert_eq!(next([vec![0x81, 0xff], u64::MAX.to_be_bytes().to_vec()].concat()), Err(TOO_BIG));
        assert_eq!(next(masked(8, b"")), Ok(Some(Frame::Close(1000))));
        // An extension that nobody agreed on, a message in a message, pieces of a ping, a ping that is too long.
        let with = |mut f: Vec<u8>, first: u8| {
            f[0] = first;
            f
        };
        assert_eq!(next(with(masked(1, b"x"), 0xc1)), Err(PROTOCOL));
        assert_eq!(next([with(masked(1, b"a"), 0x01), masked(1, b"b")].concat()), Err(PROTOCOL));
        assert_eq!(next(with(masked(9, b"p"), 0x09)), Err(PROTOCOL));
        assert_eq!(next(masked(9, &[0; 126])), Err(PROTOCOL));
        // Pieces that together are too much.
        let piece = with(masked(1, &vec![b'a'; LARGEST / 2]), 0x01);
        assert_eq!(next([piece, masked(0, &vec![b'a'; LARGEST / 2 + 1])].concat()), Err(TOO_BIG));
        assert_eq!((text(&"x".repeat(200))[..4].to_vec(), close(1000)), (vec![0x81, 0x7e, 0, 0xc8], vec![0x88, 2, 3, 0xe8]));
    }
}
