//! From the window system's key events to key names (`Ctrl+Shift+[`) and to the terminal's keys.
use euklid_term as term;
use slint::platform::Key as SKey;
use slint::winit_030::winit::{self, keyboard as wk};
use slint::SharedString;

/// What the window system said about the last key, before the toolkit turned it into text.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    /// The key without Shift, Alt Gr or a dead key, by its name in key bindings; empty when it has none.
    pub base: String,
    pub numpad: bool,
}

const NAMED: &[(SKey, &str)] = &[
    (SKey::Return, "Enter"),
    (SKey::Escape, "Esc"),
    (SKey::Tab, "Tab"),
    (SKey::Backtab, "Tab"),
    (SKey::Space, "Space"),
    (SKey::Backspace, "Backspace"),
    (SKey::Delete, "Delete"),
    (SKey::Insert, "Insert"),
    (SKey::Home, "Home"),
    (SKey::End, "End"),
    (SKey::PageUp, "PageUp"),
    (SKey::PageDown, "PageDown"),
    (SKey::UpArrow, "Up"),
    (SKey::DownArrow, "Down"),
    (SKey::LeftArrow, "Left"),
    (SKey::RightArrow, "Right"),
];
const FUNCTION: &[SKey] = &[
    SKey::F1, SKey::F2, SKey::F3, SKey::F4, SKey::F5, SKey::F6, SKey::F7, SKey::F8, SKey::F9, SKey::F10, SKey::F11, SKey::F12, SKey::F13,
    SKey::F14, SKey::F15, SKey::F16, SKey::F17, SKey::F18, SKey::F19, SKey::F20, SKey::F21, SKey::F22, SKey::F23, SKey::F24,
];
const MODIFIERS: &[SKey] =
    &[SKey::Shift, SKey::ShiftR, SKey::Control, SKey::ControlR, SKey::Alt, SKey::AltGr, SKey::Meta, SKey::MetaR, SKey::CapsLock];

/// The US key a letter-less layout has in this place.
fn physical(code: wk::KeyCode) -> Option<&'static str> {
    use wk::KeyCode::*;
    Some(match code {
        KeyA => "A", KeyB => "B", KeyC => "C", KeyD => "D", KeyE => "E", KeyF => "F", KeyG => "G", KeyH => "H", KeyI => "I", KeyJ => "J",
        KeyK => "K", KeyL => "L", KeyM => "M", KeyN => "N", KeyO => "O", KeyP => "P", KeyQ => "Q", KeyR => "R", KeyS => "S", KeyT => "T",
        KeyU => "U", KeyV => "V", KeyW => "W", KeyX => "X", KeyY => "Y", KeyZ => "Z",
        Digit0 => "0", Digit1 => "1", Digit2 => "2", Digit3 => "3", Digit4 => "4", Digit5 => "5", Digit6 => "6", Digit7 => "7",
        Digit8 => "8", Digit9 => "9",
        Backquote => "`", Minus => "-", Equal => "=", BracketLeft => "[", BracketRight => "]", Backslash => "\\", Semicolon => ";",
        Quote => "'", Comma => ",", Period => ".", Slash => "/",
        _ => return None,
    })
}

pub fn raw(e: &winit::event::KeyEvent) -> Raw {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    let plain = winit::platform::modifier_supplement::KeyEventExtModifierSupplement::key_without_modifiers(e);
    let numpad = e.location == wk::KeyLocation::Numpad;
    let by_place = || match e.physical_key {
        wk::PhysicalKey::Code(c) => physical(c).unwrap_or("").to_owned(),
        _ => String::new(),
    };
    let base = match &plain {
        wk::Key::Character(s) => {
            let c = s.chars().next().unwrap_or(' ').to_ascii_uppercase();
            if c.is_ascii_graphic() { c.to_string() } else { by_place() }
        }
        wk::Key::Named(_) => String::new(),
        _ => by_place(),
    };
    Raw { base, numpad }
}

pub fn is_modifier(text: &str) -> bool {
    let c = text.chars().next();
    text.is_empty() || MODIFIERS.iter().any(|&k| c == Some(char::from(k)))
}

fn single(text: &str) -> Option<char> {
    let mut c = text.chars();
    c.next().filter(|_| c.next().is_none())
}

/// The name of a key that writes nothing, such as `Up`.
pub fn special(text: &str) -> Option<String> {
    let c = single(text)?;
    if let Some(&(_, n)) = NAMED.iter().find(|(k, _)| char::from(*k) == c) {
        return Some(n.into());
    }
    FUNCTION.iter().position(|&k| char::from(k) == c).map(|i| format!("F{}", i + 1))
}

/// Text the key writes: not a control character or one of the toolkit's codes for special keys.
pub fn printable(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(&c)) && special(text).is_none_or(|n| n == "Space")
}

/// The key's name with its modifiers, as key bindings write it.
pub fn name(e: &slint::private_unstable_api::re_exports::KeyEvent, raw: &Raw) -> Option<String> {
    let base = match special(&e.text) {
        Some(n) => n,
        None if !raw.base.is_empty() => raw.base.clone(),
        None => {
            // No event of the window system to look at (a test): undo Shift on a US keyboard.
            let c = single(&e.text)?;
            let c = if e.modifiers.shift {
                "~!@#$%^&*()_+{}|:\"<>?".find(c).map_or(c, |i| "`1234567890-=[]\\;',./".as_bytes()[i] as char)
            } else {
                c
            };
            c.to_ascii_uppercase().to_string()
        }
    };
    let m = &e.modifiers;
    let mut t = String::new();
    for (on, n) in [(m.control, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+"), (m.meta, "Meta+")] {
        if on {
            t.push_str(n);
        }
    }
    Some(t + &base)
}

/// Ctrl+Alt that wrote a character is Alt Gr, not a shortcut.
pub fn is_alt_gr(e: &slint::private_unstable_api::re_exports::KeyEvent, raw: &Raw) -> bool {
    e.modifiers.control && e.modifiers.alt && printable(&e.text) && !raw.base.is_empty() && !e.text.eq_ignore_ascii_case(&raw.base) && e.text != " "
}

pub fn mods(m: &slint::private_unstable_api::re_exports::KeyboardModifiers) -> term::Mods {
    term::Mods { shift: m.shift, ctrl: m.control, alt: m.alt, meta: m.meta }
}

/// The key for a program in the terminal.
pub fn terminal(e: &slint::private_unstable_api::re_exports::KeyEvent, raw: &Raw) -> Option<term::KeyEvent> {
    use term::NamedKey as N;
    let mut m = mods(&e.modifiers);
    if is_alt_gr(e, raw) {
        (m.ctrl, m.alt) = (false, false);
    }
    if let Some(n) = special(&e.text) {
        let key = match n.as_str() {
            "Enter" => N::Enter,
            "Esc" => N::Escape,
            "Tab" => N::Tab,
            "Backspace" => N::Backspace,
            "Delete" => N::Delete,
            "Insert" => N::Insert,
            "Home" => N::Home,
            "End" => N::End,
            "PageUp" => N::PageUp,
            "PageDown" => N::PageDown,
            "Up" => N::Up,
            "Down" => N::Down,
            "Left" => N::Left,
            "Right" => N::Right,
            "Space" => return Some(term::KeyEvent::text(" ", m)),
            f => N::F(f[1..].parse().ok()?),
        };
        return Some(term::KeyEvent::named(key, m));
    }
    printable(&e.text).then(|| term::KeyEvent::text(&e.text, m))
}

#[allow(dead_code)]
pub fn text_of(k: SKey) -> SharedString {
    SharedString::from(char::from(k))
}
