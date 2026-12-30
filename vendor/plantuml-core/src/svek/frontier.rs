//! Moves the frame of a composite state onto its entry and exit points (`FrontierCalculator`,
//! `Cluster.manageEntryExitPoint`). Euklid Editor.

use crate::klimt::dotpath::RectangleArea;
use crate::skin::Rankdir;

type Point = (f64, f64);

const DELTA: f64 = 18.0;

pub fn frame(initial: RectangleArea, insides: &[RectangleArea], points: &[Point], rankdir: Rankdir, min_width: Option<f64>) -> RectangleArea {
    let mut core = insides
        .iter()
        .copied()
        .reduce(|a, b| {
            RectangleArea::new(a.min_x.min(b.min_x), a.min_y.min(b.min_y), a.max_x.max(b.max_x), a.max_y.max(b.max_y))
        })
        .unwrap_or_else(|| {
            let c = initial.center();
            RectangleArea::new(c.0 - 1.0, c.1 - 1.0, c.0 + 1.0, c.1 + 1.0)
        });
    for p in points {
        core = RectangleArea::new(core.min_x.min(p.0), core.min_y.min(p.1), core.max_x.max(p.0), core.max_y.max(p.1));
    }
    let any = |test: &dyn Fn(&Point) -> bool| points.iter().any(test);
    let (left, right) = (any(&|p| p.0 == core.min_x), any(&|p| p.0 == core.max_x));
    let (top, bottom) = (any(&|p| p.1 == core.min_y), any(&|p| p.1 == core.max_y));
    if !left {
        core.min_x = initial.min_x;
    }
    if !right {
        core.max_x = initial.max_x;
    }
    if !top {
        core.min_y = initial.min_y;
    }
    if !bottom {
        core.max_y = initial.max_y;
    }
    let (mut push_left, mut push_right, mut push_top, mut push_bottom) = (false, false, false, false);
    for p in points {
        if p.1 == core.min_y || p.1 == core.max_y {
            push_right |= (p.0 - core.max_x).abs() < DELTA;
            push_left |= (p.0 - core.min_x).abs() < DELTA;
        }
        if p.0 == core.min_x || p.0 == core.max_x {
            push_bottom |= (p.1 - core.max_y).abs() < DELTA;
            push_top |= (p.1 - core.min_y).abs() < DELTA;
        }
    }
    for p in points {
        let on_x = p.0 == core.min_x || p.0 == core.max_x;
        let on_y = p.1 == core.min_y || p.1 == core.max_y;
        if rankdir == Rankdir::LeftToRight {
            push_left &= !(p.0 == core.min_x && on_y);
            push_right &= !(p.0 == core.max_x && on_y);
        } else {
            push_top &= !(p.1 == core.min_y && on_x);
            push_bottom &= !(p.1 == core.max_y && on_x);
        }
    }
    if push_right {
        core.max_x += DELTA;
    }
    if push_left {
        core.min_x -= DELTA;
    }
    if push_bottom {
        core.max_y += DELTA;
    }
    if push_top {
        core.min_y -= DELTA;
    }
    if let Some(min_width) = min_width {
        let delta = core.width() - min_width;
        if delta < 0.0 {
            let shift = (initial.min_x - (core.min_x + delta / 2.0)).max(0.0);
            core.min_x += delta / 2.0 + shift;
            core.max_x += -delta / 2.0 + shift;
        }
    }
    core
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_goes_through_the_points() {
        let initial = RectangleArea::new(0.0, 0.0, 100.0, 100.0);
        let inside = [RectangleArea::new(30.0, 40.0, 70.0, 60.0)];
        let r = frame(initial, &inside, &[(50.0, 20.0), (50.0, 80.0)], Rankdir::TopToBottom, None);
        assert_eq!((r.min_x, r.min_y, r.max_x, r.max_y), (0.0, 20.0, 100.0, 80.0));
    }

    #[test]
    fn a_wide_title_widens_the_frame() {
        let initial = RectangleArea::new(0.0, 0.0, 40.0, 100.0);
        let r = frame(initial, &[], &[(20.0, 20.0)], Rankdir::TopToBottom, Some(80.0));
        assert_eq!((r.min_x, r.max_x), (0.0, 80.0));
    }
}
