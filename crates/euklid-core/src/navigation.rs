//! Go Back / Go Forward between caret locations.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Location {
    pub document: u64,
    pub line: usize,
    pub column: usize,
}

pub struct History {
    near_lines: usize,
    capacity: usize,
    back: Vec<Location>,
    forward: Vec<Location>,
}

impl Default for History {
    fn default() -> Self {
        Self::new(10, 50)
    }
}

impl History {
    pub fn new(near_lines: usize, capacity: usize) -> Self {
        Self { near_lines, capacity: capacity.max(1), back: vec![], forward: vec![] }
    }

    fn near(n: usize, a: &Location, b: &Location) -> bool {
        a.document == b.document && a.line.abs_diff(b.line) < n
    }

    fn push(n: usize, cap: usize, stack: &mut Vec<Location>, l: Location) {
        match stack.last_mut() {
            Some(last) if Self::near(n, last, &l) => *last = l,
            _ => {
                stack.push(l);
                if stack.len() > cap {
                    stack.remove(0);
                }
            }
        }
    }

    /// The caret moved, not through `back` or `forward`.
    pub fn note_move(&mut self, from: Location, to: Location) {
        if Self::near(self.near_lines, &from, &to) {
            return;
        }
        Self::push(self.near_lines, self.capacity, &mut self.back, from);
        self.forward.clear();
    }

    pub fn go_back(&mut self, current: Location) -> Option<Location> {
        while self.back.last().is_some_and(|l| Self::near(self.near_lines, l, &current)) {
            self.back.pop();
        }
        let target = self.back.pop()?;
        Self::push(self.near_lines, self.capacity, &mut self.forward, current);
        Some(target)
    }

    pub fn go_forward(&mut self, current: Location) -> Option<Location> {
        while self.forward.last().is_some_and(|l| Self::near(self.near_lines, l, &current)) {
            self.forward.pop();
        }
        let target = self.forward.pop()?;
        Self::push(self.near_lines, self.capacity, &mut self.back, current);
        Some(target)
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Forgets every location in a closed document.
    pub fn remove_document(&mut self, document: u64) {
        let n = self.near_lines;
        for s in [&mut self.back, &mut self.forward] {
            s.retain(|l| l.document != document);
            s.dedup_by(|b, a| Self::near(n, a, b));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk() {
        let at = |d, line| Location { document: d, line, column: 0 };
        let mut h = History::default();
        h.note_move(at(1, 0), at(1, 5));
        assert!(!h.can_go_back());
        h.note_move(at(1, 5), at(1, 100));
        h.note_move(at(1, 100), at(2, 0));
        assert_eq!(h.go_back(at(2, 0)), Some(at(1, 100)));
        assert_eq!(h.go_back(at(1, 100)), Some(at(1, 5)));
        assert_eq!(h.go_back(at(1, 5)), None);
        assert_eq!(h.go_forward(at(1, 5)), Some(at(1, 100)));
        h.remove_document(2);
        assert!(!h.can_go_forward());
    }
}
