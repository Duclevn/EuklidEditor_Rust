#!/usr/bin/env python3
"""Writes down what the preview of 1.1.1 draws of the PlantUML samples, for crates/euklid-preview/tests/plantuml.rs.

    ls samples/*.puml | SVG=2 node ref.mjs OUT.jsonl plantuml -
    python3 plantuml_tsv.py OUT.jsonl… > crates/euklid-preview/tests/data/plantuml-reference.tsv

For every sample one line with its size, one with the number of its boxes, rounds and polygons, and one for each text.
"""
import html, json, os, re, sys

rows = []
for path in sys.argv[1:]:
    for line in open(path, encoding="utf-8"):
        one = json.loads(line)
        svgs = one.get("svgs") or []
        if not svgs or not svgs[0].get("raw"):
            continue
        svg = svgs[0]["raw"]
        name = os.path.basename(one["file"])[:-5]
        size = re.search(r'viewBox="0 0 ([\d.]+) ([\d.]+)"', svg).groups()
        rows.append((name, f"{float(size[0]):.1f}", f"{float(size[1]):.1f}", ""))
        count = lambda *tags: str(sum(len(re.findall(f"<{t}[ />]", svg)) for t in tags))
        rows.append((name, "shapes", count("rect"), count("ellipse", "circle"), count("polygon")))
        for attrs, text in re.findall(r"<text([^>]*)>(.*?)</text>", svg, re.S):
            a = dict(re.findall(r'([\w-]+)="([^"]*)"', attrs))
            text = " ".join(html.unescape(re.sub("<[^>]*>", "", text)).replace("\xa0", " ").split())
            if text:
                rows.append((name, f"{float(a.get('x', 0)):.1f}", f"{float(a.get('y', 0)):.1f}", text))
rows.sort(key=lambda r: r[0])
for r in rows:
    print(*r, sep="\t")
