//! How wide the tabs of a strip are, as in 1.1.1: a name takes the room of 40 letters at most. When the tabs do not fit they
//! shrink, down to 20 letters with the middle left out; after that the strip scrolls.
use euklid_paint::{with_text, Color, FontKind, SpanStyle};

/// Letters of a name that a tab shows at most, and those that it keeps when there is little room.
const MOST: usize = 40;
const LEAST: usize = 20;
/// What stands beside the name: the icon before it, the cross after it.
const AROUND: f32 = 72.0;
/// Where the name may begin, and the room that it may take of `AROUND` when its middle is left out: Qt puts it in the middle
/// of all that the icon and the cross leave.
const NAME: f32 = 32.0;
const SPARE: f32 = 11.0;
const NARROWEST: f32 = 76.0;
/// Both buttons that scroll the strip.
pub const SCROLLERS: f32 = 52.0;
/// A narrower group has no "+", a narrower editor no button that splits it.
const PLUS_FROM: f32 = 400.0;
const SPLIT_FROM: f32 = 480.0;
const PLUS: f32 = 30.0;
const BUTTON: f32 = 28.0;

pub fn measure(text: &str) -> f32 {
    with_text(|t| t.line(text, &[], SpanStyle::new(FontKind::Ui, 13.0, Color::BLACK)).full_width())
}

/// The width that shows `n` letters of a name.
fn for_letters(name: &str, whole: f32, n: usize, wide: &dyn Fn(&str) -> f32) -> f32 {
    let len = name.chars().count();
    if len <= n {
        return whole;
    }
    let ends: String = name.chars().take(1).chain(['…']).chain(name.chars().last()).collect();
    let two = wide(&ends);
    whole.min(two + (whole - two) / (len - 2) as f32 * (n - 2) as f32)
}

/// The name with its middle left out, so that it is no wider than `room`.
pub fn without_middle(name: &str, room: f32, wide: &dyn Fn(&str) -> f32) -> String {
    if wide(name) <= room {
        return name.into();
    }
    let c: Vec<char> = name.chars().collect();
    let cut = |n: usize| -> String { c[..n.div_ceil(2)].iter().chain(&['…']).chain(&c[c.len() - n / 2..]).collect() };
    let (mut low, mut high) = (1, c.len().saturating_sub(1));
    while low < high {
        let n = (low + high).div_ceil(2);
        if wide(&cut(n)) <= room { low = n } else { high = n - 1 }
    }
    cut(low)
}

/// The text with its beginning left out, so that it is no wider than `room`: of a folder the end says most.
pub fn without_start(text: &str, room: f32, wide: &dyn Fn(&str) -> f32) -> String {
    if wide(text) <= room {
        return text.into();
    }
    let starts: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    let at = starts.partition_point(|&i| wide(&format!("…{}", &text[i..])) > room);
    format!("…{}", starts.get(at).map_or("", |&i| &text[i..]))
}
/// A line of the interface that does not fit in its place.
pub fn cut(text: &str, room: f32, size: f32, middle: bool) -> String {
    let wide = |s: &str| with_text(|t| t.line(s, &[], SpanStyle::new(FontKind::Ui, size, Color::BLACK)).full_width());
    // Half a pixel less, since the same letters may take a hair more on the screen.
    (if middle { without_middle } else { without_start })(text, room - 0.5, &wide)
}

#[derive(Debug, Default, PartialEq, Clone)]
pub struct Strip {
    pub names: Vec<String>,
    pub widths: Vec<f32>,
    /// Where each name begins in its tab.
    pub starts: Vec<f32>,
    /// Not even the narrowest tabs fit: the strip scrolls.
    pub scrolls: bool,
    pub plus: bool,
    pub split: bool,
    /// The button that lists every editor.
    pub list: bool,
}

/// What the strip of a group is like. `last`: it carries the buttons for all groups; `area` is the width of all groups together.
pub fn lay(names: &[String], width: f32, last: bool, groups: usize, area: f32, wide: &dyn Fn(&str) -> f32) -> Strip {
    let plus = width >= PLUS_FROM;
    let split = last && (groups > 1 || area >= SPLIT_FROM);
    let lists = last && area >= SPLIT_FROM;
    let whole: Vec<f32> = names.iter().map(|n| wide(n).ceil()).collect();
    let hint: Vec<f32> = names.iter().zip(&whole).map(|(n, w)| (AROUND + for_letters(n, *w, MOST, wide)).max(NARROWEST).ceil()).collect();
    let corner = |list: bool| if plus { PLUS } else { 0.0 } + if split { BUTTON + 6.0 } else { 0.0 } + if list { BUTTON + 2.0 } else { 0.0 };
    let room = (width - corner(false)).max(0.0);
    let least: Vec<f32> = names.iter().zip(&whole).zip(&hint).map(|((n, w), h)| (AROUND + for_letters(n, *w, LEAST, wide)).min((room - SCROLLERS - 8.0).max(NARROWEST)).max(NARROWEST).min(*h).ceil()).collect();
    let mut widths = hint;
    let scrolls = least.iter().sum::<f32>() > room;
    if scrolls {
        widths = least;
    } else {
        // Each gives the same, but none more than it can.
        loop {
            let over = widths.iter().sum::<f32>() - room;
            let can: Vec<usize> = (0..widths.len()).filter(|&i| widths[i] > least[i]).collect();
            if over <= 0.0 || can.is_empty() {
                break;
            }
            let share = (over / can.len() as f32).ceil().max(1.0);
            can.into_iter().for_each(|i| widths[i] = (widths[i] - share).max(least[i]));
        }
    }
    let names: Vec<String> = names.iter().zip(&widths).map(|(n, w)| without_middle(n, w - AROUND + SPARE, wide)).collect();
    let starts = names.iter().zip(&widths).map(|(n, w)| NAME + ((w - AROUND + SPARE - wide(n)).max(0.0) / 2.0).round().min(6.0)).collect();
    Strip { names, widths, starts, scrolls, plus, split, list: scrolls && lists }
}

/// Where the strip stands after a press on one of its buttons: the next tab that was cut off is seen whole.
pub fn scrolled(widths: &[f32], at: f32, room: f32, right: bool) -> f32 {
    let total: f32 = widths.iter().sum();
    let mut x = 0.0;
    let ends: Vec<(f32, f32)> = widths.iter().map(|w| { x += w; (x - w, x) }).collect();
    let to = if right {
        ends.iter().find(|e| e.1 > at + room + 4.0).map_or(at, |e| e.1 - room)
    } else {
        ends.iter().rev().find(|e| e.0 < at - 4.0).map_or(0.0, |e| e.0)
    };
    to.clamp(0.0, (total - room).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> f32 {
        s.chars().count() as f32 * 7.0
    }
    fn strip(names: &[&str], width: f32) -> Strip {
        lay(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>(), width, true, 1, width, &wide)
    }

    #[test]
    fn of_a_folder_the_end_stays() {
        let wide = |s: &str| s.chars().count() as f32;
        assert_eq!(without_start("a/b/c", 5.0, &wide), "a/b/c");
        assert_eq!(without_start("mẹ/con/cháu", 6.0, &wide), "…/cháu");
        assert_eq!(without_start("abc", 1.0, &wide), "…");
        assert_eq!(without_start("abc", 0.0, &wide), "…");
        assert_eq!(without_start("", 0.0, &wide), "");
        for room in 0..400 {
            let text = cut("một/thư mục/rất sâu/ghi chú 🙂/báo cáo", room as f32, 12.0, room % 2 == 0);
            assert!(text.contains('…') || room > 150, "{room}: {text}");
        }
    }

    #[test]
    fn tabs_shrink_before_they_scroll() {
        let s = strip(&["a.txt", "README.md"], 900.0);
        assert_eq!((s.widths, s.scrolls, s.plus, s.split, s.list), (vec![107.0, 135.0], false, true, true, false));
        // A long name stops at 40 letters.
        let long = "báo-cáo-quý-ba-về-việc-đồng-bộ-dữ-liệu-giữa-các-trạm.md";
        let s = strip(&[long], 900.0);
        assert!((s.widths[0] - 72.0 - 280.0).abs() < 8.0 && s.names[0].starts_with("báo-cáo") && s.names[0].ends_with(".md") && s.names[0].contains('…'), "{s:?}");
        // Three of them give the same, down to 20 letters.
        let s = strip(&[long, long, long], 900.0);
        assert!(!s.scrolls && s.widths.iter().sum::<f32>() <= 836.0 && s.widths[0] > 270.0, "{s:?}");
        let s = strip(&[long, "a.txt", long, long], 860.0);
        assert!(!s.scrolls && s.widths[1] >= 76.0 && s.widths.iter().sum::<f32>() <= 796.0, "{s:?}");
        let s = strip(&[long; 8], 700.0);
        assert!(s.scrolls && s.list && s.widths.iter().all(|w| (*w - 72.0 - 140.0).abs() < 8.0), "{s:?}");
        assert!(s.names.iter().all(|n| wide(n) <= 159.0));
    }

    #[test]
    fn a_narrow_group_keeps_its_room_for_the_tabs() {
        let s = strip(&["a.txt"], 390.0);
        assert!(!s.plus && !s.split && !s.list);
        let s = strip(&["a.txt"], 450.0);
        assert!(s.plus && !s.split);
        // With two groups the button to join them stays.
        let s = lay(&["a.txt".into()], 200.0, true, 2, 400.0, &wide);
        assert!(s.split && !s.plus);
        assert!(lay(&[], 0.0, true, 1, 0.0, &wide).widths.is_empty());
    }

    #[test]
    fn its_buttons_bring_the_next_tab() {
        let w = [100.0; 6];
        assert_eq!(scrolled(&w, 0.0, 250.0, true), 50.0);
        assert_eq!(scrolled(&w, 50.0, 250.0, true), 150.0);
        assert_eq!(scrolled(&w, 350.0, 250.0, true), 350.0);
        assert_eq!(scrolled(&w, 350.0, 250.0, false), 300.0);
        assert_eq!(scrolled(&w, 50.0, 250.0, false), 0.0);
        assert_eq!(scrolled(&w, 0.0, 250.0, false), 0.0);
    }

    #[test]
    fn the_middle_goes() {
        assert_eq!(without_middle("abcdefghij", 70.0, &wide), "abcdefghij");
        assert_eq!(without_middle("abcdefghij", 42.0, &wide), "abc…ij");
        assert_eq!(without_middle("abcdefghij", 1.0, &wide), "a…");
        assert_eq!(without_middle("", 0.0, &wide), "");
    }
}
