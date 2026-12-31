#!/usr/bin/env python3
"""tools/every_command.py on a real Windows: every command of the real program by a key of its own, in one state after
another. After every few of them a file is opened, chosen whole and copied: the clipboard has to hold what the file does.

    python -X utf8 every_act.py PORT.exe FOLDER_OF_1.1.1 REPORT_FOLDER SEED [SEED ...]
"""
import json, os, random, shutil, subprocess, sys, time, traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import look
from look import OUT, key, text
import random_acts
import every_command

WORK = look.WORK
# These open a window of another program, which would take the keys from then on.
ELSEWHERE = {"file.open", "file.saveAs", "file.exportPdf", "file.revealInSystem", "workspace.openFolder", "tools.compare", "file.exit"}
CHECK = "check " + "x" * 60 + "\n" + "".join(f"{i}: ớ ê\n" for i in range(300))


def say(*a):
    print(*a, flush=True)
    with open(OUT / "every.txt", "a", encoding="utf-8") as f:
        print(*a, file=f)


def go(seed):
    r = random.Random(seed)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(exist_ok=True)
    window, did = random_acts.Window(), []
    names = every_command.samples(WORK)
    chords = {i: k for i, k in every_command.keys(every_command.commands()).items() if i not in ELSEWHERE}
    # The folder of the settings is made anew by the first start, so the keys come after it.
    window.start()
    window.p.close()
    (window.p.config / "keybindings.json").write_text(json.dumps([{"command": i, "key": k} for i, (k, _) in chords.items()]))
    window.start()
    crash, ended, checks = window.p.config / "crash.log", 0, 0
    try:
        order = list(chords)
        r.shuffle(order)
        for n, i in enumerate(order):
            if n % 6 == 0:
                window.open(r.choice(names))
                if r.random() < 0.4:
                    text(r.choice(every_command.WORDS))
            did.append(i)
            key(*chords[i][1], wait=0.06)
            time.sleep(0.15)
            key(*r.choice([["esc"], ["esc", "esc"], ["down", "enter"], ["enter", "esc"], ["esc"]]), wait=0.05)
            time.sleep(0.1)
            assert not crash.exists(), crash.read_text(encoding="utf-8", errors="replace")
            if window.run.poll() is not None:
                assert window.run.returncode == 0, f"it ended with {window.run.returncode}"
                ended += 1
                window.start()
            if n % 15 == 14 or n + 1 == len(order):
                key("esc", "esc", "esc", wait=0.1)
                (WORK / f"check{n}.txt").write_text(CHECK, encoding="utf-8", newline="\n")
                time.sleep(1.2)
                window.open(f"check{n}.txt")
                time.sleep(0.4)
                for _ in range(3):
                    key("ctrl+a", "ctrl+c")
                    if (held := window.clipboard()) == CHECK:
                        break
                assert held == CHECK, f"a file that was just opened holds {held[:200]!r}"
                checks += 1
        say(f"ok      seed {seed}: {len(did)} commands, {checks} looks at a text, ended {ended} times")
        return True
    except Exception as e:
        say(f"FAILED  seed {seed} after {len(did)} commands: {type(e).__name__}: {e}", *did[-15:], sep="\n    ")
        if not isinstance(e, AssertionError):
            traceback.print_exc()
        window.p.shot(f"every-{seed}", still=True)
        return False
    finally:
        if window.run and window.run.poll() is None:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(window.run.pid)], capture_output=True)


if __name__ == "__main__":
    look.large_screen()
    sys.exit(not all([go(int(s)) for s in sys.argv[4:]]))
