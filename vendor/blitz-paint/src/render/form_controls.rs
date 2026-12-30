//! Euklid Editor: what is in a form, drawn as Chromium 158 draws it (measured there).
use super::ElementCx;
use crate::color::{Color, ToColorColor as _};
use anyrender::{AntiAliasing, PaintScene};
use blitz_dom::{local_name, CopyStyleGetters as _};
use kurbo::{Affine, BezPath, Cap, Circle, Ellipse, Join, Point, Rect, RoundedRect, Shape, Stroke};
use peniko::Fill;
use style::values::specified::BorderStyle;
use style::values::specified::box_::Appearance;

const LINE: Color = Color::from_rgb8(118, 118, 118);
const LINE_OFF: Color = Color::from_rgb8(209, 209, 209);
const BLUE: Color = Color::from_rgb8(0, 117, 255);
const GROUND: Color = Color::from_rgb8(239, 239, 239);

/// A field or a button that looks as the browser has it, not as the page does.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Field {
    Words,
    Button,
}

impl ElementCx<'_, '_> {
    fn off(&self) -> bool {
        self.node.attr(local_name!("disabled")).is_some()
    }
    fn natural(&self) -> bool {
        self.style.get_box().appearance != Appearance::None
    }
    /// The page has set neither edge nor ground: they still have the colours that only the sheet of `site.rs` gives them.
    pub(super) fn own_look(&self) -> Option<Field> {
        let name = &self.element.name.local;
        if *name != local_name!("input") && *name != local_name!("button") {
            return None;
        }
        let ink = self.style.clone_color();
        let ground = self.style.get_background().background_color.resolve_to_absolute(&ink).as_srgb_color();
        let bytes = |c: Color| {
            let c = c.to_rgba8();
            (c.r, c.g, c.b, c.a)
        };
        let field = match bytes(ground) {
            (255, 255, 254, 255) => Field::Words,
            (239, 239, 240, 255) => Field::Button,
            _ => return None,
        };
        let b = self.style.get_border();
        let mark = match field {
            Field::Words => (BorderStyle::Inset, (118, 118, 119, 255)),
            Field::Button => (BorderStyle::Outset, (0, 0, 1, 255)),
        };
        let sides = [
            (b.border_top_style, &b.border_top_color),
            (b.border_right_style, &b.border_right_color),
            (b.border_bottom_style, &b.border_bottom_color),
            (b.border_left_style, &b.border_left_color),
        ];
        let plain = sides.iter().all(|(s, c)| (*s, bytes(c.resolve_to_absolute(&ink).as_srgb_color())) == mark);
        let round = self.frame.border_box_shape().bounding_box();
        let sharp = self.frame.border_box_path().area().abs() >= round.area() * 0.9999;
        (plain && sharp && self.natural()).then_some(field)
    }
    /// A box with a line around it that is one pixel wide.
    fn plate(&self, scene: &mut impl PaintScene, r: Rect, round: f64, ground: Color, line: Color) {
        let k = self.scale.round().max(1.0);
        let r = r.inset(-k / 2.0);
        let r = RoundedRect::from_rect(r, round * self.scale - k / 2.0);
        scene.fill(Fill::NonZero, self.transform, ground, None, &r, AntiAliasing::Enabled);
        scene.stroke(&Stroke::new(k), self.transform, line, None, &r, AntiAliasing::Enabled);
    }
    pub(super) fn draw_field(&self, scene: &mut impl PaintScene, field: Field) {
        let (round, ground) = match (field, self.off()) {
            (Field::Words, false) => (2.0, Color::WHITE),
            (Field::Words, true) => (2.0, Color::from_rgb8(249, 249, 249)),
            (Field::Button, _) => (3.0, GROUND),
        };
        let line = if self.off() { LINE_OFF } else { LINE };
        self.plate(scene, self.frame.border_box, round, ground, line);
    }

    pub(super) fn draw_input(&self, scene: &mut impl PaintScene) {
        let name = &self.element.name.local;
        // The place of a picture that is not there.
        if self.element.attrs().iter().any(|a| a.name.local == local_name!("class") && a.value.starts_with("euklid-gone")) {
            let r = self.frame.content_box();
            let k = self.scale.round().max(1.0);
            if r.width() > 2.0 * k && r.height() > 2.0 * k {
                scene.stroke(&Stroke::new(k), self.transform, Color::from_rgb8(192, 192, 192), None, &r.inset(-k / 2.0), AntiAliasing::Enabled);
            }
            return;
        }
        if !self.natural() {
            return;
        }
        if *name == local_name!("select") {
            if self.node.attr(local_name!("multiple")).is_none() && self.node.attr(local_name!("size")).is_none_or(|s| matches!(s.trim(), "" | "0" | "1")) {
                self.draw_arrow(scene);
            }
            return;
        }
        if *name != local_name!("input") {
            return;
        }
        let kind = self.node.attr(local_name!("type")).unwrap_or("").to_ascii_lowercase();
        let kind = kind.trim();
        if let Some(checked) = self.element.checkbox_input_checked() {
            return self.draw_choice(scene, kind == "radio", checked);
        }
        match kind {
            "range" => self.draw_range(scene),
            "color" => {
                let color = self.node.attr(local_name!("value")).and_then(hex).unwrap_or(Color::BLACK);
                let k = self.scale;
                let r = self.frame.border_box;
                let r = Rect::new(r.x0 + 5.0 * k, r.y0 + 6.0 * k, (r.x1 - 5.0 * k).max(r.x0 + 6.0 * k), (r.y1 - 6.0 * k).max(r.y0 + 7.0 * k));
                self.plate(scene, r, 0.5, color, LINE);
            }
            "date" | "month" | "week" | "datetime-local" => self.draw_calendar(scene, false),
            "time" => self.draw_calendar(scene, true),
            _ => {}
        }
    }

    fn draw_choice(&self, scene: &mut impl PaintScene, round: bool, checked: bool) {
        let b = self.frame.border_box;
        let size = b.width().min(b.height());
        let (at, k) = (b.center() - (size / 2.0, size / 2.0), size / 13.0);
        let to = self.transform * Affine::translate(at.to_vec2()) * Affine::scale(k);
        let ink = if self.off() { LINE_OFF } else { BLUE };
        let (line, ground) = if self.off() { (LINE_OFF, Color::from_rgb8(248, 248, 248)) } else { (LINE, Color::WHITE) };
        let thin = Stroke::new(1.0);
        let aa = AntiAliasing::Enabled;
        if round {
            let ring = Circle::new((6.5, 6.5), 6.0);
            scene.fill(Fill::NonZero, to, ground, None, &ring, aa);
            scene.stroke(&thin, to, if checked { ink } else { line }, None, &ring, aa);
            if checked {
                scene.fill(Fill::NonZero, to, ink, None, &Circle::new((6.5, 6.5), 4.0), aa);
            }
        } else if checked {
            scene.fill(Fill::NonZero, to, ink, None, &RoundedRect::new(0.0, 0.0, 13.0, 13.0, 2.0), aa);
            let mut tick = BezPath::new();
            tick.move_to((2.8, 6.9));
            tick.line_to((5.2, 9.3));
            tick.line_to((10.3, 3.4));
            let pen = Stroke { width: 1.9, join: Join::Miter, start_cap: Cap::Butt, end_cap: Cap::Butt, ..Default::default() };
            scene.stroke(&pen, to, if self.off() { Color::from_rgb8(243, 243, 243) } else { Color::WHITE }, None, &tick, aa);
        } else {
            let r = RoundedRect::new(0.5, 0.5, 12.5, 12.5, 1.5);
            scene.fill(Fill::NonZero, to, ground, None, &r, aa);
            scene.stroke(&thin, to, line, None, &r, aa);
        }
    }

    fn draw_range(&self, scene: &mut impl PaintScene) {
        let of = |n, or: f64| self.node.attr(n).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(or);
        let least = of(local_name!("min"), 0.0);
        let most = of(local_name!("max"), 100.0).max(least);
        let value = of(local_name!("value"), (least + most) / 2.0).clamp(least, most);
        let part = if most > least { (value - least) / (most - least) } else { 0.0 };
        let (k, b) = (self.scale, self.frame.border_box);
        let y = b.center().y;
        let track = Rect::new(b.x0 + k, y - 4.0 * k, (b.x1 - k).max(b.x0 + 2.0 * k), y + 4.0 * k);
        let (ink, line, ground) = if self.off() { (Color::from_rgb8(203, 203, 203), LINE_OFF, Color::from_rgb8(250, 250, 250)) } else { (BLUE, Color::from_rgb8(178, 178, 178), GROUND) };
        self.plate(scene, track, 4.0, ground, line);
        let x = b.x0 + 8.0 * k + part * (b.width() - 16.0 * k).max(0.0);
        let done = RoundedRect::new(track.x0, track.y0, x, track.y1, (4.0 * k, 0.0, 0.0, 4.0 * k));
        scene.fill(Fill::NonZero, self.transform, ink, None, &done, AntiAliasing::Enabled);
        scene.fill(Fill::NonZero, self.transform, ink, None, &Circle::new((x, y), 7.7 * k), AntiAliasing::Enabled);
    }

    /// The arrow of a list to choose from.
    fn draw_arrow(&self, scene: &mut impl PaintScene) {
        let (k, b) = (self.scale, self.frame.border_box);
        let (x, y) = (b.x1 - 9.0 * k, b.center().y);
        let mut p = BezPath::new();
        for (i, (a, c)) in [(-3.8, -1.9), (0.0, 1.9), (3.8, -1.9)].into_iter().enumerate() {
            let at = Point::new(x + a * k, y + c * k);
            if i == 0 { p.move_to(at) } else { p.line_to(at) }
        }
        let ink = self.style.clone_color().as_srgb_color();
        let pen = Stroke { width: 2.0 * k, join: Join::Miter, start_cap: Cap::Butt, end_cap: Cap::Butt, ..Default::default() };
        scene.stroke(&pen, self.transform, ink, None, &p, AntiAliasing::Enabled);
    }

    fn draw_calendar(&self, scene: &mut impl PaintScene, clock: bool) {
        let (k, b) = (self.scale, self.frame.content_box());
        let to = self.transform * Affine::translate((b.x1 - 14.0 * k, b.center().y - 6.0 * k)) * Affine::scale(k);
        let ink = Color::from_rgb8(28, 28, 28);
        let aa = AntiAliasing::Enabled;
        if clock {
            scene.stroke(&Stroke::new(1.3), to, ink, None, &Ellipse::new((5.5, 6.0), (5.3, 5.3), 0.0), aa);
            let mut p = BezPath::new();
            p.move_to((5.4, 3.0));
            p.line_to((5.4, 6.3));
            p.line_to((7.8, 7.7));
            scene.stroke(&Stroke::new(1.1), to, ink, None, &p, aa);
        } else {
            scene.stroke(&Stroke::new(1.1), to, ink, None, &Rect::new(0.6, 1.8, 10.4, 11.4), aa);
            scene.fill(Fill::NonZero, to, ink, None, &Rect::new(0.6, 1.5, 10.4, 4.0), aa);
            for x in [2.4, 7.6] {
                scene.fill(Fill::NonZero, to, ink, None, &Rect::new(x, 0.0, x + 1.1, 2.0), aa);
            }
        }
    }
}

fn hex(s: &str) -> Option<Color> {
    let n = u32::from_str_radix(s.trim().strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some(Color::from_rgb8((n >> 16) as u8, (n >> 8) as u8, n as u8))
}
