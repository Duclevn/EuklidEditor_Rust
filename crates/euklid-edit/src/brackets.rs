//! The bracket beside the caret, the one it pairs with and the guide between them. A search through a long file goes on in
//! small pieces, so that no key waits for it.

use crate::view::View;
use crate::Document;
use euklid_syntax::Class;
use euklid_core::line_commands::TextView;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pair {
    pub at: usize,
    /// Its other half; `None` when there is none.
    pub other: Option<usize>,
    /// The column of the guide between the two, in cells.
    pub guide: Option<usize>,
    /// The colon of a Python block, whose other half is the end of the block's last line.
    colon: bool,
}
impl Pair {
    pub fn spans(&self, start: usize, end: usize) -> bool {
        self.other.is_some_and(|o| self.at.min(o) <= end && self.at.max(o) >= start)
    }
}

/// What a byte stands in. A bracket in a text pairs only with one in a text.
#[derive(Clone, Copy, PartialEq)]
enum Ground {
    Code,
    Text,
    Comment,
}
struct Search {
    at: usize,
    open: u8,
    close: u8,
    ground: Ground,
    line: usize,
    depth: i32,
}
enum Found {
    Pair(Option<Pair>),
    Going(Search),
}
#[derive(Default)]
pub(crate) struct Brackets(Option<(u64, usize, Found)>);
impl Brackets {
    pub fn clear(&mut self) {
        self.0 = None;
    }
}

/// Languages whose brackets in texts and comments pair as well, as in 1.1.1.
const LOOSE: &str = " assembly batch cmake css diff html ini json less makefile markdown php po powershell properties rust scss svg tex toml xml yaml ";
/// What one frame may spend on the search.
const SLICE: Duration = Duration::from_millis(4);

fn ground(toks: &[euklid_syntax::Token], i: usize) -> Ground {
    match toks[..toks.partition_point(|t| t.start as usize <= i)].last() {
        Some(t) if i < t.end as usize && t.class == Class::String => Ground::Text,
        Some(t) if i < t.end as usize && t.class == Class::Comment => Ground::Comment,
        _ => Ground::Code,
    }
}
/// `->` and `=>` are no brackets.
fn arrow(text: &[u8], i: usize) -> bool {
    text[i] == b'>' && i > 0 && matches!(text[i - 1], b'-' | b'=')
}

enum Start {
    Bracket(Search),
    Colon(usize),
}
/// The bracket at `p`, when it counts as one.
fn start(d: &mut Document, p: usize) -> Option<Start> {
    let c = d.buffer().byte(p).filter(|c| b"()[]{}<>:".contains(c))?;
    let id = d.language().id;
    if c == b':' && id != "python" {
        return None;
    }
    let line = d.buffer().line_at(p);
    let text = d.buffer().line_text(line);
    let i = p - d.buffer().line_start(line);
    if arrow(text.as_bytes(), i) {
        return None;
    }
    d.lex_to(line, SLICE);
    let mut toks = vec![];
    d.tokens(line, &text, &mut toks);
    let ground = ground(&toks, i);
    if ground != Ground::Code && !LOOSE.contains(&format!(" {id} ")) {
        return None;
    }
    if c == b':' {
        return Some(Start::Colon(line));
    }
    let k = b"([{<)]}>".iter().position(|&b| b == c)? % 4;
    Some(Start::Bracket(Search { at: p, open: b"([{<"[k], close: b")]}>"[k], ground, line, depth: 0 }))
}

/// Goes on with a search until `end`. `None`: there is more to do.
fn go_on(d: &mut Document, s: &mut Search, end: Option<Instant>) -> Option<Option<usize>> {
    let forward = d.buffer().byte(s.at) == Some(s.open);
    let first = d.buffer().line_at(s.at);
    let count = d.buffer().line_count();
    let left = |end: Option<Instant>| end.map_or(Duration::from_secs(60), |e| e.saturating_duration_since(Instant::now()));
    let mut toks = vec![];
    let mut n = 0u32;
    loop {
        let (a, b) = (d.buffer().line_start(s.line), d.buffer().line_end(s.line));
        if d.buffer().rope().byte_slice(a..b).chunks().any(|c| memchr::memchr2(s.open, s.close, c.as_bytes()).is_some()) {
            // Whether they stand in a text is known only once everything before is.
            if forward && !d.lex_to(s.line, left(end)) {
                return None;
            }
            let text = d.buffer().line_text(s.line);
            let t = text.as_bytes();
            d.tokens(s.line, &text, &mut toks);
            let mut step = |i: usize| -> bool {
                let b = t[i];
                if (b != s.open && b != s.close) || arrow(t, i) || ground(&toks, i) != s.ground {
                    return false;
                }
                s.depth += if (b == s.open) == forward { 1 } else { -1 };
                s.depth == 0
            };
            let hit = match (forward, s.line == first) {
                (true, on) => (if on { s.at - a } else { 0 }..t.len()).find(|&i| step(i)),
                (false, on) => (0..if on { s.at - a + 1 } else { t.len() }).rev().find(|&i| step(i)),
            };
            if let Some(i) = hit {
                return Some(Some(a + i));
            }
        }
        if if forward { s.line + 1 >= count } else { s.line == 0 } {
            return Some(None);
        }
        s.line = if forward { s.line + 1 } else { s.line - 1 };
        n += 1;
        if n.is_multiple_of(32) && left(end).is_zero() {
            return None;
        }
    }
}

impl View {
    /// The bracket beside the main caret; nothing while the search for its other half goes on.
    pub(crate) fn brackets(&mut self) -> Option<Pair> {
        self.pair_by(Some(Instant::now() + SLICE))
    }
    /// Whether the other half of a bracket is still looked for: another look goes on with it.
    pub fn pairing(&self) -> bool {
        matches!(self.pairs.0, Some((_, _, Found::Going(_))))
    }

    fn pair_by(&mut self, end: Option<Instant>) -> Option<Pair> {
        let caret = self.main_selection().caret;
        let seen = self.seen();
        let doc = self.document().clone();
        let mut d = doc.borrow_mut();
        let mut search = match self.pairs.0.take() {
            Some((r, c, f)) if (r, c) == (seen, caret) => match f {
                Found::Pair(p) => {
                    self.pairs.0 = Some((r, c, Found::Pair(p)));
                    return p;
                }
                Found::Going(s) => s,
            },
            _ => match [caret.checked_sub(1), Some(caret)].into_iter().flatten().find_map(|p| Some((p, start(&mut d, p)?))) {
                Some((_, Start::Bracket(s))) => s,
                Some((at, Start::Colon(line))) => {
                    let last = d.fold_end(line);
                    let other = last.map(|l| d.buffer().line_end(l));
                    drop(d);
                    let unit = self.indentation().0;
                    let guide = last.map(|_| {
                        let next = self.indent_cells(line + 1);
                        if next > unit + 1 { next - unit } else { self.indent_cells(line) }
                    });
                    let p = other.map(|o| Pair { at, other: Some(o), guide: guide.filter(|g| *g > 0), colon: true });
                    self.pairs.0 = Some((seen, caret, Found::Pair(p)));
                    return p;
                }
                None => {
                    self.pairs.0 = Some((seen, caret, Found::Pair(None)));
                    return None;
                }
            },
        };
        let Some(other) = go_on(&mut d, &mut search, end) else {
            self.pairs.0 = Some((seen, caret, Found::Going(search)));
            return None;
        };
        drop(d);
        let at = search.at;
        let guide = other.map(|o| self.cell_of(at).min(self.cell_of(o))).filter(|g| *g > 0);
        // A sign that is smaller or greater than is no mistake.
        let p = (other.is_some() || search.open != b'<').then_some(Pair { at, other, guide, colon: false });
        self.pairs.0 = Some((seen, caret, Found::Pair(p)));
        p
    }

    pub fn go_to_bracket(&mut self, select: bool) {
        self.sync();
        let Some(Pair { at: a, other: Some(b), colon, .. }) = self.pair_by(None) else { return };
        let caret = self.main_selection().caret;
        let (from, to) = if colon {
            (a + 1, b)
        } else {
            // From just inside a bracket to just inside the other; from outside to outside.
            let inside = (a < b) == (caret > a);
            if inside == (b > a) { (a + 1, b) } else { (a, b + 1) }
        };
        self.select(if select { from } else { to }, to);
        self.reveal_centered();
    }
}
