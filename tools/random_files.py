#!/usr/bin/env python3
"""Does random things with files in the real program, ends it in the middle, starts it again, and compares every text with
what a simple model says it has to be: nothing typed may be lost, and nothing on disk may be written over unasked.

random_files.py [seed] [steps]        with EUKLID_TEST_DISPLAY and EUKLID_BINARY as in window_test.py
"""
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import window_test as T

GONE = object()
# Until the program has seen what another one did.
PATIENCE = 1.3


class Model:
    def __init__(self, w, seed):
        self.w, self.r, self.n = w, random.Random(seed), 0
        self.disk, self.text, self.base, self.order = {}, {}, {}, []
        self.untitled, self.front, self.did = 0, None, []
        for i in range(4):
            name = f"tệp{i}.txt" if i % 2 else f"f{i}.md"
            # Two of them are longer than the window, so the caret can be out of sight.
            self.disk[name] = f"dòng một {i}\nline two\n" + "".join(f"  {n}: ớ\n" for n in range(i % 3 * 90))
            w.file(name, self.disk[name])

    def word(self):
        self.n += 1
        return f"w{self.n}{self.r.choice(['', ' ê', ' ớ', '(', 'x y'])} "

    def note(self, what):
        self.did.append(what)

    def there(self):
        return [n for n, t in self.disk.items() if t is not None]

    def dirty(self, name):
        """The text differs from what was read or saved last, or that is not known any more."""
        return name not in self.disk or self.text[name] != self.base[name]

    # ---- What it does ----

    def show(self, name=None):
        name = name or self.r.choice(self.order or self.there())
        if self.disk.get(name) is not None:
            self.w.open(name)
            if name not in self.text:
                self.text[name] = self.base[name] = self.disk[name]
                self.order.append(name)
        else:
            self.w.key("ctrl+1")
            for i in range(1, 24):
                if T.text_of(self.w) == self.text[name]:
                    break
                # It can stand in the other half.
                self.w.key(*(["ctrl+Tab"] if i % 12 else ["ctrl+k", "ctrl+Right"]))
            else:
                raise AssertionError(f"no tab holds {self.text[name]!r}")
        self.front = name
        return name

    def open(self):
        if self.there():
            self.note(f"open {self.show(self.r.choice(self.there()))}")

    def new(self):
        self.untitled += 1
        name = f"new {self.untitled}"
        self.w.key("ctrl+1", "ctrl+n")
        time.sleep(0.2)
        t = self.word()
        self.w.type(t)
        assert (held := T.text_of(self.w)) == t, f"a new text holds {held!r}, not {t!r}"
        self.text[name], self.front = t, name
        self.order.append(name)
        self.note(f"new {name} {t!r}")

    def type(self):
        name, t = self.show(), self.word()
        self.w.key(self.r.choice(["ctrl+Home", "ctrl+End"]))
        at_end = self.r.random() < 0.5
        self.w.key("ctrl+End" if at_end else "ctrl+Home")
        if self.r.random() < 0.4 and hasattr(self.w, "tool"):
            # Scrolled away, and typed all the same.
            self.w.tool("mousemove", "--window", self.w.place(), 600, 400, "click", "--repeat", 25, "--delay", 5, 4 if at_end else 5)
        self.w.type(t)
        # A bracket brings its other half.
        close = ")" if "(" in t else ""
        old = self.text[name]
        if close and T.text_of(self.w) == (old + t.replace("( ", "( )") if at_end else t.replace("( ", "( )") + old):
            t = t.replace("( ", "( )")
        self.text[name] = old + t if at_end else t + old
        self.note(f"type {t!r} in {name} at the {'end' if at_end else 'start'}")

    def over_all(self):
        name, t = self.show(), self.word().replace("(", "")
        old = self.text[name]
        self.w.key("ctrl+a")
        self.w.type(t)
        if self.r.random() < 0.6:
            # Typed over by mistake: one or two steps bring it all back.
            for _ in range(8):
                if T.text_of(self.w) == old:
                    break
                self.w.key("ctrl+z")
            else:
                raise AssertionError(f"undo does not bring {name} back")
            return self.note(f"over all of {name}, undone")
        self.text[name] = t
        self.note(f"over all of {name}: {t!r}")

    def twice(self):
        name = self.show()
        if len(self.text[name]) < 4000:
            self.w.key("ctrl+a", "ctrl+c")
            time.sleep(0.15)
            self.w.key("ctrl+End", "ctrl+v")
            self.text[name] *= 2
            self.note(f"twice {name}")

    def look(self):
        """Another look at the same: nothing of it changes a text, and the keys find it all the same."""
        ways = {
            "wrap": ["alt+z"], "larger": ["ctrl+equal"], "smaller": ["ctrl+minus"], "preview": ["ctrl+shift+b"], "side": ["ctrl+b"],
            "split": ["ctrl+backslash"], "to the other half": ["ctrl+alt+Right"], "other half": ["ctrl+k", "ctrl+Right"], "one": ["alt+shift+1"],
            "two": ["alt+shift+2"], "terminal": ["ctrl+shift+t"], "large terminal": ["ctrl+3", "ctrl+shift+m"], "only": ["ctrl+alt+v", "ctrl+alt+v"],
            "search": ["ctrl+shift+f"], "find": ["ctrl+f"], "compare": ["F6"], "size": [],
        }
        what = self.r.choice(sorted(ways))
        if what == "size":
            self.w.tool("windowsize", self.w.place(), self.r.choice([480, 620, 760, 1000, 1280]), self.r.choice([420, 600, 860]))
            time.sleep(0.4)
        if ways[what]:
            self.w.key(*ways[what])
        time.sleep(0.2)
        self.note(f"look: {what}")

    def save(self):
        files = [n for n in self.order if n in self.disk]
        if not files:
            return
        name = self.show(self.r.choice(files))
        gone, conflict = self.disk[name] is None, self.disk[name] != self.base[name]
        self.w.key("ctrl+s")
        time.sleep(0.4)
        if gone:
            assert not (self.w.work / name).exists(), "it asks before it makes a file again that was taken away"
            self.w.key("Left", "Return")
            conflict = False
        if conflict and self.dirty(name):
            assert (self.w.work / name).read_text() == self.disk[name], "it asks before it writes over another version"
            if self.r.random() < 0.5:
                self.w.key("Escape")
                return self.note(f"not saved over {name}")
            self.w.key("Left", "Left", "Return")
        self.disk[name] = self.base[name] = self.text[name]
        self.w.holds(name, self.text[name])
        self.note(f"save {name}")

    def elsewhere(self):
        """Another program writes a file."""
        name = self.r.choice(list(self.disk))
        clean = name in self.text and not self.dirty(name)
        self.disk[name] = f"{self.word()}from elsewhere\n" + (self.disk[name] or "" if self.r.random() < 0.5 else "")
        p = self.w.work / name
        if self.r.random() < 0.5:
            p.write_text(self.disk[name])
        else:
            q = p.with_suffix(".swp")
            q.write_text(self.disk[name])
            for _ in range(50):
                try:
                    q.replace(p)
                    break
                except PermissionError:
                    # On Windows a file cannot be replaced while someone reads it.
                    time.sleep(0.05)
        time.sleep(PATIENCE)
        if clean:
            self.text[name] = self.base[name] = self.disk[name]
        self.note(f"elsewhere {name}, {'clean' if clean else 'not open or changed'}")

    def gone(self):
        """Another program deletes a file that is open: its text stays."""
        names = [n for n in self.there() if n in self.text]
        if names:
            name = self.r.choice(names)
            (self.w.work / name).unlink()
            self.disk[name] = None
            time.sleep(PATIENCE)
            self.note(f"gone {name}")

    def crash(self):
        time.sleep(2.6)
        self.w.run.kill()
        self.w.run.wait()
        self.again("crash")

    def width(self):
        if not hasattr(self.w, "tool"):
            return 1280
        out = subprocess.run(["xdotool", "getwindowgeometry", "--shell", self.w.place()], env={**os.environ, "DISPLAY": T.SCREEN}, capture_output=True, text=True).stdout
        return int(out.split("WIDTH=")[1].split()[0])

    def quit(self):
        self.w.click(self.width() - 23, 18)
        self.w.ends()
        self.again("quit")

    def again(self, what):
        for name in list(self.text):
            if self.disk.get(name) is None and name in self.disk:
                # Its text comes back as one that was never saved.
                self.base[name] = GONE
        # Something else writes a file while nobody looks.
        if self.r.random() < 0.4:
            name = self.r.choice(list(self.disk))
            clean = name in self.text and not self.dirty(name)
            self.disk[name] = (self.disk[name] or "") + "while it was closed\n"
            (self.w.work / name).write_text(self.disk[name])
            if clean:
                self.text[name] = self.base[name] = self.disk[name]
            what += f", {name} written meanwhile"
        self.w.start()
        time.sleep(0.5)
        self.note(what)
        self.check()

    def check(self):
        for name in list(self.text):
            self.show(name)
            time.sleep(0.15)
            t = T.text_of(self.w)
            assert t == self.text[name], f"{name} holds {t!r}, not {self.text[name]!r}"
        for name, t in self.disk.items():
            p = self.w.work / name
            t2 = p.read_text() if p.exists() else None
            assert t2 == t, f"on disk {name} holds {t2!r}, not {t!r}"

    def step(self):
        f = self.r.choices([self.open, self.new, self.type, self.over_all, self.twice, self.save, self.elsewhere, self.gone, self.crash, self.quit], [2, 1, 6, 1, 1, 4, 3, 1, 1, 1])[0]
        if f == self.new and self.untitled >= 5:
            return
        f()
        if hasattr(self.w, "tool") and self.r.random() < 0.5:
            self.look()


def main():
    seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
    steps = int(sys.argv[2]) if len(sys.argv) > 2 else 60
    screen = subprocess.Popen(["Xvfb", T.SCREEN, "-screen", "0", "1280x860x24", "-nolisten", "tcp", "-noreset"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    base = Path(tempfile.mkdtemp(prefix="euklid-files-"))
    w = T.Window(base, windowBounds=[0, 0, 1280, 860])
    m = Model(w, seed)
    try:
        w.start()
        for i in range(steps):
            m.step()
            assert w.run.poll() is None, "the program ended"
        m.check()
        assert not (w.config / "crash.log").exists(), (w.config / "crash.log").read_text()
        print(f"ok      seed {seed}, {steps} steps")
    except AssertionError as e:
        print(f"FAILED  seed {seed} after {len(m.did)} steps: {e}")
        print("        " + "\n        ".join(m.did[-12:]))
        subprocess.run(["import", "-window", "root", f"/tmp/random-files-{seed}.png"], env={**os.environ, "DISPLAY": T.SCREEN})
        sys.exit(1)
    finally:
        w.stop()
        screen.terminate()
        shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    main()
