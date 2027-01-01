#!/usr/bin/env python3
"""Commands in any order, and after each of them a look at what the window says it shows: the keys are with a part that is in
sight, no list points past its end, a file without changes is what the disk holds. A seed gives the same steps again.

    python3 tools/random_state.py [SEED] [STEPS]
"""
import json, os, random, shutil, subprocess, sys, tempfile, time
from pathlib import Path

import behaviour_test as B
import window_test as T

# What leaves the window, or asks the system.
NOT = {"file.exit", "file.open", "workspace.openFolder", "file.saveAs", "file.exportPdf", "file.revealInSystem", "help.about", "window.new"}
KEYS = ["F6", "shift+F6", "ctrl+1", "ctrl+2", "ctrl+3", "ctrl+shift+e", "ctrl+shift+f", "ctrl+f", "ctrl+h", "ctrl+Tab", "Escape", "Return", "Tab", "Down", "Up", "ctrl+z", "ctrl+s", "ctrl+w",
        "ctrl+shift+m", "ctrl+shift+t", "ctrl+b", "F11", "ctrl+alt+r", "ctrl+shift+b", "ctrl+backslash", "ctrl+alt+Right", "alt+Left", "alt+Right"]


def wrong(s, work):
    """What does not fit together in a state."""
    out, keys, groups = [], s["keys"], s["groups"]
    over = s["palette"] or s["dialog"] or s["settings"]
    if s["active"] >= len(groups):
        out.append("the active group is none")
    for i, g in enumerate(groups):
        if g["tabs"] and g["current"] >= len(g["tabs"]):
            out.append(f"group {i} shows a tab it lacks")
        if len(groups) > 1 and not g["tabs"]:
            out.append(f"group {i} is empty")
        tips = [t["tip"] for t in g["tabs"] if os.sep in t["tip"]]
        if len(tips) != len(set(tips)):
            out.append(f"group {i} has a file twice")
        f = g["file"]
        if f and g["current"] >= len(g["tabs"]):
            out.append(f"group {i} shows a file without a tab")
            continue
        if f and f["path"] and f["text"] is not None and not g["tabs"][g["current"]]["modified"] and not g["notice"] and f["format"] == "UTF-8":
            try:
                if Path(f["path"]).read_bytes().decode("utf-8", "replace") != f["text"]:
                    out.append(f"{f['path']} is said to have no changes and is not as on the disk")
            except OSError:
                pass
        if f and any(x[0] < 1 or x[1] < 1 for sel in f["selections"] for x in sel):
            out.append("a caret before the start")
    if s["find"] and 0 <= s["find"]["group"] < 2 and s["find"]["group"] >= len(groups):
        out.append("Find over a group that is gone")
    if s["find"] and (s["find"]["group"] == 2 and not s["preview"] or s["find"]["group"] == 3 and not s["terminal"]):
        out.append("Find over a part that is gone")
    if not over:
        if keys == "Terminal" and not s["terminal"]:
            out.append("the keys are with a terminal out of sight")
        if keys == "Preview" and not s["preview"]:
            out.append("the keys are with a preview out of sight")
        # The field of the search tells nothing of itself: the place that the keys came from is kept.
        if keys == "Tree" and not (s["side"] and s["sideView"] in (0, 1)):
            out.append("the keys are with a tree out of sight")
        if keys.startswith("Editor") and (int(keys[7:-1]) >= len(groups) or (s["terminalMaximized"] and s["terminal"])):
            out.append("the keys are with an editor out of sight")
        if keys.startswith("Editor") and int(keys[7:-1]) != s["active"]:
            out.append("the keys are with another group than the active one")
        if keys.startswith("Compare") and not s["compare"]:
            out.append("the keys are with a comparison that is gone")
    if s["terminal"] and not s["terminalTabs"]:
        out.append("a terminal without a tab")
    if s["alone"] and len(s["groups"]) and s["side"]:
        out.append("a side bar beside the document alone")
    return out


def main():
    seed, steps = int(sys.argv[1]) if len(sys.argv) > 1 else 1, int(sys.argv[2]) if len(sys.argv) > 2 else 300
    r = random.Random(seed)
    screen = subprocess.Popen(["Xvfb", T.SCREEN, "-screen", "0", "1280x860x24", "-nolisten", "tcp", "-noreset"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    base = Path(tempfile.mkdtemp(prefix="euklid-state-"))
    w = B.Window(base)
    names = ["a.txt", "b.md", "c.py", "d.csv", "e.html", "f.json"]
    for n, t in zip(names, ["one\ntwo\n", "# B\n\n- x\n", "def a():\n    pass\n", "a,b\n1,2\n", "<p>x</p>\n", '{"a": 1}\n']):
        w.file(n, t)
    (w.work / "sub").mkdir()
    (w.work / "sub/a.txt").write_text("sub\n")
    commands = [c for c in w.chords if c not in NOT]
    did = []
    try:
        w.start()
        for i in range(steps):
            k = r.random()
            if k < 0.35:
                did.append(c := r.choice(commands))
                # The terminal keeps Ctrl+K for the shell.
                if w.state()["keys"] == "Terminal":
                    w.tool("key", "ctrl+1")
                w.tool("key", *w.chords[c][1])
            elif k < 0.75:
                did.append(c := r.choice(KEYS))
                w.tool("key", c)
            elif k < 0.88:
                did.append("open " + (n := r.choice(names)))
                w.tool("key", "Escape", "Escape")
                w.open(n)
            else:
                did.append("type")
                w.tool("type", r.choice(["x", "ab ", "1"]))
            if w.run.poll() is not None:
                assert w.run.returncode == 0, w.said()[-1500:]
                did.append("(started again)")
                w.start()
            # A state between two frames may be half of each: only what stays is a mistake.
            bad = []
            for _ in range(14):
                time.sleep(0.05)
                try:
                    if not (bad := wrong(w.state(), w.work)):
                        break
                except FileNotFoundError:
                    pass
            if bad:
                print(f"seed {seed}, step {i}: {bad}\n  after " + ", ".join(did[-12:]) + "\n  " + json.dumps(B.short(w.state()), ensure_ascii=False)[:1500])
                print("\n".join(l for l in w.said().splitlines() if "focus" in l or "key" in l)[-1400:])
                subprocess.run(["scrot", "-o", f"/tmp/state{seed}.png"], env={**os.environ, "DISPLAY": T.SCREEN})
                sys.exit(1)
            assert not (w.config / "crash.log").exists(), (w.config / "crash.log").read_text()
        print(f"seed {seed}: ok, {steps} steps")
    finally:
        w.stop()
        screen.terminate()
        shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
