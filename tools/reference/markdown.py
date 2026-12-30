#!/usr/bin/env python3
"""Compares what a reader finds in Markdown documents: 1.1.1's page (ref.mjs with HTML=1) and the port (example `leaves`).

    python3 -I markdown.py ref.jsonl port.jsonl [kind of difference] [how many]

Order and kind of every block, its words, and what is bold, italic, struck, code or a link."""
import collections, json, re, sys
import lxml.html

BLOCK = {"p", "div", "ul", "ol", "li", "table", "blockquote", "aside", "pre", "hr", "h1", "h2", "h3", "h4", "h5", "h6", "details", "dl", "dt", "dd", "section", "center", "figure", "figcaption", "header", "footer", "article", "nav", "main", "summary", "thead", "tbody", "tfoot", "tr", "td", "th", "caption", "address"}
MARK = {"strong": "bold", "b": "bold", "em": "italic", "i": "italic", "del": "strike", "s": "strike", "strike": "strike", "code": "code", "tt": "code"}
# What 1.1.1 adds to the words of a picture that it does not fetch.
plain = lambda a: re.sub(r" ?\((remote image blocked|[a-z ]*blocked)\)$", "", a).removeprefix("Image" if a.startswith("Image (") else "\0")
squeeze = lambda s: re.sub(r"[ \t\r\n\u200b\ufe0e\ufe0f]+", " ", s).strip()


class Reader:
    def __init__(self):
        self.out, self.text, self.marks, self.on = [], "", [], []

    def say(self, s):
        for m in self.on:
            self.marks.append((m, len(self.text), len(self.text) + len(s)))
        self.text += s

    def flush(self, kind="p"):
        if squeeze(self.text):
            self.out.append([kind, self.text, [[k, self.text[a:b], a] for k, a, b in self.marks]])
        self.text, self.marks = "", []

    def walk(self, e, kind="p"):
        t = e.tag if isinstance(e.tag, str) else None
        c = e.get("class") or ""
        if t is None or "mpp-markdown-toolbar" in c or "mpp-code-toolbar" in c or t in ("button", "svg"):
            pass
        elif "mpp-code-block" in c:
            self.flush(kind)
            lang = e.xpath('string(.//*[contains(@class,"mpp-code-language")])')
            self.out.append([f"code {lang}", "".join(e.xpath(".//pre//text()")), []])
        elif t == "pre":
            self.flush(kind)
            self.out.append(["code", "".join(e.itertext()), []])
        elif "mpp-diagram" in c:
            self.flush(kind)
            self.out.append(["diagram", "", []])
        elif "mpp-math" in c:
            tex = e.xpath('string(.//*[local-name()="annotation"])') or "".join(e.itertext())
            if "display" in c:
                self.flush(kind)
                self.out.append(["math", tex, []])
            else:
                self.text += f"⟦math {tex.strip()}⟧"
        elif t == "br":
            self.say("\n")
        elif t == "img":
            self.text += f"⟦image {plain(e.get('alt') or '')}⟧"
        elif t == "input":
            self.text += "⟦x⟧" if e.get("checked") is not None else "⟦ ⟧"
        elif t == "hr":
            self.flush(kind)
            self.out.append(["rule", "", []])
        elif t in BLOCK:
            self.flush(kind)
            inner = "p"
            if t[0] == "h" and t[1:].isdigit():
                inner = t
            elif t == "li":
                p = e.getparent()
                n = ""
                if p is not None and p.tag == "ol":
                    n = f" {int(p.get('start') or 1) + [x for x in p if x.tag == 'li'].index(e)}"
                task = [x for x in e.iter("input")][:1] if "task-list-item" in c else []
                self.out.append([f"li{n}", "⟦x⟧" if task and task[0].get("checked") is not None else "⟦ ⟧" if task else "", []])
                if task:
                    tail = task[0].tail or ""
                    q = task[0].getparent()
                    q.text = (q.text or "") + tail
                    q.remove(task[0])
            elif t == "blockquote":
                self.out.append(["quote", "", []])
            elif t == "aside" and "admonition" in c:
                title = e.xpath('./*[contains(@class,"admonition-title")]')
                self.out.append(["alert", "".join(title[0].itertext()) if title else "", []])
                for x in title:
                    e.remove(x)
            elif t in ("td", "th"):
                a = "center" if "align-center" in c or e.get("align") == "center" else "right" if "align-right" in c or e.get("align") == "right" else ""
                k = f"{t} {a}".strip()
                self.out.append([k, "", []])
                n = len(self.out)
                self.inside(e, "p")
                self.flush("p")
                # A cell with nothing but words is one leaf.
                if len(self.out) == n + 1 and self.out[-1][0] == "p":
                    self.out[-1][0] = k
                    del self.out[-2]
                if e.tail:
                    self.say(e.tail)
                return
            elif t == "summary":
                inner = "summary"
            elif t == "dt":
                inner = "term"
            self.inside(e, inner)
            self.flush(inner)
        else:
            m = MARK.get(t) or (f"link {e.get('href')}" if t == "a" and e.get("href") else None)
            if m:
                self.on.append(m)
            self.inside(e, kind)
            if m:
                self.on.pop()
        if e.tail:
            self.say(e.tail)

    def inside(self, e, kind):
        if e.text:
            self.say(e.text)
        for x in list(e):
            self.walk(x, kind)


def reference(html):
    root = lxml.html.fragment_fromstring(html, create_parent="div")
    doc = root.xpath('.//*[contains(@class,"mpp-markdown-document")]')
    if not doc:
        return None
    r = Reader()
    r.inside(doc[0], "p")
    r.flush()
    return r.out


def marks(leaf):
    """What each mark covers, parts of one kind that touch being one."""
    text, spans = leaf[1], collections.defaultdict(list)
    for k, s, at in leaf[2]:
        spans[k].append([at, s])
    out = []
    for k, v in spans.items():
        v.sort(key=lambda x: x[0])
        whole = []
        for at, s in v:
            if whole and at <= whole[-1][0] + len(whole[-1][1].encode() if BYTES else whole[-1][1]):
                if at + len(s) > whole[-1][0] + len(whole[-1][1]):
                    whole[-1][1] += s
            else:
                whole.append([at, s])
        out += [(k, squeeze(s)) for _, s in whole if squeeze(s)]
    return sorted(out)


def key(leaf):
    k = leaf[0].split(" ")[0] if leaf[0].startswith(("code", "diagram")) else leaf[0]
    k = {"th center": "th", "td center": "td"}.get(k, k) if FRONT else k
    return (k, "" if k == "diagram" else squeeze(leaf[1]))


def main():
    global BYTES, FRONT
    ref = {}
    for l in open(sys.argv[1]):
        r = json.loads(l)
        ref[r["file"]] = r
    want, many = (sys.argv[3] if len(sys.argv) > 3 else None), int(sys.argv[4]) if len(sys.argv) > 4 else 10
    count, shown = collections.Counter(), 0
    for l in open(sys.argv[2]):
        p = json.loads(l)
        r = ref.get(p["file"])
        if not r or "html" not in r:
            count["the reference drew nothing"] += 1
            continue
        BYTES = False
        a = reference(r["html"])
        if a is None:
            count["the reference shows no document"] += 1
            continue
        BYTES = True
        b = [x for x in p["leaves"] if x[1].strip() or x[0] not in ("p", "summary", "term")]
        FRONT = True  # Only the port draws the names in front matter centred, as a head of a table.
        ka, kb = [key(x) for x in a], [key(x) for x in b]
        what, detail = "same", None
        if ka != kb:
            i = next((i for i, (x, y) in enumerate(zip(ka, kb)) if x != y), min(len(ka), len(kb)))
            wa, wb = squeeze(" ".join(x[1] for x in ka)), squeeze(" ".join(x[1] for x in kb))
            what = "same words, other blocks" if re.sub(r"\W", "", wa) == re.sub(r"\W", "", wb) else "other words"
            detail = (ka[max(0, i - 1):i + 3], kb[max(0, i - 1):i + 3])
        else:
            for x, y in zip(a, b):
                BYTES = False
                mx = marks(x)
                BYTES = True
                my = marks(y)
                # The port also makes links of bare addresses, as GitHub and Qt's view do, and draws heads of tables bold.
                less, more = [m for m in mx if m not in my], [m for m in my if m not in mx and not m[0].startswith("link ") and not (m[0] == "bold" and x[0].startswith("th"))]
                if less or more:
                    what, detail = "other marks", (less, more, key(x)[1][:100])
                    break
        count[what] += 1
        if want == what and shown < many:
            shown += 1
            print(p["file"])
            for d in detail:
                print("   ", str(d)[:420])
    print(dict(count))


main()
