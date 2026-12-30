//! Guesses how a file is indented from its first lines.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guess {
    /// False when the lines say nothing reliable.
    pub confident: bool,
    pub tabs: bool,
    /// Spaces per level (2, 3, 4 or 8); 0 for tabs.
    pub width: usize,
    pub indented_lines: usize,
}

const MAX_LINES: usize = 4000;
const MAX_BYTES: usize = 512 * 1024;

pub fn guess(text: &[u8]) -> Guess {
    let text = &text[..text.len().min(MAX_BYTES)];
    let (mut tab_lines, mut space_lines, mut previous, mut lines) = (0, 0, 0usize, 0);
    let mut steps = [0usize; 9];
    for line in text.split(|&b| b == b'\n' || b == b'\r') {
        if lines >= MAX_LINES {
            break;
        }
        let spaces = line.iter().take_while(|&&b| b == b' ').count();
        if line[spaces..].iter().all(|&b| b == b' ' || b == b'\t') {
            continue;
        }
        lines += 1;
        if spaces == 0 && line[0] == b'\t' {
            tab_lines += 1;
            previous = 0;
        } else {
            if spaces >= 2 {
                space_lines += 1;
            }
            let step = spaces.abs_diff(previous);
            if (2..=8).contains(&step) && spaces >= 2 {
                steps[step] += 1;
            }
            previous = spaces;
        }
    }
    let mut r = Guess { indented_lines: tab_lines + space_lines, ..Default::default() };
    if tab_lines >= 3 && tab_lines > space_lines {
        r.confident = true;
        r.tabs = true;
        return r;
    }
    if space_lines < 3 {
        return r;
    }
    // The most voted step; a tie goes to 4, then 2, 8, 3.
    let best = [4, 2, 8, 3].iter().map(|&s| steps[s]).max().unwrap_or(0);
    if best > 0 {
        r.confident = true;
        r.width = *[4, 2, 8, 3].iter().find(|&&s| steps[s] == best).unwrap();
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses() {
        let g = |s: &str| guess(s.as_bytes());
        assert_eq!(g("a\n  b\n    c\n  d\n").width, 2);
        assert_eq!(g("a\n    b\n        c\n    d\n").width, 4);
        assert!(g("a\n\tb\n\tc\n\td\n").tabs);
        assert!(!g("a\n  b\n").confident);
        assert!(!g("").confident);
        assert_eq!(g("a\r\n   b\r\n      c\r\n   d\r\n").width, 3);
        assert!(!g("x\n   \n\t\n  \n").confident);
    }
}
