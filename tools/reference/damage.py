#!/usr/bin/env python3
"""Damaged copies of files: damage.py LIST LANGUAGE SEED N DIR OUTLIST

LIST and OUTLIST have lines "language<TAB>path". Lines and pieces of the files of a language are taken out, doubled and
swapped; what a lexer does with text that is wrong shows its states far better than good files do.
"""
import os
import random
import sys

PIECES = [b"'", b'"', b"/", b"#", b"{", b"}", b"(", b")", b"<<", b"\\", b"%", b"$", b"@", b":", b";", b"=", b"*/", b"/*", b"`", b"-", b"\n"]


def damage(r, text):
    lines = text.replace(b"\r\n", b"\n").replace(b"\r", b"\n").split(b"\n")
    if len(lines) > 400:
        a = r.randrange(len(lines) - 300)
        lines = lines[a:a + 300]
    for _ in range(r.randint(2, 12)):
        j = r.randrange(len(lines))
        line = lines[j]
        what = r.randrange(5)
        if what == 0:
            if len(lines) > 3:
                lines.pop(j)
        elif what == 1 and line:
            a = r.randrange(len(line))
            lines[j] = line[:a] + line[a + r.randint(1, 4):]
        elif what == 2:
            lines[j] = line + b" " + r.choice(lines).strip()
        elif what == 3:
            a = r.randrange(len(line) + 1)
            lines[j] = line[:a] + r.choice(PIECES) + line[a:]
        else:
            i = r.randrange(len(lines))
            lines[i], lines[j] = lines[j], lines[i]
    return b"\n".join(lines).decode("utf-8", "ignore").encode()


def main():
    names, language, seed, count, to, out = sys.argv[1:]
    r = random.Random(int(seed))
    files = [l.rstrip("\n").split("\t")[1] for l in open(names) if l.startswith(language + "\t")]
    os.makedirs(to, exist_ok=True)
    with open(out, "a") as made:
        for k in range(int(count)):
            path = f"{to}/{language}{seed}-{k}"
            with open(path, "wb") as f:
                f.write(damage(r, open(r.choice(files), "rb").read()))
            made.write(f"{language}\t{path}\n")


if __name__ == "__main__":
    main()
