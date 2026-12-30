//! Two texts line by line: Myers' O(ND) algorithm in linear space, with a limit on its work, so that a hopeless
//! pair ends as "too different" and never hangs.
use crate::encoding::Format;
use crate::line_commands::Edit;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Equal,
    Removed,
    Added,
    Changed,
}

/// Lines `left` of one text against lines `right` of the other.
#[derive(Clone, PartialEq, Debug)]
pub struct Block {
    pub kind: Kind,
    pub left: Range<usize>,
    pub right: Range<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stopped {
    TooDifferent,
    Cancelled,
}

#[derive(Clone, Debug, Default)]
pub struct Difference {
    pub blocks: Vec<Block>,
    /// Blocks that are not equal.
    pub count: usize,
    pub removed: usize,
    pub added: usize,
}

/// Steps of the innermost loop at most: about 0.2 s.
pub const BUDGET: i64 = 60_000_000;

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Equal,
    Delete,
    Insert,
}

struct Differ<'a> {
    a: &'a [u32],
    b: &'a [u32],
    budget: i64,
    cancel: Option<&'a AtomicBool>,
    out: Vec<(Op, usize)>,
}

impl Differ<'_> {
    fn push(&mut self, op: Op, n: usize) {
        match self.out.last_mut() {
            _ if n == 0 => {}
            Some(l) if l.0 == op => l.1 += n,
            _ => self.out.push((op, n)),
        }
    }

    fn diff(&mut self, mut a: Range<usize>, mut b: Range<usize>) -> Result<(), Stopped> {
        let prefix = self.a[a.clone()].iter().zip(&self.b[b.clone()]).take_while(|(x, y)| x == y).count();
        self.push(Op::Equal, prefix);
        a.start += prefix;
        b.start += prefix;
        let suffix = self.a[a.clone()].iter().rev().zip(self.b[b.clone()].iter().rev()).take_while(|(x, y)| x == y).count();
        a.end -= suffix;
        b.end -= suffix;
        if a.is_empty() {
            self.push(Op::Insert, b.len());
        } else if b.is_empty() {
            self.push(Op::Delete, a.len());
        } else if let Some((x, y)) = self.middle(&a, &b)? {
            self.diff(a.start..x, b.start..y)?;
            self.diff(x..a.end, y..b.end)?;
        } else {
            self.push(Op::Delete, a.len());
            self.push(Op::Insert, b.len());
        }
        self.push(Op::Equal, suffix);
        Ok(())
    }

    /// A point on a shortest way that cuts the task in two smaller ones; none when no line is in both.
    fn middle(&mut self, a: &Range<usize>, b: &Range<usize>) -> Result<Option<(usize, usize)>, Stopped> {
        let (sa, sb) = (&self.a[a.clone()], &self.b[b.clone()]);
        let (n, m) = (sa.len() as i64, sb.len() as i64);
        let max = (n + m + 1) / 2;
        let len = 2 * max + 2;
        let mut v1 = vec![-1i64; len as usize];
        let mut v2 = v1.clone();
        v1[(max + 1) as usize] = 0;
        v2[(max + 1) as usize] = 0;
        let delta = n - m;
        let front = delta % 2 != 0;
        let (mut s1, mut e1, mut s2, mut e2) = (0, 0, 0, 0);
        let next = |v: &[i64], k: i64, d: i64| {
            let o = (max + k) as usize;
            if k == -d || (k != d && v[o - 1] < v[o + 1]) { v[o + 1] } else { v[o - 1] + 1 }
        };
        for d in 0..max {
            if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(Stopped::Cancelled);
            }
            self.budget -= 2 * (d + 1);
            if self.budget < 0 {
                return Err(Stopped::TooDifferent);
            }
            let mut k = -d + s1;
            while k <= d - e1 {
                let mut x = next(&v1, k, d);
                let mut y = x - k;
                while x < n && y < m && sa[x as usize] == sb[y as usize] {
                    x += 1;
                    y += 1;
                }
                v1[(max + k) as usize] = x;
                if x > n {
                    e1 += 2;
                } else if y > m {
                    s1 += 2;
                } else if front {
                    let o = max + delta - k;
                    if o >= 0 && o < len && v2[o as usize] != -1 && x >= n - v2[o as usize] {
                        return Ok(Some((a.start + x as usize, b.start + y as usize)));
                    }
                }
                k += 2;
            }
            let mut k = -d + s2;
            while k <= d - e2 {
                let mut x = next(&v2, k, d);
                let mut y = x - k;
                while x < n && y < m && sa[(n - x - 1) as usize] == sb[(m - y - 1) as usize] {
                    x += 1;
                    y += 1;
                }
                v2[(max + k) as usize] = x;
                if x > n {
                    e2 += 2;
                } else if y > m {
                    s2 += 2;
                } else if !front {
                    let o = max + delta - k;
                    if o >= 0 && o < len && v1[o as usize] != -1 {
                        let x1 = v1[o as usize];
                        if x1 >= n - x {
                            return Ok(Some((a.start + x1 as usize, b.start + (max + x1 - o) as usize)));
                        }
                    }
                }
                k += 2;
            }
        }
        Ok(None)
    }
}

/// "\n", "\r\n" and "\r" end a line; a final one starts no other.
pub fn split_lines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let (mut out, mut start, mut i) = (vec![], 0, 0);
    while let Some(p) = b[i..].iter().position(|c| matches!(c, b'\n' | b'\r')) {
        let at = i + p;
        out.push(&text[start..at]);
        i = at + if b[at] == b'\r' && b.get(at + 1) == Some(&b'\n') { 2 } else { 1 };
        start = i;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

pub fn line_ending_name(text: &str) -> &'static str {
    let crlf = text.contains("\r\n");
    let bytes = text.as_bytes();
    let lf = (0..bytes.len()).any(|i| bytes[i] == b'\n' && (i == 0 || bytes[i - 1] != b'\r'));
    let cr = (0..bytes.len()).any(|i| bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n'));
    match (lf, crlf, cr) {
        (false, false, false) => "None",
        (true, false, false) => "LF",
        (false, true, false) => "CRLF",
        (false, false, true) => "CR",
        _ => "Mixed",
    }
}

/// What differs besides the lines: "encoding (UTF-8 vs UTF-8 BOM), line endings (CRLF vs LF)". Empty for nothing.
pub fn other_differences(left: &str, lf: Format, right: &str, rf: Format) -> String {
    let mut v = vec![];
    if lf != rf {
        v.push(format!("encoding ({} vs {})", lf.label(), rf.label()));
    }
    let (l, r) = (line_ending_name(left), line_ending_name(right));
    if l != r && l != "None" && r != "None" {
        v.push(format!("line endings ({l} vs {r})"));
    }
    let ends = |t: &str| t.ends_with(['\n', '\r']);
    if ends(left) != ends(right) {
        v.push(format!("final line break (only the {} has one)", if ends(left) { "left" } else { "right" }));
    }
    v.join(", ")
}

pub fn compare(left: &[&str], right: &[&str], ignore_trailing: bool, cancel: Option<&AtomicBool>) -> Result<Difference, Stopped> {
    compare_within(left, right, ignore_trailing, cancel, BUDGET)
}

fn runs<'t>(left: &[&'t str], right: &[&'t str], ignore_trailing: bool, cancel: Option<&AtomicBool>, budget: i64) -> Result<Vec<(Op, usize)>, Stopped> {
    let mut ids: HashMap<&'t str, u32> = HashMap::with_capacity(left.len());
    let mut id = |l: &'t str| {
        let n = ids.len() as u32;
        *ids.entry(if ignore_trailing { l.trim_end_matches([' ', '\t']) } else { l }).or_insert(n)
    };
    let a: Vec<u32> = left.iter().map(|l| id(l)).collect();
    let b: Vec<u32> = right.iter().map(|l| id(l)).collect();
    let mut d = Differ { a: &a, b: &b, budget, cancel, out: vec![] };
    d.diff(0..a.len(), 0..b.len())?;
    Ok(d.out)
}

/// As `compare`, with a limit of its own for how long to look.
pub fn compare_within(left: &[&str], right: &[&str], ignore_trailing: bool, cancel: Option<&AtomicBool>, budget: i64) -> Result<Difference, Stopped> {
    let mut out = Difference::default();
    let (mut l, mut r) = (0, 0);
    // Lines taken out and put in between two equal ones are one difference.
    let (mut removed, mut added) = (0, 0);
    let mut runs = runs(left, right, ignore_trailing, cancel, budget)?;
    runs.push((Op::Equal, 0));
    for (op, n) in runs {
        match op {
            Op::Delete => removed += n,
            Op::Insert => added += n,
            Op::Equal => {
                if removed + added > 0 {
                    let kind = if added == 0 { Kind::Removed } else if removed == 0 { Kind::Added } else { Kind::Changed };
                    out.blocks.push(Block { kind, left: l..l + removed, right: r..r + added });
                    out.count += 1;
                    out.removed += removed;
                    out.added += added;
                    l += removed;
                    r += added;
                    (removed, added) = (0, 0);
                }
                if n > 0 {
                    out.blocks.push(Block { kind: Kind::Equal, left: l..l + n, right: r..r + n });
                    l += n;
                    r += n;
                }
            }
        }
    }
    Ok(out)
}

/// The words of two versions of a line that differ, as bytes of each. None when the lines have too little in common
/// for that to tell anything.
pub fn words(left: &str, right: &str) -> Option<(Vec<Range<usize>>, Vec<Range<usize>>)> {
    if left.len() + right.len() > 4000 {
        return None;
    }
    fn parts(s: &str) -> Vec<&str> {
        let kind = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
        let (mut v, mut start, mut last) = (vec![], 0, 3);
        for (i, c) in s.char_indices() {
            let k = kind(c);
            if i > 0 && (k != last || k == 2) {
                v.push(&s[start..i]);
                start = i;
            }
            last = k;
        }
        if start < s.len() {
            v.push(&s[start..]);
        }
        v
    }
    let (a, b) = (parts(left), parts(right));
    let runs = runs(&a, &b, false, None, 200_000).ok()?;
    let (mut l, mut r, mut i, mut j) = (vec![], vec![], 0, 0);
    let (mut x, mut y, mut same) = (0, 0, 0);
    let add = |v: &mut Vec<Range<usize>>, r: Range<usize>| match v.last_mut() {
        Some(p) if p.end == r.start => p.end = r.end,
        _ => v.push(r),
    };
    for (op, n) in runs {
        let size = |p: &[&str]| p.iter().map(|s| s.len()).sum::<usize>();
        if op != Op::Insert {
            let w = size(&a[i..i + n]);
            if op == Op::Delete {
                add(&mut l, x..x + w);
            } else {
                same += a[i..i + n].iter().filter(|s| !s.trim().is_empty()).map(|s| s.len()).sum::<usize>();
            }
            x += w;
            i += n;
        }
        if op != Op::Delete {
            let w = size(&b[j..j + n]);
            if op == Op::Insert {
                add(&mut r, y..y + w);
            }
            y += w;
            j += n;
        }
    }
    let ink = |s: &str| s.chars().filter(|c| !c.is_whitespace()).map(char::len_utf8).sum::<usize>();
    (same * 3 >= ink(left).max(ink(right))).then_some((l, r))
}

/// A row of two panes side by side: a line of each text, or a gap.
pub struct Row {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub kind: Kind,
}

/// The rows, and the first row of every difference. Both panes get as many rows, so equal lines stay level.
pub fn rows(d: &Difference) -> (Vec<Row>, Vec<usize>) {
    let (mut rows, mut starts) = (vec![], vec![]);
    for b in &d.blocks {
        if b.kind != Kind::Equal {
            starts.push(rows.len());
        }
        for k in 0..b.left.len().max(b.right.len()) {
            let at = |r: &Range<usize>| (k < r.len()).then_some(r.start + k);
            rows.push(Row { left: at(&b.left), right: at(&b.right), kind: b.kind });
        }
    }
    (rows, starts)
}

/// The changes that make `before` into `after`, block by block; `a` and `b` are their lines. `None` when a difference is not
/// in the lines (their endings).
pub fn as_edits(before: &str, after: &str, a: &[&str], b: &[&str], blocks: &[Block]) -> Option<Vec<Edit>> {
    let at = |text: &str, line: &str| line.as_ptr() as usize - text.as_ptr() as usize;
    // A block at the end takes the line break before it, because the last line has none.
    let range = |text: &str, lines: &[&str], r: &Range<usize>, tail: bool| {
        let end = |i: usize| at(text, lines[i]) + lines[i].len();
        if tail {
            (if r.start > 0 { end(r.start - 1) } else { 0 })..text.len()
        } else {
            at(text, lines[r.start])..at(text, lines[r.end])
        }
    };
    let mut edits = vec![];
    let mut made = String::with_capacity(after.len());
    let mut from = 0;
    for x in blocks.iter().filter(|x| x.kind != Kind::Equal) {
        let tail = x.left.end == a.len() || x.right.end == b.len();
        let (l, r) = (range(before, a, &x.left, tail), range(after, b, &x.right, tail));
        made += before.get(from..l.start)?;
        made += &after[r.clone()];
        from = l.end;
        edits.push(Edit::new(l.start, l.len(), &after[r]));
    }
    // Only the last line break may differ after the last block.
    let (rest, new) = (&before[from..], after.get(made.len()..)?);
    let same = rest.trim_end_matches(['\r', '\n']).len();
    if rest != new && new.get(..same) == Some(&rest[..same]) {
        edits.push(Edit::new(from + same, rest.len() - same, &new[same..]));
        made += new;
    } else {
        made += rest;
    }
    (made == after).then_some(edits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::Kind as Enc;

    fn cmp<'a>(a: &[&'a str], b: &[&'a str]) -> Difference {
        compare(a, b, false, None).unwrap()
    }
    fn consistent(d: &Difference, a: &[&str], b: &[&str]) -> usize {
        let (mut l, mut r, mut same) = (0, 0, 0);
        for k in &d.blocks {
            assert_eq!((k.left.start, k.right.start), (l, r));
            if k.kind == Kind::Equal {
                assert_eq!(a[k.left.clone()], b[k.right.clone()]);
                same += k.left.len();
            }
            assert!(k.left.len() + k.right.len() > 0);
            (l, r) = (k.left.end, k.right.end);
        }
        assert_eq!((l, r), (a.len(), b.len()));
        same
    }

    #[test]
    fn lines_and_endings() {
        assert!(split_lines("").is_empty());
        assert_eq!(split_lines("a\nb\n"), ["a", "b"]);
        assert_eq!(split_lines("a\r\nb\rc\nd"), ["a", "b", "c", "d"]);
        assert_eq!(split_lines("a\n\nb"), ["a", "", "b"]);
        assert_eq!([line_ending_name("a\r\nb\r\n"), line_ending_name("a\nb\r\n"), line_ending_name("abc"), line_ending_name("\n"), line_ending_name("a\r")], ["CRLF", "Mixed", "None", "LF", "CR"]);
        let (u, bom) = (Format::new(Enc::Utf8, false), Format::new(Enc::Utf8, true));
        assert_eq!(other_differences("a\nb\n", u, "a\nb\n", u), "");
        assert_eq!(other_differences("a\r\nb\r\n", u, "a\nb\n", u), "line endings (CRLF vs LF)");
        assert!(other_differences("a\n", u, "a\n", bom).starts_with("encoding ("));
        assert!(other_differences("a\nb\n", u, "a\nb", u).contains("only the left has one"));
    }

    #[test]
    fn simple_pairs() {
        assert_eq!(cmp(&["a", "b"], &["a", "b"]).count, 0);
        assert!(cmp(&[], &[]).blocks.is_empty());
        let d = cmp(&[], &["a", "b"]);
        assert_eq!((d.count, d.added, d.blocks[0].kind), (1, 2, Kind::Added));
        let d = cmp(&["a", "b", "c"], &["a", "X", "c"]);
        assert_eq!(d.blocks[1], Block { kind: Kind::Changed, left: 1..2, right: 1..2 });
        let d = cmp(&["a", "b"], &["x", "y", "z"]);
        assert_eq!((d.count, d.removed, d.added), (1, 2, 3));
        let d = cmp(&["head", "m1", "m2", "mid", "tail"], &["head", "mid", "m1", "m2", "tail"]);
        assert_eq!(d.count, 2);
        assert_eq!(cmp(&["a  "], &["a"]).count, 1);
        assert_eq!(compare(&["a  ", "b"], &["a", "b\t"], true, None).unwrap().count, 0);
        assert_eq!(compare(&[" a"], &["a"], true, None).unwrap().count, 1);
    }

    #[test]
    fn as_short_as_can_be() {
        let mut seed = 12345u64;
        let mut random = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let letters = ["a", "b", "c", "d", "e", "f", "g"];
        for round in 0..400 {
            let n = 2 + round % 6;
            let mut text = || (0..random(30)).map(|_| letters[random(n) as usize]).collect::<Vec<_>>();
            let (a, b) = (text(), text());
            let mut t = vec![vec![0usize; b.len() + 1]; a.len() + 1];
            for i in 1..=a.len() {
                for j in 1..=b.len() {
                    t[i][j] = if a[i - 1] == b[j - 1] { t[i - 1][j - 1] + 1 } else { t[i - 1][j].max(t[i][j - 1]) };
                }
            }
            assert_eq!(consistent(&cmp(&a, &b), &a, &b), t[a.len()][b.len()], "{a:?} {b:?}");
        }
    }

    #[test]
    fn long_and_hopeless() {
        let a: Vec<String> = (0..100_000).map(|i| format!("line {i}")).collect();
        let mut b = a.clone();
        b[5000] = "changed".into();
        b.remove(70_000);
        b.insert(90_000, "new".into());
        let (a, b): (Vec<&str>, Vec<&str>) = (a.iter().map(|s| s.as_str()).collect(), b.iter().map(|s| s.as_str()).collect());
        let d = cmp(&a, &b);
        assert_eq!((d.count, d.removed, d.added), (3, 2, 2));
        let other: Vec<String> = (0..20_000).map(|i| if i % 2 == 0 { format!("line {}", 99_999 - i) } else { "x".into() }).collect();
        let other: Vec<&str> = other.iter().map(|s| s.as_str()).collect();
        assert_eq!(compare_within(&a, &other, false, None, 100_000).unwrap_err(), Stopped::TooDifferent);
        assert_eq!(compare(&a, &other, false, Some(&AtomicBool::new(true))).unwrap_err(), Stopped::Cancelled);
    }

    #[test]
    fn rows_stay_level_and_words_are_marked() {
        let (rows, starts) = rows(&cmp(&["a", "b", "b2", "c"], &["a", "x", "c", "d"]));
        let got: Vec<_> = rows.iter().map(|r| (r.left, r.right)).collect();
        assert_eq!(got, [(Some(0), Some(0)), (Some(1), Some(1)), (Some(2), None), (Some(3), Some(2)), (None, Some(3))]);
        assert_eq!(starts, [1, 4]);
        assert_eq!(words("let a = 1;", "let b = 1;"), Some((vec![4..5], vec![4..5])));
        assert_eq!(words("Tiếng Việt", "Tiếng Anh"), Some((vec!["Tiếng ".len().."Tiếng Việt".len()], vec!["Tiếng ".len().."Tiếng Anh".len()])));
        assert_eq!(words("alpha", "beta gamma"), None);
    }

    #[test]
    fn edits_make_the_other_text() {
        let texts = ["", "a", "a\n", "a\nb\nc", "a\nb\nc\n", "b\nc\nd\n", "x\na\nc\n\n", "một\nhai\nba", "hai\r\nba", "c\nb\na\n"];
        for x in texts {
            for y in texts {
                let (a, b) = (split_lines(x), split_lines(y));
                let d = compare(&a, &b, false, None).unwrap();
                if let Some(edits) = as_edits(x, y, &a, &b, &d.blocks) {
                    let mut t = x.to_owned();
                    for e in edits.iter().rev() {
                        t.replace_range(e.position..e.position + e.removed, &e.inserted);
                    }
                    assert_eq!(t, y);
                } else {
                    assert!(x.contains('\r') || y.contains('\r'), "{x:?} {y:?}");
                }
            }
        }
    }
}
