#!/usr/bin/env python3
"""The colours of files beside the original's: colours.py THEIRS OURS LIST [LANGUAGE [N]]

THEIRS is written by colours.cpp, OURS by `cargo run -p euklid-syntax --example classes LIST OURS`. Prints for each language
how many files are the same and how many of all letters that can be seen are, and how many
have a colour here and none there; with a language, its N most common differences.

colours.cpp needs the source of 1.1.1 (O below) and g++:
  { sed -n '/^using Tokens/,/^} \\/\\/ namespace/p' $O/editor/LanguageManager.cpp | sed '$d'
    sed -n '/LanguageManager::styleTokens/,/^}/p' $O/editor/LanguageManager.cpp | sed 's/LanguageManager:://'; } > tables.inc
  g++ -std=c++20 -O2 -w -I$O -I$O/third_party/lexilla/include -I$O/third_party/lexilla/lexlib -I$O/third_party/scintilla/include
      -I. $O/third_party/lexilla/{lexers,lexlib,.}/*.cxx $O/editor/LanguageSpecs.generated.cpp colours.cpp -o colours
"""
import collections
import struct
import sys

NAMES = "text heading keyword string comment number link type function variable operator property constant boolean tag attribute meta addition deletion warning error".split()


def one(f):
    n, = struct.unpack("<q", f.read(8))
    return f.read(n)


def main():
    theirs, ours = open(sys.argv[1], "rb"), open(sys.argv[2], "rb")
    only = sys.argv[4] if len(sys.argv) > 4 else None
    most = int(sys.argv[5]) if len(sys.argv) > 5 else 15
    sums = collections.defaultdict(lambda: [0, 0, 0, 0, 0])
    kinds = collections.Counter()
    samples = {}
    for entry in open(sys.argv[3]):
        language, path = entry.rstrip("\n").split("\t")
        a, b = one(theirs), one(ours)
        theirs.seek(one_int(theirs) * 4, 1)
        if only and language != only:
            continue
        text = open(path, "rb").read()
        s = sums[language]
        s[0] += 1
        blank = b" \t\r\n"
        bad, i, n = 0, 0, len(text)
        seen = sum(1 for c in text if c not in blank)
        while i < n:
            if a[i] == b[i] or text[i] in blank:
                i += 1
                continue
            j = i
            while j < n and a[j] == a[i] and b[j] == b[i] and text[j] != 10:
                j += 1
            count = sum(1 for c in text[i:j] if c not in blank)
            bad += count
            s[4] += count if a[i] == 65 else 0
            if only:
                k = (NAMES[a[i] - 65], NAMES[b[i] - 65])
                kinds[k] += 1
                line = text.rfind(b"\n", 0, i) + 1
                samples.setdefault(k, []).append((path, text.count(b"\n", 0, i) + 1, text[i:j][:50], text[max(line, i - 50):i + 50].split(b"\n")[0]))
            i = max(j, i + 1)
        s[1] += bad == 0
        s[2] += seen - bad
        s[3] += seen
    for language, (files, same, good, seen, more) in sorted(sums.items()):
        print(f"{language:14}{files:5} files {same:5} the same {100 * good / max(seen, 1):7.2f} % of {seen}, a colour only here {100 * more / max(seen, 1):.2f} %")
    for k, c in kinds.most_common(most):
        print(f"--- 1.1.1 {k[0]}, here {k[1]}: {c}")
        seen = set()
        for path, line, what, around in samples[k][:: max(1, len(samples[k]) // 40)]:
            if what in seen:
                continue
            seen.add(what)
            print(f"  {what.decode(errors='replace')!r}  in  {around.decode(errors='replace')!r}  {'/'.join(path.split('/')[-2:])}:{line}"[:230])
            if len(seen) == 5:
                break


def one_int(f):
    return struct.unpack("<q", f.read(8))[0]


if __name__ == "__main__":
    main()
