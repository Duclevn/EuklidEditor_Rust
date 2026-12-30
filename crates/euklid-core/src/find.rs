//! The one search dialect of the find bar and Find in Files: a regular expression run over each line, a literal query
//! escaped, whole words as `\b(?:…)\b`, and one replacement syntax. A match never spans a line.
use fancy_regex::{Captures, Regex, RegexBuilder, RegexInput};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

#[derive(Clone)]
pub struct Finder {
    regex: Regex,
    /// The same without empty matches, once it is needed.
    filled: Arc<OnceLock<Option<Regex>>>,
    query: String,
    case_sensitive: bool,
    is_regex: bool,
    /// A match in a line is also a match in a text of several lines.
    anywhere: bool,
}

/// All that one command may insert.
pub const MAX_REPLACEMENT: usize = 16 * 1024 * 1024;

impl Finder {
    /// Whether another one looks for the same.
    pub fn is(&self, other: &Finder) -> bool {
        self.query == other.query && self.case_sensitive == other.case_sensitive
    }
    pub fn new(query: &str, o: Options) -> Result<Self, String> {
        if query.is_empty() {
            return Err(String::new());
        }
        let wrong = |e: &str| format!("The regular expression is not valid: {}.", e.trim_end_matches('.'));
        let mut p = if o.regex { crate::pcre::translate(query, !o.case_sensitive).map_err(|e| wrong(&e))? } else { fancy_regex::escape(query).into_owned() };
        if o.whole_word {
            p = format!(r"\b(?:{p})\b");
        }
        let regex = build(&p, o.case_sensitive, false).map_err(|e| {
            // The first line says what is wrong; the drawing under it needs a fixed-pitch font.
            let text = e.to_string();
            wrong(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().trim_start_matches("error: "))
        })?;
        // `[^` is no anchor. Look-around may ask for the edge of a line in ways a whole text has not.
        let anywhere = !o.regex || {
            let q = query.replace("[^", "[");
            !["^", "$", "(?", "(*", r"\A", r"\z", r"\Z", r"\G", r"\K"].iter().any(|a| q.contains(a))
        };
        Ok(Self { regex, filled: Arc::default(), query: p, case_sensitive: o.case_sensitive, is_regex: o.regex, anywhere })
    }

    /// Goes through a line as QRegularExpression did: behind an empty match, one that is not empty is looked for at
    /// the same place, and only then the next letter on. (`a*` finds two places in `aab` up to the `b`.)
    /// An expression that takes too long finds nothing more in this line.
    fn walk<'t, M>(&self, line: &'t str, find: impl Fn(&Regex, RegexInput<'t, str>) -> Option<(Range<usize>, M)>, mut visit: impl FnMut(Range<usize>, M) -> bool) -> bool {
        // Should the engine fail over an expression, its line has no more matches; the window goes on.
        let find = |r: &Regex, i: RegexInput<'t, str>| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| find(r, i))).ok().flatten();
        let mut at = 0;
        let mut after_empty = false;
        while at <= line.len() {
            let input = RegexInput::new(line).from_pos(at);
            let mut found = None;
            if after_empty {
                let filled = self.filled.get_or_init(|| build(&self.query, self.case_sensitive, true).ok());
                found = filled.as_ref().and_then(|r| find(r, input.anchored(true)));
                if found.is_none() {
                    let Some(c) = line[at..].chars().next() else { return true };
                    at += c.len_utf8();
                }
            }
            let Some((r, m)) = found.or_else(|| find(&self.regex, RegexInput::new(line).from_pos(at))) else { return true };
            if !visit(r.clone(), m) {
                return false;
            }
            after_empty = r.is_empty();
            at = r.end.max(at);
        }
        true
    }
    /// Every match in a line without its line break; empty ones too (`^`). False from `visit` stops.
    pub fn each<'t>(&self, line: &'t str, mut visit: impl FnMut(Range<usize>, &Captures<'t, str>) -> bool) -> bool {
        self.walk(line, |r, i| r.captures_input(i).ok().flatten().map(|c| (c.get(0).unwrap().range(), c)), |r, c| visit(r, &c))
    }
    pub fn ranges(&self, line: &str) -> Vec<Range<usize>> {
        let mut out = vec![];
        self.walk(line, |r, i| r.find_input(i).ok().flatten().map(|m| (m.range(), ())), |r, ()| {
            out.push(r);
            true
        });
        out
    }
    /// Every place in a text of several lines where a match in one of them can be: fast, and some may be none.
    /// `None` when only looking at each line tells. `visit` gives where to go on.
    pub fn candidates(&self, text: &str, mut visit: impl FnMut(Range<usize>) -> Option<usize>) -> Option<()> {
        if !self.anywhere {
            return None;
        }
        let mut at = 0;
        while at <= text.len() {
            // One that takes too long here may not in its line.
            let Some(m) = self.regex.find_from_pos(text, at).ok()? else { break };
            match visit(m.start()..m.end()) {
                Some(next) => at = next.max(m.start()),
                None => break,
            }
        }
        Some(())
    }
    pub fn is_match(&self, line: &str) -> bool {
        self.regex.is_match(line).unwrap_or(false)
    }

    /// The text for one match: `$1`, `${1}`, `\1`, `\n` and the like in regular expressions, else as typed.
    /// `None` when it would insert more than `budget`, which it uses up.
    pub fn expand(&self, replacement: &str, c: &Captures<str>, keep_case: bool, budget: &mut usize) -> Option<String> {
        let mut t = if self.is_regex { groups(replacement, c, *budget)? } else { replacement.to_owned() };
        if keep_case {
            t = preserve_case(&c[0], &t);
        }
        *budget = budget.checked_sub(t.len())?;
        Some(t)
    }
}

fn build(p: &str, case_sensitive: bool, filled: bool) -> fancy_regex::Result<Regex> {
    RegexBuilder::new(p).case_insensitive(!case_sensitive).backtrack_limit(1_000_000).max_prog_size(200_000).find_not_empty(filled).build()
}

fn groups(r: &str, c: &Captures<str>, limit: usize) -> Option<String> {
    let most = c.len() - 1;
    let group = |n: usize| c.get(n).map_or("", |m| m.as_str());
    let b = r.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < r.len() {
        if out.len() > limit {
            return None;
        }
        match (b[i], b.get(i + 1)) {
            (b'$', Some(&n)) => {
                let braced = n == b'{';
                let from = i + 1 + braced as usize;
                let digits = b[from..].iter().take_while(|d| d.is_ascii_digit()).count();
                if braced {
                    if let Some(g) = r[from..from + digits].parse().ok().filter(|&g| g <= most && b.get(from + digits) == Some(&b'}')) {
                        out += group(g);
                        i = from + digits + 1;
                        continue;
                    }
                } else if let Some((len, g)) = (1..=digits).rev().find_map(|l| r[from..from + l].parse().ok().filter(|&g| g <= most).map(|g| (l, g))) {
                    // $10 is group 10 only when there are ten.
                    out += group(g);
                    i = from + len;
                    continue;
                }
            }
            (b'\\', Some(&n)) => {
                let special = match n {
                    b'0'..=b'9' => {
                        out += group((n - b'0') as usize);
                        i += 2;
                        continue;
                    }
                    b'a' => '\x07',
                    b'b' => '\x08',
                    b'f' => '\x0c',
                    b'n' => '\n',
                    b'r' => '\r',
                    b't' => '\t',
                    b'v' => '\x0b',
                    b'\\' => '\\',
                    _ => '\0',
                };
                if special != '\0' {
                    out.push(special);
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }
        let ch = r[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out.len() <= limit).then_some(out)
}

/// The replacement takes the case of what it replaces: `MERGE` → `COMBINE`, `Merge` → `Combine`.
pub fn preserve_case(matched: &str, replacement: &str) -> String {
    let letters: Vec<char> = matched.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        replacement.into()
    } else if letters.iter().all(|c| c.is_uppercase()) {
        replacement.to_uppercase()
    } else if letters.iter().all(|c| c.is_lowercase()) {
        replacement.to_lowercase()
    } else if letters[0].is_uppercase() && letters[1..].iter().all(|c| c.is_lowercase()) {
        let mut done = false;
        replacement
            .chars()
            .flat_map(|c| {
                let up = !done && c.is_alphabetic();
                done |= up;
                if up { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }
            })
            .collect()
    } else {
        replacement.into()
    }
}

/// Whether two of the texts are the same word in another case.
pub fn differs_only_in_case<'a>(texts: impl IntoIterator<Item = &'a str>) -> bool {
    let mut first = std::collections::HashMap::new();
    texts.into_iter().any(|t| *first.entry(t.to_lowercase()).or_insert(t) != t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(q: &str, o: Options, line: &str) -> Vec<Range<usize>> {
        Finder::new(q, o).unwrap().ranges(line)
    }
    fn replace(q: &str, with: &str, line: &str, keep: bool) -> String {
        let f = Finder::new(q, Options { regex: true, ..Default::default() }).unwrap();
        let (mut out, mut at, mut budget) = (String::new(), 0, 1000);
        f.each(line, |r, c| {
            out += &line[at..r.start];
            out += &f.expand(with, c, keep, &mut budget).unwrap();
            at = r.end;
            true
        });
        out + &line[at..]
    }

    #[test]
    fn dialect() {
        let o = Options::default();
        assert_eq!(all("a.b", o, "axb A.B a.b"), [4..7, 8..11]);
        assert_eq!(all("ĐÂY", o, "ở đây"), ["ở ".len().."ở đây".len()]);
        assert_eq!(all("cat", Options { whole_word: true, ..o }, "cat concat Cat"), [0..3, 11..14]);
        assert_eq!(all("Cat", Options { case_sensitive: true, ..o }, "cat Cat"), [4..7]);
        assert_eq!(all(r"(?<=\d)x|^", Options { regex: true, ..o }, "1x x"), [0..0, 1..2]);
        assert!(Finder::new("(", Options { regex: true, ..o }).err().unwrap().starts_with("The regular expression is not valid"));
        assert!(Finder::new("", o).is_err());
    }

    #[test]
    fn replacements() {
        assert_eq!(replace(r"(\w+) (\w+)", "$2 ${1}!$3 $10", "one two", false), "two one!$3 one0");
        assert_eq!(replace(",", r"\n\t\\\q\0", "a,b", false), "a\n\t\\\\q,b");
        assert_eq!(replace("merge", "combine it", "MERGE Merge merge mErge", true), "COMBINE IT Combine it combine it combine it");
        let f = Finder::new("a", Options::default()).unwrap();
        let mut budget = 3;
        f.each("aa", |r, c| {
            assert_eq!(f.expand("$1", c, false, &mut budget).as_deref(), (r.start == 0).then_some("$1"));
            true
        });
        assert!(differs_only_in_case(["Merge", "x", "merge"]) && !differs_only_in_case(["a", "a", "b"]));
    }
}
