#!/usr/bin/env python3
"""What the original makes of the samples: samples.py COLOURS

COLOURS is the program made of colours.cpp (see colours.py). Writes, beside each `NAME.txt` in
crates/euklid-syntax/tests/samples, a file `NAME.1.1.1` with a line for each of its lines: the fold level (hexadecimal) and a
letter per byte, 'A' and up in the order of euklid_syntax::Class. The part of a name before the first dot is the language.
"""
import os
import pathlib
import struct
import subprocess
import sys
import tempfile

where = pathlib.Path(__file__).resolve().parents[2] / "crates/euklid-syntax/tests/samples"
files = sorted(where.glob("*.txt"))
with tempfile.TemporaryDirectory() as d:
    names, out = pathlib.Path(d) / "names", pathlib.Path(d) / "out"
    names.write_text("".join(f"{f.name.split('.')[0]}\t{f}\n" for f in files))
    # 1.1.1 does not fold HTML and XML; its lexer can.
    subprocess.run([sys.argv[1], names, out], check=True, env={**os.environ, "HTML_FOLDS": "1"})
    with open(out, "rb") as f:
        for path in files:
            letters = f.read(struct.unpack("<q", f.read(8))[0])
            count, = struct.unpack("<q", f.read(8))
            levels = struct.unpack(f"<{count}i", f.read(4 * count))
            lines, at = [], 0
            for line, level in zip(path.read_bytes().split(b"\n"), levels, strict=True):
                lines.append(f"{level & 0xffff:04x} {letters[at:at + len(line)].decode()}")
                at += len(line) + 1
            path.with_suffix(".1.1.1").write_text("\n".join(l.rstrip() for l in lines) + "\n")
