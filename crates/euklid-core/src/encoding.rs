//! Text files in their own encodings, read and written without losing a byte.
//!
//! UTF-8 and marked UTF-16/32 are recognised. Anything else opens as raw bytes (each byte one character, U+0000..00FF),
//! which is reversible. A code page is only ever the user's choice, and only if the file converts back to the same bytes.
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    Utf32Le,
    Utf32Be,
    Raw,
    CodePage(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Format {
    pub kind: Kind,
    pub bom: bool,
}

/// The number, the name and the languages of each code page offered.
pub const CODE_PAGES: &[(u16, &str, &str)] = &[
    (1252, "Windows-1252", "Western European"),
    (1250, "Windows-1250", "Central European"),
    (1251, "Windows-1251", "Cyrillic"),
    (1253, "Windows-1253", "Greek"),
    (1254, "Windows-1254", "Turkish"),
    (1255, "Windows-1255", "Hebrew"),
    (1256, "Windows-1256", "Arabic"),
    (1257, "Windows-1257", "Baltic"),
    (1258, "Windows-1258", "Vietnamese"),
    (932, "Shift-JIS", "Japanese"),
    (936, "GBK", "Chinese Simplified"),
    (950, "Big5", "Chinese Traditional"),
    (949, "EUC-KR", "Korean"),
];

fn code_page(id: u16) -> Option<&'static encoding_rs::Encoding> {
    use encoding_rs as e;
    Some(match id {
        1250 => e::WINDOWS_1250,
        1251 => e::WINDOWS_1251,
        1252 => e::WINDOWS_1252,
        1253 => e::WINDOWS_1253,
        1254 => e::WINDOWS_1254,
        1255 => e::WINDOWS_1255,
        1256 => e::WINDOWS_1256,
        1257 => e::WINDOWS_1257,
        1258 => e::WINDOWS_1258,
        932 => e::SHIFT_JIS,
        936 => e::GBK,
        949 => e::EUC_KR,
        950 => e::BIG5,
        _ => return None,
    })
}
fn page_name(id: u16) -> String {
    CODE_PAGES.iter().find(|p| p.0 == id).map_or_else(|| format!("Code page {id}"), |p| p.1.into())
}

impl Format {
    pub const RAW: Format = Format { kind: Kind::Raw, bom: false };

    pub fn new(kind: Kind, bom: bool) -> Self {
        Self { kind, bom }
    }
    pub fn label(self) -> String {
        let name = match self.kind {
            Kind::Utf8 => "UTF-8",
            Kind::Utf16Le => "UTF-16 LE",
            Kind::Utf16Be => "UTF-16 BE",
            Kind::Utf32Le => "UTF-32 LE",
            Kind::Utf32Be => "UTF-32 BE",
            Kind::Raw => return "Raw bytes (Latin-1 mapping)".into(),
            Kind::CodePage(n) => return page_name(n),
        };
        if self.bom { format!("{name} BOM") } else { name.into() }
    }
    /// A format as a word for a file: `utf8`, `utf16le+bom`, `raw`, `cp1258`.
    pub fn spec(self) -> String {
        let word = match self.kind {
            Kind::Utf8 => "utf8",
            Kind::Utf16Le => "utf16le",
            Kind::Utf16Be => "utf16be",
            Kind::Utf32Le => "utf32le",
            Kind::Utf32Be => "utf32be",
            Kind::Raw => return "raw".into(),
            Kind::CodePage(n) => return format!("cp{n}"),
        };
        if self.bom { format!("{word}+bom") } else { word.into() }
    }
    pub fn from_spec(s: &str) -> Option<Self> {
        let (word, bom) = s.strip_suffix("+bom").map_or((s, false), |w| (w, true));
        let kind = match word {
            "utf8" => Kind::Utf8,
            "utf16le" => Kind::Utf16Le,
            "utf16be" => Kind::Utf16Be,
            "utf32le" => Kind::Utf32Le,
            "utf32be" => Kind::Utf32Be,
            "raw" if !bom => Kind::Raw,
            _ => Kind::CodePage(word.strip_prefix("cp").filter(|_| !bom)?.parse().ok().filter(|&n| n > 0)?),
        };
        Some(Self { kind, bom })
    }
    /// Whether the bytes alone cannot tell it: the user chose it, so a reload uses it again.
    pub fn is_chosen_only(self) -> bool {
        match self.kind {
            Kind::CodePage(_) => true,
            Kind::Utf8 | Kind::Raw => false,
            _ => !self.bom,
        }
    }
    fn mark(self) -> &'static [u8] {
        match self.kind {
            Kind::Utf8 => b"\xEF\xBB\xBF",
            Kind::Utf16Le => b"\xFF\xFE",
            Kind::Utf16Be => b"\xFE\xFF",
            Kind::Utf32Le => b"\xFF\xFE\0\0",
            Kind::Utf32Be => b"\0\0\xFE\xFF",
            _ => b"",
        }
    }
}

fn wide(bytes: &[u8], kind: Kind) -> Option<String> {
    match kind {
        Kind::Utf16Le | Kind::Utf16Be => {
            let (pairs, rest) = bytes.as_chunks::<2>();
            if !rest.is_empty() {
                return None;
            }
            char::decode_utf16(pairs.iter().map(|&p| if kind == Kind::Utf16Le { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) }))
                .collect::<Result<String, _>>()
                .ok()
        }
        _ => {
            let (quads, rest) = bytes.as_chunks::<4>();
            if !rest.is_empty() {
                return None;
            }
            quads.iter().map(|&p| char::from_u32(if kind == Kind::Utf32Le { u32::from_le_bytes(p) } else { u32::from_be_bytes(p) })).collect()
        }
    }
}

fn raw(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// The text of a file, and what it is.
pub fn decode(bytes: Vec<u8>) -> (String, Format) {
    // UTF-32 LE first: its mark begins with that of UTF-16 LE.
    for kind in [Kind::Utf32Le, Kind::Utf32Be, Kind::Utf8, Kind::Utf16Le, Kind::Utf16Be] {
        let f = Format { kind, bom: true };
        if let Some(body) = bytes.strip_prefix(f.mark()) {
            let text = if kind == Kind::Utf8 { std::str::from_utf8(body).ok().map(str::to_owned) } else { wide(body, kind) };
            return match text {
                Some(t) => (t, f),
                None => (raw(&bytes), Format::RAW),
            };
        }
    }
    // A file with zero bytes is binary, not UTF-16 to be guessed at.
    if bytes.contains(&0) {
        return (raw(&bytes), Format::RAW);
    }
    match String::from_utf8(bytes) {
        Ok(t) => (t, Format::default()),
        Err(e) => (raw(e.as_bytes()), Format::RAW),
    }
}

/// Reads the bytes as the encoding the user chose. Exact or not at all.
pub fn decode_as(bytes: &[u8], kind: Kind) -> Result<(String, Format), String> {
    match kind {
        Kind::Raw => return Ok((raw(bytes), Format::RAW)),
        Kind::CodePage(id) => {
            let name = page_name(id);
            let e = code_page(id).ok_or_else(|| format!("{name} is not available."))?;
            let (text, bad) = e.decode_without_bom_handling(bytes);
            if bad {
                return Err(format!("The file holds bytes that {name} does not define; it was not reopened."));
            }
            let f = Format { kind, bom: false };
            if encode(&text, f).ok().as_deref() != Some(bytes) {
                return Err(format!(
                    "Some bytes of the file do not convert back exactly in {name}, so it would not save unchanged; it was not reopened."
                ));
            }
            return Ok((text.into_owned(), f));
        }
        _ => {}
    }
    let mut f = Format { kind, bom: false };
    let body = bytes.strip_prefix(f.mark()).unwrap_or(bytes);
    f.bom = body.len() < bytes.len();
    let text = if kind == Kind::Utf8 { std::str::from_utf8(body).ok().map(str::to_owned) } else { wide(body, kind) };
    text.map(|t| (t, f)).ok_or_else(|| format!("The file is not valid {}; it was not reopened.", Format { kind, bom: false }.label()))
}

/// The bytes to write, or why the text has no place in the encoding.
pub fn encode(text: &str, f: Format) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = if f.bom { f.mark().to_vec() } else { vec![] };
    match f.kind {
        Kind::Utf8 => out.extend_from_slice(text.as_bytes()),
        Kind::Utf16Le => text.encode_utf16().for_each(|u| out.extend(u.to_le_bytes())),
        Kind::Utf16Be => text.encode_utf16().for_each(|u| out.extend(u.to_be_bytes())),
        Kind::Utf32Le => text.chars().for_each(|c| out.extend((c as u32).to_le_bytes())),
        Kind::Utf32Be => text.chars().for_each(|c| out.extend((c as u32).to_be_bytes())),
        Kind::Raw => {
            out.reserve(text.len());
            for c in text.chars() {
                out.push(u8::try_from(c as u32).map_err(|_| {
                    "Raw-byte mode can save only U+0000 through U+00FF. Undo the unsupported characters; no bytes were written.".to_owned()
                })?);
            }
        }
        Kind::CodePage(id) => {
            let e = code_page(id).ok_or_else(|| format!("{} is not available.", page_name(id)))?;
            let (bytes, _, bad) = e.encode(text);
            // The tables of the web write some letters as one that looks alike, ¥ as \ in Shift-JIS: that is no place either.
            if bad || e.decode_without_bom_handling(&bytes).0 != text {
                let fits = |c: char| {
                    let mut b = [0; 4];
                    let (bytes, _, bad) = e.encode(c.encode_utf8(&mut b));
                    !bad && e.decode_without_bom_handling(&bytes).0.chars().eq([c])
                };
                let (at, c) = text.char_indices().find(|&(_, c)| !fits(c)).unwrap_or((0, '?'));
                let line = text[..at].matches('\n').count() + 1;
                return Err(format!("{} cannot represent U+{:04X} (line {line}). No bytes were written.", page_name(id), c as u32));
            }
            return Ok(match bytes {
                Cow::Borrowed(b) => b.to_vec(),
                Cow::Owned(b) => b,
            });
        }
    }
    Ok(out)
}

/// Whether raw bytes read like old 8-bit text rather than a PDF or a picture. It only words a message.
pub fn raw_looks_like_text(text: &str) -> bool {
    let (mut n, mut controls) = (0usize, 0usize);
    for c in text.chars().take(64 * 1024) {
        if c == '\0' {
            return false;
        }
        n += 1;
        controls += ((c < ' ' && !"\t\n\r\x0c\x1b".contains(c)) || c == '\x7f') as usize;
    }
    controls * 100 <= n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_comes_back() {
        let t = "Tiếng Việt 😀\r\nx";
        for (k, bom) in [
            (Kind::Utf8, false),
            (Kind::Utf8, true),
            (Kind::Utf16Le, true),
            (Kind::Utf16Be, true),
            (Kind::Utf32Le, true),
            (Kind::Utf32Be, true),
        ] {
            let f = Format::new(k, bom);
            let b = encode(t, f).unwrap();
            assert_eq!(decode(b.clone()), (t.to_owned(), f), "{f:?}");
            assert_eq!(decode_as(&b, k).unwrap(), (t.to_owned(), f));
            assert_eq!(Format::from_spec(&f.spec()), Some(f));
        }
        for bytes in [&b"\xff\xfe\x00\xd8"[..], b"caf\xe9", b"a\0b", b"\xef\xbb\xbf\xff"] {
            let (text, f) = decode(bytes.to_vec());
            assert_eq!(f, Format::RAW);
            assert_eq!(encode(&text, f).unwrap(), bytes);
        }
        assert!(encode("ế", Format::RAW).is_err());
        assert!(raw_looks_like_text("caf\u{e9}") && !raw_looks_like_text("%PDF\0"));
    }

    #[test]
    fn code_pages_are_exact() {
        let f = Format::new(Kind::CodePage(1252), false);
        assert_eq!(decode_as(b"caf\xe9 \x80", f.kind).unwrap(), ("café €".into(), f));
        assert_eq!(encode("a\nбx", f).unwrap_err(), "Windows-1252 cannot represent U+0431 (line 2). No bytes were written.");
        let sjis = encode("日本語", Format::new(Kind::CodePage(932), false)).unwrap();
        assert_eq!(decode_as(&sjis, Kind::CodePage(932)).unwrap().0, "日本語");
        assert!(decode_as(b"\xff\xff", Kind::CodePage(932)).is_err());
        assert_eq!(Format::from_spec("cp1258").unwrap().label(), "Windows-1258");
        assert!(Format::from_spec("cp1258").unwrap().is_chosen_only());
        assert_eq!(Format::from_spec("raw+bom"), None);
    }
}
