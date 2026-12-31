//! The regions that fold in a list of files, to compare with the original's (`tools/reference/folds.py`).
//! `folds LIST OUT`: LIST has lines "language<TAB>path"; OUT gets, for each, the number of lines and for each line the last
//! line of the region it heads, or 0, and the level of a line that heads one (all 4 bytes).
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2]).unwrap());
    for entry in std::fs::read_to_string(&args[1]).unwrap().lines() {
        let (id, path) = entry.split_once('\t').unwrap();
        let mut d = euklid_edit::Document::new(&String::from_utf8_lossy(&std::fs::read(path).unwrap()));
        d.set_language(euklid_core::languages::by_id(id).unwrap());
        while d.idle() {}
        let count = euklid_core::line_commands::TextView::line_count(d.buffer());
        let mut found = vec![(0u32, 0i32); count];
        for (line, level) in d.fold_heads() {
            found[line] = (d.fold_end(line).unwrap_or(0) as u32, level);
        }
        out.write_all(&(count as u32).to_le_bytes()).unwrap();
        for (end, level) in found {
            out.write_all(&end.to_le_bytes()).unwrap();
            out.write_all(&level.to_le_bytes()).unwrap();
        }
    }
}
