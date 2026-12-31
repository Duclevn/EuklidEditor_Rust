#!/usr/bin/env python3
"""Gives the real program every command it has, by a key of its own, in one state after another: with nothing open, over
text, tables, drawings and pages, in two groups, with the terminal, in Read mode. It fails when the program ends, catches a
fault of its own or no longer answers.

every_command.py [seed] [rounds]        with EUKLID_TEST_DISPLAY and EUKLID_BINARY as in window_test.py
"""
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import window_test as T

HERE = Path(__file__).resolve().parent.parent
WORDS = ["a", "(", "x y\n", "# T\n", "- [ ] b\n", "| a | b |\n|---|---|\n| 1 | 2 |", "```sh\nls\n```\n", "é", "1", ".*"]


def commands():
    text = (HERE / "crates/euklid-app/src/commands.rs").read_text()
    return re.findall(r'^    c\("([\w.]+)"', text, re.M)


def keys(ids):
    """Two strokes each: Ctrl+K, and a letter or digit with one of five sets of modifiers."""
    second = [(m, k) for m in ("", "Shift+", "Alt+", "Ctrl+", "Ctrl+Shift+") for k in "abcdefghijlmnopqrstuvwxyz0123456789"]
    assert len(ids) <= len(second)
    return {i: (f"Ctrl+K {m}{k.upper()}", ["ctrl+k", f"{m.lower()}{k}"]) for i, (m, k) in zip(ids, second)}


def samples(to):
    """Three files of each kind, under names that Go to File tells apart."""
    kinds, names = {}, []
    for i, f in enumerate(sorted((HERE / "crates").rglob("tests/data/**/*"))):
        if f.is_file() and f.stat().st_size < 300_000 and len(kinds.setdefault(f.suffix, [])) < 3:
            kinds[f.suffix].append(f)
            names.append(f"{i}{f.name}")
            shutil.copy(f, to / names[-1])
    return names


def main():
    SEED, ROUNDS = int(sys.argv[1]) if len(sys.argv) > 1 else 1, int(sys.argv[2]) if len(sys.argv) > 2 else 3
    r = random.Random(SEED)
    screen = subprocess.Popen(["Xvfb", T.SCREEN, "-screen", "0", "1280x860x24", "-nolisten", "tcp", "-noreset"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    base = Path(tempfile.mkdtemp(prefix="every"))
    w = T.Window(base, readMode=SEED % 2 == 0)
    chords = keys(commands())
    (w.config / "keybindings.json").write_text(json.dumps([{"command": i, "key": k} for i, (k, _) in chords.items()]))
    names = samples(w.work)
    crash, env = w.config / "crash.log", {**os.environ, "DISPLAY": T.SCREEN, "LC_ALL": "C.UTF-8"}
    did, ended = [], 0

    def fail(what):
        print(f"seed {SEED}: {what} after {len(did)} commands:\n  " + "\n  ".join(did[-14:]))
        print((crash.read_text() if crash.exists() else w.said())[-1500:])
        sys.exit(1)

    def send(*a):
        subprocess.run(["xdotool", *a], env=env, stderr=subprocess.DEVNULL)

    try:
        w.start()
        for _ in range(ROUNDS):
            order = list(chords)
            r.shuffle(order)
            for n, i in enumerate(order):
                if n % 6 == 0:
                    # Without a window manager nobody gives a window the keyboard back.
                    try:
                        send("windowfocus", w.place())
                    except IndexError:
                        pass
                    if r.random() < 0.7:
                        did.append(f"open {(name := r.choice(names))}")
                        w.open(name)
                    if r.random() < 0.5:
                        send("key", *r.choices(["Down", "End", "ctrl+Home", "shift+Down", "ctrl+a", "shift+ctrl+Right"], k=3))
                    if r.random() < 0.4:
                        send("type", "--delay", "4", r.choice(WORDS))
                did.append(i)
                send("key", "--delay", "12", *chords[i][1])
                time.sleep(0.09)
                # What it asks or opens is left again, or answered.
                send("key", *r.choice([["Escape"], ["Escape", "Escape"], ["Down", "Return"], ["Return", "Escape"], ["Escape"]]))
                if w.run.poll() is not None:
                    if w.run.returncode != 0:
                        fail(f"it ended with {w.run.returncode}")
                    ended += 1
                    w.start()
                if crash.exists():
                    fail("a fault")
                if n % 20 == 0:
                    send("windowfocus", w.place())
                    count = w.said().count(" frame ")
                    send("key", "Escape", "Escape", "F1", "Escape")
                    end = time.time() + 15
                    while w.run.poll() is None and w.said().count(" frame ") == count:
                        if time.time() > end:
                            fail("it does not answer")
                        time.sleep(0.05)
        print(f"seed {SEED}: ok, {len(did)} commands, ended {ended} times")
    finally:
        w.stop()
        screen.terminate()
        shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
