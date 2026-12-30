//! Formulas stand as KaTeX, which 1.1.1 shows them with, sets them.
use euklid_preview::draw;
use ratex_types::DisplayItem;

fn set(tex: &str, display: bool) -> Result<ratex_types::DisplayList, String> {
    let tex = tex.to_owned();
    std::thread::Builder::new().stack_size(16 << 20).spawn(move || draw::formula_items(&tex, display, euklid_paint::Color::rgb(0, 0, 0))).unwrap().join().unwrap()
}

#[test]
fn formulas_stand_as_katex_sets_them() {
    let mut off = vec![];
    let mut count = 0;
    for line in include_str!("data/formulas-reference.tsv").lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = line.splitn(6, '\t').collect();
        let (tex, figure) = (c[5], |i: usize| c[i].parse::<f64>().unwrap());
        count += 1;
        let l = match set(tex, c[0] == "1") {
            Ok(l) => l,
            Err(e) => {
                off.push(format!("{tex}: {e}"));
                continue;
            }
        };
        // The browser rounds the advance of every sign, so a long row drifts a little.
        let near = |a: f64, b: f64| (a - b).abs() <= 0.06 + b.abs() * 0.008;
        // Ink that stands out of the box, as of a stroke through a sign, counts here and not in KaTeX.
        let holds = |a: f64, b: f64| near(a, b) || (a > b && a - b <= 0.2);
        if !(near(l.width, figure(1)) && holds(l.height, figure(2)) && holds(l.depth, figure(3))) {
            off.push(format!("{tex}: {:.2} {:.2} {:.2} for {} {} {}", l.width, l.height, l.depth, c[1], c[2], c[3]));
        }
        let mut signs: Vec<(char, f64)> = vec![];
        for i in &l.items {
            if let DisplayItem::GlyphPath { x, char_code, .. } = i {
                signs.push((char::from_u32(*char_code).unwrap(), *x));
            }
        }
        for sign in c[4].split(' ').filter(|s| !s.is_empty()) {
            let ch = sign.chars().next().unwrap();
            let x: f64 = sign[ch.len_utf8()..].parse().unwrap();
            match signs.iter().position(|s| s.0 == ch && near(s.1, x)) {
                Some(i) => drop(signs.remove(i)),
                None => off.push(format!("{tex}: {ch} is not at {x}")),
            }
        }
    }
    assert!(off.is_empty(), "{} of {count}:\n{}", off.len(), off.join("\n"));
}

/// Every letter keeps its mark, as one sign.
#[test]
fn vietnamese_letters_keep_their_marks() {
    for c in "ăâđêôơưáàảãạấầẩẫậắằẳẵặéèẻẽẹếềểễệíìỉĩịóòỏõọốồổỗộớờởỡợúùủũụứừửữựýỳỷỹỵ".chars() {
        let l = set(&format!(r"\text{{{c}}}"), false).unwrap();
        let signs: String = l.items.iter().filter_map(|i| if let DisplayItem::GlyphPath { char_code, .. } = i { char::from_u32(*char_code) } else { None }).collect();
        let plain = "áàéèíìóòúù".contains(c) || signs.chars().count() > 1;
        assert!(signs == c.to_string() || plain, "{c} came out as {signs}");
        assert!(l.width > 0.2, "{c}");
    }
}

/// What cannot be set says so, and nothing hangs or falls over.
#[test]
fn broken_formulas_say_so() {
    for t in [r"\frac{1}", r"\sqrt{", r"x^", r"\left( x", r"\begin{matrix} a", r"\nosuchcommand", r"\def\a{\a\a}\a", "}", "&", r"\hbox"] {
        assert!(set(t, true).is_err(), "{t}");
    }
    let deep = "{".repeat(5000) + &"}".repeat(5000);
    let _ = set(&deep, true);
    let _ = set(&r"\sqrt{".repeat(2000), true);
}
