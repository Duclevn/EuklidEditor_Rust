//! What 1.1.1 checks of its encodings (tests/test_document_encoding.cpp), and on random bytes and texts: a file that is
//! opened and saved is the file it was, in every encoding.
use euklid_core::encoding::{decode, decode_as, encode, raw_looks_like_text, Format, Kind};

const PAGES: [u16; 13] = [1252, 1250, 1251, 1253, 1254, 1255, 1256, 1257, 1258, 932, 936, 950, 949];
const WIDE: [Kind; 5] = [Kind::Utf8, Kind::Utf16Le, Kind::Utf16Be, Kind::Utf32Le, Kind::Utf32Be];

fn page(id: u16) -> Format {
    Format::new(Kind::CodePage(id), false)
}
struct Random(u64);
impl Random {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.next(v.len())]
    }
}

#[test]
fn text_or_not() {
    assert!(raw_looks_like_text("caf\u{e9} na\u{ef}ve\r\nSECOND-EDIT\t\u{1b}[0m\n") && raw_looks_like_text(""));
    assert!(!raw_looks_like_text("%PDF-1.7\n%\u{e2}\u{e3}\u{cf}\u{d3}\n1 0 obj\n<<>>\nstream\n\u{1}\u{2}\u{3}\n"));
    assert!(!raw_looks_like_text("text\0more"));
    let noise: String = (0..4096u32).map(|i| char::from_u32(1 + (i * 37) % 255).unwrap()).collect();
    assert!(!raw_looks_like_text(&noise));
    assert!(!raw_looks_like_text(&("a".repeat(100) + "\0")) && raw_looks_like_text(&("a".repeat(70_000) + "\0")));
}

#[test]
fn names() {
    let mut all: Vec<Format> = WIDE.iter().flat_map(|&k| [Format::new(k, false), Format::new(k, true)]).collect();
    all.push(Format::RAW);
    all.extend(PAGES.map(page));
    for f in all {
        assert_eq!(Format::from_spec(&f.spec()), Some(f));
    }
    for bad in ["", "utf7", "cp", "cp0", "cp-5", "cpx", "cp1252+bom", "raw+bom", "UTF8", "utf8+", "cp999999"] {
        assert_eq!(Format::from_spec(bad), None, "{bad}");
    }
    assert_eq!((page(1258).label().as_str(), page(932).label().as_str()), ("Windows-1258", "Shift-JIS"));
    assert_eq!(Format::new(Kind::Utf8, true).label(), "UTF-8 BOM");
}

#[test]
fn chosen_by_the_user() {
    let ok = |b: &[u8], k: Kind, t: &str, bom: bool| assert_eq!(decode_as(b, k), Ok((t.to_owned(), Format::new(k, bom))));
    ok("café".as_bytes(), Kind::Utf8, "café", false);
    ok(b"\xEF\xBB\xBFab", Kind::Utf8, "ab", true);
    ok(b"\xFF\xFEa\0b\0", Kind::Utf16Le, "ab", true);
    ok(b"a\0b\0", Kind::Utf16Le, "ab", false);
    ok(b"\0a\0b", Kind::Utf16Be, "ab", false);
    ok(b"a\0\0\0", Kind::Utf32Le, "a", false);
    ok(b"\0\0\xFE\xFF\0\0\0z", Kind::Utf32Be, "z", true);
    ok(b"\x80\xFFa", Kind::Raw, "\u{80}\u{ff}a", false);
    assert!(decode_as(b"caf\xE9", Kind::Utf8).unwrap_err().contains("UTF-8"));
    for (b, k) in [(&b"a\0b"[..], Kind::Utf16Le), (b"\x00\xD8a\0", Kind::Utf16Le), (b"\xFF\xFF\xFF\xFF", Kind::Utf32Le)] {
        assert!(decode_as(b, k).is_err(), "{b:?}");
    }
}

#[test]
fn pages() {
    let same = |id: u16, bytes: &[u8], text: &str| {
        assert_eq!(decode_as(bytes, Kind::CodePage(id)), Ok((text.to_owned(), page(id))));
        assert_eq!(encode(text, page(id)).as_deref(), Ok(bytes));
    };
    same(1252, b"caf\xE9 \x80 \x99", "café € ™");
    same(1250, b"\xE8\xF8\x9A", "čřš");
    same(1251, b"\xCF\xF0\xE8\xE2\xE5\xF2", "Привет");
    same(1253, b"\xE1\xE2\xE3", "αβγ");
    same(1254, b"\xFD\xDE", "ıŞ");
    same(1258, b"Vi\xEA\xF2t Nam", "Viê\u{323}t Nam");
    same(932, b"\x82\xA0\x83\x41A", "あアA");
    same(936, b"\xC4\xE3\xBA\xC3", "你好");
    same(950, b"\xA7\x41\xA6\x6E", "你好");
    same(949, b"\xB0\xA1\xB3\xAA", "가나");
    assert!(decode_as(b"\x82", Kind::CodePage(932)).unwrap_err().contains("Shift-JIS"));
    assert!(decode_as(b"a", Kind::CodePage(9999)).unwrap_err().contains("not available"));
    assert_eq!(decode_as(b"", Kind::CodePage(1252)), Ok((String::new(), page(1252))));

    // Nothing takes the place of a letter that has none.
    let e = encode("a\nb 漢", page(1252)).unwrap_err();
    assert!(e.contains("U+6F22") && e.contains("line 2") && e.contains("Windows-1252"));
    assert!(encode("x 🙂", page(1252)).unwrap_err().contains("U+1F642"));
    assert_eq!(encode("question? marks ??", page(1252)).unwrap(), b"question? marks ??");
    for (t, id) in [("ı", 1252), ("€", 932), ("¥", 932), ("‾", 932), ("\u{1ea1}", 1258)] {
        assert!(encode(t, page(id)).is_err(), "{t} in {id}");
    }
    let big = b"Gr\xFC\xDFe \xE9\xE8\xE0 ".repeat(300_000);
    let (t, f) = decode_as(&big, Kind::CodePage(1252)).unwrap();
    assert!(encode(&t, f).unwrap() == big);
}

/// Whatever bytes there are, opening and saving gives them back.
#[test]
fn any_bytes_come_back() {
    let mut r = Random(0x9E37_79B9_7F4A_7C15);
    let marks: [&[u8]; 7] = [b"", b"\xEF\xBB\xBF", b"\xFF\xFE", b"\xFE\xFF", b"\xFF\xFE\0\0", b"\0\0\xFE\xFF", b"\xEF\xBB\xBF\xEF\xBB\xBF"];
    let parts: [&[u8]; 16] = [b"a", b"\r\n", b"\n", b"\r", b"\0", b"a\0", b"\0a", "ế".as_bytes(), "😀".as_bytes(), b"\xE1", b"\xFF", b"\x3D\xD8\x00\xDE", b"\xD8\x3D", b"\x82\xA0", b"\xF2", b"\x81"];
    for n in 0..60_000 {
        let mut b = r.pick(&marks).to_vec();
        for _ in 0..r.next(12) {
            if n % 3 == 0 {
                b.push(r.next(256) as u8);
            } else {
                b.extend(r.pick(&parts));
            }
        }
        let (text, f) = decode(b.clone());
        assert_eq!(encode(&text, f).as_deref(), Ok(&b[..]), "{f:?}");
        assert!(f.kind != Kind::Raw || !b.contains(&0) || text.contains('\0'));
        for k in WIDE.into_iter().chain([Kind::Raw]).chain(PAGES.map(Kind::CodePage)) {
            if let Ok((text, f)) = decode_as(&b, k) {
                assert_eq!(encode(&text, f).as_deref(), Ok(&b[..]), "{k:?}");
            }
        }
    }
}

/// Whatever is typed, it is saved as it is or not at all.
#[test]
fn any_text_is_exact_or_refused() {
    let mut r = Random(0xD1B5_4A32_D192_ED03);
    let letters: Vec<char> = "aZ\u{fffd}\u{feff}\0\r\n\t?\\~éÉđĐơựếỆ\u{300}\u{301}\u{303}\u{309}\u{323}₫€¥‾−～ⅠПриветαβγאבعربīžあ漢字你好가나😀🏳\u{80}\u{9f}\u{a0}\u{ff}".chars().collect();
    let mut refused = 0;
    for _ in 0..40_000 {
        let text: String = (0..r.next(8)).map(|_| if r.next(20) == 0 { char::from_u32(r.next(0x3000) as u32).unwrap() } else { r.pick(&letters) }).collect();
        for k in WIDE {
            for bom in [false, true] {
                let b = encode(&text, Format::new(k, bom)).unwrap();
                // Without a mark, a text that begins with one is read as marked: only chosen encodings, never the default.
                if bom || !text.starts_with('\u{feff}') {
                    assert_eq!(decode_as(&b, k), Ok((text.clone(), Format::new(k, bom))));
                }
                if bom && !(k == Kind::Utf16Le && text.starts_with('\0')) {
                    assert_eq!(decode(b), (text.clone(), Format::new(k, true)));
                }
            }
        }
        for f in PAGES.map(page).into_iter().chain([Format::RAW]) {
            match encode(&text, f) {
                Ok(b) => assert_eq!(decode_as(&b, f.kind).map(|t| t.0).as_deref(), Ok(text.as_str()), "{f:?}"),
                Err(e) => refused += e.contains("No bytes were written") as usize + e.contains("no bytes were written") as usize,
            }
        }
    }
    assert!(refused > 10_000);
}
