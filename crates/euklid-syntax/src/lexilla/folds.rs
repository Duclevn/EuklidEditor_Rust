//! How a line folds: what it opens and closes, by the rules of Lexilla's folders with the settings of 1.1.1. Lexilla gives
//! each line a level; here a line has what it adds to the level so far, so that an edit changes only its own line. Where a
//! folder asks for the level itself (none falls below the ground), that level goes along with the state.

use super::{Cx, alnum, blank, digit, space};
use crate::{Fold, Lexer};

pub(crate) type Folder = fn(&Lexer, &Cx, &mut u32) -> Fold;

/// What comes after the last line feed of a text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Last {
    /// A blank line, part of what is above it.
    Blank,
    /// An ordinary line on the level reached.
    Level,
    /// A line on the ground.
    Ground,
    /// The same, also for a last line with something in it.
    AllGround,
}

pub(crate) fn of(id: &str) -> Option<(Folder, Last)> {
    use Last::*;
    Some(match id {
        "assembly" => (asm, Blank),
        "cmake" => (cmake, Level),
        "cpp" | "csharp" | "dart" | "go" | "groovy" | "java" | "javascript" | "kotlin" | "scala" | "swift" | "typescript" => (cpp, Blank),
        "css" | "less" | "scss" => (|_, c, _| brackets(c, 5, b"{", b"}"), Level),
        "d" => (|_, c, _| brackets(c, 13, b"{", b"}"), Ground),
        "diff" => (diff, Ground),
        "dockerfile" | "shellscript" => (bash, Level),
        "fortran" => (|_, c, k| fortran(c, k, false), AllGround),
        "fortran77" => (|_, c, k| fortran(c, k, true), AllGround),
        "html" | "php" | "svg" | "xml" => (|_, c, _| c.rel(0, c.net), Level),
        "tcl" => (|_, c, _| c.rel(0, c.net), Blank),
        "ini" | "properties" => (props, Level),
        "json" => (|_, c, _| brackets(c, 8, b"{[", b"}]"), Ground),
        "lua" => (lua, Level),
        "markdown" => (markdown, Blank),
        "pascal" => (pascal, Blank),
        "perl" => (perl, Level),
        "po" => (po, AllGround),
        "powershell" => (|_, c, _| brackets(c, 6, b"{", b"}"), Ground),
        "ruby" => (ruby, Ground),
        "rust" => (|_, c, _| brackets(c, 16, b"{", b"}"), Blank),
        "sql" => (sql, AllGround),
        "tex" => (tex, Level),
        "toml" => (|_, c, _| section(c, c.net > 0), Level),
        "verilog" => (verilog, AllGround),
        "vhdl" => (vhdl, AllGround),
        _ => return None,
    })
}

impl Cx<'_, '_> {
    fn empty(&self) -> bool {
        self.line.iter().all(|&b| space(b))
    }
    fn mark(&self, own: i32, next: i32, flags: u8) -> Fold {
        let empty = self.empty();
        let n = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let flags = flags | if empty { Fold::BLANK } else { 0 } | if next > own && !empty { Fold::HEAD } else { 0 };
        Fold { own: n(own), next: n(next), flags }
    }
    /// Counted from the level that was reached.
    fn rel(&self, own: i32, next: i32) -> Fold {
        self.mark(own, next, 0)
    }
    /// The levels themselves.
    fn abs(&self, own: i32, next: i32) -> Fold {
        self.mark(own, next, Fold::FIXED)
    }
    fn style(&self, i: usize) -> u8 {
        self.sty.get(i).copied().unwrap_or(0)
    }
    fn byte(&self, i: usize) -> u8 {
        self.get(i as isize)
    }
    fn with(&self, i: usize, s: &str) -> bool {
        self.line.get(i..).is_some_and(|l| l.starts_with(s.as_bytes()))
    }
    fn blanks(&self, i: usize) -> usize {
        i + self.line.get(i..).map_or(0, |l| l.iter().take_while(|&&b| blank(b)).count())
    }
}

fn brackets(c: &Cx, operator: u8, open: &[u8], close: &[u8]) -> Fold {
    let mut n = 0;
    for (&b, &s) in c.line.iter().zip(&c.sty) {
        if s == operator {
            n += open.contains(&b) as i32 - close.contains(&b) as i32;
        }
    }
    c.rel(0, n)
}

fn cpp(_: &Lexer, c: &Cx, _: &mut u32) -> Fold {
    let mut n = 0;
    for (i, (&b, &s)) in c.line.iter().zip(&c.sty).enumerate() {
        if s == 10 {
            n += matches!(b, b'{' | b'[' | b'(') as i32 - matches!(b, b'}' | b']' | b')') as i32;
        } else if s == 9 && b == b'#' {
            let j = c.blanks(i + 1);
            if c.with(j, "region") || c.with(j, "if") {
                n += 1;
            } else if c.with(j, "end") {
                n -= 1;
            } else if c.with(j, "pragma") && blank(c.byte(j + 6)) {
                let j = c.blanks(j + 6);
                n += c.with(j, "region") as i32 - c.with(j, "endregion") as i32;
            }
        }
    }
    c.rel(0, n)
}

/// Comments over lines.
fn asm(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    let stream = |s: u8| matches!(s, 11 | 15);
    let mut before = *carry as u8;
    let mut n = 0;
    for i in 0..=c.len() {
        let s = c.style(i);
        if stream(s) {
            if !stream(before) {
                n += 1;
            } else if i < c.len() && !stream(c.style(i + 1)) {
                n -= 1;
            }
        }
        before = s;
    }
    *carry = before as u32;
    c.rel(0, n)
}

/// The first word of a line, also one in a comment.
fn cmake(_: &Lexer, c: &Cx, _: &mut u32) -> Fold {
    let l = c.line;
    let from = l.iter().position(u8::is_ascii_alphabetic).unwrap_or(l.len());
    let to = from + l[from..].iter().take_while(|b| b.is_ascii_alphabetic()).count();
    let n = match &l[from..to].to_ascii_lowercase()[..] {
        b"if" | b"while" | b"macro" | b"foreach" | b"function" => 1,
        b"endif" | b"endwhile" | b"endmacro" | b"endforeach" | b"endfunction" => -1,
        _ => 0,
    };
    let mut f = c.rel(0, n);
    f.flags &= !Fold::BLANK;
    f
}

fn diff(_: &Lexer, c: &Cx, _: &mut u32) -> Fold {
    let mut f = match c.style(0) {
        2 => c.abs(0, 1),
        3 => c.abs(1, 2),
        4 if c.byte(0) != b'-' => c.abs(2, 3),
        _ => c.rel(0, 0),
    };
    f.flags &= !Fold::BLANK;
    f
}

fn section(c: &Cx, is: bool) -> Fold {
    if is { c.abs(0, 1) } else { c.rel(0, 0) }
}
fn props(_: &Lexer, c: &Cx, _: &mut u32) -> Fold {
    section(c, c.sty.contains(&2))
}

/// 1.1.1 does not fold Markdown; here a heading folds what is below it.
fn markdown(_: &Lexer, c: &Cx, _: &mut u32) -> Fold {
    let i = c.blanks(0);
    let n = c.line[i..].iter().take_while(|&&b| b == b'#').count() as i32;
    if n > 0 && (6..=11).contains(&c.style(i)) { c.abs(n - 1, n) } else { c.rel(0, 0) }
}

fn bash(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    let mut before = *carry as u8;
    // The original takes this from the line above.
    let own = -((before == 13 && c.style(0) == 0) as i32);
    let mut n = own;
    let mut word = 0;
    for i in 0..=c.len() {
        let (s, b) = (c.style(i), c.byte(i));
        match s {
            4 => {
                if before != 4 {
                    word = i;
                }
                if c.style(i + 1) != 4 || i == c.len() {
                    n += match c.line.get(word..=i) {
                        Some(b"if" | b"case" | b"do") => 1,
                        Some(b"fi" | b"esac" | b"done") => -1,
                        _ => 0,
                    };
                }
            }
            7 => n += (b == b'{') as i32 - (b == b'}') as i32,
            12 => {
                if before == 13 {
                    n -= 1;
                } else if before != 12 && b == b'<' && c.byte(i + 1) == b'<' && c.byte(i + 2) != b'<' {
                    n += 1;
                }
            }
            13 if i < c.len() && c.style(i + 1) == 0 => n -= 1,
            _ => {}
        }
        before = s;
    }
    *carry = before as u32;
    c.rel(own, n)
}

fn lua(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    let mut before = *carry as u8;
    let mut n = 0;
    for i in 0..=c.len() {
        let (s, b) = (c.style(i), c.byte(i));
        match s {
            5 if before != 5 => {
                let w = &c.line[i.min(c.len())..];
                let w = &w[..w.iter().take(9).take_while(|&&b| dotted(b)).count()];
                n += match w {
                    b"if" | b"do" | b"function" | b"repeat" => 1,
                    b"end" | b"until" => -1,
                    _ => 0,
                };
            }
            10 => n += matches!(b, b'{' | b'(') as i32 - matches!(b, b'}' | b')') as i32,
            8 | 1 => {
                if before != s {
                    n += 1;
                } else if i < c.len() && c.style(i + 1) != s {
                    n -= 1;
                }
            }
            _ => {}
        }
        before = s;
    }
    *carry = before as u32;
    c.rel(0, n)
}

fn dotted(b: u8) -> bool {
    alnum(b) || matches!(b, b'.' | b'_')
}

/// `carry`: the level, and the style before the line above that.
fn ruby(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    #[derive(PartialEq)]
    enum Def {
        No,
        Define,
        Name(bool),
        Argument,
    }
    let own = (*carry & 0xffff) as i32;
    let mut level = own;
    let mut before = (*carry >> 16) as u8;
    let mut last = 0u8;
    let (mut def, mut parens, mut here) = (Def::No, 0, false);
    for i in 0..=c.len() {
        let (s, b) = (c.style(i), c.byte(i));
        let next = if i < c.len() { c.style(i + 1) } else { 255 };
        match s {
            10 if matches!(b, b'[' | b'{' | b'(') => level += 1,
            10 if matches!(b, b']' | b'}' | b')') => level = (level - 1).max(0),
            5 if next != 5 && i < c.len() => {
                let from = (0..i).rev().find(|&k| c.style(k) != 5).map_or(0, |k| k + 1);
                match &c.line[from..=i] {
                    b"end" => level = (level - 1).max(0),
                    b"def" => {
                        level += 1;
                        def = Def::Define;
                    }
                    b"if" | b"class" | b"module" | b"begin" | b"case" | b"do" | b"while" | b"unless" | b"until" | b"for" => level += 1,
                    _ => {}
                }
            }
            20 if !here => {
                if before == 10 && last == b'<' && i >= 2 && c.byte(i - 2) == b'<' {
                    level += 1;
                    here = true;
                } else if next != 20 && next != 255 {
                    level -= 1;
                }
            }
            28 | 41 => {
                if before != s {
                    level += 1;
                }
                if next != s && next != 255 {
                    level -= 1;
                }
            }
            _ => {}
        }
        if def == Def::Define {
            if s == 10 {
                def = Def::Name(false);
            } else if matches!(s, 9 | 29 | 8 | 11) {
                def = Def::Name(true);
            } else if !(s == 5 || blank(b)) {
                def = Def::No;
            }
        } else if def == Def::Argument {
            if s == 10 {
                match b {
                    b'(' => parens += 1,
                    b')' => parens -= 1,
                    _ if parens == 0 => {
                        def = Def::No;
                        if b == b'=' && level > 0 {
                            level -= 1;
                        }
                    }
                    _ => {}
                }
            } else if parens == 0 && !blank(b) {
                def = Def::No;
            }
        }
        if let Def::Name(named) = def {
            let after = c.byte(i + 1);
            if i >= c.len() || matches!(after, b'\n' | b'\r' | b'#') {
                def = Def::No;
            } else if after == b'(' || after <= b' ' {
                def = if b == b'=' && (named || last == b']') { Def::No } else { Def::Argument };
                parens = 0;
            }
        }
        (last, before) = (b, s);
    }
    *carry = level.clamp(0, 0xffff) as u32 | (before as u32) << 16;
    c.abs(own, level)
}

/// `carry`: the level with 1024 on it, as Lexilla counts, and the style before the line above that.
fn perl(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    const GROUND: i32 = 0x400;
    const HEADS: i32 = 0xf0;
    let was = if *carry == 0 { GROUND } else { (*carry & 0xffff) as i32 };
    let mut level = was;
    let mut before = (*carry >> 16) as u8;
    let (mut heading, mut package) = (0, false);
    let here = |s: u8| (23..=25).contains(&s);
    for i in 0..=c.len() {
        let (s, b) = (c.style(i), c.byte(i));
        match s {
            10 => level += matches!(b, b'{' | b'[') as i32 - matches!(b, b'}' | b']') as i32,
            30 if before != s => level += 1,
            30 if i < c.len() && c.style(i + 1) != s => level -= 1,
            _ => {}
        }
        if i == 0 {
            let head = || match c.byte(5) {
                n @ b'1'..=b'4' => (n - b'0') as i32,
                _ => 0,
            };
            if s == 3 {
                if before != 3 && before != 31 {
                    level += 1;
                } else if c.with(0, "=cut") {
                    level = (level & !HEADS) - 1;
                } else if c.with(0, "=head") {
                    heading = head();
                }
            } else if s == 21 {
                if b == b'=' && c.byte(1).is_ascii_alphabetic() && level == GROUND {
                    level += 1;
                } else if c.with(0, "=cut") && level > GROUND {
                    level = (level & !HEADS) - 1;
                } else if c.with(0, "=head") {
                    heading = head();
                } else if before != 21 {
                    level = GROUND;
                }
            }
            // Of a few in a row the last one counts; the others have nothing below them.
            package = s == 5 && c.with(0, "package");
        }
        level += (here(s) && !here(before)) as i32 - (!here(s) && here(before)) as i32;
        if s == 2 && b == b'#' {
            if c.byte(i + 1) == b'{' {
                level += 1;
            } else if level > GROUND && c.byte(i + 1) == b'}' {
                level -= 1;
            }
        }
        before = s;
    }
    let mut own = was;
    let mut flags = Fold::FIXED;
    if heading > 0 {
        level = (own & !HEADS) | heading << 4;
        own = level - 1;
        flags |= Fold::HEAD;
    }
    if package {
        own = GROUND;
        level = GROUND + 1;
        flags |= Fold::HEAD;
    }
    if level > was && !c.empty() {
        flags |= Fold::HEAD;
    }
    if c.empty() {
        flags |= Fold::BLANK;
    }
    *carry = level.clamp(1, 0xffff) as u32 | (before as u32) << 16;
    Fold { own: (own - GROUND) as i16, next: (level - GROUND) as i16, flags }
}

fn tex(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    let command = |i: usize| {
        let l = &c.line[(i + 1).min(c.len())..];
        match l.first() {
            Some(b',' | b':' | b';' | b'%') => &l[..1],
            _ => &l[..l.iter().take(99).take_while(|b| b.is_ascii_alphabetic()).count()],
        }
    };
    let paired = |w: &[u8]| match w {
        b"begin" | b"FoldStart" | b"abstract" | b"unprotect" | b"title" | b"documentclass" => 1,
        b"end" | b"FoldStop" | b"maketitle" | b"protect" | b"fi" => -1,
        _ if w.starts_with(b"start") || w.starts_with(b"Start") || w.starts_with(b"if") => 1,
        _ if w.starts_with(b"stop") || w.starts_with(b"Stop") => -1,
        _ => 0,
    };
    let single = |w: &[u8]| {
        matches!(
            w,
            b"part" | b"chapter" | b"section" | b"subsection" | b"subsubsection" | b"CJKfamily" | b"appendix" | b"Topic" | b"topic"
                | b"subject" | b"subsubject" | b"def" | b"gdef" | b"edef" | b"xdef" | b"framed" | b"frame" | b"foilhead" | b"overlays"
                | b"slide"
        ) as i32
    };
    let mut level = *carry as i32 - 0x8000 * (*carry != 0) as i32;
    if level > 0 && c.byte(0) == b'\\' && *carry != 0 {
        level -= single(command(0));
    }
    let own = level;
    for (i, &b) in c.line.iter().enumerate() {
        if b == b'\\' {
            let w = command(i);
            level += paired(w) + single(w);
            level += (c.byte(i + 1) == b'[') as i32 - (c.byte(i + 1) == b']') as i32;
        } else if b == b'%' {
            level += c.with(i, "%%--{{") as i32 - c.with(i, "%%}}--") as i32;
        }
    }
    *carry = (level.clamp(-0x7000, 0x7000) + 0x8000) as u32;
    c.abs(own, level)
}

fn po(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    // What a line below is: Lexilla's state of it, or that of the lines before it when it is empty.
    let kind = |l: &[u8], was: u8| {
        let l = l.trim_ascii_start();
        let was = if was == 1 { 0 } else { was };
        match l {
            [] => was,
            [b'#', b'.', ..] => 9,
            [b'#', b':', ..] => 10,
            [b'#', b',', ..] => 11,
            [b'#', ..] => 1,
            _ if l.starts_with(b"msgid") => if l.contains(&b'"') { 3 } else { 2 },
            _ if l.starts_with(b"msgstr") => if l.contains(&b'"') { 5 } else { 4 },
            _ if l.starts_with(b"msgctxt") => if l.contains(&b'"') { 7 } else { 6 },
            [b'"', ..] => match was {
                2 | 3 => 3,
                4 | 5 => 5,
                6 | 7 => 7,
                _ => 15,
            },
            _ => 15,
        }
    };
    let (first, was) = (*carry == 0, *carry as u8);
    let now = c.net as u8;
    let mut goes_on = now == was;
    if goes_on && c.empty() {
        let below = (1..60).map_while(|k| (c.ahead)(k)).find(|l| !l.iter().all(|&b| space(b)));
        goes_on = below.is_some_and(|l| kind(&l, was) == was);
    }
    let own = (!first && was != 1 && goes_on) as i32;
    *carry = now as u32 | 0x100;
    let mut f = c.abs(own, own);
    f.flags |= if own == 0 { Fold::MAYBE } else { 0 };
    f
}

/// `carry`: the level, whether a record is open, and whether the last letter was a `=`.
fn pascal(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    const RECORD: u32 = 0x1_0000;
    const EQUALS: u32 = 0x2_0000;
    let own = (*carry & 0xffff) as i32;
    let mut level = own;
    let (mut record, mut equals) = (*carry & RECORD != 0, *carry & EQUALS != 0);
    let word = |b: u8| alnum(b) || b == b'_' || b >= 0x80;
    let comment = |s: u8| matches!(s, 2 | 3);
    let mut from = 0;
    let mut before = 255;
    for i in 0..c.len() {
        let (s, b) = (c.style(i), c.line[i]);
        if s == 9 && before != 9 {
            from = i;
        }
        if before == 9 && word(b) && !word(c.byte(i + 1)) {
            let after = || After::new(c, i + 1);
            match &c.line[from..=i].to_ascii_lowercase()[..] {
                b"record" => {
                    record = true;
                    level += 1;
                }
                b"begin" | b"asm" | b"try" => level += 1,
                b"case" if !record => level += 1,
                w @ (b"class" | b"object") => {
                    let mut a = after();
                    let mut skip = false;
                    match a.solid() {
                        Some(b';') => skip = true,
                        Some(b'(') if w == b"class" => {
                            a.i += 1;
                            a.names();
                            if a.solid() == Some(b')') {
                                a.i += 1;
                                skip = a.solid() == Some(b';');
                            }
                        }
                        Some(l) if w == b"class" && (l.is_ascii_alphabetic() || l == b'_') => {
                            skip = matches!(&a.word()[..], b"procedure" | b"function" | b"of" | b"var" | b"property" | b"operator");
                        }
                        _ => {}
                    }
                    level += !skip as i32;
                }
                b"interface" if equals => level += (after().solid() != Some(b';')) as i32,
                b"dispinterface" => level += (after().solid() != Some(b';')) as i32,
                b"end" => {
                    record = false;
                    level = (level - 1).max(0);
                }
                _ => {}
            }
        }
        if !space(b) && !comment(s) && !(s == 9 && word(b)) {
            equals = b == b'=';
        } else if s == 9 && !word(c.byte(i + 1)) {
            equals = false;
        }
        before = s;
    }
    *carry = level.clamp(0, 0xffff) as u32 | if record { RECORD } else { 0 } | if equals { EQUALS } else { 0 };
    c.abs(own, level)
}

/// The text after a place, over the next lines, without its comments.
struct After {
    text: Vec<u8>,
    i: usize,
}

impl After {
    fn new(c: &Cx, from: usize) -> After {
        let mut text: Vec<u8> = (from..c.len()).map(|i| if matches!(c.style(i), 2 | 3) { b' ' } else { c.line[i] }).collect();
        let mut open = c.style(c.len());
        for k in 1..40 {
            // Enough when there is a letter that ends the search.
            if text.iter().filter(|b| !space(**b)).count() > 60 || text.contains(&b';') {
                break;
            }
            let Some(l) = (c.ahead)(k) else { break };
            text.push(b'\n');
            let mut i = 0;
            while i < l.len() {
                match open {
                    2 => open = if l[i] == b'}' { 0 } else { 2 },
                    3 => {
                        if l[i..].starts_with(b"*)") {
                            open = 0;
                            i += 1;
                        }
                    }
                    _ if l[i] == b'{' && l.get(i + 1) != Some(&b'$') => open = 2,
                    _ if l[i..].starts_with(b"(*") && l.get(i + 2) != Some(&b'$') => open = 3,
                    _ => text.push(l[i]),
                }
                i += 1;
            }
        }
        After { text, i: 0 }
    }
    fn at(&self) -> Option<u8> {
        self.text.get(self.i).copied()
    }
    fn solid(&mut self) -> Option<u8> {
        while self.at().is_some_and(space) {
            self.i += 1;
        }
        self.at()
    }
    fn names(&mut self) {
        while self.at().is_some_and(|b| space(b) || alnum(b) || b == b'_') {
            self.i += 1;
        }
    }
    fn word(&self) -> Vec<u8> {
        self.text[self.i..].iter().take_while(|&&b| alnum(b) || b == b'_').take(10).map(u8::to_ascii_lowercase).collect()
    }
}

/// `carry`: what statement is open, in Lexilla's bits, and from bit 19 on the level, with its sign.
fn sql(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    const CASES: u32 = 0x1ff;
    const SELECT: u32 = 0x200;
    const NO_WHEN: u32 = 0x400;
    const MERGE: u32 = 0x800;
    const DECLARE: u32 = 0x1000;
    const EXCEPTION: u32 = 0x2000;
    const CONDITION: u32 = 0x4000;
    const NOT_WHEN: u32 = 0x8000;
    const CREATE: u32 = 0x10000;
    const VIEW: u32 = 0x20000;
    const VIEW_AS: u32 = 0x40000;
    let mut st = *carry & 0x7ffff;
    let mut own = *carry as i32 >> 19;
    let mut next = own;
    let comment = |s: u8| matches!(s, 1 | 2 | 3 | 15 | 17 | 18);
    let (mut end, mut stated) = (false, false);
    let mut before = 255;
    for i in 0..=c.len() {
        let (s, b) = (c.style(i), c.byte(i));
        let stop = b == b';' && !comment(s);
        if i == c.len() || stop {
            if end {
                st &= !EXCEPTION;
            }
            end = false;
        }
        if i == c.len() {
            break;
        }
        if stop {
            if st & MERGE != 0 {
                next -= 1 + (st & NO_WHEN == 0) as i32;
                st &= !MERGE;
            }
            st &= !SELECT;
            if st & CREATE != 0 {
                if st & VIEW != 0 {
                    if st & VIEW_AS != 0 {
                        next -= 1;
                    }
                    st &= !(VIEW | VIEW_AS);
                }
                st &= !CREATE;
            }
        }
        if b == b':' && c.byte(i + 1) == b'=' && !comment(s) {
            st |= SELECT;
        }
        if s == 10 {
            match b {
                b'(' => {
                    if own > next {
                        own -= 1;
                    }
                    next += 1;
                }
                b')' => next -= 1,
                b';' => st &= !NOT_WHEN,
                _ => {}
            }
        }
        if s == 5 && before != 5 {
            let n = c.line[i..].iter().take(10).take_while(|&&b| dotted(b)).count();
            let w = if n == 10 { vec![] } else { c.line[i..i + n].to_ascii_lowercase() };
            match &w[..] {
                b"select" => st |= SELECT,
                b"if" => {
                    if end {
                        end = false;
                    } else {
                        st |= CONDITION;
                        own = own.min(next);
                    }
                }
                b"then" if st & CONDITION != 0 => {
                    st &= !CONDITION;
                    own = own.min(next);
                    next += !stated as i32;
                    stated = true;
                }
                b"loop" | b"case" => {
                    let case = &w[..] == b"case";
                    if end {
                        end = false;
                        if case {
                            if st & CASES > 0 {
                                st -= 1;
                            }
                            if st & NO_WHEN == 0 {
                                next -= 1;
                            }
                        }
                    } else {
                        if case {
                            if st & CASES < CASES {
                                st += 1;
                            }
                            st |= NO_WHEN;
                        }
                        own = own.min(next);
                        next += !stated as i32;
                        stated = true;
                    }
                }
                b"begin" => {
                    next += 1;
                    st &= !DECLARE;
                }
                b"end" | b"endif" => {
                    end = true;
                    next -= 1;
                    if st & SELECT != 0 && st & NO_WHEN == 0 {
                        next -= 1;
                    }
                    next = next.max(0);
                }
                b"when" if st & (NOT_WHEN | EXCEPTION) == 0 && st & (CASES | MERGE) != 0 => {
                    st |= CONDITION;
                    if !stated {
                        if st & NO_WHEN == 0 {
                            own -= 1;
                            next -= 1;
                        }
                        st &= !NO_WHEN;
                    }
                }
                b"exit" => st |= NOT_WHEN,
                b"exception" if st & DECLARE == 0 => st |= EXCEPTION,
                b"declare" | b"function" | b"procedure" | b"package" => st |= DECLARE,
                b"merge" => {
                    st |= MERGE | NO_WHEN;
                    next += 1;
                    stated = true;
                }
                b"create" => st |= CREATE,
                b"view" if st & CREATE != 0 => st |= VIEW,
                b"as" if st & VIEW != 0 && st & VIEW_AS == 0 => {
                    st |= VIEW_AS;
                    next += 1;
                }
                _ => {}
            }
        }
        before = s;
    }
    *carry = st | (next.clamp(-0x1000, 0xfff) as u32) << 19;
    c.abs(own, next)
}

fn verilog(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    const PROTECTED: u32 = 1;
    const EXTERN: u32 = 2;
    const WAIT: u32 = 4;
    const TYPEDEF: u32 = 8;
    let mut st = *carry;
    let mut n = 0;
    let mut before = 255;
    for (i, &b) in c.line.iter().enumerate() {
        let s = c.style(i) & !0x40;
        if b == b'`' {
            let j = c.blanks(i + 1);
            if c.with(j, "protected") {
                st |= PROTECTED;
                n += 1;
            } else if c.with(j, "endprotected") {
                st &= !PROTECTED;
                n -= 1;
            }
        }
        if s == 10 {
            match b {
                b'(' | b'{' => n += 1,
                b')' | b'}' => n -= 1,
                b';' => {
                    if st & EXTERN != 0 {
                        n -= 1;
                    }
                    st &= !(EXTERN | WAIT | TYPEDEF);
                }
                _ => {}
            }
            if b == b'(' {
                st &= !WAIT;
            }
        }
        if s == 5 && before != 5 {
            let any = |words: &[&str]| words.iter().any(|w| c.with(i, w));
            if any(&["case", "covergroup", "function", "generate", "interface", "package", "primitive", "program", "sequence", "specify", "table", "task", "begin"]) {
                n += 1;
            } else if any(&["class"]) {
                n += (st & TYPEDEF == 0) as i32;
            } else if any(&["fork"]) {
                n += (st & WAIT == 0) as i32;
                st &= !WAIT;
            } else if any(&[
                "endcase", "endclass", "endfunction", "endgenerate", "endgroup", "endinterface", "endpackage", "endprimitive", "endprogram", "endsequence",
                "endspecify", "endtable", "endtask", "join",
            ]) || (any(&["end"]) && !matches!(c.byte(i + 3), b if alnum(b) || matches!(b, b'_' | b'\'' | b'$')))
            {
                n -= 1;
            } else if any(&["extern", "pure"]) {
                st |= EXTERN;
            } else if any(&["disable", "wait"]) {
                st |= WAIT;
            } else if any(&["typedef"]) {
                st |= TYPEDEF;
            }
        }
        before = s;
    }
    *carry = st;
    c.rel(0, n)
}

const VHDL: [&str; 20] = [
    "", ";", "architecture", "begin", "block", "case", "component", "else", "elsif", "end", "entity", "for", "generate", "loop", "package", "process",
    "record", "then", "procedure", "protected",
];
const VHDL_MORE: [&str; 3] = ["function", "when", "units"];

/// `carry`: the last of its words (5 bits), whether the last letter was a `:` (1), and how many lines of comments are above (2).
fn vhdl(_: &Lexer, c: &Cx, carry: &mut u32) -> Fold {
    let word_of = |k: u32| VHDL.iter().chain(&VHDL_MORE).nth(k as usize).copied().unwrap_or("");
    let number = |w: &str| VHDL.iter().chain(&VHDL_MORE).position(|v| *v == w).filter(|k| *k > 1).map(|k| k as u32);
    let comment = |s: u8| matches!(s, 1 | 2 | 15);
    let mut last = *carry & 31;
    let mut colon = *carry & 32 != 0;
    let above = *carry >> 6 & 3;
    let start = c.blanks(0);
    let line_comment = c.with(start, "--") && start + 1 < c.len();
    // The second line of a group is one deeper; what comes after the group is back.
    let base = match (line_comment, above) {
        (true, 1) => 1,
        (false, 2) => -1,
        _ => 0,
    };
    let (mut next, mut at_else, mut at_begin) = (base, base, base);
    let (mut from, mut named) = (0, false);
    for i in 0..c.len() {
        let (s, b) = (c.style(i), c.line[i]);
        if s == 5 {
            next += (b == b'(') as i32 - (b == b')') as i32;
        }
        if !comment(s) && s != 4 {
            if b == b';' && word_of(last) == "end" {
                last = 1;
            }
            if (i == 0 || !dotted(c.line[i - 1])) && (alnum(b) || b == b'_') {
                from = i;
                // After a `:` it only names what is used here.
                named = colon;
            }
            if dotted(b) && !dotted(c.byte(i + 1)) {
                let w = String::from_utf8_lossy(&c.line[from.min(i)..=i]).to_ascii_lowercase();
                if let Some(k) = number(&w) {
                    let before = word_of(last);
                    let mut open = |next: &mut i32| {
                        at_else = at_else.min(*next);
                        *next += 1;
                    };
                    match &w[..] {
                        "architecture" | "case" | "block" | "loop" | "package" | "process" | "protected" | "record" | "then" | "units" => {
                            if before != "end" {
                                open(&mut next);
                            }
                        }
                        "generate" => {
                            if !matches!(before, "end" | "else" | "case") {
                                open(&mut next);
                            }
                        }
                        "component" | "entity" => {
                            if before != "end" && !named {
                                open(&mut next);
                            }
                        }
                        "procedure" | "function" => {
                            if before != "end" && has_body(c, i + 1) {
                                open(&mut next);
                            }
                        }
                        "end" | "elsif" => next -= 1,
                        "else" => {
                            if before != "when" {
                                at_else = next - 1;
                            }
                        }
                        "begin" => {
                            if matches!(before, "architecture" | "function" | "procedure" | "generate") {
                                at_begin = next - 1;
                            }
                        }
                        _ => {}
                    }
                    last = k;
                }
            }
        }
        if !space(b) && !comment(s) {
            colon = b == b':';
        }
    }
    if !line_comment {
        let pair = |a: u8, b: u8| (0..c.len().saturating_sub(1)).any(|i| c.style(i) == 15 && c.line[i] == a && c.line[i + 1] == b);
        let (starts, ends) = (pair(b'/', b'*'), pair(b'*', b'/'));
        next += (starts && !ends) as i32 - (ends && !starts) as i32;
    }
    let own = base.min(at_else).min(at_begin);
    *carry = last | (colon as u32) << 5 | if line_comment { (above + 1).min(2) << 6 } else { 0 };
    let mut f = c.rel(own, next);
    if line_comment && above == 0 {
        f.flags |= Fold::MAYBE;
    }
    f
}

/// Whether an `is` comes before the `;` that ends the head of a procedure or a function.
fn has_body(c: &Cx, from: usize) -> bool {
    let mut depth = 0;
    let mut before = c.byte(from.saturating_sub(1));
    // Lines of the text as (letters, whether each is neither comment nor string).
    let mut step = |l: &[u8], plain: &dyn Fn(usize) -> bool, from: usize| -> Option<bool> {
        for i in from..=l.len() {
            let b = l.get(i).copied().unwrap_or(b'\n');
            depth += (b == b'(') as i32 - (b == b')') as i32;
            if depth == 0 {
                let after = l.get(i + 2).copied().unwrap_or(b'\n');
                if plain(i) && !dotted(before) && b | 32 == b'i' && l.get(i + 1).is_some_and(|b| b | 32 == b's') && !dotted(after) {
                    return Some(true);
                }
                if b == b';' {
                    return Some(false);
                }
            }
            before = b;
        }
        None
    };
    if let Some(found) = step(c.line, &|i| !matches!(c.style(i), 1 | 2 | 15 | 4), from) {
        return found;
    }
    let mut block = c.style(c.len()) == 15;
    for k in 1..200 {
        let Some(l) = (c.ahead)(k) else { return false };
        let mut plain = vec![false; l.len() + 1];
        let mut i = 0;
        let mut text = false;
        while i < l.len() {
            if block {
                if l[i..].starts_with(b"*/") {
                    block = false;
                    i += 1;
                }
            } else if l[i] == b'"' {
                text = !text;
            } else if !text && l[i..].starts_with(b"--") {
                break;
            } else if !text && l[i..].starts_with(b"/*") {
                block = true;
                i += 1;
            } else {
                plain[i] = !text;
            }
            i += 1;
        }
        if let Some(found) = step(&l, &|i| plain[i], 0) {
            return found;
        }
    }
    false
}

/// `carry`: how many lines of comments in the same column are above, up to 4 (3 bits), and that column.
fn fortran(c: &Cx, carry: &mut u32, fixed: bool) -> Fold {
    let fblank = |b: u8| matches!(b, b' ' | 9 | 11);
    let column = |l: &[u8]| {
        let col = l.iter().take_while(|&&b| fblank(b)).count();
        match l.get(col) {
            Some(b'!') => Some(col as u32),
            Some(b'c' | b'C' | b'*') if fixed && col == 0 => Some(0),
            _ => None,
        }
    };
    let (rows, col) = (*carry & 7, *carry >> 3);
    let mine = column(c.line);
    let same = rows > 0 && mine == Some(col);
    let base = -((rows == 4 && !same) as i32);
    let (mut own, mut delta) = (base, 0);
    let mut before = 255;
    let mut from = 0;
    let mut last: Vec<u8> = vec![];
    for i in 0..c.len() {
        let (s, b) = (c.style(i), c.line[i]);
        if (matches!(before, 0 | 6 | 255) || (fixed && before == 14)) && matches!(s, 8 | 13) {
            from = i;
        }
        if s == 8 && dotted(b) && !dotted(c.byte(i + 1)) {
            let w = c.line[from.min(i)..=i].to_ascii_lowercase();
            let rest = &c.line[i + 1..];
            let skipped = rest.iter().take_while(|&&b| fblank(b)).count();
            let next = rest.get(skipped).copied().unwrap_or(b'\n');
            let ends = next == b'\n' || next == b'\r';
            let (w1, p) = (&w[..], &last[..]);
            if w1 == b"forall" || (w1 == b"where" && p != b"else") {
                if p != b"end" && runs_alone(c, i + 1, fixed) {
                    delta += 1;
                }
            } else {
                let point = match (p, w1) {
                    (b"module", b"subroutine" | b"function") => 0,
                    (_, b"associate" | b"block" | b"blockdata" | b"select" | b"selecttype" | b"selectcase" | b"do" | b"enum" | b"function"
                        | b"interface" | b"module" | b"program" | b"subroutine" | b"then" | b"enumeration" | b"critical" | b"submodule") => (p != b"end") as i32,
                    (_, b"type") if next != b'(' && p != b"enumeration" => (p != b"end") as i32,
                    (_, b"end") if next != b'=' && next != b'(' => -1,
                    (_, b"endassociate" | b"endblock" | b"endblockdata" | b"endselect" | b"enddo" | b"endenum" | b"endif" | b"endforall"
                        | b"endfunction" | b"endinterface" | b"endmodule" | b"endprogram" | b"endsubroutine" | b"endtype" | b"endwhere"
                        | b"endcritical" | b"endsubmodule" | b"endteam") | (b"module", b"procedure") => -1,
                    (b"end", b"if") => 0,
                    (b"type", b"is") => -1,
                    (b"end", b"procedure") | (_, b"endprocedure") | (b"change", b"team") => 1,
                    _ => 0,
                };
                delta += point;
                match (p, w1) {
                    (_, b"else") if ends || next == b'!' => {
                        own -= 1;
                        delta += 1;
                    }
                    (b"else", b"where") | (_, b"elsewhere") => {
                        own -= 1;
                        delta += 1;
                    }
                    (b"else", b"if") | (_, b"elseif") => own -= 1,
                    (b"select", b"case" | b"type" | b"rank") | (_, b"selectcase" | b"selecttype") => delta += 2,
                    (_, b"case") if next == b'(' => {
                        own -= 1;
                        delta += 1;
                    }
                    (b"case", b"default") | (b"type" | b"class", b"is") | (b"class", b"default") => {
                        own -= 1;
                        delta += 1;
                    }
                    (b"end", b"select") | (_, b"endselect") => delta -= 2,
                    _ => {}
                }
                if w1 == b"do" && digit(next) {
                    delta -= point;
                }
            }
            last = w;
        }
        before = s;
    }
    if mine.is_some() && !same && (1..=3).all(|k| (c.ahead)(k).is_some_and(|l| column(&l) == mine)) {
        delta += 1;
    }
    *carry = match mine {
        Some(col) => (if same { (rows + 1).min(4) } else { 1 }) | col << 3,
        None => 0,
    };
    c.rel(own, own + delta)
}

/// Whether nothing follows the brackets of a `where` or a `forall`: then it heads a block.
fn runs_alone(c: &Cx, from: usize, fixed: bool) -> bool {
    let mut lines: Vec<(Vec<u8>, usize)> = vec![(c.line.to_vec(), from)];
    lines.extend((1..40).map_while(|k| (c.ahead)(k)).map(|l| (l, 0)));
    let (mut depth, mut opened) = (0, false);
    let mut go_on = false;
    for (n, (l, from)) in lines.iter().enumerate() {
        let mut i = *from;
        if n > 0 {
            if opened && depth == 0 {
                if fixed {
                    if l.get(5).is_none_or(|&b| blank(b) || b == b'0') || l[..5].iter().any(|&b| !blank(b)) {
                        return true;
                    }
                    i = 6;
                } else if !go_on {
                    return true;
                } else {
                    i = l.iter().take_while(|&&b| blank(b)).count();
                    i += (l.get(i) == Some(&b'&')) as usize;
                }
            } else if fixed {
                i = 6;
            }
        }
        go_on = false;
        let mut quote = 0;
        while i < l.len() {
            let b = l[i];
            i += 1;
            if quote != 0 {
                quote = if b == quote { 0 } else { quote };
            } else if b == b'!' {
                break;
            } else if opened && depth == 0 {
                if blank(b) || b == b'\r' {
                    continue;
                }
                if b == b'&' && !fixed {
                    go_on = true;
                    break;
                }
                return false;
            } else if matches!(b, b'"' | b'\'') {
                quote = b;
            } else if b == b'(' {
                depth += 1;
                opened = true;
            } else if b == b')' && opened {
                depth -= 1;
            }
        }
    }
    opened && depth == 0
}
