//! Text body split by `--`, `==`, `..`, `__` separators (`BodyEnhanced2`, `BodyEnhancedAbstract`,
//! `TextBlockLineBefore`).

use super::display::{Display, DisplayLine};
use super::{LineBreakStrategy, SkinSimple};
use crate::klimt::drawing::ugraphic::UGraphic;
use crate::klimt::font::config::FontConfiguration;
use crate::klimt::font::{Dimension, StringBounder};
use crate::klimt::geom::HorizontalAlignment;
use crate::klimt::shape::{with_margin, MinWidthBlock, TextBlock, UHorizontalLine, VerticalBlock};
use crate::style::Margins;
use std::cell::RefCell;
use std::rc::Rc;

/// Whether a line separates two parts of a body (`isBlockSeparator`).
pub fn is_block_separator(s: &str) -> bool {
    (s.starts_with("--") && s.ends_with("--"))
        || (s.starts_with("==") && s.ends_with("=="))
        || (s.starts_with("..") && s.ends_with("..") && s != "...")
        || (s.starts_with("__") && s.ends_with("__"))
}

/// A block preceded by a separator line, possibly titled (`TextBlockLineBefore`).
pub struct LineBefore {
    pub block: Rc<dyn TextBlock>,
    pub separator: char,
    pub title: Option<Rc<dyn TextBlock>>,
    pub default_thickness: f64,
}

impl TextBlock for LineBefore {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        let dim = self.block.calculate_dimension(sb);
        match &self.title {
            Some(t) => {
                let d = t.calculate_dimension(sb);
                dim.at_least(d.width + 8.0, d.height)
            }
            None => dim,
        }
    }

    fn draw(&self, ug: &UGraphic) {
        let line = |title: Option<Rc<dyn TextBlock>>| UHorizontalLine {
            skip_at_start: 1.0,
            skip_at_end: 1.0,
            title,
            style: self.separator,
            default_thickness: self.default_thickness,
        };
        if self.title.is_none() {
            ug.draw(line(None));
        }
        self.block.draw(ug);
        if self.title.is_some() {
            ug.draw(line(self.title.clone()));
        }
    }

    fn inner_position(
        &self,
        member: &str,
        sb: &dyn StringBounder,
    ) -> Option<crate::klimt::shape::InnerRect> {
        self.block.inner_position(member, sb)
    }
}

fn decorate(
    block: Rc<dyn TextBlock>,
    separator: char,
    title: Option<Rc<dyn TextBlock>>,
    margin_x: f64,
    default_thickness: f64,
    sb: &dyn StringBounder,
) -> Rc<dyn TextBlock> {
    if separator == '\0' {
        return if margin_x == 0.0 {
            block
        } else {
            with_margin(block, Margins::new(0.0, margin_x, 0.0, margin_x))
        };
    }
    let Some(title) = title else {
        return Rc::new(LineBefore {
            block: with_margin(block, Margins::new(4.0, margin_x, 4.0, margin_x)),
            separator,
            title: None,
            default_thickness,
        });
    };
    let dim = title.calculate_dimension(sb);
    let raw: Rc<dyn TextBlock> = Rc::new(LineBefore {
        block: with_margin(block, Margins::new(dim.height / 2.0, 6.0, 4.0, margin_x)),
        separator,
        title: Some(title),
        default_thickness,
    });
    with_margin(raw, Margins::new(dim.height / 2.0, 0.0, 0.0, 0.0))
}

type Part = Box<dyn Fn(&[String]) -> Rc<dyn TextBlock>>;

/// Euklid Editor: the body of a class, an object or a use case, with separators, tables and trees
/// between its lines (`BodyEnhanced1`).
pub struct MemberBody {
    pub lines: Vec<String>,
    /// Whether a line stands above the first part.
    pub line_first: bool,
    pub align: HorizontalAlignment,
    /// Makes the block of common lines.
    pub members: Part,
    /// Makes the block of a table or a tree, and of a separator's title.
    pub rich: Part,
    pub min_width: f64,
    pub default_thickness: f64,
}

impl MemberBody {
    pub fn is_needed(lines: &[String]) -> bool {
        lines.iter().any(|l| is_block_separator(l) || Self::is_rich(l))
    }

    fn is_rich(l: &str) -> bool {
        let l = l.trim();
        super::rich::is_tree_line(l) || super::rich::is_table_line(l)
    }

    fn area(&self, sb: &dyn StringBounder) -> Rc<dyn TextBlock> {
        let mut blocks: Vec<Rc<dyn TextBlock>> = Vec::new();
        let mut separator = if self.line_first { '_' } else { '\0' };
        let mut title: Option<Rc<dyn TextBlock>> = None;
        let mut part: Vec<String> = Vec::new();
        let close = |part: &mut Vec<String>, separator: char, title: Option<Rc<dyn TextBlock>>| {
            let block = (self.members)(&std::mem::take(part));
            decorate(block, separator, title, 6.0, self.default_thickness, sb)
        };
        let mut lines = self.lines.iter().peekable();
        while let Some(l) = lines.next() {
            if is_block_separator(l) {
                blocks.push(close(&mut part, separator, title.take()));
                separator = l.chars().next().unwrap_or('\0');
                let chars: Vec<char> = l.chars().collect();
                if chars.len() > 4 {
                    let inner: String = chars[2..chars.len() - 2].iter().collect();
                    title = Some((self.rich)(&super::with_newlines(inner.trim())));
                }
            } else if Self::is_rich(l) {
                blocks.push(close(&mut part, separator, title.take()));
                separator = '\0';
                let is_table = super::rich::is_table_line(l.trim());
                let indent = &l[..l.len() - l.trim_start().len()];
                let mut all = vec![l.trim_start().to_string()];
                while let Some(next) = lines.next_if(|n| Self::is_rich(n)) {
                    all.push(next.strip_prefix(indent).unwrap_or(next).to_string());
                }
                let block = (self.rich)(&all);
                let margins = if is_table { Margins::new(0.0, 10.0, 5.0, 10.0) } else { Margins::default() };
                blocks.push(with_margin(block, margins));
            } else {
                part.push(l.clone());
            }
        }
        blocks.push(close(&mut part, separator, title));
        let mut area: Rc<dyn TextBlock> = if blocks.len() == 1 {
            blocks.remove(0)
        } else {
            Rc::new(VerticalBlock { blocks, alignment: self.align })
        };
        if self.min_width > 0.0 {
            area = Rc::new(MinWidthBlock { inner: area, min_width: self.min_width, alignment: self.align });
        }
        area
    }
}

impl TextBlock for MemberBody {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        self.area(sb).calculate_dimension(sb)
    }

    fn draw(&self, ug: &UGraphic) {
        self.area(ug.string_bounder()).draw(ug);
    }

    fn inner_position(&self, member: &str, sb: &dyn StringBounder) -> Option<crate::klimt::shape::InnerRect> {
        self.area(sb).inner_position(member, sb)
    }
}

/// Body of a note or a class compartment made of several parts (`BodyEnhanced2`).
pub struct BodyEnhanced {
    raw: Display,
    skin: SkinSimple,
    align: HorizontalAlignment,
    title_config: FontConfiguration,
    line_break: LineBreakStrategy,
    min_width: f64,
    default_thickness: f64,
    area: RefCell<Option<Rc<dyn TextBlock>>>,
}

impl BodyEnhanced {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        raw: Display,
        skin: SkinSimple,
        align: HorizontalAlignment,
        title_config: FontConfiguration,
        line_break: LineBreakStrategy,
        min_width: f64,
        default_thickness: f64,
    ) -> Self {
        Self {
            raw,
            skin,
            align,
            title_config,
            line_break,
            min_width,
            default_thickness,
            area: RefCell::new(None),
        }
    }

    fn title(&self, s: &str) -> Option<Rc<dyn TextBlock>> {
        if s.chars().count() <= 4 {
            return None;
        }
        let chars: Vec<char> = s.chars().collect();
        let inner: String = chars[2..chars.len() - 2].iter().collect();
        Some(
            Display::with_newlines(Some(inner.trim())).create_simple_block(
                &self.title_config,
                HorizontalAlignment::Left,
                &self.skin,
            ),
        )
    }

    fn text_block(&self, display: &Display) -> Rc<dyn TextBlock> {
        display.create_block(
            &self.title_config,
            self.align,
            &self.skin,
            &self.line_break,
            display.creole_mode(),
            None,
            None,
            0.0,
            0.0,
        )
    }

    fn area(&self, sb: &dyn StringBounder) -> Rc<dyn TextBlock> {
        if let Some(a) = self.area.borrow().as_ref() {
            return a.clone();
        }
        let mut blocks: Vec<Rc<dyn TextBlock>> = Vec::new();
        let mut separator = '\0';
        let mut title: Option<Rc<dyn TextBlock>> = None;
        let mut start = 0;
        for (i, line) in self.raw.lines().iter().enumerate() {
            let DisplayLine::Text(s) = line else { continue };
            if is_block_separator(s) {
                let part = self.raw.sub_list(start, i);
                blocks.push(decorate(self.text_block(&part), separator, title.take(), 0.0, self.default_thickness, sb));
                separator = s.chars().next().unwrap_or('\0');
                title = self.title(s);
                start = i + 1;
            }
        }
        let part = self.raw.sub_list(start, self.raw.size());
        blocks.push(decorate(self.text_block(&part), separator, title, 0.0, self.default_thickness, sb));
        let mut area: Rc<dyn TextBlock> = if blocks.len() == 1 {
            blocks.remove(0)
        } else {
            Rc::new(VerticalBlock {
                blocks,
                alignment: self.align,
            })
        };
        if self.min_width > 0.0 {
            area = Rc::new(MinWidthBlock {
                inner: area,
                min_width: self.min_width,
                alignment: self.align,
            });
        }
        *self.area.borrow_mut() = Some(area.clone());
        area
    }
}

impl TextBlock for BodyEnhanced {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        self.area(sb).calculate_dimension(sb)
    }

    fn draw(&self, ug: &UGraphic) {
        self.area(ug.string_bounder()).draw(ug);
    }
}
