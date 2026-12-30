//! `test_editor_environment.cpp` and the PATH part of `test_agent_profiles.cpp` of 1.1.1.
use euklid_core::terminal::environment::*;

fn list(l: &[(&str, &str)]) -> Vec<(String, String)> {
    l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}
fn run(own: &[(&str, &str)], inherited: &[(&str, &str)], commands: Option<&str>, profile: &str, windows: bool) -> Vec<(String, String)> {
    let (own, inherited) = (list(own), list(inherited));
    entries(&Input { commands, profile, version: "1.0.0", own: &own, inherited: &inherited, windows })
}
fn get<'a>(e: &'a [(String, String)], name: &str) -> Option<&'a str> {
    e.iter().rev().find(|x| x.0 == name).map(|x| x.1.as_str())
}

#[test]
fn what_a_shell_gets() {
    const F: Option<&str> = Some(r"C:\App\tools");
    let e = run(&[], &[("Path", r"C:\Windows;C:\Tools"), ("TERM_PROGRAM", "vscode")], F, "", true);
    assert_eq!((get(&e, "EDITOR"), get(&e, "VISUAL")), (Some(EDITOR), Some(EDITOR)));
    assert_eq!((get(&e, "TERM_PROGRAM"), get(&e, "TERM_PROGRAM_VERSION")), (Some("EuklidEditor"), Some("1.0.0")));
    assert_eq!(get(&e, "PATH"), Some(r"C:\App\tools;C:\Windows;C:\Tools"));
    assert_eq!(get(&e, "EUKLID_PROFILE"), None);
    assert_eq!(get(&run(&[], &[], F, "work-1", true), "EUKLID_PROFILE"), Some("work-1"));

    // The user's own choice wins, in the terminal profile or in the system.
    let e = run(&[("EDITOR", "code --wait"), ("Path", r"D:\Own")], &[("PATH", "x")], F, "", true);
    assert_eq!((get(&e, "EDITOR"), get(&e, "VISUAL"), get(&e, "PATH")), (None, Some(EDITOR), Some(r"C:\App\tools;D:\Own")));
    let e = run(&[], &[("VISUAL", "vim"), ("EDITOR", "")], F, "", true);
    assert_eq!((get(&e, "VISUAL"), get(&e, "EDITOR")), (None, Some(EDITOR)));

    assert_eq!(get(&run(&[], &[("PATH", r"c:\app\TOOLS;C:\Windows")], F, "", true), "PATH"), None);
    assert_eq!(get(&run(&[], &[], F, "", true), "PATH"), F);
    assert_eq!(run(&[], &[("PATH", "x")], None, "work", true).len(), 2);
    let e = run(&[], &[("PATH", "/usr/bin"), ("path", "/wrong")], Some("/t"), "", false);
    assert_eq!(get(&e, "PATH"), Some("/t:/usr/bin"));
}

#[test]
fn a_path_after_an_installer() {
    assert_eq!(
        merged_path(r"C:\Windows;C:\Program Files\nodejs\;C:\Users\me\AppData\Roaming\npm", r"C:\Tools\euklid;C:\windows\;C:\Program Files\nodejs", true),
        r"C:\Tools\euklid;C:\windows\;C:\Program Files\nodejs;C:\Users\me\AppData\Roaming\npm"
    );
    assert_eq!(merged_path("/usr/bin:/bin", "/opt/x:/usr/bin/", false), "/opt/x:/usr/bin/:/bin");
    assert_eq!(merged_path(r"C:\;;", r"c:\", true), r"c:\");
}

#[test]
fn commands_on_a_path() {
    let there = [r"C:\npm\claude.cmd", r"C:\bin\codex.exe", r"D:\gemini.exe"];
    let find = |c: &str, p: &str| find_command(c, p, true, |f| there.contains(&f));
    assert_eq!(find("claude", r#";"C:\npm" ;C:\bin"#).as_deref(), Some(there[0]));
    assert_eq!(find("codex", r"C:\npm;C:\bin\").as_deref(), Some(there[1]));
    assert_eq!(find("gemini", r"D:\").as_deref(), Some(there[2]));
    assert_eq!(find("codex.exe", r"C:\bin").as_deref(), Some(there[1]));
    for (c, p) in [("pi", r"C:\npm"), ("", r"C:\npm"), (r"..\codex", r"C:\bin"), ("codex", "")] {
        assert_eq!(find(c, p), None);
    }
    assert_eq!(find_command("claude", "/a::/b", false, |f| f == "/b/claude").as_deref(), Some("/b/claude"));
}
