//! Euklid Editor: tables, trees, code and icons in texts (`StripeTable`, `AtomTable`, `StripeTree`,
//! `AtomTree`, `StripeCode`, `AtomOpenIconic`).

use super::layout::SheetBlock;
use super::parser::create_sheet;
use super::{CreoleMode, LineBreakStrategy, SkinSimple};
use crate::klimt::color::HColor;
use crate::klimt::drawing::ugraphic::{UGraphic, ULine, URectangle, UShape, UTranslate};
use crate::klimt::font::config::FontConfiguration;
use crate::klimt::font::{Dimension, StringBounder};
use crate::klimt::geom::HorizontalAlignment;
use crate::klimt::shape::{with_margin, TextBlock};
use crate::style::Margins;
use regex::Regex;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

static TABLE_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(<#\w+(,#?\w+)?>)?\|(=)?.*\|$").expect("valid"));
static COLORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*<(#\w+)(?:,(#?\w+))?>").expect("valid"));
static ICON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^<(#\w+)?&([-\w]+)([{,]?(?:(?:scale=|\*)[0-9.]+)?(?:,?color[= :](?:#[0-9a-fA-F]{1,8}|\w+))?\}?)?>")
        .expect("valid")
});
static SCALE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:scale=|\*)([0-9.]+)").expect("valid"));
static COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"color[= :](#[0-9a-fA-F]{1,8}|\w+)").expect("valid"));

pub fn is_table_line(s: &str) -> bool {
    TABLE_LINE.is_match(s)
}

pub fn is_tree_line(s: &str) -> bool {
    s.starts_with("|_")
}

/// The colours a line or cell opens with, and what follows them.
fn colors(s: &str) -> (Option<HColor>, Option<HColor>, &str) {
    match COLORS.captures(s) {
        Some(c) => (
            Some(HColor::parse_or_white(&c[1])),
            c.get(2).map(|m| HColor::parse_or_white(m.as_str())),
            &s[c[0].len()..],
        ),
        None => (None, None, s),
    }
}

fn text(lines: &[String], fc: &FontConfiguration, padding: Margins, skin: &SkinSimple) -> Rc<dyn TextBlock> {
    let sheet = create_sheet(lines, fc, HorizontalAlignment::Left, skin, CreoleMode::Full);
    Rc::new(SheetBlock::new(sheet, LineBreakStrategy::NONE, padding, 0.0, 0.0))
}

struct Cell {
    block: Rc<dyn TextBlock>,
    right: bool,
    back: Option<HColor>,
}

struct Table {
    rows: Vec<(Option<HColor>, Vec<Cell>)>,
    line: HColor,
}

/// The table that `lines` write.
pub fn table(lines: &[String], fc: &FontConfiguration, skin: &SkinSimple) -> Rc<dyn TextBlock> {
    let mut rows = Vec::new();
    let mut line = None;
    for (i, l) in lines.iter().enumerate() {
        let l = l.replace("\\|", "\u{E000}");
        let (back, front, rest) = colors(&l);
        if i == 0 {
            line = front;
        }
        let cells = rest
            .split('|')
            .filter(|c| !c.is_empty())
            .map(|c| {
                let c = c.replace('\u{E000}', "|");
                let (font, c) = match c.strip_prefix('=') {
                    Some(c) => (fc.bold(), c),
                    None => (fc.clone(), &c[..]),
                };
                let (back, _, c) = colors(c);
                let mut right = false;
                let words: Vec<String> = super::with_newlines(c)
                    .iter()
                    .flat_map(|l| l.split('\u{E100}'))
                    .map(|l| match l.strip_prefix("<r>") {
                        Some(l) => {
                            right = true;
                            l.to_string()
                        }
                        None => l.to_string(),
                    })
                    .collect();
                Cell { block: text(&words, &font, skin.padding, skin), right, back }
            })
            .collect();
        rows.push((back, cells));
    }
    let line = line.unwrap_or_else(|| fc.color().clone());
    with_margin(Rc::new(Table { rows, line }), Margins::new(2.0, 2.0, 2.0, 2.0))
}

impl Table {
    /// Where the columns and rows begin, and where the last ones end.
    fn grid(&self, sb: &dyn StringBounder) -> (Vec<f64>, Vec<f64>) {
        let mut widths = vec![0.0f64; self.rows.iter().map(|r| r.1.len()).max().unwrap_or(0)];
        let mut ys = vec![0.0];
        for (_, cells) in &self.rows {
            let mut height = 0.0f64;
            for (w, c) in widths.iter_mut().zip(cells) {
                let d = c.block.calculate_dimension(sb);
                *w = w.max(d.width);
                height = height.max(d.height);
            }
            ys.push(ys[ys.len() - 1] + height);
        }
        let mut xs = vec![0.0];
        for w in widths {
            xs.push(xs[xs.len() - 1] + w);
        }
        (xs, ys)
    }
}

impl TextBlock for Table {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        let (xs, ys) = self.grid(sb);
        Dimension::new(xs[xs.len() - 1], ys[ys.len() - 1])
    }

    fn draw(&self, ug: &UGraphic) {
        let sb = ug.string_bounder();
        let (xs, ys) = self.grid(sb);
        let (right, bottom) = (xs[xs.len() - 1], ys[ys.len() - 1]);
        let fill = |x1: f64, x2: f64, y1: f64, y2: f64, color: &HColor| {
            ug.apply_color(HColor::TRANSPARENT)
                .apply_back_color(color.clone())
                .apply_translate(UTranslate::new(x1, y1))
                .draw(URectangle::build(x2 - x1, y2 - y1));
        };
        for (i, (back, cells)) in self.rows.iter().enumerate() {
            if let Some(c) = back {
                fill(0.0, right, ys[i], ys[i + 1], c);
            }
            for (j, cell) in cells.iter().enumerate() {
                let mut inner = ug.clone();
                if let Some(c) = &cell.back {
                    fill(xs[j], xs[j + 1], ys[i], ys[i + 1], c);
                    inner = inner.apply_back_color(c.clone());
                }
                let dx = if cell.right { xs[j + 1] - xs[j] - cell.block.calculate_dimension(sb).width } else { 0.0 };
                cell.block.draw(&inner.apply_translate(UTranslate::new(xs[j] + dx, ys[i])));
            }
        }
        let ug = ug.apply_color(self.line.clone());
        for y in &ys {
            ug.apply_translate(UTranslate::dy(*y)).draw(ULine::hline(right));
        }
        for x in &xs {
            ug.apply_translate(UTranslate::dx(*x)).draw(ULine::vline(bottom));
        }
    }
}

struct Tree {
    rows: Vec<(usize, Rc<dyn TextBlock>)>,
    line: HColor,
}

const STEP: f64 = 8.0;

/// The tree that lines beginning with `|_` write.
pub fn tree(lines: &[String], fc: &FontConfiguration, skin: &SkinSimple) -> Rc<dyn TextBlock> {
    let mut rows = Vec::new();
    for l in lines {
        let mut level = 1;
        let mut rest = &l[..];
        while let Some(r) = rest.strip_prefix("  ").or_else(|| rest.strip_prefix('\t')) {
            level += 1;
            rest = r;
        }
        let words = rest.trim_start();
        let words = words.strip_prefix("|_").unwrap_or(words);
        rows.push((level, text(&[words.to_string()], fc, Margins::default(), skin)));
    }
    with_margin(Rc::new(Tree { rows, line: fc.color().clone() }), Margins::new(2.0, 2.0, 2.0, 2.0))
}

impl TextBlock for Tree {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        self.rows.iter().fold(Dimension::default(), |d, (level, b)| {
            let c = b.calculate_dimension(sb);
            Dimension::new(d.width.max((*level as f64 + 1.0) * STEP + 2.0 + c.width), d.height + c.height)
        })
    }

    fn draw(&self, ug: &UGraphic) {
        let sb = ug.string_bounder();
        let lines = ug.apply_color(self.line.clone());
        let mut y = 0.0;
        let mut seen: Vec<(usize, f64)> = Vec::new();
        for (level, b) in &self.rows {
            let x = *level as f64 * STEP;
            b.draw(&ug.apply_translate(UTranslate::new(x + STEP + 2.0, y)));
            let height = b.calculate_dimension(sb).height;
            let at = y + height / 2.0;
            lines.apply_translate(UTranslate::new(x + STEP - 1.0, at - 1.0)).draw(URectangle::build(2.0, 2.0));
            lines.apply_translate(UTranslate::new(x, at)).draw(ULine::hline(STEP));
            let from = seen.iter().rev().find(|(l, _)| l == level || l + 1 == *level).map_or(0.0, |s| s.1);
            lines.apply_translate(UTranslate::new(x, from)).draw(ULine::vline(at - from));
            seen.push((*level, at));
            y += height;
        }
    }
}

/// Lines between `<code>` and `</code>`: as they are, in the font of code.
pub fn code(lines: &[String], fc: &FontConfiguration, skin: &SkinSimple) -> Rc<dyn TextBlock> {
    let fc = fc.change_family(&skin.monospaced_family);
    let sheet = create_sheet(lines, &fc, HorizontalAlignment::Left, skin, CreoleMode::NoCreole);
    Rc::new(SheetBlock::new(sheet, LineBreakStrategy::NONE, Margins::default(), 0.0, 0.0))
}

/// An icon of Open Iconic, such as `<&heart>`.
#[derive(Debug)]
pub struct Icon {
    path: &'static str,
    factor: f64,
    color: HColor,
}

/// The icon that `rest` begins with, and how many bytes of it.
pub fn icon(rest: &str, fc: &FontConfiguration) -> Option<(Icon, usize)> {
    static ICONS: LazyLock<HashMap<&'static str, &'static str>> =
        LazyLock::new(|| include_str!("openiconic.txt").lines().filter_map(|l| l.split_once('\t')).collect());
    let c = ICON.captures(rest)?;
    let path = ICONS.get(&c[2])?;
    let more = c.get(3).map_or("", |m| m.as_str());
    let scale = SCALE.captures(more).and_then(|m| m[1].parse().ok()).unwrap_or(1.0);
    let color = c.get(1).map(|m| m.as_str().to_string()).or_else(|| COLOR.captures(more).map(|m| m[1].to_string()));
    let icon = Icon {
        path,
        factor: scale * f64::from(fc.font().size) / 12.0,
        color: color.map_or_else(|| fc.color().clone(), |c| HColor::parse_or_white(&c)),
    };
    Some((icon, c[0].len()))
}

impl Icon {
    pub fn dimension(&self) -> Dimension {
        Dimension::new(8.0 * self.factor + 2.0, 8.0 * self.factor)
    }

    pub fn starting_altitude(&self) -> f64 {
        -3.0 * self.factor
    }

    pub fn draw(&self, ug: &UGraphic) {
        let (size, color) = ((8.0 * self.factor).ceil(), self.color.to_svg());
        let body = format!("<g fill=\"{color}\" transform=\"scale({:.4})\">{}</g></svg>", self.factor, self.path);
        ug.apply_translate(UTranslate::dx(1.0)).draw(UShape::ImageSvg(size, size, body.into()));
    }
}
