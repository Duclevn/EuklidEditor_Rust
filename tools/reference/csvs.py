"""python3 -I csvs.py OURS.jsonl: the rows that the example `values` read in CSV files, against the reader of Python."""
import collections, csv, io, json, sys
csv.field_size_limit(1 << 30)
count, told = collections.Counter(), []
for line in open(sys.argv[1]):
    o = json.loads(line)
    text = open(o["name"], "rb").read().decode("utf-8", "replace").lstrip("\ufeff")
    try: rows = list(csv.reader((l + "\n" for l in text.replace("\r\n", "\n").split("\n")), delimiter=o["separator"]))
    except csv.Error as e: count["python refuses"] += 1; told.append((o["name"], str(e))); continue
    rows = [r or [""] for r in rows]
    while rows and rows[-1] == [""]: rows.pop()
    def cut(c):
        c = c.replace("\r\n", "\n")
        return c if len(c.encode()) <= 65536 else None
    theirs = [[cut(c) for c in r[:100]] for r in rows[:10000]]
    ours = [[c.replace("\r\n", "\n") for c in r] for r in o["rows"]]
    bad = next((i for i, (a, b) in enumerate(zip(ours, theirs)) if len(a) != len(b) or any(y is not None and x != y for x, y in zip(a, b))), None)
    if bad is None and len(ours) == len(theirs) and o["total"] == len(rows): count["same"] += 1; continue
    count["other"] += 1
    told.append((o["name"], f"rows {len(ours)}/{o['total']} for {len(theirs)}/{len(rows)}, first other {bad}: " + (f"{ours[bad]!r:.150} | {theirs[bad]!r:.150}" if bad is not None else "")))
print(dict(count))
for n, w in told[:int(sys.argv[2]) if len(sys.argv) > 2 else 20]: print(n, "\n     ", w)
