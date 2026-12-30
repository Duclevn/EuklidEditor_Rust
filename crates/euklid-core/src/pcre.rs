//! Rewrites a regular expression in the syntax of PCRE2, with Unicode properties, which Euklid Editor 1.1.1 used,
//! for `fancy-regex`. Several signs mean something else there (`\h` is a hex digit, `[a&&b]` an intersection), so
//! everything is read here and written anew; what cannot be said is refused, never read in another way.
use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange};
use std::iter::Peekable;
use std::str::Chars;

const WITHIN: &str = "a reference to a group from within it is not supported here";

type Res<T> = Result<T, String>;

const BLANK: &str = r"\x{9}\x{20}\x{A0}\x{1680}\x{180E}\x{2000}-\x{200A}\x{202F}\x{205F}\x{3000}";
const SPACE: &str = r"\s\x{180E}";
const VERTICAL: &str = r"\x{A}-\x{D}\x{85}\x{2028}\x{2029}";
const WORD: &str = r"\p{L}\p{N}\p{Mn}\p{Pc}";

pub fn translate(pattern: &str, caseless: bool) -> Res<String> {
    // A reference may be to a group further on, so they are counted first.
    let read = |all| {
        let mut p = Parser {
            s: pattern.chars().peekable(),
            out: String::new(),
            groups: 0,
            all,
            names: vec![],
            twice: false,
            flags: Flags { extended: false, more: false, caseless },
            depth: 0,
            last: Last::Nothing,
            solid: 0,
            calls: vec![],
            inside: vec![0],
            looks: 0,
            refers: false,
        };
        p.run().map(|()| p)
    };
    let p = read(read(usize::MAX)?.groups)?;
    // A call puts back the groups it went through; the engine here does not, so only one that has none to put back
    // is let through: the expression or its only group that holds itself.
    let harmless = match p.calls.as_slice() {
        [] => true,
        calls => !p.refers && p.all <= 1 && calls.iter().all(|c| *c == (p.all, true)),
    };
    if !harmless {
        return Err("a call of a group is only supported here where the expression has one group and it calls itself".into());
    }
    Ok(p.out)
}

#[derive(Clone, Copy)]
struct Flags {
    /// Spaces and comments count for nothing (`(?x)`).
    extended: bool,
    /// In a class too (`(?xx)`).
    more: bool,
    caseless: bool,
}

/// What `*` and its like would repeat.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    Nothing,
    Item,
    /// From here on in what is written, something that takes no letter.
    Look(usize),
}

struct Parser<'a> {
    s: Peekable<Chars<'a>>,
    out: String,
    /// Groups opened so far, and in the whole expression.
    groups: usize,
    all: usize,
    names: Vec<String>,
    /// Names may be there twice (`(?J)`).
    twice: bool,
    flags: Flags,
    depth: usize,
    last: Last,
    /// How much was written that takes letters.
    solid: usize,
    /// The groups called, and whether from within themselves.
    calls: Vec<(usize, bool)>,
    /// The groups being read.
    inside: Vec<usize>,
    /// How many looks ahead or behind this is in.
    looks: usize,
    /// There is a reference to a group, or a condition on one.
    refers: bool,
}

/// One thing in a class.
enum Item {
    Char(char),
    /// What goes in a class for a set of letters, and whether it is the same for small and capital ones.
    Set(String, bool),
}

fn literal(out: &mut String, c: char) {
    if c.is_ascii() && !c.is_ascii_alphanumeric() {
        out.push_str(&format!(r"\x{{{:X}}}", c as u32));
    } else {
        out.push(c);
    }
}
fn letter(n: u32) -> Res<char> {
    char::from_u32(n).ok_or_else(|| "character code point value in \\x{} or \\o{} is not a character".into())
}

impl Parser<'_> {
    fn ahead(&self, s: &str) -> bool {
        self.s.clone().take(s.chars().count()).eq(s.chars())
    }
    fn eat(&mut self, s: &str) -> bool {
        let yes = self.ahead(s);
        if yes {
            self.s.nth(s.chars().count() - 1);
        }
        yes
    }
    fn until(&mut self, end: char) -> Res<String> {
        let mut out = String::new();
        loop {
            match self.s.next() {
                Some(c) if c == end => return Ok(out),
                Some(c) => out.push(c),
                None => return Err(format!("missing {end}")),
            }
        }
    }
    fn digits(&mut self, most: usize, base: u32) -> String {
        let mut out = String::new();
        while out.len() < most {
            let Some(c) = self.s.next_if(|c| c.is_digit(base)) else { break };
            out.push(c);
        }
        out
    }

    fn run(&mut self) -> Res<()> {
        self.branch()?;
        if self.s.next().is_some() {
            return Err("unmatched closing parenthesis".into());
        }
        Ok(())
    }
    /// Up to the end or a closing parenthesis, which stays.
    fn branch(&mut self) -> Res<()> {
        let flags = self.flags;
        self.last = Last::Nothing;
        self.depth += 1;
        if self.depth > 250 {
            return Err("parentheses are too deeply nested".into());
        }
        while let Some(&c) = self.s.peek() {
            if c == ')' {
                break;
            }
            self.s.next();
            match c {
                '\\' => self.escape()?,
                '[' => self.class()?,
                '(' => self.group()?,
                '{' => match self.times() {
                    Some(t) => self.repeat(&t)?,
                    None => self.letter(c),
                },
                '*' | '+' | '?' => self.repeat(c.encode_utf8(&mut [0; 4]))?,
                '#' if self.flags.extended => {
                    while self.s.next_if(|&c| c != '\n').is_some() {}
                }
                c if self.flags.extended && (c.is_ascii_whitespace() || matches!(c, '\x0b' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}')) => {}
                '^' | '$' | '|' => {
                    self.out.push(c);
                    self.last = Last::Nothing;
                }
                '.' => self.item("."),
                c => self.letter(c),
            }
        }
        self.depth -= 1;
        self.flags = flags;
        Ok(())
    }
    fn item(&mut self, s: &str) {
        self.out += s;
        self.solid += 1;
        self.last = Last::Item;
    }
    fn letter(&mut self, c: char) {
        literal(&mut self.out, c);
        self.solid += 1;
        self.last = Last::Item;
    }
    fn repeat(&mut self, times: &str) -> Res<()> {
        match self.last {
            Last::Nothing => return Err("quantifier does not follow a repeatable item".into()),
            Last::Item => {}
            // The engine repeats nothing that takes no letter; beside a branch that never fits, it does.
            Last::Look(at) => {
                self.out.insert_str(at, "(?:");
                self.out += "|(?!))";
            }
        }
        self.last = Last::Nothing;
        self.out += times;
        if let Some(how) = self.s.next_if(|c| matches!(c, '?' | '+')) {
            self.out.push(how);
        }
        Ok(())
    }

    /// `{2,3}` says how often; any other brace is itself.
    fn times(&mut self) -> Option<String> {
        let mut look = self.s.clone();
        let mut inside = String::new();
        let mut closed = false;
        for c in look.by_ref().take(40) {
            if c == '}' {
                closed = true;
                break;
            }
            inside.push(c);
        }
        let number = |t: &str| t.chars().all(|c| c.is_ascii_digit());
        let (a, b) = inside.split_once(',').map_or((inside.trim(), None), |(a, b)| (a.trim(), Some(b.trim())));
        let times = closed && number(a) && b.is_none_or(number) && !(a.is_empty() && b.is_none_or(str::is_empty));
        if !times {
            return None;
        }
        self.s = look;
        let a = if a.is_empty() { "0" } else { a };
        Some(b.map_or_else(|| format!("{{{a}}}"), |b| format!("{{{a},{b}}}")))
    }

    /// The number a sign such as `-1`, `+2` or `3` gives.
    fn which(&self, t: &str) -> Res<Option<usize>> {
        let wrong = || "reference to non-existent subpattern".to_owned();
        let (sign, n) = match t.as_bytes().first() {
            Some(b'-') => (-1, &t[1..]),
            Some(b'+') => (1, &t[1..]),
            _ => (0, t),
        };
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        let n: usize = n.parse().map_err(|_| wrong())?;
        let n = match sign {
            0 => n,
            _ if n == 0 => return Err(wrong()),
            1 => self.groups + n,
            _ => (self.groups + 1).checked_sub(n).filter(|n| *n > 0).ok_or_else(wrong)?,
        };
        if n > self.all { Err(wrong()) } else { Ok(Some(n)) }
    }
    fn reference(&mut self, t: &str) -> Res<()> {
        self.refers = true;
        let to = match self.which(t)? {
            Some(0) => return Err("a numbered reference must not be zero".into()),
            Some(n) if self.inside.contains(&n) => return Err(WITHIN.into()),
            // A digit behind it is not its own.
            Some(n) => format!(r"(?:\{n})"),
            None => {
                let n = name(t)?;
                if self.inside.iter().any(|&i| i > 0 && self.names[i - 1] == n) {
                    return Err(WITHIN.into());
                }
                format!(r"\k<{n}>")
            }
        };
        self.item(&to);
        Ok(())
    }
    fn call(&mut self, t: &str) -> Res<()> {
        let to = match self.which(t)? {
            Some(n) => n,
            // One that is not known yet is no call from within.
            None => self.names.iter().position(|n| n == t).map_or(usize::MAX, |i| i + 1),
        };
        self.calls.push((to, self.inside.contains(&to)));
        self.item(&format!(r"\g<{to}>"));
        Ok(())
    }

    /// The letter an escape such as `\t`, `\x41` or `\o{101}` stands for, in and out of a class.
    fn coded(&mut self, c: char) -> Res<Option<char>> {
        Ok(Some(match c {
            'a' => '\x07',
            'e' => '\x1b',
            'f' => '\x0c',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'x' => {
                let hex = if self.eat("{") { self.until('}')?.trim().to_owned() } else { self.digits(2, 16) };
                letter(if hex.is_empty() { 0 } else { u32::from_str_radix(&hex, 16).map_err(|_| "non-hex character in \\x{} (closing brace missing?)")? })?
            }
            'o' => {
                if !self.eat("{") {
                    return Err("missing opening brace after \\o".into());
                }
                letter(u32::from_str_radix(self.until('}')?.trim(), 8).map_err(|_| "non-octal character in \\o{} (closing brace missing?)")?)?
            }
            'c' => match self.s.next() {
                Some(c) if (' '..='~').contains(&c) => letter(c.to_ascii_uppercase() as u32 ^ 64)?,
                _ => return Err("\\c must be followed by a printable ASCII character".into()),
            },
            '0' => letter(u32::from_str_radix(&format!("0{}", self.digits(2, 8)), 8).unwrap())?,
            c if !c.is_ascii_alphanumeric() => c,
            _ => return Ok(None),
        }))
    }
    /// The letters a sign such as `\d` or `\p{Lu}` stands for, as they go in a class, and whether capitals are in it
    /// as their small letters are: `\p{Lu}` stays capitals where case does not count.
    fn set(&mut self, c: char) -> Res<Option<(String, bool)>> {
        let not = |s: &str| format!("[^{s}]");
        let even = !matches!(c, 'p' | 'P');
        Ok(Some((match c {
            'd' => r"\p{Nd}".into(),
            'D' => r"\P{Nd}".into(),
            's' => SPACE.into(),
            'S' => not(SPACE),
            'w' => WORD.into(),
            'W' => not(WORD),
            'h' => BLANK.into(),
            'H' => not(BLANK),
            'v' => VERTICAL.into(),
            'V' => not(VERTICAL),
            'p' | 'P' => {
                let name = if self.eat("{") { self.until('}')? } else { self.s.next().ok_or("malformed \\P or \\p sequence")?.to_string() };
                let name: String = name.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').collect();
                let (caret, name) = name.strip_prefix('^').map_or((false, name.as_str()), |n| (true, n));
                let inside = match name.to_ascii_lowercase().as_str() {
                    "any" => r"\x{0}-\x{10FFFF}".into(),
                    "l&" | "lc" => r"\p{Lu}\p{Ll}\p{Lt}".into(),
                    "xan" => r"\p{L}\p{N}".into(),
                    "xsp" | "xps" => r"\s".into(),
                    "xwd" => WORD.into(),
                    _ => format!(r"\p{{{}}}", name.replace(':', "=")),
                };
                if caret != (c == 'P') { not(&inside) } else { inside }
            }
            _ => return Ok(None),
        }, even)))
    }

    fn escape(&mut self) -> Res<()> {
        let c = self.s.next().ok_or("\\ at end of pattern")?;
        match c {
            'Q' => {
                while !self.ahead(r"\E") {
                    let Some(c) = self.s.next() else { return Ok(()) };
                    self.letter(c);
                }
                self.eat(r"\E");
            }
            'E' => {}
            // A brace behind these is no part of them.
            'b' | 'B' | 'A' | 'z' | 'Z' | 'G' | 'K' => {
                if c == 'K' && self.looks > 0 {
                    return Err("\\K is not allowed in lookarounds".into());
                }
                let brace = self.s.peek() == Some(&'{');
                self.out += &if brace { format!(r"(?:\{c})") } else { format!(r"\{c}") };
                self.last = Last::Nothing;
            }
            'N' if self.ahead("{") && !self.is_repeat() => return Err("\\N{name} is not supported".into()),
            'N' => self.item(r"[^\n]"),
            'R' => self.item(&format!(r"(?>\r\n|[{VERTICAL}])")),
            'X' | 'C' => return Err(format!("\\{c} is not supported here")),
            'g' if self.eat("<") => {
                let t = self.until('>')?;
                self.call(&t)?;
            }
            'g' if self.eat("'") => {
                let t = self.until('\'')?;
                self.call(&t)?;
            }
            'g' | 'k' => {
                let t = match self.s.next() {
                    Some('{') => self.until('}')?.trim().to_owned(),
                    Some('<') if c == 'k' => self.until('>')?,
                    Some('\'') if c == 'k' => self.until('\'')?,
                    Some(d) if c == 'g' && (d.is_ascii_digit() || d == '-' || d == '+') => format!("{d}{}", self.digits(9, 10)),
                    _ => return Err(format!("a name or a number must follow \\{c}")),
                };
                self.reference(&t)?;
            }
            '1'..='9' => {
                let mut look = self.s.clone();
                let mut n = c.to_string();
                while let Some(d) = look.next_if(char::is_ascii_digit) {
                    n.push(d);
                }
                let known = n.len() == 1 || c >= '8' || n.parse::<usize>().is_ok_and(|n| n <= self.groups);
                if known {
                    self.s = look;
                    return self.reference(&n);
                }
                let octal = format!("{c}{}", self.digits(2, 8));
                self.letter(letter(u32::from_str_radix(&octal, 8).unwrap())?);
            }
            c => {
                if let Some(c) = self.coded(c)? {
                    self.letter(c);
                } else if let Some((s, even)) = self.set(c)? {
                    self.item(&if even || !self.flags.caseless { format!("[{s}]") } else { format!("(?-i:[{s}])") });
                } else {
                    return Err("unrecognized character follows \\".into());
                }
            }
        }
        Ok(())
    }
    fn is_repeat(&self) -> bool {
        self.s.clone().skip(1).take_while(|&c| c != '}').all(|c| c.is_ascii_digit() || c == ',' || c == ' ')
    }

    fn class(&mut self) -> Res<()> {
        for (sign, word) in [("[:<:]]", r"\b(?=\w)"), ("[:>:]]", r"\b(?<=\w)")] {
            if self.eat(sign) {
                self.out += word;
                self.last = Last::Nothing;
                return Ok(());
            }
        }
        let missing = || "missing terminating ] for character class".to_owned();
        let not = self.eat("^");
        let mut sets = String::new();
        let mut uneven = false;
        let mut letters: Vec<(char, char)> = vec![];
        let mut first = true;
        let mut quoted = false;
        // A hyphen may make the last single letter the start of a range.
        let mut from = false;
        let mut range = false;
        loop {
            let c = self.s.next().ok_or_else(missing)?;
            let item = match c {
                '\\' if quoted => {
                    if self.eat("E") {
                        quoted = false;
                        continue;
                    }
                    Item::Char('\\')
                }
                c if quoted => Item::Char(c),
                ']' if !first => break,
                ' ' | '\t' if self.flags.more => continue,
                '[' if self.collating_ahead() => return Err("POSIX collating elements are not supported".into()),
                '[' if self.posix_ahead() => {
                    self.s.next();
                    let not = self.eat("^");
                    let name = self.until(':')?;
                    self.s.next();
                    Item::Set(posix(&name, not)?, !matches!(name.as_str(), "upper" | "lower"))
                }
                '\\' => {
                    let c = self.s.next().ok_or("\\ at end of pattern")?;
                    match c {
                        'Q' => {
                            quoted = true;
                            continue;
                        }
                        'E' => continue,
                        'b' => Item::Char('\x08'),
                        '8' | '9' | 'g' => Item::Char(c),
                        '1'..='7' => {
                            let octal = format!("{c}{}", self.digits(2, 8));
                            Item::Char(letter(u32::from_str_radix(&octal, 8).unwrap())?)
                        }
                        'N' | 'R' | 'X' | 'B' => return Err(format!("escape sequence \\{c} is invalid in character class")),
                        c => match self.coded(c)? {
                            Some(c) => Item::Char(c),
                            None => {
                                let (s, even) = self.set(c)?.ok_or("unrecognized character follows \\")?;
                                Item::Set(s, even)
                            }
                        },
                    }
                }
                '-' if from && !range && !matches!(self.s.peek(), Some(']') | None) => {
                    range = true;
                    continue;
                }
                c => Item::Char(c),
            };
            first = false;
            match item {
                Item::Char(c) if range => {
                    let start = letters.last_mut().unwrap();
                    if start.0 > c {
                        return Err("range out of order in character class".into());
                    }
                    start.1 = c;
                    (from, range) = (false, false);
                }
                Item::Char(c) => {
                    letters.push((c, c));
                    from = true;
                }
                Item::Set(s, even) => {
                    let mut next = self.s.clone();
                    if range || (next.next() == Some('-') && next.next().is_some_and(|c| c != ']')) {
                        return Err("invalid range in character class".into());
                    }
                    sets += &s;
                    uneven |= !even;
                    from = false;
                }
            }
        }
        if range {
            letters.push(('-', '-'));
        }
        // Where case does not count it still does for `\p{Lu}`, so the letters beside it are given in both cases.
        let by_hand = uneven && self.flags.caseless;
        if by_hand {
            let mut c = ClassUnicode::new(letters.iter().map(|&(a, b)| ClassUnicodeRange::new(a, b)));
            c.case_fold_simple();
            letters = c.iter().map(|r| (r.start(), r.end())).collect();
        }
        let mut out = String::from(if by_hand { "(?-i:[" } else { "[" });
        if not {
            out.push('^');
        }
        out += &sets;
        for (a, b) in letters {
            literal(&mut out, a);
            if a != b {
                out.push('-');
                literal(&mut out, b);
            }
        }
        out += if by_hand { "])" } else { "]" };
        self.item(&out);
        Ok(())
    }
    /// `[.a.]` or `[=a=]`.
    fn collating_ahead(&self) -> bool {
        let mut s = self.s.clone();
        s.next().is_some_and(|c| {
            let rest: String = s.take_while(|&c| c != '[').collect();
            matches!(c, '.' | '=') && rest.contains(&format!("{c}]"))
        })
    }
    fn posix_ahead(&self) -> bool {
        let mut s = self.s.clone();
        s.next() == Some(':') && {
            let rest: String = s.take(20).collect();
            rest.find(":]").is_some_and(|i| rest[..i].trim_start_matches('^').bytes().all(|b| b.is_ascii_lowercase()))
        }
    }

    /// What follows an opening parenthesis.
    fn group(&mut self) -> Res<()> {
        if self.eat("*") {
            let verb = self.until(')').map_err(|_| "missing closing parenthesis")?;
            if matches!(verb.as_str(), "FAIL" | "F") {
                self.out += "(?!)";
                self.last = Last::Nothing;
                return Ok(());
            }
            return Err(format!("(*{verb}) is not supported here"));
        }
        if self.eat("?") {
            return self.special();
        }
        self.capture("(", String::new())
    }
    fn capture(&mut self, open: &str, name: String) -> Res<()> {
        if !name.is_empty() && !self.twice && self.names.contains(&name) {
            return Err("two named subpatterns have the same name (PCRE2_DUPNAMES not set)".into());
        }
        self.groups += 1;
        self.names.push(name);
        self.inside.push(self.groups);
        self.inside(open)?;
        self.inside.pop();
        self.last = Last::Item;
        Ok(())
    }
    fn inside(&mut self, open: &str) -> Res<()> {
        let (at, solid) = (self.out.len(), self.solid);
        let look = ["(?=", "(?!", "(?<=", "(?<!"].contains(&open);
        self.out += open;
        self.looks += look as usize;
        self.branch()?;
        self.looks -= look as usize;
        self.close()?;
        if look {
            self.solid = solid;
        }
        self.last = if self.solid == solid { Last::Look(at) } else { Last::Item };
        Ok(())
    }
    fn close(&mut self) -> Res<()> {
        if self.s.next() != Some(')') {
            return Err("missing closing parenthesis".into());
        }
        self.out.push(')');
        Ok(())
    }
    fn special(&mut self) -> Res<()> {
        for open in [":", ">", "=", "!", "<=", "<!"] {
            if self.eat(open) {
                return self.inside(&format!("(?{open}"));
            }
        }
        if self.eat("#") {
            self.until(')').map_err(|_| "missing ) after (?# comment")?;
            return Ok(());
        }
        if self.eat("|") {
            return Err("(?| is not supported here".into());
        }
        let named = if self.eat("P<") || self.eat("<") { Some('>') } else { self.eat("'").then_some('\'') };
        if let Some(end) = named {
            let n = name(&self.until(end)?)?;
            return self.capture(&format!("(?<{n}>"), n);
        }
        if self.eat("P=") {
            let n = self.until(')')?;
            return self.reference(&n);
        }
        if self.eat("P>") || self.eat("&") {
            let n = name(&self.until(')')?)?;
            return self.call(&n);
        }
        if self.eat("(") {
            return self.conditional();
        }
        let rest: String = self.s.clone().take_while(|&c| c != ')').take(12).collect();
        if rest == "R" || self.which(&rest).is_ok_and(|n| n.is_some()) || rest.trim_start_matches(['+', '-']).bytes().all(|b| b.is_ascii_digit()) && !rest.is_empty() && rest != "-" {
            self.until(')')?;
            return self.call(if rest == "R" { "0" } else { &rest });
        }
        self.flags()
    }
    fn conditional(&mut self) -> Res<()> {
        self.out += "(?(";
        self.refers = true;
        if self.ahead("?") {
            if !["?=", "?!", "?<=", "?<!"].iter().any(|a| self.ahead(a)) {
                return Err("assertion expected after (?( or (?(?C)".into());
            }
            self.s.next();
            self.special()?;
            self.out.push(')');
        } else {
            let c = self.until(')')?;
            if c == "DEFINE" {
                self.out += "DEFINE)";
            } else if let Some(n) = self.which(&c)? {
                if self.inside.contains(&n) {
                    return Err(WITHIN.into());
                }
                self.out += &format!("{n})");
            } else if c == "R" || c.starts_with("R&") || (c.starts_with('R') && c[1..].bytes().all(|b| b.is_ascii_digit())) || c.starts_with("VERSION") {
                return Err(format!("(?({c}) is not supported here"));
            } else {
                let n = c.trim_matches(['<', '>', '\'']);
                self.out += &format!("<{}>)", name(n)?);
            }
        }
        self.branch()?;
        self.close()?;
        self.last = Last::Item;
        Ok(())
    }
    /// `(?i)` and `(?i-s:…)`.
    fn flags(&mut self) -> Res<()> {
        let before = self.flags;
        let (mut on, mut off) = (String::new(), String::new());
        let mut minus = false;
        if self.eat("^") {
            off = "ims".into();
            self.flags = Flags { extended: false, more: false, caseless: false };
        }
        loop {
            match self.s.next() {
                Some('-') if !minus => minus = true,
                Some('x') => {
                    self.flags.extended = !minus;
                    self.flags.more = self.eat("x") && !minus;
                }
                Some('J') => self.twice = !minus,
                Some(c @ ('i' | 'm' | 's' | 'U')) => {
                    if c == 'i' {
                        self.flags.caseless = !minus;
                    }
                    off.retain(|o| o != c);
                    on.retain(|o| o != c);
                    if minus { &mut off } else { &mut on }.push(c);
                }
                Some(end @ (')' | ':')) => {
                    let flags = if off.is_empty() { on } else { format!("{on}-{off}") };
                    if end == ')' {
                        if !flags.is_empty() {
                            self.out += &format!("(?{flags})");
                        }
                        self.last = Last::Nothing;
                        return Ok(());
                    }
                    let done = self.inside(&format!("(?{flags}:"));
                    self.flags = before;
                    return done;
                }
                Some('n') => return Err("(?n) is not supported here".into()),
                Some(_) => return Err("unrecognized character after (? or (?-".into()),
                None => return Err("missing closing parenthesis".into()),
            }
        }
    }
}

fn name(n: &str) -> Res<String> {
    let ok = n.chars().all(|c| c.is_alphanumeric() || c == '_') && !n.starts_with(|c: char| c.is_ascii_digit()) && !n.is_empty();
    if ok { Ok(n.into()) } else { Err("subpattern name expected".into()) }
}

fn posix(name: &str, not: bool) -> Res<String> {
    let set = match name {
        "alpha" => r"\p{L}",
        "lower" => r"\p{Ll}",
        "upper" => r"\p{Lu}",
        "alnum" => r"\p{L}\p{N}",
        "ascii" => r"\x{0}-\x{7F}",
        "blank" => BLANK,
        "cntrl" => r"\p{Cc}",
        "digit" => r"\p{Nd}",
        "graph" => r"\p{L}\p{M}\p{N}\p{P}\p{S}\p{Cf}",
        "print" => r"\p{L}\p{M}\p{N}\p{P}\p{S}\p{Cf}\p{Zs}",
        "punct" => r"\p{P}\x{24}\x{2B}\x{3C}-\x{3E}\x{5E}\x{60}\x{7C}\x{7E}",
        "space" => SPACE,
        "word" => WORD,
        "xdigit" => r"0-9A-Fa-f\x{FF10}-\x{FF19}\x{FF21}-\x{FF26}\x{FF41}-\x{FF46}",
        _ => return Err("unknown POSIX class name".into()),
    };
    Ok(if not { format!("[^{set}]") } else { set.into() })
}

#[cfg(test)]
mod tests {
    use crate::find::{Finder, Options};

    fn finds(query: &str, line: &str) -> String {
        match Finder::new(query, Options { regex: true, ..Options::default() }) {
            Ok(f) => f.ranges(line).iter().map(|r| format!("{}-{}", r.start, r.end)).collect::<Vec<_>>().join(" "),
            Err(e) => e,
        }
    }

    /// Signs that `fancy-regex` alone reads in another way, or not at all.
    #[test]
    fn signs_mean_what_they_did() {
        for (query, line, found) in [
            (r"\h+", "fa  be\t", "2-4 6-7"),
            (r"[\h]", "f a", "1-2"),
            (r"\H+", "fa  be", "0-2 4-6"),
            (r"\<a\>", "a <a>", "2-5"),
            (r"[a&&b]", "a&b", "0-1 1-2 2-3"),
            (r"[a--b]", "invalid", "The regular expression is not valid: range out of order in character class."),
            (r"[[a]b]", "ab] [b]", "0-3 4-7"),
            (r"[~~]", "a~", "1-2"),
            (r"\p{Lu}", "aBÉé", "1-2 2-4"),
            (r"[\p{Lu}x]", "aBxXb", "1-2 2-3 3-4"),
            (r"\Qa.b\E.", "axb a.bc", "4-8"),
            (r"\101\x42\x{43}\o{104}", "xABCD", "1-5"),
            (r"a{,2}", "aaa", "0-2 2-3 3-3"),
            (r"{a}", "{a}", "0-3"),
            (r"a*", "aab", "0-2 2-2 3-3"),
            (r"|a", "aa", "0-0 0-1 1-1 1-2 2-2"),
            (r"(?=a)*a", "a", "0-1"),
            (r"(?:)*b", "ab", "1-2"),
            (r"(?x) a b # c", "ab", "0-2"),
            (r"(?x)[ ]", "a b", "1-2"),
            (r"\((?:[^()]|(?R))*\)", "x(a(b)c)(", "1-8"),
            (r"[[:alpha:]]+", "ab1éệ", "0-2 3-8"),
            (r"(a)\g{-1}\g1", "aaa", "0-3"),
            (r"[]a]", "]a", "0-1 1-2"),
            (r"\d", "٣", "0-2"),
        ] {
            assert_eq!(finds(query, line), found, "{query} in {line}");
        }
    }

    #[test]
    fn what_cannot_be_said_is_refused() {
        for (query, why) in [
            ("a**", "quantifier"),
            (r"\X", "not supported"),
            ("(?|a|b)", "not supported"),
            (r"(a)(b)(?1)", "a call of a group"),
            (r"(a\1)", "from within"),
            (r"[z-a]", "out of order"),
            (r"[a-\d]", "invalid range"),
            (r"\i", "unrecognized"),
            (r"(a", "missing closing"),
            (r"a)", "unmatched"),
            (r"[a", "missing terminating"),
            (r"\3", "non-existent"),
            (r"(?<a>x)(?<a>y)", "same name"),
            (r"(?=\K)", "lookarounds"),
        ] {
            let said = finds(query, "aa");
            assert!(said.starts_with("The regular expression is not valid: ") && said.contains(why), "{query}: {said}");
        }
        assert!(finds(&"(".repeat(5000), "").contains("nested"));
    }
}
