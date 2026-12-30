//! The system's fonts for PDFs that name a font and do not bring it along.
use crate::draw::INSTALLED;
use hayro::hayro_interpret::font::{FallbackFontQuery, FontData, FontQuery};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use resvg::usvg::fontdb::{Family, Query, Source, Stretch, Style, Weight, ID};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// The font for a query: the one it names, one with the letters it needs, or one of those that come with the reader.
pub fn find(query: &FontQuery) -> Option<(FontData, u32)> {
    match query {
        FontQuery::Standard(s) => Some(s.get_font_data()),
        FontQuery::Fallback(q) => load(named(q).or_else(|| of_writing(q)).or_else(|| usual(q))?),
    }
}

fn style(q: &FallbackFontQuery) -> (Weight, Style) {
    let weight = if q.is_bold { q.font_weight.max(700) } else { q.font_weight };
    (Weight(weight.clamp(100, 900) as u16), if q.is_italic { Style::Italic } else { Style::Normal })
}

/// Letters and digits only, in lower case, so that `TimesNewRoman,Bold` and `Times New Roman` meet.
fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The words after a family's name that only say its style.
const STYLES: [&str; 14] =
    ["psmt", "mt", "ps", "bold", "italic", "oblique", "regular", "roman", "normal", "semibold", "light", "medium", "black", "book"];

fn named(q: &FallbackFontQuery) -> Option<ID> {
    static FAMILIES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
        let names = INSTALLED.faces().flat_map(|f| f.families.iter().map(|n| n.0.clone()));
        names.map(|n| (plain(&n), n)).collect()
    });
    let mut wanted: Vec<String> = [&q.font_family, &q.post_script_name, &q.font_name].into_iter().flatten().map(|n| plain(n)).collect();
    for n in &mut wanted {
        // Windows gives its own fonts in place of the three that every reader knows, and 1.1.1 took them.
        if cfg!(windows) {
            for (old, new) in [("helvetica", "arial"), ("timesroman", "timesnewroman"), ("couriernew", "couriernew"), ("courier", "couriernew")] {
                if let Some(rest) = n.strip_prefix(old) {
                    *n = format!("{new}{rest}");
                    break;
                }
            }
            if let Some(rest) = n.strip_prefix("times").filter(|r| !r.starts_with("new")) {
                *n = format!("timesnewroman{rest}");
            }
        }
    }
    let family = wanted.iter().find_map(|n| {
        let mut n = n.as_str();
        loop {
            if let Some(f) = FAMILIES.get(n) {
                return Some(f);
            }
            n = STYLES.iter().find_map(|s| n.strip_suffix(s)).filter(|n| !n.is_empty())?;
        }
    })?;
    let (weight, style) = style(q);
    INSTALLED.query(&Query { families: &[Family::Name(family)], weight, stretch: Stretch::Normal, style })
}

/// What Windows itself gives for a font that it does not have.
fn usual(q: &FallbackFontQuery) -> Option<ID> {
    let family = match (q.is_fixed_pitch, q.is_serif) {
        (true, _) => "Courier New",
        (_, true) => "Times New Roman",
        _ => "Arial",
    };
    let (weight, style) = style(q);
    let query = || INSTALLED.query(&Query { families: &[Family::Name(family)], weight, stretch: Stretch::Normal, style });
    cfg!(windows).then(query).flatten()
}

/// Chinese, Japanese and Korean files often leave their fonts out, for every reader in those countries has them.
fn of_writing(q: &FallbackFontQuery) -> Option<ID> {
    let name = q.post_script_name.as_deref().unwrap_or_default().to_lowercase();
    let serif = q.is_serif || ["mincho", "ryumin", "song", "sung", "ming", "batang", "myungjo", "myeongjo"].iter().any(|n| name.contains(n));
    let (serifs, plain): (&[&str], &[&str]) = match q.character_collection.as_ref()?.family {
        CidFamily::AdobeJapan1 => (
            &["MS Mincho", "MS PMincho", "Yu Mincho", "Noto Serif CJK JP", "Noto Serif JP", "IPAMincho"],
            &["MS Gothic", "Yu Gothic", "Meiryo", "Noto Sans CJK JP", "Noto Sans JP", "IPAGothic"],
        ),
        CidFamily::AdobeGB1 => (
            &["SimSun", "NSimSun", "Noto Serif CJK SC", "Noto Serif SC"],
            &["SimHei", "Microsoft YaHei", "Noto Sans CJK SC", "Noto Sans SC", "WenQuanYi Zen Hei"],
        ),
        CidFamily::AdobeCNS1 => (
            &["PMingLiU", "MingLiU", "PMingLiU-ExtB", "Noto Serif CJK TC", "Noto Serif TC"],
            &["Microsoft JhengHei", "Noto Sans CJK TC", "Noto Sans TC"],
        ),
        CidFamily::AdobeKorea1 => (
            &["Batang", "Noto Serif CJK KR", "Noto Serif KR"],
            &["Malgun Gothic", "Gulim", "Dotum", "Noto Sans CJK KR", "Noto Sans KR"],
        ),
        _ => return None,
    };
    let (first, then) = if serif { (serifs, plain) } else { (plain, serifs) };
    let (weight, style) = style(q);
    // One of the four has all their letters, though not always in the shape that a reader there expects.
    let any = ["Microsoft YaHei", "SimSun", "Yu Gothic", "MS Gothic", "Malgun Gothic", "Noto Sans CJK SC", "Droid Sans Fallback"];
    let find = |f: &&str| INSTALLED.query(&Query { families: &[Family::Name(f)], weight, stretch: Stretch::Normal, style });
    first.iter().chain(then).chain(&any).find_map(find)
}

/// The files stay mapped, not read: one of these fonts may have 20 MB.
fn load(id: ID) -> Option<(FontData, u32)> {
    static OPEN: LazyLock<Mutex<HashMap<ID, FontData>>> = LazyLock::new(Default::default);
    let face = INSTALLED.face(id)?;
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = open.get(&id) {
        return Some((d.clone(), face.index));
    }
    let data: FontData = match &face.source {
        Source::Binary(d) | Source::SharedFile(_, d) => Arc::new(Shared(d.clone())),
        Source::File(path) => {
            let file = std::fs::File::open(path).ok()?;
            // SAFETY: a font that the system has installed; nobody writes to one that is in use.
            Arc::new(unsafe { memmap2::Mmap::map(&file) }.ok()?)
        }
    };
    open.insert(id, data.clone());
    Some((data, face.index))
}

struct Shared(Arc<dyn AsRef<[u8]> + Send + Sync>);
impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        (*self.0).as_ref()
    }
}
