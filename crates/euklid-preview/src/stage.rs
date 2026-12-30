//! One picture or drawing on a background, to look at closely.
use crate::draw::{Drawing, Picture};
use crate::viewer::{Back, Colors, Extent, Pointer, Viewer, Wake};
use euklid_paint::{with_page_text, Align, Canvas, FontKind, Rect, SpanStyle};
use std::sync::{mpsc, Arc};

const LEAST: f32 = 0.1;
const MOST: f32 = 8.0;
/// A drawing of fewer pixels is painted whole and kept while it is moved about.
const WHOLE: f64 = 8_000_000.0;

pub enum Source {
    Picture(Arc<Vec<u8>>),
    /// The text of an SVG.
    Drawing(String),
}
enum Shown {
    /// The picture, then halves of the one before, for a smooth small one.
    Pixels(Vec<Picture>, bool),
    Vector(Drawing),
}

pub struct Stage {
    shown: Option<Shown>,
    problem: Option<String>,
    /// A picture was asked for last, not a drawing.
    picture: bool,
    /// Loads in a thread; only the last one asked for counts.
    turn: u64,
    busy: bool,
    next: Option<Source>,
    done: (mpsc::Sender<(u64, Result<Shown, String>)>, mpsc::Receiver<(u64, Result<Shown, String>)>),
    colors: Colors,
    wake: Wake,
    back: Back,
    /// The background was picked by hand.
    chosen: bool,
    size: (f32, f32),
    k: f32,
    all_zoom: f32,
    /// `None` shrinks what is larger than the view.
    own_zoom: Option<f32>,
    at: (f64, f64),
    held: Option<(f32, f32, f64, f64)>,
    painted: Option<(f32, [i64; 4], Picture)>,
}

fn load(s: Source) -> Result<Shown, String> {
    match s {
        Source::Picture(b) => {
            let mut v = vec![crate::image::decode(&b)?];
            while v.last().unwrap().width.min(v.last().unwrap().height) > 64 {
                v.push(half(v.last().unwrap()));
            }
            Ok(Shown::Pixels(v, crate::image::is_animated(&b)))
        }
        Source::Drawing(text) => Drawing::of_file(&text).map(Shown::Vector).map_err(|e| format!("This SVG could not be drawn: {e}.")),
    }
}

/// Each pixel is the mean of four.
fn half(p: &Picture) -> Picture {
    let (w, h) = (p.width as usize, p.height as usize);
    let (nw, nh) = (w / 2, h / 2);
    let mut out = vec![0u8; nw * nh * 4];
    for (y, row) in out.chunks_exact_mut(nw * 4).enumerate() {
        let (a, b) = (&p.data[2 * y * w * 4..], &p.data[(2 * y + 1) * w * 4..]);
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let i = x * 8;
            for c in 0..4 {
                px[c] = ((a[i + c] as u16 + a[i + 4 + c] as u16 + b[i + c] as u16 + b[i + 4 + c] as u16 + 2) / 4) as u8;
            }
        }
    }
    Picture { width: nw as u32, height: nh as u32, data: Arc::new(out) }
}

impl Stage {
    pub fn new(colors: Colors, wake: Wake) -> Self {
        Self {
            shown: None,
            problem: None,
            picture: false,
            turn: 0,
            busy: false,
            next: None,
            done: mpsc::channel(),
            colors,
            wake,
            back: Back::Light,
            chosen: false,
            size: (0.0, 0.0),
            k: 1.0,
            all_zoom: 1.0,
            own_zoom: None,
            at: (0.0, 0.0),
            held: None,
            painted: None,
        }
    }
    /// Shows something else. What stood there stays until it is ready.
    pub fn show(&mut self, s: Source) {
        if !self.chosen {
            self.back = Back::Light;
        }
        if self.busy {
            self.next = Some(s);
            return;
        }
        self.busy = true;
        self.picture = matches!(s, Source::Picture(_));
        self.turn += 1;
        let (turn, done, wake) = (self.turn, self.done.0.clone(), self.wake.clone());
        let run = move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| load(s))).unwrap_or_else(|_| Err("This could not be drawn.".into()));
            let _ = done.send((turn, r));
            wake();
        };
        // The reader of SVG recurses with the drawing.
        if std::thread::Builder::new().name("stage".into()).stack_size(64 << 20).spawn(run).is_err() {
            self.busy = false;
        }
    }
    /// Why the picture is not shown, when there is none; a drawing says so where it stands.
    pub fn refusal(&self) -> Option<(String, String)> {
        self.problem.clone().filter(|_| self.shown.is_none() && self.picture).map(|p| (String::new(), p))
    }
    /// Why a drawing is not shown, when nothing stands in its place.
    pub fn failed(&mut self) -> Option<String> {
        self.take_done();
        self.problem.clone().filter(|_| self.shown.is_none() && !self.picture && !self.busy)
    }
    pub fn is_loading(&self) -> bool {
        self.busy
    }
    fn take_done(&mut self) {
        while let Ok((turn, r)) = self.done.1.try_recv() {
            if turn != self.turn {
                continue;
            }
            self.busy = false;
            match r {
                Ok(s) => {
                    self.shown = Some(s);
                    self.problem = None;
                    self.painted = None;
                    self.clamp();
                }
                Err(e) => {
                    if self.picture {
                        self.shown = None;
                    }
                    self.problem = Some(e);
                }
            }
            if let Some(n) = self.next.take() {
                self.show(n);
            }
        }
    }

    /// In CSS pixels.
    fn natural(&self) -> Option<(f32, f32)> {
        match self.shown.as_ref()? {
            Shown::Pixels(v, _) => Some((v[0].width as f32, v[0].height as f32)),
            Shown::Vector(d) => Some((d.width, d.height)),
        }
    }
    /// How large it is shown, 1 for one CSS pixel to a pixel of the picture.
    fn scale(&self) -> f32 {
        let Some((w, h)) = self.natural() else { return 1.0 };
        let own = self.own_zoom.unwrap_or_else(|| (self.size.0 / self.k / w).min(self.size.1 / self.k / h).clamp(0.002, 1.0));
        own * self.all_zoom
    }
    fn full(&self) -> (f64, f64) {
        let (Some((w, h)), s) = (self.natural(), self.scale() * self.k) else { return (0.0, 0.0) };
        ((w * s).round().max(1.0) as f64, (h * s).round().max(1.0) as f64)
    }
    fn clamp(&mut self) {
        let (w, h) = self.full();
        self.at.0 = self.at.0.min(w - self.size.0 as f64).max(0.0).round();
        self.at.1 = self.at.1.min(h - self.size.1 as f64).max(0.0).round();
    }
    /// Where its left top corner stands in the view: in the middle, when there is room.
    fn corner(&self) -> (f64, f64) {
        let (w, h) = self.full();
        let one = |full: f64, room: f32, at: f64| if full < room as f64 { ((room as f64 - full) / 2.0).round() } else { -at };
        (one(w, self.size.0, self.at.0), one(h, self.size.1, self.at.1))
    }
    fn set_zoom(&mut self, z: Option<f32>, x: f32, y: f32) {
        let (old, c) = (self.scale(), self.corner());
        self.own_zoom = z;
        let by = (self.scale() / old) as f64;
        self.at = ((x as f64 - c.0) * by - x as f64, (y as f64 - c.1) * by - y as f64);
        self.clamp();
    }
    fn paint_vector(&mut self, c: &mut Canvas) {
        let Some(Shown::Vector(d)) = &self.shown else { return };
        let scale = self.scale() * self.k;
        let ((w, h), (x, y)) = (self.full(), self.corner());
        let part = if w * h <= WHOLE {
            [0, 0, w as i64, h as i64]
        } else {
            let (x0, y0) = ((-x).max(0.0) as i64, (-y).max(0.0) as i64);
            [x0, y0, (self.size.0 as i64).min(w as i64 - x0), (self.size.1 as i64).min(h as i64 - y0)]
        };
        if self.painted.as_ref().is_none_or(|p| p.0 != scale || p.1 != part) {
            self.painted = d.paint_part(scale, part).map(|p| (scale, part, p));
        }
        if let Some((_, _, p)) = &self.painted {
            c.draw_image(&p.data, p.width, p.height, x as i32 + part[0] as i32, y as i32 + part[1] as i32);
        }
    }
}

impl Viewer for Stage {
    fn resize(&mut self, width: u32, height: u32, k: f32, zoom: f32) {
        let new = (width as f32, height as f32);
        if (new, k, zoom) != (self.size, self.k, self.all_zoom) {
            (self.size, self.k, self.all_zoom) = (new, k, zoom);
            self.clamp();
        }
    }
    fn set_colors(&mut self, c: Colors) {
        self.colors = c;
    }
    fn paint(&mut self, c: &mut Canvas) {
        self.take_done();
        let k = self.k;
        match self.back {
            Back::Light => c.clear(self.colors.light),
            Back::Dark => c.clear(self.colors.dark),
            Back::Grid => {
                let (a, b) = self.colors.checker;
                c.clear(a);
                let step = (8.0 * k).round();
                for row in 0..(self.size.1 / step).ceil() as i32 {
                    for column in ((row % 2)..(self.size.0 / step).ceil() as i32).step_by(2) {
                        c.fill_rect(Rect::new(column as f32 * step, row as f32 * step, step, step), b);
                    }
                }
            }
        }
        match &self.shown {
            Some(Shown::Pixels(v, _)) => {
                let ((w, h), (x, y)) = (self.full(), self.corner());
                let p = v.iter().rev().find(|p| p.width as f64 >= w).unwrap_or(&v[0]);
                // Large pixels are what one wants to see in a picture blown up.
                let smooth = w < 2.0 * p.width as f64;
                c.draw_image_scaled(&p.data, p.width, p.height, Rect::new(x as f32, y as f32, w as f32, h as f32), smooth);
            }
            Some(Shown::Vector(_)) => self.paint_vector(c),
            None => {}
        }
        let (text, color) = match &self.problem {
            Some(e) => (e.as_str(), self.colors.error),
            None if self.shown.is_none() && self.busy => ("Drawing…", self.colors.foreground),
            None => return,
        };
        // On a sheet of its own, so that it can be read over any background.
        let room = (self.size.0 - 56.0 * k).clamp(60.0 * k, 560.0 * k);
        let l = with_page_text(|t| t.paragraph(text, SpanStyle::new(FontKind::Ui, 13.0 * k, color), &[], &[], Some(room), Align::Start, 1.4));
        let (w, h) = (l.width() + 24.0 * k, l.height() + 16.0 * k);
        let y = if self.shown.is_some() { self.size.1 - h - 14.0 * k } else { (self.size.1 - h) / 2.0 };
        let r = Rect::new(((self.size.0 - w) / 2.0).round(), y.round(), w.round(), h.round());
        c.fill_round_rect(r, 6.0 * k, self.colors.surface);
        c.stroke_round_rect(r, 6.0 * k, k, color);
        let _page = euklid_paint::as_page();
        euklid_paint::draw_layout(c, &l, r.x + 12.0 * k, r.y + 8.0 * k);
    }
    fn extent(&self) -> Extent {
        let (w, h) = self.full();
        Extent { width: w, height: h, x: self.at.0, y: self.at.1 }
    }
    fn scroll_to(&mut self, x: f64, y: f64) {
        self.at = (x, y);
        self.clamp();
    }
    fn zoom(&mut self, steps: f32, x: f32, y: f32) {
        let now = self.scale() / self.all_zoom;
        let to = (now * 1.1f32.powf(steps)).clamp(LEAST.min(now), MOST);
        self.set_zoom(Some(if (to - 1.0).abs() < 0.04 { 1.0 } else { to }), x, y);
    }
    fn zoom_step(&mut self, more: bool) {
        let now = self.scale() / self.all_zoom;
        let to = (now * if more { 1.25 } else { 0.8 }).clamp(LEAST.min(now), MOST);
        self.set_zoom(Some(to), self.size.0 / 2.0, self.size.1 / 2.0);
    }
    fn zoom_reset(&mut self) {
        self.set_zoom(None, self.size.0 / 2.0, self.size.1 / 2.0);
    }
    fn actual_size(&mut self) {
        self.set_zoom(Some(1.0), self.size.0 / 2.0, self.size.1 / 2.0);
    }
    fn press(&mut self, x: f32, y: f32, clicks: u32) {
        if clicks == 2 {
            // Between the whole and its pixels.
            let z = if self.own_zoom.is_none() { Some(1.0) } else { None };
            self.set_zoom(z, x, y);
        }
        self.held = Some((x, y, self.at.0, self.at.1));
    }
    fn drag(&mut self, x: f32, y: f32) {
        if let Some((px, py, ax, ay)) = self.held {
            self.scroll_to(ax - (x - px) as f64, ay - (y - py) as f64);
        }
    }
    fn release(&mut self, _: f32, _: f32) -> Option<crate::Action> {
        self.held = None;
        None
    }
    fn pointer(&mut self, _: f32, _: f32) -> Pointer {
        let (w, h) = self.full();
        if w > self.size.0 as f64 || h > self.size.1 as f64 { Pointer::Grab } else { Pointer::Arrow }
    }
    fn facts(&self) -> String {
        match &self.shown {
            Some(Shown::Pixels(v, moves)) => format!("{} × {} pixels{}", v[0].width, v[0].height, if *moves { ", animated: the first picture is shown" } else { "" }),
            Some(Shown::Vector(d)) if d.lacks_text => "Text in HTML inside this SVG is not shown".into(),
            _ => String::new(),
        }
    }
    fn stage(&self) -> Option<(f32, bool, Back)> {
        Some((if self.shown.is_some() { self.scale() } else { 0.0 }, self.own_zoom.is_none(), self.back))
    }
    fn set_back(&mut self, b: Back) {
        self.chosen = true;
        self.back = b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use euklid_paint::Color;

    fn stage(s: Source) -> Stage {
        let c = |v| Color::rgb(v, v, v);
        let mut t = Stage::new(Colors { surface: c(1), foreground: c(2), accent: c(3), error: c(4), light: c(250), dark: c(20), checker: (c(255), c(200)), data: Default::default() }, Arc::new(|| {}));
        t.resize(400, 300, 1.0, 1.0);
        t.show(s);
        for _ in 0..500 {
            paint(&mut t);
            if !t.is_loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        t
    }
    fn paint(t: &mut Stage) -> Vec<u8> {
        let mut px = vec![0; 400 * 300 * 4];
        t.paint(&mut Canvas::new(&mut px, 400, 300));
        px
    }

    #[test]
    fn a_large_picture_fits_and_can_be_looked_at_closely() {
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(1600, 600, image::Rgb([200, 10, 10])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut t = stage(Source::Picture(Arc::new(png.into_inner())));
        assert_eq!(t.facts(), "1600 × 600 pixels");
        assert_eq!(t.stage(), Some((0.25, true, Back::Light)));
        assert_eq!((t.extent().width, t.extent().height), (400.0, 150.0));
        let px = paint(&mut t);
        assert_eq!(px[(150 * 400 + 200) * 4..][..3], [200, 10, 10]);
        assert_eq!(px[(20 * 400 + 200) * 4..][..3], [250, 250, 250]);
        // The place under the mouse stays under it.
        t.press(100.0, 150.0, 2);
        assert_eq!(t.stage().unwrap().0, 1.0);
        assert_eq!((t.extent().x, t.extent().y), (300.0, 150.0));
        t.press(200.0, 200.0, 1);
        t.drag(150.0, 180.0);
        assert_eq!((t.extent().x, t.extent().y), (350.0, 170.0));
        t.zoom_reset();
        assert_eq!(t.stage().unwrap().0, 0.25);
    }

    #[test]
    fn a_problem_leaves_the_last_drawing() {
        let svg = |t: &str| Source::Drawing(t.into());
        let mut t = stage(svg("<svg xmlns='http://www.w3.org/2000/svg' width='100' height='50'><rect width='100' height='50' fill='#0f0'/></svg>"));
        assert_eq!(t.extent().width, 100.0);
        t.show(svg("<svg"));
        while t.is_loading() {
            paint(&mut t);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let px = paint(&mut t);
        assert_eq!(px[(150 * 400 + 200) * 4..][..3], [0, 255, 0]);
        assert!(t.problem.is_some());
    }

    #[test]
    fn halves() {
        let p = Picture { width: 3, height: 2, data: Arc::new([10u8, 20, 30, 40].repeat(6)) };
        let h = half(&p);
        assert_eq!((h.width, h.height, h.data.to_vec()), (1, 1, vec![10, 20, 30, 40]));
    }
}
