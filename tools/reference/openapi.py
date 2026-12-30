"""The words of the preview of OpenAPI documents beside those of Swagger UI, everything opened in both.

    ls some/*.yaml > list; OPEN=8 node ref.mjs swagger.jsonl openapi - < list
    target/release/examples/apis < list > port.jsonl
    python3 -I tools/reference/openapi.py swagger.jsonl port.jsonl [file]      # the shares; or what differs in one"""
import sys, json, re, collections

# Words that belong to what is drawn otherwise: marks to fold, a picture's name.
OURS = {"▸", "▾", "...", "…"}


def words(s):
    s = re.sub(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z", "NOW", s)
    s = re.sub(r'"\d{4}-\d\d-\d\d"', '"TODAY"', s)
    out = collections.Counter(re.findall(r"[^\s{}\[\],:()\"]+", s))
    for w in OURS:
        out.pop(w, None)
    return out


def load(p):
    return {json.loads(l)["file"]: json.loads(l) for l in open(p).read().split("\n") if l}


a, b = load(sys.argv[1]), load(sys.argv[2])
kinds, lost, more, rows = collections.Counter(), collections.Counter(), collections.Counter(), []
for f, r in a.items():
    if f not in b or r["end"] != "render.complete" or "open" not in r:
        kinds["no reference"] += 1
        continue
    p = b[f]
    if len(sys.argv) > 3 and sys.argv[3] not in f:
        continue
    worst = 0
    for key, theirs in (("shut", r["text"]), ("open", r["open"])):
        w, v = words(theirs), words(p[key])
        gone, new = w - v, v - w
        if len(sys.argv) > 3:
            print(key, "GONE", gone.most_common(60), "\nNEW", new.most_common(60), "\n")
        share = (sum(gone.values()) + sum(new.values())) / max(1, sum(w.values()))
        worst = max(worst, share)
        if key == "open":
            for x in gone: lost[x] += 1
            for x in new: more[x] += 1
    kinds["same" if worst == 0 else "within 1 %" if worst < 0.01 else "within 5 %" if worst < 0.05 else "other"] += 1
    rows.append((worst, f.rsplit("APIs/", 1)[-1], p["ms"]))
if len(sys.argv) == 3:
    for r in sorted(rows, reverse=True)[:25]: print(f"{r[0]:.3f}  {r[1]}")
    print("gone in most files:", lost.most_common(40))
    print("new in most files:", more.most_common(40))
    print(dict(kinds), "slowest:", sorted((r[2], r[1]) for r in rows)[-3:])
