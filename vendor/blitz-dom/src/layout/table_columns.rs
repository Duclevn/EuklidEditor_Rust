//! Euklid Editor: how wide the columns of a table are (CSS Tables 3, 4.5, the way Chromium does it). A grid gives what
//! is left over to each column alike and lets the narrow ones reach their full width first; a table goes by how much
//! each column holds.

/// The width that a cell or a `<col>` asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Wish {
    #[default]
    None,
    /// With padding and border.
    Length(f32),
    Percent(f32),
}

/// What a cell needs, from its narrowest to its widest.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Need {
    pub column: usize,
    pub span: usize,
    pub least: f32,
    pub most: f32,
    pub wish: Wish,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Column {
    pub least: f32,
    pub most: f32,
    pub set: bool,
    pub percent: Option<f32>,
}

impl Column {
    fn take(&mut self, least: f32, most: f32, wish: Wish) {
        let (set, percent) = match wish {
            Wish::None => (false, None),
            Wish::Length(_) => (true, None),
            Wish::Percent(p) => (false, Some(p)),
        };
        self.least = self.least.max(least);
        self.most = match (self.set, set) {
            (true, false) => self.most.max(least),
            (false, true) => most,
            _ => self.most.max(most),
        }
        .max(self.least);
        self.set |= set;
        if let Some(p) = percent {
            self.percent = Some(self.percent.map_or(p, |q| q.max(p)));
        }
    }
}

/// The columns, from what their cells need. `gap` is what stands between two of them.
pub(crate) fn columns(count: usize, own: &[Wish], needs: &mut [Need], gap: f32) -> Vec<Column> {
    let mut all = vec![Column::default(); count];
    for (column, wish) in all.iter_mut().zip(own) {
        let most = if let Wish::Length(w) = wish { *w } else { 0.0 };
        column.take(0.0, most, *wish);
    }
    // The narrow cells first, then the ones across two columns, across three …
    needs.sort_by_key(|n| n.span);
    for n in needs.iter() {
        let end = (n.column + n.span).min(count);
        if n.column >= end {
            continue;
        }
        let part = &mut all[n.column..end];
        if let [one] = part {
            one.take(n.least, n.most, n.wish);
            continue;
        }
        let gaps = gap * (part.len() - 1) as f32;
        if let Wish::Percent(p) = n.wish {
            let left = p - part.iter().filter_map(|c| c.percent).sum::<f32>();
            let free: Vec<usize> = (0..part.len()).filter(|&i| part[i].percent.is_none()).collect();
            let sum: f32 = free.iter().map(|&i| part[i].most).sum();
            if left > 0.0 {
                for &i in &free {
                    let share = if sum > 0.0 { part[i].most / sum } else { 1.0 / free.len() as f32 };
                    part[i].percent = Some(left * share);
                }
            }
        }
        for (least, column) in share(n.least - gaps, part).into_iter().zip(part.iter_mut()) {
            column.least = column.least.max(least);
            column.most = column.most.max(column.least);
        }
        for (most, column) in share(n.most - gaps, part).into_iter().zip(part.iter_mut()) {
            column.most = column.most.max(most);
        }
    }
    all
}

/// The least and the most that all columns together take, without the gaps.
pub(crate) fn limits(columns: &[Column]) -> (f32, f32) {
    let least = columns.iter().map(|c| c.least).sum();
    let most: f32 = columns.iter().map(|c| c.most).sum();
    let percent = columns.iter().filter_map(|c| c.percent).sum::<f32>().min(1.0);
    let rest: f32 = columns.iter().filter(|c| c.percent.is_none()).map(|c| c.most).sum();
    let mut wide = most;
    for c in columns {
        if let Some(p) = c.percent.filter(|p| *p > 0.0) {
            wide = wide.max(c.most / p);
        }
    }
    if percent > 0.0 && rest > 0.0 {
        wide = wide.max(if percent < 1.0 { rest / (1.0 - percent) } else { 1.0e6 });
    }
    (least, wide.min(1.0e6))
}

/// The width of each column when together they are `target` wide.
pub(crate) fn share(target: f32, columns: &[Column]) -> Vec<f32> {
    let mut left = 1.0f32;
    let percents: Vec<Option<f32>> = columns
        .iter()
        .map(|c| {
            c.percent.map(|p| {
                let p = p.min(left);
                left -= p;
                (p * target).max(c.least)
            })
        })
        .collect();
    let sum = |f: &dyn Fn(usize) -> f32| (0..columns.len()).map(f).sum::<f32>();
    let least = |i: usize| columns[i].least;
    let with_percents = |i: usize| percents[i].unwrap_or(columns[i].least);
    let with_lengths = |i: usize| percents[i].unwrap_or(if columns[i].set { columns[i].most } else { columns[i].least });
    let most = |i: usize| percents[i].unwrap_or(columns[i].most);
    let between = |from: &dyn Fn(usize) -> f32, to: &dyn Fn(usize) -> f32| -> Vec<f32> {
        let (a, b) = (sum(from), sum(to));
        let part = if b > a { ((target - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
        (0..columns.len()).map(|i| from(i) + (to(i) - from(i)) * part).collect()
    };
    if target < sum(&with_percents) {
        return between(&least, &with_percents);
    }
    if target < sum(&with_lengths) {
        return between(&with_percents, &with_lengths);
    }
    if target < sum(&most) {
        return between(&with_lengths, &most);
    }
    // More than they need: it goes to the columns that ask for nothing, else to those with a length, else to all.
    let over = target - sum(&most);
    let free: Vec<usize> = (0..columns.len()).filter(|&i| !columns[i].set && percents[i].is_none()).collect();
    let set: Vec<usize> = (0..columns.len()).filter(|&i| columns[i].set && percents[i].is_none()).collect();
    let takers = if !free.is_empty() {
        free
    } else if !set.is_empty() {
        set
    } else {
        (0..columns.len()).collect()
    };
    let weight = |i: usize| percents[i].unwrap_or(columns[i].most);
    let all: f32 = takers.iter().map(|&i| weight(i)).sum();
    let mut widths: Vec<f32> = (0..columns.len()).map(most).collect();
    for &i in &takers {
        widths[i] += over * if all > 0.0 { weight(i) / all } else { 1.0 / takers.len() as f32 };
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(column: usize, span: usize, least: f32, most: f32, wish: Wish) -> Need {
        Need { column, span, least, most, wish }
    }

    #[test]
    fn what_is_left_goes_by_what_a_column_holds() {
        let c = columns(3, &[], &mut [need(0, 1, 20.0, 60.0, Wish::None), need(1, 1, 30.0, 30.0, Wish::None), need(2, 1, 10.0, 10.0, Wish::None)], 0.0);
        assert_eq!(limits(&c), (60.0, 100.0));
        assert_eq!(share(200.0, &c), [120.0, 60.0, 20.0]);
        assert_eq!(share(80.0, &c), [40.0, 30.0, 10.0]);
        assert_eq!(share(10.0, &c), [20.0, 30.0, 10.0]);
    }

    #[test]
    fn lengths_and_percentages_come_first() {
        let c = columns(3, &[Wish::Length(50.0)], &mut [need(0, 1, 5.0, 90.0, Wish::None), need(1, 1, 5.0, 10.0, Wish::Percent(0.5)), need(2, 1, 5.0, 10.0, Wish::None)], 0.0);
        assert_eq!(share(200.0, &c), [50.0, 100.0, 50.0]);
        assert_eq!(limits(&c).1, 120.0);
        let c = columns(2, &[], &mut [need(0, 1, 5.0, 100.0, Wish::Length(100.0)), need(1, 1, 5.0, 300.0, Wish::Length(300.0))], 0.0);
        assert_eq!(share(800.0, &c), [200.0, 600.0]);
    }

    #[test]
    fn a_cell_across_columns_widens_them() {
        let mut needs = [need(0, 2, 100.0, 210.0, Wish::None), need(0, 1, 10.0, 20.0, Wish::None), need(1, 1, 10.0, 80.0, Wish::None)];
        let c = columns(2, &[], &mut needs, 10.0);
        assert_eq!((c[0].least + c[1].least).round(), 90.0);
        assert_eq!((c[0].most.round(), c[1].most.round()), (40.0, 160.0));
        assert!(share(0.0, &columns(0, &[], &mut [], 0.0)).is_empty());
        assert_eq!(share(90.0, &[Column::default(); 3]), [30.0; 3]);
    }
}
