//! Base64 and URL encoding of selections (Tools menu).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Base64Encode,
    Base64Decode,
    UrlEncode,
    UrlDecode,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Base64Encode => "Base64 Encode",
            Kind::Base64Decode => "Base64 Decode",
            Kind::UrlEncode => "URL Encode",
            Kind::UrlDecode => "URL Decode",
        }
    }
}

const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode_bytes(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(STD[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn utf8(b: Vec<u8>) -> Result<String, String> {
    String::from_utf8(b).map_err(|_| "the decoded bytes are not UTF-8 text".into())
}

/// Standard or URL-safe alphabet, padding optional, ASCII white space ignored.
pub fn base64_decode_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut v = Vec::with_capacity(text.len());
    let mut padding = 0;
    for c in text.chars() {
        let x = match c {
            ' ' | '\t' | '\r' | '\n' | '\x0c' | '\x0b' => continue,
            '=' => {
                padding += 1;
                continue;
            }
            'A'..='Z' => c as u8 - b'A',
            'a'..='z' => c as u8 - b'a' + 26,
            '0'..='9' => c as u8 - b'0' + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            _ => return Err(format!("not Base64: unexpected character U+{:04X}", c as u32)),
        };
        if padding > 0 {
            return Err("not Base64: misplaced '=' padding".into());
        }
        v.push(x);
    }
    if padding > 2 {
        return Err("not Base64: misplaced '=' padding".into());
    }
    if v.len() % 4 == 1 {
        return Err("not Base64: the length is impossible".into());
    }
    if padding > 0 && (v.len() + padding) % 4 != 0 {
        return Err("not Base64: wrong padding".into());
    }
    let mut out = Vec::with_capacity(v.len() * 3 / 4);
    for c in v.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |n, (i, &x)| n | (x as u32) << (18 - 6 * i));
        for i in 0..c.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Ok(out)
}

pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for &b in text.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url_decode(text: &str) -> Result<String, String> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()));
            match hex {
                Some(h) => out.push(u8::from_str_radix(h, 16).unwrap()),
                None => return Err(format!("malformed percent sequence at character {}", text[..i].chars().count() + 1)),
            }
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    utf8(out)
}

pub fn convert(kind: Kind, text: &str) -> Result<String, String> {
    match kind {
        Kind::Base64Encode => Ok(base64_encode_bytes(text.as_bytes())),
        Kind::Base64Decode => base64_decode_bytes(text).and_then(utf8),
        Kind::UrlEncode => Ok(url_encode(text)),
        Kind::UrlDecode => url_decode(text),
    }
}

/// All or nothing; the error carries how many inputs were refused and the first reason.
pub fn convert_all(kind: Kind, inputs: &[String]) -> Result<Vec<String>, (usize, String)> {
    let results: Vec<_> = inputs.iter().map(|i| convert(kind, i)).collect();
    let failures = results.iter().filter(|r| r.is_err()).count();
    if failures > 0 {
        let first = results.into_iter().find_map(Result::err).unwrap();
        return Err((failures, first));
    }
    Ok(results.into_iter().map(Result::unwrap).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    #[test]
    fn round_trips() {
        for s in ["", "a", "ab", "abc", "Tiếng Việt", "🙂"] {
            assert_eq!(convert(Base64Decode, &convert(Base64Encode, s).unwrap()).unwrap(), s);
            assert_eq!(convert(UrlDecode, &convert(UrlEncode, s).unwrap()).unwrap(), s);
        }
        assert_eq!(convert(Base64Encode, "abcd").unwrap(), "YWJjZA==");
        assert_eq!(convert(UrlEncode, "a b/ế").unwrap(), "a%20b%2F%E1%BA%BF");
        assert_eq!(convert(UrlDecode, "a+b").unwrap(), "a+b");
        assert_eq!(convert(Base64Decode, "YWJj\n ZA").unwrap(), "abcd");
    }

    #[test]
    fn refusals() {
        assert!(convert(Base64Decode, "a").is_err());
        assert!(convert(Base64Decode, "YQ=a").is_err());
        assert!(convert(Base64Decode, "YWJj=").is_err());
        assert!(convert(Base64Decode, "/w==").unwrap_err().contains("UTF-8"));
        assert_eq!(convert(UrlDecode, "ế%2").unwrap_err(), "malformed percent sequence at character 2");
        assert!(convert(UrlDecode, "%FF").is_err());
        assert_eq!(convert_all(UrlDecode, &["%".into(), "a".into(), "%g".into()]).unwrap_err().0, 2);
    }
}
