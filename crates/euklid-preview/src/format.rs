//! What kind of document a file is, by its name first and its language second.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Markdown,
    Mermaid,
    PlantUml,
    OpenApi,
    Html,
    Yaml,
    Csv,
    Tsv,
    Svg,
    Pdf,
    Image,
}

/// `text` is the start of the document, enough to see a version key.
pub fn detect(name: &str, language: &str, text: &str) -> Option<Format> {
    let ext = name.rsplit_once('.').map_or(String::new(), |e| e.1.to_lowercase());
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
            "json" if api() => Format::OpenApi,
            _ => return None,
        },
    })
}

/// A version key at the top level, and nothing less.
pub fn looks_like_openapi(text: &str) -> bool {
    for line in text.lines() {
        let t = line.trim();
        if !line.starts_with([' ', '\t']) && (t.starts_with("openapi:") || t.starts_with("swagger:")) {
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
        assert_eq!(detect("a.MD", "markdown", ""), Some(Format::Markdown));
        assert_eq!(detect("Untitled-1", "markdown", ""), Some(Format::Markdown));
        assert_eq!(detect("a.puml", "plaintext", ""), Some(Format::PlantUml));
        assert_eq!(detect("a.yaml", "yaml", "# x\nopenapi: 3.1.0"), Some(Format::OpenApi));
        assert_eq!(detect("a.yaml", "yaml", "a:\n  openapi: 3"), Some(Format::Yaml));
        assert_eq!(detect("a.json", "json", r#"{"info":{"x":"}"},"openapi":"3"}"#), Some(Format::OpenApi));
        assert_eq!(detect("a.json", "json", r#"{"info":{"openapi":"3"}}"#), None);
        assert_eq!(detect("a.rs", "rust", ""), None);
    }
}
