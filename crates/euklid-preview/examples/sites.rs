//! Paints HTML files as the preview does, to compare them with a browser (`tools/reference/html.mjs`, `html.py`).
//! `ls some/*.html | sites OUT-FOLDER`: N.png for each, 900 wide and at most 6000 tall, and a line about it.
//! With `SCALE=1.5` in the environment as on a screen of 150 %.
use euklid_paint::Color;
use euklid_preview::site::{whole_at, Paper};
use std::io::BufRead;
use std::path::Path;
use std::time::Instant;

fn main() {
    let out = std::env::args().nth(1).unwrap();
    std::panic::set_hook(Box::new(|_| {}));
    let files: Vec<String> = std::io::stdin().lock().lines().map_while(Result::ok).collect();
    let scale: f32 = std::env::var("SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let side = (900.0 * scale) as u32;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || loop {
        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(f) = files.get(n) else { return };
        let text = String::from_utf8_lossy(&std::fs::read(f).unwrap()).into_owned();
        let begin = Instant::now();
        let paper = Paper { ground: Color::rgb(255, 255, 255), text: Color::BLACK };
        match std::panic::catch_unwind(|| whole_at(&text, Path::new(f).parent().map(Into::into), paper, (side, side), (6000.0 * scale) as u32, scale)) {
            Ok((p, words)) => {
                resvg::tiny_skia::Pixmap::from_vec(p.data.to_vec(), resvg::tiny_skia::IntSize::from_wh(p.width, p.height).unwrap()).unwrap().save_png(format!("{out}/{n}.png")).unwrap();
                println!("{n}\t{f}\t{}\t{} ms\t{} letters", p.height, begin.elapsed().as_millis(), words.len());
            }
            Err(e) => println!("{n}\t{f}\tPANIC {}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().lines().next().unwrap_or("")),
        }
    };
    std::thread::scope(|s| {
        for _ in 0..3 {
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, work).unwrap();
        }
    });
}
