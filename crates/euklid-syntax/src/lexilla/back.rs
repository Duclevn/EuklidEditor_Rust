//! For the lexers that look back over what they have coloured: a line with, before it, what is left of the lines above
//! (`tail`), all with the style of each letter.

use super::{Cx, Styles};

#[derive(Clone, Default)]
pub(crate) struct Back {
    pub buf: Vec<u8>,
    pub sty: Vec<u8>,
    /// Where the line starts; its line feed is the last letter.
    pub base: usize,
    pub i: usize,
    pub st: u8,
    pub seg: usize,
}

impl Back {
    /// `tail`: the letters left of the lines above, then as many styles.
    pub fn new(tail: &[u8], line: &[u8], st: u8) -> Self {
        let n = tail.len() / 2;
        let (mut buf, mut sty) = (Vec::with_capacity(n + line.len() + 1), Vec::with_capacity(n + line.len() + 1));
        buf.extend_from_slice(&tail[..n]);
        buf.extend_from_slice(line);
        buf.push(b'\n');
        sty.extend_from_slice(&tail[n..n * 2]);
        sty.resize(buf.len(), 0);
        Back { buf, sty, base: n, i: n, st, seg: n }
    }
    pub fn end(&self) -> usize {
        self.buf.len() - 1
    }
    pub fn get(&self, p: usize) -> u8 {
        self.buf.get(p).copied().unwrap_or(0)
    }
    /// A letter counted from here.
    pub fn at(&self, k: isize) -> u8 {
        self.i.checked_add_signed(k).map_or(0, |p| self.get(p))
    }
    pub fn ch(&self) -> u8 {
        self.at(0)
    }
    pub fn next(&self) -> u8 {
        self.at(1)
    }
    pub fn prev(&self) -> u8 {
        self.at(-1)
    }
    pub fn more(&self) -> bool {
        self.i < self.buf.len()
    }
    pub fn at_start(&self) -> bool {
        self.i == self.base
    }
    pub fn at_end(&self) -> bool {
        self.i >= self.end()
    }
    pub fn fwd(&mut self, n: usize) {
        self.i = (self.i + n).min(self.buf.len());
    }
    /// Letters `p..` are `s`.
    pub fn matches(&self, p: usize, s: &[u8]) -> bool {
        self.buf.get(p..).is_some_and(|b| b.starts_with(s))
    }
    pub fn is(&self, s: &str) -> bool {
        self.matches(self.i, s.as_bytes())
    }
    pub fn style(&self, p: usize) -> u8 {
        self.sty.get(p).copied().unwrap_or(0)
    }
    /// Colours up to `end`, not with it.
    pub fn to(&mut self, end: usize, style: u8) {
        let end = end.min(self.buf.len());
        if end > self.seg {
            self.sty[self.seg..end].fill(style);
            self.seg = end;
        }
    }
    pub fn complete(&mut self) {
        self.to(self.i, self.st);
    }
    pub fn set(&mut self, st: u8) {
        self.complete();
        self.st = st;
    }
    pub fn fwd_set(&mut self, st: u8) {
        self.fwd(1);
        self.set(st);
    }
    /// Gives the line's colours to the caller.
    pub fn colour(&self, cx: &mut Cx, map: &Styles) {
        let (from, end) = (self.base, self.end());
        let mut a = from;
        while a < end {
            let c = map[self.sty[a] as usize];
            let b = (a + 1..end).find(|&p| map[self.sty[p] as usize] != c).unwrap_or(end);
            cx.colour(a - from, b - from, c);
            a = b;
        }
        cx.sty.copy_from_slice(&self.sty[from..=end]);
        cx.ended = true;
    }
}
