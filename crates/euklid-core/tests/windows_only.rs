//! What only a real Windows can show: junctions, device names, and how Command Prompt reads what is typed.
#![cfg(windows)]
use euklid_core::terminal::links::{reported_folder, resolve, Folders};
use euklid_core::terminal::typing::{run_file, ShellKind};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}
/// A junction needs no rights, a symbolic link does.
fn junction(at: &Path, to: &Path) {
    let ok = Command::new("cmd.exe").args(["/c", "mklink", "/J"]).arg(at).arg(to).stdout(Stdio::null()).status().unwrap().success();
    assert!(ok && at.is_dir());
}

#[test]
fn no_file_of_the_workspace_is_reached_through_a_junction() {
    let d = tempfile::tempdir().unwrap();
    let w = d.path().join("workspace");
    let secret = d.path().join("outside").join("secret.txt");
    write(&secret, "x");
    write(&w.join("src").join("main.cpp"), "x");
    write(&w.join("top.txt"), "x");
    junction(&w.join("out"), &d.path().join("outside"));
    junction(&w.join("inner"), &w.join("src"));
    let f = Folders { workspace: Some(w.clone()), ..Default::default() };
    for no in ["out/secret.txt", r"OUT\secret.txt", "inner/main.cpp", "nul", "CON.txt", r"C:\Dev\nul\a.txt", "/home/user/a.txt", "C:foo.txt", "/mnt/zz/x"] {
        assert_eq!(resolve(no, &f), None, "{no}");
    }
    // However the output writes the folder.
    let loud = w.to_string_lossy().to_uppercase() + r"\OUT\secret.txt";
    assert_eq!(resolve(&loud, &f), None);
    assert_eq!(resolve("src/main.cpp", &f), Some(w.join("src").join("main.cpp")));
    let text = secret.to_string_lossy().into_owned();
    assert_eq!(resolve(&text, &f), Some(secret.clone()));
    let wsl = format!("/mnt/{}{}", text[..1].to_lowercase(), text[2..].replace('\\', "/"));
    assert_eq!(resolve(&wsl, &f), Some(secret));
    let remote = Folders { shell: Some(PathBuf::from(r"\\server\share")), ..f.clone() };
    assert_eq!(resolve("top.txt", &remote), Some(w.join("top.txt")));
}

#[test]
fn folders_that_shells_report() {
    for (say, want) in [
        ("file://host/C:/Users/me", Some(r"C:\Users\me")),
        ("file:///C:/Program%20Files/x", Some(r"C:\Program Files\x")),
        ("file://wsl/mnt/c/Users/me", Some(r"C:\Users\me")),
        ("file://wsl/home/me", None),
        (r#""C:\Dev\d\"#, None),
        (r#""C:\Dev""#, Some(r"C:\Dev")),
        (r"relative\dir", None),
        (r"\\server\share", None),
        (r"C:\a*b", None),
    ] {
        assert_eq!(reported_folder(say), want.map(PathBuf::from), "{say}");
    }
}

/// Run Active File starts the tool from PATH also when a program of that name lies beside the file, and leaves the
/// lookup of the user's own shell as it is.
#[test]
fn command_prompt_takes_the_tool_from_the_path() {
    let d = tempfile::tempdir().unwrap();
    let (tools, folder) = (d.path().join("tools"), d.path().join("a & b"));
    write(&tools.join("node.bat"), "@echo \"FROM-PATH:%~1\"\r\n");
    write(&folder.join("node.bat"), "@echo FROM-FOLDER\r\n");
    let script = folder.join("run me.js");
    write(&script, "");
    let line = run_file(&script.to_string_lossy(), ShellKind::CommandPrompt).unwrap();
    let mut shell = Command::new("cmd.exe")
        .args(["/d", "/q"])
        .current_dir(&folder)
        .env_remove("NoDefaultCurrentDirectoryInExePath")
        .env("PATH", format!("{};{}\\System32", tools.display(), std::env::var("SystemRoot").unwrap()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let typed = format!("{line}\r\nif defined NoDefaultCurrentDirectoryInExePath (echo STILL-SET) else (echo NOT-SET)\r\nnode x\r\nexit\r\n");
    shell.stdin.take().unwrap().write_all(typed.as_bytes()).unwrap();
    let out = String::from_utf8_lossy(&shell.wait_with_output().unwrap().stdout).into_owned();
    assert!(out.contains(&format!("FROM-PATH:{}", script.display())), "{out}");
    assert!(out.contains("NOT-SET") && out.contains("FROM-FOLDER"), "{out}");
}
