//! Format Document on documents that other people wrote (`tools/collections.sh` fetches them). Nothing but white
//! space between tokens may change, a second run changes nothing, and what is no JSON is refused and stays.
use euklid_core::formatting::{format, Kind};
use std::path::{Path, PathBuf};

fn collection(name: &str) -> Option<PathBuf> {
    let d = std::env::var_os("EUKLID_COLLECTIONS").map(|d| PathBuf::from(d).join(name)).filter(|d| d.is_dir());
    if d.is_none() {
        println!("{name}: not here, see tools/collections.sh");
    }
    d
}

fn files(d: &Path, out: &mut Vec<PathBuf>) {
    let mut all: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// White space outside of strings left out.
fn bare_json(t: &str) -> String {
    let (mut out, mut text, mut skip) = (String::new(), false, false);
    for c in t.chars() {
        if text {
            text = skip || c != '"';
            skip = !skip && c == '\\';
        } else {
            text = c == '"';
        }
        if text || !matches!(c, ' ' | '\t' | '\r' | '\n') {
            out.push(c);
        }
    }
    out
}

#[test]
fn json_test_suite() {
    let Some(d) = collection("jsontestsuite") else { return };
    let mut all = vec![];
    files(&d.join("test_parsing"), &mut all);
    files(&d.join("test_transform"), &mut all);
    let (mut n, mut wrong) = (0, vec![]);
    for p in all {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        // Bytes that are no text open in another way.
        let Ok(t) = String::from_utf8(std::fs::read(&p).unwrap()) else { continue };
        n += 1;
        match format(Kind::Json, &t, "  ", "\n") {
            Ok(f) if name.starts_with("n_") => wrong.push(format!("{name}: taken: {}", f.chars().take(60).collect::<String>())),
            Ok(f) => {
                if bare_json(&f) != bare_json(&t) {
                    wrong.push(format!("{name}: other tokens"));
                }
                if format(Kind::Json, &f, "  ", "\n").as_ref() != Ok(&f) {
                    wrong.push(format!("{name}: not the same the second time"));
                }
            }
            Err(e) if name.starts_with("y_") => wrong.push(format!("{name}: refused: {}", e.message)),
            Err(_) => {}
        }
    }
    assert!(n > 250, "{n}");
    println!("JSONTestSuite: {n} documents");
    // Comments and a last comma are taken, as settings files have them, and an empty document stays empty.
    let meant = ["n_array_extra_comma", "n_array_number_and_comma", "n_object_trailing_comma", "n_object_trailing_comment", "n_object_trailing_comment_slash_open", "n_single_space", "n_structure_no_data", "n_structure_object_with_comment"];
    assert_eq!(wrong.iter().map(|w| w.split('.').next().unwrap()).collect::<Vec<_>>(), meant, "{}", wrong.join("\n"));
}

#[test]
fn xml_documents() {
    let mut all = vec![];
    for (c, dir) in [("libxml2", "test"), ("resvg", "crates/resvg/tests/tests")] {
        if let Some(d) = collection(c) {
            files(&d.join(dir), &mut all);
        }
    }
    all.retain(|p| p.extension().is_some_and(|e| ["xml", "svg", "xsd", "rng", "xhtml"].iter().any(|x| e == *x)));
    let (mut n, mut refused, mut wrong) = (0, vec![], vec![]);
    for p in &all {
        let Ok(t) = String::from_utf8(std::fs::read(p).unwrap()) else { continue };
        n += 1;
        match format(Kind::Xml, &t, "  ", "\n") {
            Ok(f) => {
                let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
                if bare(&f) != bare(&t) {
                    wrong.push(format!("{}: other tokens", p.display()));
                }
                if format(Kind::Xml, &f, "  ", "\n").as_ref() != Ok(&f) {
                    wrong.push(format!("{}: not the same the second time", p.display()));
                }
                if let Some(out) = std::env::var_os("EUKLID_OUT") {
                    let name = p.to_string_lossy().replace('/', "~");
                    std::fs::write(Path::new(&out).join(name), f).unwrap();
                }
            }
            Err(e) => refused.push(format!("{}: {}", p.display(), e.message)),
        }
    }
    println!("XML: {n} documents, {} refused, {} otherwise", refused.len(), wrong.len());
    if std::env::var_os("EUKLID_OUT").is_some() {
        println!("{}", refused.join("\n"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
