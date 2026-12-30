//! File patterns of Find in Files: `*.md`, `src/**`, `{a,b}.txt`.
use regex::{Regex, RegexBuilder};

const MAX_PATTERNS: usize = 50;
const MAX_LENGTH: usize = 500;

#[derive(Clone, Default, Debug)]
pub struct Globs {
    list: Vec<(Regex, Vec<String>)>,
}

fn split(list: &str) -> Vec<String> {
    let (mut out, mut now, mut depth) = (vec![], String::new(), 0);
    for c in list.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            out.push(std::mem::take(&mut now));
        } else {
            now.push(c);
        }
    }
    out.push(now);
    out.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

fn balanced(p: &str) -> bool {
    let mut depth = 0;
    for c in p.chars() {
        depth += match c {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

fn to_regex(raw: &str) -> String {
    let p = raw.trim().replace('\\', "/");
    let mut p = p.as_str();
    while let Some(r) = p.strip_prefix("./") {
        p = r;
    }
    let name = !p.contains('/');
    if !name {
        p = p.trim_matches('/');
    }
    let braces = balanced(p);
    let c: Vec<char> = p.chars().collect();
    let (mut body, mut depth, mut i) = (String::new(), 0, 0);
    while i < c.len() {
        match c[i] {
            '*' if c.get(i + 1) == Some(&'*') => {
                let start = i == 0 || c[i - 1] == '/';
                if start && c.get(i + 2) == Some(&'/') {
                    body += "(?:[^/]*/)*";
                    i += 2;
                } else {
                    body += ".*";
                    i += 1;
                }
            }
            '*' => body += "[^/]*",
            '?' => body += "[^/]",
            '{' if braces => {
                body += "(?:";
                depth += 1;
            }
            '}' if braces && depth > 0 => {
                body.push(')');
                depth -= 1;
            }
            ',' if braces && depth > 0 => body.push('|'),
            x => body += &regex::escape(&x.to_string()),
        }
        i += 1;
    }
    // A name matches one whole folder or file name anywhere on the path; a path matches from
    // the root. Both cover everything below a folder.
    if name { format!("^(?:.*/)?{body}(?:/.*)?$") } else { format!("^{body}(?:/.*)?$") }
}

impl Globs {
    pub fn parse(list: &str) -> Result<Self, String> {
        let patterns = split(list);
        if patterns.len() > MAX_PATTERNS {
            return Err(format!("Use at most {MAX_PATTERNS} file patterns."));
        }
        let mut out = vec![];
        for p in patterns {
            if p.chars().count() > MAX_LENGTH {
                return Err(format!("A file pattern can be at most {MAX_LENGTH} characters."));
            }
            let r = RegexBuilder::new(&to_regex(&p)).case_insensitive(cfg!(windows)).build().map_err(|_| format!("The file pattern \"{p}\" is not valid."))?;
            out.push((r, p.replace('\\', "/").split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect()));
        }
        Ok(Self { list: out })
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// `path` is relative to the folder, with `/`.
    pub fn matches(&self, path: &str) -> bool {
        self.list.iter().any(|(r, _)| r.is_match(path))
    }
    /// Whether a pattern names this folder itself.
    pub fn names(&self, folder: &str) -> bool {
        self.list.iter().any(|(_, p)| p.iter().any(|x| if cfg!(windows) { x.eq_ignore_ascii_case(folder) } else { x == folder }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let g = Globs::parse("*.md, src/**, {a,b}.txt").unwrap();
        for p in ["x.md", "docs/x.md", "src/a/b.rs", "k/a.txt"] {
            assert!(g.matches(p), "{p}");
        }
        for p in ["x.mdx", "lib/src/a.rs", "c.txt"] {
            assert!(!g.matches(p), "{p}");
        }
        let g = Globs::parse("docs").unwrap();
        assert!(g.matches("docs/a/b") && g.matches("x/docs/c") && !g.matches("mydocs/a"));
        assert!(Globs::parse("**/build/*.log").unwrap().matches("build/a.log"));
        assert!(Globs::parse("src/target/*.rs").unwrap().names("target"));
        assert!(Globs::parse("a{b").unwrap().matches("a{b"));
        assert!(Globs::parse(&"a,".repeat(60)).is_err());
    }
}
