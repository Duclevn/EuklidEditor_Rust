//! Auto-closing brackets and quotes (Settings > Editor, off by default): the rules alone.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// Type the character as usual.
    None,
    /// Insert the character and its closer, caret between.
    InsertPair,
    /// Put the character before and its closer after the selection.
    Wrap,
    /// Move past the character that is already there.
    StepOver,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii()
}

/// A pair opens only in front of the end of the text, white space or closing punctuation.
fn closes_before(after: Option<char>) -> bool {
    after.is_none_or(|c| " \t\r\n;:.,=}])>".contains(c))
}

pub fn closer_for(opener: char) -> Option<char> {
    Some(match opener {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' | '\'' | '`' => opener,
        _ => return None,
    })
}

pub fn handles(typed: char) -> bool {
    "()[]{}\"'`".contains(typed)
}

pub fn decide(typed: char, before: Option<char>, after: Option<char>, has_selection: bool) -> Action {
    match typed {
        '(' | '[' | '{' => {
            if has_selection {
                Action::Wrap
            } else if closes_before(after) {
                Action::InsertPair
            } else {
                Action::None
            }
        }
        '"' | '\'' | '`' => {
            if has_selection {
                return Action::Wrap;
            }
            if after == Some(typed) {
                return Action::StepOver;
            }
            if before.is_some_and(|b| is_word(b) || b == typed || b == '\\') {
                return Action::None;
            }
            if closes_before(after) {
                Action::InsertPair
            } else {
                Action::None
            }
        }
        ')' | ']' | '}' if !has_selection && after == Some(typed) => Action::StepOver,
        _ => Action::None,
    }
}

/// `before` and `after` are an opener and its own closer (Backspace deletes both).
pub fn is_empty_pair(before: Option<char>, after: Option<char>) -> bool {
    before.and_then(closer_for).is_some_and(|c| after == Some(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        assert_eq!(decide('(', None, None, false), Action::InsertPair);
        assert_eq!(decide('(', None, Some('a'), false), Action::None);
        assert_eq!(decide('(', None, Some('a'), true), Action::Wrap);
        assert_eq!(decide('[', Some('x'), Some(';'), false), Action::InsertPair);
        assert_eq!(decide(')', Some('('), Some(')'), false), Action::StepOver);
        assert_eq!(decide(')', None, Some('x'), false), Action::None);
        assert_eq!(decide('\'', Some('n'), None, false), Action::None); // don't
        assert_eq!(decide('"', Some('\\'), None, false), Action::None);
        assert_eq!(decide('"', Some('"'), None, false), Action::None); // third quote of """
        assert_eq!(decide('"', Some(' '), Some('"'), false), Action::StepOver);
        assert_eq!(decide('"', Some('é'), None, false), Action::None);
        assert_eq!(decide('"', Some('='), None, false), Action::InsertPair);
        assert!(is_empty_pair(Some('{'), Some('}')) && !is_empty_pair(Some('{'), Some(']')) && !is_empty_pair(None, None));
    }
}
