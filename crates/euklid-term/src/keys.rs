//! What a key press sends to the program in the terminal: xterm's sequences, the kitty protocol
//! when a program asked for it, or whole Windows key events (win32-input-mode).

use alacritty_terminal::term::TermMode;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NamedKey {
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Key {
    Named(NamedKey),
    /// The character the key types without Ctrl and Alt.
    Text(String),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Mods,
}

impl KeyEvent {
    pub fn named(k: NamedKey, mods: Mods) -> Self {
        Self { key: Key::Named(k), mods }
    }
    pub fn text(t: &str, mods: Mods) -> Self {
        Self { key: Key::Text(t.into()), mods }
    }
}

/// xterm's modifier number: 1 plus the bits.
fn number(m: Mods) -> u8 {
    1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.ctrl as u8 + 8 * m.meta as u8
}

/// What Ctrl makes of a character, as in xterm.js. With Shift the letters make nothing: they are the window's.
fn control(c: char) -> Option<u8> {
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        ' ' | '@' => 0,
        '[' | '3' => 27,
        '\\' | '4' => 28,
        ']' | '5' => 29,
        '^' | '6' => 30,
        '_' | '7' | '/' => 31,
        '8' => 127,
        _ => return None,
    })
}

pub fn encode(e: &KeyEvent, mode: TermMode) -> Vec<u8> {
    use NamedKey::*;
    let m = e.mods;
    let kitty = mode.contains(TermMode::DISAMBIGUATE_ESC_CODES);
    let all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
    let none = m == Mods::default();
    let csi_u = |code: u32| if none { format!("\x1b[{code}u") } else { format!("\x1b[{code};{}u", number(m)) }.into_bytes();
    match &e.key {
        Key::Text(t) => {
            let mut it = t.chars();
            let (Some(c), rest) = (it.next(), it.next()) else { return vec![] };
            if kitty && rest.is_none() && (m.ctrl || m.alt || all) {
                return csi_u(c.to_lowercase().next().unwrap_or(c) as u32);
            }
            let mut out = vec![];
            if m.alt {
                out.push(0x1b);
            }
            let made = match c {
                _ if !m.ctrl || rest.is_some() => None,
                // AltGr reaches the program as the character it types.
                'A'..='Z' if m.alt => control(c.to_ascii_lowercase()),
                'a'..='z' | ' ' if m.alt => control(c),
                _ if m.alt => None,
                ' ' if m.shift => return vec![],
                _ => match control(c) {
                    None if c.is_ascii() => return vec![],
                    made => made,
                },
            };
            match made {
                Some(b) => out.push(b),
                None => out.extend_from_slice(t.as_bytes()),
            }
            out
        }
        Key::Named(k) => {
            let letter = |l: char| -> Vec<u8> {
                if !none {
                    format!("\x1b[1;{}{l}", number(m)).into_bytes()
                } else if mode.contains(TermMode::APP_CURSOR) {
                    format!("\x1bO{l}").into_bytes()
                } else {
                    format!("\x1b[{l}").into_bytes()
                }
            };
            let tilde = |n: u8| -> Vec<u8> {
                if none { format!("\x1b[{n}~") } else { format!("\x1b[{n};{}~", number(m)) }.into_bytes()
            };
            let alt = |b: &[u8]| -> Vec<u8> {
                let mut v = if m.alt { vec![0x1b] } else { vec![] };
                v.extend_from_slice(b);
                v
            };
            match k {
                Enter if kitty && !none || all => csi_u(13),
                Tab if kitty && !none && !(m.shift && !m.ctrl && !m.alt) || (*k == Tab && all) => csi_u(9),
                Backspace if kitty && !none || (*k == Backspace && all) => csi_u(127),
                Escape if kitty => csi_u(27),
                Enter => alt(if mode.contains(TermMode::LINE_FEED_NEW_LINE) { b"\r\n" } else { b"\r" }),
                Tab if m.shift => b"\x1b[Z".to_vec(),
                Tab => b"\t".to_vec(),
                Backspace => alt(if m.ctrl { b"\x08" } else { b"\x7f" }),
                Escape => alt(b"\x1b"),
                Up => letter('A'),
                Down => letter('B'),
                Right => letter('C'),
                Left => letter('D'),
                Home => letter('H'),
                End => letter('F'),
                Insert if m.shift || m.ctrl => vec![],
                Insert => b"\x1b[2~".to_vec(),
                Delete => tilde(3),
                PageUp | PageDown if m.alt && !m.ctrl && !m.shift => format!("\x1b[{}~", if *k == PageUp { 5 } else { 6 }).into_bytes(),
                PageUp => tilde(5),
                PageDown => tilde(6),
                F(n @ 1..=4) => {
                    let l = (b'P' + n - 1) as char;
                    if none { format!("\x1bO{l}") } else { format!("\x1b[1;{}{l}", number(m)) }.into_bytes()
                }
                F(n) => tilde(match n {
                    5 => 15,
                    6..=10 => n + 11,
                    11 | 12 => n + 12,
                    13 | 14 => n + 12,
                    15 | 16 => n + 13,
                    17..=20 => n + 14,
                    _ => return vec![],
                }),
            }
        }
    }
}

/// Windows' virtual key and scan code (and whether it is an "extended" key).
fn windows_codes(e: &KeyEvent) -> Option<(u16, u16, bool)> {
    use NamedKey::*;
    Some(match &e.key {
        Key::Named(k) => match k {
            Enter => (0x0d, 0x1c, false),
            Tab => (0x09, 0x0f, false),
            Backspace => (0x08, 0x0e, false),
            Escape => (0x1b, 0x01, false),
            Up => (0x26, 0x48, true),
            Down => (0x28, 0x50, true),
            Left => (0x25, 0x4b, true),
            Right => (0x27, 0x4d, true),
            Home => (0x24, 0x47, true),
            End => (0x23, 0x4f, true),
            PageUp => (0x21, 0x49, true),
            PageDown => (0x22, 0x51, true),
            Insert => (0x2d, 0x52, true),
            Delete => (0x2e, 0x53, true),
            F(n @ 1..=10) => (0x6f + *n as u16, 0x3a + *n as u16, false),
            F(n @ 11..=12) => (0x6f + *n as u16, 0x4c + *n as u16, false),
            F(n) => (0x6f + *n as u16, 0, false),
        },
        Key::Text(t) => {
            let mut it = t.chars();
            let c = it.next()?;
            if it.next().is_some() {
                return None;
            }
            const ROW: &[(&str, u16)] = &[("qwertyuiop", 0x10), ("asdfghjkl", 0x1e), ("zxcvbnm", 0x2c), ("1234567890", 0x02)];
            let l = c.to_ascii_lowercase();
            let scan = ROW.iter().find_map(|(r, s)| r.find(l).map(|i| s + i as u16));
            match l {
                'a'..='z' => (l as u16 - 32, scan?, false),
                '0'..='9' => (l as u16, scan?, false),
                ' ' => (0x20, 0x39, false),
                ';' | ':' => (0xba, 0x27, false),
                '=' | '+' => (0xbb, 0x0d, false),
                ',' | '<' => (0xbc, 0x33, false),
                '-' | '_' => (0xbd, 0x0c, false),
                '.' | '>' => (0xbe, 0x34, false),
                '/' | '?' => (0xbf, 0x35, false),
                '`' | '~' => (0xc0, 0x29, false),
                '[' | '{' => (0xdb, 0x1a, false),
                '\\' | '|' => (0xdc, 0x2b, false),
                ']' | '}' => (0xdd, 0x1b, false),
                '\'' | '"' => (0xde, 0x28, false),
                '!' => (0x31, 0x02, false),
                '@' => (0x32, 0x03, false),
                '#' => (0x33, 0x04, false),
                '$' => (0x34, 0x05, false),
                '%' => (0x35, 0x06, false),
                '^' => (0x36, 0x07, false),
                '&' => (0x37, 0x08, false),
                '*' => (0x38, 0x09, false),
                '(' => (0x39, 0x0a, false),
                ')' => (0x30, 0x0b, false),
                _ => return None,
            }
        }
    })
}

/// A key as `CSI Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`, press and release (Windows Terminal's format).
pub fn encode_win32(e: &KeyEvent) -> Vec<u8> {
    let m = e.mods;
    let Some((vk, sc, extended)) = windows_codes(e) else {
        let Key::Text(t) = &e.key else { return vec![] };
        return encode_win32_text(t);
    };
    let unit = match &e.key {
        Key::Named(NamedKey::Enter) => 13,
        Key::Named(NamedKey::Tab) => 9,
        Key::Named(NamedKey::Backspace) => 8,
        Key::Named(NamedKey::Escape) => 27,
        Key::Named(_) => 0,
        Key::Text(t) => {
            let c = t.chars().next().unwrap_or('\0');
            if m.ctrl && !m.alt { control(c.to_ascii_lowercase()).filter(|_| c.is_ascii_alphabetic() || "[\\]@^_".contains(c)).map_or(c as u32, |b| b as u32) } else { c as u32 }
        }
    };
    let state = 0x10 * m.shift as u32 + 0x08 * m.ctrl as u32 + 0x02 * m.alt as u32 + 0x100 * extended as u32;
    format!("\x1b[{vk};{sc};{unit};1;{state};1_\x1b[{vk};{sc};{unit};0;{state};1_").into_bytes()
}

/// Composed text as characters without a key. Enter, Tab and the like stay keys: PowerShell's line editor takes a bare
/// carriage return for the letter m.
pub fn encode_win32_text(t: &str) -> Vec<u8> {
    let mut s = String::new();
    for u in t.encode_utf16() {
        let named = match u {
            13 => Some(NamedKey::Enter),
            9 => Some(NamedKey::Tab),
            8 | 127 => Some(NamedKey::Backspace),
            27 => Some(NamedKey::Escape),
            _ => None,
        };
        if let Some(k) = named {
            s += &String::from_utf8(encode_win32(&KeyEvent::named(k, Mods::default()))).unwrap_or_default();
            continue;
        }
        s += &format!("\x1b[0;0;{u};1;0;1_\x1b[0;0;{u};0;0;1_");
    }
    s.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(k: KeyEvent, mode: TermMode) -> String {
        String::from_utf8(encode(&k, mode)).unwrap()
    }
    const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false, meta: false };
    const SHIFT: Mods = Mods { shift: true, ctrl: false, alt: false, meta: false };
    const ALT: Mods = Mods { shift: false, ctrl: false, alt: true, meta: false };

    #[test]
    fn xterm_sequences() {
        let n = TermMode::NONE;
        assert_eq!(enc(KeyEvent::text("c", CTRL), n), "\x03");
        assert_eq!(enc(KeyEvent::text("ế", Mods::default()), n), "ế");
        assert_eq!(enc(KeyEvent::text("b", ALT), n), "\x1bb");
        assert_eq!(enc(KeyEvent::named(NamedKey::Up, Mods::default()), n), "\x1b[A");
        assert_eq!(enc(KeyEvent::named(NamedKey::Up, Mods::default()), TermMode::APP_CURSOR), "\x1bOA");
        assert_eq!(enc(KeyEvent::named(NamedKey::Left, CTRL), TermMode::APP_CURSOR), "\x1b[1;5D");
        assert_eq!(enc(KeyEvent::named(NamedKey::F(5), Mods::default()), n), "\x1b[15~");
        assert_eq!(enc(KeyEvent::named(NamedKey::F(12), SHIFT), n), "\x1b[24;2~");
        assert_eq!(enc(KeyEvent::named(NamedKey::Tab, SHIFT), n), "\x1b[Z");
        assert_eq!(enc(KeyEvent::named(NamedKey::Backspace, Mods::default()), n), "\x7f");
        assert_eq!(enc(KeyEvent::named(NamedKey::Delete, Mods::default()), n), "\x1b[3~");
    }

    /// Every key of a US keyboard with Shift, Alt and Ctrl: what xterm.js 6 sends, and 1.1.1 where the console wants whole keys.
    #[test]
    fn every_key_as_in_the_original() {
        let keys: serde_json::Value = serde_json::from_str(include_str!("../tests-data/keys.json")).unwrap();
        let mut wrong = vec![];
        for k in keys.as_array().unwrap() {
            let name = k["key"].as_str().unwrap();
            let bits = k["m"].as_u64().unwrap();
            let mods = Mods { shift: bits & 1 != 0, alt: bits & 2 != 0, ctrl: bits & 4 != 0, meta: false };
            use NamedKey::*;
            let e = if k["named"] == true {
                let named = match name {
                    "ArrowUp" => Up,
                    "ArrowDown" => Down,
                    "ArrowLeft" => Left,
                    "ArrowRight" => Right,
                    "Home" => Home,
                    "End" => End,
                    "PageUp" => PageUp,
                    "PageDown" => PageDown,
                    "Insert" => Insert,
                    "Delete" => Delete,
                    "Enter" => Enter,
                    "Tab" => Tab,
                    "Backspace" => Backspace,
                    "Escape" => Escape,
                    f => F(f[1..].parse().unwrap()),
                };
                KeyEvent::named(named, mods)
            } else {
                KeyEvent::text(name, mods)
            };
            for (field, got) in [("plain", enc(e.clone(), TermMode::NONE)), ("app", enc(e.clone(), TermMode::APP_CURSOR)), ("win", String::from_utf8(encode_win32(&e)).unwrap())] {
                // Shift+Page Up and Down scroll, there and here.
                if k[field] != got && k[field] != "<2>" && k[field] != "<3>" {
                    if k[field] == "<none>" && got.is_empty() {
                        continue;
                    }
                    wrong.push(format!("{field} {name} shift {} alt {} ctrl {}: {got:?}, should be {}", mods.shift, mods.alt, mods.ctrl, k[field]));
                }
            }
        }
        assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn kitty_and_windows() {
        let k = TermMode::DISAMBIGUATE_ESC_CODES;
        assert_eq!(enc(KeyEvent::named(NamedKey::Enter, SHIFT), k), "\x1b[13;2u");
        assert_eq!(enc(KeyEvent::named(NamedKey::Enter, Mods::default()), k), "\r");
        assert_eq!(enc(KeyEvent::named(NamedKey::Tab, Mods::default()), k), "\t");
        assert_eq!(enc(KeyEvent::text("c", CTRL), k), "\x1b[99;5u");
        assert_eq!(enc(KeyEvent::text("a", Mods::default()), k), "a");
        let w = |e: KeyEvent| String::from_utf8(encode_win32(&e)).unwrap();
        assert_eq!(w(KeyEvent::named(NamedKey::Enter, SHIFT)), "\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_");
        assert_eq!(w(KeyEvent::text("c", CTRL)), "\x1b[67;46;3;1;8;1_\x1b[67;46;3;0;8;1_");
        assert_eq!(w(KeyEvent::text("ế", Mods::default())), "\x1b[0;0;7871;1;0;1_\x1b[0;0;7871;0;0;1_");
        assert_eq!(String::from_utf8(encode_win32_text("a\r")).unwrap(), "\x1b[0;0;97;1;0;1_\x1b[0;0;97;0;0;1_\x1b[13;28;13;1;0;1_\x1b[13;28;13;0;0;1_");
    }
}
