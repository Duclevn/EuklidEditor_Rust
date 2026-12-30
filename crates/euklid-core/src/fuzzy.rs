//! Matching of a few letters against names, for Go to File and the command palette. Starts of words and of folders,
//! humps and letters in a row score best: `mwin` puts `MainWindow.cpp` above `maintain`.

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Match {
    pub score: i32,
    /// The matched letters, counted in characters.
    pub positions: Vec<usize>,
}

fn fold(c: char) -> char {
    if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) }
}

fn bonus(text: &[char], i: usize) -> i32 {
    if i == 0 {
        return 10;
    }
    let (p, c) = (text[i - 1], text[i]);
    if p == '/' || p == '\\' {
        9
    } else if " _-.:(".contains(p) {
        8
    } else if p.is_lowercase() && c.is_uppercase() {
        7
    } else if !p.is_alphanumeric() && c.is_alphanumeric() {
        6
    } else {
        0
    }
}

pub fn find(pattern: &str, text: &str) -> Option<Match> {
    if pattern.is_empty() {
        return Some(Match::default());
    }
    // Most names are ruled out in one pass.
    let mut rest = pattern.chars().map(fold).peekable();
    for c in text.chars() {
        if rest.peek() == Some(&fold(c)) {
            rest.next();
        }
    }
    if rest.peek().is_some() {
        return None;
    }
    let p: Vec<char> = pattern.chars().map(fold).collect();
    let t: Vec<char> = text.chars().collect();
    let (m, n) = (p.len(), t.len());
    if m > 64 || n > 1024 {
        return None;
    }
    let folded: Vec<char> = t.iter().map(|&c| fold(c)).collect();
    const NONE: i32 = i32::MIN / 4;
    let (mut best, mut from) = (vec![NONE; m * n], vec![usize::MAX; m * n]);
    for i in 0..m {
        let (mut running, mut at) = (NONE, usize::MAX);
        for j in i..n {
            if i > 0 && j > 0 {
                let before = best[(i - 1) * n + j - 1];
                if before != NONE && before > running {
                    (running, at) = (before, j - 1);
                }
                if running != NONE {
                    running -= 1;
                }
            }
            if folded[j] != p[i] {
                continue;
            }
            let b = bonus(&t, j);
            if i == 0 {
                best[j] = 16 + b * 2 - j.min(20) as i32;
                continue;
            }
            let (mut score, mut origin) = if running != NONE { (running + 16 + b, at) } else { (NONE, usize::MAX) };
            let row = best[(i - 1) * n + j - 1];
            if row != NONE && row + 16 + 12 + b >= score {
                (score, origin) = (row + 16 + 12 + b, j - 1);
            }
            best[i * n + j] = score;
            from[i * n + j] = origin;
        }
    }
    let last = &best[(m - 1) * n..];
    let (mut j, &score) = last.iter().enumerate().rev().max_by_key(|&(_, s)| s)?;
    if score == NONE {
        return None;
    }
    let mut positions = vec![0; m];
    for i in (0..m).rev() {
        positions[i] = j;
        if i > 0 {
            j = from[i * n + j];
        }
    }
    Some(Match { score: score - (n - m).min(40) as i32 / 4, positions })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_like_a_person() {
        let s = |p: &str, t: &str| find(p, t).map(|m| m.score);
        assert!(s("mwin", "MainWindow.cpp") > s("mwin", "maintain window"));
        assert!(s("read", "docs/README.md") > s("read", "src/thread.rs"));
        assert!(s("ab", "ab") > s("ab", "a-long-b"));
        assert_eq!(find("mw", "MainWindow").unwrap().positions, [0, 4]);
        assert_eq!(find("đề", "Tiêu Đề").unwrap().positions, [5, 6]);
        assert_eq!(find("xyz", "xy"), None);
        assert_eq!(find("", "a"), Some(Match::default()));
    }
}
