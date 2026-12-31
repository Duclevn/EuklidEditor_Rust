//! The class of each byte of a list of files, to compare with the original's lexers (`tools/reference/colours.py`).
//! `classes LIST OUT`: LIST has lines "language<TAB>path"; OUT gets, for each, the length (8 bytes) and a letter per byte.
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2]).unwrap());
    let mut tokens = vec![];
    for entry in std::fs::read_to_string(&args[1]).unwrap().lines() {
        let (id, path) = entry.split_once('\t').unwrap();
        let text = std::fs::read(path).unwrap();
        let lexer = euklid_syntax::lexer(id).unwrap();
        let mut classes = vec![b'A'; text.len()];
        let (mut state, mut at) = (Default::default(), 0);
        let lines: Vec<&[u8]> = text.split_inclusive(|&b| b == b'\n').collect();
        for (n, whole) in lines.iter().enumerate() {
            let line = whole.strip_suffix(b"\n").unwrap_or(whole);
            let ahead = |k: usize| lines.get(n + k).map(|l| l.to_vec());
            state = lexer.line_before(state, line.strip_suffix(b"\r").unwrap_or(line), &ahead, &mut tokens).next;
            for t in &tokens {
                classes[at + t.start as usize..at + t.end as usize].fill(b'A' + t.class as u8);
            }
            at += whole.len();
        }
        out.write_all(&(classes.len() as i64).to_le_bytes()).unwrap();
        out.write_all(&classes).unwrap();
    }
}
