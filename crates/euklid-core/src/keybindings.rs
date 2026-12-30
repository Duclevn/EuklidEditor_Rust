//! `keybindings.json` in VS Code's format, and key names such as `Ctrl+K Ctrl+O`.
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// Normalized, or empty for "every key of the command" (removals only).
    pub key: String,
    pub command: String,
    pub remove: bool,
}

/// Drops comments and trailing commas outside strings.
pub fn strip_jsonc(source: &str) -> String {
    let s: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let (mut i, mut quoted) = (0, false);
    while i < s.len() {
        let c = s[i];
        if quoted {
            out.push(c);
            if c == '\\' && i + 1 < s.len() {
                i += 1;
                out.push(s[i]);
            } else if c == '"' {
                quoted = false;
            }
        } else if c == '/' && s.get(i + 1) == Some(&'/') {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && s.get(i + 1) == Some(&'*') {
            i += 2;
            while i < s.len() && !(s[i] == '*' && s.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            out.push(' ');
            continue;
        } else {
            quoted = c == '"';
            if c == ']' || c == '}' {
                let end = out.trim_end().len();
                if out[..end].ends_with(',') {
                    out.remove(end - 1);
                }
            }
            out.push(c);
        }
        i += 1;
    }
    out
}

fn key_name(name: &str) -> Option<String> {
    let named = match name {
        "enter" | "return" => "Enter",
        "escape" | "esc" => "Esc",
        "tab" => "Tab",
        "space" => "Space",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdown" => "PageDown",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        _ => {
            let mut c = name.chars();
            return match (c.next(), c.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase().to_string()),
                (Some(c), None) if "`-=[]\\;',./+".contains(c) => Some(c.to_string()),
                (Some('f'), Some(_)) => {
                    name[1..].parse::<u8>().ok().filter(|n| (1..=24).contains(n) && !name[1..].starts_with('0')).map(|n| format!("F{n}"))
                }
                _ => None,
            };
        }
    };
    Some(named.into())
}

/// `ctrl+k ctrl+o` → `Ctrl+K Ctrl+O`: modifiers in one order, one spelling per key.
pub fn normalize(key: &str) -> Result<String, String> {
    let chords: Vec<&str> = key.split_whitespace().collect();
    if chords.is_empty() {
        return Err("Empty key".into());
    }
    if chords.len() > 4 {
        return Err(format!("A key chord has at most four parts: \"{key}\""));
    }
    let mut out = vec![];
    for raw in chords {
        let part = raw.to_lowercase();
        let (mods, name) = match part.strip_suffix("++") {
            Some(m) => (m.to_owned(), "+".to_owned()),
            None => match part.rsplit_once('+') {
                Some((m, n)) => (m.to_owned(), n.to_owned()),
                None => (String::new(), part.clone()),
            },
        };
        let name = key_name(&name).ok_or_else(|| format!("Unknown key \"{raw}\""))?;
        let (mut ctrl, mut alt, mut shift, mut meta) = (false, false, false, false);
        for m in mods.split('+').filter(|_| !mods.is_empty()) {
            match m {
                "ctrl" | "cmd" => ctrl = true,
                "alt" | "option" => alt = true,
                "shift" => shift = true,
                "meta" | "win" | "super" => meta = true,
                _ => return Err(format!("Unknown modifier \"{m}\" in \"{raw}\"")),
            }
        }
        let mut t = String::new();
        for (on, n) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+"), (meta, "Meta+")] {
            if on {
                t.push_str(n);
            }
        }
        out.push(t + &name);
    }
    Ok(out.join(" "))
}

/// The entries of the file and what is wrong with the others.
pub fn parse(text: &str) -> (Vec<Binding>, Vec<String>) {
    let (mut found, mut problems) = (vec![], vec![]);
    let root: Value = match serde_json::from_str(&strip_jsonc(text.trim_start_matches('\u{feff}'))) {
        Ok(v) => v,
        Err(e) => return (found, vec![format!("Not valid JSON: {e}")]),
    };
    let Some(entries) = root.as_array() else {
        return (found, vec!["The file must be a JSON array of { \"key\", \"command\" } entries".into()]);
    };
    for (i, e) in entries.iter().enumerate() {
        let command = e.get("command").and_then(Value::as_str).unwrap_or("").trim();
        let key = e.get("key").and_then(Value::as_str).unwrap_or("");
        let (command, remove) = match command.strip_prefix('-') {
            Some(c) => (c.trim(), true),
            None => (command, false),
        };
        if command.is_empty() {
            problems.push(format!("Entry {} has no command", i + 1));
            continue;
        }
        let key = if key.trim().is_empty() {
            if !remove {
                problems.push(format!("Entry {} ({command}) has no key", i + 1));
                continue;
            }
            String::new()
        } else {
            match normalize(key) {
                Ok(k) => k,
                Err(e) => {
                    problems.push(format!("{e} ({command})"));
                    continue;
                }
            }
        };
        found.push(Binding { key, command: command.into(), remove });
    }
    (found, problems)
}

pub type Keys = BTreeMap<String, Vec<String>>;

/// Lays the user's bindings over the default keys. A key runs one command: the user's takes it from the others.
pub fn apply(keys: &mut Keys, bindings: &[Binding]) -> Vec<String> {
    let mut problems = vec![];
    let mut added: Keys = Keys::new();
    for b in bindings {
        if !keys.contains_key(&b.command) {
            problems.push(format!("Unknown command \"{}\"", b.command));
            continue;
        }
        if b.remove {
            for map in [&mut *keys, &mut added] {
                if let Some(v) = map.get_mut(&b.command) {
                    if b.key.is_empty() { v.clear() } else { v.retain(|k| *k != b.key) }
                }
            }
            continue;
        }
        for v in keys.values_mut().chain(added.values_mut()) {
            v.retain(|k| *k != b.key);
        }
        added.entry(b.command.clone()).or_default().push(b.key.clone());
    }
    for (command, mut mine) in added {
        let v = keys.get_mut(&command).unwrap();
        mine.append(v);
        *v = mine;
    }
    problems
}

/// What the file holds when it is first opened.
pub fn template(commands: &[(&str, &str)], keys: &Keys) -> String {
    let mut t = String::from(
        "// Euklid Editor keyboard shortcuts, in the VS Code keybindings.json format.\n\
         // Saving this file applies it. Each entry binds a key to a command:\n\
         //   { \"key\": \"ctrl+alt+o\", \"command\": \"edit.goToSymbol\" }\n\
         // A \"-\" before the command removes one of its keys, or all of them without \"key\":\n\
         //   { \"key\": \"ctrl+d\", \"command\": \"-edit.addSelectionToNextFindMatch\" }\n\
         // Separate the keys of a chord with a space: \"ctrl+k ctrl+u\". A key bound here\n\
         // is taken from any other command. Delete this file to restore the defaults.\n\
         [\n]\n\n// Commands and their default keys:\n",
    );
    let width = commands.iter().map(|c| c.0.len()).max().unwrap_or(0);
    for (id, name) in commands {
        let k = keys.get(*id).map(|k| k.join(", ").to_lowercase()).unwrap_or_default();
        let k = if k.is_empty() { k } else { format!("  ({k})") };
        t += &format!("//   {id:width$}  {name}{k}\n");
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for (a, b) in [
            ("shift+ctrl+k  ctrl+x", "Ctrl+Shift+K Ctrl+X"),
            ("ctrl++", "Ctrl++"),
            ("cmd+pagedown", "Ctrl+PageDown"),
            ("f11", "F11"),
            ("alt+`", "Alt+`"),
            ("return", "Enter"),
        ] {
            assert_eq!(normalize(a).unwrap(), b);
        }
        for bad in ["", "ctrl+", "hyper+a", "ctrl+é", "f25", "a b c d e", "ctrl++a"] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn file() {
        let (b, p) = parse(
            "// mine\n[ {\"key\":\"ctrl+d\",\"command\":\"b\"}, /* x */ {\"key\":\"\",\"command\":\"-c\",},\n {\"command\":\"b\"}, {\"key\":\"zz\",\"command\":\"b\"}, {\"key\":\"f1\",\"command\":\"nope\"}, ]",
        );
        assert_eq!(p, ["Entry 3 (b) has no key", "Unknown key \"zz\" (b)"]);
        let mut keys = Keys::from([
            ("a".into(), vec!["Ctrl+D".into(), "F2".into()]),
            ("b".into(), vec!["F3".into()]),
            ("c".into(), vec!["F4".into()]),
        ]);
        assert_eq!(apply(&mut keys, &b), ["Unknown command \"nope\""]);
        assert_eq!(keys["a"], ["F2"]);
        assert_eq!(keys["b"], ["Ctrl+D", "F3"]);
        assert!(keys["c"].is_empty());
        let t = template(&[("a", "First"), ("b", "Second")], &keys);
        assert_eq!(parse(&t), (vec![], vec![]));
        assert!(t.contains("//   a  First  (f2)"));
        assert_eq!(strip_jsonc("{\"a\":\"//x,]\\\"\", }"), "{\"a\":\"//x,]\\\"\" }");
    }
}
