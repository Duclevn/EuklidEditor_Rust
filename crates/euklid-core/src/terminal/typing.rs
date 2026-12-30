//! What the window types into a shell: quoted for that shell, and refused when it would run as something else.
use super::links::clean;
use std::path::Path;

/// The most that is typed at once.
const LARGEST: usize = 1024 * 1024;
pub const LONGEST_NOTE: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShellKind {
    PowerShell,
    CommandPrompt,
    GitBash,
    Wsl,
    Posix,
}

/// The text to type, or why it can't be typed.
pub type Typed = Result<String, String>;

const BAD_NAME: &str = "The name of the file has characters the Terminal cannot type.";
const PERCENT: &str = "Command Prompt cannot run a path with % or ! in it; use PowerShell.";
const NOT_RUN: &str = "Files of this type cannot be run.";

fn no<T>(why: &str) -> Result<T, String> {
    Err(why.into())
}
fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_control())
}
fn native(p: &str) -> String {
    if cfg!(windows) {
        p.replace('/', "\\")
    } else {
        p.into()
    }
}
fn forward(p: &str) -> String {
    p.replace('\\', "/")
}

/// Every quote PowerShell knows is doubled; `$`, a backtick and `&` stay as they are.
fn quote_powershell(s: &str) -> String {
    let mut q = String::from("'");
    for c in s.chars() {
        q.push(c);
        if matches!(c, '\'' | '\u{2018}'..='\u{201B}') {
            q.push(c);
        }
    }
    q + "'"
}
fn quote_posix(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
/// `%` expands inside quotes too, and so does `!` in a prompt with delayed expansion.
fn cmd_can_quote(s: &str) -> bool {
    !s.contains(['%', '!', '"'])
}
fn wsl_path(p: &str) -> Option<String> {
    let b = p.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\') {
        return Some(format!("/mnt/{}{}", (b[0] as char).to_ascii_lowercase(), forward(&p[2..])));
    }
    (p.starts_with('/') && !p.starts_with("//")).then(|| p.into())
}
/// Command Prompt looks in the current folder before PATH, so a `python.bat` beside the script would run instead of Python.
/// The variable turns that off for this one command; the shell of the user stays as it was.
fn without_current_folder(c: String) -> String {
    format!("\"%ComSpec%\" /d /c set NoDefaultCurrentDirectoryInExePath=1^&{c}")
}

pub fn shell_kind(program: &str) -> ShellKind {
    match program.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase().as_str() {
        "pwsh.exe" | "powershell.exe" | "pwsh" | "powershell" => ShellKind::PowerShell,
        "cmd.exe" => ShellKind::CommandPrompt,
        "wsl.exe" => ShellKind::Wsl,
        "bash.exe" => ShellKind::GitBash,
        _ => ShellKind::Posix,
    }
}

fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase())
}
pub fn can_run(path: &str) -> bool {
    matches!(extension(path).as_str(), "ps1" | "bat" | "cmd" | "py" | "js" | "mjs" | "sh")
}

pub fn run_file(path: &str, shell: ShellKind) -> Typed {
    use ShellKind::*;
    if path.is_empty() || has_control(path) {
        return no(BAD_NAME);
    }
    if !can_run(path) {
        return no(NOT_RUN);
    }
    let e = extension(path);
    let e = match e.as_str() {
        "cmd" => "bat",
        "mjs" => "js",
        e => e,
    };
    let n = native(path);
    let far = "A shell script on a network path cannot be run through WSL.";
    Ok(match shell {
        PowerShell => match e {
            "bat" | "ps1" => format!("& {}", quote_powershell(&n)),
            "py" => format!("python {}", quote_powershell(&n)),
            "js" => format!("node {}", quote_powershell(&n)),
            _ => format!("wsl -e bash {}", quote_powershell(&wsl_path(path).ok_or(far)?)),
        },
        CommandPrompt => {
            if !cmd_can_quote(&n) {
                return no(PERCENT);
            }
            match e {
                "bat" => format!("call \"{n}\""),
                "ps1" => without_current_folder(format!("powershell -ExecutionPolicy Bypass -File \"{n}\"")),
                "py" => without_current_folder(format!("python \"{n}\"")),
                "js" => without_current_folder(format!("node \"{n}\"")),
                _ => without_current_folder(format!("wsl -e bash \"{}\"", wsl_path(path).ok_or(far)?)),
            }
        }
        GitBash => {
            let q = quote_posix(&forward(path));
            match e {
                "bat" => return no("A batch file runs in PowerShell or Command Prompt: pick one in the Terminal's shell list."),
                "ps1" => format!("powershell.exe -ExecutionPolicy Bypass -File {q}"),
                "py" => format!("python {q}"),
                "js" => format!("node {q}"),
                _ => format!("bash {q}"),
            }
        }
        Wsl => {
            let q = quote_posix(&wsl_path(path).ok_or("WSL cannot reach a file on a network path.")?);
            match e {
                "bat" | "ps1" => return no("This file runs in a Windows shell: pick PowerShell or Command Prompt in the Terminal's shell list."),
                "py" => format!("python3 {q}"),
                "js" => format!("node {q}"),
                _ => format!("bash {q}"),
            }
        }
        Posix => {
            let q = quote_posix(path);
            match e {
                "bat" => return no("A batch file runs only in a Windows shell."),
                "ps1" => format!("pwsh -File {q}"),
                "py" => format!("python3 {q}"),
                "js" => format!("node {q}"),
                _ => format!("bash {q}"),
            }
        }
    })
}

pub fn change_folder(folder: &str, shell: ShellKind) -> Typed {
    if folder.is_empty() || has_control(folder) {
        return no(BAD_NAME);
    }
    let n = native(folder);
    Ok(match shell {
        ShellKind::PowerShell => format!("Set-Location -LiteralPath {}", quote_powershell(&n)),
        ShellKind::CommandPrompt if !cmd_can_quote(&n) => return no(PERCENT),
        ShellKind::CommandPrompt => format!("cd /d \"{n}\""),
        ShellKind::GitBash => format!("cd {}", quote_posix(&forward(folder))),
        ShellKind::Wsl => format!("cd {}", quote_posix(&wsl_path(folder).ok_or("WSL cannot reach a network folder.")?)),
        ShellKind::Posix => format!("cd {}", quote_posix(folder)),
    })
}

/// A path as it is written for people and agents: `/` between folders, relative when it is inside `base`.
pub(super) fn shown_path(path: &str, base: &str) -> String {
    let tidy = |p: &str| forward(&clean(Path::new(&forward(p))).to_string_lossy());
    let name = tidy(path);
    if !base.is_empty() {
        let mut base = tidy(base);
        if !base.ends_with('/') {
            base.push('/');
        }
        // Without case, as the names of Windows' drives are.
        if name.len() > base.len() && name.is_char_boundary(base.len()) && name[..base.len()].to_lowercase() == base.to_lowercase() {
            return name[base.len()..].to_owned();
        }
    }
    name
}

/// `src/a.rs:10-20 `, for the prompt of a program that takes no links. Lines count from 1; 0 for none.
pub fn file_reference(path: &str, workspace: &str, first: usize, last: usize) -> Typed {
    if path.is_empty() || has_control(path) || path.contains('"') {
        return no(BAD_NAME);
    }
    let mut r = shown_path(path, workspace);
    if first > 0 {
        r += &format!(":{first}");
        if last > first {
            r += &format!("-{last}");
        }
    }
    if r.contains(' ') {
        r = format!("\"{r}\"");
    }
    Ok(r + " ")
}

pub fn note(path: &str, workspace: &str, first: usize, last: usize, note: &str) -> Typed {
    let n = note.trim();
    if n.is_empty() {
        return no("Type a note first.");
    }
    if has_control(n) {
        return no("A note is one line of plain text.");
    }
    if n.chars().count() > LONGEST_NOTE {
        return Err(format!("A note can be {LONGEST_NOTE} characters at most."));
    }
    Ok(format!("{} \u{2014} {n}", file_reference(path, workspace, first, last)?.trim_end()))
}

/// Paths dropped on the terminal, quoted only where the shell would read more than a name.
pub fn dropped_paths(paths: &[String], shell: ShellKind) -> Typed {
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.:/\\-+".contains(c) || (!c.is_ascii() && c.is_alphanumeric()));
    let or = |s: String, quote: &dyn Fn(&str) -> String| if plain(&s) { s } else { quote(&s) };
    if paths.is_empty() {
        return no("There is nothing to type.");
    }
    let mut text = String::new();
    for p in paths {
        if p.is_empty() || has_control(p) {
            return no(BAD_NAME);
        }
        text += &match shell {
            ShellKind::PowerShell => or(native(p), &quote_powershell),
            ShellKind::CommandPrompt if !cmd_can_quote(p) => return no(PERCENT),
            ShellKind::CommandPrompt => or(native(p), &|s| format!("\"{s}\"")),
            ShellKind::GitBash => or(forward(p), &quote_posix),
            ShellKind::Wsl => or(wsl_path(p).ok_or("WSL cannot reach a file on a network path.")?, &quote_posix),
            // A backslash is a character of the name here.
            ShellKind::Posix if p.contains('\\') => quote_posix(p),
            ShellKind::Posix => or(p.clone(), &quote_posix),
        };
        text.push(' ');
    }
    if text.len() > LARGEST {
        return no("The paths are over the Terminal's 1 MiB input limit.");
    }
    Ok(text)
}

/// A text as it is typed: Enter for each line break and at the end. A control character would be a key, so it is refused.
pub fn input(text: &str) -> Typed {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    let t = t.trim_end_matches('\n');
    if t.trim().is_empty() {
        return no("There is nothing to run.");
    }
    if t.chars().any(|c| c.is_control() && c != '\t' && c != '\n') {
        return no("The text holds control characters, which the Terminal would type as keys.");
    }
    if t.len() + 1 > LARGEST {
        return no("The text is over the Terminal's 1 MiB input limit.");
    }
    Ok(t.replace('\n', "\r") + "\r")
}

fn is_shell_language(info: &str) -> bool {
    let word = info.trim().split(|c: char| c.is_whitespace() || c == '{').next().unwrap_or("").to_lowercase();
    ["powershell", "pwsh", "ps1", "cmd", "bat", "sh", "bash", "shell", "console"].contains(&word.as_str())
}

/// The text of the block of shell commands around a line (counted from 0) of a Markdown document.
pub fn shell_block(markdown: &str, line: usize) -> Option<String> {
    let lines: Vec<&str> = markdown.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    // The indent, the mark and how often it stands, and the rest.
    let fence = |l: &str| {
        let t = l.trim_start_matches(' ');
        let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let rest = t.trim_start_matches(mark);
        let n = t.len() - rest.len();
        (n >= 3 && l.len() - t.len() <= 3).then(|| (mark, n, rest.to_owned()))
    };
    let mut i = 0;
    while i < lines.len() && i <= line {
        let Some((mark, n, info)) = fence(lines[i]).filter(|f| f.0 != '`' || !f.2.contains('`')) else {
            i += 1;
            continue;
        };
        let end = (i + 1..lines.len()).find(|&j| fence(lines[j]).is_some_and(|f| f.0 == mark && f.1 >= n && f.2.trim().is_empty()));
        let last = end.unwrap_or(lines.len() - 1);
        if line <= last {
            return is_shell_language(&info).then(|| lines[(i + 1).min(lines.len())..end.unwrap_or(lines.len())].join("\n"));
        }
        i = last + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::ShellKind::*;
    use super::*;

    #[test]
    fn shells_and_files_that_run() {
        for (p, k) in [
            ("C:/Program Files/PowerShell/7/pwsh.exe", PowerShell),
            (r"C:\Windows\System32\WindowsPowerShell\v1.0\POWERSHELL.EXE", PowerShell),
            (r"C:\Windows\System32\cmd.exe", CommandPrompt),
            (r"C:\Program Files\Git\bin\bash.exe", GitBash),
            (r"C:\Windows\System32\wsl.exe", Wsl),
            ("/bin/zsh", Posix),
        ] {
            assert_eq!(shell_kind(p), k);
        }
        assert!(["a.ps1", "A.BAT", "b.cmd", "c.py", "d.js", "e.mjs", "f.sh", "C:/x y/g.Py"].iter().all(|p| can_run(p)));
        assert!(!["a.md", "b.json", "d", "e.cpp", ".gitignore", "f.ps1.txt", "g.cjs"].iter().any(|p| can_run(p)));
    }

    #[test]
    fn runs_a_file_in_each_shell() {
        let guard = |s: &str| Ok(format!("\"%ComSpec%\" /d /c set NoDefaultCurrentDirectoryInExePath=1^&{s}"));
        let ok = |s: &str| Ok::<String, String>(s.to_owned());
        assert_eq!(run_file("C:/Dev/my scripts/run it.ps1", PowerShell), ok(&format!("& '{}'", native("C:/Dev/my scripts/run it.ps1"))));
        assert_eq!(run_file("C:/Dev/$x`y.py", PowerShell), ok(&format!("python '{}'", native("C:/Dev/$x`y.py"))));
        assert_eq!(run_file("C:/Dev/it's.js", PowerShell), ok(&format!("node '{}'", native("C:/Dev/it''s.js"))));
        assert_eq!(run_file("C:/Dev/\u{2018}x\u{2019}.mjs", PowerShell), ok(&format!("node '{}'", native("C:/Dev/\u{2018}\u{2018}x\u{2019}\u{2019}.mjs"))));
        assert_eq!(run_file("D:/work/x y/build.sh", PowerShell), ok("wsl -e bash '/mnt/d/work/x y/build.sh'"));
        assert!(run_file("//server/share/a.sh", PowerShell).is_err());
        assert_eq!(run_file("C:/Dev/my dir/a.bat", CommandPrompt), ok(&format!("call \"{}\"", native("C:/Dev/my dir/a.bat"))));
        assert_eq!(run_file("C:/Dev/a b.ps1", CommandPrompt), guard(&format!("powershell -ExecutionPolicy Bypass -File \"{}\"", native("C:/Dev/a b.ps1"))));
        assert_eq!(run_file("C:/Dev/a.sh", CommandPrompt), guard("wsl -e bash \"/mnt/c/Dev/a.sh\""));
        assert!(run_file("C:/Dev/100%/a.py", CommandPrompt).is_err() && run_file("C:/Dev/100%/a.py", PowerShell).is_ok());
        assert_eq!(run_file("C:/Dev/it's.sh", GitBash), ok("bash 'C:/Dev/it'\\''s.sh'"));
        assert!(run_file("C:/Dev/a.bat", GitBash).is_err());
        assert_eq!(run_file("C:/Dev/a b/x.py", Wsl), ok("python3 '/mnt/c/Dev/a b/x.py'"));
        assert!(run_file("C:/Dev/x.ps1", Wsl).is_err());
        assert_eq!(run_file("/home/me/x y.py", Posix), ok("python3 '/home/me/x y.py'"));
        assert_eq!(run_file("/home/me/x.ps1", Posix), ok("pwsh -File '/home/me/x.ps1'"));
        assert!(run_file("C:/Dev/readme.md", PowerShell).is_err() && run_file("C:/Dev/a\nb.py", PowerShell).is_err() && run_file("", Posix).is_err());
    }

    #[test]
    fn changes_the_folder() {
        assert_eq!(change_folder("C:/Dev/it's", PowerShell).unwrap(), format!("Set-Location -LiteralPath '{}'", native("C:/Dev/it''s")));
        assert_eq!(change_folder("D:/Dev/a b", CommandPrompt).unwrap(), format!("cd /d \"{}\"", native("D:/Dev/a b")));
        assert_eq!(change_folder("C:/Dev/a b", Wsl).unwrap(), "cd '/mnt/c/Dev/a b'");
        assert_eq!(change_folder("/home/me/a b", Posix).unwrap(), "cd '/home/me/a b'");
        assert!(change_folder("//server/share", Wsl).is_err() && change_folder("C:/work/!USERNAME!", CommandPrompt).is_err());
    }

    #[test]
    fn typed_text() {
        assert_eq!(input("a\nb\r\nc\rd\n\n").unwrap(), "a\rb\rc\rd\r");
        assert_eq!(input("\tindented\n  two").unwrap(), "\tindented\r  two\r");
        for bad in ["", "  \n\t \n", "a\u{3} b", "a\u{1b}[31m", "a\u{7f}", "a\u{85}"] {
            assert!(input(bad).is_err(), "{bad:?}");
        }
        assert!(input(&"x".repeat(LARGEST - 1)).is_ok() && input(&"x".repeat(LARGEST)).is_err());
    }

    #[test]
    fn blocks_of_shell_commands() {
        let doc = "# Title\ntext\n```bash\necho one\necho two\n```\nbetween\n~~~python\nprint(1)\n~~~\n````powershell\nGet-Date\n```\nGet-Location\n````\n```sh\nls\npwd";
        for n in [0, 1, 6, 7, 8, 9] {
            assert_eq!(shell_block(doc, n), None, "{n}");
        }
        for n in 2..6 {
            assert_eq!(shell_block(doc, n).as_deref(), Some("echo one\necho two"));
        }
        assert_eq!(shell_block(doc, 12).as_deref(), Some("Get-Date\n```\nGet-Location"));
        assert_eq!(shell_block(doc, 17).as_deref(), Some("ls\npwd"));
        assert_eq!(shell_block("``` not `a` fence\necho\n", 1), None);
        assert_eq!(shell_block("```cmd\r\ndir\r\n```\r\n", 1).as_deref(), Some("dir"));
        assert_eq!(shell_block("   ```sh\n   ls\n   ```\n", 1).as_deref(), Some("   ls"));
        assert_eq!(shell_block("    ```sh\n    ls\n    ```\n", 1), None);
        assert_eq!(shell_block("```sh", 0).as_deref(), Some(""));
        assert!(is_shell_language("bash{.numberLines}") && is_shell_language(" SH title") && !is_shell_language("bashful"));
    }

    #[test]
    fn references_and_notes() {
        let r = |p, w, a, b| file_reference(p, w, a, b).unwrap();
        assert_eq!(r("C:/Dev/proj/src/main.cpp", "C:/Dev/proj", 10, 20), "src/main.cpp:10-20 ");
        assert_eq!(r("C:\\Dev\\proj\\src\\main.cpp", "c:\\dev\\proj\\", 7, 7), "src/main.cpp:7 ");
        assert_eq!(r("C:/Dev/proj2/x.txt", "C:/Dev/proj", 1, 1), "C:/Dev/proj2/x.txt:1 ");
        assert_eq!(r("C:/Dev/proj/my dir/a b.txt", "C:/Dev/proj", 2, 3), "\"my dir/a b.txt:2-3\" ");
        assert_eq!(r("C:/Dev/proj/a.txt", "", 5, 2), "C:/Dev/proj/a.txt:5 ");
        assert!(file_reference("C:/a\"b.txt", "", 1, 1).is_err() && file_reference("", "", 1, 1).is_err());
        assert_eq!(note("C:/Dev/proj/a b.txt", "C:/Dev/proj", 3, 3, "  padded  ").unwrap(), "\"a b.txt:3\" \u{2014} padded");
        assert!(note("C:/x", "", 1, 1, " \t ").is_err() && note("C:/x", "", 1, 1, "a\nb").is_err());
        assert!(note("C:/x", "", 1, 1, &"n".repeat(500)).is_ok() && note("C:/x", "", 1, 1, &"n".repeat(501)).is_err());
    }

    #[test]
    fn dropped() {
        let d = |p: &[&str], k| dropped_paths(&p.iter().map(|s| s.to_string()).collect::<Vec<_>>(), k);
        assert_eq!(d(&["C:/Dev/a.txt", "C:/b.md"], PowerShell).unwrap(), format!("{} {} ", native("C:/Dev/a.txt"), native("C:/b.md")));
        assert_eq!(d(&["C:/Dev/$x (1).txt"], PowerShell).unwrap(), format!("'{}' ", native("C:/Dev/$x (1).txt")));
        assert_eq!(d(&["C:\\Dev\\a b.txt"], GitBash).unwrap(), "'C:/Dev/a b.txt' ");
        assert_eq!(d(&["C:/Dev/a b.txt", "C:/x.txt"], Wsl).unwrap(), "'/mnt/c/Dev/a b.txt' /mnt/c/x.txt ");
        assert_eq!(d(&["/home/me/it's here"], Posix).unwrap(), "'/home/me/it'\\''s here' ");
        assert_eq!(d(&["C:/Dev/\u{e9}t\u{e9}.txt"], GitBash).unwrap(), "C:/Dev/\u{e9}t\u{e9}.txt ");
        assert!(d(&["D:/50%/a.txt"], CommandPrompt).is_err() && d(&[], PowerShell).is_err() && d(&["C:/a\nb"], PowerShell).is_err());
    }
}
