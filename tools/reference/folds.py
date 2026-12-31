#!/usr/bin/env python3
"""The regions that fold beside the original's: folds.py THEIRS OURS LIST [LANGUAGE [N]]

THEIRS is written by colours.cpp, OURS by `cargo run -p euklid-edit --example folds LIST OURS`. Prints for each language how
many files fold the same and how many of all regions, theirs and ours, are the same: the line, its level and the last line.
With a language, N of the differences.
"""
import collections
import struct
import sys

HEAD, BLANK, NUMBER, GROUND = 0x2000, 0x1000, 0xFFF, 0x400


def regions(levels):
    """What Scintilla's GetLastChild finds for every line that heads a region."""
    count = len(levels)
    found = {}
    # The next line that is not blank and at most as deep, by a stack from the end.
    stops = []
    after = [count] * count
    for i in range(count - 1, -1, -1):
        own = levels[i] & NUMBER
        while stops and (levels[stops[-1]] & NUMBER) > own:
            stops.pop()
        after[i] = stops[-1] if stops else count
        if not levels[i] & BLANK:
            while stops and (levels[stops[-1]] & NUMBER) >= own:
                stops.pop()
            stops.append(i)
    for i, level in enumerate(levels):
        if not level & HEAD:
            continue
        end = after[i] - 1
        if end > i and after[i] < count and (level & NUMBER) > (levels[after[i]] & NUMBER) and levels[end] & BLANK:
            end -= 1
        if end > i:
            found[i] = (end, (level & NUMBER) - GROUND)
    return found


def main():
    theirs, ours = open(sys.argv[1], "rb"), open(sys.argv[2], "rb")
    only = sys.argv[4] if len(sys.argv) > 4 else None
    left = int(sys.argv[5]) if len(sys.argv) > 5 else 15
    sums = collections.defaultdict(lambda: [0, 0, 0, 0])
    for entry in open(sys.argv[3]):
        language, path = entry.rstrip("\n").split("\t")
        theirs.seek(struct.unpack("<q", theirs.read(8))[0], 1)
        n, = struct.unpack("<q", theirs.read(8))
        levels = struct.unpack(f"<{n}i", theirs.read(4 * n))
        m, = struct.unpack("<I", ours.read(4))
        flat = struct.unpack("<" + "Ii" * m, ours.read(8 * m))
        if only and language != only:
            continue
        a = regions(levels)
        b = {i: (flat[2 * i], flat[2 * i + 1]) for i in range(m) if flat[2 * i]}
        same = sum(1 for i, x in a.items() if b.get(i) == x)
        s = sums[language]
        s[0] += 1
        s[1] += a == b
        s[2] += same
        s[3] += len(a.keys() | b.keys())
        if only and a != b and left > 0:
            left -= 1
            text = open(path, "rb").read().split(b"\n")
            print(f"{path}: {n} lines, here {m}")
            for i in [i for i in sorted(a.keys() | b.keys()) if a.get(i) != b.get(i)][:4]:
                print(f"  {i + 1}: 1.1.1 {a.get(i)}, here {b.get(i)}  {text[i][:90] if i < len(text) else ''}")
    for language, (files, same, good, all_) in sorted(sums.items()):
        print(f"{language:14}{files:5} files {same:5} the same {100 * good / max(all_, 1):7.2f} % of {all_} regions")


main()
