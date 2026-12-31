use blitz_traits::node_id::NodeId;
use markup5ever::local_name;
use parley::{FloatedBox, FontContext, InlineBox, LayoutContext, WhiteSpaceCollapse};
use style::{
    computed_values::position::T as PositionProperty,
    values::{
        computed::{Display, Float},
        specified::box_::{DisplayInside, DisplayOutside},
    },
};
use stylo_taffy::CopyStyleGetters;

use crate::{
    NodeData,
    layout::list::BULLET_FONT_FAMILY,
    layout::replaced::is_inline_box_element,
    node::{
        InlineLayoutBox, InlineLayoutBoxKind, ListItemLayout, ListItemLayoutPosition, Marker,
        TextBrush, TextLayout,
    },
    text::parley::{Edges, stylo_to_parley},
};
use parley_web::{CaseTransform, InlineBuilder, InlineBuilderScratch};

type Builder<'a> = InlineBuilder<'a, TextBrush>;

pub(crate) fn build_inline_layout_into(
    nodes: &crate::NodeTree,
    layout_ctx: &mut LayoutContext<TextBrush>,
    font_ctx: &mut FontContext,
    inline_scratch: &mut InlineBuilderScratch,
    text_layout: &mut TextLayout,
    scale: f32,
    inline_context_root_node_id: NodeId,
) {
    // Get the inline context's root node's text styles
    let root_node = &nodes[inline_context_root_node_id];
    let root_node_style = root_node.primary_styles().or_else(|| {
        root_node
            .parent
            .and_then(|parent_id| nodes[parent_id].primary_styles())
    });

    let parley_style = root_node_style
        .as_ref()
        .map(|s| stylo_to_parley::style(inline_context_root_node_id, s))
        .unwrap_or_else(|| parley::TextStyle {
            white_space_collapse: WhiteSpaceCollapse::Collapse,
            ..Default::default()
        });

    let text_transform = root_node_style
        .as_deref()
        .map(|s| stylo_to_parley::case_transform(s))
        .unwrap_or(CaseTransform::NONE);

    let runs = layout_ctx.style_run_builder(font_ctx, scale, true);
    let mut builder = InlineBuilder::new(
        runs,
        inline_scratch,
        parley_style,
        text_transform,
        std::mem::take(&mut text_layout.text),
    );
    if let Some(style) = root_node_style.as_deref() {
        builder.set_base_direction(stylo_to_parley::base_direction(
            style.clone_direction(),
            style.clone_unicode_bidi(),
        ));
    }

    // Render position-inside list items
    if let Some(ListItemLayout {
        marker,
        position: ListItemLayoutPosition::Inside,
        ..
    }) = root_node
        .element_data()
        .and_then(|el| el.list_item_data.as_deref())
    {
        let marker_id = inline_context_root_node_id.as_u64();
        match marker {
            // Bullet glyphs live in the bundled bullet font. The position-outside
            // path already asks for it; without the same span here a marker like
            // disclosure-closed (U+25B8) falls back to the element's own font and
            // renders as a missing glyph.
            // Euklid Editor: the triangle of `<summary>` as large as Chromium has it, without a say in the height of the line.
            Marker::Char(sign @ ('\u{25b8}' | '\u{25be}')) => {
                let size = root_node.primary_styles().map_or(16.0, |s| s.clone_font().font_size.used_size().px());
                builder.push_modified_span(
                    [
                        parley::StyleProperty::FontFamily(BULLET_FONT_FAMILY.into()),
                        parley::StyleProperty::FontSize(size * 1.7),
                        parley::StyleProperty::LineHeight(parley::LineHeight::Absolute(0.0)),
                    ],
                    CaseTransform::NONE,
                );
                builder.push_generated_text(marker_id, &sign.to_string());
                builder.pop_span();
            }
            Marker::Char(char) => {
                builder.push_modified_span(
                    [parley::StyleProperty::FontFamily(BULLET_FONT_FAMILY.into())],
                    CaseTransform::NONE,
                );
                builder.push_generated_text(marker_id, &format!("{char} "));
                builder.pop_span();
            }
            Marker::String(str) => builder.push_generated_text(marker_id, str),
        }
    };
    // The marker is a separate box, so words in the content don't continue from it.
    builder.push_word_boundary();
    let boxes = &mut text_layout.boxes;
    boxes.clear();

    let edges = &mut Edges::default();
    build_inline_children(&mut builder, boxes, nodes, root_node, edges, root_node.id);

    let (text, offset_map) = builder.build_into(&mut text_layout.layout);
    text_layout.text = text;
    text_layout.offset_map = offset_map;
    return;

    fn build_inline_children(
        builder: &mut Builder,
        boxes: &mut Vec<InlineLayoutBox>,
        nodes: &crate::NodeTree,
        node: &crate::Node,
        edges: &mut Edges,
        root: NodeId,
    ) {
        if let Some(before_id) = node.before() {
            build_inline_layout_recursive(builder, boxes, nodes, before_id, edges, root);
        }
        for &child_id in node.children.iter() {
            build_inline_layout_recursive(builder, boxes, nodes, child_id, edges, root);
        }
        if let Some(after_id) = node.after() {
            build_inline_layout_recursive(builder, boxes, nodes, after_id, edges, root);
        }
    }

    fn build_inline_layout_recursive(
        builder: &mut Builder,
        boxes: &mut Vec<InlineLayoutBox>,
        nodes: &crate::NodeTree,
        node_id: NodeId,
        edges: &mut Edges,
        root: NodeId,
    ) {
        let node = &nodes[node_id];

        let style = node.primary_styles();
        let style = style.as_ref();

        let text_transform = style
            .map(|s| stylo_to_parley::case_transform(s))
            .unwrap_or(CaseTransform::NONE);

        match &node.data {
            NodeData::Element(element_data) | NodeData::AnonymousBlock(element_data) => {
                // if the input type is hidden, hide it
                if *element_data.name.local == *"input" {
                    if let Some("hidden") = element_data.attr(local_name!("type")) {
                        return;
                    }
                }

                let display = node.display_style().unwrap_or(Display::inline());
                let tag_name = &element_data.name.local;
                match (display.outside(), display.inside()) {
                    (DisplayOutside::None, DisplayInside::None) => {}
                    (DisplayOutside::None, DisplayInside::Contents) => {
                        let properties = style.map(|s| {
                            [
                                parley::StyleProperty::WhiteSpaceCollapse(
                                    stylo_to_parley::white_space_collapse(
                                        s.clone_white_space_collapse(),
                                    ),
                                ),
                                parley::StyleProperty::TextWrapMode(
                                    stylo_to_parley::text_wrap_mode(s.clone_text_wrap_mode()),
                                ),
                                parley::StyleProperty::CollapsedSpace(
                                    stylo_to_parley::collapsed_space(s.clone_text_transform()),
                                ),
                            ]
                        });
                        builder
                            .push_modified_span(properties.into_iter().flatten(), text_transform);
                        build_inline_children(builder, boxes, nodes, node, edges, root);
                        builder.pop_span();
                    }
                    (DisplayOutside::Inline, DisplayInside::Flow)
                        if !is_inline_box_element(tag_name) =>
                    {
                        if *tag_name == local_name!("wbr") {
                            // Euklid Editor: a line may break here.
                            builder.push_generated_text(node_id.as_u64(), "\u{200b}");
                        } else if *tag_name == local_name!("br") {
                            // TODO: update span id for br spans
                            edges.content(builder);
                            builder.push_line_break(node_id.as_u64());
                        } else if style.is_some_and(|s| Edges::needed(s).is_some())
                            || node.before().is_some()
                            || !node.children.is_empty()
                            || node.after().is_some()
                        {
                            let beside = style.and_then(|s| Edges::needed(s));
                            let around = node.parent.unwrap_or(root);
                            if let Some(e) = &beside {
                                edges.open(around, node_id, e);
                            }
                            let style = style
                                .map(|s| stylo_to_parley::style(node.id, s))
                                .unwrap_or_else(|| parley::TextStyle {
                                    white_space_collapse: WhiteSpaceCollapse::Collapse,
                                    ..Default::default()
                                });
                            builder.push_span(style, text_transform);
                            build_inline_children(builder, boxes, nodes, node, edges, root);
                            if let Some(e) = &beside {
                                edges.close(builder, around, node_id, e);
                            }
                            builder.pop_span();
                        }
                    }
                    (_, _) => {
                        edges.content(builder);
                        let id = node_id.as_u64();
                        let position = style
                            .map(|s| s.clone_position())
                            .unwrap_or(PositionProperty::Static);
                        let float = style.map(|s| s.clone_float()).unwrap_or(Float::None);
                        let (kind, text_index) = if position.is_absolutely_positioned() {
                            (
                                InlineLayoutBoxKind::Absolute,
                                builder.push_out_of_flow_box(id),
                            )
                        } else if cfg!(feature = "floats") && float.is_floating() {
                            let floated_box = FloatedBox { id, index: 0 };
                            (
                                InlineLayoutBoxKind::Floated,
                                builder.push_floated_box(id, floated_box),
                            )
                        } else {
                            let inline_box = InlineBox {
                                id,
                                index: 0,
                                width: 0.0,
                                height: 0.0,
                                baseline: None,
                                vertical_align: style
                                    .map(|s| stylo_to_parley::vertical_align(s))
                                    .unwrap_or_default(),
                            };
                            (
                                InlineLayoutBoxKind::Inline,
                                builder.push_inline_box(id, inline_box),
                            )
                        };
                        boxes.push(InlineLayoutBox {
                            node_id,
                            text_index,
                            kind,
                        });
                    }
                };
            }
            NodeData::Text(data) => {
                let keeps = node.parent.and_then(|p| nodes[p].primary_styles()).is_some_and(|s| {
                    stylo_to_parley::white_space_collapse(s.clone_white_space_collapse()) != WhiteSpaceCollapse::Collapse
                });
                if keeps {
                    edges.content(builder);
                    if data.content.contains('\t') {
                        // Euklid Editor: a tab goes to the next eighth column, or as `tab-size` says.
                        let every = node.parent.and_then(|p| nodes[p].primary_styles()).map_or(8, |s| match s.slow_clone_tab_size() {
                            style::values::generics::length::GenericLengthOrNumber::Number(n) => n.0.round() as usize,
                            style::values::generics::length::GenericLengthOrNumber::Length(l) => {
                                (l.0.px() / (s.get_font().slow_clone_font_size().computed_size().px() * 0.6).max(1.0)).round() as usize
                            }
                        });
                        let every = every.min(64);
                        let mut column = builder.text().rsplit('\n').next().map_or(0, |l| l.chars().count());
                        let mut text = String::with_capacity(data.content.len() + 32);
                        for c in data.content.chars() {
                            match c {
                                '\t' => {
                                    let wide = if every == 0 { 0 } else { every - column % every };
                                    text.extend(std::iter::repeat_n(' ', wide));
                                    column += wide;
                                }
                                '\n' => {
                                    text.push(c);
                                    column = 0;
                                }
                                _ => {
                                    text.push(c);
                                    column += 1;
                                }
                            }
                        }
                        builder.push_text(node_id.as_u64(), &text);
                    } else {
                        builder.push_text(node_id.as_u64(), &data.content);
                    }
                } else {
                    edges.text(builder, node_id, &data.content, Edges::ends(nodes, node_id, root));
                }
            }
            NodeData::Comment { .. } => {
                // node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            }
            NodeData::Document(_) => unreachable!(),
        }
    }
}
