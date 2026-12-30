#!/usr/bin/env python3
"""Writes down where PlantUML itself puts the words of the samples, for tests/plantuml.rs to compare with.

    java -jar plantuml.jar -tsvg -nometadata -Playout=smetana -o OUT samples…   (sans-serif set to an Arial-like font)
    python3 tools/plantuml_reference.py OUT > crates/euklid-preview/tests/data/plantuml-reference.tsv

One line per word: sample, x, y, word; and one with the size, whose word is empty.
"""
import html, os, re, sys


def words(svg):
    size = re.search(r'viewBox="0 0 ([\d.]+) ([\d.]+)"', svg)
    yield (*size.groups(), "")
    for attrs, text in re.findall(r"<text([^>]*)>(.*?)</text>", svg, re.S):
        a = dict(re.findall(r'([\w-]+)="([^"]*)"', attrs))
        text = " ".join(html.unescape(re.sub("<[^>]*>", "", text)).replace("\xa0", " ").split())
        if text:
            yield (a.get("x", "0"), a.get("y", "0"), text)


for folder in sys.argv[1:]:
    for name in sorted(os.listdir(folder)):
        with open(os.path.join(folder, name), encoding="utf-8") as f:
            for x, y, text in words(f.read()):
                print(name[:-4], f"{float(x):.1f}", f"{float(y):.1f}", text, sep="\t")
