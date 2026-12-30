//! Opens PDFs as the preview does and writes what comes of them, to compare with PDFium, which 1.1.1 used.
//! `pdfs OUT-FOLDER PAGES files…|-`: a line of JSON for each file, and a PPM for each of the first pages.
use euklid_preview::pdf::Document;
use std::io::BufRead;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let mut a = std::env::args().skip(1);
    let (out, most) = (a.next().unwrap(), a.next().unwrap().parse::<usize>().unwrap());
    let files: Vec<String> = match a.next().unwrap() {
        s if s == "-" => std::io::stdin().lock().lines().map_while(Result::ok).collect(),
        s => std::iter::once(s).chain(a).collect(),
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| loop {
                let Some(f) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { return };
                let name = f.rsplit('/').next().unwrap();
                let start = Instant::now();
                let line = match Document::open(Arc::new(std::fs::read(f).unwrap())) {
                    Err(e) => serde_json::json!({"file": f, "error": e}),
                    Ok(d) => {
                        let mut pages = vec![];
                        for p in 0..d.pages.len().min(most) {
                            let (w, h) = d.pages[p];
                            let scale = (1000.0 / w.max(h)).min(1.0);
                            let t = Instant::now();
                            let picture = d.paint(p, scale, 0, 0, (w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32);
                            let ms = t.elapsed().as_millis() as u64;
                            if let Some(p2) = &picture {
                                let mut ppm = format!("P6 {} {} 255\n", p2.width, p2.height).into_bytes();
                                ppm.extend(p2.data.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]));
                                std::fs::write(format!("{out}/{name}.{p}.ppm"), ppm).unwrap();
                            }
                            pages.push(serde_json::json!({"size": [w, h], "drawn": picture.is_some(), "missing": d.missing(p), "ms": ms, "text": d.words(p).text, "links": d.words(p).links.len()}));
                        }
                        serde_json::json!({"file": f, "count": d.pages.len(), "pages": pages})
                    }
                };
                let mut line = line;
                line["ms"] = (start.elapsed().as_millis() as u64).into();
                println!("{line}");
            });
        }
    });
}
