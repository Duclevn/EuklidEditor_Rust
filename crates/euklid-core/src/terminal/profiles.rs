//! The user's own terminal profiles (`profiles.json`), and the marks PowerShell writes around its prompt.
use super::typing::{shell_kind, ShellKind};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Shell {
    pub name: String,
    pub program: String,
    pub arguments: Vec<String>,
    /// Where it starts instead of the open folder; empty for the open folder.
    pub folder: String,
    pub environment: Vec<(String, String)>,
    pub icon: String,
    /// Written by the user, not found on this computer.
    pub own: bool,
}

pub const ICONS: [&str; 10] = ["terminal", "square-terminal", "server", "git-branch", "code", "package", "container", "cloud", "database", "wrench"];

const LARGEST: usize = 1024 * 1024;
const MOST: usize = 50;

#[derive(Default, Debug)]
pub struct Parsed {
    pub profiles: Vec<Shell>,
    pub hidden: Vec<String>,
    pub problems: Vec<String>,
}

/// JSON without the comments and the commas before a closing bracket, as settings files of VS Code allow them.
pub fn strip_comments(json: &str) -> String {
    let b: Vec<char> = json.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(b.len());
    let mut i = 0;
    let mut quoted = false;
    // The last comma that only spaces follow so far.
    let mut comma = None;
    while i < b.len() {
        let c = b[i];
        if quoted {
            out.push(c);
            if c == '\\' && i + 1 < b.len() {
                i += 1;
                out.push(b[i]);
            }
            quoted = c != '"';
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            out.push('\n');
        } else if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 1;
            out.push(' ');
        } else {
            match c {
                ',' => comma = Some(out.len()),
                '}' | ']' => {
                    if let Some(at) = comma.take() {
                        out.remove(at);
                    }
                }
                c if c.is_ascii_whitespace() => {}
                _ => comma = None,
            }
            quoted = c == '"';
            out.push(c);
        }
        i += 1;
    }
    out.into_iter().collect()
}

pub fn parse(json: &str) -> Parsed {
    let mut r = Parsed::default();
    if json.len() > LARGEST {
        r.problems.push("The file is larger than 1 MiB".into());
        return r;
    }
    let root = match serde_json::from_str::<Value>(&strip_comments(json)) {
        Ok(Value::Object(o)) => o,
        Ok(_) => {
            r.problems.push("The file must hold one JSON object".into());
            return r;
        }
        Err(e) => {
            r.problems.push(format!("Not valid JSON: {e}"));
            return r;
        }
    };
    match root.get("hidden") {
        None => {}
        Some(Value::Array(a)) => r.hidden = a.iter().filter_map(|n| Some(n.as_str()?.trim().to_owned())).filter(|n| !n.is_empty()).collect(),
        Some(_) => r.problems.push("\"hidden\" must be a list of profile names".into()),
    }
    let list = match root.get("profiles") {
        None => return r,
        Some(Value::Array(a)) => a,
        Some(_) => {
            r.problems.push("\"profiles\" must be a list".into());
            return r;
        }
    };
    let mut seen: Vec<String> = vec![];
    for (i, v) in list.iter().enumerate() {
        if r.profiles.len() >= MOST {
            r.problems.push(format!("Only the first {MOST} profiles are used"));
            break;
        }
        match read_profile(v, i + 1, &seen, &mut r.problems) {
            Ok(s) => {
                seen.push(s.name.to_lowercase());
                if v["hidden"] != true {
                    r.profiles.push(s);
                }
            }
            Err(e) => r.problems.push(e),
        }
    }
    r
}

fn read_profile(v: &Value, number: usize, seen: &[String], problems: &mut Vec<String>) -> Result<Shell, String> {
    let plain = |s: &str, most: usize| s.chars().count() <= most && !s.chars().any(|c| c.is_control());
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
    if !v.is_object() {
        return Err(format!("Profile {number} is not an object"));
    }
    let name = text("name");
    if name.is_empty() || !plain(&name, 64) {
        return Err(format!("Profile {number} needs a \"name\" of 1 to 64 characters"));
    }
    let label = format!("Profile \"{name}\"");
    if seen.contains(&name.to_lowercase()) {
        return Err(format!("{label} repeats an earlier name and is skipped"));
    }
    let program = text("commandLine");
    if program.is_empty() || !plain(&program, 1024) {
        return Err(format!("{label} needs a \"commandLine\" (the program to run)"));
    }
    let arguments = match v.get("arguments") {
        None => Some(vec![]),
        Some(a) => a.as_array().filter(|a| a.len() <= 64).and_then(|a| {
            a.iter().map(|x| x.as_str().filter(|s| s.chars().count() <= 1024 && !s.contains('\0')).map(str::to_owned)).collect::<Option<Vec<_>>>()
        }),
    }
    .ok_or_else(|| format!("{label} has \"arguments\" that are not a list of up to 64 short strings; it is skipped"))?;
    let folder = text("startDirectory");
    if v.get("startDirectory").is_some_and(|d| !d.is_string()) || !plain(&folder, 1024) {
        return Err(format!("{label} has an invalid \"startDirectory\"; it is skipped"));
    }
    let name_fits = |n: &str| {
        (1..=128).contains(&n.len()) && !n.starts_with(|c: char| c.is_ascii_digit()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let environment = match v.get("environment") {
        None => Some(vec![]),
        Some(e) => e.as_object().filter(|e| e.len() <= 64).and_then(|e| {
            e.iter()
                .map(|(k, x)| x.as_str().filter(|s| name_fits(k) && s.chars().count() <= 4096 && !s.contains('\0')).map(|s| (k.clone(), s.to_owned())))
                .collect::<Option<Vec<_>>>()
        }),
    }
    .ok_or_else(|| format!("{label} has an invalid \"environment\" (names are letters, digits and _; up to 64 entries); it is skipped"))?;
    let mut icon = "terminal".to_owned();
    if let Some(i) = v.get("icon") {
        match i.as_str().filter(|i| ICONS.contains(i)) {
            Some(i) => icon = i.into(),
            None => problems.push(format!("{label} names an icon that is not available; \"terminal\" is used")),
        }
    }
    Ok(Shell { name, program, arguments, folder, environment, icon, own: true })
}

/// The shells found here without the hidden ones, then the user's own.
pub fn merge(found: Vec<Shell>, parsed: &Parsed, problems: &mut Vec<String>) -> Vec<Shell> {
    let hidden: Vec<String> = parsed.hidden.iter().map(|h| h.to_lowercase()).collect();
    let names: Vec<String> = found.iter().map(|s| s.name.to_lowercase()).collect();
    let mut list: Vec<Shell> = found.iter().filter(|s| !hidden.contains(&s.name.to_lowercase())).cloned().collect();
    if list.is_empty() && !found.is_empty() {
        problems.push("Every detected profile is hidden; they are shown anyway".into());
        list = found;
    }
    for p in &parsed.profiles {
        if names.contains(&p.name.to_lowercase()) {
            problems.push(format!("Profile \"{}\" has the name of a detected profile and is skipped", p.name));
        } else {
            list.push(p.clone());
        }
    }
    list
}

/// A new `profiles.json`: valid, empty, and with everything explained.
pub fn template(found: &[String]) -> String {
    let found = if found.is_empty() { "(none)".into() } else { found.join(", ") };
    format!(
        r#"// Euklid Editor terminal profiles. Save this file and the Terminal's profile list updates.
// Comments and trailing commas are allowed, as in settings files of VS Code.
//
// "hidden": names of detected profiles to leave out of the list.
// "profiles": your own, each with
//   "name"            shown in the list and on the tab (1 to 64 characters, not one of the detected names)
//   "commandLine"     the program to run (a name found on PATH, or a full path)
//   "arguments"       a list of arguments (optional)
//   "startDirectory"  where it starts, instead of the workspace folder (optional)
//   "environment"     variables added to the environment, {{ "NAME": "value" }} (optional)
//   "icon"            one of: {}
//   "hidden"          true to keep it out of the list without deleting it (optional)
//
// Detected on this computer: {found}
{{
  // "hidden": ["Windows PowerShell"],
  "profiles": [
    // {{ "name": "Dev server", "commandLine": "ssh", "arguments": ["dev"], "icon": "server" }},
  ]
}}
"#,
        ICONS.join(", ")
    )
}

/// The prompt of the user's profile is kept and called. Around it go the marks a terminal reads: the last command ended
/// with a code (D), a prompt starts (A), the command line starts (B).
const POWERSHELL: &str = r#"if (-not (Test-Path variable:global:__EuklidEditorPrompt)) {
  $global:__EuklidEditorPrompt = $function:prompt
  $global:__EuklidEditorStarted = $false
  function global:prompt {
    $ok = $?
    $code = if ($ok) { 0 } elseif ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) { $LASTEXITCODE } else { 1 }
    $esc = [char]27
    $bel = [char]7
    if ($global:__EuklidEditorStarted) { [Console]::Write("$esc]133;D;$code$bel") }
    $global:__EuklidEditorStarted = $true
    [Console]::Write("$esc]133;A$bel")
    $text = if ($global:__EuklidEditorPrompt) { & $global:__EuklidEditorPrompt } else { 'PS ' + (Get-Location) + '> ' }
    $global:LASTEXITCODE = $LASTEXITCODE
    "$text$esc]133;B$bel"
  }
}
"#;

/// What starts PowerShell with those marks; nothing for another shell, or for one that is started to run something.
pub fn powershell_marks(s: &Shell) -> Vec<String> {
    let runs = s.arguments.iter().any(|a| {
        let Some(n) = a.strip_prefix(['-', '/']).filter(|n| !n.is_empty()) else { return false };
        // PowerShell takes the beginning of a switch for the switch; -ec is -EncodedCommand.
        let n = n.to_lowercase();
        n == "ec" || ["command", "commandwithargs", "file", "encodedcommand"].iter().any(|f| f.starts_with(&n))
    });
    if shell_kind(&s.program) != ShellKind::PowerShell || runs {
        return vec![];
    }
    let bytes: Vec<u8> = POWERSHELL.encode_utf16().flat_map(u16::to_le_bytes).collect();
    vec!["-NoExit".into(), "-EncodedCommand".into(), crate::text_tools::base64_encode_bytes(&bytes)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r#"{
        // my profiles
        "hidden": ["Windows PowerShell", "Command Prompt",],
        "profiles": [
            { "name": "Dev server", "commandLine": "ssh", "arguments": ["dev", "-t"], "startDirectory": "C:\\src",
              "environment": { "EDITOR": "code", "A_1": "x // not a comment, \"quoted\"" }, "icon": "server", },
            /* a block comment */
            { "name": "Quiet", "commandLine": "pwsh.exe", "hidden": true },
        ],
    }"#;
    fn found() -> Vec<Shell> {
        ["PowerShell 7", "Windows PowerShell", "Command Prompt"].map(|n| Shell { name: n.into(), program: "x".into(), ..Default::default() }).into()
    }

    #[test]
    fn reads_every_field() {
        let p = parse(FULL);
        assert!(p.problems.is_empty(), "{:?}", p.problems);
        assert_eq!(p.hidden, ["Windows PowerShell", "Command Prompt"]);
        assert_eq!(p.profiles.len(), 1);
        let s = &p.profiles[0];
        assert_eq!((s.program.as_str(), s.folder.as_str(), s.icon.as_str(), s.own), ("ssh", "C:\\src", "server", true));
        assert_eq!(s.arguments, ["dev", "-t"]);
        assert!(s.environment.contains(&("A_1".into(), "x // not a comment, \"quoted\"".into())));
        let mut problems = vec![];
        let m = merge(found(), &p, &mut problems);
        assert_eq!(m.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["PowerShell 7", "Dev server"]);
        assert!(problems.is_empty());
    }

    #[test]
    fn strips() {
        for (a, b) in [("{\"a\": \"//x\" // c\n}", "{\"a\": \"//x\" \n}"), ("[1, 2, ]", "[1, 2 ]"), ("[\"a,]\", 2]", "[\"a,]\", 2]"), ("/* x */[1]", " [1]")] {
            assert_eq!(strip_comments(a), b);
        }
    }

    #[test]
    fn names_each_mistake_and_keeps_the_rest() {
        let p = parse(
            r#"{ "profiles": [ { "commandLine": "a" }, { "name": "NoCommand" }, { "name": "Dup", "commandLine": "x" }, { "name": "dup", "commandLine": "y" },
            { "name": "BadArgs", "commandLine": "x", "arguments": "no" }, { "name": "BadEnv", "commandLine": "x", "environment": { "1BAD": "v" } },
            { "name": "BadIcon", "commandLine": "x", "icon": "skull" }, "not an object", { "name": "Fine", "commandLine": "z" } ] }"#,
        );
        assert_eq!(p.profiles.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Dup", "BadIcon", "Fine"]);
        assert_eq!((p.problems.len(), p.profiles[1].icon.as_str()), (7, "terminal"));
        assert!(!parse("not json").problems.is_empty() && !parse("[1,2]").problems.is_empty() && parse("{}").problems.is_empty());
        let many: Vec<String> = (0..55).map(|i| format!(r#"{{"name":"P{i}","commandLine":"x"}}"#)).collect();
        let p = parse(&format!(r#"{{"profiles":[{}]}}"#, many.join(",")));
        assert_eq!((p.profiles.len(), p.problems.len()), (50, 1));
    }

    #[test]
    fn hiding_everything_shows_everything() {
        let p = Parsed { hidden: found().iter().map(|s| s.name.to_uppercase()).collect(), ..Default::default() };
        let mut problems = vec![];
        assert_eq!((merge(found(), &p, &mut problems).len(), problems.len()), (3, 1));
        let own = Parsed { profiles: vec![Shell { name: "command prompt".into(), own: true, ..Default::default() }], ..Default::default() };
        assert_eq!((merge(found(), &own, &mut problems).len(), problems.len()), (3, 2));
    }

    #[test]
    fn the_template_is_valid() {
        let t = template(&["PowerShell 7".into(), "Ubuntu".into()]);
        let p = parse(&t);
        assert!(p.problems.is_empty() && p.profiles.is_empty() && t.contains("PowerShell 7, Ubuntu"));
    }

    #[test]
    fn marks_only_an_interactive_powershell() {
        let s = |p: &str, a: &[&str]| Shell { program: p.into(), arguments: a.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        assert_eq!(powershell_marks(&s("pwsh.exe", &["-NoLogo", "-ExecutionPolicy", "Bypass"]))[..2], ["-NoExit", "-EncodedCommand"]);
        for a in ["-c", "-File", "-enc", "-ec", "/Command"] {
            assert!(powershell_marks(&s("pwsh.exe", &[a, "x"])).is_empty(), "{a}");
        }
        assert!(powershell_marks(&s("cmd.exe", &[])).is_empty());
    }
}
