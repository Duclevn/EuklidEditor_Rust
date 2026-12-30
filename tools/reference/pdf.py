"""What the preview draws of PDFs beside what PDFium draws, the library that 1.1.1 used.

    python3 -m pip install pypdfium2 pillow numpy
    ls some/*.pdf | target/debug/examples/pdfs OUT 3 - > port.jsonl
    python3 -I tools/reference/pdf.py port.jsonl OUT [kinds] [n]      # the shares, and the files of these kinds (a,b), worst first

Kinds: same, near, other (it looks different), text (the words differ), blank (a page that should hold something),
only-port, only-pdfium, neither."""
import sys, json, time, warnings, re, collections, unicodedata
from pathlib import Path
import multiprocessing as mp


def one(job):
    line, out = job
    import numpy as np, pypdfium2 as P
    from PIL import Image, ImageFilter
    p = json.loads(line)
    name = p["file"].rsplit("/", 1)[-1]
    try:
        d = P.PdfDocument(p["file"])
        n = len(d)
        # Qt draws no form fields; a reader wants to see them, so they are compared as PDFium itself draws them.
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            d.init_forms()
        assert n > 0
    except Exception as e:
        return name, "neither" if "error" in p else "only-port", 0, str(e)[:60]
    if "error" in p:
        return name, "only-pdfium", 0, p["error"][:60]
    if n != p["count"]:
        return name, "other", 1, f"{n} pages, not {p['count']}"
    worst = ("same", 0, "")
    order = ["same", "near", "text", "other", "blank"]

    def note(kind, by, why):
        nonlocal worst
        if (order.index(kind), by) > (order.index(worst[0]), worst[1]):
            worst = (kind, by, why)

    for i, q in enumerate(p["pages"]):
        page = d[i]
        if not q["drawn"]:
            note("blank", 1, f"page {i + 1} not drawn")
            continue
        mine = Image.open(f"{out}/{name}.{i}.ppm")
        w = page.get_width() * 96 / 72
        try:
            theirs = page.render(scale=mine.width / max(w, 1e-3) * 96 / 72, may_draw_forms=True).to_pil().convert("RGB")
        except Exception as e:
            continue
        if abs(theirs.width - mine.width) > 3 or abs(theirs.height - mine.height) > 3:
            note("other", 1, f"page {i + 1}: {theirs.size}, not {mine.size}")
            continue
        theirs = theirs.resize(mine.size)
        soft = lambda im: np.asarray(im.filter(ImageFilter.GaussianBlur(2.5)), dtype=np.float32)
        a, b = soft(mine), soft(theirs)
        off = np.abs(a - b).max(axis=2)
        far = float((off > 40).mean())
        ink = float((b.min(axis=2) < 235).mean())
        got = float((a.min(axis=2) < 235).mean())
        share = far / max(ink, 0.002)
        if ink > 0.002 and got < ink / 20:
            note("blank", ink, f"page {i + 1} empty")
        elif share > 0.10 and far > 0.0004:
            note("other", share, f"page {i + 1}: {share:.0%} of the ink")
        elif share > 0.01:
            note("near", share, f"page {i + 1}: {share:.1%}")
        words = lambda s: re.sub(r"[\s\u00ad\ufffe\uffff\u0000-\u001f]+", "", unicodedata.normalize("NFKC", s))
        x, y = words(q["text"]), words(page.get_textpage().get_text_bounded())
        cx, cy = collections.Counter(x), collections.Counter(y)
        miss = sum((cy - cx).values()) + sum((cx - cy).values())
        if miss > 0.05 * max(len(x), len(y)) and miss > 3:
            note("text", miss / max(len(x), len(y)), f"page {i + 1}: {len(x)} letters, not {len(y)}")
    return (name, *worst)


if __name__ == "__main__":
    lines = [l for l in open(sys.argv[1]).read().split("\n") if l]
    kinds = sys.argv[3].split(",") if len(sys.argv) > 3 else []
    pool = mp.Pool(4)
    jobs = [(l, pool.apply_async(one, ((l, sys.argv[2]),))) for l in lines]
    all = []
    end = time.time() + 60 + len(lines) / 8
    for l, j in jobs:
        try:
            all.append(j.get(timeout=max(1, end - time.time())))
        except mp.TimeoutError:
            # PDFium itself takes minutes for a few of them.
            all.append((json.loads(l)["file"].rsplit("/", 1)[-1], "pdfium-slow", 0, ""))
    pool.terminate()
    for kind in kinds:
        print("==", kind)
        for r in sorted((r for r in all if r[1] == kind), key=lambda r: -r[2])[: int(sys.argv[4]) if len(sys.argv) > 4 else 40]:
            print(r[0], r[3], sep="\t")
    print(len(all), dict(collections.Counter(r[1] for r in all).most_common()))
    slow = sorted(((json.loads(l).get("ms", 0), json.loads(l)["file"].rsplit("/", 1)[-1]) for l in lines), reverse=True)[:5]
    print("slowest:", slow, "| with gaps:", sum(any(q["missing"] for q in json.loads(l).get("pages", [])) for l in lines))
