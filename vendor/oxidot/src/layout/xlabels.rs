//! Places head, tail and external labels beside their node or edge end, clear of nodes and of each other
//! (`addXLabels` of `lib/common/postproc.c` and `lib/label/xlabels.c`). Euklid Editor.
//!
//! Coordinates are Graphviz' own: y grows upwards and the ranks of a flipped graph run along y too.

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Tag {
    pub size: Pt,
    /// Lower left corner once placed.
    pub pos: Pt,
    pub set: bool,
}

/// Something a label must keep clear of: a node, a placed label, or the point that a label belongs to.
#[derive(Clone, Copy, Debug)]
pub struct Object {
    /// Lower left corner.
    pub pos: Pt,
    pub size: Pt,
    pub label: Option<Tag>,
}

type Rect = [i64; 4];

fn object_rect(o: &Object) -> Rect {
    [o.pos.x as i64, o.pos.y as i64, (o.pos.x + o.size.x) as i64, (o.pos.y + o.size.y) as i64]
}

fn tag_rect(t: &Tag) -> Rect {
    [t.pos.x as i64, t.pos.y as i64, (t.pos.x + t.size.x) as i64, (t.pos.y + t.size.y) as i64]
}

fn overlap(r: &Rect, s: &Rect) -> f64 {
    if r[2] < s[0] || r[0] > s[2] || r[3] < s[1] || r[1] > s[3] {
        return 0.0;
    }
    let width = r[2].min(s[2]) - r[0].max(s[0]);
    let height = r[3].min(s[3]) - r[1].max(s[1]);
    (width * height) as f64
}

/// The place of a point on the Hilbert curve of order `n` (`hd_hil_s_from_xy`).
fn hilbert(x: i32, y: i32, n: u32) -> i32 {
    let (mut x, mut y, mut s) = (x, y, 0i32);
    for i in (0..n).rev() {
        let (xi, yi) = ((x >> i) & 1, (y >> i) & 1);
        s = s.wrapping_mul(4).wrapping_add(2 * xi + (xi ^ yi));
        x ^= y;
        y ^= x & (yi - 1);
        x ^= y;
        x ^= -xi & (yi - 1);
        y ^= -xi & (yi - 1);
    }
    s
}

#[derive(Clone, Copy)]
struct Best {
    count: usize,
    area: f64,
    pos: Pt,
}

struct Placer<'a> {
    objects: &'a mut [Object],
    /// The order in which Graphviz' tree gives the objects back.
    order: Vec<usize>,
}

impl Placer<'_> {
    /// What the label of `at` meets where it stands (`xlintersections`).
    fn meets(&self, at: usize, first: &mut Option<usize>) -> Best {
        let tag = self.objects[at].label.expect("a label");
        let mut best = Best { count: 0, area: 0.0, pos: tag.pos };
        for (i, o) in self.objects.iter().enumerate() {
            if i == at || (o.size.x > 0.0 && o.size.y > 0.0) {
                continue;
            }
            // the width is compared with the height of the label, as Graphviz has it
            if o.pos.x > tag.pos.x && o.pos.x < tag.pos.x + tag.size.y && o.pos.y > tag.pos.y && o.pos.y < tag.pos.y + tag.size.y {
                best.count += 1;
            }
        }
        let rect = tag_rect(&tag);
        let mut record = |i: usize, area: f64| -> f64 {
            let Some(old) = *first else {
                *first = Some(i);
                return area;
            };
            let old = &self.objects[old];
            let mut most = 0.0;
            let a = overlap(&rect, &object_rect(old));
            if a > area {
                most = a;
            }
            if let Some(t) = &old.label {
                let a = overlap(&rect, &tag_rect(t));
                if a > area {
                    most = a.max(most);
                }
            }
            if most > 0.0 {
                return most;
            }
            *first = Some(i);
            area
        };
        for &i in &self.order {
            if i == at {
                continue;
            }
            let o = &self.objects[i];
            let area = overlap(&rect, &object_rect(o));
            if area > 0.0 {
                best.count += 1;
                best.area += record(i, area);
            }
            if let Some(t) = o.label.filter(|t| t.set) {
                let area = overlap(&rect, &tag_rect(&t));
                if area > 0.0 {
                    best.count += 1;
                    best.area += record(i, area);
                }
            }
        }
        best
    }

    /// Tries the places around an object and keeps the first that is free, else the one that covers the least
    /// (`xladjust`).
    fn place(&mut self, at: usize) -> Best {
        let Object { pos, size, label } = self.objects[at];
        let tag = label.expect("a label").size;
        let step = (2.0 * tag.x + size.x) / 8.0;
        let (left, mid, right) = (pos.x - tag.x, pos.x, pos.x + size.x);
        let (top, level, bottom) = (pos.y + size.y, pos.y, pos.y - tag.y);
        let mut first = None;
        let mut best: Option<Best> = None;
        let mut spots = vec![
            (left, top),
            (left, level),
            (left, bottom),
            (mid, top),
            (mid, bottom),
            (right, top),
            (right, level),
            (right, bottom),
        ];
        let mut k = 0;
        while k < spots.len() {
            let (x, y) = spots[k];
            if let Some(t) = &mut self.objects[at].label {
                t.pos = Pt { x, y };
            }
            let now = self.meets(at, &mut first);
            if now.count == 0 {
                return now;
            }
            if best.is_none_or(|b| now.area < b.area) {
                best = Some(now);
            }
            k += 1;
            // along the lower edge, from right to left
            if k == 8 && first.is_some() && step > 0.0 {
                let mut x = right;
                while x >= left {
                    spots.push((x, bottom));
                    x -= step;
                }
            }
        }
        best.expect("a place")
    }
}

/// Gives every label a place (`placeLabels` with `forcelabels`).
pub fn place(objects: &mut [Object], corner: Pt) {
    let most = corner.x.max(corner.y) as i64;
    let levels = if most <= 0 { 0 } else { 64 - most.leading_zeros() };
    let mut keyed: Vec<(i32, usize)> = objects
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let t = o.label.map_or(Pt::default(), |l| l.size);
            let (x0, y0) = ((o.pos.x - t.x).floor() as i32, (o.pos.y - t.y).floor() as i32);
            let (x1, y1) = ((o.pos.x + o.size.x + t.x).ceil() as i32, (o.pos.y + o.size.y + t.y).ceil() as i32);
            (hilbert(x0 + (x1 - x0) / 2, y0 + (y1 - y0) / 2, levels.min(31)), i)
        })
        .collect();
    keyed.sort_by_key(|k| k.0);
    let order = keyed.into_iter().rev().map(|k| k.1).collect();
    let mut placer = Placer { objects, order };
    for i in 0..placer.objects.len() {
        if placer.objects[i].label.is_none() {
            continue;
        }
        let best = placer.place(i);
        if let Some(t) = &mut placer.objects[i].label {
            t.pos = best.pos;
            t.set = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(x: f64, y: f64) -> Option<Tag> {
        Some(Tag { size: Pt { x, y }, pos: Pt::default(), set: false })
    }

    #[test]
    fn labels_stand_beside_the_ends_of_an_edge() {
        // two boxes, one above the other, and an edge between them
        let point = |x, y, l| Object { pos: Pt { x, y }, size: Pt::default(), label: l };
        let node = |x, y| Object { pos: Pt { x, y }, size: Pt { x: 40.0, y: 40.0 }, label: None };
        let mut objects = [node(0.0, 100.0), point(20.0, 100.0, tag(8.0, 12.0)), point(20.0, 40.0, tag(8.0, 12.0)), node(0.0, 0.0)];
        place(&mut objects, Pt { x: 40.0, y: 140.0 });
        assert_eq!(objects[1].label.unwrap().pos, Pt { x: 12.0, y: 88.0 });
        assert_eq!(objects[2].label.unwrap().pos, Pt { x: 12.0, y: 40.0 });
    }

    #[test]
    fn a_label_moves_off_another_one() {
        let point = |x, y, l| Object { pos: Pt { x, y }, size: Pt::default(), label: l };
        let mut objects = [point(20.0, 20.0, tag(10.0, 10.0)), point(21.0, 21.0, tag(10.0, 10.0))];
        place(&mut objects, Pt { x: 40.0, y: 40.0 });
        let (a, b) = (objects[0].label.unwrap(), objects[1].label.unwrap());
        assert_eq!(overlap(&tag_rect(&a), &tag_rect(&b)), 0.0);
    }
}
