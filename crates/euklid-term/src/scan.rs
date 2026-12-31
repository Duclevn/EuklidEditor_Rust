//! Reads along with the emulator for what it does not tell us: the shell's directory, command
//! marks, progress, and whether the console host wants whole key events.

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Found {
    /// OSC 7: a file URL.
    DirectoryUrl(String),
    /// OSC 9;9: a path, as Windows Terminal's prompts write it.
    Directory(String),
    /// OSC 9;4: state and per cent.
    Progress(u8, u8),
    /// OSC 133;A or 633;A
    PromptStart,
    /// ...;B: the command line starts here.
    CommandLine,
    /// ...;C: the command runs.
    CommandRuns,
    /// ...;D with the exit code when the shell gave one.
    CommandEnd(Option<i32>),
    /// CSI ? 9001 h / l
    Win32Input(bool),
    /// CSI 2 J, or with the scrollback CSI 3 J
    Cleared(bool),
}

#[derive(Default)]
enum At {
    #[default]
    Ground,
    Escape,
    Csi,
    Osc,
    OscEscape,
    /// DCS, APC, PM, SOS: skipped to their end.
    Text,
    TextEscape,
}

/// A state machine over the output, fed in pieces of any size.
#[derive(Default)]
pub struct Scanner {
    at: At,
    held: Vec<u8>,
}

const LONGEST: usize = 4096;

impl Scanner {
    /// Reports what is found and where: the offset just after the sequence.
    pub fn feed(&mut self, bytes: &[u8], mut found: impl FnMut(usize, Found)) {
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            match self.at {
                At::Ground => {
                    // Straight to the next escape.
                    match bytes[i..].iter().position(|&b| b == 0x1b) {
                        Some(p) => {
                            i += p;
                            self.at = At::Escape;
                        }
                        None => return,
                    }
                }
                At::Escape => {
                    self.held.clear();
                    self.at = match b {
                        b'[' => At::Csi,
                        b']' => At::Osc,
                        b'P' | b'_' | b'^' | b'X' => At::Text,
                        0x1b => At::Escape,
                        _ => At::Ground,
                    };
                }
                At::Csi => {
                    if (0x40..=0x7e).contains(&b) {
                        if matches!(b, b'h' | b'l') && self.held.first() == Some(&b'?') && self.held[1..].split(|&c| c == b';').any(|p| p == b"9001") {
                            found(i + 1, Found::Win32Input(b == b'h'));
                        }
                        if b == b'J' && matches!(self.held.as_slice(), b"2" | b"3") {
                            found(i + 1, Found::Cleared(self.held == b"3"));
                        }
                        self.at = At::Ground;
                    } else if b == 0x1b {
                        self.at = At::Escape;
                    } else if self.held.len() < 64 {
                        self.held.push(b);
                    }
                }
                At::Osc => match b {
                    0x07 => {
                        self.osc(i + 1, &mut found);
                        self.at = At::Ground;
                    }
                    0x1b => self.at = At::OscEscape,
                    _ => {
                        if self.held.len() < LONGEST {
                            self.held.push(b);
                        }
                    }
                },
                At::OscEscape => {
                    self.at = At::Ground;
                    if b == b'\\' {
                        self.osc(i + 1, &mut found);
                    } else if b == b'[' {
                        self.held.clear();
                        self.at = At::Csi;
                    } else if b == b']' {
                        self.held.clear();
                        self.at = At::Osc;
                    }
                }
                At::Text => match b {
                    0x1b => self.at = At::TextEscape,
                    0x07 | 0x18 | 0x1a => self.at = At::Ground,
                    _ => {}
                },
                At::TextEscape => self.at = if b == b'\\' { At::Ground } else { At::Text },
            }
            i += 1;
        }
    }

    fn osc(&mut self, at: usize, found: &mut impl FnMut(usize, Found)) {
        if self.held.len() >= LONGEST {
            return;
        }
        let text = String::from_utf8_lossy(&self.held);
        let (code, rest) = text.split_once(';').unwrap_or((&text, ""));
        let f = match code {
            "7" => Found::DirectoryUrl(rest.into()),
            "9" => {
                if let Some(p) = rest.strip_prefix("9;") {
                    Found::Directory(p.trim_matches('"').into())
                } else if let Some(p) = rest.strip_prefix("4").filter(|p| p.is_empty() || p.starts_with(';')) {
                    // As 1.1.1 reads them: nothing is 0, and what is no number is no state.
                    let mut n = p.split(';').skip(1).map(|x| if x.trim().is_empty() { 0.0 } else { x.trim().parse::<f32>().unwrap_or(f32::NAN) });
                    let state = n.next().unwrap_or(0.0);
                    if ![0.0, 1.0, 2.0, 3.0, 4.0].contains(&state) {
                        return;
                    }
                    let percent = n.next().filter(|v| v.is_finite()).unwrap_or(0.0);
                    Found::Progress(state as u8, percent.round().clamp(0.0, 100.0) as u8)
                } else {
                    return;
                }
            }
            "133" | "633" => match rest.as_bytes().first() {
                Some(b'A') => Found::PromptStart,
                Some(b'B') => Found::CommandLine,
                Some(b'C') => Found::CommandRuns,
                Some(b'D') => Found::CommandEnd(rest.get(2..).and_then(|n| n.split(';').next()?.parse().ok())),
                _ => return,
            },
            _ => return,
        };
        found(at, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(pieces: &[&[u8]]) -> Vec<(usize, Found)> {
        let mut s = Scanner::default();
        let mut v = vec![];
        for p in pieces {
            s.feed(p, |i, f| v.push((i, f)));
        }
        v
    }

    #[test]
    fn finds_sequences_in_any_pieces() {
        let text = b"a\x1b]133;D;3\x07\x1b]133;A\x1b\\$ \x1b]133;B\x07\x1b]9;9;\"C:\\x\"\x1b\\\x1b[?25;9001h\x1b]9;4;1;40\x07\x1bPq\x1b]7;no\x1b\\z";
        let want = vec![
            Found::CommandEnd(Some(3)),
            Found::PromptStart,
            Found::CommandLine,
            Found::Directory("C:\\x".into()),
            Found::Win32Input(true),
            Found::Progress(1, 40),
        ];
        let got: Vec<_> = scan(&[text]).into_iter().map(|x| x.1).collect();
        assert_eq!(got, want);
        let one: Vec<&[u8]> = text.chunks(1).collect();
        assert_eq!(scan(&one).into_iter().map(|x| x.1).collect::<Vec<_>>(), want);
        assert_eq!(scan(&[b"ab\x1b]133;A\x07cd"])[0].0, 10);
        let progress = |s: &str| scan(&[format!("\x1b]9;{s}\x07").as_bytes()]).pop().map(|x| x.1);
        for (said, state, percent) in [("4", 0, 0), ("4;0", 0, 0), ("4;", 0, 0), ("4;1;250", 1, 100), ("4;1;-5", 1, 0), ("4;1;42.6", 1, 43), ("4;2;x", 2, 0), ("4;3", 3, 0), ("4;4;9;8", 4, 9)] {
            assert_eq!(progress(said), Some(Found::Progress(state, percent)), "{said}");
        }
        for said in ["4;5;1", "4;x", "4;-1", "4;1.5", "4;x;5", "42;1", "4x"] {
            assert_eq!(progress(said), None, "{said}");
        }
    }
}
