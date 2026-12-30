"""The words of the preview of OpenAPI documents beside those of Swagger UI, in three states: as it comes, with every
operation open, and with the schemas in place of the examples.

    ls some/*.yaml > list; OPEN=1 node ref.mjs swagger.jsonl openapi - < list
    target/release/examples/apis < list > port.jsonl
    python3 -I tools/reference/openapi.py swagger.jsonl port.jsonl [file]      # the shares; or what differs in one"""
import sys, json, re, collections

# Marks to fold, and how JavaScript writes a list or an object where it wants a text.
OURS = {"-", "▸", "▾", "...", "…", "List", "Map", "OrderedMap", "values"}
# 1.1.1 takes addresses and tags out of every text before it shows it.
ADDRESS = re.compile(r"\b(?:https?|file|data|javascript):[^\s<>)\"]+", re.I)
STATES = ("shut", "open", "schemas")


def words(s):
    s = re.sub(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z|\b\d\d:\d\d:\d\d\.\d{3}Z", "NOW", s)
    s = re.sub(r"\b20\d\d-\d\d-\d\d\b", "TODAY", s)
    # Whom to ask and where the terms are: 1.1.1 has links there whose addresses it has taken away, and leaves some out.
    s = re.sub(r"^(?:Terms of service|Contact |Send email to |.* - Website\b).*$", "", s, flags=re.M)
    s = s.replace("[external reference removed]", " ")
    s = ADDRESS.sub(" ", s)
    s = re.sub(r"</?[a-zA-Z][^<>]*>", " ", s)
    s = re.sub(r"Array \[ \d+ \]", " ", s)
    out = collections.Counter(re.findall(r"[^\s{}\[\],:=()\"'`*_]+", s))
    for w in OURS:
        out.pop(w, None)
    return out


def load(p):
    return {json.loads(l)["file"]: json.loads(l) for l in open(p).read().split("\n") if l}


a, b = load(sys.argv[1]), load(sys.argv[2])
only = sys.argv[3] if len(sys.argv) > 3 else None
kinds, lost, more, rows = {s: collections.Counter() for s in STATES}, collections.Counter(), collections.Counter(), []
for f, r in a.items():
    if only and only not in f:
        continue
    if f not in b or r["end"] != "render.complete" or "schemas" not in r or r.get("part"):
        for s in STATES: kinds[s]["shown in part" if r.get("part") else "no reference"] += 1
        continue
    p = b[f]
    for key in STATES:
        w, v = words(r[key]), words(p[key])
        gone, new = w - v, v - w
        if only:
            print(key, sum(w.values()), "GONE", gone.most_common(50), "\nNEW", new.most_common(50), "\n")
        share = (sum(gone.values()) + sum(new.values())) / max(1, sum(w.values()))
        kinds[key]["same" if share == 0 else "within 1 %" if share < 0.01 else "within 5 %" if share < 0.05 else "other"] += 1
        rows.append((share, key, f.rsplit("APIs/", 1)[-1]))
        for x in gone: lost[key, x] += 1
        for x in new: more[key, x] += 1
if not only:
    for key in STATES:
        print(key, dict(kinds[key]))
        print("   gone in most files:", [(k[1], n) for k, n in lost.most_common(400) if k[0] == key][:25])
        print("   new in most files:", [(k[1], n) for k, n in more.most_common(400) if k[0] == key][:25])
        for r in sorted((r for r in rows if r[1] == key), reverse=True)[:14]: print(f"   {r[0]:.3f}  {r[2]}")
    print("slowest:", sorted((r["ms"], f.rsplit("APIs/", 1)[-1]) for f, r in b.items())[-4:])
