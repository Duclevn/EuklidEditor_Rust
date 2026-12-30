//! What 1.1.1 checks of its search in files and its replacing (tests/test_text_search.cpp), and a comparison of both with
//! a plain search on random texts.
use euklid_core::encoding;
use euklid_core::files::{self, hash};
use euklid_core::find::{differs_only_in_case, preserve_case, Finder, Options, MAX_REPLACEMENT};
use euklid_core::globs::Globs;
use euklid_core::search_files::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const PLAIN: Options = Options { case_sensitive: false, whole_word: false, regex: false };
const CASE: Options = Options { case_sensitive: true, ..PLAIN };
const WORD: Options = Options { whole_word: true, ..PLAIN };
const REGEX: Options = Options { regex: true, ..PLAIN };

fn finder(text: &str, o: Options) -> Finder {
    Finder::new(text, o).unwrap()
}
fn find(text: &str, what: &str, o: Options) -> Vec<Match> {
    search_text(text, &finder(what, o), 100, &AtomicBool::new(false))
}
fn shown(m: &Match) -> &str {
    &m.preview[m.shown.clone()]
}
fn query(text: &str, options: Options) -> Query {
    Query { text: text.into(), options, include: Globs::default(), exclude: Globs::default(), open: HashMap::new() }
}
fn globs(s: &str) -> Globs {
    Globs::parse(s).unwrap()
}
fn glob(list: &str, path: &str) -> bool {
    globs(list).matches(path)
}
fn found(root: &Path, q: &Query) -> (Vec<FileResult>, Summary) {
    let mut v = vec![];
    let s = run(root, q, &AtomicBool::new(false), |f| v.push(f)).unwrap();
    (v, s)
}
fn paths(root: &Path, q: &Query) -> BTreeSet<String> {
    found(root, q).0.into_iter().map(|f| f.path).collect()
}
fn set(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| s.to_string()).collect()
}
fn write(root: &Path, name: &str, bytes: impl AsRef<[u8]>) {
    let p = root.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}
fn wide(text: &str) -> Vec<u8> {
    [0xFEFFu16].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
}
fn replaced(text: &str, what: &str, o: Options, with: &str, keep_case: bool, skip: &[usize]) -> String {
    let skip = skip.iter().copied().collect();
    let r = Replacement { text: with, keep_case, skip: &skip };
    apply(text, &plan(text, &finder(what, o), &r, &mut MAX_REPLACEMENT.clone()).unwrap())
}

#[test]
fn what_is_asked() {
    assert!(Finder::new("", PLAIN).is_err(), "nothing is not everything");
    assert!(Finder::new("(", REGEX).err().unwrap().starts_with("The regular expression is not valid"));
    assert!(Finder::new("(", PLAIN).is_ok());
    assert_eq!((find("axb", "a.b", PLAIN).len(), find("a.b", "a.b", PLAIN).len(), find("axb", "a.b", REGEX).len()), (0, 1, 1));
    assert_eq!((find("Foo foo", "foo", PLAIN).len(), find("Foo foo", "foo", CASE).len()), (2, 1));
    assert_eq!(find("cat concat cat_x cat.", "cat", WORD).len(), 2);
    assert_eq!(find("ÉCOLE", "école", PLAIN).len(), 1);
    assert!(find("abc", "x*", REGEX).is_empty(), "nothing is no result");
    assert_eq!(finder("$", REGEX).ranges("ab"), [2..2]);
    assert_eq!(finder("$", REGEX).ranges(""), [0..0]);
    assert_eq!(finder(r"(?<=a)b|\p{Lu}", Options { regex: true, ..CASE }).ranges("abZ"), [1..2, 2..3]);
    assert_eq!(finder("a.b", WORD).ranges("a.b xa.b a.bc a.b"), [0..3, 14..17]);
}

#[test]
fn places_and_excerpts() {
    let at = |v: &[Match]| v.iter().map(|m| (m.line, m.column)).collect::<Vec<_>>();
    assert_eq!(at(&find("a\r\nb foo\rc\nfoo foo", "foo", PLAIN)), [(1, 2), (3, 0), (3, 4)]);
    assert_eq!(search_text("foo foo foo", &finder("foo", PLAIN), 2, &AtomicBool::new(false)).len(), 2);
    let two = find("twin and twin", "twin", PLAIN);
    assert!(two[0].preview == two[1].preview && two[0].shown == (0..4) && two[1].shown == (9..13));
    let emoji = &find("😀 x", "x", PLAIN)[0];
    assert_eq!((emoji.column, emoji.length, shown(emoji)), (2, 1, "x"));
    let indented = &find("        return value;", "value", PLAIN)[0];
    assert_eq!((indented.column, indented.preview.as_str(), shown(indented)), (15, "return value;", "value"));
    let far = &find(&format!("{} needle {}", "a".repeat(120), "b".repeat(400)), "needle", PLAIN)[0];
    assert!(far.preview.starts_with('…') && far.preview.ends_with('…') && shown(far) == "needle" && far.preview.chars().count() <= 202);
}

#[test]
fn a_folder() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    write(root, "a.txt", "one foo\n");
    write(root, "docs/b.md", "foo\nnothing\nfoo foo\n");
    write(root, "utf16.txt", wide("wide foo"));
    write(root, "image.bin", "foo\0foo");
    write(root, "big.log", format!("foo\n{}", "x".repeat(MAX_FILE as usize)));
    write(root, "node_modules/pkg/index.js", "foo\n");
    write(root, ".git/config", "foo\n");
    let foo = || query("foo", PLAIN);
    let (v, s) = found(root, &foo());
    assert_eq!(v.iter().map(|f| f.path.clone()).collect::<BTreeSet<_>>(), set(&["a.txt", "docs/b.md", "utf16.txt"]));
    assert_eq!(s, Summary { matches: 5, files: 3, searched: 3, binary: 1, large: 1, ..Default::default() });
    let b = v.iter().find(|f| f.path == "docs/b.md").unwrap();
    assert!(b.matches.len() == 3 && b.matches[1].line == 2 && b.matches[2].column == 4 && !b.open);
    assert_eq!(b.hash, hash(b"foo\nnothing\nfoo foo\n"));
    let s = run(root, &foo(), &AtomicBool::new(true), |_| panic!("stopped before it began")).unwrap();
    assert!(s.cancelled);
    assert!(run(root, &query("(", REGEX), &AtomicBool::new(false), |_| {}).is_err());

    let q = Query { include: globs("*.md, *.txt"), exclude: globs("utf16.txt"), ..foo() };
    let (v, s) = found(root, &q);
    assert_eq!((v.len(), s.searched), (2, 2));

    // Folders of what was built, unless they are named.
    write(root, "build/gen.txt", "foo\n");
    write(root, "src/Build/deep.txt", "foo\n");
    write(root, "target/x/y.txt", "foo\n");
    let p = paths(root, &foo());
    assert!(p.contains("a.txt") && !p.contains("build/gen.txt") && !p.contains("target/x/y.txt"));
    assert_eq!(p.contains("src/Build/deep.txt"), !cfg!(windows));
    assert_eq!(paths(root, &Query { include: globs("build/**, target"), ..foo() }), set(&["build/gen.txt", "target/x/y.txt"]));
    assert!(globs("build/**, target").names("build") && !globs("*.md, rebuild/**").names("build"));

    // Files that are open.
    let open = |list: &[(&str, &str)]| list.iter().map(|(p, t)| (p.to_string(), t.to_string())).collect::<HashMap<_, _>>();
    let (v, _) = found(root, &Query { open: open(&[("a.txt", "foo foo, edited")]), ..foo() });
    let a = v.iter().find(|f| f.path == "a.txt").unwrap();
    assert!(a.open && a.matches.len() == 2 && a.hash == hash(b"foo foo, edited"));
    let list = open(&[("notes/unsaved.txt", "foo, not on disk"), ("build/edited.txt", "foo"), ("node_modules/pkg/edited.js", "foo"), ("docs/skipped.md", "foo")]);
    let (v, _) = found(root, &Query { open: list, exclude: globs("docs"), ..foo() });
    assert!(v.iter().any(|f| f.path == "notes/unsaved.txt" && f.open));
    assert!(!v.iter().any(|f| ["build/edited.txt", "node_modules/pkg/edited.js", "docs/skipped.md", "docs/b.md"].contains(&f.path.as_str())));

    // Excluded folders are not entered, and do not count.
    let entered = std::cell::Cell::new(0);
    let (all, more) = walk(root, 1, &AtomicBool::new(false), &|p, folder| {
        entered.set(entered.get() + p.starts_with("docs/") as i32);
        if folder { p != "docs" && p != "src" && p != "build" && p != "target" } else { p == "a.txt" }
    });
    assert_eq!((all, more, entered.get()), (vec!["a.txt".to_owned()], false, 0));
    assert!(walk(root, 2, &AtomicBool::new(false), &|_, _| true).1, "it says that there is more");
}

#[test]
fn patterns() {
    assert!(glob("*.md", "README.md") && glob("*.md", "docs/a/b.md") && !glob("*.md", "a.mdx"));
    assert!(glob("build", "build/out.txt") && glob("build", "src/build/x.cpp") && !glob("build", "rebuild/x.cpp"));
    assert!(glob("src/**/*.cpp", "src/main.cpp") && glob("src/**/*.cpp", "src/app/ui/main.cpp") && !glob("src/**/*.cpp", "lib/src/main.cpp"));
    assert!(glob("docs/", "docs/a/b.md") && glob("src/app", "src/app/main.cpp") && !glob("src/app", "src/application/main.cpp"));
    assert!(glob("*.{ts,js}", "a/b.js") && !glob("*.{ts,js}", "a/b.css") && glob("file?.txt", "file1.txt") && !glob("file?.txt", "file10.txt"));
    assert!(glob("a+b(1).txt", "a+b(1).txt") && !glob("a.txt", "abtxt"));
    assert!(glob("src\\*.cpp", "src/main.cpp") && glob("./src/*.cpp", "src/main.cpp"));
    assert!(glob(" *.md, src/**/*.{ts,js} ,,docs/ ", "src/a/b.ts") && !glob(" , ", "a"));
    assert_eq!(glob("*.MD", "readme.md"), cfg!(windows));
    assert!(glob("*.{md", "a.{md"), "an open brace is a letter");
    assert!(globs(" , ").is_empty());
    let many = |n: usize| (0..n).map(|i| format!("*.x{i}")).collect::<Vec<_>>().join(",");
    assert!(Globs::parse(&many(10_000)).is_err() && Globs::parse(&"a".repeat(10_000)).is_err());
}

#[test]
fn it_stops_between_lines_and_matches() {
    for text in ["foo\n".repeat(1000), "foo ".repeat(1000)] {
        let stop = AtomicBool::new(false);
        let mut n = 0;
        finder("foo", PLAIN).each(&text[..3], |_, _| {
            n += 1;
            stop.store(true, Ordering::Relaxed);
            true
        });
        assert_eq!((n, search_text(&text, &finder("foo", PLAIN), 5000, &stop).len()), (1, 0));
    }
}

#[test]
fn what_replaces() {
    assert_eq!(replaced("a foo b\r\nfoo\rfoofoo", "foo", PLAIN, "bar", false, &[]), "a bar b\r\nbar\rbarbar");
    assert_eq!(replaced("Foo foo food", "foo", Options { whole_word: true, ..CASE }, "x", false, &[]), "Foo x food");
    assert_eq!(replaced("abc", "x*", REGEX, "-", false, &[]), "abc");
    assert_eq!(replaced("😀 x 😀 x", "x", PLAIN, "yy", false, &[]), "😀 yy 😀 yy");
    let groups = |with| replaced("user@host", r"(\w+)@(\w+)", REGEX, with, false, &[]);
    assert_eq!(groups(r"$2/$1 ${1}\2 \0"), "host/user userhost user@host");
    assert_eq!(groups(r"a\tb\nc\\d\qe$f$12 $3 ${3} $"), "a\tb\nc\\d\\qe$fuser2 $3 ${3} $");
    assert_eq!(replaced("ab", "ab", PLAIN, r"$1\n", false, &[]), r"$1\n");
    assert_eq!(replaced("abcdefghijk", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)", REGEX, "$10$11${10}$1$111", false, &[]), "jkjak1");
    // Some are left as they are.
    assert_eq!(replaced("foo\nfoo foo\nxfoo", "foo", PLAIN, "bar", false, &[1, 3]), "bar\nfoo bar\nxfoo");
    assert_eq!(replaced("foo foo\nfoo foo", "foo", PLAIN, "bar", false, &[0, 1, 2, 3]), "foo foo\nfoo foo");
    // The case of what was there.
    assert_eq!(replaced("merge Merge MERGE mErGe", "merge", PLAIN, "combine", true, &[]), "combine Combine COMBINE combine");
    assert_eq!(replaced("Merge", "merge", PLAIN, "combine", false, &[]), "combine");
    let cases = [("MERGE", "two words", "TWO WORDS"), ("Merge", "two words", "Two words"), ("Merge", "", ""), ("123", "abc", "abc"), ("_Merge", "_combine", "_Combine")];
    for (was, with, is) in cases {
        assert_eq!(preserve_case(was, with), is);
    }
    assert!(differs_only_in_case(["Merge", "merge"]) && differs_only_in_case(["a", "B", "A"]));
    assert!(!differs_only_in_case(["merge", "merge"]) && !differs_only_in_case(["merge", "merges"]) && !differs_only_in_case([]));
    // It counts bytes, and nothing costs nothing.
    let skip = HashSet::new();
    let mut left = 6;
    let mut one = |with: &str| plan("x", &finder("x", PLAIN), &Replacement { text: with, keep_case: false, skip: &skip }, &mut left).is_some();
    assert!(one("é") && one("😀") && !one("x") && one(""));
}

#[test]
fn files_that_are_not_open() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let skip = HashSet::new();
    let go = |name: &str, seen: &[u8], what: &str, o: Options, with: &str, budget: usize| {
        replace_in_file(root, name, &hash(seen), &finder(what, o), &Replacement { text: with, keep_case: false, skip: &skip }, &mut budget.clone())
    };
    let read = |name: &str| std::fs::read(root.join(name)).unwrap();
    let all = MAX_REPLACEMENT;

    let bom = "\u{feff}foo café\r\nfoo\r\n".as_bytes();
    write(root, "bom.txt", bom);
    assert_eq!(go("bom.txt", bom, "foo", REGEX, "$0", 5), Outcome::TooLarge);
    assert_eq!(read("bom.txt"), bom, "all of a file or nothing");
    assert_eq!(go("bom.txt", bom, "foo", PLAIN, "bär", all), Outcome::Replaced(2));
    assert_eq!(read("bom.txt"), "\u{feff}bär café\r\nbär\r\n".as_bytes());
    assert_eq!(go("bom.txt", bom, "foo", PLAIN, "x", all), Outcome::Changed);

    let w = wide("foo\nwide foo\n");
    write(root, "wide.txt", &w);
    assert_eq!(go("wide.txt", &w, "foo", PLAIN, "bar", all), Outcome::Replaced(2));
    assert_eq!(read("wide.txt"), wide("bar\nwide bar\n"));

    write(root, "latin.txt", b"foo caf\xE9\n");
    assert_eq!(go("latin.txt", b"foo caf\xE9\n", "foo", PLAIN, "à", all), Outcome::Replaced(1));
    assert_eq!(read("latin.txt"), b"\xE0 caf\xE9\n");
    assert_eq!(go("latin.txt", b"\xE0 caf\xE9\n", "caf", PLAIN, "€", all), Outcome::CannotEncode);
    assert_eq!(read("latin.txt"), b"\xE0 caf\xE9\n");

    assert_eq!(go("missing.txt", b"", "foo", PLAIN, "x", all), Outcome::Changed);
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "outside.txt", "foo\n");
    let name = format!("../{}/outside.txt", outside.path().file_name().unwrap().to_string_lossy());
    assert!(matches!(go(&name, b"foo\n", "foo", PLAIN, "x", all), Outcome::Failed(_)));
    assert_eq!(std::fs::read(outside.path().join("outside.txt")).unwrap(), b"foo\n");

    // UTF-8 with a zero far into it is shown byte by byte. A letter in Latin-1 would spoil it.
    let mut nul = "café word\n".as_bytes().to_vec();
    nul.extend([b'x'; 9000]);
    nul[9000] = 0;
    nul.extend("\nword café\n".as_bytes());
    write(root, "nul.txt", &nul);
    let (text, _) = encoding::decode(nul.clone());
    assert_eq!((find(&text, "café", PLAIN).len(), find(&text, "word", PLAIN).len()), (0, 2));
    assert_eq!(go("nul.txt", &nul, "word", PLAIN, "ü", all), Outcome::CannotEncode);
    assert_eq!(read("nul.txt"), nul);
    assert_eq!(go("nul.txt", &nul, "word", PLAIN, "term", all), Outcome::Replaced(2));
    assert_eq!(String::from_utf8(read("nul.txt")).unwrap(), String::from_utf8(nul).unwrap().replace("word", "term"));

    write(root, "regex.txt", "key=value\nname=mdlite\n");
    assert_eq!(go("regex.txt", b"key=value\nname=mdlite\n", r"^(\w+)=(\w+)$", REGEX, "$2: $1", all), Outcome::Replaced(2));
    assert_eq!(read("regex.txt"), b"value: key\nmdlite: name\n");
}

#[test]
#[cfg(unix)]
fn a_link_is_no_way_out() {
    let (d, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(outside.path(), "a.txt", "foo\n");
    std::os::unix::fs::symlink(outside.path(), d.path().join("folder")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("a.txt"), d.path().join("file.txt")).unwrap();
    assert!(paths(d.path(), &query("foo", PLAIN)).is_empty());
    let skip = HashSet::new();
    for name in ["folder/a.txt", "file.txt"] {
        let r = Replacement { text: "x", keep_case: false, skip: &skip };
        let o = replace_in_file(d.path(), name, &hash(b"foo\n"), &finder("foo", PLAIN), &r, &mut 100);
        assert!(matches!(o, Outcome::Failed(_)), "{name}: {o:?}");
    }
    assert_eq!(std::fs::read(outside.path().join("a.txt")).unwrap(), b"foo\n");
}

#[test]
fn every_way_a_file_is_written() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    write(root, "plain.txt", "nothing here\nneedle Here\n");
    write(root, "upper.txt", "NEEDLE\n");
    write(root, "none.txt", "haystack\n");
    write(root, "wide.txt", wide("wide needle"));
    write(root, "accents.txt", "café needle\n");
    write(root, "latin1.txt", b"caf\xE9 needle\n");
    write(root, "kelvin.txt", "\u{212A}ey\n");
    write(root, "long-s.txt", "\u{17f}ome\n");
    let names = |t: &str, o| paths(root, &query(t, o)).into_iter().collect::<Vec<_>>().join(" ");
    assert_eq!(names("needle", PLAIN), "accents.txt latin1.txt plain.txt upper.txt wide.txt");
    assert_eq!(names("needle", CASE), "accents.txt latin1.txt plain.txt wide.txt");
    assert_eq!(names("needle", WORD), "accents.txt latin1.txt plain.txt upper.txt wide.txt");
    assert_eq!(names("key", PLAIN), "kelvin.txt");
    assert_eq!(names("some", PLAIN), "long-s.txt");
    assert_eq!(names("café needle", PLAIN), "accents.txt latin1.txt");
    // Marked as UTF-8, so it is text with a zero in it.
    write(root, "marked.txt", "\u{feff}a\0needle");
    assert!(names("needle", PLAIN).contains("marked.txt"));
}

#[test]
fn below() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    assert_eq!(files::below(p, &p.join("a").join("b.txt")).as_deref(), Some("a/b.txt"));
    assert_eq!(files::below(p, p), None);
    assert_eq!(files::below(&p.join("a"), &p.join("ab")), None);
    assert_eq!(files::below(p, &p.join("..").join("x")).filter(|r| r.contains("..")), None, "nothing above the folder");
    #[cfg(unix)]
    {
        write(p, "real/a.txt", "");
        std::os::unix::fs::symlink(p.join("real"), p.join("link")).unwrap();
        assert_eq!(files::below(&p.join("link"), &p.join("real/a.txt")).as_deref(), Some("a.txt"));
    }
}

/// Random texts: the search and the replacing agree with what the standard library finds line by line.
#[test]
fn like_a_plain_search() {
    let mut seed = 88172645463325252u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let parts = ["a", "ab", "b", " ", "\n", "\r\n", "\r", "đ", "Đường", "ế", "e\u{302}\u{301}", "😀", "\u{feff}", "\0", "$1", "\\", "."];
    for _ in 0..3000 {
        let text: String = (0..next(40)).map(|_| parts[next(parts.len())]).collect();
        let what: String = (0..1 + next(3)).map(|_| parts[next(4)]).collect();
        let with: String = (0..next(3)).map(|_| parts[next(parts.len())]).collect();
        let (mut want, mut out, mut rest, mut line) = (vec![], String::new(), text.as_str(), 0);
        loop {
            let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
            want.extend(rest[..end].match_indices(&what).map(|(i, _)| (line, rest[..i].chars().count())));
            out += &rest[..end].replace(&what, &with);
            let brk = if rest[end..].starts_with("\r\n") { 2 } else { (end < rest.len()) as usize };
            out += &rest[end..end + brk];
            rest = &rest[end + brk..];
            line += 1;
            if brk == 0 {
                break;
            }
        }
        let got: Vec<_> = find(&text, &what, CASE).iter().map(|m| (m.line, m.column)).collect();
        assert_eq!(got, want[..want.len().min(100)], "{what:?} in {text:?}");
        assert_eq!(replaced(&text, &what, CASE, &with, false, &[]), out, "{what:?} by {with:?} in {text:?}");
    }
}
