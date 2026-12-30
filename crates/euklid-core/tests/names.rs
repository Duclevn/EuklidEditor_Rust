//! What 1.1.1 checks of names: files, paths, keys, languages, symbols and the letters typed in Go to File.
//! (test_file_name_rules, test_path_identity, test_keybindings, test_languages, test_symbol_outline, test_quick_open)
use euklid_core::keybindings::{self as keys, Binding, Keys};
use euklid_core::outline::{self, Syntax};
use euklid_core::{files, fuzzy, languages, search_files};
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[test]
fn names_a_file_may_have() {
    let bad = |n: &str| files::name_problem(n).is_some();
    for n in ["", "a/b", "..", ".", "CON", "nul", "Aux.txt", "com1", "LPT9.log", "con .md", "CONOUT$", "conin$", "com¹", "LPT³.x", "a.", "a ", "...", "a:b", "a*", "what?", "a|b", "<a>", "\"q\"", "tab\there", "a\\b", "\u{1}"] {
        assert!(bad(n), "{n:?} is refused");
    }
    for n in ["notes.md", ".gitignore", "console.txt", "com10", "com0", "lpt", "nul-file", "my.con", "Ünïcode name.md", "a b.txt", "tệp mới.md", "ghi chú (1).txt"] {
        assert!(!bad(n), "{n:?} is accepted");
    }
}

#[test]
fn paths_after_a_rename() {
    let moved = |p: &str, a: &str, b: &str| files::renamed(Path::new(p), Path::new(a), Path::new(b)).map(|p| p.to_string_lossy().replace('\\', "/"));
    assert_eq!(moved("/w/folder/inner/Note.md", "/w/folder", "/w/renamed").as_deref(), Some("/w/renamed/inner/Note.md"));
    assert_eq!(moved("/w/folder", "/w/folder", "/w/renamed").as_deref(), Some("/w/renamed"));
    assert_eq!(moved("/w/folder2/a.txt", "/w/folder", "/w/renamed"), None);
    assert_eq!(moved("/w/a.txt", "/w/a.txt/b", "/w/c"), None);
    assert_eq!(moved("/w/Folder/a.txt", "/w/folder", "/w/x").is_some(), cfg!(windows));
}

#[test]
fn one_file_by_two_names() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("folder/inner")).unwrap();
    let note = d.path().join("folder/inner/Note.md");
    std::fs::write(&note, "x").unwrap();
    let same = |a: &Path, b: &Path| files::identity(a) == files::identity(b);
    assert!(same(&note, &d.path().join("folder/./inner/Note.md")));
    assert!(same(&note, &d.path().join("folder/inner/../inner/Note.md")));
    assert!(!same(&note, &d.path().join("folder/Note.md")));
    assert_eq!(same(&note, &d.path().join("FOLDER/inner/note.MD")), cfg!(windows));
    // A file that is not there keeps its place.
    assert!(same(&d.path().join("folder/./gone.txt"), &d.path().join("folder/gone.txt")));
    assert_eq!(files::below(d.path(), &note).as_deref(), Some("folder/inner/Note.md"));
    assert_eq!(files::below(&d.path().join("folder"), d.path()), None);
    assert_eq!(files::below(&d.path().join("fold"), &note), None);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.path().join("folder"), d.path().join("link")).unwrap();
        assert!(same(&note, &d.path().join("link/inner/Note.md")));
        assert_eq!(files::below(&d.path().join("link"), &note).as_deref(), Some("inner/Note.md"));
    }
}

#[test]
fn keys_are_read_as_vs_code_writes_them() {
    for (from, to) in [
        ("ctrl+shift+o", "Ctrl+Shift+O"),
        ("shift+ctrl+alt+meta+f12", "Ctrl+Alt+Shift+Meta+F12"),
        ("Ctrl+K  Ctrl+U", "Ctrl+K Ctrl+U"),
        ("ctrl+enter", "Ctrl+Enter"),
        ("escape", "Esc"),
        ("alt+pagedown", "Alt+PageDown"),
        ("ctrl+`", "Ctrl+`"),
        ("ctrl+\\", "Ctrl+\\"),
        ("ctrl++", "Ctrl++"),
    ] {
        assert_eq!(keys::normalize(from).as_deref(), Ok(to));
    }
    assert!(keys::normalize("ctrl+numpad5").unwrap_err().contains("numpad5"));
    assert!(keys::normalize("hyper+a").unwrap_err().contains("hyper"));
    assert!(keys::normalize("ctrl+").is_err());

    let (found, problems) = keys::parse(
        r#"[
            // A comment, with "quotes" and a , comma
            { "key": "ctrl+alt+o", "command": "edit.goToSymbol" }, /* block */
            { "key": "ctrl+d", "command": "-edit.addSelectionToNextFindMatch", "when": "editorTextFocus" },
            { "command": "-edit.deleteLine" },
            { "key": "ctrl+k ctrl+x", "command": "url.open", "args": "http://a//b" },
            { "key": "ctrl+numpad5", "command": "edit.goToLine" },
            { "key": "", "command": "edit.goToLine" },
            { "key": "ctrl+q" },
        ]"#,
    );
    let b = |key: &str, command: &str, remove| Binding { key: key.into(), command: command.into(), remove };
    assert_eq!(found, [b("Ctrl+Alt+O", "edit.goToSymbol", false), b("Ctrl+D", "edit.addSelectionToNextFindMatch", true), b("", "edit.deleteLine", true), b("Ctrl+K Ctrl+X", "url.open", false)]);
    assert_eq!(problems.len(), 3);
    assert!(!keys::parse("{}").1.is_empty() && !keys::parse("[ { ").1.is_empty());
}

#[test]
fn a_key_runs_one_command() {
    let b = |key: &str, command: &str, remove| Binding { key: key.into(), command: command.into(), remove };
    let of = |l: &[(&str, &[&str])]| -> Keys { l.iter().map(|(c, k)| (c.to_string(), k.iter().map(|k| k.to_string()).collect())).collect() };
    let mut k = of(&[("a", &["Ctrl+A"]), ("b", &["Ctrl+B", "F2"]), ("c", &[])]);
    let problems = keys::apply(&mut k, &[b("Ctrl+B", "c", false), b("F3", "c", false), b("Ctrl+A", "a", true), b("F9", "missing", false)]);
    assert_eq!(k, of(&[("a", &[]), ("b", &["F2"]), ("c", &["Ctrl+B", "F3"])]));
    assert_eq!(problems.len(), 1);
    let mut k = of(&[("a", &["Ctrl+A", "F1"]), ("b", &[])]);
    keys::apply(&mut k, &[b("F5", "a", false), b("", "a", true), b("F1", "b", false), b("F1", "b", true)]);
    assert_eq!(k, of(&[("a", &[]), ("b", &[])]));
    let t = keys::template(&[("edit.lowercase", "Transform to Lowercase")], &of(&[("edit.lowercase", &["Ctrl+K Ctrl+L", "Ctrl+Enter"])]));
    assert_eq!(keys::parse(&t), (vec![], vec![]));
    assert!(t.contains("edit.lowercase  Transform to Lowercase  (ctrl+k ctrl+l, ctrl+enter)"));
}

#[test]
fn languages_by_name() {
    let shown = |p: &str| languages::shown_for_path(p).label;
    for l in languages::ALL {
        for x in l.extensions.split(' ').filter(|x| !x.is_empty()) {
            let x = x.trim_start_matches('.');
            assert_eq!(languages::for_path(&format!("C:\\w\\file.{}", x.to_uppercase())).map(|l| l.id), Some(l.id), ".{x}");
            let want = if l.listed { l.label } else { languages::by_id(l.shown_as).map_or("Plain Text", |s| s.label) };
            assert_eq!(shown(&format!("C:/w/file.{x}")), want, ".{x}");
        }
        assert_eq!(languages::by_label(&l.label.to_uppercase()).map(|l| l.id), Some(l.id));
        assert!(l.listed == l.shown_as.is_empty() || !l.listed, "{} is shown as itself", l.label);
        assert!(l.shown_as.is_empty() || languages::by_id(l.shown_as).is_some_and(|s| s.listed));
    }
    assert_eq!(languages::ALL[0].label, "Plain Text");
    for (p, want) in [("C:/w/CMakeLists.txt", "CMake"), ("C:/w/Makefile", "Makefile"), ("C:/w/.gitignore", "Properties"), ("C:/w/notes.TXT", "Plain Text"), ("C:/w/App.TSX", "TypeScript"), ("C:/w/data.CSV", "CSV"), ("C:/w/data.tsv", "TSV")] {
        assert_eq!(shown(p), want, "{p}");
    }
    for (p, id) in [("C:/w/solve.m", "matlab"), ("C:/w/Dockerfile", "dockerfile"), ("/home/me/.bashrc", "shellscript")] {
        assert_eq!(languages::for_path(p).map(|l| l.id), Some(id));
    }
    // A name with no dot is no extension.
    for p in ["r", "m", "v", "d", "json", "ex", "el", "C:/w/py", "C:\\w\\md", "Untitled-1", ""] {
        assert!(languages::for_path(p).is_none(), "{p:?}");
    }
    assert!(languages::for_path("C:/w/x.r").is_some() && languages::for_path("json.json").is_some());
}

#[test]
fn symbols_of_a_file() {
    let of = |p: &str, label: &str| outline::syntax_for(p, languages::by_label(label).unwrap_or(languages::plain_text()));
    for (p, label, want) in [
        ("C:/src/Main.CPP", "", Syntax::CLike),
        ("src/app.tsx", "", Syntax::Script),
        ("/home/me/.bashrc", "", Syntax::Shell),
        ("Untitled-1", "Markdown", Syntax::Markdown),
        ("notes.txt", "Plain Text", Syntax::None),
        ("Untitled-2", "PowerShell", Syntax::PowerShell),
        ("Untitled-3", "TypeScript", Syntax::Script),
        ("C:\\src\\solve.m", "Plain Text", Syntax::None),
        ("View.mm", "", Syntax::CLike),
        ("lib.rs", "", Syntax::CLike),
        ("Untitled-4", "Rust", Syntax::CLike),
        ("solve.m", "C++", Syntax::CLike),
    ] {
        assert_eq!(of(p, label), want, "{p} {label}");
    }
    // Text on one endless line is skipped: it costs no time and hides nothing after it.
    let mut text = String::from("var a=");
    while text.len() < outline::MOST_BYTES - 100 {
        text += "{x:[1,2,(3)],";
    }
    text += "\nfunction later() {\n}\n";
    let start = std::time::Instant::now();
    let o = outline::extract(&text, Syntax::Script);
    assert!(start.elapsed().as_millis() < 500);
    assert_eq!(o.symbols.iter().map(|s| (s.name.as_str(), s.line)).collect::<Vec<_>>(), [("later", 1)]);

    assert_eq!(outline::line_suffix("main.cpp:42"), Some(("main.cpp", 42, 0)));
    assert_eq!(outline::line_suffix(" src/app.ts:7:3 "), Some(("src/app.ts", 7, 3)));
    assert_eq!(outline::line_suffix("C:\\work\\a.txt:12"), Some(("C:\\work\\a.txt", 12, 0)));
    for no in ["main.cpp", ":12", "main.cpp:0", "main.cpp:x", "", ":", "::", "a:99999999999999999999"] {
        assert_eq!(outline::line_suffix(no), None, "{no}");
    }
}

#[test]
fn letters_of_a_name() {
    let m = |p: &str, t: &str| fuzzy::find(p, t);
    assert_eq!(m("mwin", "MainWindow.cpp").unwrap().positions, [0, 4, 5, 6]);
    assert!(m("mwin", "maintain-window-notes.txt").is_some());
    assert!(m("zzqx", "Save As…").is_none() && m("svae", "Save").is_none());
    assert!(m("", "anything").is_some() && m("SAVE", "file.saveAll").is_some());
    assert!(m("ÉCO", "école.md").is_some() && m("eco", "école.md").is_none());
    assert!(m("tiếng", "Tài liệu TIẾNG Việt.md").is_some());
    assert!(m("read", "README.md").unwrap().score > m("read", "src/ui/renderer/area-dialog.cpp").unwrap().score);
    assert!(m("tb", "ui/TitleBar.cpp").unwrap().score > m("tb", "ui/attributes.cpp").unwrap().score);
    assert!(m(&"a".repeat(80), &"a".repeat(90)).is_none());
}

#[test]
fn files_of_a_folder() {
    let d = tempfile::tempdir().unwrap();
    for f in ["README.md", "src/main.cpp", "src/ui/TitleBar.cpp", "docs/guide.md", "node_modules/pkg/index.js", ".git/HEAD", "target/debug/x", "tài liệu/ghi chú.md"] {
        let p = d.path().join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    }
    let walk = |most| search_files::walk(d.path(), most, &AtomicBool::new(false), &|_, _| true);
    assert_eq!(walk(100), (["README.md", "docs/guide.md", "src/main.cpp", "tài liệu/ghi chú.md", "src/ui/TitleBar.cpp", "target/debug/x"].map(String::from).to_vec(), false));
    let (some, more) = walk(2);
    assert!(some.len() == 2 && more);
    #[cfg(unix)]
    {
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("secret.txt"), "x").unwrap();
        std::os::unix::fs::symlink(other.path(), d.path().join("src/linked")).unwrap();
        std::os::unix::fs::symlink(other.path().join("secret.txt"), d.path().join("one.txt")).unwrap();
        assert_eq!(walk(100).0.len(), 6, "links are not followed");
    }
}
