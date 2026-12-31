//! Euklid Editor: another size for the screen that has a history, as xterm.js and the console host of Windows do it: lines
//! that wrap anew take the blank rows below them before any goes into the history.

use std::cmp::{max, min};
use std::mem;

use crate::grid::row::Row;
use crate::grid::{Dimensions, Grid, GridCell};
use crate::index::{Column, Line};
use crate::term::cell::{Flags, ResetDiscriminant};

/// A row, and a column that may be the one behind the last.
type Place = (usize, usize);

impl<T: GridCell + Default + PartialEq> Grid<T> {
    /// `pull`: rows come back from the history when the screen grows and nothing is blank below the cursor. A console host
    /// knows nothing of the history and says by numbers where its cursor stands, so there the screen has to stay by itself.
    /// `carried`: rows, counted from the first of the history, that come back as where they are afterwards. One that is gone
    /// from the history comes back as less than zero.
    pub fn resize_anew<D>(&mut self, lines: usize, columns: usize, pull: bool, carried: &mut [i64])
    where
        T: ResetDiscriminant<D>,
        D: PartialEq,
    {
        let template = mem::take(&mut self.cursor.template);
        let history = self.history_size();
        let mut rows = self.raw.take_all();
        rows.reverse();

        let place = |c: &crate::grid::Cursor<T>| (c.point.line.0 as usize, c.point.column.0 + usize::from(c.input_needs_wrap));
        let cursor = place(&self.cursor);
        let saved = (self.saved_cursor.point.line.0 as usize, self.saved_cursor.point.column.0);
        let last = rows[history..].iter().rposition(|r| !r.into_iter().all(GridCell::is_blank)).unwrap_or(0);
        let used = max(cursor.0, last) + 1;
        rows.truncate(history + used);
        let full = used >= self.lines;
        let shown = history - self.display_offset;

        let mut places = vec![(history + cursor.0, cursor.1), (history + saved.0, saved.1), (shown, 0), (history, 0)];
        let own = places.len();
        places.extend(carried.iter().map(|r| (max(*r, 0) as usize, 0)));
        let (mut all, first);
        if pull {
            all = reflow(rows, columns, &mut places);
            let from = places[3].0;
            let bottom = all.len().saturating_sub(lines);
            first = min(if full { bottom } else { max(from, bottom) }, places[0].0);
        } else {
            let screen = rows.split_off(history);
            let (above, below): (Vec<usize>, Vec<usize>) = (0..places.len()).partition(|&i| places[i].0 < history);
            let mut old: Vec<Place> = above.iter().map(|&i| places[i]).collect();
            all = reflow(rows, columns, &mut old);
            let mut new: Vec<Place> = below.iter().map(|&i| (places[i].0 - history, places[i].1)).collect();
            let screen = reflow(screen, columns, &mut new);
            for (i, p) in above.into_iter().zip(old) {
                places[i] = p;
            }
            for (i, p) in below.into_iter().zip(new) {
                places[i] = (all.len() + p.0, p.1);
            }
            // The console keeps one screen of rows from the cursor on, and of those with those before it the last ones.
            let kept = min(screen.len(), places[0].0 - all.len() + lines);
            first = all.len() + kept.saturating_sub(lines);
            all.extend(screen);
        }

        // Rows below, or blank ones.
        all.truncate(first + lines);
        all.resize_with(first + lines, || Row::new(columns));
        let gone = first.saturating_sub(self.max_scroll_limit);
        all.drain(..gone);
        let first = first - gone;
        all.reverse();
        for (r, p) in carried.iter_mut().zip(&places[own..]) {
            *r = if *r < 0 { *r } else { p.0 as i64 - gone as i64 };
        }

        let on_screen = |p: Place| (Line(min(p.0.saturating_sub(first + gone), lines - 1) as i32), min(p.1, columns));
        let (line, column) = on_screen(places[0]);
        self.cursor.point.line = line;
        self.cursor.input_needs_wrap = column == columns;
        self.cursor.point.column = Column(min(column, columns - 1));
        let (line, column) = on_screen(places[1]);
        self.saved_cursor.point.line = line;
        self.saved_cursor.point.column = Column(min(column, columns - 1));
        self.display_offset = if self.display_offset == 0 { 0 } else { first.saturating_sub(places[2].0.saturating_sub(gone)) };

        self.lines = lines;
        self.columns = columns;
        self.raw.replace_all(all, lines);
        self.cursor.template = template;
    }
}

/// Whole lines cut into rows of another width. The places move along with their cells.
fn reflow<T: GridCell + Default>(rows: Vec<Row<T>>, columns: usize, places: &mut [Place]) -> Vec<Row<T>> {
    if rows.first().is_none_or(|r| r.len() == columns) {
        return rows;
    }
    let mut out: Vec<Row<T>> = Vec::with_capacity(rows.len());
    let count = rows.len();
    let given = places.to_vec();
    let mut order: Vec<usize> = (0..given.len()).collect();
    order.sort_by_key(|&i| given[i].0);
    let mut next = 0;
    // The places in a row; asked for from the first row to the last.
    let mut places_in = |row: usize| {
        let from = next + order[next..].partition_point(|&i| given[i].0 < row);
        next = from + order[from..].partition_point(|&i| given[i].0 == row);
        order[from..next].to_vec()
    };
    // A place below the last row stays as far from it.
    let mut rows = rows.into_iter().enumerate().peekable();
    while let Some((number, mut row)) = rows.next() {
        let wraps = |r: &Row<T>| r.last().is_some_and(|c| c.flags().contains(Flags::WRAPLINE));
        // Offsets of the places in this line.
        let mut inside: Vec<(usize, usize)> = places_in(number).into_iter().map(|i| (i, given[i].1)).collect();
        let mut cells: Vec<T>;
        if wraps(&row) && rows.peek().is_some() {
            cells = Vec::with_capacity(row.len() * 2);
            let mut at = number;
            loop {
                let more = wraps(&row) && rows.peek().is_some();
                let start = cells.len();
                let mut own = row.front_split_off(row.len());
                if more {
                    if let Some(c) = own.last_mut() {
                        c.flags_mut().remove(Flags::WRAPLINE);
                    }
                    if own.last().is_some_and(|c| c.flags().contains(Flags::LEADING_WIDE_CHAR_SPACER)) {
                        own.pop();
                    }
                }
                let wide = own.len();
                cells.append(&mut own);
                if at != number {
                    inside.extend(places_in(at).into_iter().map(|i| (i, start + min(given[i].1, wide))));
                } else {
                    inside.iter_mut().for_each(|p| p.1 = min(p.1, wide));
                }
                if !more {
                    break;
                }
                (at, row) = rows.next().unwrap();
            }
        } else {
            // Most lines fit as they are.
            if inside.is_empty() {
                match row.shrink(columns) {
                    None => {
                        row.grow(columns);
                        out.push(row);
                        continue;
                    }
                    Some(mut rest) => row.append(&mut rest),
                }
            }
            let wide = row.len();
            cells = row.front_split_off(wide);
        }
        let written = cells.iter().rposition(|c| !c.is_blank()).map_or(0, |i| i + 1);
        let end = inside.iter().filter(|p| p.0 < 2).map(|p| p.1).fold(written, max);
        // Blank cells with a color stay where they are seen, but do not make rows.
        cells.truncate(if end <= columns { columns } else { end });
        let total = cells.len();
        let top = out.len();
        let mut starts = vec![];
        let mut done = 0;
        let mut cells = cells.into_iter();
        let mut half: Option<T> = None;
        loop {
            starts.push(done);
            let mut own: Vec<T> = Vec::with_capacity(columns);
            own.extend(half.take());
            own.extend(cells.by_ref().take(columns - own.len()));
            // A wide character without room for its second half goes to the next row.
            if columns > 1 && own.len() == columns && own[columns - 1].flags().contains(Flags::WIDE_CHAR) {
                half = own.pop();
                let mut spacer = T::default();
                spacer.flags_mut().insert(Flags::LEADING_WIDE_CHAR_SPACER);
                own.push(spacer);
                done += columns - 1;
            } else {
                done += own.len();
            }
            let wrapped = done < total;
            let occupied = own.len();
            own.resize_with(columns, T::default);
            let mut r = Row::from_vec(own, occupied);
            if wrapped {
                if let Some(c) = r.last_mut() {
                    c.flags_mut().insert(Flags::WRAPLINE);
                }
            }
            out.push(r);
            if !wrapped {
                break;
            }
        }
        for (i, offset) in inside {
            let offset = min(offset, total.max(offset.min(columns)));
            let k = starts.partition_point(|s| *s <= offset).max(1) - 1;
            places[i] = (top + k, offset - starts[k]);
        }
    }
    for (p, g) in places.iter_mut().zip(&given) {
        if g.0 >= count {
            *p = (out.len() + g.0 - count, g.1);
        }
    }
    out
}
