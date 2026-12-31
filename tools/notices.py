#!/usr/bin/env python3
"""Writes the notices of every library in the Windows program, with the text of each licence once.

usage: tools/notices.py OUT.txt
"""
import hashlib, json, pathlib, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-gnu"], cwd=root, stderr=subprocess.DEVNULL))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
start = next(p["id"] for p in meta["packages"] if p["name"] == "euklid-editor")
seen, todo = set(), [start]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    for d in nodes[i]["deps"]:
        # What only the build or the tests use is not in the program.
        if any(k["kind"] is None for k in d["dep_kinds"]):
            todo.append(d["pkg"])

own = {p["id"] for p in meta["packages"] if p["name"].startswith("euklid-") and p["source"] is None}
texts, users, lines, missing = {}, {}, [], []
for p in sorted((packages[i] for i in seen - own), key=lambda p: (p["name"].lower(), p["version"])):
    folder = pathlib.Path(p["manifest_path"]).parent
    lines.append(f"{p['name']} {p['version']}  [{p['license'] or 'see its licence file'}]  {p['repository'] or ''}")
    found = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().split(".")[0].split("-")[0] in ("license", "licence", "copying", "notice", "copyright", "unlicense")]
    for f in found:
        t = f.read_text(errors="replace").strip()
        h = hashlib.sha256(" ".join(t.split()).encode()).hexdigest()
        texts[h] = t
        users.setdefault(h, []).append(f"{p['name']} {p['version']}")
    if not found:
        missing.append(f"{p['name']} {p['version']} [{p['license']}]")

out = ["Euklid Editor for Windows contains these libraries.", "", *lines, ""]
if missing:
    out += ["These packages bring no licence file of their own; the licence they name applies:", "", *missing, ""]
for h, who in sorted(users.items(), key=lambda u: u[1][0].lower()):
    out += ["=" * 100, ", ".join(who), "=" * 100, "", texts[h], ""]
for name in ("lucide", "symbols"):
    out += ["=" * 100, f"Icons: {name}", "=" * 100, "", (root / "crates/euklid-app/assets" / name / "LICENSE").read_text().strip(), ""]
lexilla = root / "crates/euklid-syntax/src/lexilla/LICENSE"
out += ["=" * 100, "Lexilla, whose lexers were translated to Rust for the colours and folds of the editor", "=" * 100, "", lexilla.read_text().strip(), ""]
pathlib.Path(sys.argv[1]).write_text("\n".join(out), encoding="utf-8")
print(len(lines), "libraries,", len(texts), "licence texts,", len(missing), "without a file")
licences = {}
for i in seen - own:
    licences.setdefault(packages[i]["license"], []).append(packages[i]["name"])
for l, names in sorted(licences.items(), key=lambda x: -len(x[1])):
    print(f"{len(names):4} {l}  {', '.join(names[:4]) if len(names) < 5 else ''}")
