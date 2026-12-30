//! Draws SVG files as the preview does, to compare them with what a browser shows (`tools/reference/svg.py`).
//! `drawings OUT-FOLDER files…|-`: a line of JSON for each file, and N.png on white, its longer side 512.
use euklid_preview::draw::Drawing;
use std::io::{BufRead, Write};
use std::time::Instant;

fn main() {
    let mut a = std::env::args().skip(1);
    let out = a.next().unwrap();
    let files: Vec<String> = match a.next().unwrap() {
        s if s == "-" => std::io::stdin().lock().lines().map_while(Result::ok).collect(),
        s => std::iter::once(s).chain(a).collect(),
    };
    std::panic::set_hook(Box::new(|_| {}));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || loop {
        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(f) = files.get(n) else { return };
        let begin = Instant::now();
        let drawn = std::panic::catch_unwind(|| {
            let text = String::from_utf8(std::fs::read(f).unwrap()).map_err(|_| "not UTF-8".to_string())?;
            let d = Drawing::of_file(&text)?;
            let p = d.paint(512.0 / d.width.max(d.height)).ok_or("no picture")?;
            Ok::<_, String>((d.width, d.height, p))
        })
        .unwrap_or_else(|_| Err("PANIC".into()));
        let ms = begin.elapsed().as_millis();
        let line = match drawn {
            Ok((w, h, p)) => {
                let mut map = resvg::tiny_skia::Pixmap::new(p.width, p.height).unwrap();
                map.fill(resvg::tiny_skia::Color::WHITE);
                let mine = resvg::tiny_skia::PixmapRef::from_bytes(&p.data, p.width, p.height).unwrap();
                map.draw_pixmap(0, 0, mine, &Default::default(), Default::default(), None);
                map.save_png(format!("{out}/{n}.png")).unwrap();
                serde_json::json!({"file": f, "n": n, "size": [w, h], "ms": ms})
            }
            Err(e) => serde_json::json!({"file": f, "n": n, "error": e, "ms": ms}),
        };
        writeln!(std::io::stdout().lock(), "{line}").unwrap();
    };
    std::thread::scope(|s| {
        for _ in 0..3 {
            std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, work).unwrap();
        }
    });
}
