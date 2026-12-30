//! Euklid Editor: the sign of a root, chosen as KaTeX's `makeSqrtImage` does.
use ratex_font::{get_char_metrics, FontId};
use ratex_types::math_style::MathStyle;
use ratex_types::path_command::PathCommand;

/// In em of the text around it.
#[derive(Debug, Clone)]
pub struct Surd {
    pub font: FontId,
    /// How much larger than that text the sign is: in scripts it is that of the text itself.
    pub scale: f64,
    /// From its foot to the top of its line.
    pub height: f64,
    pub advance: f64,
    /// No font has one as tall: its outline, from the top of the line at 0 downwards.
    pub tall: Option<Vec<PathCommand>>,
}

const SQRT: u32 = 0x221A;

impl Surd {
    pub fn for_height(min: f64, style: MathStyle) -> Self {
        let own = style.size_multiplier();
        // The sizes are looked through in the size of the text.
        let height = min * own;
        let main = get_char_metrics(FontId::MainRegular, SQRT).map_or(1.0, |m| m.height + m.depth);
        let small = [MathStyle::ScriptScript, MathStyle::Script, MathStyle::Text]
            .iter()
            .any(|s| s.size_multiplier() + 0.001 >= own && main * s.size_multiplier() > height);
        if small {
            let size = if min < 1.0 {
                1.0
            } else if min < 1.4 {
                0.7
            } else {
                own
            };
            return Self { font: FontId::MainRegular, scale: 1.0 / size, height: 1.0 / size, advance: 0.833 / size, tall: None };
        }
        for (font, tall) in [
            (FontId::Size1Regular, 1.2),
            (FontId::Size2Regular, 1.8),
            (FontId::Size3Regular, 2.4),
            (FontId::Size4Regular, 3.0),
        ] {
            if get_char_metrics(font, SQRT).map_or(tall, |m| m.height + m.depth) > height {
                return Self { font, scale: 1.0 / own, height: tall / own, advance: 1.0 / own, tall: None };
            }
        }
        let view = (1000.0 * min).floor() + 80.0;
        let path = format!(
            "M702 80H1056V120H742v{}l-4 4-4 4c-.667.7 -2 1.5-4 2.5s-4.167 1.833-6.5 2.5-5.5 1-9.5 1h-12l-28-84c-16.667-52-96.667 -294.333-240-727l-212 -643 -85 170c-4-3.333-8.333-7.667-13 -13l-13-13l77-155 77-156c66 199.333 139 419.667 219 661 l218 661z",
            view - 54.0 - 80.0
        );
        let at = |v: f64| v / 1000.0;
        let outline = crate::katex_svg::parse_svg_path_data(&path)
            .into_iter()
            .map(|c| match c {
                PathCommand::MoveTo { x, y } => PathCommand::MoveTo { x: at(x), y: at(y - 80.0) },
                PathCommand::LineTo { x, y } => PathCommand::LineTo { x: at(x), y: at(y - 80.0) },
                PathCommand::CubicTo { x1, y1, x2, y2, x, y } => PathCommand::CubicTo {
                    x1: at(x1),
                    y1: at(y1 - 80.0),
                    x2: at(x2),
                    y2: at(y2 - 80.0),
                    x: at(x),
                    y: at(y - 80.0),
                },
                PathCommand::QuadTo { x1, y1, x, y } => PathCommand::QuadTo { x1: at(x1), y1: at(y1 - 80.0), x: at(x), y: at(y - 80.0) },
                PathCommand::Close => PathCommand::Close,
            })
            .collect();
        Self { font: FontId::Size4Regular, scale: 1.0, height: min, advance: 1.056, tall: Some(outline) }
    }
}
