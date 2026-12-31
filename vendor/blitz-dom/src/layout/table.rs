use blitz_traits::node_id::NodeId;
use std::{range, sync::Arc};
use style::logical_geometry::WritingMode;
use style::properties::ComputedValues;
use stylo_taffy::CopyStyleGetters;

use atomic_refcell::AtomicRefCell;
use markup5ever::local_name;
use style::color::AbsoluteColor;
use style::typed_om::NumericBaseType;
use style::values::computed::calc::CalcPercentageLeaf;
use style::values::computed::length_percentage::{
    CalcLengthPercentage, CalcNode, ComputedLeaf, Unpacked as UnpackedLengthPercentage,
};
use style::values::computed::{Length, LengthPercentage};
use style::values::generics::Optional;
use style::values::specified::box_::{DisplayInside, DisplayOutside};
use style::{
    Atom, computed_values::border_collapse::T as BorderCollapse,
    computed_values::table_layout::T as TableLayout, values::computed::BorderStyle,
};
use style_traits::values::specified::AllowedNumericType;
use taffy::{
    CalcHandle, DetailedGridInfo, LayoutPartialTree as _, ResolveOrZero, TrackSizingFunction,
    style_helpers,
};
use taffy::CoreStyle as _;

use crate::BaseDocument;
use crate::layout::LayoutPassState;

use super::damage::{CONSTRUCT_BOX, CONSTRUCT_DESCENDENT, CONSTRUCT_FC};
use super::resolve_calc_value;
use super::table_columns::{self, Need, Wish};

pub struct TableTreeWrapper<'a, 'doc> {
    pub(crate) doc: &'a mut LayoutPassState<'doc>,
    pub(crate) ctx: Arc<TableContext>,
    /// Euklid Editor: the style with the columns as wide as `set_columns` found them.
    pub(crate) set: Option<taffy::Style<Atom>>,
}

// Deliberately not `Clone`: `style` may hold raw pointers into `calc_values`.
#[derive(Debug)]
pub struct TableContext {
    pub style: taffy::Style<Atom>,
    pub cells: Vec<TableCell>,
    /// Absolutely positioned descendants of the table's row groups and rows (and of the
    /// table itself). They take no part in the table grid.
    pub oof_children: Vec<(NodeId, taffy::Position)>,
    pub rows: Vec<TableRow>,
    pub columns: Vec<TableColumn>,
    pub computed_grid_info: AtomicRefCell<Option<DetailedGridInfo<Atom>>>,
    /// Euklid Editor: the lines of a table whose borders collapse, each as the strongest border along it sets it.
    pub lines: Option<TableLines>,
    /// Euklid Editor: how many of the rows are captions, above the table and below it.
    pub captions: (usize, usize),
    /// Euklid Editor: what the `<col>` elements ask for; nothing for a table whose layout is fixed.
    wishes: Option<Vec<Wish>>,
    pub border_collapse: BorderCollapse,
    /// Backing storage for `calc()` track sizes synthesised by the table layout code.
    /// Taffy stores calc values as raw pointers, so these must outlive the `style`.
    #[allow(dead_code)]
    calc_values: Vec<LengthPercentage>,
}

// #[derive(Debug, Clone, Eq, PartialEq)]
// pub enum TableItemKind {
//     Row,
//     Cell,
// }

#[derive(Debug, Clone)]
pub struct TableCell {
    // kind: TableItemKind,
    pub node_id: NodeId,
    /// Index (into `TableContext::rows`) of the row the cell originates in
    pub row: u16,
    /// Index of the column the cell originates in
    pub column: u16,
    /// How many rows and columns it takes
    pub span: (u16, u16),
    pub caption: bool,
    /// The width it asks for, and its own limits.
    wish: Wish,
    limits: (f32, f32),
    style: taffy::Style<Atom>,
}

/// Tracks the current column position while walking the table's cells, so that
/// cells are assigned the same columns Taffy's dense auto-placement will give them
/// (skipping columns still occupied by rowspan cells from earlier rows).
#[derive(Debug, Default)]
struct ColumnCursor {
    /// The column the next cell in the current row will be placed in
    col: u16,
    /// The total number of columns seen so far
    num_columns: u16,
    /// For each column, the number of further rows it is occupied by a rowspan cell
    rowspans: Vec<u16>,
}

impl ColumnCursor {
    fn start_row(&mut self) {
        self.col = 0;
        for remaining in self.rowspans.iter_mut() {
            *remaining = remaining.saturating_sub(1);
        }
    }

    /// Advance past occupied columns, returning the column of the next cell
    fn next_free(&mut self) -> u16 {
        while self.rowspans.get(self.col as usize).is_some_and(|r| *r > 0) {
            self.col += 1;
        }
        self.col
    }

    fn place(&mut self, colspan: u16, rowspan: u16) {
        let end = self.col + colspan;
        if self.rowspans.len() < end as usize {
            self.rowspans.resize(end as usize, 0);
        }
        for remaining in &mut self.rowspans[self.col as usize..end as usize] {
            *remaining = rowspan - 1;
        }
        self.col = end;
        self.num_columns = self.num_columns.max(end);
    }
}

#[derive(Debug, Clone)]
pub struct TableColumn {
    pub node_id: NodeId,
    /// The column group (if any) that contains the column
    pub group: Option<NodeId>,
}

#[derive(Debug, Clone)]
pub struct TableRow {
    // kind: TableItemKind,
    pub node_id: NodeId,
    /// The row group (if any) that contains the row
    pub group: Option<NodeId>,
    /// The row's specified `height`, if it is a length
    pub height: Option<f32>,
    /// Whether the row or any cell originating in it (and spanning only this row) has a
    /// specified length `height`. Such rows do not receive excess table height when there
    /// are unconstrained rows to receive it instead.
    pub is_constrained: bool,
}

/// The used width of one border side: border widths are not adjusted for
/// border-style in computed styles, so a border with `none`/`hidden` style
/// must be treated as zero-width.
/// The writing mode the table's grid runs in (the table's own)
#[cfg_attr(not(feature = "writing-mode"), allow(unused_variables))]
fn table_wm(doc: &BaseDocument, table_root_node_id: NodeId) -> WritingMode {
    #[cfg(feature = "writing-mode")]
    {
        if doc.try_root_element().map(|root| root.id) == Some(table_root_node_id) {
            doc.root_layout_wm(table_root_node_id)
        } else {
            doc.nodes[table_root_node_id].writing_mode()
        }
    }
    #[cfg(not(feature = "writing-mode"))]
    {
        WritingMode::empty()
    }
}

/// Convert a table part's style into the table's writing mode
fn table_taffy_style(style: &ComputedValues, table_wm: WritingMode) -> taffy::Style<Atom> {
    stylo_taffy::to_taffy_style_in(style, table_wm)
}

fn side_width(width: app_units::Au, style: BorderStyle) -> f32 {
    if style.none_or_hidden() {
        0.0
    } else {
        width.to_f32_px()
    }
}

/// Build a `calc(<percent> + <length>)` track sizing function. The calc value is
/// boxed and stored in `calc_values` so that the raw pointer Taffy holds stays valid.
fn percent_plus_length(
    calc_values: &mut Vec<LengthPercentage>,
    percent: f32,
    length: f32,
) -> TrackSizingFunction {
    let node = CalcNode::Sum(
        vec![
            CalcNode::Leaf(ComputedLeaf::Percentage(CalcPercentageLeaf::new(
                percent,
                Optional::Some(NumericBaseType::Length),
            ))),
            CalcNode::Leaf(ComputedLeaf::Length(Length::new(length))),
        ]
        .into(),
    );
    let value = LengthPercentage::new_calc(node, AllowedNumericType::NonNegative);
    let dim = match value.unpack() {
        UnpackedLengthPercentage::Calc(calc) => {
            let ptr = calc as *const CalcLengthPercentage as *const ();
            // SAFETY: the pointer targets the heap allocation owned by `value`, which
            // is kept alive by `calc_values` for as long as the TableContext exists.
            unsafe {
                taffy::Dimension::from_raw(taffy::CompactLength::calc(CalcHandle::from_ptr(ptr)))
            }
        }
        UnpackedLengthPercentage::Length(len) => style_helpers::length(len.px()),
        UnpackedLengthPercentage::Percentage(p) => style_helpers::percent(p.0),
    };
    calc_values.push(value);
    dim.into()
}

pub(crate) fn build_table_context(
    doc: &mut BaseDocument,
    table_root_node_id: NodeId,
    boxes: &mut thin_vec::ThinVec<NodeId>,
) -> (TableContext, Vec<NodeId>) {
    let wrapped = super::construct::with_cells_for_the_rest(doc, table_root_node_id, false, boxes);
    let mut cells: Vec<TableCell> = Vec::new();
    let mut oof_children: Vec<(NodeId, taffy::Position)> = Vec::new();
    let mut rows: Vec<TableRow> = Vec::new();
    let mut row = 0u16;
    let mut cursor = ColumnCursor::default();

    let wm = table_wm(doc, table_root_node_id);
    let root_node = &mut doc.nodes[table_root_node_id];

    let own_children = std::mem::take(&mut root_node.children);
    let children = wrapped.unwrap_or_else(|| own_children.clone());

    let Some(stylo_styles) = root_node.primary_styles() else {
        panic!("Ignoring table because it has no styles");
    };

    let mut style = table_taffy_style(&stylo_styles, wm);
    style.item_is_table = true;
    // Use `dense` row-flow so that each cell scans the row from its
    // leftmost column for the first free track. Without `dense`,
    // `place_definite_secondary_axis_item` keeps a per-item secondary
    // cursor across rows, which means cells in later rows do not
    // backfill columns freed up by rowspan cells from earlier rows.
    style.grid_auto_flow = taffy::GridAutoFlow::RowDense;
    style.grid_auto_columns = Vec::new();
    style.grid_auto_rows = Vec::new();

    // The fixed table layout algorithm only applies when the table has a non-auto width
    let is_fixed = match stylo_styles.clone_table_layout() {
        TableLayout::Fixed => !style.size.width.is_auto(),
        TableLayout::Auto => false,
    };

    let border_collapse = stylo_styles.clone_border_collapse();
    let border_spacing = stylo_styles.clone_border_spacing().0;

    drop(stylo_styles);

    let mut columns: Vec<TableColumn> = Vec::new();
    let mut column_sizes: Vec<taffy::TrackSizingFunction> = Vec::new();
    for child_id in children.iter().copied() {
        collect_columns(doc, child_id, wm, &mut columns, &mut column_sizes);
    }
    let wishes = (!is_fixed).then(|| {
        let wish = |c: &TrackSizingFunction| {
            let raw = c.max.into_raw();
            match raw.tag() {
                taffy::CompactLength::LENGTH_TAG => Wish::Length(raw.value()),
                taffy::CompactLength::PERCENT_TAG => Wish::Percent(raw.value()),
                _ => Wish::None,
            }
        };
        column_sizes.iter().map(wish).collect::<Vec<_>>()
    });
    // Percentage widths set on first-row cells: (column index, percentage, padding + border)
    let mut percent_columns: Vec<(u16, f32, f32)> = Vec::new();
    let mut calc_values: Vec<LengthPercentage> = Vec::new();
    // Header row groups are laid out before other rows, and footer row groups after
    let row_group_order = |doc: &BaseDocument, child_id: NodeId| -> u8 {
        let display = doc.nodes[child_id]
            .primary_styles()
            .map(|s| s.clone_display());
        match display.map(|d| d.inside()) {
            Some(DisplayInside::TableHeaderGroup) => 0,
            Some(DisplayInside::TableFooterGroup) => 2,
            _ => 1,
        }
    };
    let is_caption = |doc: &BaseDocument, child_id: NodeId, below: bool| -> bool {
        doc.nodes[child_id].is_element() && doc.nodes[child_id].primary_styles().is_some_and(|s| {
            s.clone_display().outside() == DisplayOutside::TableCaption
                && !s.clone_position().is_absolutely_positioned()
                && (s.slow_clone_caption_side() == style::computed_values::caption_side::T::Bottom) == below
        })
    };
    let mut captions = (0, 0);
    for child_id in children.iter().copied() {
        if is_caption(doc, child_id, false) {
            place_caption(doc, child_id, wm, &mut row, &mut cells, &mut rows);
            captions.0 += 1;
        }
    }
    let first_line = row;
    for order in 0..3 {
        for child_id in children.iter().copied() {
            if row_group_order(doc, child_id) != order {
                continue;
            }
            if doc.nodes[child_id].is_element()
                && doc.nodes[child_id].display_style().is_some_and(|d| d.outside() == DisplayOutside::TableCaption)
            {
                continue;
            }
            collect_table_cells(
                doc,
                child_id,
                wm,
                is_fixed,
                border_collapse,
                &mut row,
                &mut cursor,
                &mut cells,
                &mut oof_children,
                &mut rows,
                &mut column_sizes,
                &mut percent_columns,
                boxes,
            );
        }
    }
    let last_line = row;
    for child_id in children.iter().copied() {
        if is_caption(doc, child_id, true) {
            place_caption(doc, child_id, wm, &mut row, &mut cells, &mut rows);
            captions.1 += 1;
        }
    }
    let remaining_column = if is_fixed {
        style_helpers::minmax(style_helpers::length(0.0), style_helpers::fr(1.0))
    } else {
        style_helpers::auto()
    };
    // Trailing `<col>` columns which contain no cells and have no definite width
    // (i.e. would be zero-width) are dropped, so they don't add border-spacing.
    while column_sizes.len() > cursor.num_columns as usize
        && column_sizes
            .last()
            .is_some_and(|c| c.min.into_raw().tag() == taffy::CompactLength::AUTO_TAG)
    {
        column_sizes.pop();
        columns.pop();
    }
    let num_columns = cursor.num_columns.max(column_sizes.len() as u16);
    column_sizes.resize(num_columns as usize, remaining_column);
    if is_fixed {
        // In the fixed table layout algorithm, percentage column widths resolve against
        // the table's content width minus the horizontal border-spacing between columns,
        // whereas Taffy resolves percentage tracks against the container's inner width
        // (from which only the outer border-spacing has been removed via padding). Fold
        // the inner border-spacing into the percentage using `calc(N% - N * spacing)`.
        let spacing_x = match border_collapse {
            BorderCollapse::Separate => border_spacing.width.px(),
            BorderCollapse::Collapse => 0.0,
        };
        let inner_spacing = spacing_x * num_columns.saturating_sub(1) as f32;
        let mut percent_track = |percent: f32, extra: f32| -> TrackSizingFunction {
            let extra = extra - percent * inner_spacing;
            if extra == 0.0 {
                style_helpers::percent(percent)
            } else {
                percent_plus_length(&mut calc_values, percent, extra)
            }
        };

        for column in column_sizes.iter_mut() {
            if column.max.is_auto() {
                *column = remaining_column;
            } else if column.max.into_raw().tag() == taffy::CompactLength::PERCENT_TAG {
                *column = percent_track(column.max.into_raw().value(), 0.0);
            }
        }

        // Percentage widths on cells apply to the cell's content box, so the
        // cell's horizontal padding and border must be added to the column width.
        for (col_idx, percent, extra) in percent_columns {
            if let Some(column) = column_sizes.get_mut(col_idx as usize) {
                *column = percent_track(percent, extra);
            }
        }
    }

    let mut lines = None;
    if border_collapse == BorderCollapse::Collapse {
        let found = TableLines::new(
            doc,
            table_root_node_id,
            &cells,
            &rows[first_line as usize..last_line as usize],
            &columns,
            first_line as usize,
            num_columns as usize,
        );
        for cell in cells.iter_mut().filter(|c| !c.caption) {
            // Inside it lays itself out with its own borders, so the margin makes up the difference to the halves.
            let half = found.around(cell, first_line as usize);
            let own = doc.nodes[cell.node_id].layout_style().border().resolve_or_zero(None, resolve_calc_value);
            cell.style.margin = taffy::Rect {
                left: style_helpers::length(half.left - own.left),
                right: style_helpers::length(half.right - own.right),
                top: style_helpers::length(half.top - own.top),
                bottom: style_helpers::length(half.bottom - own.bottom),
            };
        }
        lines = Some(found);
    }

    style.grid_template_columns = column_sizes.into_iter().map(|dim| dim.into()).collect();
    // A row's `height` is a minimum: the row grows to fit the content of its cells.
    // Excess table height is distributed to unconstrained rows (via the stretching of
    // `auto` tracks) if there are any, and to all rows otherwise. So constrained rows
    // use a `max-content` (rather than `auto`) maximum when there are unconstrained rows.
    let has_unconstrained_rows = rows.iter().any(|row| !row.is_constrained);
    style.grid_template_rows = rows
        .iter()
        .map(|row| {
            let min = match row.height {
                Some(height) => style_helpers::length(height),
                None => style_helpers::auto(),
            };
            let max = if row.is_constrained && has_unconstrained_rows {
                style_helpers::max_content()
            } else {
                style_helpers::auto()
            };
            style_helpers::minmax(min, max)
        })
        .collect();

    style.gap = match border_collapse {
        BorderCollapse::Separate => {
            // In the separated borders model, `border-spacing` also applies between
            // the table border and the outermost cells, in addition to between cells.
            let spacing_x = border_spacing.width.px();
            let spacing_y = border_spacing.height.px();
            let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
            style.padding = taffy::Rect {
                left: style_helpers::length(padding.left + spacing_x),
                right: style_helpers::length(padding.right + spacing_x),
                top: style_helpers::length(padding.top + spacing_y),
                bottom: style_helpers::length(padding.bottom + spacing_y),
            };
            taffy::Size {
                width: style_helpers::length(spacing_x),
                height: style_helpers::length(spacing_y),
            }
        }
        BorderCollapse::Collapse => taffy::Size::ZERO.map(style_helpers::length),
    };

    if let Some(lines) = &lines {
        style.padding = taffy::Rect::ZERO.map(style_helpers::length);
        style.border = lines.outside().map(style_helpers::length);
    }

    // Euklid Editor: there is no space for borders between a caption and its table.
    let between = style.gap.height.resolve_or_zero(None, resolve_calc_value);
    for (i, cell) in cells.iter_mut().enumerate().filter(|(_, c)| c.caption) {
        let margin = &mut cell.style.margin;
        let side = if i < captions.0 { &mut margin.bottom } else { &mut margin.top };
        *side = style_helpers::length(side.resolve_or_zero(None, resolve_calc_value) - between);
    }

    let layout_children = cells
        .iter()
        .map(|cell| cell.node_id)
        .chain(oof_children.iter().map(|(node_id, _)| *node_id))
        .collect();
    let root_node = &mut doc.nodes[table_root_node_id];
    root_node.children = own_children;

    (
        TableContext {
            style,
            cells,
            oof_children,
            rows,
            columns,
            computed_grid_info: AtomicRefCell::new(None),
            border_collapse,
            lines,
            captions,
            wishes,
            calc_values,
        },
        layout_children,
    )
}

/// Collect `<col>` elements (and `display: table-column` elements) along with their
/// widths, which take precedence over cell widths in the fixed table layout algorithm.
/// Columns without a specified width are recorded as `auto`.
fn collect_columns(
    doc: &mut BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    columns: &mut Vec<TableColumn>,
    column_sizes: &mut Vec<TrackSizingFunction>,
) {
    let node = &doc.nodes[node_id];
    if !node.is_element() {
        return;
    }
    let Some(display) = node.display_style() else {
        return;
    };

    match display.inside() {
        DisplayInside::TableColumnGroup => {
            let first_column = columns.len();
            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                collect_columns(doc, child_id, wm, columns, column_sizes);
            }
            doc.nodes[node_id].children = children;
            for column in &mut columns[first_column..] {
                column.group.get_or_insert(node_id);
            }
        }
        DisplayInside::TableColumn => {
            let style = table_taffy_style(&node.primary_styles().unwrap(), wm);
            let span: u16 = node
                .attr(local_name!("span"))
                .and_then(|val| val.parse::<u16>().ok())
                .map(|v| v.max(1))
                .unwrap_or(1);
            let column: TrackSizingFunction = match style.size.width.tag() {
                taffy::CompactLength::LENGTH_TAG => {
                    // A definite `max-width` clamps the column width; a zero width is treated as auto
                    let mut width = style.size.width.value();
                    if style.max_size.width.into_raw().tag() == taffy::CompactLength::LENGTH_TAG {
                        width = width.min(style.max_size.width.into_raw().value());
                    }
                    if width > 0.0 {
                        style_helpers::length(width)
                    } else {
                        style_helpers::auto()
                    }
                }
                taffy::CompactLength::PERCENT_TAG => {
                    style_helpers::percent(style.size.width.value())
                }
                // Browsers treat calc() widths on columns as auto
                _ => style_helpers::auto(),
            };
            // A definite `min-width` on a column acts as a floor on its width
            let column = match style.min_size.width.into_raw().tag() {
                taffy::CompactLength::LENGTH_TAG if column.max.is_auto() => style_helpers::minmax(
                    style_helpers::length(style.min_size.width.into_raw().value()),
                    style_helpers::auto(),
                ),
                _ => column,
            };
            for _ in 0..span {
                columns.push(TableColumn {
                    node_id,
                    group: None,
                });
                column_sizes.push(column);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_table_cells(
    doc: &mut BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    is_fixed: bool,
    border_collapse: BorderCollapse,
    row: &mut u16,
    cursor: &mut ColumnCursor,
    cells: &mut Vec<TableCell>,
    oof_children: &mut Vec<(NodeId, taffy::Position)>,
    rows: &mut Vec<TableRow>,
    columns: &mut Vec<TrackSizingFunction>,
    percent_columns: &mut Vec<(u16, f32, f32)>,
    boxes: &mut thin_vec::ThinVec<NodeId>,
) {
    // Euklid Editor: what stands in a table without a cell of its own.
    if doc.nodes[node_id].is_anonymous() {
        let own_row = doc.nodes[node_id].parent.and_then(|p| doc.nodes[p].display_style()).is_none_or(|d| d.inside() != DisplayInside::TableRow);
        if own_row {
            *row += 1;
            cursor.start_row();
            rows.push(TableRow { node_id, group: None, height: None, is_constrained: false });
        }
        let mut style = table_taffy_style(&doc.nodes[node_id].primary_styles().unwrap(), wm);
        style.grid_column = taffy::Line { start: style_helpers::auto(), end: style_helpers::span(1) };
        style.grid_row = taffy::Line { start: style_helpers::line(*row as i16), end: style_helpers::span(1) };
        let column = cursor.next_free();
        if column as usize >= columns.len() {
            columns.resize(column as usize + 1, style_helpers::auto());
        }
        cells.push(TableCell { node_id, row: row.saturating_sub(1), column, span: (1, 1), caption: false, wish: Wish::None, limits: (0.0, f32::MAX), style });
        cursor.place(1, 1);
        return;
    }
    let node = &mut doc.nodes[node_id];

    if !node.is_element() {
        return;
    }

    let Some(display) = node.display_style() else {
        #[cfg(feature = "tracing")]
        tracing::info!("Ignoring table descendent because it has no styles");
        return;
    };

    if display.outside() == DisplayOutside::None {
        node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
        return;
    }

    // Absolutely positioned boxes are out-of-flow: they are laid out by their containing
    // block rather than as part of the table grid.
    let position = node.primary_styles().unwrap().clone_position();
    if position.is_absolutely_positioned() {
        oof_children.push((node_id, stylo_taffy::convert::position(position)));
        return;
    }

    match display.inside() {
        DisplayInside::TableRowGroup
        | DisplayInside::TableHeaderGroup
        | DisplayInside::TableFooterGroup
        | DisplayInside::Contents => {
            let first_row = rows.len();
            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                doc.nodes[child_id]
                    .remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
                collect_table_cells(
                    doc,
                    child_id,
                    wm,
                    is_fixed,
                    border_collapse,
                    row,
                    cursor,
                    cells,
                    oof_children,
                    rows,
                    columns,
                    percent_columns,
                    boxes,
                );
            }
            doc.nodes[node_id].children = children;
            if display.inside() != DisplayInside::Contents {
                for row in &mut rows[first_row..] {
                    row.group.get_or_insert(node_id);
                }
            }
        }
        DisplayInside::TableRow => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            *row += 1;
            cursor.start_row();

            let height = node.primary_styles().and_then(|style| {
                let height = stylo_taffy::convert::dimension(style.get_height());
                (height.tag() == taffy::CompactLength::LENGTH_TAG).then(|| height.value())
            });
            rows.push(TableRow {
                node_id,
                group: None,
                height,
                is_constrained: height.is_some(),
            });

            let wrapped = super::construct::with_cells_for_the_rest(doc, node_id, true, boxes);
            let own_children = std::mem::take(&mut doc.nodes[node_id].children);
            let children = wrapped.unwrap_or_else(|| own_children.clone());
            for child_id in children.iter().copied() {
                collect_table_cells(
                    doc,
                    child_id,
                    wm,
                    is_fixed,
                    border_collapse,
                    row,
                    cursor,
                    cells,
                    oof_children,
                    rows,
                    columns,
                    percent_columns,
                    boxes,
                );
            }
            doc.nodes[node_id].children = own_children;
        }
        DisplayInside::TableCell => {
            // node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            let stylo_style = &node.primary_styles().unwrap();
            let colspan: u16 = node
                .attr(local_name!("colspan"))
                .and_then(|val| val.trim().parse::<u16>().ok())
                .map_or(1, |v| v.clamp(1, 1000));
            let rowspan: u16 = node
                .attr(local_name!("rowspan"))
                .and_then(|val| val.trim().parse::<u16>().ok())
                .map(|v| v.clamp(1, 1000))
                .unwrap_or(1);
            let mut style = table_taffy_style(stylo_style, wm);
            let col = cursor.next_free();

            // Euklid Editor: half of each line stands in a cell, whatever its own border is: see the margins below.
            let mut halves = 0.0;
            if border_collapse == BorderCollapse::Collapse {
                let b = style.border.resolve_or_zero(None, resolve_calc_value);
                halves = -(b.left + b.right) / 2.0;
            }

            // In the fixed table layout algorithm the widths of columns are not
            // affected by cell contents, so cells must not impose a min-content
            // floor on their tracks.
            if is_fixed {
                style.min_size.width = style_helpers::length(0.0);
            }

            // Column widths from `<col>` elements take precedence over cell widths
            let col_needs_width =
                (col as usize) >= columns.len() || columns[col as usize].max.is_auto();
            if (*row == 1 || !is_fixed) && col_needs_width && colspan == 1 {
                let column: TrackSizingFunction = match style.size.width.tag() {
                    taffy::CompactLength::LENGTH_TAG => {
                        let len = style.size.width.value();
                        let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
                        let border = style.border.resolve_or_zero(None, resolve_calc_value);
                        match style.box_sizing {
                            taffy::BoxSizing::ContentBox => style_helpers::length(
                                len + padding.left + padding.right + border.left + border.right + halves,
                            ),
                            taffy::BoxSizing::BorderBox => style_helpers::length(len),
                        }
                    }
                    taffy::CompactLength::PERCENT_TAG => {
                        if is_fixed {
                            let extra = match style.box_sizing {
                                taffy::BoxSizing::ContentBox => {
                                    let padding =
                                        style.padding.resolve_or_zero(None, resolve_calc_value);
                                    let border =
                                        style.border.resolve_or_zero(None, resolve_calc_value);
                                    padding.left + padding.right + border.left + border.right
                                }
                                taffy::BoxSizing::BorderBox => 0.0,
                            };
                            // Resolved in `build_table_context` once the column count is known
                            percent_columns.push((col, style.size.width.value(), extra));
                            style_helpers::percent(style.size.width.value())
                        } else {
                            style_helpers::percent(style.size.width.value())
                        }
                    }
                    taffy::CompactLength::AUTO_TAG => style_helpers::auto(),
                    // Dimension values are always length, percentage, auto or calc(),
                    // so any other tag is a calc() value. Pass it through so that
                    // Taffy resolves it against the table's inner width.
                    _ => style.size.width.into(),
                };
                if (col as usize) < columns.len() {
                    if !column.max.is_auto() {
                        columns[col as usize] = column;
                    }
                } else {
                    columns.resize(col as usize, style_helpers::auto());
                    columns.push(column);
                }
            }

            // The margin properties do not apply to table-internal elements
            style.margin = taffy::Rect::ZERO.map(style_helpers::length);

            // Let Taffy auto-place the column. Combined with
            // `grid_auto_flow: RowDense` set on the table root, each cell
            // scans from the first track in its row for a free position,
            // which makes cells automatically skip columns occupied by
            // rowspan cells from earlier rows.
            style.grid_column = taffy::Line {
                start: style_helpers::auto(),
                end: style_helpers::span(colspan),
            };
            style.grid_row = taffy::Line {
                start: style_helpers::line(*row as i16),
                end: style_helpers::span(rowspan),
            };
            if rowspan == 1 && style.size.height.tag() == taffy::CompactLength::LENGTH_TAG {
                if let Some(row) = rows.last_mut() {
                    row.is_constrained = true;
                }
            }

            // Euklid Editor: what it asks for, for `set_columns`.
            let edges = halves + {
                let (p, b) = (style.padding.resolve_or_zero(None, resolve_calc_value), style.border.resolve_or_zero(None, resolve_calc_value));
                p.left + p.right + b.left + b.right
            };
            let whole = |w: f32| if style.box_sizing == taffy::BoxSizing::ContentBox { w + edges } else { w };
            let length = |raw: taffy::CompactLength| (raw.tag() == taffy::CompactLength::LENGTH_TAG).then(|| whole(raw.value()));
            let limits = (
                length(style.min_size.width.into_raw()).unwrap_or(0.0),
                length(style.max_size.width.into_raw()).unwrap_or(f32::MAX),
            );
            let wish = match style.size.width.tag() {
                taffy::CompactLength::LENGTH_TAG => Wish::Length(whole(style.size.width.value())),
                taffy::CompactLength::PERCENT_TAG => Wish::Percent(style.size.width.value()),
                _ => Wish::None,
            };

            style.size.width = style_helpers::auto();
            if !is_fixed {
                style.max_size.width = style_helpers::auto();
            }
            cells.push(TableCell {
                node_id,
                row: row.saturating_sub(1),
                column: col,
                span: (rowspan, colspan),
                caption: false,
                wish,
                limits,
                style,
            });

            cursor.place(colspan, rowspan);
        }
        DisplayInside::Flow
        | DisplayInside::FlowRoot
        | DisplayInside::Flex
        | DisplayInside::Grid
        | DisplayInside::GridLanes
        | DisplayInside::Ruby
        | DisplayInside::RubyBase
        | DisplayInside::RubyBaseContainer
        | DisplayInside::RubyText
        | DisplayInside::RubyTextContainer
        | DisplayInside::WebkitBox => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Probably a table caption: ignore
            // println!(
            //     "Warning: ignoring non-table typed descendent of table ({:?})",
            //     display.inside()
            // );
        }
        DisplayInside::TableColumnGroup | DisplayInside::TableColumn | DisplayInside::Table => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            //Ignore
        }
        DisplayInside::Math => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Ignore unsupported MathML layout.
        }
        DisplayInside::None => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Ignore
        }
    }
}

/// Euklid Editor: a caption takes a row of its own, as wide as the table and never making it wider.
fn place_caption(
    doc: &BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    row: &mut u16,
    cells: &mut Vec<TableCell>,
    rows: &mut Vec<TableRow>,
) {
    let node = &doc.nodes[node_id];
    let mut style = table_taffy_style(&node.primary_styles().unwrap(), wm);
    *row += 1;
    style.size.width = style_helpers::length(0.0);
    style.min_size.width = style_helpers::percent(1.0);
    style.box_sizing = taffy::BoxSizing::BorderBox;
    style.grid_column = taffy::Line {
        start: style_helpers::line(1),
        end: style_helpers::line(-1),
    };
    style.grid_row = taffy::Line {
        start: style_helpers::line(*row as i16),
        end: style_helpers::span(1),
    };
    rows.push(TableRow {
        node_id,
        group: None,
        height: None,
        is_constrained: true,
    });
    cells.push(TableCell {
        node_id,
        row: *row - 1,
        column: 0,
        span: (1, 1),
        caption: true,
        wish: Wish::None,
        limits: (0.0, f32::MAX),
        style,
    });
}

/// Euklid Editor: a piece of a line between cells, or none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableLine {
    /// In CSS pixels
    pub width: f32,
    pub style: BorderStyle,
    pub color: AbsoluteColor,
}

const NO_LINE: TableLine = TableLine {
    width: 0.0,
    style: BorderStyle::None,
    color: AbsoluteColor::TRANSPARENT_BLACK,
};

/// Euklid Editor: the lines of a table whose borders collapse (CSS 2.2, 17.6.2).
#[derive(Debug)]
pub struct TableLines {
    pub rows: usize,
    pub columns: usize,
    /// Above each cell place, row by row, and below the last row
    across: Vec<TableLine>,
    /// Left of each cell place, row by row, and right of the last column
    down: Vec<TableLine>,
}

impl TableLines {
    pub fn across(&self, row: usize, column: usize) -> TableLine {
        self.across[row * self.columns + column]
    }
    pub fn down(&self, row: usize, column: usize) -> TableLine {
        self.down[row * (self.columns + 1) + column]
    }

    fn new(
        doc: &BaseDocument,
        table: NodeId,
        cells: &[TableCell],
        rows: &[TableRow],
        columns: &[TableColumn],
        first_row: usize,
        num_columns: usize,
    ) -> Self {
        let mut lines = Self {
            rows: rows.len(),
            columns: num_columns,
            across: vec![NO_LINE; (rows.len() + 1) * num_columns],
            down: vec![NO_LINE; rows.len() * (num_columns + 1)],
        };
        let (r, c) = (rows.len(), num_columns);
        if r == 0 || c == 0 {
            return lines;
        }
        // What is stronger where two are as wide and of a kind comes first.
        for cell in cells.iter().filter(|c| !c.caption) {
            let (r0, c0) = (cell.row as usize - first_row, cell.column as usize);
            if r0 < r && c0 < c {
                let r1 = (r0 + cell.span.0 as usize).min(r);
                lines.frame(doc, cell.node_id, (r0, r1), (c0, (c0 + cell.span.1 as usize).min(c)));
            }
        }
        for (i, row) in rows.iter().enumerate() {
            lines.frame(doc, row.node_id, (i, i + 1), (0, c));
        }
        let mut from = 0;
        while from < r {
            let group = rows[from].group;
            let mut to = from + 1;
            while to < r && rows[to].group == group {
                to += 1;
            }
            if let Some(group) = group {
                lines.frame(doc, group, (from, to), (0, c));
            }
            from = to;
        }
        for (i, column) in columns.iter().enumerate().take(c) {
            lines.frame(doc, column.node_id, (0, r), (i, i + 1));
        }
        let mut from = 0;
        while from < columns.len().min(c) {
            let group = columns[from].group;
            let mut to = from + 1;
            while to < columns.len().min(c) && columns[to].group == group {
                to += 1;
            }
            if let Some(group) = group {
                lines.frame(doc, group, (0, r), (from, to));
            }
            from = to;
        }
        lines.frame(doc, table, (0, r), (0, c));
        // No line runs through a cell that spans places.
        for cell in cells.iter().filter(|c| !c.caption && c.span != (1, 1)) {
            let (r0, c0) = (cell.row as usize - first_row, cell.column as usize);
            let (r1, c1) = ((r0 + cell.span.0 as usize).min(r), (c0 + cell.span.1 as usize).min(c));
            for row in r0..r1 {
                for column in c0..c1 {
                    if row > r0 {
                        lines.across[row * c + column] = NO_LINE;
                    }
                    if column > c0 {
                        lines.down[row * (c + 1) + column] = NO_LINE;
                    }
                }
            }
        }
        for line in lines.across.iter_mut().chain(&mut lines.down) {
            if line.style == BorderStyle::Hidden {
                *line = NO_LINE;
            }
        }
        lines
    }

    /// Puts the borders of a box in the grid where they are stronger than what is there.
    fn frame(&mut self, doc: &BaseDocument, node: NodeId, rows: (usize, usize), columns: (usize, usize)) {
        let Some(style) = doc.nodes[node].primary_styles() else {
            return;
        };
        let border = style.get_border();
        let current = style.clone_color();
        let line = |width: app_units::Au, style: BorderStyle, color: &style::values::computed::Color| TableLine {
            width: side_width(width, style),
            style,
            color: color.resolve_to_absolute(&current),
        };
        let top = line(border.border_top_width.0, border.border_top_style, &border.border_top_color);
        let bottom = line(border.border_bottom_width.0, border.border_bottom_style, &border.border_bottom_color);
        let left = line(border.border_left_width.0, border.border_left_style, &border.border_left_color);
        let right = line(border.border_right_width.0, border.border_right_style, &border.border_right_color);
        let c = self.columns;
        for column in columns.0..columns.1 {
            stronger(&mut self.across[rows.0 * c + column], top);
            stronger(&mut self.across[rows.1 * c + column], bottom);
        }
        for row in rows.0..rows.1 {
            stronger(&mut self.down[row * (c + 1) + columns.0], left);
            stronger(&mut self.down[row * (c + 1) + columns.1], right);
        }
    }

    /// Half of what stands on each side of a cell.
    fn around(&self, cell: &TableCell, first_row: usize) -> taffy::Rect<f32> {
        let (r0, c0) = (cell.row as usize - first_row, cell.column as usize);
        let r1 = (r0 + cell.span.0 as usize).min(self.rows);
        let c1 = (c0 + cell.span.1 as usize).min(self.columns);
        let across = |row: usize| (c0..c1).map(|c| self.across(row, c).width).fold(0.0, f32::max) / 2.0;
        let down = |column: usize| (r0..r1).map(|r| self.down(r, column).width).fold(0.0, f32::max) / 2.0;
        if r0 >= r1 || c0 >= c1 {
            return taffy::Rect::ZERO;
        }
        taffy::Rect {
            left: down(c0),
            right: down(c1),
            top: across(r0),
            bottom: across(r1),
        }
    }

    /// Half of what stands around the table.
    fn outside(&self) -> taffy::Rect<f32> {
        if self.rows == 0 || self.columns == 0 {
            return taffy::Rect::ZERO;
        }
        let across = |row: usize| (0..self.columns).map(|c| self.across(row, c).width).fold(0.0, f32::max) / 2.0;
        let down = |column: usize| (0..self.rows).map(|r| self.down(r, column).width).fold(0.0, f32::max) / 2.0;
        taffy::Rect {
            left: down(0),
            right: down(self.columns),
            top: across(0),
            bottom: across(self.rows),
        }
    }
}

fn stronger(line: &mut TableLine, new: TableLine) {
    let kind = |s: BorderStyle| match s {
        BorderStyle::None | BorderStyle::Hidden => 0,
        BorderStyle::Inset => 1,
        BorderStyle::Groove => 2,
        BorderStyle::Outset => 3,
        BorderStyle::Ridge => 4,
        BorderStyle::Dotted => 5,
        BorderStyle::Dashed => 6,
        BorderStyle::Solid => 7,
        BorderStyle::Double => 8,
    };
    if line.style == BorderStyle::Hidden {
        return;
    }
    if new.style == BorderStyle::Hidden || (new.width, kind(new.style)) > (line.width, kind(line.style)) {
        *line = new;
    }
}

pub struct RangeIter(range::RangeIter<usize>);

impl Iterator for RangeIter {
    type Item = taffy::NodeId;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(taffy::NodeId::from)
    }
}

impl taffy::TraversePartialTree for TableTreeWrapper<'_, '_> {
    type ChildIter<'a>
        = RangeIter
    where
        Self: 'a;

    #[inline(always)]
    fn child_ids(&self, _node_id: taffy::NodeId) -> Self::ChildIter<'_> {
        RangeIter(range::Range::from(0..self.ctx.cells.len()).into_iter())
    }

    #[inline(always)]
    fn child_count(&self, _node_id: taffy::NodeId) -> usize {
        self.ctx.cells.len()
    }

    #[inline(always)]
    fn get_child_id(&self, _node_id: taffy::NodeId, index: usize) -> taffy::NodeId {
        index.into()
    }
}
impl taffy::TraverseTree for TableTreeWrapper<'_, '_> {}

impl taffy::LayoutPartialTree for TableTreeWrapper<'_, '_> {
    type CoreContainerStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    type CustomIdent = Atom;

    fn get_core_container_style(&self, _node_id: taffy::NodeId) -> &taffy::Style<Atom> {
        self.set.as_ref().unwrap_or(&self.ctx.style)
    }

    fn resolve_calc_value(&self, calc: CalcHandle, parent_size: f32) -> f32 {
        resolve_calc_value(calc, parent_size)
    }

    fn set_unrounded_layout(&mut self, node_id: taffy::NodeId, layout: &taffy::Layout) {
        let mut shifted = *layout;
        let between = self.ctx.style.gap.height.resolve_or_zero(None, resolve_calc_value);
        let cell = &self.ctx.cells[usize::from(node_id)];
        if cell.caption && self.ctx.captions.0 > cell.row as usize {
            // A caption stands above the border of its table, which is painted from below it.
            let above = |r: taffy::Rect<taffy::LengthPercentage>| r.resolve_or_zero(None, resolve_calc_value);
            shifted.location.y -= above(self.ctx.style.border).top + above(self.ctx.style.padding).top;
            shifted.margin.bottom += between;
        } else if cell.caption {
            let below = |r: taffy::Rect<taffy::LengthPercentage>| r.resolve_or_zero(None, resolve_calc_value);
            shifted.location.y += below(self.ctx.style.border).bottom + below(self.ctx.style.padding).bottom;
            shifted.margin.top += between;
        }
        let layout = &shifted;
        let node_id = crate::taffy_node_id(self.ctx.cells[usize::from(node_id)].node_id);
        self.doc.set_unrounded_layout(node_id, layout)
    }

    fn compute_child_layout(
        &mut self,
        node_id: taffy::NodeId,
        inputs: taffy::tree::LayoutInput,
    ) -> taffy::LayoutOutput {
        let cell = &self.ctx.cells[usize::from(node_id)];
        let node_id = crate::taffy_node_id(cell.node_id);
        self.doc.compute_child_layout(node_id, inputs)
    }
}

impl taffy::LayoutGridContainer for TableTreeWrapper<'_, '_> {
    type GridContainerStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    type GridItemStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    fn get_grid_container_style(&self, node_id: taffy::NodeId) -> Self::GridContainerStyle<'_> {
        self.get_core_container_style(node_id)
    }

    fn get_grid_child_style(&self, child_node_id: taffy::NodeId) -> Self::GridItemStyle<'_> {
        &self.ctx.cells[usize::from(child_node_id)].style
    }

    fn set_detailed_grid_info(
        &mut self,
        _node_id: taffy::NodeId,
        detailed_grid_info: DetailedGridInfo<Atom>,
    ) {
        *self.ctx.computed_grid_info.borrow_mut() = Some(detailed_grid_info);
    }
}

impl TableTreeWrapper<'_, '_> {
    /// Euklid Editor: finds how wide the columns are and sets them, and gives the inputs with the width of the table.
    pub(crate) fn set_columns(&mut self, inputs: taffy::tree::LayoutInput) -> taffy::tree::LayoutInput {
        use taffy::{AvailableSpace, MaybeResolve as _, RunMode, SizingMode};
        let ctx = Arc::clone(&self.ctx);
        let count = ctx.style.grid_template_columns.len();
        let Some(wishes) = ctx.wishes.as_ref().filter(|_| count > 0) else {
            return inputs;
        };
        let measure = |width: AvailableSpace| taffy::tree::LayoutInput {
            run_mode: RunMode::ComputeSize,
            sizing_mode: SizingMode::ContentSize,
            axis: taffy::RequestedAxis::Horizontal,
            known_dimensions: taffy::Size::NONE,
            known_dimensions_are_definite: taffy::Size { width: true, height: true },
            parent_size: taffy::Size::NONE,
            available_space: taffy::Size { width, height: AvailableSpace::MaxContent },
            vertical_margins_are_collapsible: taffy::Line::FALSE,
        };
        let mut needs = Vec::with_capacity(ctx.cells.len());
        for cell in ctx.cells.iter().filter(|c| !c.caption) {
            let id = crate::taffy_node_id(cell.node_id);
            let margin = cell.style.margin.resolve_or_zero(None, resolve_calc_value);
            let mut width = |space| self.doc.compute_child_layout(id, measure(space)).size.width + margin.left + margin.right;
            let least = width(AvailableSpace::MinContent).max(cell.limits.0);
            let most = match cell.wish {
                Wish::Length(w) => w,
                _ => width(AvailableSpace::MaxContent),
            };
            needs.push(Need {
                column: cell.column as usize,
                span: (cell.span.1 as usize).max(1),
                least,
                most: most.min(cell.limits.1).max(least),
                wish: cell.wish,
            });
        }
        let parent = inputs.parent_size.width;
        let gap = ctx.style.gap.width.resolve_or_zero(parent, resolve_calc_value);
        let columns = table_columns::columns(count, wishes, &mut needs, gap);
        let (least, most) = table_columns::limits(&columns);

        let sides = |r: taffy::Rect<taffy::LengthPercentage>| {
            let r = r.resolve_or_zero(parent, resolve_calc_value);
            r.left + r.right
        };
        let edges = sides(ctx.style.padding) + sides(ctx.style.border);
        let gaps = gap * (count - 1) as f32;
        let more = if ctx.style.box_sizing == taffy::BoxSizing::ContentBox { edges } else { 0.0 };
        let own = |d: taffy::Dimension| d.maybe_resolve(parent, resolve_calc_value).map(|w| w + more);
        let sized = inputs.sizing_mode == SizingMode::InherentSize;
        let limit = |w: f32| {
            let w = own(ctx.style.max_size.width.into()).filter(|_| sized).map_or(w, |m| w.min(m));
            own(ctx.style.min_size.width.into()).filter(|_| sized).map_or(w, |m| w.max(m))
        };
        let width = inputs.known_dimensions.width.unwrap_or_else(|| {
            limit(own(ctx.style.size.width).filter(|_| sized).unwrap_or_else(|| match inputs.available_space.width {
                AvailableSpace::Definite(w) => w.min(most + gaps + edges),
                AvailableSpace::MinContent => 0.0,
                AvailableSpace::MaxContent => most + gaps + edges,
            }))
        });
        // Never narrower than the longest word of a caption.
        let title = ctx.cells.iter().filter(|c| c.caption).map(|c| {
            self.doc.compute_child_layout(crate::taffy_node_id(c.node_id), measure(AvailableSpace::MinContent)).size.width
        });
        let inner = (width.max(title.fold(0.0, f32::max)) - gaps - edges).max(least);
        let widths = table_columns::share(inner, &columns);
        let mut style = ctx.style.clone();
        style.grid_template_columns = widths.into_iter().map(|w| { let track: TrackSizingFunction = style_helpers::length(w); track.into() }).collect();
        self.set = Some(style);
        let mut inputs = inputs;
        inputs.known_dimensions.width = Some(inner + gaps + edges);
        inputs
    }
}
