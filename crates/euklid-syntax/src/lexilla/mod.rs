//! Lexers translated from Lexilla 5.4, the lexers of 1.1.1, so that each letter gets the colour it had there. The numbers
//! of the styles are Lexilla's own; `keywords/styles.tsv` and `hand` say which colour each has, as the original's tables do.
//!
//! Lexilla: Copyright 1998-2021 by Neil Hodgson and the authors named in its files. Its licence is in `LICENSE` here.
//!
//! Lexilla walks over a whole document; these go over one line and hand on a `State`. `Cx` is its `StyleContext` for a line:
//! after the last letter there is one more step, at the line's end, where `ch` is a line feed.

mod asm;
mod back;
mod bash;
mod batch;
mod cmake;
mod coffeescript;
mod cpp;
mod css;
mod d;
pub(crate) mod folds;
mod fortran;
mod html;
mod json;
mod lines;
mod lua;
mod markdown;
mod pascal;
mod perl;
mod powershell;
mod python;
mod ruby;
mod rust;
mod sql;
mod tcl;
mod tex;
mod toml;
mod verilog;
mod vhdl;

use crate::{Class, Lexer, Scan, State};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

pub(crate) type Styles = [Class; 256];
pub(crate) type Run = fn(&Lexer, State, &mut Cx) -> State;

/// The lexer of a language, one of `IDS`.
pub(crate) fn run(id: &str) -> Run {
    match id {
        "assembly" => asm::line,
        "batch" => batch::line,
        "cmake" => cmake::line,
        "coffeescript" => coffeescript::line,
        "cpp" | "csharp" | "dart" | "go" | "groovy" | "java" | "javascript" | "kotlin" | "scala" | "swift" | "typescript" => cpp::line,
        "css" | "less" | "scss" => css::line,
        "d" => d::line,
        "diff" => lines::diff,
        "dockerfile" | "shellscript" => bash::line,
        "fortran" => fortran::free,
        "fortran77" => fortran::fixed,
        "html" | "php" | "svg" | "xml" => html::line,
        "ini" | "properties" => lines::props,
        "json" => json::line,
        "lua" => lua::line,
        "makefile" => lines::make,
        "markdown" => markdown::line,
        "pascal" => pascal::line,
        "perl" => perl::line,
        "po" => lines::po,
        "powershell" => powershell::line,
        "python" => python::line,
        "ruby" => ruby::line,
        "rust" => rust::line,
        "sql" => sql::line,
        "tcl" => tcl::line,
        "tex" => tex::line,
        "verilog" => verilog::line,
        "vhdl" => vhdl::line,
        "toml" => toml::line,
        "yaml" => lines::yaml,
        _ => unreachable!("{id} is in IDS"),
    }
}

/// How many lines ahead a lexer or its folder looks.
pub(crate) fn reach(id: &str) -> usize {
    match id {
        "css" | "html" | "less" | "php" | "scss" | "svg" | "vhdl" | "xml" => 200,
        "ruby" => 64,
        "po" => 60,
        "pascal" | "fortran" | "fortran77" => 40,
        _ => 0,
    }
}

/// The colours the original gives by hand, before its general table.
fn hand(id: &str) -> Option<&'static [(Class, &'static [u8])]> {
    use Class::*;
    Some(match id {
        // Text inside an f-string has no colour there; here it has the one of other strings.
        "python" => &[
            (Comment, &[1]), (Keyword, &[5]), (Type, &[8]), (Function, &[9]), (Variable, &[11]), (Operator, &[10]), (Meta, &[15]),
            (String, &[3, 4, 6, 7, 16, 17, 18, 19]), (Number, &[2]),
        ],
        // Addresses, escapes and prefixes inside strings have no colour there; here they stay strings.
        "json" => &[
            (String, &[2, 3, 5, 9, 10]), (Property, &[4]), (Boolean, &[11, 12]), (Number, &[1]), (Comment, &[6, 7]), (Operator, &[8]),
            (Error, &[13]),
        ],
        "yaml" => &[
            (Comment, &[1]), (Keyword, &[3]), (Number, &[4]), (Link, &[5]), (String, &[7]), (Error, &[8]), (Property, &[2]),
            (Operator, &[9]), (Meta, &[6]),
        ],
        "cpp" | "csharp" | "dart" | "go" | "groovy" | "java" | "javascript" | "kotlin" | "scala" | "swift" | "typescript" => cpp::COLOURS,
        "html" | "php" | "svg" | "xml" => html::COLOURS,
        "markdown" => &[
            (Heading, &[6, 7, 8, 9, 10, 11]), (Link, &[18]), (String, &[19, 20, 21]), (Meta, &[1]), (Keyword, &[2, 3]),
            (Operator, &[17]), (Comment, &[15]),
        ],
        _ => return None,
    })
}

pub(crate) fn styles(id: &str) -> Styles {
    let mut all = [Class::Text; 256];
    let known = hand(id);
    if let Some(h) = known {
        for (class, numbers) in h {
            for &n in *numbers {
                all[n as usize] = *class;
            }
        }
    }
    for line in include_str!("../../keywords/styles.tsv").lines() {
        let mut p = line.split('\t');
        if known.is_some() || p.next() != Some(id) {
            continue;
        }
        let (Some(n), Some(token)) = (p.next().and_then(|n| n.parse::<u8>().ok()), p.next()) else { continue };
        if let Some(c) = Class::all().find(|c| c.token() == Some(token)) {
            all[n as usize] = c;
        }
    }
    // Strings that the original's tables do not know: c"..." and '''...''' over lines.
    match id {
        "rust" => all[24..=25].fill(Class::String),
        "pascal" => all[15] = Class::String,
        "javascript" | "typescript" | "groovy" => all[14] = Class::String,
        _ => {}
    }
    all
}

/// Walks over one line; see the head of this file.
pub(crate) struct Cx<'s, 'l> {
    pub line: &'l [u8],
    pub i: usize,
    /// The style of the letters since `seg`.
    pub st: u8,
    pub seg: usize,
    /// The style of each letter and of the line feed, for the folder.
    pub sty: Vec<u8>,
    /// What the line opens less what it closes, where its lexer knows.
    pub net: i32,
    pub ended: bool,
    scan: &'s mut Scan<'l>,
    pub map: &'s Styles,
    /// The lines after this one, from 1.
    pub ahead: &'s dyn Fn(usize) -> Option<Vec<u8>>,
}

impl<'s, 'l> Cx<'s, 'l> {
    pub fn new(scan: &'s mut Scan<'l>, map: &'s Styles, ahead: &'s dyn Fn(usize) -> Option<Vec<u8>>) -> Self {
        Cx { line: scan.line, i: 0, st: 0, seg: 0, sty: vec![0; scan.line.len() + 1], net: 0, ended: false, scan, map, ahead }
    }
    pub fn len(&self) -> usize {
        self.line.len()
    }
    pub fn at(&self, k: isize) -> u8 {
        self.get(self.i as isize + k)
    }
    /// The letter at a place in the line; the line feed after it; nothing beyond.
    pub fn get(&self, p: isize) -> u8 {
        match usize::try_from(p) {
            Ok(p) if p < self.line.len() => self.line[p],
            Ok(p) if p == self.line.len() => b'\n',
            Err(_) if p == -1 => b'\n',
            _ => 0,
        }
    }
    pub fn ch(&self) -> u8 {
        self.at(0)
    }
    pub fn next(&self) -> u8 {
        self.at(1)
    }
    pub fn prev(&self) -> u8 {
        self.at(-1)
    }
    pub fn more(&self) -> bool {
        self.i <= self.line.len()
    }
    pub fn at_start(&self) -> bool {
        self.i == 0
    }
    pub fn at_end(&self) -> bool {
        self.i >= self.line.len()
    }
    pub fn is(&self, s: &str) -> bool {
        self.line.get(self.i..).is_some_and(|l| l.starts_with(s.as_bytes()))
    }
    pub fn fwd(&mut self, n: usize) {
        self.i = (self.i + n).min(self.line.len() + 1);
    }
    /// What was passed gets the style so far; from here on it is `st`.
    pub fn set(&mut self, st: u8) {
        self.to(self.i, self.st);
        self.st = st;
    }
    pub fn fwd_set(&mut self, st: u8) {
        self.fwd(1);
        self.set(st);
    }
    /// Colours up to `end`, not with it (`ColourTo(end - 1, style)`).
    pub fn to(&mut self, end: usize, style: u8) {
        let end = end.min(self.line.len());
        if end > self.seg {
            self.scan.token(self.seg, end, self.map[style as usize]);
            self.sty[self.seg..end].fill(style);
            self.seg = end;
        }
    }
    /// A token of another lexer.
    pub fn colour(&mut self, start: usize, end: usize, class: Class) {
        self.scan.token(start, end, class);
    }
    /// The line feed has the style that was reached, unless its lexer has said so itself.
    pub fn end_style(&mut self) {
        if let Some(last) = self.sty.last_mut().filter(|_| !self.ended) {
            *last = self.st;
        }
    }
    pub fn rest(&mut self, style: u8) {
        self.to(self.line.len(), style);
    }
    /// The letters since the style began.
    pub fn word(&self) -> &'l [u8] {
        &self.line[self.seg..self.i.clamp(self.seg, self.line.len())]
    }
}

pub(crate) fn keep(state: u8) -> State {
    State { mode: state, ..Default::default() }
}

/// States too large for `State`: each is held once and known by its number.
static HELD: LazyLock<Mutex<(HashMap<Arc<[u8]>, u32>, Vec<Arc<[u8]>>)>> = LazyLock::new(Default::default);

pub(crate) fn hold(bytes: &[u8]) -> u32 {
    if bytes.is_empty() {
        return 0;
    }
    let mut held = HELD.lock().unwrap();
    if let Some(&n) = held.0.get(bytes) {
        return n;
    }
    let kept: Arc<[u8]> = bytes.into();
    held.1.push(kept.clone());
    let n = held.1.len() as u32;
    held.0.insert(kept, n);
    n
}
pub(crate) fn held(n: u32) -> Arc<[u8]> {
    if n == 0 {
        return Arc::new([]);
    }
    HELD.lock().unwrap().1.get(n as usize - 1).cloned().unwrap_or_default()
}

// ---- Letters, as Lexilla's CharacterSet.h has them ----

pub(crate) fn space(c: u8) -> bool {
    c == b' ' || (9..=13).contains(&c)
}
pub(crate) fn blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}
pub(crate) fn digit(c: u8) -> bool {
    c.is_ascii_digit()
}
pub(crate) fn alnum(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}
pub(crate) fn operator(c: u8) -> bool {
    b"%^&*()-+=|{}[]:;<>,/?!.~".contains(&c)
}
pub(crate) fn lowered(w: &[u8]) -> Vec<u8> {
    w.to_ascii_lowercase()
}

/// How many bytes a letter has, by its first one.
pub(crate) fn utf8_len(b: u8) -> usize {
    match b {
        0..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}
