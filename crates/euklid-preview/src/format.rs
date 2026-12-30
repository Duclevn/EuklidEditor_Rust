//! What kind of document a file is, by its name first and its language second.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Markdown,
    Mermaid,
    PlantUml,
    OpenApi,
    /// In JSON.
    OpenApiJson,
    Html,
    Yaml,
    Csv,
    Tsv,
    Svg,
    Pdf,
    Image,
}

/// What the first bytes of a file that is no text say.
pub fn of_bytes(b: &[u8]) -> Option<Format> {
    let starts = |s: &[u8]| b.starts_with(s);
    if starts(b"%PDF-") {
        return Some(Format::Pdf);
    }
    let picture = starts(b"\x89PNG\r\n\x1a\n")
        || starts(b"\xff\xd8\xff")
        || starts(b"GIF87a")
        || starts(b"GIF89a")
        || starts(b"BM")
        || starts(b"\0\0\x01\0")
        || starts(b"II*\0")
        || starts(b"MM\0*")
        || (starts(b"RIFF") && b.get(8..12) == Some(b"WEBP"));
    picture.then_some(Format::Image)
}

/// `text` is the start of the document, enough to see a version key. A language that was picked by hand goes before the name.
pub fn detect(name: &str, language: &str, picked: bool, text: &str) -> Option<Format> {
    let ext = name.rsplit_once('.').filter(|_| !picked).map_or(String::new(), |e| e.1.to_lowercase());
    let api = || looks_like_openapi(text);
    Some(match ext.as_str() {
        "mmd" | "mermaid" => Format::Mermaid,
        "puml" | "plantuml" | "uml" => Format::PlantUml,
        "svg" => Format::Svg,
        "pdf" => Format::Pdf,
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "ico" => Format::Image,
        "csv" => Format::Csv,
        "tsv" => Format::Tsv,
        _ => match language {
            "markdown" => Format::Markdown,
            "html" => Format::Html,
            "yaml" if api() => Format::OpenApi,
            "yaml" => Format::Yaml,
            "json" if api() => Format::OpenApiJson,
            "svg" => Format::Svg,
            _ => return None,
        },
    })
}

/// A version key at the top level, and nothing less. The whole document may stand a few spaces in.
pub fn looks_like_openapi(text: &str) -> bool {
    let mut top = None;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with(['#', '%']) || t == "---" {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent <= *top.get_or_insert(indent) && (t.starts_with("openapi:") || t.starts_with("swagger:")) {
            return true;
        }
        if t.starts_with(['{', '"']) {
            return json_key(text);
        }
    }
    false
}

fn json_key(text: &str) -> bool {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth -= 1;
                if depth <= 0 {
                    return false;
                }
            }
            b'"' => {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                if i >= b.len() {
                    return false;
                }
                let rest = b[i + 1..].iter().find(|c| !c.is_ascii_whitespace());
                if depth == 1 && rest == Some(&b':') && matches!(&b[start..i], b"openapi" | b"swagger") {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let detect = |n: &str, l: &str, t: &str| super::detect(n, l, false, t);
        assert_eq!(detect("a.MD", "markdown", ""), Some(Format::Markdown));
        assert_eq!(detect("Untitled-1", "markdown", ""), Some(Format::Markdown));
        assert_eq!(detect("a.puml", "plaintext", ""), Some(Format::PlantUml));
        assert_eq!(detect("a.yaml", "yaml", "# x\nopenapi: 3.1.0"), Some(Format::OpenApi));
        assert_eq!(detect("a.json", "json", r#"{"info":{"x":"}"},"openapi":"3"}"#), Some(Format::OpenApiJson));
        assert_eq!(detect("a.json", "json", r#"{"info":{"openapi":"3"}}"#), None);
        assert_eq!(detect("a.rs", "rust", ""), None);
        // A picked language decides alone.
        // The table of the original's test_preview_format.
        let api = |name: &str, language: &str, text: &str| detect(name, language, text).is_some_and(|f| matches!(f, Format::OpenApi | Format::OpenApiJson));
        for (language, text) in [
            ("yaml", "openapi: 3.1.0\ninfo:\n  title: Example"),
            ("json", "{\n  \"openapi\": \"3.1.0\"\n}"),
            ("yaml", "# comment\r\n\r\n  swagger: '2.0'\r\n"),
            ("yaml", "---\ninfo: {}\nopenapi: 3.0.0\n"),
            ("json", "{\"info\":{\"title\":\"T\"},\"openapi\":\"3.1.0\",\"paths\":{}}"),
            ("json", "  \r\n{\r\n  \"swagger\" : \"2.0\",\r\n  \"info\": {}\r\n}"),
        ] {
            assert!(api("api", language, text), "{text}");
        }
        for (language, text) in [
            ("yaml", "title: openapi: not a key\n"),
            ("yaml", "spec:\n  openapi: 3.0.0\n"),
            ("json", "{\"info\":{\"openapi\":\"no\"},\"name\":\"x\"}"),
            ("json", "{\"description\":\"the \\\"openapi\\\" word\",\"v\":1}"),
            ("json", "[{\"openapi\":\"3.0.0\"}]"),
            ("json", ""),
        ] {
            assert!(!api("a", language, text), "{text}");
        }
        assert_eq!(super::detect("notes", "svg", true, ""), Some(Format::Svg));
        assert_eq!(super::detect("a.csv", "markdown", true, ""), Some(Format::Markdown));
        assert_eq!(super::detect("a.csv", "plaintext", true, ""), None);
    }

    #[test]
    fn first_bytes() {
        assert_eq!(of_bytes(b"%PDF-1.7\n"), Some(Format::Pdf));
        assert_eq!(of_bytes(b"RIFF\x10\0\0\0WEBPVP8 "), Some(Format::Image));
        assert_eq!(of_bytes(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(of_bytes(b""), None);
        assert_eq!(of_bytes(b"MZ\x90"), None);
    }
}
