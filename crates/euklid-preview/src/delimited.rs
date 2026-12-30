//! CSV and TSV: rows of cells, as 1.1.1 read them.

pub const MAX_ROWS: usize = 10_000;
pub const MAX_COLUMNS: usize = 100;
pub const MAX_CELL: usize = 64 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub rows: usize,
    pub columns: usize,
    /// Bytes of one cell.
    pub cell: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self { rows: MAX_ROWS, columns: MAX_COLUMNS, cell: MAX_CELL }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub separator: char,
    /// The first one is the heading.
    pub rows: Vec<Vec<String>>,
    /// All rows of the text, also those past the limit.
    pub total: usize,
    pub cut_rows: bool,
    pub cut_columns: bool,
    pub cut_cells: bool,
}

/// What stands most often outside quotes in the first lines: a comma, a semicolon, a bar or a tab.
pub fn separator_of(text: &str) -> char {
    let mut best = (0, ',');
    for s in [',', ';', '|', '\t'] {
        let score: usize = text[..text.floor_char_boundary(32768)]
            .split('\n')
            .take(20)
            .map(|line| {
                let mut quoted = false;
                line.chars()
                    .filter(|c| {
                        quoted ^= *c == '"';
                        !quoted && *c == s
                    })
                    .count()
            })
            .sum();
        if score > best.0 {
            best = (score, s);
        }
    }
    best.1
}

fn is_blank(row: &[String]) -> bool {
    row.len() <= 1 && row.first().is_none_or(|c| c.is_empty())
}

/// How many rows follow. Blank ones at the very end are none.
fn count_rows(text: &str, separator: char) -> usize {
    let (mut rows, mut blank) = (0, 0);
    let (mut quoted, mut empty, mut start) = (false, true, true);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if quoted {
            if c == '"' && it.next_if_eq(&'"').is_none() {
                quoted = false;
            }
            continue;
        }
        if c == '\n' {
            if empty {
                blank += 1;
            } else {
                rows += blank + 1;
                blank = 0;
            }
            (empty, start) = (true, true);
            continue;
        }
        quoted = c == '"' && start;
        start = c == separator;
        empty &= c == '\r';
    }
    if empty { rows } else { rows + blank + 1 }
}

fn shorten(cell: &mut String, most: usize) -> bool {
    if cell.len() <= most {
        return false;
    }
    let mark = if most >= 3 { "…" } else { "" };
    cell.truncate(cell.floor_char_boundary(most - mark.len()));
    cell.push_str(mark);
    true
}

pub fn parse(text: &str, separator: char, limits: Limits) -> Sheet {
    let mut s = Sheet { separator, ..Default::default() };
    let (mut row, mut cell, mut quoted, mut skipped) = (vec![], String::new(), false, 0);
    let end_cell = |s: &mut Sheet, row: &mut Vec<String>, cell: &mut String| {
        s.cut_cells |= shorten(cell, limits.cell);
        if row.len() >= limits.columns {
            s.cut_columns = true;
            cell.clear();
        } else {
            row.push(std::mem::take(cell));
        }
    };
    // False when no more rows are taken; then the rest is only counted.
    let end_row = |s: &mut Sheet, row: &mut Vec<String>, skipped: &mut usize, next: usize| {
        if s.rows.len() < limits.rows {
            s.rows.push(std::mem::take(row));
            return true;
        }
        let later = count_rows(&text[next..], separator);
        if later > 0 || !is_blank(row) {
            s.cut_rows = true;
            *skipped = 1 + later;
        }
        false
    };
    let mut it = text.char_indices().peekable();
    let mut whole = true;
    while let Some((i, c)) = it.next() {
        if quoted {
            match c {
                '"' if it.next_if(|n| n.1 == '"').is_some() => cell.push('"'),
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == separator => end_cell(&mut s, &mut row, &mut cell),
            '\n' => {
                if cell.ends_with('\r') {
                    cell.pop();
                }
                end_cell(&mut s, &mut row, &mut cell);
                if !end_row(&mut s, &mut row, &mut skipped, i + 1) {
                    whole = false;
                    break;
                }
            }
            c => cell.push(c),
        }
    }
    if whole && (!cell.is_empty() || !row.is_empty() || text.ends_with(separator)) {
        end_cell(&mut s, &mut row, &mut cell);
        end_row(&mut s, &mut row, &mut skipped, text.len());
    }
    // Empty lines after the last row are no rows.
    while !s.cut_rows && s.rows.last().is_some_and(|r| is_blank(r)) {
        s.rows.pop();
    }
    s.total = s.rows.len() + skipped;
    s
}

/// `12345` as `12,345`.
pub fn counted(n: usize) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Sheet {
    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }
    /// `3 rows × 4 columns · comma-separated`; the heading is not counted.
    pub fn summary(&self) -> String {
        let (rows, columns) = (self.total.saturating_sub(1), self.columns());
        let many = |n: usize, one: &str| format!("{} {one}{}", counted(n), if n == 1 { "" } else { "s" });
        let by = match self.separator {
            ',' => "comma".into(),
            ';' => "semicolon".into(),
            '|' => "pipe".into(),
            '\t' => "tab".into(),
            c => format!("\"{c}\""),
        };
        format!("{} × {} · {by}-separated", many(rows, "row"), many(columns, "column"))
    }
    /// What is left out; nothing when all is there.
    pub fn notice(&self, l: Limits) -> String {
        let mut notes = vec![];
        if self.cut_rows {
            notes.push(format!("Showing the first {} of {} rows.", counted(self.rows.len().saturating_sub(1)), counted(self.total - 1)));
        }
        if self.cut_columns {
            notes.push(format!("Columns after the first {} are not shown.", counted(l.columns)));
        }
        if self.cut_cells {
            let size = if l.cell >= 1024 && l.cell.is_multiple_of(1024) { format!("{} KiB", l.cell / 1024) } else { format!("{} bytes", l.cell) };
            notes.push(format!("Cells longer than {size} are shortened (…)."));
        }
        if !notes.is_empty() {
            notes.push("The editor has the full file.".into());
        }
        notes.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Limits = Limits { rows: 100, columns: 20, cell: 1024 };
    fn l(rows: usize, columns: usize, cell: usize) -> Limits {
        Limits { rows, columns, cell }
    }
    fn rows(t: &str, s: char) -> Vec<Vec<String>> {
        parse(t, s, WIDE).rows
    }

    #[test]
    fn separators() {
        assert_eq!(separator_of("a\tb\n1\t2"), '\t');
        assert_eq!(separator_of("a;b;c\n1;2;3"), ';');
        assert_eq!(separator_of("Mã;Giá\n1;1,5\n2;2,5"), ';');
        assert_eq!(separator_of("\"a;b;c\"\nx"), ',');
        assert_eq!(separator_of("plain text"), ',');
        assert_eq!(separator_of(""), ',');
        assert_eq!(separator_of(&"é;".repeat(20000)), ';');
    }

    #[test]
    fn quotes_and_line_breaks() {
        assert_eq!(rows("name,notes\n\"A\",\"line 1\nline 2\"\n", ','), [["name", "notes"], ["A", "line 1\nline 2"]]);
        assert_eq!(rows("a,\"say \"\"hi\"\"\"\r\n1,2\r\n", ','), [["a", "say \"hi\""], ["1", "2"]]);
        assert_eq!(rows("a\n1\n\n2\n\n", ','), [["a"], ["1"], [""], ["2"]]);
        assert_eq!(rows("a,b\n1,", ','), [["a", "b"], ["1", ""]]);
        // A quote inside a word is a letter.
        assert_eq!(rows("5\" pipe,x\n", ','), [["5\" pipe", "x"]]);
        assert!(rows("", ',').is_empty());
    }

    #[test]
    fn limits_and_counts() {
        let mut t = String::from("id,name,city");
        for i in 1..=10000 {
            t += &format!("\n{i},\"name {i}\",\"line\nbreak\"");
        }
        let d = Limits::default();
        let s = parse(&(t.clone() + "\n"), ',', d);
        assert_eq!((s.rows.len(), s.total), (10000, 10001));
        assert!(s.cut_rows && !s.cut_columns && !s.cut_cells);
        assert_eq!(s.notice(d), "Showing the first 9,999 of 10,000 rows. The editor has the full file.");
        assert_eq!(s.summary(), "10,000 rows × 3 columns · comma-separated");
        let exact = &t[..t.rfind("\n10000").unwrap()];
        for t in [exact.to_owned(), format!("{exact}\n")] {
            let s = parse(&t, ',', d);
            assert!(!s.cut_rows && s.total == 10000 && s.notice(d).is_empty());
        }
        assert_eq!(parse("a,b,c\n1,2,3\n", ',', l(10, 2, 1024)).notice(l(10, 2, 1024)), "Columns after the first 2 are not shown. The editor has the full file.");
        assert_eq!(parse("a\n123456789\n", ',', l(10, 2, 4)).notice(l(10, 2, 4)), "Cells longer than 4 bytes are shortened (…). The editor has the full file.");
        assert_eq!(parse("a\n1", ',', l(1, 1, 65536)).notice(d), "Showing the first 0 of 1 rows. The editor has the full file.");
    }

    #[test]
    fn summaries_and_empty_lines_at_the_end() {
        let s = parse("a,b,c,d\n1,2,3,4\n5,6,7,8\n9,10,11,12\n\n\r\n\n", ',', WIDE);
        assert_eq!((s.rows.len(), s.total, s.summary().as_str()), (4, 4, "3 rows × 4 columns · comma-separated"));
        assert_eq!(parse("a;b\n1;2\n", ';', WIDE).summary(), "1 row × 2 columns · semicolon-separated");
        assert_eq!(parse("a|b\n", '|', WIDE).summary(), "0 rows × 2 columns · pipe-separated");
        assert_eq!(parse("only\n", '\t', WIDE).summary(), "0 rows × 1 column · tab-separated");
        let full = parse("h\n1\n2\n\n\n", ',', l(3, 20, 1024));
        assert!(!full.cut_rows && full.total == 3);
        let cut = parse("h\n1\n2\n\n3\n\n", ',', l(3, 20, 1024));
        assert!(cut.cut_rows && cut.total == 5);
    }

    #[test]
    fn a_long_cell_ends_between_letters() {
        for value in ["abcdefgh", "😀😀😀", "Đường Lê Lợi"] {
            for most in [0, 1, 2, 3, 4, 7, 8] {
                let s = parse(&format!("value\n{value}\n"), ',', l(2, 1, most));
                let c = s.rows.get(1).map_or("", |r| &r[0]);
                assert!(c.len() <= most);
                assert_eq!(c == value, value.len() <= most);
                assert_eq!(c.ends_with('…'), value.len() > most && most >= 3);
            }
        }
        for most in [5, 6] {
            assert_eq!(parse("value\n😀x\n", ',', l(2, 1, most)).rows[1][0], "😀x");
        }
    }

    #[test]
    fn hostile_texts() {
        assert!(parse(&"\"".repeat(2 << 20), ',', l(100, 10, 1024)).rows.len() <= 100);
        assert!(parse(&",".repeat(200_000), ',', l(100, 10, 1024)).cut_columns);
        assert_eq!(parse(&"\n".repeat(2 << 20), ',', Limits::default()).total, 0);
    }
}
