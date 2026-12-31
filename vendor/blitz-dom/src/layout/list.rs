use blitz_traits::node_id::NodeId;
use markup5ever::local_name;
use parley_web::{CaseTransform, InlineBuilder};
use style::computed_values::list_style_type::T as ListStyleType;
use style::values::computed::{Content, ContentItem};
use style::{
    computed_values::list_style_position::T as ListStylePosition, counter_style::CounterStyle,
};
use stylo_taffy::CopyStyleGetters;

use crate::{
    BaseDocument,
    node::{ListItemLayout, ListItemLayoutPosition, Marker},
    text::parley::stylo_to_parley,
};

pub(super) const BULLET_FONT_FAMILY: &str = "Bullet, monospace, sans-serif";

impl crate::node::Node {
    /// Euklid Editor: an item of a list whose sign stands outside of it.
    pub(crate) fn has_a_sign_beside_it(&self) -> bool {
        self.element_data()
            .and_then(|e| e.list_item_data.as_ref())
            .is_some_and(|l| matches!(l.position, ListItemLayoutPosition::Outside(_)))
    }
}

pub(super) fn collect_list_item_children(
    doc: &mut BaseDocument,
    index: &mut i64,
    reversed: bool,
    node_id: NodeId,
) {
    let children = doc.nodes[node_id].children.clone();
    for child in children.into_iter() {
        // Euklid Editor: an item may name its number, and the next ones count on from there.
        if let Some(own) = doc.nodes[child]
            .element_data()
            .filter(|e| e.name.local == local_name!("li"))
            .and_then(|e| e.attr(local_name!("value")))
            .and_then(whole_number)
        {
            *index = own - 1;
        }
        if let Some(layout) = node_list_item_child(doc, child, *index) {
            let node = &mut doc.nodes[child];
            node.element_data_mut().unwrap().list_item_data = Some(Box::new(layout));
            *index += if reversed { -1 } else { 1 };
            collect_list_item_children(doc, index, reversed, child);
        } else {
            // Unset marker in case it was previously set
            let node = &mut doc.nodes[child];
            if let Some(element_data) = node.element_data_mut() {
                element_data.list_item_data = None;
            }
        }
    }
}

/// Euklid Editor: a number as an attribute of a list holds it.
pub(super) fn whole_number(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let n = digits[..end].parse::<i32>().ok()? as i64;
    Some(if s.starts_with('-') { -n } else { n })
}

/// Euklid Editor: what the first item of an `ol` counts as, less one.
pub(super) fn first_index(doc: &BaseDocument, list: NodeId, reversed: bool) -> i64 {
    let node = &doc.nodes[list];
    let start = node
        .element_data()
        .and_then(|e| e.attr(local_name!("start")))
        .and_then(whole_number);
    start.map(|n| n - 1).unwrap_or_else(|| {
        if !reversed {
            return 0;
        }
        let items = node.children.iter().filter(|c| {
            doc.nodes[**c]
                .element_data()
                .is_some_and(|e| e.name.local == local_name!("li"))
        });
        items.count() as i64 - 1
    })
}

// Return a child node which is of display: list-item
fn node_list_item_child(
    doc: &mut BaseDocument,
    child_id: NodeId,
    index: i64,
) -> Option<ListItemLayout> {
    let node = &doc.nodes[child_id];

    // We only care about elements with display: list-item (li's have this automatically)
    if !node
        .primary_styles()
        .is_some_and(|style| style.get_box().display.is_list_item())
    {
        return None;
    }

    //Break on container elements when already in a list
    if node
        .element_data()
        .map(|element_data| {
            matches!(
                element_data.name.local,
                local_name!("ol") | local_name!("ul"),
            )
        })
        .unwrap_or(false)
    {
        return None;
    };

    let styles = node.primary_styles().unwrap();
    let list_style_type = styles.get_list_style_type();
    let list_style_position = styles.clone_list_style_position();
    // Euklid Editor: `::marker`, and words of its own for the sign.
    let look = {
        use style::shared_lock::StylesheetGuards;
        let guard = doc.guard.read();
        doc.stylist.lazily_compute_pseudo_element_style(
            &StylesheetGuards::same(&guard),
            crate::stylo::BlitzNode(node),
            &style::selector_parser::PseudoElement::Marker,
            style::stylist::RuleInclusion::All,
            &styles,
            false,
            None,
        )
    };
    let own = match look.as_ref().map(|l| &l.get_counters().content) {
        Some(Content::Items(data)) => {
            let mut words = String::new();
            for item in &data.items[0..data.alt_start] {
                match item {
                    ContentItem::String(s) => words.push_str(s),
                    ContentItem::Counter(_, kind) | ContentItem::Counters(_, _, kind) => {
                        words.push_str(&counter(kind, index.saturating_add(1).clamp(i32::MIN as i64, i32::MAX as i64) as i32));
                    }
                    _ => {}
                }
            }
            Some(Marker::String(words))
        }
        Some(Content::None) => return None,
        _ => None,
    };
    let marker = match own {
        Some(own) => own,
        None => marker_for_style(list_style_type, index)?,
    };

    let position = match list_style_position {
        ListStylePosition::Inside => ListItemLayoutPosition::Inside,
        ListStylePosition::Outside => {
            let mut parley_style = stylo_to_parley::style(child_id, look.as_ref().unwrap_or(&styles));
            // The UA stylesheet gives `::marker` `white-space: pre` (CSS Lists 3
            // §3.1). Without it the builder collapses the trailing space of
            // "1. " away and an outside marker ends flush against the item text.
            parley_style.white_space_collapse = parley::WhiteSpaceCollapse::Preserve;

            let mut font_ctx = doc.font_ctx.lock().unwrap();
            let runs = doc
                .layout_ctx
                .style_run_builder(&mut font_ctx, doc.viewport.scale(), true);
            let mut builder = InlineBuilder::new(
                runs,
                &mut doc.inline_scratch,
                parley_style,
                CaseTransform::NONE,
                String::new(),
            );
            let marker_id = child_id.as_u64();
            match &marker {
                // Euklid Editor: signs are painted as shapes. Only the size of the item's letters counts here.
                Marker::Char(_) => builder.push_generated_text(marker_id, "x"),
                Marker::String(str) => builder.push_generated_text(marker_id, str),
            };

            let mut layout = parley::Layout::new();
            builder.build_into(&mut layout);
            let width = layout.calculate_content_widths().max;
            layout.break_all_lines(Some(width));

            ListItemLayoutPosition::Outside(Box::new(layout))
        }
    };

    Some(ListItemLayout {
        marker,
        look,
        position,
        content_box_subpixel_offset: taffy::Point::ZERO,
    })
}

// Determine the marker to render for a given list style type
fn marker_for_style(list_style_type: &ListStyleType, number: i64) -> Option<Marker> {
    // Euklid Editor: letters and Roman numbers begin at one; before that there are plain numbers.
    let index = number.max(0) as usize;
    if number < 0
        && let CounterStyle::Name(name) = &list_style_type.0
        && !matches!(&*name.0, "disc" | "circle" | "square" | "disclosure-open" | "disclosure-closed")
    {
        return Some(Marker::String(format!("{}. ", number + 1)));
    }
    Some(match &list_style_type.0 {
        CounterStyle::None => return None,
        CounterStyle::Name(name) => match &*name.0 {
            "lower-alpha" => {
                let mut marker = String::new();
                build_alpha_marker(index, &mut marker);
                Marker::String(format!("{marker}. "))
            }
            "upper-alpha" => {
                let mut marker = String::new();
                build_alpha_marker(index, &mut marker);
                Marker::String(format!("{}. ", marker.to_ascii_uppercase()))
            }
            "decimal" => Marker::String(format!("{}. ", index + 1)),
            // Euklid Editor: more kinds of numbers.
            "decimal-leading-zero" => Marker::String(format!("{:02}. ", index + 1)),
            "lower-latin" | "upper-latin" => {
                let mut marker = String::new();
                build_alpha_marker(index, &mut marker);
                if &*name.0 == "upper-latin" {
                    marker = marker.to_ascii_uppercase();
                }
                Marker::String(format!("{marker}. "))
            }
            "lower-roman" => Marker::String(format!("{}. ", roman(index + 1).to_ascii_lowercase())),
            "upper-roman" => Marker::String(format!("{}. ", roman(index + 1))),
            "lower-greek" => Marker::String(format!("{}. ", greek(index))),
            "cjk-decimal" => Marker::String(cjk_decimal_marker(index + 1)),
            "disc" => Marker::Char('•'),
            "circle" => Marker::Char('◦'),
            "square" => Marker::Char('▪'),
            "disclosure-open" => Marker::Char('▾'),
            "disclosure-closed" => Marker::Char('▸'),
            _ => Marker::String(format!("{}. ", index + 1)),
        },
        CounterStyle::String(atom_string) => Marker::String(atom_string.as_ref().to_string()),
        CounterStyle::Symbols { symbols, .. } => {
            // Use symbols from counter-style definition
            let syms = &symbols.0;
            let len = syms.len();
            if len == 0 {
                Marker::Char('•')
            } else {
                // Cycle through symbols based on index: 1st, 2nd, 1st, 2nd, etc.
                let idx = if len > 1 { index % len } else { 0 };
                // Symbol is String or Ident variant, extract the string value
                let sym = &syms[idx];
                let marker_str = match sym {
                    style::counter_style::Symbol::String(s) => s.to_string(),
                    style::counter_style::Symbol::Ident(id) => id.0.to_string(),
                };
                Marker::String(marker_str)
            }
        }
    })
}

/// Euklid Editor: a number as a kind of counter writes it.
pub(super) fn counter(style: &CounterStyle, n: i32) -> String {
    let kind = match style {
        CounterStyle::Name(name) => name.0.to_string(),
        _ => String::new(),
    };
    let sign = match kind.as_str() {
        "none" => return String::new(),
        "disc" => return "•".into(),
        "circle" => return "◦".into(),
        "square" => return "▪".into(),
        "decimal-leading-zero" => return format!("{n:02}"),
        _ => (n > 0).then(|| marker_for_style(&ListStyleType(style.clone()), n as i64 - 1)).flatten(),
    };
    match sign {
        Some(Marker::String(s)) => s.trim_end_matches(". ").to_string(),
        Some(Marker::Char(c)) => c.to_string(),
        None => n.to_string(),
    }
}

fn roman(mut n: usize) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    let mut s = String::new();
    for (value, sign) in [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"),
        (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ] {
        while n >= value {
            s.push_str(sign);
            n -= value;
        }
    }
    s
}

fn greek(mut index: usize) -> String {
    const LETTERS: [char; 24] = [
        'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ', 'ν', 'ξ', 'ο', 'π', 'ρ', 'σ',
        'τ', 'υ', 'φ', 'χ', 'ψ', 'ω',
    ];
    let mut s = String::new();
    loop {
        s.insert(0, LETTERS[index % 24]);
        if index < 24 {
            return s;
        }
        index = index / 24 - 1;
    }
}

fn cjk_decimal_marker(ordinal: usize) -> String {
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];

    let exponent = ordinal.checked_ilog10().unwrap_or(0);
    // The digits and suffix each occupy three UTF-8 bytes.
    let mut marker = String::with_capacity(3 * (exponent as usize + 2));
    let mut divisor = 10usize.pow(exponent);
    while divisor != 0 {
        marker.push(DIGITS[(ordinal / divisor) % 10]);
        divisor /= 10;
    }
    marker.push('、');
    marker
}

const ALPHABET: [char; 26] = [
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z',
];

// Construct alphanumeric marker from index, appending characters when index exceeds powers of 26
fn build_alpha_marker(index: usize, str: &mut String) {
    let rem = index % 26;
    let sym = ALPHABET[rem];
    str.insert(0, sym);
    let rest = (index - rem) as i64 / 26 - 1;
    if rest >= 0 {
        build_alpha_marker(rest as usize, str);
    }
}

#[cfg(test)]
mod tests {
    use crate::node::Marker;
    use style::{
        Atom,
        counter_style::CounterStyle,
        values::{CustomIdent, computed::ListStyleType},
    };

    use super::marker_for_style;

    fn list_style(s: &str) -> ListStyleType {
        ListStyleType(CounterStyle::Name(CustomIdent(Atom::from(s))))
    }

    #[test]
    fn test_marker_for_disc() {
        let result = marker_for_style(&ListStyleType::disc(), 0);
        assert_eq!(result, Some(Marker::Char('•')));
    }

    #[test]
    fn test_marker_for_decimal() {
        let result_1 = marker_for_style(&list_style("decimal"), 0);
        let result_2 = marker_for_style(&list_style("decimal"), 1);
        assert_eq!(result_1, Some(Marker::String("1. ".to_string())));
        assert_eq!(result_2, Some(Marker::String("2. ".to_string())));
    }

    #[test]
    fn test_marker_for_lower_alpha() {
        let result_1 = marker_for_style(&list_style("lower-alpha"), 0);
        let result_2 = marker_for_style(&list_style("lower-alpha"), 1);
        let result_extended_1 = marker_for_style(&list_style("lower-alpha"), 26);
        let result_extended_2 = marker_for_style(&list_style("lower-alpha"), 27);
        assert_eq!(result_1, Some(Marker::String("a. ".to_string())));
        assert_eq!(result_2, Some(Marker::String("b. ".to_string())));
        assert_eq!(result_extended_1, Some(Marker::String("aa. ".to_string())));
        assert_eq!(result_extended_2, Some(Marker::String("ab. ".to_string())));
    }

    #[test]
    fn test_marker_for_upper_alpha() {
        let result_1 = marker_for_style(&list_style("upper-alpha"), 0);
        let result_2 = marker_for_style(&list_style("upper-alpha"), 1);
        let result_extended_1 = marker_for_style(&list_style("upper-alpha"), 26);
        let result_extended_2 = marker_for_style(&list_style("upper-alpha"), 27);
        assert_eq!(result_1, Some(Marker::String("A. ".to_string())));
        assert_eq!(result_2, Some(Marker::String("B. ".to_string())));
        assert_eq!(result_extended_1, Some(Marker::String("AA. ".to_string())));
        assert_eq!(result_extended_2, Some(Marker::String("AB. ".to_string())));
    }
}
