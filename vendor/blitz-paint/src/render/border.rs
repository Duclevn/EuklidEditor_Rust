use anyrender::{AntiAliasing, PaintScene};
use blitz_dom::CopyStyleGetters;
use blitz_dom::node::SpecialElementData;
use kurbo::{BezPath, Cap, Circle, Insets, Join, PathEl, Point, Rect, Shape as _, Stroke, Vec2};
use peniko::{Color, Fill};
use smallvec::SmallVec;
use style::{
    values::computed::{BorderStyle, Color as StyloColor, OutlineStyle},
};

use crate::{
    color::ToColorColor as _,
    kurbo_css::{CssBox, Edge},
    render::ElementCx,
};

/// A darker version of a colour (mirrors WebKit/Blink's `Color::Dark`): the
/// brightest channel is reduced by a fixed amount and the others scaled to match,
/// preserving hue.
fn darken(color: Color) -> Color {
    let [r, g, b, a] = color.components;
    let v = r.max(g).max(b);
    if v == 0.0 {
        return color;
    }
    let multiplier = ((v - 0.33) / v).max(0.0);
    Color::new([r * multiplier, g * multiplier, b * multiplier, a])
}

/// A lighter version of a colour (mirrors WebKit/Blink's `Color::Light`): the
/// brightest channel is increased by a fixed amount and the others scaled to
/// match, preserving hue.
fn lighten(color: Color) -> Color {
    let [r, g, b, a] = color.components;
    let v = r.max(g).max(b);
    if v == 0.0 {
        // Pure black: WebKit uses a fixed dark grey (0x545454).
        return Color::new([0.33, 0.33, 0.33, a]);
    }
    let multiplier = (v + 0.33).min(1.0) / v;
    Color::new([r * multiplier, g * multiplier, b * multiplier, a])
}

/// The colour of a single edge of an `inset`/`outset` border.
///
/// Euklid Editor: as Chromium 158 draws it, measured there. A colour of the page is darkened on the dark side and
/// lightened on the light one; one near black is lightened once and twice instead. The colour of the text (`currentcolor`,
/// also where none is named) does not count: such an edge is gray.
fn beveled_edge_color(color: Color, edge: Edge, inset: bool, of_the_text: bool) -> Color {
    let dark_side = matches!(edge, Edge::Top | Edge::Left) == inset;
    if of_the_text {
        return if dark_side { Color::from_rgb8(0x9a, 0x9a, 0x9a) } else { Color::from_rgb8(0xee, 0xee, 0xee) };
    }
    let light = color.discard_alpha().relative_luminance();
    let is = |g: u8| Color::from_rgb8(g, g, g).discard_alpha().relative_luminance();
    let near_black = light <= is(0x20) + 1e-5;
    match (dark_side, near_black) {
        (true, true) => lighten(color),
        (false, true) => lighten(lighten(color)),
        (true, false) => darken(color),
        (false, false) if light > is(0xeb) + 1e-5 => color,
        (false, false) => lighten(color),
    }
}

/// The (outer half, inner half) colours of a single edge of a `groove`/`ridge`
/// border.
///
/// A `groove` looks carved into the page: its outer half is shaded like `inset`
/// and its inner half like `outset`. `ridge` is the reverse (raised).
fn grooved_edge_colors(color: Color, edge: Edge, ridge: bool, of_the_text: bool) -> (Color, Color) {
    let outer = beveled_edge_color(color, edge, !ridge, of_the_text);
    let inner = beveled_edge_color(color, edge, ridge, of_the_text);
    (outer, inner)
}

/// The `(dash, gap)` lengths of a dashed border, as multiples of the border
/// thickness.
///
/// Matches Chrome: borders that are at least 3px use a 2:1 dash-to-gap ratio,
/// while thinner borders use longer dashes and gaps (3:2) so they still read as
/// dashes rather than dots or a solid line. `thickness` and `scale` are in device
/// pixels; the 3px threshold is applied in CSS pixels.
fn dashed_ratios(thickness: f64, scale: f64) -> (f64, f64) {
    if thickness >= 3.0 * scale {
        (2.0, 1.0)
    } else {
        (3.0, 2.0)
    }
}

/// Return `count` points spaced `spacing` apart (by arc length) along `path`,
/// starting at its beginning. Used to place dots along a rounded border.
fn sample_points_along_path(path: &BezPath, spacing: f64, count: usize) -> Vec<Point> {
    // Flatten to a polyline so we can walk it by arc length.
    let mut poly: Vec<Point> = Vec::new();
    kurbo::flatten(path.iter(), 0.1, |el| match el {
        PathEl::MoveTo(p) | PathEl::LineTo(p) => poly.push(p),
        PathEl::ClosePath => {
            if let Some(&first) = poly.first() {
                poly.push(first);
            }
        }
        _ => {}
    });

    let mut points = Vec::with_capacity(count);
    if poly.len() < 2 {
        return points;
    }

    let mut seg = 0;
    let mut seg_start = 0.0;
    let mut seg_len = (poly[1] - poly[0]).hypot();
    for i in 0..count {
        let target = i as f64 * spacing;
        while seg + 2 < poly.len() && target > seg_start + seg_len {
            seg_start += seg_len;
            seg += 1;
            seg_len = (poly[seg + 1] - poly[seg]).hypot();
        }
        let t = if seg_len > 0.0 {
            ((target - seg_start) / seg_len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        points.push(poly[seg].lerp(poly[seg + 1], t));
    }
    points
}

/// The style and colour of one edge of a border or outline.
#[derive(Clone, Copy)]
struct BorderSide {
    style: BorderStyle,
    color: Color,
    of_the_text: bool,
}

impl ElementCx<'_, '_> {
    /// Draw all borders for a node
    pub(crate) fn draw_border(&self, scene: &mut impl PaintScene) {
        // Euklid Editor: the table draws the lines of its cells where they are one.
        let kind = self.style.clone_display();
        if kind.inside() == style::values::specified::box_::DisplayInside::TableCell
            && self.style.clone_border_collapse() == style::computed_values::border_collapse::T::Collapse
        {
            return;
        }
        if self.own_look().is_some() {
            return;
        }
        let border = self.style.get_border();
        let current_color = self.style.clone_color();
        // Euklid Editor: in tables the colour of the text counts as one that is named.
        use style::values::specified::box_::{DisplayInside, DisplayOutside};
        let in_table = matches!(kind.inside(), DisplayInside::Table | DisplayInside::TableCell) || kind.outside() == DisplayOutside::TableCaption;
        let side = |style: BorderStyle, color: &StyloColor| BorderSide {
            style,
            color: color.resolve_to_absolute(&current_color).as_srgb_color(),
            of_the_text: color.is_currentcolor() && !in_table,
        };
        let sides = [
            side(border.border_top_style, &border.border_top_color),
            side(border.border_right_style, &border.border_right_color),
            side(border.border_bottom_style, &border.border_bottom_color),
            side(border.border_left_style, &border.border_left_color),
        ];
        // Euklid Editor: the line of a `fieldset` has a gap where its title stands.
        let title = super::title_of(self.context.dom, self.node);
        if let Some(title) = title {
            use kurbo::Shape as _;
            let l = title.final_layout();
            let k = self.scale;
            let (x, y) = (l.location.x as f64 * k, l.location.y as f64 * k);
            let gap = kurbo::Rect::new(x, y, x + l.size.width as f64 * k, y + l.size.height as f64 * k);
            let b = self.frame.border_box;
            // All around the title.
            let mut rest = kurbo::BezPath::new();
            for r in [
                kurbo::Rect::new(b.x0, b.y0, gap.x0.max(b.x0), b.y1),
                kurbo::Rect::new(gap.x1.min(b.x1), b.y0, b.x1, b.y1),
                kurbo::Rect::new(gap.x0, gap.y1.max(b.y0), gap.x1, b.y1),
            ] {
                rest.extend(r.path_elements(0.1));
            }
            scene.push_clip_layer(Fill::NonZero, self.transform, &rest);
            self.draw_border_frame(scene, &self.frame, sides);
            scene.pop_layer();
            return;
        }
        self.draw_border_frame(scene, &self.frame, sides);
    }

    /// Draw the border region of `frame`, with `sides` giving the style and colour of
    /// its top, right, bottom and left edges. Paints both borders and outlines.
    fn draw_border_frame(
        &self,
        scene: &mut impl PaintScene,
        frame: &CssBox,
        sides: [BorderSide; 4],
    ) {
        // Fast path: a uniform-width, single-color solid border whose corners are
        // all circular arcs (equal x and y radius — sharp rectangles, ordinary
        // rounded rectangles and circles all qualify) can be drawn as a single
        // stroke along its center-line instead of a fill per edge. Besides being
        // faster, this works around Vello seam artifacts at the quarter-arc joins
        // when a thin circular/elliptical border is drawn as the
        // border-box/padding-box annulus.
        //
        // A full ellipse (`border-radius: 50%` on a non-square box) has the same
        // seam problem but no rounded-rect representation, so it is stroked as an
        // ellipse.
        let color = sides[0].color;
        let uniform_solid = sides
            .iter()
            .all(|side| side.style == BorderStyle::Solid && side.color == color);
        if uniform_solid {
            let bw = frame.border_width;
            let uniform_width = bw.x0 == bw.y0 && bw.x0 == bw.x1 && bw.x0 == bw.y1 && bw.x0 > 0.0;
            if uniform_width && color.components[3] > 0.0 {
                let bb = frame.border_box;
                let pb = frame.padding_box();
                let width = (bb.width() - pb.width()) / 2.0;
                // Miter join keeps sharp corners square. It has no effect on rounded
                // corners, whose arcs meet the straight edges tangentially.
                let stroke = Stroke::new(width).with_join(Join::Miter);

                if frame.is_uniform_corner_border() {
                    let radii = frame.border_radii;
                    // The stroke matches the CSS border shape only when each corner is
                    // sharp or its radius is at least the border width (outer radius
                    // `r`, inner radius `r - width`, concentric). For 0 < r < width CSS
                    // draws a rounded outer edge against a sharp inner corner, which a
                    // stroke can't represent — leave those to the per-edge fill.
                    let is_exact = |r: Vec2| r.x == 0.0 || r.x >= width;
                    let stroke_is_exact = is_exact(radii.top_left)
                        && is_exact(radii.top_right)
                        && is_exact(radii.bottom_right)
                        && is_exact(radii.bottom_left);
                    if stroke_is_exact {
                        let half_width = width / 2.0;
                        // Center-line rect, and corner radii shrunk to match.
                        let centerline_box = bb - Insets::uniform(half_width);
                        let centerline_radius = |r: Vec2| (r.x - half_width).max(0.0);
                        let radii = kurbo::RoundedRectRadii::new(
                            centerline_radius(radii.top_left),
                            centerline_radius(radii.top_right),
                            centerline_radius(radii.bottom_right),
                            centerline_radius(radii.bottom_left),
                        );
                        let rr = kurbo::RoundedRect::from_rect(centerline_box, radii);
                        scene.stroke(
                            &stroke,
                            self.transform,
                            color,
                            None,
                            &rr,
                            AntiAliasing::Enabled,
                        );
                        return;
                    }
                } else if frame.is_elliptical_border() {
                    // Center-line radii, straight from the boxes.
                    let rx = (bb.width() + pb.width()) / 4.0;
                    let ry = (bb.height() + pb.height()) / 4.0;
                    let e = kurbo::Ellipse::new(bb.center(), (rx, ry), 0.0);
                    scene.stroke(
                        &stroke,
                        self.transform,
                        color,
                        None,
                        &e,
                        AntiAliasing::Enabled,
                    );
                    return;
                }
            }
        }

        // (colour, path) pairs to be filled. Several entries may share a colour;
        // they are grouped before filling so that adjacent same-coloured regions
        // are drawn together, avoiding anti-aliasing seams between them.
        //
        // At most 8 entries: 4 edges, each of which can contribute 2 (the outer
        // and inner halves of a `groove`/`ridge`).
        let mut borders: SmallVec<[(Color, BezPath); 8]> = SmallVec::new();

        let edges = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left];
        for (edge, side) in edges.into_iter().zip(sides) {
            let color = side.color;
            if color.components[3] <= 0.0 {
                continue;
            }

            match side.style {
                // `none`/`hidden` produce a zero-width border during layout, but
                // guard against drawing them anyway.
                BorderStyle::None | BorderStyle::Hidden => {}

                // Dashed and dotted edges are drawn immediately as their own
                // (clipped) shapes rather than being batched with the solid edges.
                BorderStyle::Dotted => self.draw_dotted_border_edge(scene, frame, edge, color),
                BorderStyle::Dashed => self.draw_dashed_border_edge(scene, frame, edge, color),

                // A double border is two solid lines separated by a gap, splitting
                // the border width into three equal parts (outer line / gap / inner
                // line). Both lines share a color, so both rings are placed into a
                // single path.
                BorderStyle::Double => {
                    // Needs at least 3px (one device pixel per line and per gap) to
                    // render as two lines; thinner borders fall back to a solid
                    // fill, matching browser behaviour.
                    let path = if frame.edge_width(edge) < 3.0 * self.scale {
                        frame.border_edge_shape(edge)
                    } else {
                        let mut path = frame.border_slice(0.0, 1.0 / 3.0).border_edge_shape(edge);
                        path.extend(&frame.border_slice(2.0 / 3.0, 1.0).border_edge_shape(edge));
                        path
                    };
                    borders.push((color, path));
                }

                // `inset`/`outset` are solid, but each edge is shaded lighter or
                // darker to give a bevelled (3D) appearance.
                BorderStyle::Inset | BorderStyle::Outset => {
                    let inset = side.style == BorderStyle::Inset;
                    let shade = beveled_edge_color(color, edge, inset, side.of_the_text);
                    borders.push((shade, frame.border_edge_shape(edge)));
                }

                // `groove`/`ridge` split each edge into an outer and an inner half,
                // each shaded as if it were `inset`/`outset`, producing a carved or
                // raised ridge.
                BorderStyle::Groove | BorderStyle::Ridge => {
                    let ridge = side.style == BorderStyle::Ridge;
                    let (outer, inner) = grooved_edge_colors(color, edge, ridge, side.of_the_text);
                    borders.push((outer, frame.border_slice(0.0, 0.5).border_edge_shape(edge)));
                    borders.push((inner, frame.border_slice(0.5, 1.0).border_edge_shape(edge)));
                }

                // Solid fills the whole edge region with the border colour.
                BorderStyle::Solid => {
                    borders.push((color, frame.border_edge_shape(edge)));
                }
            }
        }

        if borders.is_empty() {
            return;
        }

        // Group together identical colors by sorting, then fill each group as a
        // single path.
        borders.sort_unstable_by(|a, b| {
            a.0.components
                .partial_cmp(&b.0.components)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut start = 0;
        while start < borders.len() {
            let color = borders[start].0;
            let mut path = std::mem::take(&mut borders[start].1);
            let mut next = start + 1;
            while next < borders.len() && borders[next].0 == color {
                path.extend(&borders[next].1);
                next += 1;
            }
            scene.fill(
                Fill::NonZero,
                self.transform,
                color,
                None,
                &path,
                AntiAliasing::Enabled,
            );
            start = next;
        }
    }

    /// Draw a single `dashed` border edge.
    ///
    /// The dashes are produced by stroking the centre line of the border with a
    /// dash pattern (butt caps give them flat, square ends). Everything is clipped
    /// to the edge's region (the same trapezoid used by the solid path) so corners
    /// are mitred, adjacent edges of different colors don't overlap, and any
    /// border-radius is respected.
    fn draw_dashed_border_edge(
        &self,
        scene: &mut impl PaintScene,
        frame: &CssBox,
        edge: Edge,
        color: Color,
    ) {
        let thickness = frame.edge_width(edge);
        if thickness <= 0.0 {
            return;
        }

        let (dash_ratio, gap_ratio) = dashed_ratios(thickness, self.scale);

        // Work out the centre line to stroke and the dash/gap lengths along it.
        let (centerline, dash, gap) = if frame.has_border_radius() {
            // Rounded corners: stroke the rounded centre line running through the
            // whole perimeter. Every edge uses the same centre line and pattern, so
            // dashes stay continuous and aligned as they wrap around each corner.
            // Dash and gap keep their ratio, sized so a whole number of periods fit
            // exactly around the perimeter (kurbo merges the dash across the seam).
            let mut centerline = frame.border_slice(0.0, 0.5).padding_box_path();
            centerline.close_path();
            let perimeter = centerline.perimeter(0.1);
            if perimeter <= 0.0 {
                return;
            }
            let period0 = (dash_ratio + gap_ratio) * thickness;
            let count = (perimeter / period0).round().max(1.0);
            let period = perimeter / count;
            let dash = period * dash_ratio / (dash_ratio + gap_ratio);
            (centerline, dash, period - dash)
        } else {
            // Square corners: stroke a straight line through the middle of the edge,
            // corner to corner. Dash and gap keep their ratio but are scaled so the
            // edge both starts and ends with a dash (covering the corners).
            let bb = frame.border_box;
            let half = thickness / 2.0;
            let (start, end, length) = match edge {
                Edge::Top => (
                    Point::new(bb.x0, bb.y0 + half),
                    Point::new(bb.x1, bb.y0 + half),
                    bb.width(),
                ),
                Edge::Bottom => (
                    Point::new(bb.x0, bb.y1 - half),
                    Point::new(bb.x1, bb.y1 - half),
                    bb.width(),
                ),
                Edge::Left => (
                    Point::new(bb.x0 + half, bb.y0),
                    Point::new(bb.x0 + half, bb.y1),
                    bb.height(),
                ),
                Edge::Right => (
                    Point::new(bb.x1 - half, bb.y0),
                    Point::new(bb.x1 - half, bb.y1),
                    bb.height(),
                ),
            };
            if length <= 0.0 {
                return;
            }
            let dash0 = dash_ratio * thickness;
            let gap0 = gap_ratio * thickness;
            // `count` dashes with `count - 1` gaps between them.
            let count = ((length + gap0) / (dash0 + gap0)).round().max(1.0);
            let r = dash_ratio / gap_ratio;
            let gap = length / (count * r + count - 1.0);

            let mut line = BezPath::new();
            line.move_to(start);
            line.line_to(end);
            (line, r * gap, gap)
        };

        let stroke = Stroke::new(thickness)
            .with_caps(Cap::Butt)
            .with_dashes(0.0, [dash, gap]);
        let clip = frame.border_edge_shape(edge);
        scene.push_clip_layer(Fill::NonZero, self.transform, &clip);
        scene.stroke(
            &stroke,
            self.transform,
            color,
            None,
            &centerline,
            AntiAliasing::Enabled,
        );
        scene.pop_layer();
    }

    /// Draw a single `dotted` border edge.
    ///
    /// Dots are filled circles (diameter == border thickness). Unlike dashes they
    /// can't be produced by stroking, because kurbo doesn't emit zero-length dashes
    /// (so a round-capped dash pattern would render nothing); drawing them
    /// explicitly also lets us anchor a dot in each square corner. Everything is
    /// clipped to the edge's region, as for the other styles.
    fn draw_dotted_border_edge(
        &self,
        scene: &mut impl PaintScene,
        frame: &CssBox,
        edge: Edge,
        color: Color,
    ) {
        let thickness = frame.edge_width(edge);
        if thickness <= 0.0 {
            return;
        }
        let radius = thickness / 2.0;

        let mut path = BezPath::new();
        if frame.has_border_radius() {
            // Rounded corners: dots spaced evenly around the rounded centre line so
            // the ring wraps seamlessly around the corners.
            let mut centerline = frame.border_slice(0.0, 0.5).padding_box_path();
            centerline.close_path();
            let perimeter = centerline.perimeter(0.1);
            if perimeter <= 0.0 {
                return;
            }
            let count = (perimeter / (2.0 * thickness)).round().max(1.0);
            let spacing = perimeter / count;
            for center in sample_points_along_path(&centerline, spacing, count as usize) {
                path.extend(Circle::new(center, radius).path_elements(0.1));
            }
        } else {
            // Square corners: a dot is anchored in each corner (both ends of the
            // edge, inset by the radius so it sits snugly in the corner) and the
            // rest are spread evenly between them.
            let bb = frame.border_box;
            let length = match edge {
                Edge::Top | Edge::Bottom => bb.width(),
                Edge::Left | Edge::Right => bb.height(),
            };
            if length <= 0.0 {
                return;
            }
            let dot_center = |along: f64| -> Point {
                match edge {
                    Edge::Top => Point::new(bb.x0 + along, bb.y0 + radius),
                    Edge::Bottom => Point::new(bb.x0 + along, bb.y1 - radius),
                    Edge::Left => Point::new(bb.x0 + radius, bb.y0 + along),
                    Edge::Right => Point::new(bb.x1 - radius, bb.y0 + along),
                }
            };

            let span = length - thickness;
            if span <= 0.0 {
                // Edge too short to fit two dots; place a single centred dot.
                let center = dot_center(length / 2.0);
                path.extend(Circle::new(center, radius).path_elements(0.1));
            } else {
                // Aim for a centre-to-centre spacing of about two dot diameters,
                // then adjust it so the first and last dots land in the corners.
                let gaps = (span / (2.0 * thickness)).round().max(1.0) as usize;
                let spacing = span / gaps as f64;
                for i in 0..=gaps {
                    let center = dot_center(radius + i as f64 * spacing);
                    path.extend(Circle::new(center, radius).path_elements(0.1));
                }
            }
        }

        let clip = frame.border_edge_shape(edge);
        scene.push_clip_layer(Fill::NonZero, self.transform, &clip);
        scene.fill(
            Fill::NonZero,
            self.transform,
            color,
            None,
            &path,
            AntiAliasing::Enabled,
        );
        scene.pop_layer();
    }

    pub(crate) fn draw_table_borders(&self, scene: &mut impl PaintScene) {
        let SpecialElementData::TableRoot(table) = &self.element.special_data else {
            return;
        };
        // Euklid Editor: each piece of a line as the strongest border along it says.
        let Some(lines) = &table.lines else {
            return;
        };
        let grid_info = table.computed_grid_info.borrow();
        let Some(grid) = grid_info.as_ref() else {
            return;
        };
        let (above, _) = table.captions;
        let (rows, columns) = (&grid.rows.positions, &grid.columns.positions);
        if lines.rows == 0 || lines.columns == 0 || rows.len() < above + lines.rows || columns.len() < lines.columns {
            return;
        }
        let y = |row: usize| match row < lines.rows {
            true => rows[above + row].start as f64,
            false => rows[above + row - 1].end as f64,
        };
        // In a table from right to left the first column is the last one.
        let back = columns[0].start > columns[lines.columns - 1].start;
        let x = |column: usize| match (column < lines.columns, back) {
            (true, false) => columns[column].start as f64,
            (false, false) => columns[column - 1].end as f64,
            (true, true) => columns[column].end as f64,
            (false, true) => columns[column - 1].start as f64,
        };
        let k = self.scale;
        let down = |row: usize, column: usize| if row < lines.rows { lines.down(row, column).width } else { 0.0 };
        let corner = |row: usize, column: usize| {
            let above = if row > 0 { down(row - 1, column) } else { 0.0 };
            above.max(down(row, column)) as f64 / 2.0
        };
        // Along the line from and to, across it the middle, whether it runs down, and the line.
        let mut pieces: Vec<(f64, f64, f64, bool, blitz_dom::node::TableLine)> = Vec::new();
        for row in 0..=lines.rows {
            let mut column = 0;
            while column < lines.columns {
                let line = lines.across(row, column);
                let from = column;
                column += 1;
                while column < lines.columns && lines.across(row, column) == line {
                    column += 1;
                }
                let (a, b) = (x(from).min(x(column)), x(from).max(x(column)));
                let (left, right) = if back { (column, from) } else { (from, column) };
                pieces.push((a - corner(row, left), b + corner(row, right), y(row), false, line));
            }
        }
        for column in 0..=lines.columns {
            let mut row = 0;
            while row < lines.rows {
                let line = lines.down(row, column);
                let from = row;
                row += 1;
                while row < lines.rows && lines.down(row, column) == line {
                    row += 1;
                }
                pieces.push((y(from), y(row), x(column), true, line));
            }
        }
        pieces.retain(|p| p.4.width > 0.0);
        pieces.sort_by(|a, b| a.4.width.total_cmp(&b.4.width));
        for (from, to, middle, runs_down, line) in pieces {
            let color = line.color.as_srgb_color();
            if color == Color::TRANSPARENT {
                continue;
            }
            let wide = (line.width as f64 * k).round().max(1.0);
            let start = (middle * k - wide / 2.0).round();
            let (from, to) = ((from * k).round(), (to * k).round());
            let mut stripe = |a: f64, b: f64, from: f64, to: f64| {
                let r = if runs_down { Rect::new(a, from, b, to) } else { Rect::new(from, a, to, b) };
                scene.fill(Fill::NonZero, self.transform, color, None, &r, AntiAliasing::Enabled);
            };
            match line.style {
                BorderStyle::Double if wide >= 3.0 => {
                    let third = (wide / 3.0).round();
                    stripe(start, start + third, from, to);
                    stripe(start + wide - third, start + wide, from, to);
                }
                BorderStyle::Dashed | BorderStyle::Dotted => {
                    let dash = if line.style == BorderStyle::Dotted { wide } else { wide * if wide >= 3.0 * k { 2.0 } else { 3.0 } };
                    let gap = if line.style == BorderStyle::Dotted { wide } else { dash / 2.0 };
                    let count = (((to - from) + gap) / (dash + gap)).round().clamp(1.0, 4000.0);
                    let step = if count > 1.0 { (to - from - dash) / (count - 1.0) } else { 0.0 };
                    for i in 0..count as usize {
                        let a = from + step * i as f64;
                        stripe(start, start + wide, a, (a + dash).min(to));
                    }
                }
                // As Chromium: `inset` is a ridge here and `outset` a groove, each light and dark by halves.
                BorderStyle::Inset | BorderStyle::Outset | BorderStyle::Ridge | BorderStyle::Groove if wide >= 2.0 => {
                    let edge = |light: bool| beveled_edge_color(color, Edge::Top, !light, false);
                    let ridge = matches!(line.style, BorderStyle::Inset | BorderStyle::Ridge);
                    let half = (wide / 2.0).floor();
                    for (a, b, light) in [(start, start + half, ridge), (start + half, start + wide, !ridge)] {
                        let r = if runs_down { Rect::new(a, from, b, to) } else { Rect::new(from, a, to, b) };
                        scene.fill(Fill::NonZero, self.transform, edge(light), None, &r, AntiAliasing::Enabled);
                    }
                }
                _ => stripe(start, start + wide, from, to),
            }
        }
    }

    /// Draw a node's outline as a uniform border around its border box, pushed out by
    /// `outline-offset`. `outline-style: auto` is not painted.
    pub(crate) fn draw_outline(&self, scene: &mut impl PaintScene) {
        let outline = self.style.get_outline();
        let OutlineStyle::BorderStyle(style) = outline.outline_style else {
            return;
        };
        if style.none_or_hidden() {
            return;
        }
        let width = outline.outline_width.0.to_f64_px() * self.scale;
        if width <= 0.0 {
            return;
        }

        let current_color = self.style.clone_color();
        let color = outline
            .outline_color
            .resolve_to_absolute(&current_color)
            .as_srgb_color();
        let offset = outline.outline_offset.to_f64_px() * self.scale;
        let frame = self.frame.outline_as_border(width, offset);
        self.draw_border_frame(scene, &frame, [BorderSide { style, color, of_the_text: outline.outline_color.is_currentcolor() }; 4]);
    }
}
