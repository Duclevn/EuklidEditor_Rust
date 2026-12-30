//! Goes through the lines `tools/reference/pcre.py` writes, and says what each expression finds in its text.
use euklid_core::find::{Finder, Options};
use std::io::BufRead;

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect();
    String::from_utf8_lossy(&b).into_owned()
}

fn main() {
    for l in std::io::stdin().lock().lines() {
        let l = l.unwrap();
        let c: Vec<&str> = l.split('\t').collect();
        let f = Finder::new(&unhex(c[0]), Options { regex: true, whole_word: false, case_sensitive: !c[1].contains('i') });
        match f {
            Err(e) => println!("E {}", e.replace('\n', " ")),
            Ok(f) => {
                let mut out = "M".to_owned();
                let mut n = 0;
                f.each(&unhex(c[2]), |r, c| {
                    out += &format!(" {}-{}", r.start, r.end);
                    for g in 1..c.len() {
                        out.push(',');
                        if let Some(m) = c.get(g) {
                            out += &format!("{}-{}", m.start(), m.end());
                        }
                    }
                    n += 1;
                    n < 300
                });
                println!("{out}");
            }
        }
    }
}
