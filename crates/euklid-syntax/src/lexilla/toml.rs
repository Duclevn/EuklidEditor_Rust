//! TOML. The original takes its files for properties and colours sections, keys, `=` and comments; here those have the same
//! colours, and strings, numbers and the like have theirs too, also over lines.

use super::*;
use crate::Class as K;

fn blanks(l: &[u8]) -> usize {
    l.iter().take_while(|c| blank(**c)).count()
}

pub(crate) fn line(_: &Lexer, from: State, c: &mut Cx) -> State {
    let l = c.line;
    let mut i = 0;
    if from.mode == 1 {
        // A string over lines.
        match l.windows(3).position(|w| w == [from.flag; 3]) {
            Some(p) => {
                i = p + 3;
                c.colour(0, i, K::String);
            }
            None => {
                c.colour(0, l.len(), K::String);
                return from;
            }
        }
    }
    // How many arrays and tables are open. `inner_mode`: the line has its key already.
    let mut depth = from.n;
    if from.mode == 0 && depth == 0 {
        i = blanks(l);
        if l.get(i) == Some(&b'[') {
            let end = l.iter().rposition(|&b| b == b']').map_or(l.len(), |p| p + 1);
            c.colour(i, end, K::Heading);
            c.net = 1;
            i = end + blanks(&l[end..]);
            if l.get(i) == Some(&b'#') {
                c.colour(i, l.len(), K::Comment);
            }
            return from;
        }
        // The key: quotes may hide a `=`.
        let mut quote = 0;
        let sep = l[i..].iter().position(|&b| {
            if quote != 0 {
                quote = if b == quote { 0 } else { quote };
            } else if matches!(b, b'"' | b'\'') {
                quote = b;
            } else {
                return b == b'=' || b == b'#';
            }
            false
        });
        if let Some(p) = sep.filter(|p| l[i + p] == b'=') {
            let end = l[..i + p].iter().rposition(|c| !blank(*c)).map_or(i, |p| p + 1);
            c.colour(i, end, K::Property);
            c.colour(i + p, i + p + 1, K::Operator);
            i += p + 1;
        }
    }
    while i < l.len() {
        let start = i;
        let ch = l[i];
        i += 1;
        let class = match ch {
            b'#' => {
                i = l.len();
                K::Comment
            }
            b'"' | b'\'' if l[start..].starts_with(&[ch; 3]) => {
                i = match l[start + 3..].windows(3).position(|w| w == [ch; 3]) {
                    Some(p) => start + 3 + p + 3,
                    None => {
                        c.colour(start, l.len(), K::String);
                        return State { mode: 1, flag: ch, n: depth, ..Default::default() };
                    }
                };
                K::String
            }
            b'"' | b'\'' => {
                while i < l.len() && l[i] != ch {
                    i += if ch == b'"' && l[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(l.len());
                K::String
            }
            b'[' | b'{' | b']' | b'}' | b',' | b'=' => {
                match ch {
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                K::Operator
            }
            b' ' | b'\t' => continue,
            _ => {
                while i < l.len() && (alnum(l[i]) || l[i] >= 0x80 || b"_-.:+".contains(&l[i])) {
                    i += 1;
                }
                let w = &l[start..i];
                if w == b"true" || w == b"false" {
                    K::Boolean
                } else if l.get(i + blanks(&l[i..])) == Some(&b'=') {
                    K::Property
                } else if digit(ch) || (matches!(ch, b'-' | b'+') && w.len() > 1) {
                    K::Number
                } else {
                    continue;
                }
            }
        };
        c.colour(start, i, class);
    }
    State { n: depth, ..Default::default() }
}
