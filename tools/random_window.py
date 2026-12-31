"""Anything in any order: random keys, words, clicks, drags, wheels and window sizes in the real program, with files of every
kind open. It must neither end, nor hang, nor lose what it holds in a fault. A seed gives the same steps again.

    python3 tools/random_window.py [SEED] [STEPS]
"""
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import window_test as T

HERE = Path(__file__).resolve().parent.parent
KEYS = """ctrl+n ctrl+r ctrl+s ctrl+comma ctrl+z ctrl+y ctrl+x ctrl+c ctrl+v ctrl+a ctrl+f ctrl+h ctrl+shift+f ctrl+shift+h ctrl+slash
ctrl+bracketright ctrl+bracketleft alt+Up alt+Down alt+shift+Up alt+shift+Down ctrl+shift+k ctrl+Return ctrl+j ctrl+l ctrl+d ctrl+shift+l
ctrl+alt+Up ctrl+alt+Down alt+shift+i ctrl+u ctrl+shift+bracketleft ctrl+shift+bracketright ctrl+F2 F2 shift+F2 alt+shift+f ctrl+shift+p
ctrl+alt+r ctrl+shift+b ctrl+alt+v ctrl+b ctrl+shift+t ctrl+1 ctrl+shift+e ctrl+2 ctrl+3 F6 shift+F6 ctrl+backslash ctrl+alt+Right
alt+shift+1 alt+shift+2 alt+z ctrl+equal ctrl+minus ctrl+0 ctrl+p ctrl+g ctrl+shift+o ctrl+shift+backslash alt+Left alt+Right F8 shift+F8
ctrl+Tab ctrl+shift+Tab ctrl+w ctrl+shift+grave ctrl+shift+w ctrl+shift+m F1 F10 alt+f alt+e alt+v Tab shift+Tab Return Return Return
Escape Escape Escape Escape space Delete BackSpace Up Down Left Right Home End Prior Next ctrl+Home ctrl+End shift+Down shift+End
ctrl+shift+Right ctrl+Left ctrl+BackSpace Menu""".split()
CHORDS = "ctrl+shift+t ctrl+x ctrl+u ctrl+l ctrl+0 ctrl+j ctrl+Right ctrl+p ctrl+t ctrl+s m".split()
WORDS = ["a", "x y", "echo hi", "(", "{[", "\"", "# T", "- [ ] b", "| a | b |", "```", "$x^2$", "<b>", "1.5", "é", "日本", "👩‍👩‍👧", "ế", "0", ".*", "::", "a,b", "  "]


def samples(to):
    kinds = {}
    for f in sorted((HERE / "crates").rglob("tests/data/**/*")) + sorted((HERE / "samples").rglob("*")):
        if f.is_file() and f.stat().st_size < 300_000:
            kinds.setdefault(f.suffix, []).append(f)
    return [shutil.copy(f, to / f"{i}{f.name}") and f"{i}{f.name}" for v in kinds.values() for i, f in enumerate(v[:3])]


def busy(p):
    t = lambda: sum(map(int, Path(f"/proc/{p}/stat").read_text().rsplit(")", 1)[1].split()[11:13]))
    a = t()
    time.sleep(0.25)
    return t() - a > 20


def step(r, size):
    w, h = size
    k = r.random()
    at = lambda: ["mousemove", "--window", "WIN", r.randrange(w), r.randrange(h)]
    if k < 0.45:
        return ["key", "--delay", 5, r.choice(KEYS)]
    if k < 0.50:
        return ["key", "ctrl+k", "key", r.choice(CHORDS)]
    if k < 0.62:
        return ["type", "--delay", 4, "--args", 1, r.choice(WORDS)]
    if k < 0.80:
        return at() + ["click", r.choice([1, 1, 1, 1, 2, 3])]
    if k < 0.84:
        return at() + ["click", "--repeat", r.choice([2, 3]), "--delay", 20, 1]
    if k < 0.90:
        return at() + ["mousedown", 1] + at() + at() + ["mouseup", 1]
    if k < 0.98:
        return at() + ["click", "--repeat", r.randrange(1, 9), "--delay", 5, r.choice([4, 5])]
    size[:] = [r.randrange(365, 1280), r.randrange(300, 800)]
    return ["windowsize", "WIN", *size]


def main():
    seed, steps = int(sys.argv[1]) if len(sys.argv) > 1 else 1, int(sys.argv[2]) if len(sys.argv) > 2 else 600
    r = random.Random(seed)
    screen = subprocess.Popen(["Xvfb", T.SCREEN, "-screen", "0", "1280x860x24", "-nolisten", "tcp", "-noreset"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    base = Path(tempfile.mkdtemp(prefix="any"))
    w = T.Window(base, readMode=r.random() < 0.5)
    names, size, did, ended = samples(w.work), [1280, 800], [], 0
    crash = w.config / "crash.log"
    env = {**os.environ, "DISPLAY": T.SCREEN, "LC_ALL": "C.UTF-8"}

    def fail(what):
        print(f"seed {seed}: {what} after {len(did)} steps\n  " + "\n  ".join(" ".join(map(str, d)) for d in did[-14:]))
        print((crash.read_text() if crash.exists() else w.said())[-1500:])
        sys.exit(1)

    try:
        w.start()
        while len(did) < steps:
            if w.run.poll() is not None:
                if w.run.returncode != 0:
                    fail(f"it ended with {w.run.returncode}")
                ended += 1
                w.start()
            if r.random() < 0.3:
                w.open(r.choice(names))
            batch = [step(r, size) for _ in range(12)]
            did += batch
            try:
                win = w.place()
            except IndexError:
                continue
            subprocess.run(["xdotool", *[str(win if a == "WIN" else a) for s in batch for a in s]], env=env, stderr=subprocess.DEVNULL)
            if crash.exists():
                fail("a fault")
            end = time.time() + 15
            while w.run.poll() is None and busy(w.run.pid):
                if time.time() > end:
                    fail("it hangs")
            # The commands come up wherever the keys are.
            if w.run.poll() is None and len(did) % 120 == 0:
                subprocess.run(["xdotool", "windowfocus", win, "key", "--delay", "30", "Escape", "Escape", "Escape", "ctrl+shift+p"], env=env, stderr=subprocess.DEVNULL)
                end = time.time() + 8
                while w.run.poll() is None and "Palette" not in w.said()[-3000:]:
                    if time.time() > end:
                        fail("the commands do not come up")
                    # Without a window manager nobody gives the keyboard back when a box of the system ends.
                    has = subprocess.run(["xdotool", "getwindowfocus"], env=env, capture_output=True, text=True).stdout.strip()
                    again = [] if has == win else ["windowfocus", win, "key", "Escape", "key", "ctrl+shift+p"]
                    subprocess.run(["xdotool", *again, "key", "--delay", "30", "a", "BackSpace"], env=env, stderr=subprocess.DEVNULL)
                    time.sleep(0.1)
                subprocess.run(["xdotool", "key", "Escape"], env=env, stderr=subprocess.DEVNULL)
        print(f"seed {seed}: ok, {len(did)} steps, left {ended} times")
    finally:
        w.stop()
        screen.terminate()
        shutil.rmtree(base, ignore_errors=True)


main()
