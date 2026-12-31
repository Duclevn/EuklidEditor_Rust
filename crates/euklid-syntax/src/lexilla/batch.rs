//! From LexBatch.cxx.

use super::*;

fn is_operator(c: u8) -> bool {
    b"=+><|?*&()".contains(&c)
}
fn is_separator(c: u8) -> bool {
    b"\\.;\"'/".contains(&c)
}
fn ends_word(c: u8) -> bool {
    is_operator(c) || is_separator(c) || c == b'%' || c == b'!'
}
fn escaped(l: &[u8], p: usize) -> bool {
    l[..p.min(l.len())].iter().rev().take_while(|&&b| b == b'^').count() % 2 == 1
}
fn quoted(l: &[u8], end: usize) -> bool {
    let l = &l[..end.min(l.len())];
    b"\"'".iter().any(|q| l.iter().enumerate().filter(|(i, b)| *b == q && !escaped(l, *i)).count() % 2 == 1)
}

/// `flag`: 1 when the words of commands no longer count, 2 when `set` still waits for its `=`.
pub(crate) fn line(lx: &Lexer, from: State, c: &mut Cx) -> State {
    let low = lowered(c.line);
    let l = &low[..];
    let get = |i: usize| l.get(i).copied().unwrap_or(if i == l.len() { b'\n' } else { 0 });
    let over_space = |mut i: usize| {
        while i < l.len() && space(l[i]) {
            i += 1;
        }
        i
    };
    let over_word = |mut i: usize| {
        while i < l.len() && !space(l[i]) {
            i += 1;
        }
        i
    };
    let mut commands = from.flag & 1 == 0;
    let mut waits = from.flag & 2 != 0;
    let mut at = over_space(0);
    let mut command = at;
    let mut done = false;
    if get(at) == b':' {
        if get(at + 1) == b':' {
            c.rest(1);
        } else {
            let from = l.iter().enumerate().skip(at + 1).find(|(_, b)| !blank(**b)).map_or(0, |p| p.0);
            let end = l.iter().enumerate().skip(from).find(|(_, b)| b"\t &+:<>|".contains(b)).map_or(l.len(), |p| p.0);
            c.to(end, 3);
            c.rest(8);
        }
        done = true;
    } else if get(at).is_ascii_alphabetic() && get(at + 1) == b':' && (space(get(at + 2)) || (get(at + 2) == b'\\' && space(get(at + 3)))) {
        c.rest(2);
        done = true;
    }
    if get(at) == b'@' {
        c.to(at, 0);
        c.to(at + 1, 4);
        at += 1;
    }
    at = over_space(at);
    while at < l.len() && !done {
        c.to(at, 0);
        let start = at;
        at = over_word(at);
        let word = &l[start..at];
        let first = word[0];
        let w = |i: usize| word.get(i).copied().unwrap_or(0);
        if commands && (word == b"rem" || word.starts_with(b"::")) && (at == word.len() || !quoted(l, start)) {
            c.to(start, 0);
            c.rest(1);
            break;
        }
        if is_separator(first) {
            at = start + 1;
            let mut style = 0;
            if command == start && matches!(first, b':' | b'\\' | b'.') {
                style = 5;
                command = at;
            }
            c.to(at, style);
        } else if commands && lx.words.has(1, word) {
            match word {
                b"echo" | b"goto" | b"prompt" => commands = false,
                b"set" => {
                    commands = false;
                    waits = true;
                }
                b"errorlevel" | b"exist" => command = over_space(over_word(over_space(at))),
                b"call" | b"do" | b"loadhigh" | b"lh" => {
                    command = over_space(at);
                    if get(command) == b':' && word == b"call" {
                        commands = false;
                    }
                }
                _ => {}
            }
            c.to(at, 2);
        } else if commands && !is_operator(first) && first != b'%' && first != b'!' {
            // "echo." and "cd..": a word of a command with something stuck to it.
            let stuck = (2..word.len().min(7)).find(|&n| {
                let k = &word[..n];
                lx.words.has(1, k) && (is_operator(word[n]) || is_separator(word[n]) || (word[n] == b':' && matches!(k, b"call" | b"echo" | b"goto")))
            });
            if let Some(n) = stuck {
                if &word[..n] == b"echo" {
                    commands = false;
                }
                at = start + n;
                c.to(at, 2);
            } else {
                let n = word.iter().position(|&b| ends_word(b)).unwrap_or(word.len());
                let mut style = 0;
                if command == start {
                    command = start + n;
                    if word == b"choice" {
                        commands = false;
                    }
                    if word == b"start" {
                        command = over_space(command);
                        if get(command) == b'/' {
                            command = over_space(over_word(command));
                        }
                    }
                    style = 5;
                }
                at = start + n;
                c.to(at, style);
            }
        } else if first == b'%' {
            c.to(start, 0);
            let mut n = 1;
            while n < word.len() && word[n] != b'%' {
                n += 1;
            }
            let mut take = |c: &mut Cx, n: usize, style: u8| {
                if command == start {
                    command = start + n;
                }
                c.to(start + n, style);
                at = start + n;
            };
            if (digit(w(1)) || w(1) == b'*') && w(n) != b'%' {
                take(c, 2, 6);
            } else if w(1) == b'~' && word.len() > 1 || (word.len() > 2 && w(1) == b'%' && w(2) == b'~') {
                if command == start {
                    command = start + n;
                }
                let mut style = 0;
                if w(1) == b'~' {
                    if let Some(p) = (2..word.len()).find(|&p| digit(word[p])) {
                        n = p + 1;
                        style = 6;
                    }
                } else {
                    n = 3;
                    while n < word.len() && !ends_word(word[n]) || w(n) == b'!' {
                        n += 1;
                    }
                    style = if n > 3 { 6 } else { 0 };
                }
                c.to(start + n, style);
                at = start + n;
            } else if w(1) != b'%' && w(n) == b'%' {
                take(c, n + 1, 6);
            } else if word.len() > 2 && w(1) == b'%' && w(2) != b'%' && !is_operator(w(2)) && !is_separator(w(2)) {
                take(c, 3, 6);
            } else if word.len() > 1 && w(1) == b'%' {
                at = start + 2;
                c.to(at, 0);
            }
        } else if first == b'!' {
            c.to(start, 0);
            if let Some(p) = word[1..].iter().position(|&b| b == b'!') {
                at = start + p + 2;
                if command == start {
                    command = at;
                }
                c.to(at, 6);
            }
        } else if is_operator(first) {
            c.to(start, 0);
            if first == b'=' && w(1) == b'=' {
                command = over_space(at);
                at = start + 2;
                c.to(at, if commands { 7 } else { 0 });
            } else if first == b'|' && !escaped(l, start) && !quoted(l, start) {
                command = over_space(start + 1);
                at = start + 1;
                c.to(at, 7);
                commands = true;
            } else {
                let plain = quoted(l, start) || escaped(l, start);
                if matches!(first, b'>' | b')' | b'(' | b'&') && (commands || !plain) {
                    commands = true;
                    waits = false;
                }
                at = start + 1;
                c.to(at, if !matches!(first, b')' | b'(') && !plain && (first != b'=' || waits) { 7 } else { 0 });
                if first == b'=' {
                    waits = false;
                }
            }
        } else {
            at = start + word.iter().position(|&b| ends_word(b)).unwrap_or(word.len());
            c.to(at, 0);
        }
        // Nothing taken: the original would stand still here too, were there such a letter.
        at = over_space(at.max(start + 1));
    }
    c.rest(0);
    if !commands {
        let on = l.last() == Some(&b'^') && !escaped(l, l.len() - 1) && !quoted(l, l.len() - 1);
        commands = !on;
    }
    State { flag: !commands as u8 | (waits as u8) << 1, ..Default::default() }
}
