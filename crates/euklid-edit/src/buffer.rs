use euklid_core::line_commands::TextView;
use ropey::Rope;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

/// The text: a rope addressed by byte offsets. Lines end with LF, CRLF or a lone CR.
#[derive(Clone, Default)]
pub struct Buffer {
    rope: Rope,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        Self { rope: Rope::from_str(text) }
    }
    pub fn rope(&self) -> &Rope {
        &self.rope
    }
    pub fn insert(&mut self, at: usize, text: &str) {
        let c = self.rope.byte_to_char(at);
        self.rope.insert(c, text);
    }
    pub fn remove(&mut self, from: usize, to: usize) {
        let (a, b) = (self.rope.byte_to_char(from), self.rope.byte_to_char(to));
        self.rope.remove(a..b);
    }
    pub fn byte(&self, at: usize) -> Option<u8> {
        self.rope.get_byte(at)
    }
    /// The largest character boundary at or before `at`.
    pub fn floor(&self, at: usize) -> usize {
        let at = at.min(self.rope.len_bytes());
        self.rope.char_to_byte(self.rope.byte_to_char(at))
    }
    pub fn char_after(&self, at: usize) -> Option<char> {
        (at < self.rope.len_bytes()).then(|| self.rope.char(self.rope.byte_to_char(at)))
    }
    pub fn char_before(&self, at: usize) -> Option<char> {
        let i = self.rope.byte_to_char(at.min(self.rope.len_bytes()));
        (i > 0).then(|| self.rope.char(i - 1))
    }
    pub fn next_char(&self, at: usize) -> usize {
        match (self.byte(at), self.byte(at + 1)) {
            (Some(b'\r'), Some(b'\n')) => at + 2,
            (None, _) => at,
            _ => at + self.char_after(at).map_or(0, char::len_utf8),
        }
    }
    pub fn prev_char(&self, at: usize) -> usize {
        if at >= 2 && self.byte(at - 1) == Some(b'\n') && self.byte(at - 2) == Some(b'\r') {
            return at - 2;
        }
        at - self.char_before(at).map_or(0, char::len_utf8)
    }

    /// The next place a caret may stand: after the whole letter with its marks.
    pub fn next_grapheme(&self, at: usize) -> usize {
        let len = self.rope.len_bytes();
        if at >= len {
            return len;
        }
        if self.byte(at).is_some_and(|b| b < 0x80 && b != b'\r') && self.byte(at + 1).is_none_or(|b| b < 0x80) {
            return at + 1;
        }
        self.cursor(at, |c, chunk, start| c.next_boundary(chunk, start)).unwrap_or_else(|| self.next_char(at))
    }
    pub fn prev_grapheme(&self, at: usize) -> usize {
        if at == 0 {
            return 0;
        }
        if self.byte(at - 1).is_some_and(|b| b < 0x80 && b != b'\n') {
            return at - 1;
        }
        self.cursor(at, |c, chunk, start| c.prev_boundary(chunk, start)).unwrap_or_else(|| self.prev_char(at))
    }

    fn cursor(&self, at: usize, step: impl Fn(&mut GraphemeCursor, &str, usize) -> Result<Option<usize>, GraphemeIncomplete>) -> Option<usize> {
        let len = self.rope.len_bytes();
        let mut c = GraphemeCursor::new(at, len, true);
        let (mut chunk, mut start, _, _) = self.rope.chunk_at_byte(at);
        for _ in 0..64 {
            match step(&mut c, chunk, start) {
                Ok(r) => return r,
                Err(GraphemeIncomplete::NextChunk) => {
                    let (t, b, _, _) = self.rope.chunk_at_byte((start + chunk.len()).min(len));
                    (chunk, start) = (t, b);
                }
                Err(GraphemeIncomplete::PrevChunk) => {
                    let (t, b, _, _) = self.rope.chunk_at_byte(start.checked_sub(1)?);
                    (chunk, start) = (t, b);
                }
                Err(GraphemeIncomplete::PreContext(n)) => {
                    let (t, b, _, _) = self.rope.chunk_at_byte(n.checked_sub(1)?);
                    c.provide_context(t, b);
                }
                Err(_) => return None,
            }
        }
        None
    }

    /// The bytes of a line without its break.
    pub fn line_text(&self, line: usize) -> String {
        self.text(self.line_start(line), self.line_end(line))
    }
    /// The start of the next line, or the end of the text.
    pub fn line_next(&self, line: usize) -> usize {
        if line + 1 < self.line_count() { self.line_start(line + 1) } else { self.len() }
    }
    pub fn has_break(&self, line: usize) -> bool {
        self.line_next(line) > self.line_end(line)
    }
}

impl TextView for Buffer {
    fn len(&self) -> usize {
        self.rope.len_bytes()
    }
    fn line_count(&self) -> usize {
        self.rope.len_lines()
    }
    fn line_at(&self, pos: usize) -> usize {
        self.rope.byte_to_line(pos.min(self.rope.len_bytes()))
    }
    fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_byte(line.min(self.rope.len_lines()))
    }
    fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        let mut e = self.rope.line_to_byte((line + 1).min(self.rope.len_lines()));
        if e > start && self.byte(e - 1) == Some(b'\n') {
            e -= 1;
        }
        if e > start && self.byte(e - 1) == Some(b'\r') {
            e -= 1;
        }
        e
    }
    fn text(&self, from: usize, to: usize) -> String {
        if from >= to { String::new() } else { self.rope.byte_slice(from..to).to_string() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_graphemes() {
        let b = Buffer::new("a\r\nbé\rc\nTie\u{302}\u{301}ng 👩‍💻!");
        assert_eq!(b.line_count(), 4);
        assert_eq!(b.line_text(1), "bé");
        assert_eq!(b.line_text(3), "Tie\u{302}\u{301}ng 👩‍💻!");
        assert_eq!(b.next_grapheme(1), 3);
        assert_eq!(b.prev_grapheme(3), 1);
        let e = b.line_start(3) + 2;
        assert_eq!(b.next_grapheme(e), e + 5);
        assert_eq!(b.prev_grapheme(e + 5), e);
        let man = b.len() - 1 - "👩‍💻".len();
        assert_eq!((b.next_grapheme(man), b.prev_grapheme(b.len() - 1)), (b.len() - 1, man));
        assert_eq!(b.floor(5), 4);
        assert_eq!(Buffer::new("").line_count(), 1);
        assert_eq!(Buffer::new("\n").line_count(), 2);
    }
}
