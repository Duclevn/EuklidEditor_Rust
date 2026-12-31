//! Samples of every language beside what 1.1.1 makes of them (`tools/reference/samples.py`): the colour of each letter and
//! the regions that fold. The samples are made up; those called `damaged` have had pieces taken out, doubled and swapped.

use euklid_core::languages;
use euklid_edit::Document;
use euklid_syntax::Class;
use std::path::PathBuf;

fn samples() -> Vec<(String, String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../euklid-syntax/tests/samples");
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .map(|p| {
            let read = |p: PathBuf| std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p:?}: {e}")).replace("\r\n", "\n");
            (p.file_stem().unwrap().to_string_lossy().into_owned(), read(p.clone()), read(p.with_extension("1.1.1")))
        })
        .collect();
    found.sort();
    found
}

fn open(name: &str, text: &str) -> Document {
    let mut d = Document::new(text);
    d.set_language(languages::by_id(name.split('.').next().unwrap()).unwrap());
    while d.idle() {}
    d
}

#[test]
fn every_language_has_samples() {
    let names: Vec<_> = samples().into_iter().map(|s| s.0).collect();
    for id in euklid_syntax::IDS {
        assert!(names.iter().any(|n| n == id) && names.iter().any(|n| *n == format!("{id}.damaged")), "{id}");
    }
}

/// Where 1.1.1 gives a letter a colour it has the same here. Where 1.1.1 leaves it plain only because its tables miss the kind
/// (docs/PARITY.md lists them), it may have one here.
#[test]
fn colours_are_those_of_the_original() {
    let more = ["dart", "groovy", "html", "javascript", "json", "kotlin", "php", "pascal", "python", "rust", "scala", "svg", "swift", "typescript", "xml"];
    let mut wrong = vec![];
    for (name, text, want) in samples() {
        // 1.1.1 takes TOML for a file of properties; here it has a lexer of its own.
        if name.starts_with("toml") {
            continue;
        }
        let mut d = open(&name, &text);
        let mut tokens = vec![];
        for (i, want) in want.lines().enumerate() {
            let line = d.buffer().line_text(i);
            d.tokens(i, &line, &mut tokens);
            let mut got = vec![Class::Text; line.len()];
            for t in &tokens {
                got[t.start as usize..t.end as usize].fill(t.class);
            }
            let want = want.get(5..).unwrap_or("").as_bytes();
            for (k, b) in line.bytes().enumerate().filter(|(_, b)| !b.is_ascii_whitespace()) {
                let theirs = want[k];
                let same = theirs == b'A' + got[k] as u8 || (theirs == b'A' && more.contains(&name.split('.').next().unwrap()));
                if !same {
                    let theirs = Class::all().nth((theirs - b'A') as usize).unwrap();
                    wrong.push(format!("{name}:{}:{} {:?} is {:?}, was {theirs:?} in {line:?}", i + 1, k + 1, b as char, got[k]));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} letters:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
}

/// The regions of Scintilla's levels: (first line, last line, level).
fn regions(levels: &[u32]) -> Vec<(usize, usize, i32)> {
    const HEAD: u32 = 0x2000;
    const BLANK: u32 = 0x1000;
    let number = |l: u32| (l & 0xfff) as i32 - 0x400;
    let mut found = vec![];
    for (i, &l) in levels.iter().enumerate().filter(|(_, l)| **l & HEAD != 0) {
        let inside = |x: &u32| x & BLANK != 0 || number(*x) > number(l);
        let mut end = i + levels[i + 1..].iter().take_while(|x| inside(x)).count();
        if end > i && levels[end] & BLANK != 0 && levels.get(end + 1).is_some_and(|x| number(*x) < number(l)) {
            end -= 1;
        }
        if end > i {
            found.push((i, end, number(l)));
        }
    }
    found
}

#[test]
fn folds_are_those_of_the_original() {
    let mut wrong = vec![];
    for (name, text, want) in samples() {
        // 1.1.1 has no folds in Markdown.
        if name.starts_with("markdown") {
            continue;
        }
        let d = open(&name, &text);
        let levels: Vec<u32> = want.lines().map(|l| u32::from_str_radix(&l[..4], 16).unwrap()).collect();
        assert_eq!(levels.len(), d.buffer().rope().len_lines(), "{name}");
        let want = regions(&levels);
        let got: Vec<_> = d.fold_heads().into_iter().filter_map(|(l, level)| Some((l, d.fold_end(l)?, level))).collect();
        if want != got {
            let missed: Vec<_> = want.iter().filter(|w| !got.contains(w)).collect();
            let more: Vec<_> = got.iter().filter(|g| !want.contains(g)).collect();
            wrong.push(format!("{name}: only 1.1.1 {missed:?}, only here {more:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
