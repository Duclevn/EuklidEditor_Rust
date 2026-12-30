//! The Parley text backend.

pub(crate) mod document;
pub(crate) mod inline;
pub(crate) mod stylo_to_parley;

use blitz_traits::node_id::NodeId;

pub use inline::{INLINE_BOX_CHAR, TextLayout, TextOffsetMap};
pub(crate) use inline::{InlineLayoutBox, InlineLayoutBoxKind};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
/// Parley Brush type for Blitz which contains the Blitz node id
pub struct TextBrush {
    /// The node id for the span
    pub id: NodeId,
    /// Euklid Editor: what the span stands for: 0 text, 1 the left border and padding of an
    /// inline element, 2 the right ones, 3 a margin.
    pub edge: u8,
    /// Euklid Editor: asked for with a weight of 600 or more.
    pub bold: bool,
}

impl TextBrush {
    pub(crate) fn from_id(id: NodeId) -> Self {
        Self { id, edge: 0, bold: false }
    }
}

/// Euklid Editor: the space an inline element takes beside and around its text, in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InlineEdges {
    pub border: taffy::Rect<f32>,
    pub padding: taffy::Rect<f32>,
    /// Left and right.
    pub margin: (f32, f32),
}

impl InlineEdges {
    /// Percentages count as nothing.
    pub fn of(style: &style::properties::ComputedValues) -> Self {
        use style::values::computed::CSSPixelLength;
        use style::values::generics::length::GenericMargin;
        let none = CSSPixelLength::new(0.0);
        let border = style.get_border();
        let side = |width: app_units::Au, line: style::values::specified::BorderStyle| {
            if line.none_or_hidden() { 0.0 } else { width.to_f32_px() }
        };
        let padding = style.get_padding();
        let margin = style.get_margin();
        let gap = |m: &style::values::computed::Margin| match m {
            GenericMargin::LengthPercentage(l) => l.resolve(none).px(),
            _ => 0.0,
        };
        Self {
            border: taffy::Rect {
                left: side(border.border_left_width.0, border.border_left_style),
                right: side(border.border_right_width.0, border.border_right_style),
                top: side(border.border_top_width.0, border.border_top_style),
                bottom: side(border.border_bottom_width.0, border.border_bottom_style),
            },
            padding: taffy::Rect {
                left: padding.padding_left.0.resolve(none).px(),
                right: padding.padding_right.0.resolve(none).px(),
                top: padding.padding_top.0.resolve(none).px(),
                bottom: padding.padding_bottom.0.resolve(none).px(),
            },
            margin: (gap(&margin.margin_left), gap(&margin.margin_right)),
        }
    }
    pub fn left(&self) -> f32 {
        self.border.left + self.padding.left
    }
    pub fn right(&self) -> f32 {
        self.border.right + self.padding.right
    }
    fn beside(&self) -> bool {
        self.left() != 0.0 || self.right() != 0.0 || self.margin != (0.0, 0.0)
    }
}

/// Euklid Editor: the edges of inline elements on their way into the text. A left edge waits for the first thing that
/// is not white space, and white space at the end of an element goes behind its right edge, as a browser collapses it.
#[derive(Default)]
pub(crate) struct Edges {
    waiting: Vec<(NodeId, u8, f32)>,
    space: bool,
}

impl Edges {
    fn put(builder: &mut parley_web::InlineBuilder<'_, TextBrush>, (id, edge, width): (NodeId, u8, f32)) {
        if width == 0.0 {
            return;
        }
        builder.push_modified_span(
            [
                parley::StyleProperty::Brush(TextBrush { id, edge, bold: false }),
                parley::StyleProperty::LetterSpacing(width),
                parley::StyleProperty::FontSize(0.01),
            ],
            parley_web::CaseTransform::NONE,
        );
        // A line breaks neither before nor behind this space, but it may at a space beside it.
        builder.push_generated_text(id.as_u64(), "\u{a0}");
        builder.pop_span();
    }
    pub(crate) fn open(&mut self, parent: NodeId, id: NodeId, e: &InlineEdges) {
        self.waiting.push((parent, 4, e.margin.0));
        self.waiting.push((id, 1, e.left()));
    }
    pub(crate) fn close(&mut self, builder: &mut parley_web::InlineBuilder<'_, TextBrush>, parent: NodeId, id: NodeId, e: &InlineEdges) {
        if self.waiting.iter().any(|w| w.0 == id) {
            self.content(builder);
        }
        Self::put(builder, (id, 2, e.right()));
        Self::put(builder, (parent, 3, e.margin.1));
    }
    /// Something other than text comes.
    pub(crate) fn content(&mut self, builder: &mut parley_web::InlineBuilder<'_, TextBrush>) {
        if std::mem::take(&mut self.space) {
            builder.push_text(0, " ");
        }
        for w in std::mem::take(&mut self.waiting) {
            Self::put(builder, w);
        }
    }
    pub(crate) fn text(&mut self, builder: &mut parley_web::InlineBuilder<'_, TextBrush>, node: NodeId, text: &str, last: bool) {
        if std::mem::take(&mut self.space) {
            builder.push_text(node.as_u64(), " ");
        }
        if self.waiting.is_empty() && !last {
            return builder.push_text(node.as_u64(), text);
        }
        let blank = |c: char| c.is_ascii_whitespace();
        let first = text.len() - text.trim_start_matches(blank).len();
        if first > 0 {
            builder.push_text(node.as_u64(), &text[..first]);
        }
        let mut rest = &text[first..];
        if rest.is_empty() {
            return;
        }
        self.content(builder);
        if last {
            let shown = rest.trim_end_matches(blank);
            self.space = shown.len() < rest.len();
            rest = shown;
        }
        builder.push_text(node.as_u64(), rest);
    }
    /// Whether nothing comes behind a text in an element with an edge there.
    pub(crate) fn ends(nodes: &crate::NodeTree, node: NodeId, root: NodeId) -> bool {
        let mut at = node;
        while let Some(parent) = nodes[at].parent.filter(|p| *p != root) {
            let p = &nodes[parent];
            if p.children.last() != Some(&at) || p.after().is_some() {
                return false;
            }
            if p.primary_styles().is_some_and(|s| InlineEdges::of(&s).right() != 0.0) {
                return true;
            }
            at = parent;
        }
        false
    }
    pub(crate) fn needed(style: &style::properties::ComputedValues) -> Option<InlineEdges> {
        Some(InlineEdges::of(style)).filter(InlineEdges::beside)
    }
}
