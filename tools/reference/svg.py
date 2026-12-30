"""python3 -I svg.py port.jsonl PORT-FOLDER REF-FOLDER [kinds] [n]: how SVG files of the port differ from a browser's."""
import json, sys, collections
from multiprocessing import Pool
import numpy as np
from PIL import Image, ImageFilter

port, mine, theirs = sys.argv[1:4]
kinds = sys.argv[4].split(",") if len(sys.argv) > 4 else []
ref = {r["n"]: r for r in map(json.loads, open(theirs + "/sizes.jsonl"))}

def look(p):
    n, f = p["n"], p["file"]
    r = ref.get(n, {})
    good = isinstance(r.get("size"), list)
    if "error" in p:
        return f, n, "only-ref" if good else "neither", 0, p["error"][:90]
    if not good:
        return f, n, "only-port", 0, str(r.get("size", r.get("message")))
    (w, h), (rw, rh) = p["size"], r["size"]
    a, b = Image.open(f"{mine}/{n}.png").convert("RGB"), Image.open(f"{theirs}/{n}.png").convert("RGB")
    if abs(w / h - rw / rh) > 0.02 * w / h and min(rw, rh) > 20:
        return f, n, "size", abs(w / h - rw / rh), f"{w:g}x{h:g}, not {rw}x{rh}"
    b = b.resize(a.size)
    soft = lambda i: np.asarray(i.filter(ImageFilter.GaussianBlur(1.5)), dtype=np.int16)
    a, b = soft(a), soft(b)
    ink = max(1, int(((255 - b).max(axis=2) > 24).sum()), int(((255 - a).max(axis=2) > 24).sum()))
    off = int((np.abs(a - b).max(axis=2) > 40).sum()) / ink
    kind = "same" if off < 0.01 else "near" if off < 0.05 else "other"
    return f, n, kind, off, f"{off:.1%} of the ink" + ("" if abs(w - rw) < 1.5 and abs(h - rh) < 1.5 else f"; {w:g}x{h:g}, not {rw}x{rh}")

if __name__ == "__main__":
    with Pool(4) as pool:
        all = pool.map(look, [json.loads(l) for l in open(port)], 16)
    for k in kinds:
        print("==", k)
        for f, n, _, _, why in sorted((r for r in all if r[2] == k), key=lambda r: -r[3])[: int(sys.argv[5]) if len(sys.argv) > 5 else 40]:
            print(f"{n}\t{f}\t{why}")
    groups = collections.defaultdict(collections.Counter)
    for f, _, k, _, _ in all:
        groups[f.split("corpus/")[-1].split("/")[1] if "/svg/" in f else "resvg"][k] += 1
    for g, c in sorted(groups.items()):
        print(g, dict(c.most_common()))
    print(len(all), dict(collections.Counter(r[2] for r in all).most_common()))
