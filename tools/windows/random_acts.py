#!/usr/bin/env python3
"""tools/random_files.py on a real Windows: random steps with files in the real program, which is ended in the middle and
started again, and every text compared with what a simple model says it has to be.

    python -X utf8 random_acts.py PORT.exe FOLDER_OF_1.1.1 REPORT_FOLDER SEED STEPS [SEED STEPS ...]
"""
import ctypes, shutil, subprocess, sys, time, traceback
from ctypes import wintypes as w
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import look
from look import OUT, Program, click, key, text, u, k32
import random_files

WORK = look.WORK
random_files.PATIENCE = 2.0
NAMES = {"Return": "enter", "Escape": "esc", "Tab": "tab", "Home": "home", "End": "end", "Left": "left", "Right": "right", "Up": "up", "Down": "down"}
u.OpenClipboard.argtypes = [w.HWND]
u.GetClipboardData.restype = w.HANDLE
k32.GlobalLock.restype = ctypes.c_void_p
k32.GlobalLock.argtypes = k32.GlobalUnlock.argtypes = [w.HANDLE]


def say(*a):
    print(*a, flush=True)
    with open(OUT / "random.txt", "a", encoding="utf-8") as f:
        print(*a, file=f)


class Window:
    """What random_files.py asks of window_test.Window."""

    def __init__(self):
        self.p, self.work, self.first = Program("new"), WORK, True

    @property
    def run(self):
        return self.p.run

    def start(self):
        if self.first:
            self.p.start(settings={})
        else:
            self.p.start(clean=False)
        self.first = False
        click(700, 500)

    def key(self, *k):
        for c in k:
            key("+".join(NAMES.get(x, x.lower()) for x in c.split("+")), wait=0.12)

    def type(self, t):
        text(t)

    def click(self, x, y):
        click(x, y)

    def clipboard(self):
        for _ in range(40):
            if u.OpenClipboard(None):
                break
            time.sleep(0.05)
        else:
            return "the clipboard is held"
        try:
            h = u.GetClipboardData(13)
            if not h:
                return ""
            t = ctypes.wstring_at(k32.GlobalLock(h))
            k32.GlobalUnlock(h)
            return t.replace("\r\n", "\n")
        finally:
            u.CloseClipboard()

    def open(self, name):
        self.key("ctrl+p")
        time.sleep(0.4)
        self.type(name)
        self.key("Return")
        time.sleep(0.3)

    def file(self, name, t):
        (WORK / name).write_text(t)

    def holds(self, name, t):
        end, p = time.time() + 6, WORK / name
        while time.time() < end:
            if p.is_file() and p.read_text() == t:
                return
            time.sleep(0.05)
        raise AssertionError(f"{name} holds {p.read_text() if p.is_file() else None!r}, not {t!r}")

    def ends(self):
        assert self.p.run.wait(12) == 0, f"it ended with {self.p.run.returncode}"


def main():
    look.large_screen()
    failed = []
    pairs = [int(a) for a in sys.argv[4:]]
    for seed, steps in zip(pairs[::2], pairs[1::2]):
        shutil.rmtree(WORK, ignore_errors=True)
        WORK.mkdir(exist_ok=True)
        window = Window()
        m = random_files.Model(window, seed)
        done, began = 0, time.time()
        try:
            window.start()
            for done in range(1, steps + 1):
                m.step()
            m.check()
            say(f"ok      seed {seed}: {done} steps in {time.time() - began:.0f} s")
        except Exception as e:
            failed.append(seed)
            say(f"FAILED  seed {seed}, step {done}: {type(e).__name__}: {e}")
            say("  what it did:", *m.did[-12:], sep="\n    ")
            if not isinstance(e, AssertionError):
                traceback.print_exc()
            try:
                window.p.shot(f"random-{seed}", still=True)
            except Exception:
                pass
        finally:
            if window.run and window.run.poll() is None:
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(window.run.pid)], capture_output=True)
        fault = window.p.config / "crash.log"
        if fault.exists():
            failed.append(seed)
            say("crash.log:", fault.read_text(encoding="utf-8", errors="replace"))
            fault.unlink()
    say("failed:", failed or "none")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
