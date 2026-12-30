#!/usr/bin/env python3
"""Compares formulas as KaTeX sets them (katex.mjs) with the port (example `formulas`).

    python3 -I katex.py IN.json ref.jsonl port.jsonl [kind] [how many]

A formula is the same when its box and every sign are within 0.05 em, near within 0.25 em."""
import collections, json, re, statistics, sys
tex = {f["name"]: f for f in json.load(open(sys.argv[1]))}
ref, port = ({r["name"]: r for r in map(json.loads, open(f))} for f in sys.argv[2:4])
want, many = (sys.argv[4] if len(sys.argv) > 4 else None), int(sys.argv[5]) if len(sys.argv) > 5 else 10
# KaTeX tells the middle of the line of each sign, the port its foot: the difference is one figure for each font.
FAMILY = lambda f: f.split(",")[0].split(" ")[0].replace("KaTeX_", "")
import unicodedata
STYLED = {"\u2212": "-", "\u2217": "*", "“": "‘‘", "”": "’’", "—": "---", "–": "--"}
def told(r, both):
    """The signs that count: KaTeX draws roots as pictures, numbers of equations by its style sheet and bold ones as a shadow."""
    out, seen = [], set()
    for c, x, y, k, f in r["signs"]:
        c = STYLED.get(c, unicodedata.normalize("NFKC", c) if "\U0001d400" <= c <= "\U0001d7ff" else c)
        if c in ("√", " ", "\u00a0"): continue
        for i, part in enumerate(c):
            at = (part, round(x + i * .28, 1) if len(c) > 1 else round(x, 1), round(y, 1))
            if both and any((part, round(at[1] + d, 1), at[2]) in seen for d in (0, .1, -.1)): continue
            seen.add(at)
            out.append([part, x + i * .28, y, k, f])
    return out
def pairs(a, b):
    """Each sign of `a` with the nearest equal one of `b`."""
    left = collections.defaultdict(list)
    for s in b: left[s[0]].append(s)
    out, alone = [], []
    for c in {s[0]: 0 for s in a}:
        ours, theirs = [s for s in a if s[0] == c], left.get(c, [])
        # The nearest two first.
        near = sorted((abs(t[1] - s[1]) + abs(t[2] - foot(s)) + 2 * abs(t[3] - s[3]), i, j) for i, s in enumerate(ours) for j, t in enumerate(theirs))
        gone, taken = set(), set()
        for _, i, j in near:
            if i in gone or j in taken: continue
            gone.add(i); taken.add(j); out.append((ours[i], theirs[j]))
        alone += [s for i, s in enumerate(ours) if i not in gone]
        left[c] = [t for j, t in enumerate(theirs) if j not in taken]
    return out, alone, [s for v in left.values() for s in v]
OFF = {"Math": .252, "Main": .314, "AMS": .269, "Caligraphic": .322, "Fraktur": .244, "Script": .211, "Typewriter": .231, "Size3": .248}
def foot(s):
    return s[2] - (.343 if s[4].startswith("KaTeX_Main bold") else .314 if s[4].startswith("KaTeX_Main") else OFF.get(FAMILY(s[4]), .252)) * s[3]
count, shown, by = collections.Counter(), 0, collections.Counter()
for n, r in ref.items():
    p = port.get(n)
    detail = ""
    if p is None: what = "stopped"
    elif "error" in r and "error" in p: what = "both refuse"
    elif "error" in r: what, detail = "only the port sets", r["error"]
    elif "error" in p: what, detail = "only KaTeX sets", p["error"]
    else:
        t = tex[n]["tex"]
        ra, pa = told(r, False), told(p, "pmb" in t)
        if re.search(r"begin\{(equation|align|alignat|gather)\}", t) or "\\tag" in t:
            # The number of the equation stands at the right of all else.
            edge = max([s[1] for s in ra], default=0)
            pa = [s for s in pa if s[1] <= edge + 1 or s[0] not in "()0123456789" or any(q[0] == s[0] and abs(q[1] - s[1]) < .3 for q in ra)]
        ok, a, b = pairs(ra, pa)
        # Where the first line stands on the page says nothing about how the lines are set.
        for _ in range(2):
            by_line = statistics.median([foot(s) - q[2] for s, q in ok] or [0])
            if abs(by_line) < .05: break
            ra = [[s[0], s[1], s[2] - by_line, *s[3:]] for s in ra]
            ok, a, b = pairs(ra, pa)
        off = [(abs(s[1] - t[1]), abs(foot(s) - t[2]), s, t) for s, t in ok]
        far = max([max(o[0], o[1]) for o in off] + [abs(r["width"] - p["width"])])
        box = max(abs(r["height"] - p["height"]), abs(r["depth"] - p["depth"]))
        size = [(s, t) for s, t in ok if abs(s[3] - t[3]) > .03]
        if a or b: what, detail = "other signs", f"KaTeX only {[s[0] for s in a][:12]}, port only {[(s[0], s[4]) for s in b][:12]}"
        elif size: what, detail = "other sizes", str(size[:3])
        elif far > .25: what, detail = "elsewhere", f"width {r['width']:.2f} {p['width']:.2f} " + str([f"{o[2][0]} {o[2][1]:.2f},{foot(o[2]):.2f} / {o[3][1]:.2f},{o[3][2]:.2f}" for o in off if max(o[0], o[1]) > .2][:4])
        elif far > .05 or box > .05: what, detail = "near", f"width {r['width']:.2f} {p['width']:.2f} height {r['height']:.2f} {p['height']:.2f} depth {r['depth']:.2f} {p['depth']:.2f}, most {far:.2f}"
        else: what = "same"
    count[what] += 1
    if want == what and shown < many:
        shown += 1
        print(f"{n}: {tex[n]['tex'][:200]!r}\n      {detail[:400]}")
print(dict(count))
