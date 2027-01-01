#!/usr/bin/env python3
"""What the interface tests of 1.1.1 ask for, asked of this window: each step looks at what the window then shows.

    cargo build --workspace && python3 tools/behaviour_test.py [name of a test ...]

The window writes what it shows as words (`EUKLID_STATE`); every command has a key of its own here. Needs what window_test.py needs."""
import json, os, shutil, subprocess, sys, tempfile, time
from pathlib import Path

import every_command as E
import window_test as T

SCREEN = T.SCREEN


class Window(T.Window):
    def __init__(self, base, **settings):
        super().__init__(base, windowBounds=[0, 0, 1280, 860], **settings)
        self.chords = E.keys(E.commands())
        (self.config / "keybindings.json").write_text(json.dumps([{"command": i, "key": k} for i, (k, _) in self.chords.items()]))
        os.environ["EUKLID_STATE"] = str(base / "state.json")

    def usual_keys(self):
        """With the keys that the program has by itself: a terminal keeps Ctrl+K, the start of the others."""
        (self.config / "keybindings.json").unlink()

    def choose(self, command):
        """A command by its name, from wherever the keys are."""
        self.key("ctrl+shift+p")
        self.sees("the commands", lambda s: s["palette"])
        self.type(command)
        self.sees(command, lambda s: s["palette"]["rows"][0]["text"].rstrip("….").lower() == command.lower())
        self.key("Return")
        self.sees("the list to go", lambda s: not s["palette"])
        time.sleep(0.15)

    def state(self):
        return json.loads((self.base / "state.json").read_text())

    def run_command(self, *ids):
        for i in ids:
            self.key(*self.chords[i][1])
            time.sleep(0.12)

    def sees(self, what, of, wait=T.WAIT):
        """Waits until `of(state)` is true."""
        end, s = time.time() + wait, None
        while time.time() < end:
            assert self.run.poll() is None, f"the program ended with {self.run.returncode}:\n{self.said()[-800:]}"
            try:
                s = self.state()
                if of(s):
                    return s
            except (IndexError, KeyError, TypeError, FileNotFoundError):
                pass
            time.sleep(0.04)
        raise AssertionError(f"{what}\n        " + json.dumps(short(s), ensure_ascii=False)[:1800] + "\n        " + repr(((s or {}).get("terminalText") or "")[-300:]))

    def stays(self, what, of, wait=0.5):
        time.sleep(wait)
        return self.sees(what, of, 0.2)

    def text(self, want, what="the text"):
        return self.sees(f"{what}: not {want!r}", lambda s: now(s)["file"]["text"] == want)

    def answer(self, title, button):
        """Presses a button of the question that is open."""
        s = self.sees(f"the question {title!r}", lambda s: s["dialog"] and title in s["dialog"]["title"] + s["dialog"]["text"])
        d = s["dialog"]
        for _ in range((d["buttons"].index(button) - d["default"]) % len(d["buttons"])):
            self.key("Tab")
        self.key("Return")
        self.sees("the question to go", lambda s: s["dialog"] != d)
        return d


def short(s):
    keep = ("title", "keys", "alone", "readMode", "side", "sideView", "preview", "active", "terminal", "terminalTabs", "terminalNotice", "message", "find", "palette", "dialog", "compare")
    out = {k: s[k] for k in keep if s and s.get(k)}
    out["groups"] = [{k: v for k, v in g.items() if v} for g in (s or {}).get("groups", [])]
    return out


def now(s):
    return s["groups"][s["active"]]


def titles(s, g=None):
    return [t["title"] for t in s["groups"][s["active"] if g is None else g]["tabs"]]


def start_page(w):
    a, b = w.file("a.txt", "one\n"), w.file("main.cpp", "int main() {}\n")
    w.start()
    s = w.sees("the start page", lambda s: now(s)["kind"] == 1)
    assert "Untitled" not in s["title"] and w.work.name in s["title"], s["title"]
    assert s["recent"]["files"] == [], s["recent"]
    assert not any(i in ("position", "encoding", "language") for i, _ in s["status"]), s["status"]
    w.run_command("file.save")
    w.stays("Save on the start page does nothing", lambda s: now(s)["kind"] == 1 and not s["dialog"])
    w.type("x")
    s = w.sees("typing shows the text", lambda s: now(s)["kind"] == 0 and now(s)["file"]["text"] == "x")
    assert titles(s) == ["Untitled"] and "Untitled" in s["title"], (titles(s), s["title"])
    w.key("ctrl+a", "ctrl+x")
    w.run_command("file.close")
    w.answer("Unsaved Changes", "Discard")
    w.sees("the page again", lambda s: now(s)["kind"] == 1)
    w.key("ctrl+v")
    w.sees("pasting too", lambda s: now(s)["file"]["text"] == "x")
    w.run_command("file.close")
    w.answer("Unsaved Changes", "Discard")
    w.sees("the page again", lambda s: now(s)["kind"] == 1)
    w.run_command("file.new")
    w.sees("one new tab", lambda s: now(s)["kind"] == 0 and len(titles(s)) == 1)
    w.run_command("file.new")
    w.sees("two", lambda s: len(titles(s)) == 2)
    w.run_command("file.close", "file.close")
    w.sees("the page after both", lambda s: now(s)["kind"] == 1)
    w.run_command("file.new")
    w.open("a.txt")
    w.sees("the file takes the place of the blank one", lambda s: titles(s) == ["a.txt"])
    w.open("main.cpp")
    w.run_command("file.closeAll")
    s = w.sees("the recent files, the last one first", lambda s: now(s)["kind"] == 1 and s["recent"]["files"] == ["main.cpp", "a.txt"])
    w.run_command("file.openRecent")
    s = w.sees("the list of recent files", lambda s: s["palette"] and len(s["palette"]["rows"]) >= 2)
    w.type("main")
    w.key("Return")
    w.sees("the chosen one", lambda s: titles(s) == ["main.cpp"])
    w.run_command("file.close")
    a.unlink()
    w.run_command("file.openRecent")
    w.type("a.txt")
    w.key("Return")
    s = w.sees("what is missing is said", lambda s: "not found" in s["message"] + str(s["dialog"]) or "no longer" in s["message"] + str(s["dialog"]))
    if s["dialog"]:
        w.key("Return")
    w.sees("and taken off the list", lambda s: s["recent"]["files"] == ["main.cpp"])
    w.run_command("file.clearRecent")
    w.sees("an empty list", lambda s: s["recent"] == {"folders": [], "files": []})


def two_groups(w):
    w.file("a.cpp", "int a() {\n  return 1;\n}\n" * 5)
    w.file("b.txt", "bee\n")
    w.file("c.txt", "sea\n")
    w.start()
    w.open("a.cpp")
    w.sees("one group", lambda s: len(s["groups"]) == 1 and titles(s) == ["a.cpp"])
    w.run_command("view.splitEditor")
    w.sees("the same file in the right group, which has the keys", lambda s: len(s["groups"]) == 2 and s["active"] == 1 and titles(s, 0) == titles(s, 1) == ["a.cpp"] and s["keys"] == "Editor(1)")
    w.type("//")
    w.sees("the other view follows", lambda s: s["groups"][0]["file"]["text"].startswith("//int") and s["groups"][0]["tabs"][0]["modified"] and s["groups"][1]["tabs"][0]["modified"])
    w.open("b.txt")
    w.sees("in the group in use", lambda s: titles(s, 1) == ["a.cpp", "b.txt"] and titles(s, 0) == ["a.cpp"])
    w.run_command("edit.find")
    w.sees("Find over the right group", lambda s: s["find"] and s["find"]["group"] == 1)
    w.key("Escape")
    w.run_command("view.focusOtherEditorGroup")
    w.sees("the left one, title too", lambda s: s["active"] == 0 and "a.cpp" in s["title"])
    w.open("b.txt")
    w.sees("a file of the other group opens as another view", lambda s: titles(s, 0) == ["a.cpp", "b.txt"] and titles(s, 1) == ["a.cpp", "b.txt"])
    w.run_command("view.moveEditorToOtherGroup")
    w.sees("two views of one file become one", lambda s: titles(s, 0) == ["a.cpp"] and titles(s, 1) == ["a.cpp", "b.txt"] and s["active"] == 1)
    w.open("c.txt")
    w.run_command("view.moveEditorToOtherGroup")
    w.sees("a tab moves", lambda s: titles(s, 0) == ["a.cpp", "c.txt"] and titles(s, 1) == ["a.cpp", "b.txt"] and s["active"] == 0)
    w.open("a.cpp")
    w.run_command("file.close")
    s = w.stays("one of two views closes without a question, its text stays", lambda s: not s["dialog"] and titles(s, 0) == ["c.txt"] and titles(s, 1) == ["a.cpp", "b.txt"])
    w.run_command("view.focusOtherEditorGroup")
    w.run_command("file.new")
    w.type("draft")
    w.sees("a draft at the right", lambda s: s["active"] == 1 and len(titles(s, 1)) == 3)
    w.run_command("view.layoutSingle")
    s = w.sees("joined in order, without a question", lambda s: len(s["groups"]) == 1 and not s["dialog"])
    assert titles(s) == ["c.txt", "a.cpp", "b.txt", "Untitled"], titles(s)
    assert now(s)["file"]["text"] == "draft"
    w.run_command("view.layoutTwoColumns")
    w.sees("two columns", lambda s: len(s["groups"]) == 2 and s["active"] == 1 and s["groups"][1]["file"]["text"] == "draft")
    w.run_command("file.close")
    w.sees("the last tab of a group takes the group with it", lambda s: len(s["groups"]) == 1 and not s["dialog"] and "Untitled" in titles(s))


def document_only(w):
    w.file("doc.md", "# Doc\n\ntext\n")
    w.file("code.py", "print(1)\n")
    w.file("more.py", "print(2)\n")
    w.start()
    w.open("doc.md")
    w.run_command("view.toggleTerminal")
    w.sees("a terminal", lambda s: s["terminal"])
    w.key("ctrl+1")
    w.type("mine ")
    w.sees("typed", lambda s: now(s)["file"]["text"].startswith("mine # Doc"))
    w.run_command("view.toggleViewOnly")
    s = w.sees("only the document", lambda s: s["alone"] and now(s)["reads"] and not s["side"] and not s["terminal"])
    assert "doc.md" in s["title"] or "doc.md" in s["center"], (s["title"], s["center"])
    w.key("ctrl+b")
    w.stays("no Explorer there", lambda s: not s["side"])
    w.type("zzz")
    w.stays("nothing is typed", lambda s: "zzz" not in now(s)["file"]["text"])
    w.key("ctrl+shift+p")
    s = w.sees("the commands", lambda s: s["palette"])
    names = [r["text"] for r in s["palette"]["rows"]]
    assert not any("Sort Lines" in n or "Format Document" in n or "Run Active" in n or "Find in Files" in n for n in names), names
    w.key("Escape")
    # Another start hands over a file: it is only looked at.
    w.hand("code.py")
    s = w.sees("the text of the code, not to be written in", lambda s: now(s)["file"]["path"].endswith("code.py") and now(s)["file"]["readOnly"])
    w.hand("more.py")
    s = w.sees("the next one", lambda s: now(s)["file"]["path"].endswith("more.py"))
    w.run_command("edit.find")
    w.type("print")
    w.sees("Find works", lambda s: s["find"] and s["find"]["result"] in ("1 of 1", "1/1", "1 of 1 "))
    w.key("Escape")
    w.run_command("view.toggleViewOnly")
    s = w.sees("back, with the terminal", lambda s: not s["alone"] and s["terminal"])
    assert "code.py" not in titles(s), titles(s)
    w.open("doc.md")
    s = w.sees("the unsaved text", lambda s: now(s)["file"]["text"].startswith("mine # Doc"))
    assert now(s)["tabs"][now(s)["current"]]["modified"]


def document_only_with_nothing_open(w):
    w.file("doc.md", "# Doc\n")
    w.start()
    w.run_command("view.toggleViewOnly")
    s = w.sees("an empty page", lambda s: s["alone"])
    w.hand("doc.md")
    w.sees("the file, drawn", lambda s: s["alone"] and now(s)["reads"])
    w.run_command("view.zoomIn")
    w.sees("the zoom", lambda s: s["zoom"] and s["zoom"] != "100%")
    assert json.loads((w.config / "settings.json").read_text()).get("viewOnly") in (None, False)


def hand(w, *names):
    env = {**os.environ, "DISPLAY": SCREEN, "EUKLID_CONFIG": str(w.config), "LC_ALL": "C.UTF-8"}
    env.pop("EUKLID_STATE")
    assert subprocess.run([T.BINARY, *names], env=env, cwd=w.work, timeout=8, capture_output=True).returncode == 0


Window.hand = hand


def reading(w):
    w.file("a.md", "# A\n\n" + "line\n\n" * 80 + "## End\n")
    w.file("b.md", "# B\n")
    w.file("t.csv", "a,b\n1,2\n")
    w.file("c.py", "x = 1\n")
    w.settings["readMode"] = True
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start()
    w.sees("Read mode at the start page", lambda s: s["readMode"] and now(s)["kind"] == 1)
    w.open("a.md")
    s = w.sees("the page", lambda s: now(s)["reads"] and not s["preview"])
    assert any("Reading" in t for _, t in s["status"]), s["status"]
    w.run_command("edit.toggleLineComment")
    w.type("q")
    w.stays("nothing is written", lambda s: now(s)["file"]["text"].startswith("# A\n"))
    w.open("c.py")
    w.sees("code is text", lambda s: not now(s)["reads"])
    w.type("y")
    w.sees("and can be written", lambda s: now(s)["file"]["text"] == "yx = 1\n")
    w.key("ctrl+z")
    w.open("t.csv")
    w.sees("a table", lambda s: now(s)["reads"])
    w.open("a.md")
    w.run_command("edit.find")
    w.type("End")
    w.sees("Find looks through the page", lambda s: s["find"] and s["find"]["result"] and now(s)["reads"])
    w.key("Escape")
    w.run_command("edit.replace")
    w.sees("Replace shows the text", lambda s: s["find"] and s["find"]["replace"] and not now(s)["reads"] and s["readMode"])
    w.run_command("view.backToReading")
    w.sees("back, without Find", lambda s: now(s)["reads"] and not s["find"])
    w.key("ctrl+g")
    w.type("9")
    w.key("Return")
    s = w.sees("a line shows the text", lambda s: not now(s)["reads"] and now(s)["file"]["selections"][0][1] == [9, 1])
    assert now(s)["badge"], "the way back to reading"
    w.open("b.md")
    w.sees("another tab reads", lambda s: now(s)["reads"])
    w.open("a.md")
    w.sees("and the first one again", lambda s: now(s)["reads"])
    w.run_command("view.togglePreview")
    w.sees("Live Preview leaves Read mode", lambda s: s["preview"] and not s["readMode"] and not now(s)["reads"])
    w.open("b.md")
    w.sees("each tab for itself", lambda s: not s["preview"])
    w.open("a.md")
    w.sees("which stays", lambda s: s["preview"])
    w.run_command("view.toggleReading")
    w.sees("Read mode closes it", lambda s: now(s)["reads"] and not s["preview"])
    w.run_command("view.toggleReading")
    w.stays("and does not bring it back", lambda s: not now(s)["reads"] and not s["preview"])
    w.run_command("view.toggleReading", "file.new")
    w.type("# x")
    w.sees("a draft stays text", lambda s: not now(s)["reads"] and now(s)["file"]["text"] == "# x")


def run_and_selection(w):
    w.file("job (1) & co.sh", 'echo "ran in $PWD" > ran.txt\n')
    d = w.work / "a b"
    d.mkdir()
    shutil.move(w.work / "job (1) & co.sh", d)
    w.file("t.md", "one\n\n```sh\necho first >> out.txt\necho second >> out.txt\n```\n\n```python\nprint(1)\nprint(2)\n```\n")
    w.file("lines.txt", "echo A >> l.txt\necho B >> l.txt\necho C >> l.txt\n")
    w.start()
    w.open("t.md")
    w.run_command("terminal.runActiveFile")
    w.stays("Markdown does not run", lambda s: not s["terminal"])
    w.open("job")
    w.run_command("terminal.runActiveFile")
    w.sees("a terminal", lambda s: s["terminal"])
    w.until(lambda: (d / "ran.txt").is_file() and (d / "ran.txt").read_text() == f"ran in {d}\n", "the file to run in its folder")
    w.key("ctrl+1")
    w.open("t.md")
    w.key("ctrl+g")
    w.type("5")
    w.key("Return")
    w.run_command("terminal.runSelection")
    w.until(lambda: (d / "out.txt").is_file() and (d / "out.txt").read_text() == "first\nsecond\n", "the block to run")
    w.sees("the keys stay in the text", lambda s: s["keys"] == "Editor(0)")
    w.key("ctrl+g")
    w.type("10")
    w.key("Return")
    w.run_command("terminal.runSelection")
    s = w.sees("the line alone", lambda s: "print(2)" in s["terminalText"])
    assert "print(1)" not in s["terminalText"]
    time.sleep(0.4)
    w.open("lines.txt")
    # Two selections, the later one made first.
    w.key("ctrl+End", "Up", "ctrl+alt+Up", "ctrl+alt+Up", "shift+End")
    w.run_command("terminal.runSelection")
    w.until(lambda: (d / "l.txt").is_file() and (d / "l.txt").read_text() == "A\nB\nC\n", "the selections in the order of the text")
    w.key("Escape")
    # Something runs: it asks.
    w.run_command("view.focusTerminal")
    w.type("head -n 1 > g.txt")
    w.key("Return")
    time.sleep(0.4)
    w.key("ctrl+1")
    w.key("ctrl+Home")
    w.run_command("terminal.runSelection")
    d2 = w.answer("", "Cancel")
    w.stays("nothing typed", lambda s: s["terminalText"].count("echo A >> l.txt") == 1)
    w.run_command("terminal.runSelection")
    w.answer("", [b for b in d2["buttons"] if b != "Cancel"][0])
    w.until(lambda: (d / "g.txt").is_file() and (d / "g.txt").read_text() == "echo A >> l.txt\n", "the typed line read by the command")
    # The folder of the file.
    w.run_command("terminal.openActiveFileFolder")
    w.sees("the shell goes there", lambda s: f"cd '{w.work}'" in s["terminalText"] or f"cd {w.work}" in s["terminalText"])


def comparing(w):
    eight = "1\n2\n3\n4\n5\n6\n7\n8\n"
    w.file("a.txt", eight)
    w.file("b.txt", "1\ntwo\n3\n4\n5\n6\n6b\n7\n8\n")
    w.file("crlf.txt", "").write_bytes(eight.replace("\n", "\r\n").encode())
    w.file("bom.txt", "").write_bytes(b"\xef\xbb\xbf" + eight.encode())
    w.file("spaces.txt", eight.replace("3\n", "3  \n"))
    w.file("bin.dat", "").write_bytes(bytes(range(256)))
    w.start()

    def compare(name):
        w.open(name)
        w.open("a.txt")
        w.sees("both", lambda s: titles(s)[now(s)["current"]] == "a.txt")
        w.run_command("tools.compare")
        w.sees("something to pick from", lambda s: s["palette"])
        w.type(name)
        time.sleep(0.3)
        w.key("Return")

    compare("b.txt")
    s = w.sees("two differences", lambda s: s["compare"] and s["compare"]["summary"].startswith("Difference 1 of 2"))
    assert "a.txt" in s["compare"]["title"] and "b.txt" in s["compare"]["title"], s["compare"]
    w.key("F7")
    w.sees("the second", lambda s: s["compare"]["summary"].startswith("Difference 2 of 2"))
    w.key("F7")
    w.sees("and round", lambda s: s["compare"]["summary"].startswith("Difference 1 of 2"))
    w.key("shift+F7")
    w.sees("and back", lambda s: s["compare"]["summary"].startswith("Difference 2 of 2"))
    w.key("Escape")
    w.sees("closed", lambda s: not s["compare"])
    for name, words in (("crlf.txt", "line ending"), ("bom.txt", "utf-8 bom"), ("bin.dat", "")):
        compare(name)
        s = w.sees(name, lambda s: (s["compare"] and not s["compare"]["summary"].startswith("Difference") and words in str(s["compare"]).lower()) or (name == "bin.dat" and (s["dialog"] or s["message"] != "work")))
        w.key("Escape")
        w.sees("closed", lambda s: not s["compare"] and not s["dialog"])
    compare("spaces.txt")
    w.sees("a difference in blanks", lambda s: s["compare"]["summary"].startswith("Difference 1 of 1"))
    w.key("Escape")
    w.type("new")
    compare("b.txt")
    w.sees("the unsaved text", lambda s: "unsaved" in s["compare"]["left"].lower() + s["compare"]["title"].lower())


def writing_tools(w):
    w.file("t.txt", "b\r\nA\r\na\r\n")
    w.start()
    w.open("t.txt")

    def does(id, want, undo=1):
        before = now(w.state())["file"]["text"]
        w.run_command(id)
        w.text(want, id)
        for _ in range(undo):
            w.key("ctrl+z")
        w.text(before, "undone: " + id)

    does("edit.sortLinesAscending", "A\r\na\r\nb\r\n")
    does("edit.sortLinesDescending", "b\r\na\r\nA\r\n")
    does("edit.sortLinesAscendingIgnoreCase", "A\r\na\r\nb\r\n")
    does("edit.reverseLines", "a\r\nA\r\nb\r\n")
    does("edit.joinLines", "b A\r\na\r\n")
    does("tools.base64Encode", "Yg0KQQ0KYQ0K")
    does("tools.urlEncode", "b%0D%0AA%0D%0Aa%0D%0A")
    w.sees("nothing left to save", lambda s: not now(s)["tabs"][0]["modified"])
    w.key("ctrl+Home")
    w.type("###")
    w.run_command("tools.base64Decode")
    w.sees("why it was not decoded", lambda s: "ase64" in s["message"] and now(s)["file"]["text"] == "###b\r\nA\r\na\r\n")
    w.key("ctrl+z")
    w.run_command("edit.convertLineEndingsToLf")
    w.text("b\nA\na\n")
    w.run_command("edit.convertLineEndingsToLf")
    w.sees("already so", lambda s: "LF" in s["message"])
    w.key("ctrl+z")
    w.text("b\r\nA\r\na\r\n")
    (w.work / "j.json").write_text('{"b":[1,2],"a":{}}')
    w.open("j.json")
    w.key("Right", "Right", "Right")
    w.sees("the caret", lambda s: now(s)["file"]["selections"][0][1] == [1, 4])
    w.run_command("edit.formatDocument")
    s = w.text('{\n    "b": [\n        1,\n        2\n    ],\n    "a": {}\n}')
    assert "ormatted" in s["message"], s["message"]
    assert now(s)["file"]["selections"][0][1] == [2, 7], now(s)["file"]["selections"]
    w.key("ctrl+z")
    w.text('{"b":[1,2],"a":{}}')
    (w.work / "bad.json").write_text('{"b":[1,2,"a":{}}')
    w.open("bad.json")
    w.run_command("edit.formatDocument")
    s = w.sees("the mistake is named and the caret stands there", lambda s: "ine 1" in s["message"] and now(s)["file"]["selections"][0][1][1] > 5)
    w.text('{"b":[1,2,"a":{}}')
    w.open("t.txt")
    w.run_command("edit.formatDocument")
    w.stays("a text is not formatted", lambda s: not now(s)["tabs"][now(s)["current"]]["modified"])


def encodings(w):
    p = w.file("w.txt", "")
    p.write_bytes(b"caf\xe9 \x80\r\n")
    w.start()
    w.open("w.txt")
    w.sees("bytes that are no UTF-8", lambda s: "bytes" in now(s)["file"]["format"].lower() or "binary" in now(s)["file"]["format"].lower())

    def pick(command, name):
        w.run_command(command)
        w.sees("the encodings", lambda s: s["palette"])
        w.type(name)
        time.sleep(0.2)
        w.key("Return")

    pick("file.reopenWithEncoding", "Windows-1252")
    s = w.text("caf\u00e9 \u20ac\r\n")
    assert not now(s)["tabs"][0]["modified"]
    w.key("ctrl+End")
    w.type("ok")
    w.run_command("file.save")
    w.until(lambda: p.read_bytes() == b"caf\xe9 \x80\r\nok", "the same code page on disk")
    # Unsaved words: it asks.
    w.type("x")
    pick("file.reopenWithEncoding", "Windows-1258")
    w.answer("", "Cancel")
    w.stays("nothing changed", lambda s: now(s)["file"]["text"].endswith("okx"))
    # Changed outside, it is still read so.
    w.key("ctrl+z")
    w.run_command("file.save")
    time.sleep(0.4)
    p.write_bytes(b"na\xefve\r\n")
    w.text("na\u00efve\r\n")
    p.write_bytes(b"plain\r\n")
    w.sees("also when it holds letters of ASCII only", lambda s: now(s)["file"]["text"] == "plain\r\n" and "1252" in now(s)["file"]["format"])
    # A letter that has no place there.
    pick("file.saveWithEncoding", "UTF-8 with BOM")
    w.until(lambda: p.read_bytes() == b"\xef\xbb\xbfplain\r\n", "the mark")
    w.key("ctrl+End")
    w.paste("\u1ec7")
    pick("file.saveWithEncoding", "Windows-1252")
    s = w.sees("it says which letter", lambda s: s["dialog"] and "U+1EC7 (line 2)" in s["dialog"]["text"])
    w.key("Return")
    assert p.read_bytes() == b"\xef\xbb\xbfplain\r\n"
    w.stays("the text stays", lambda s: now(s)["file"]["text"].endswith("\u1ec7") and "1252" not in now(s)["file"]["format"])
    # Half a letter of Shift-JIS.
    j = w.file("j.txt", "")
    j.write_bytes("\u65e5\u672c".encode("shift-jis")[:-1])
    w.open("j.txt")
    pick("file.reopenWithEncoding", "Shift")
    s = w.sees("it is refused with the name of the encoding", lambda s: "Shift" in s["message"] + str(s["dialog"]))
    if s["dialog"]:
        w.key("Return")
    # What was chosen comes back with the next start.
    pick("file.saveWithEncoding", "UTF-16 LE")


def the_terminal_and_its_place(w):
    w.file("a.txt", "one\ntwo\nthree\nfour\n")
    w.start()
    w.open("a.txt")
    w.run_command("view.togglePreview")
    w.key("ctrl+shift+t")
    s = w.sees("below", lambda s: s["terminal"] and not s["terminalRight"] and s["keys"] == "Terminal")
    time.sleep(0.8)
    w.key("ctrl+shift+m")
    w.sees("the whole room", lambda s: s["terminalMaximized"])
    w.type("echo a.txt:3:2")
    w.key("Return")
    w.sees("the shell goes on", lambda s: s["terminalText"].count("a.txt:3:2") == 2)
    w.key("ctrl+p")
    w.type("a.txt:2")
    w.key("Return")
    w.sees("a line brings the text back", lambda s: not s["terminalMaximized"] and s["keys"] == "Editor(0)" and now(s)["file"]["selections"][0][1][0] == 2)
    w.key("ctrl+shift+m")
    w.sees("again", lambda s: s["terminalMaximized"])
    w.key("ctrl+1")
    w.sees("and back", lambda s: not s["terminalMaximized"] and s["keys"] == "Editor(0)")
    w.key("ctrl+shift+m")
    w.sees("once more", lambda s: s["terminalMaximized"])
    w.key("ctrl+3", "ctrl+shift+t")
    w.sees("hidden", lambda s: not s["terminal"])
    w.key("ctrl+shift+t")
    w.sees("shown again, not over everything", lambda s: s["terminal"] and not s["terminalMaximized"])
    w.key("ctrl+1")
    w.run_command("terminal.togglePlacement")
    w.sees("at the right", lambda s: s["terminalRight"])
    w.key("ctrl+1")
    w.key("ctrl+f")
    w.sees("Find", lambda s: s["find"])
    w.key("Escape")
    # F8: the places that the output names, one after the other.
    w.key("ctrl+3")
    w.type("clear; echo a.txt:2:1 bad; echo gone.txt:7 bad; echo a.txt:4: worse")
    w.key("Return")
    time.sleep(0.5)
    w.key("ctrl+1")
    for line in (2, 4, 2):
        w.key("F8")
        w.sees(f"line {line}", lambda s: now(s)["file"]["selections"][0][1][0] == line and s["keys"] == "Editor(0)")
    w.key("shift+F8")
    w.sees("back", lambda s: now(s)["file"]["selections"][0][1][0] == 4)
    w.stop_kindly()
    w.start()
    w.sees("where it was", lambda s: s["terminal"] and s["terminalRight"])


def the_terminal_goes_along(w):
    """The question of 1.1.1 after another folder was opened."""
    a, b = w.base / "one place", w.base / "other"
    a.mkdir(), b.mkdir()
    (a / "a.txt").write_text("a\n")
    (b / "b.txt").write_text("b\n")
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1)
    w.type("PROMPT_COMMAND='printf \"\\033]7;file://$PWD\\007\"'")
    w.key("Return")
    w.sees("the shell says where it is", lambda s: s["terminalFolder"])
    w.hand(str(a))
    w.sees("the question", lambda s: "Change" in s["terminalNotice"] + str(s["dialog"]))
    w.answer("Terminal", "Not Now")
    w.stays("it stays", lambda s: s["terminalFolder"] == str(w.work))
    w.hand(str(b))
    w.answer("Terminal", "Change Folder")
    w.sees("it goes along", lambda s: s["terminalFolder"] == str(b))
    w.key("ctrl+3")
    w.type("half a wor")
    time.sleep(0.4)
    w.hand(str(a))
    time.sleep(0.6)
    if w.state()["dialog"]:
        w.answer("Terminal", "Change Folder")
    w.stays("nothing is typed into a line that is being written", lambda s: s["terminalFolder"] == str(b) and s["terminalText"].rstrip().endswith("half a wor"))


def letters_of_the_terminal(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(0.9)
    rows = lambda: len(w.state()["terminalText"].split("\n"))
    w.type("stty size")
    w.key("Return")
    size = lambda s: [l for l in s["terminalText"].split("\n") if l.strip() and all(p.isdigit() for p in l.split())]
    first = size(w.sees("the size", size))[-1]
    w.key("ctrl+equal", "ctrl+equal", "ctrl+equal")
    time.sleep(0.4)
    w.type("stty size")
    w.key("Return")
    larger = size(w.sees("another", lambda s: size(s)[-1] != first))[-1]
    assert int(larger.split()[1]) < int(first.split()[1]), (first, larger)
    w.key("ctrl+0")
    time.sleep(0.4)
    w.type("stty size")
    w.key("Return")
    w.sees("as before", lambda s: size(s)[-1] == first)
    assert json.loads((w.config / "settings.json").read_text())["terminalFontSize"] in (13, None)


def finding_in_files(w):
    w.file("a.txt", "Beta beta\nalphabet\n")
    w.file("b.py", "x = 'beta'\n")
    d = w.work / "sub"
    d.mkdir()
    (d / "c.txt").write_text("nothing\nbeta\n")
    (w.work / "bin.dat").write_bytes(b"\0\1beta\0")
    w.start()
    w.open("a.txt")
    w.key("ctrl+Home", "shift+End")
    w.key("ctrl+shift+f")
    w.sees("the chosen words are looked for", lambda s: s["sideView"] == 1 and s["search"]["text"] == "Beta beta")
    w.key("ctrl+a")
    w.type("beta")
    s = w.sees("three files", lambda s: len([r for r in s["search"]["rows"] if len(r) == 3]) == 3 and not s["search"]["busy"])
    assert "4 results in 3 files" in s["search"]["message"], s["search"]["message"]
    assert [r[0] for r in s["search"]["rows"] if len(r) == 3] == ["a.txt", "b.py", "c.txt"], s["search"]["rows"]
    w.key("alt+w")
    w.sees("whole words", lambda s: "4 results" in s["search"]["message"])
    w.key("alt+c")
    w.sees("the case", lambda s: "3 results" in s["search"]["message"])
    w.key("alt+c", "alt+w", "alt+r")
    w.key("ctrl+a")
    w.type("(")
    w.sees("a bad pattern", lambda s: s["search"]["error"])
    w.key("ctrl+a")
    w.type("b.ta")
    w.sees("a good one", lambda s: "4 results" in s["search"]["message"] and not s["search"]["error"])
    w.key("alt+r")
    w.key("ctrl+a")
    w.type("beta")
    w.sees("words again", lambda s: "4 results" in s["search"]["message"])
    w.key("Down", "Down", "Return")
    w.sees("the first one opens and is chosen", lambda s: now(s)["file"]["path"].endswith("a.txt") and now(s)["file"]["selections"][0] == [[1, 1], [1, 5]])
    # Unsaved words are searched as they stand here.
    w.key("ctrl+1", "ctrl+End")
    w.type("beta")
    w.key("ctrl+shift+f")
    w.stays("coming back keeps the list", lambda s: "4 results" in s["search"]["message"])
    w.key("ctrl+a")
    w.type("beta")
    w.sees("the unsaved one too", lambda s: "5 results" in s["search"]["message"])
    w.key("ctrl+1", "ctrl+f")
    w.key("alt+r", "ctrl+a")
    w.type("b.ta")
    w.sees("a pattern in Find", lambda s: s["find"]["result"].endswith("of 3"))
    w.key("alt+r")
    w.sees("and no pattern", lambda s: "o results" in s["find"]["result"])


def the_disk_and_what_is_open(w):
    p, q = w.file("a.txt", "one\ntwo\n"), w.file("b.txt", "bee\n")
    w.start()
    w.open("a.txt")
    w.open("b.txt")
    w.type("mine ")
    p.write_text("one\n2\ntwo\n")
    q.write_text("other\n")
    w.sees("what has changes here asks", lambda s: now(s)["notice"] and now(s)["file"]["text"] == "mine bee\n")
    w.run_command("file.save")
    d = w.answer("changed on disk", "Cancel")
    assert d["buttons"] == ["Overwrite", "Revert", "Save As\u2026", "Cancel"], d["buttons"]
    assert q.read_text() == "other\n"
    w.run_command("file.save")
    w.answer("changed on disk", "Overwrite")
    w.until(lambda: q.read_text() == "mine bee\n", "the file")
    w.stays("our own save is no change", lambda s: not now(s)["notice"], 1.2)
    w.open("a.txt")
    w.text("one\n2\ntwo\n")
    w.run_command("tools.compareBeforeReload")
    w.sees("the text of before beside the new one", lambda s: s["compare"] and s["compare"]["left"] == "a.txt before reload" and s["compare"]["summary"].startswith("Difference 1 of 1"))
    w.key("Escape")
    w.type("x")
    w.run_command("file.revert")
    w.answer("evert", "Cancel")
    w.stays("kept", lambda s: now(s)["file"]["text"].startswith("x"))
    w.run_command("file.revert")
    d = w.sees("the question", lambda s: s["dialog"])["dialog"]
    w.answer("evert", [b for b in d["buttons"] if b != "Cancel"][0])
    w.sees("as on disk", lambda s: now(s)["file"]["text"] == "one\n2\ntwo\n" and not now(s)["tabs"][now(s)["current"]]["modified"])
    p.unlink()
    time.sleep(1.5)
    w.stays("the text of a deleted file stays", lambda s: now(s)["file"]["text"] == "one\n2\ntwo\n")


def what_comes_back(w):
    w.file("doc.md", "# Doc\n")
    w.file("a.txt", "a\n")
    w.file("w.txt", "").write_bytes(b"caf\xe9\n")
    w.start()
    w.open("doc.md")
    w.run_command("view.togglePreview")
    w.open("w.txt")
    w.run_command("file.reopenWithEncoding")
    w.type("Windows-1252")
    w.key("Return")
    w.text("caf\u00e9\n")
    w.type("z")
    w.run_command("view.splitEditor")
    w.open("a.txt")
    w.run_command("file.new")
    w.type("draft")
    w.open("a.txt")
    want = lambda s: titles(s, 0) == ["doc.md", "w.txt"] and titles(s, 1) == ["w.txt", "a.txt", "Untitled"] and s["groups"][1]["current"] == 1 and s["groups"][0]["current"] == 1
    w.sees("two groups", lambda s: want(s) and s["active"] == 1)
    time.sleep(2.6)
    assert json.loads((w.config / "Session/session.json").read_text())["activeGroup"] == 1
    w.run.kill()
    w.run.wait()
    w.start()
    s = w.sees("all of it, after a kill", want)
    assert s["groups"][0]["file"]["text"] == "zcaf\u00e9\n" and "1252" in s["groups"][0]["file"]["format"], s["groups"][0]["file"]
    assert s["groups"][0]["live"] == [True, False], s["groups"][0]["live"]
    # The click of the start put the left group in front.
    w.run_command("file.save")
    w.until(lambda: (w.work / "w.txt").read_bytes() == b"zcaf\xe9\n", "the code page on disk")
    # The switch is turned off: it asks at the end.
    w.stop_kindly()
    w.settings.update(json.loads((w.config / "settings.json").read_text()))
    w.settings["hotExit"] = False
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start()
    w.sees("nothing comes back", lambda s: now(s)["kind"] == 1)
    w.type("words")
    w.run_command("file.exit")
    w.answer("Unsaved Changes", "Cancel")
    w.stays("still here", lambda s: now(s)["file"]["text"] == "words")
    w.run_command("file.exit")
    w.answer_last("Unsaved Changes", "Discard")
    w.ends()


def stop_kindly(w):
    w.click(1257, 18)
    if w.run.poll() is None:
        time.sleep(0.6)
        try:
            d = w.state()["dialog"]
        except FileNotFoundError:
            d = None
        if d and w.run.poll() is None:
            w.key("Tab", "Return") if d["default"] != 0 else w.key("Return")
    w.ends()


def answer_last(w, title, button):
    s = w.sees(title, lambda s: s["dialog"] and title in s["dialog"]["title"])
    d = s["dialog"]
    for _ in range((d["buttons"].index(button) - d["default"]) % len(d["buttons"])):
        w.key("Tab")
    w.key("Return")


Window.stop_kindly, Window.answer_last = stop_kindly, answer_last


def tabs_and_their_names(w):
    for d in ("x", "y", "z"):
        (w.work / d).mkdir()
        (w.work / d / "same.txt").write_text(d + "\n" * 90 + "end\n")
    w.file("other.txt", "o\n")
    w.start(w.work / "x/same.txt", w.work / "y/same.txt", w.work / "other.txt")
    s = w.sees("two of one name say where they are", lambda s: len(titles(s)) == 3)
    assert "x" in titles(s)[0] and "y" in titles(s)[1] and titles(s)[2] == "other.txt", titles(s)
    w.hand("z/same.txt")
    s = w.sees("three", lambda s: len(titles(s)) == 4)
    assert len(set(titles(s))) == 4, titles(s)
    w.key("ctrl+End")
    w.run_command("file.close")
    w.sees("closed", lambda s: len(titles(s)) == 3)
    w.run_command("file.reopenClosed")
    w.sees("open again where it was left", lambda s: "z" in titles(s)[now(s)["current"]] and now(s)["file"]["selections"][0][1][0] == 92)
    w.run_command("file.closeOthers")
    s = w.sees("one, with its plain name", lambda s: titles(s) == ["same.txt"])
    w.run_command("file.reopenClosed", "file.reopenClosed", "file.reopenClosed")
    w.sees("all of them", lambda s: len(titles(s)) == 4)
    (w.work / "other.txt").unlink()
    w.run_command("file.closeAll")
    for _ in range(4):
        w.run_command("file.reopenClosed")
    s = w.sees("those that are still there", lambda s: len(titles(s)) == 3)
    w.run_command("view.showAllEditors")
    s = w.sees("the list, the current one chosen", lambda s: s["palette"] and len(s["palette"]["rows"]) == 3)
    assert s["palette"]["current"] == now(s)["current"], s["palette"]
    w.key("Escape")
    w.key("ctrl+Tab")
    w.sees("the next one", lambda t: now(t)["current"] != now(s)["current"])


def lists_to_pick_from(w):
    w.file("mainWindow.cpp", "int a;\nint b() {\n}\nint c() {\n}\n")
    w.file("manual.txt", "x\n" * 40)
    w.file("domain.txt", "d\n")
    w.start()
    w.key("ctrl+p")
    w.type("mw")
    w.sees("the capital letters lead", lambda s: s["palette"]["rows"][0]["text"] == "mainWindow.cpp")
    w.key("Return")
    w.sees("open", lambda s: titles(s) == ["mainWindow.cpp"] and not s["palette"])
    w.key("ctrl+p")
    w.type(">")
    w.sees("commands", lambda s: any("Save" in r["text"] or ":" in r["text"] for r in s["palette"]["rows"]))
    w.key("Escape", "ctrl+p")
    w.sees("files", lambda s: any(r["text"] == "manual.txt" for r in s["palette"]["rows"]))
    w.type("@")
    w.sees("symbols", lambda s: [r["text"] for r in s["palette"]["rows"]][-2:] and any("b" in r["text"] for r in s["palette"]["rows"]) and not any("manual" in r["text"] for r in s["palette"]["rows"]))
    w.type("c")
    w.key("Return")
    w.sees("the symbol", lambda s: now(s)["file"]["selections"][0][1][0] == 4)
    w.key("ctrl+p")
    w.type("manual.txt:12:2")
    w.key("Return")
    w.sees("line and column", lambda s: now(s)["file"]["path"].endswith("manual.txt") and now(s)["file"]["selections"][0][1] == [12, 2])
    w.key("ctrl+g")
    w.type("999")
    w.sees("no such line", lambda s: "between 1 and 41" in s["palette"]["footer"])
    w.key("BackSpace", "BackSpace", "BackSpace")
    w.type("41")
    w.key("Return")
    w.sees("the last line", lambda s: now(s)["file"]["selections"][0][1][0] == 41)
    w.key("alt+Left")
    w.sees("back", lambda s: now(s)["file"]["selections"][0][1] == [12, 2])
    w.key("alt+Left")
    w.sees("to the other file", lambda s: now(s)["file"]["path"].endswith("mainWindow.cpp"))
    w.key("alt+Right")
    w.sees("and on", lambda s: now(s)["file"]["path"].endswith("manual.txt"))
    w.key("ctrl+shift+p")
    w.type("show whitespace")
    w.key("Return")
    time.sleep(0.2)
    w.key("ctrl+shift+p")
    s = w.sees("what was used last comes first", lambda s: "Show Whitespace" in s["palette"]["rows"][0]["text"] and s["palette"]["rows"][0]["note"])
    w.key("Escape")
    assert json.loads((w.config / "settings.json").read_text()).get("showWhitespace") is True or w.until(lambda: json.loads((w.config / "settings.json").read_text()).get("showWhitespace"), "the switch in the settings") is None


def keys_of_the_file(w):
    k = w.config / "keybindings.json"
    k.unlink()
    w.file("a.txt", "a\n")
    w.start()
    w.key("ctrl+shift+p")
    w.type("keyboard shortcuts (json)")
    w.key("Return")
    s = w.sees("the file, with every command in it", lambda s: titles(s) == ["keybindings.json"] and k.exists())
    text = k.read_text()
    left_out = [i for i in E.commands() if i not in text]
    assert len(left_out) == 9 and "file.exit" in left_out, left_out
    w.key("ctrl+a")
    w.paste('[{"key": "ctrl+shift+j", "command": "file.new"}, {"command": "-edit.find"}, {"key": "nonsense+q", "command": "file.save"}]')
    w.key("ctrl+s")
    w.sees("what is wrong in it", lambda s: "nonsense" in s["message"] + str(s["dialog"]) or "keybindings" in s["message"])
    w.key("ctrl+f")
    w.stays("the key is taken away", lambda s: not s["find"])
    w.key("ctrl+shift+j")
    w.sees("the new one works at once", lambda s: "Untitled" in titles(s))
    w.key("ctrl+shift+p")
    w.type("new file")
    w.sees("and stands beside its command", lambda s: s["palette"])
    w.key("Escape")


def the_settings_window(w):
    w.file("a.py", "x\n")
    w.start()
    w.open("a.py")
    before = json.loads((w.config / "settings.json").read_text())
    w.key("ctrl+comma")
    s = w.sees("the window", lambda s: s["settings"] and s["settings"]["page"] == 0)
    pages = []
    for _ in range(4):
        pages.append(w.state()["settings"])
        w.key("ctrl+Tab")
        time.sleep(0.15)
    assert len({p["page"] for p in pages}) == 4
    rows = [r[1] for p in pages for r in p["rows"]]
    w.key("Escape")
    w.sees("closed", lambda s: not s["settings"])
    time.sleep(1.2)
    after = json.loads((w.config / "settings.json").read_text())
    changed = {k for k in before if before[k] != after.get(k)}
    assert changed <= {"recentFiles", "recentCommands", "windowBounds"}, changed


def bookmarks_and_folds(w):
    w.file("a.cpp", "int a() {\n  if (1) {\n    b();\n  }\n}\nint c() {\n  d();\n}\n")
    w.start()
    w.open("a.cpp")
    line = lambda s: now(s)["file"]["selections"][0][1][0]
    w.key("F2")
    w.sees("none yet", lambda s: "bookmark" in s["message"].lower())
    for n in (3, 7):
        w.key("ctrl+g")
        w.type(str(n))
        w.key("Return")
        w.run_command("edit.toggleBookmark")
    w.key("ctrl+Home", "F2")
    w.sees("the first", lambda s: line(s) == 3)
    w.key("F2")
    w.sees("the second", lambda s: line(s) == 7)
    w.key("F2")
    w.sees("round", lambda s: line(s) == 3)
    w.key("shift+F2")
    w.sees("back round", lambda s: line(s) == 7)
    w.key("ctrl+Home", "ctrl+Return")
    w.type("//")
    w.key("ctrl+Home", "F2")
    w.sees("they go with their lines", lambda s: line(s) == 4)
    w.key("ctrl+Home")
    w.run_command("edit.foldAll")
    w.key("Down")
    w.sees("a closed region is one line", lambda s: line(s) == 7)
    w.key("ctrl+Home", "F2")
    w.sees("a bookmark opens it", lambda s: line(s) == 4)
    w.key("Up")
    w.sees("open", lambda s: line(s) == 3)
    w.run_command("edit.clearBookmarks", "edit.nextBookmark")
    w.sees("none left", lambda s: "bookmark" in s["message"].lower() and line(s) == 3)


def writing_markdown(w):
    w.file("a.md", "- one\n\n|a|b|\n|-|-|\n|longer|x|\n")
    w.file("a.txt", "- one\n")
    w.start()
    w.open("a.md")
    w.key("End", "Return")
    w.type("two")
    w.key("Return", "Return")
    w.type("x")
    w.sees("the list goes on, and ends at an empty item", lambda s: now(s)["file"]["text"].startswith("- one\n- two\nx\n"))
    w.key("Up")
    w.run_command("edit.toggleTaskItem", "edit.toggleTaskItem")
    w.sees("a task, done", lambda s: "\n- [x] two\n" in now(s)["file"]["text"])
    w.key("ctrl+g")
    w.type("6")
    w.key("Return")
    w.run_command("edit.formatTable")
    w.sees("a table in columns", lambda s: "| longer | x   |\n" in now(s)["file"]["text"] and "| a      | b   |\n" in now(s)["file"]["text"])
    w.key("ctrl+Home")
    w.run_command("edit.formatTable")
    w.sees("no table here", lambda s: "table" in s["message"].lower())
    w.open("a.txt")
    w.key("End", "Return")
    w.sees("a text has no lists", lambda s: now(s)["file"]["text"] == "- one\n\n")
    w.run_command("edit.toggleTaskItem")
    w.sees("and says so", lambda s: "arkdown" in s["message"])


def names_of_terminals(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1)
    names = lambda s: [t["title"] for t in s["terminalTabs"]]
    w.key("ctrl+shift+grave")
    w.sees("two", lambda s: len(names(s)) == 2 and s["terminalTabs"][1]["active"])
    time.sleep(0.8)
    w.type("printf '\\033]0;build\\007'; sleep 2")
    w.key("Return")
    w.sees("the title that a program sets", lambda s: names(s)[1] == "build")
    time.sleep(2.2)
    w.key("ctrl+Prior")
    w.sees("the first one", lambda s: s["terminalTabs"][0]["active"])
    w.key("ctrl+Next")
    w.key("ctrl+shift+p")
    w.type("rename terminal tab")
    w.key("Return")
    time.sleep(0.3)
    w.type("  mine ")
    w.key("Return")
    w.sees("the typed name wins", lambda s: names(s)[1] == "mine")
    w.type("printf '\\033]0;later\\007'")
    w.key("Return")
    w.stays("and stays", lambda s: names(s)[1] == "mine")
    w.key("ctrl+shift+p")
    w.type("duplicate terminal tab")
    w.key("Return")
    s = w.sees("a third one, without the typed name", lambda s: len(names(s)) == 3 and names(s)[2] != "mine" and s["terminalTabs"][2]["active"])
    time.sleep(0.8)
    w.type("sleep 77")
    w.key("Return")
    time.sleep(0.5)
    w.key("ctrl+shift+p")
    w.type("close all terminal tabs")
    w.key("Return")
    d = w.sees("one question", lambda s: s["dialog"])["dialog"]
    w.key("Escape")
    w.stays("all are there", lambda s: len(names(s)) == 3 and not s["dialog"])
    w.key("ctrl+shift+p")
    w.type("close all terminal tabs")
    w.key("Return")
    w.sees("asked again", lambda s: s["dialog"])
    w.key("Tab", "Return") if d["default"] else w.key("Return")
    w.sees("gone, and the panel too", lambda s: not names(s) and not s["terminal"] and not s["dialog"])


def showing_and_measuring(w):
    w.file("two.js", "if (a) {\n  b();\n  if (c) {\n    d();\n  }\n}\n")
    w.file("tabs.c", "int a() {\n\tb();\n\tif (c) {\n\t\td();\n\t}\n}\n")
    w.file("plain.txt", "a\nb\n")
    w.start()
    said = lambda s: dict(s["status"])
    w.open("two.js")
    w.sees("two blanks", lambda s: "Spaces: 2" in said(s).values())
    w.key("Tab")
    w.sees("and the key gives two", lambda s: now(s)["file"]["text"].startswith("  if (a)"))
    w.key("ctrl+z")
    w.open("tabs.c")
    w.sees("tabs", lambda s: any(v.startswith("Tabs:") for v in said(s).values()))
    w.key("Tab")
    w.sees("a tab", lambda s: now(s)["file"]["text"].startswith("\tint a"))
    w.key("ctrl+z")
    w.open("plain.txt")
    w.sees("nothing to go by", lambda s: "Spaces: 4" in said(s).values())
    w.run_command("view.toggleWhitespace", "view.toggleLineEndings", "view.toggleWordWrap")
    keep = lambda: json.loads((w.config / "settings.json").read_text())
    w.until(lambda: keep().get("showWhitespace") and keep().get("showLineEndings"), "the switches in the settings")
    wrapped = keep()["wordWrap"]
    w.run_command("view.toggleWhitespace", "view.toggleLineEndings", "view.toggleWordWrap")
    w.until(lambda: not keep().get("showWhitespace") and not keep().get("showLineEndings") and keep()["wordWrap"] != wrapped, "and off")
    w.run_command("view.zoomIn", "view.zoomIn")
    w.until(lambda: keep()["editorFontSizePx"] == 16, "the size of the letters")
    w.run_command("view.zoomReset")
    w.until(lambda: keep()["editorFontSizePx"] == 14, "the usual size")


def other_windows_wait(w):
    w.file("a.md", "# A\n")
    w.file("b.txt", "b\n")
    w.settings["readMode"] = True
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start()
    env = {**os.environ, "DISPLAY": SCREEN, "EUKLID_CONFIG": str(w.config), "LC_ALL": "C.UTF-8"}
    env.pop("EUKLID_STATE")
    waits = subprocess.Popen([T.BINARY, "--wait", "b.txt", "a.md"], env=env, cwd=w.work)
    w.sees("both", lambda s: titles(s) == ["b.txt", "a.md"])
    w.sees("what is waited for is there to be written, not read", lambda s: now(s)["file"]["path"].endswith("a.md") and not now(s)["reads"])
    w.run_command("view.splitEditor")
    w.sees("in two groups", lambda s: len(s["groups"]) == 2)
    w.run_command("file.close")
    w.open("b.txt")
    w.run_command("file.close")
    time.sleep(0.5)
    assert waits.poll() is None, "one file is still open"
    w.sees("the first", lambda s: titles(s) == ["a.md"])
    w.run_command("file.close")
    assert waits.wait(5) == 0
    # Nothing to wait for.
    assert subprocess.run([T.BINARY, "--wait", "gone.txt"], env=env, cwd=w.work, timeout=8).returncode in (0, 1)


def claude_code_and_its_limits(w):
    w.file("a.txt", "one\ntwo\n")
    w.file("b.txt", "bee\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+shift+t")
    time.sleep(1)
    agent = T.Agent(w)
    path = str(w.work / "a.txt")
    say = lambda name, **a: (agent.ask(name, **a), agent.answer(1.5))[1]
    for bad in ("//server/share/x.txt", "a.txt", "\\\\server\\x"):
        said = say("openFile", filePath=bad)
        assert "true" not in str(said).lower() or "success" in str(said) and "false" in str(said).lower(), (bad, said)
    say("openFile", filePath=str(w.work / "b.txt"), startText="ee")
    w.sees("the file, its words chosen, the keys still in the terminal", lambda s: now(s)["file"]["path"].endswith("b.txt") and now(s)["file"]["selections"][0] == [[1, 2], [1, 4]] and s["keys"] == "Terminal")
    big = "x" * (5 * 1024 * 1024 + 10)
    said = say("openDiff", old_file_path=path, new_file_path=path, new_file_contents=big, tab_name="big")
    assert not w.state()["compare"]
    change = lambda n: agent.ask("openDiff", old_file_path=path, new_file_path=path, new_file_contents=f"{n}\n", tab_name=f"t{n}")
    for n in range(8):
        change(n)
    s = w.sees("eight wait", lambda s: s["compare"] and s["compare"]["review"] == 8)
    change(9)
    time.sleep(0.5)
    w.sees("the ninth is refused", lambda s: s["compare"]["review"] == 8)
    # The lock and the tabs go with the program.
    agent.close()
    w.sees("they end with their program", lambda s: not s["compare"])
    assert w.file("a.txt").read_text() == "one\ntwo\n"
    locks = list((w.base / "claude/ide").glob("*.lock"))
    assert len(locks) == 1, locks
    w.type("exit")
    w.key("Return")
    w.until(lambda: not list((w.base / "claude/ide").glob("*.lock")), "the lock to go with the last shell")


def what_an_agent_asks(w):
    """The questions of Claude Code over the link, one after another, as the program answers them."""
    w.file("a.txt", "one\ntwo\n")
    (w.work / "win.txt").write_bytes(b"one\r\ntwo\r\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+shift+t")
    time.sleep(1)
    agent = T.Agent(w)
    path = lambda name: str(w.work / name)
    say = lambda tool, **a: (agent.ask(tool, **a), agent.answer(1.5))[1]
    review = lambda name, text, tab: agent.ask("openDiff", old_file_path=path(name), new_file_path=path(name), new_file_contents=text, tab_name=tab)
    opened = lambda: (w.sees("a review", lambda s: s["compare"] and s["compare"]["review"] == 1), w.sees("that can be accepted", lambda s: s["compare"]["canAccept"]))[1]
    gone = lambda: w.sees("no review", lambda s: not s["compare"])
    assert w.work.name in say("getWorkspaceFolders")[0]
    assert json.loads(say("getDiagnostics")[0]) == []
    assert "a.txt" in say("getOpenEditors")[0]
    assert "b.txt" not in say("getOpenEditors")[0]
    # What is typed and not saved is known, a change to it refused, and saved when asked.
    w.key("ctrl+1")
    w.type("x")
    assert '"isDirty":true' in say("checkDocumentDirty", filePath=path("a.txt"))[0].replace(" ", "")
    review("a.txt", "new\n", "dirty")
    assert "REJECTED" in str(agent.answer(1.5)) or "unsaved" in str(agent.answer(0.2)), "a change under unsaved text"
    w.sees("why, in the status bar", lambda s: not s["compare"] and "unsaved" in s["message"])
    say("saveDocument", filePath=path("a.txt"))
    w.holds("a.txt", "xone\ntwo\n")
    assert '"isDirty":false' in say("checkDocumentDirty", filePath=path("a.txt"))[0].replace(" ", "")
    # A file of Windows stays one.
    review("win.txt", "one\nTWO\n", "win")
    s = opened()
    assert "win.txt" in s["compare"]["title"] + s["compare"]["left"] + s["compare"]["right"] + s["title"], s["compare"]
    assert "FILE_SAVED" in agent.pressed("ctrl+Return")[0]
    w.until(lambda: (w.work / "win.txt").read_bytes() == b"one\r\nTWO\r\n", "the ends of its lines")
    gone()
    # A file that is not there yet; and one that came meanwhile.
    review("new.txt", "made\n", "new")
    opened()
    assert not (w.work / "new.txt").exists()
    assert "FILE_SAVED" in agent.pressed("ctrl+Return")[0]
    w.holds("new.txt", "made\n")
    gone()
    review("late.txt", "made\n", "late")
    opened()
    (w.work / "late.txt").write_text("mine\n")
    time.sleep(1)
    w.key("ctrl+Return")
    time.sleep(1)
    assert (w.work / "late.txt").read_text() == "mine\n", "a file that came meanwhile was written over"
    if w.state()["compare"]:
        assert "REJECTED" in agent.pressed("Escape")[0]
    gone()
    # Taken back by the one who asked.
    review("a.txt", "other\n", "back")
    first = agent.id
    opened()
    agent.ask("close_tab", tab_name="back")
    w.sees("closed by its own program", lambda s: not s["compare"])
    assert (w.work / "a.txt").read_text() == "xone\ntwo\n"
    agent.answer(1)
    # The window goes with a review open: it is answered, and the lock goes.
    review("a.txt", "last\n", "last")
    opened()
    stop_kindly(w)
    said = agent.answer(3)
    assert said and "REJECTED" in said[0], said
    assert not list((w.base / "claude/ide").glob("*.lock"))
    assert (w.work / "a.txt").read_text() == "xone\ntwo\n"


def no_link(w):
    w.settings["claudeCodeLink"] = False
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1)
    w.type("env | grep -ci 'sse_port\\|ENABLE_IDE'")
    w.key("Return")
    w.sees("nothing for the shell", lambda s: "\n0\n" in s["terminalText"])
    assert not list((w.base / "claude").glob("ide/*.lock"))


def which_part_gives_way(w):
    w.file("a.md", "# One\n\ntext\n")
    w.file("b.txt", "b\n")
    w.start()
    size = lambda x, y=860: (w.tool("windowsize", w.place(), x, y), time.sleep(0.4))
    w.open("a.md")
    w.sees("the side bar", lambda s: s["side"])
    size(760)
    w.run_command("view.togglePreview")
    w.sees("the part asked for last is shown, the side bar goes", lambda s: s["preview"] and not s["side"])
    w.key("ctrl+shift+f")
    w.sees("now the search", lambda s: s["side"] and s["sideView"] == 1 and not s["preview"])
    w.open("b.txt")
    w.open("a.md")
    w.sees("still", lambda s: s["side"] and not s["preview"] and now(s)["live"][now(s)["current"]])
    w.key("ctrl+b")
    w.sees("without a side bar there is room", lambda s: not s["side"] and s["preview"])
    w.key("ctrl+b")
    w.sees("asked for", lambda s: s["side"] and not s["preview"])
    w.run_command("view.togglePreview")
    w.sees("a hidden preview is shown, not turned off", lambda s: s["preview"] and not s["side"])
    w.key("ctrl+b")
    w.sees("a hidden side bar as well", lambda s: s["side"] and not s["preview"])
    w.run_command("view.togglePreview")
    w.key("ctrl+shift+e")
    w.sees("the files", lambda s: s["side"] and s["sideView"] == 0 and s["keys"] == "Tree")
    size(1280)
    w.sees("room for both", lambda s: s["side"] and s["preview"])
    w.run_command("view.togglePreview")
    w.sees("a preview in sight is turned off", lambda s: not s["preview"])
    # As small as it goes, and back, with a terminal: what was asked for comes back.
    w.run_command("view.togglePreview")
    w.key("ctrl+shift+t")
    w.sees("all parts", lambda s: s["side"] and s["preview"] and s["terminal"])
    size(365, 300)
    w.sees("the text alone", lambda s: not s["side"] and not s["preview"] and not s["terminal"])
    kept = json.loads((w.config / "settings.json").read_text())
    size(1280)
    w.sees("all parts again", lambda s: s["side"] and s["preview"] and s["terminal"])
    assert kept.get("explorerVisible", True), kept
    size(700)
    w.key("ctrl+b")
    w.key("ctrl+b") if w.state()["side"] else None
    w.sees("the side bar goes", lambda s: not s["side"])
    size(1280)
    w.stays("and stays away", lambda s: not s["side"])


def all_as_at_first(w):
    """Every setting back, and what stays."""
    w.settings.update(editorFontSizePx=20, themeName="Light", explorerVisible=False, wordWrap=True, terminalPlacement="right", sessionFiles=[])
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.file("a.txt", "one\n")
    w.start()
    w.open("a.txt")
    w.type("x")
    kept = lambda: json.loads((w.config / "settings.json").read_text())
    s = w.sees("the chosen look", lambda s: s["theme"] == "Light" and not s["side"])
    w.run_command("settings.reset")
    w.answer("Reset all settings", "Cancel")
    time.sleep(0.6)
    assert kept()["themeName"] == "Light" and kept()["editorFontSizePx"] == 20
    w.run_command("settings.reset")
    w.answer("Reset all settings", "Reset")
    w.sees("at once", lambda s: s["theme"] != "Light" and s["side"] and titles(s) == ["a.txt"] and now(s)["file"]["text"] == "xone\n" and "reset" in s["message"].lower())
    w.until(lambda: kept()["editorFontSizePx"] != 20 and kept()["terminalPlacement"] != "right", "the defaults to be kept")
    assert kept()["workspacePath"] == str(w.work)
    assert (w.config / "keybindings.json").exists()
    w.run_command("settings.reset")
    w.answer("Reset all settings", "Reset, Shortcuts Too")
    w.until(lambda: not (w.config / "keybindings.json").exists() and (w.config / "keybindings.json.bak").exists(), "the keys to be put aside")
    w.key("ctrl+shift+p")
    w.sees("the usual keys", lambda s: s["palette"])
    w.key("Escape")
    stop_kindly(w)
    assert not kept().get("windowBounds"), "the next start opens in the default size"


def picking_a_language_and_a_look(w):
    w.file("a.txt", "# One\n\ntext\n")
    w.start()
    w.open("a.txt")
    w.sees("text", lambda s: now(s)["file"]["language"] == "plaintext")
    w.run_command("language.select")
    w.type("markdown")
    w.key("Return")
    w.sees("another language", lambda s: now(s)["file"]["language"] == "markdown" and not s["preview"])
    w.run_command("view.togglePreview")
    w.sees("that can be shown", lambda s: s["preview"])
    w.run_command("view.togglePreview")
    first = w.state()["theme"]
    w.run_command("theme.select")
    s = w.sees("the looks, with the one in use marked", lambda s: s["palette"] and any(r["checked"] for r in s["palette"]["rows"]))
    other = next(r["text"] for r in s["palette"]["rows"] if not r["checked"])
    w.type(other)
    w.key("Return")
    w.sees("the picked one", lambda s: s["theme"] == other)
    w.run_command("theme.select")
    w.key("Down", "Down", "Escape")
    w.stays("Escape changes nothing", lambda s: s["theme"] == other and not s["palette"])
    w.run_command("edit.selectAll", "edit.transformToUppercase")
    w.text("# ONE\n\nTEXT\n")
    w.key("ctrl+z")
    w.text("# One\n\ntext\n")


def back_and_forward(w):
    w.file("a.txt", "".join(f"line {i}\n" for i in range(1, 200)))
    w.file("b.txt", "b\n")
    w.usual_keys()
    w.start()
    w.open("a.txt")
    w.key("ctrl+g")
    w.type("150")
    w.key("Return")
    w.sees("there", lambda s: now(s)["file"]["selections"][0][0] == [150, 1])
    w.open("b.txt")
    w.key("alt+Left")
    w.sees("the file before, and its place", lambda s: titles(s)[now(s)["current"]] == "a.txt" and now(s)["file"]["selections"][0][0] == [150, 1])
    w.key("alt+Left")
    w.sees("where the caret came from", lambda s: now(s)["file"]["selections"][0][0] == [1, 1])
    w.click(700, 300, 9)
    w.sees("the button of the mouse goes forward", lambda s: now(s)["file"]["selections"][0][0] == [150, 1])
    w.click(700, 300, 8)
    w.sees("and back", lambda s: now(s)["file"]["selections"][0][0] == [1, 1])
    w.key("alt+Right", "alt+Right")
    w.sees("the last one", lambda s: titles(s)[now(s)["current"]] == "b.txt")
    w.key("alt+Left")
    w.sees("a.txt again", lambda s: titles(s)[now(s)["current"]] == "a.txt")
    # The middle button closes a tab, and two clicks beside the tabs make a new one.
    w.tool("mousemove", "--window", w.place(), 340, 54, "click", 2)
    w.sees("closed", lambda s: titles(s) == ["b.txt"])
    w.tool("mousemove", "--window", w.place(), 900, 54, "click", "--repeat", 2, "--delay", 60, 1)
    w.sees("a new one", lambda s: titles(s) == ["b.txt", "Untitled"])
    w.open("a.txt")
    w.key("F1")
    s = w.sees("the guide", lambda s: "User Guide" in s["title"])
    n = len(titles(s))
    w.key("ctrl+1")
    w.open("b.txt")
    w.key("F1")
    w.sees("once", lambda s: "User Guide" in s["title"] and len(titles(s)) == n)
    w.key("ctrl+f")
    w.type("terminal")
    w.sees("it can be searched", lambda s: s["find"] and s["find"]["result"][:1].isdigit())
    w.key("Escape")
    w.type("x")
    w.stays("and not be changed", lambda s: not any(t["modified"] for t in now(s)["tabs"]))


def picks(w, *paths):
    """What the next dialog of the system answers; nothing for Cancel."""
    (w.base / "picked").write_text("\n".join(map(str, paths)))


Window.picks = picks


def names_for_files(w):
    p = w.file("a.txt", "a\n")
    w.file("other.txt", "other\n")
    w.start()
    w.type("# draft")
    w.picks()
    w.run_command("file.save")
    w.stays("no name was given", lambda s: titles(s) == ["Untitled"] and now(s)["tabs"][0]["modified"])
    w.picks(w.work / "new.md")
    w.run_command("file.save")
    w.until(lambda: (w.work / "new.md").is_file() and (w.work / "new.md").read_text() == "# draft", "the file")
    s = w.sees("its name and its language", lambda s: titles(s) == ["new.md"] and now(s)["file"]["language"] == "markdown" and not now(s)["tabs"][0]["modified"])
    assert any(r[1] == "new.md" for r in s["tree"]), s["tree"]
    w.open("a.txt")
    w.type("x")
    w.picks(w.work / "new.md")
    w.run_command("file.saveAs")
    w.answer("already open", "OK")
    assert (w.work / "new.md").read_text() == "# draft"
    w.picks(w.work / "copy.txt")
    w.run_command("file.saveAs")
    w.until(lambda: (w.work / "copy.txt").is_file(), "the copy")
    w.sees("the tab goes with it", lambda s: titles(s) == ["new.md", "copy.txt"])
    assert p.read_text() == "a\n"
    # Several with changes: Save All, then the questions of Close All one after the other.
    w.type("y")
    w.open("new.md")
    w.type("z")
    w.run_command("file.saveAll")
    w.until(lambda: (w.work / "copy.txt").read_text() == "xya\n" and "z" in (w.work / "new.md").read_text(), "both files")
    w.type("1")
    w.open("copy.txt")
    w.type("2")
    w.run_command("file.new")
    w.type("words")
    w.run_command("file.closeAll")
    w.answer("new.md", "Discard")
    w.answer("copy.txt", "Save")
    w.answer("Untitled", "Cancel")
    s = w.stays("Cancel keeps the rest", lambda s: "Untitled 2" in titles(s) and not s["dialog"])
    assert "z" in (w.work / "new.md").read_text() and "1" not in (w.work / "new.md").read_text()
    # A folder.
    d = w.base / "elsewhere"
    d.mkdir()
    (d / "there.txt").write_text("t\n")
    w.picks(d)
    w.run_command("workspace.openFolder")
    w.sees("the other folder", lambda s: any(r[1] == "there.txt" for r in s["tree"]))
    w.picks(d / "there.txt", w.work / "other.txt")
    w.run_command("file.open")
    w.sees("two files at once", lambda s: "there.txt" in titles(s) and "other.txt" in titles(s))


def a_page_on_paper(w):
    w.file("doc.md", "# Heading\n\nTi\u1ebfng Vi\u1ec7t [link](https://example.org/)\n\n" + "word\n\n" * 200)
    w.file("a.txt", "a\n")
    w.start()
    w.open("a.txt")
    w.run_command("file.exportPdf")
    w.stays("not for a text", lambda s: not s["dialog"])
    w.open("doc.md")
    w.picks(w.work / "doc.md")
    w.run_command("file.exportPdf")
    w.answer("other than the Markdown file", "OK")
    w.picks(w.work / "out")
    w.run_command("file.exportPdf")
    w.sees("how many pages", lambda s: "out.pdf" in s["message"] and "pages" in s["message"], 20)
    pdf = (w.work / "out.pdf").read_bytes()
    assert pdf.startswith(b"%PDF") and b"example.org" in pdf, pdf[:20]
    assert not [f for f in w.work.iterdir() if f.name not in ("doc.md", "a.txt", "out.pdf")]


def files_in_the_tree(w):
    d = w.work / "sub"
    d.mkdir()
    (d / "in.txt").write_text("in\n")
    w.file("a.txt", "a\n")
    w.start()
    w.open("in.txt")
    w.type("mine ")
    names = lambda s: [r[1] for r in s["tree"]]
    w.key("ctrl+shift+e")
    w.sees("the tree", lambda s: s["keys"] == "Tree" and "in.txt" in names(s))
    # The folder of an open file gets another name: the file goes with it, with its unsaved words.
    w.key("Up")
    w.sees("its folder", lambda s: [r for r in s["tree"] if r[2]][0][1] == "sub")
    w.key("F2")
    w.key("ctrl+a")
    w.type("moved")
    w.key("Return")
    w.sees("the new place", lambda s: now(s)["file"]["path"] == str(w.work / "moved/in.txt") and now(s)["file"]["text"] == "mine in\n")
    w.key("ctrl+1", "ctrl+s")
    w.until(lambda: (w.work / "moved/in.txt").read_text() == "mine in\n", "saved there")
    # Deleted with its file open and changed.
    w.type("more ")
    w.key("ctrl+shift+e")
    w.sees("the tree", lambda s: s["keys"] == "Tree")
    w.key("Delete")
    d = w.sees("a question", lambda s: s["dialog"])["dialog"]
    w.key("Escape")
    assert (w.work / "moved/in.txt").is_file()
    w.stays("the text stays", lambda s: now(s)["file"]["text"].startswith("more mine") or now(s)["file"]["text"].startswith("mine"))


def from_part_to_part(w):
    w.file("a.md", "# A\n")
    w.start()
    w.open("a.md")
    w.run_command("view.togglePreview")
    w.key("ctrl+shift+t")
    time.sleep(0.8)
    w.key("ctrl+1")
    w.sees("the text", lambda s: s["keys"] == "Editor(0)" and s["preview"] and s["terminal"])
    for part in ("Preview", "Terminal", "Tree", "Editor(0)", "Preview"):
        w.key("F6")
        w.sees(part, lambda s: s["keys"] == part)
    for part in ("Editor(0)", "Tree", "Terminal"):
        w.key("shift+F6")
        w.sees(part, lambda s: s["keys"] == part)
    w.key("ctrl+shift+f")
    time.sleep(0.3)
    w.key("F6")
    w.sees("from the search to the text", lambda s: s["keys"] == "Editor(0)")
    w.key("shift+F6")
    w.type("abc")
    w.sees("and back into its field", lambda s: s["search"]["text"] == "abc")
    # A list that is given up leaves the keys where they were.
    w.key("ctrl+shift+e")
    w.sees("the tree", lambda s: s["keys"] == "Tree")
    w.key("ctrl+shift+p")
    w.sees("the commands", lambda s: s["palette"])
    w.key("Escape")
    w.sees("the tree again", lambda s: s["keys"] == "Tree" and not s["palette"])
    w.key("ctrl+b")
    w.sees("the text when it goes", lambda s: s["keys"] == "Editor(0)" and not s["side"])
    w.type("x")
    w.text("x# A\n")


def a_preview_beside(w):
    w.file("a.md", "".join(f"## Part {i}\n\nwords of {i}\n\n" for i in range(60)))
    w.file("c.py", "x\n")
    w.start()
    w.open("a.md")
    w.sees("it is offered", lambda s: now(s)["badge"])
    w.run_command("view.togglePreview")
    s = w.sees("beside the text", lambda s: s["preview"] and "a.md" in s["previewTitle"])
    w.open("c.py")
    w.sees("none for code", lambda s: not s["preview"])
    w.run_command("view.togglePreview")
    w.stays("nor on demand", lambda s: not s["preview"])
    w.open("a.md")
    w.sees("back", lambda s: s["preview"])
    w.key("ctrl+2")
    w.sees("it has the keys", lambda s: s["keys"] == "Preview")
    w.key("ctrl+plus")
    w.until(lambda: json.loads((w.config / "settings.json").read_text())["previewZoom"] > 1, "the zoom of the preview")
    assert json.loads((w.config / "settings.json").read_text())["editorFontSizePx"] == 14
    w.key("ctrl+0")
    w.key("F6")
    w.sees("on to the next part", lambda s: s["keys"] != "Preview")
    w.run_command("view.focusPreview")
    w.key("shift+F6")
    w.sees("and back", lambda s: s["keys"] == "Editor(0)")
    w.tool("windowsize", w.place(), 600, 700)
    w.sees("no room for it", lambda s: not s["preview"])
    w.tool("windowsize", w.place(), 1280, 860)
    w.sees("room again", lambda s: s["preview"])


def agents_in_the_terminal(w):
    """`cat` under the names of two agents: it keeps what is put at its prompt."""
    b = w.base / "bin"
    b.mkdir()
    for name in ("claude", "codex"):
        shutil.copy("/bin/cat", b / name)
    d = w.work / "src"
    d.mkdir()
    (d / "notes.txt").write_text("one\ntwo\nthree\nfour\n")
    w.start()
    w.open("notes.txt")
    w.key("ctrl+shift+t")
    time.sleep(1)
    w.key("ctrl+1")
    w.run_command("terminal.addToAgent")
    w.sees("none runs", lambda s: "No coding agent" in s["message"])
    w.key("ctrl+3")
    w.type(f"{b}/claude > got.txt")
    w.key("Return")
    time.sleep(1.6)
    w.key("F6")
    w.stays("an agent keeps the keys", lambda s: s["keys"] == "Terminal")
    w.key("ctrl+1")
    w.sees("but this one leads out", lambda s: s["keys"] == "Editor(0)")
    w.key("ctrl+g")
    w.type("2")
    w.key("Return")
    w.key("shift+Down", "shift+Down")
    w.run_command("terminal.addToAgent")
    w.sees("the lines that are chosen, at the prompt", lambda s: "@notes.txt#L2-3" in s["terminalText"] and s["keys"] == "Terminal")
    w.key("Return")
    w.key("ctrl+1")
    w.key("Left")
    w.run_command("terminal.addToAgent")
    w.sees("the file", lambda s: s["terminalText"].rstrip().endswith("@notes.txt"))
    w.key("Return")
    # Words that are not on the disk go as they are.
    w.key("ctrl+1", "ctrl+Home")
    w.type("new ")
    w.key("ctrl+Home", "shift+End")
    w.run_command("terminal.addToAgent")
    w.sees("a quote", lambda s: "new one" in s["terminalText"])
    w.key("Return", "ctrl+d")
    w.sees("it ended", lambda s: s["terminalText"].rstrip().endswith("#"))
    # What runs is looked at every two seconds, as in 1.1.1.
    time.sleep(2.6)
    w.key("ctrl+3", "F6")
    w.sees("the keys are the window's again", lambda s: s["keys"] != "Terminal")
    w.key("ctrl+1")
    w.key("ctrl+z", "Left")
    w.run_command("terminal.insertFileReference")
    w.sees("a path at the prompt, nothing is run", lambda s: s["terminalText"].rstrip().endswith("src/notes.txt"))
    w.key("ctrl+u", "ctrl+1")
    w.key("ctrl+g")
    w.type("3")
    w.key("Return")
    w.run_command("terminal.addNote")
    d = w.sees("what the note is about", lambda s: s["dialog"] and "line 3" in s["dialog"]["title"])
    w.key("Return")
    w.sees("an empty one is no note", lambda s: s["dialog"] and "line 3" in s["dialog"]["title"])
    w.type("look here")
    w.key("Return")
    w.sees("the note, not sent", lambda s: "src/notes.txt" in s["terminalText"] and s["terminalText"].rstrip().endswith("look here"))


def files_that_a_command_writes(w):
    w.file("old.md", "# Old\n")
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.2)
    w.type("ls old.md")
    w.key("Return")
    w.stays("it was there before", lambda s: not s["terminalOffer"], 1.5)
    w.type("echo '# New' > new.md; echo wrote new.md")
    w.key("Return")
    s = w.sees("the new one is offered", lambda s: "new.md" in s["terminalOffer"], 8)


def shells_and_their_tabs(w):
    (w.config / "profiles.json").write_text(json.dumps({"profiles": [{"name": "Mine", "commandLine": "/bin/bash", "arguments": ["--norc"], "startDirectory": str(w.base), "environment": {"WHO": "me"}}, {"name": "Broken"}]}))
    w.settings["terminalDefaultProfile"] = "Mine"
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.2)
    w.type("echo $WHO in $PWD")
    w.key("Return")
    w.sees("its folder and its environment", lambda s: f"me in {w.base}\n" in s["terminalText"])
    w.type("exit 3")
    w.key("Return")
    w.sees("how it ended, and what starts it again", lambda s: "3" in s["terminalText"] and "Enter" in s["terminalText"] + s["terminalNotice"])
    w.type("x")
    w.stays("no other key does", lambda s: "Enter" in s["terminalText"] + s["terminalNotice"])
    w.key("Return")
    time.sleep(1)
    w.type("echo again")
    w.key("Return")
    w.sees("again", lambda s: "\nagain" in s["terminalText"])
    w.type("sleep 50")
    w.key("Return")
    time.sleep(0.4)
    w.key("ctrl+c")
    w.type("echo after")
    w.key("Return")
    w.sees("Ctrl+C ends the command", lambda s: "\nafter" in s["terminalText"])


def shown_terminal(w):
    """Opens one, and gives where a cell of it is in the window and how to write to it as a program does."""
    w.key("ctrl+shift+t")
    w.sees("a prompt", lambda s: s["terminalText"] and s["terminalText"].rstrip()[-1:] in "$#")
    time.sleep(0.3)
    w.type("PS1='$ '; clear")
    w.key("Return")
    w.sees("a short one", lambda s: s["terminalText"].strip() == "$")

    def at(row, column):
        look = w.state()["terminalLook"]
        (width, height), (x, y, cw, ch) = look["size"], look["cells"]
        return round(1280 - width + x + column * cw), round(860 - 24 - height + y + row * ch)

    def find(text, more=0):
        """The cell of a text, the last one of it on the screen."""
        rows = w.state()["terminalText"].split("\n")
        row = max(i for i, r in enumerate(rows) if text in r)
        return at(row, rows[row].rindex(text) + more)

    def enter(line):
        w.type(line)
        w.key("Return")
        time.sleep(0.25)

    return at, find, enter


def a_preview_that_goes(w):
    w.file("a.md", "# One\n\ntext\n")
    w.start()
    w.open("a.md")
    w.run_command("view.togglePreview")
    w.sees("the preview", lambda s: s["preview"])
    w.key("ctrl+2")
    w.sees("it has the keys", lambda s: s["keys"] == "Preview")
    w.run_command("view.toggleReading")
    w.sees("the text that is read has them then", lambda s: not s["preview"] and s["keys"] == "Editor(0)" and now(s)["reads"])
    w.run_command("view.toggleReading")
    w.sees("written again", lambda s: not now(s)["reads"])
    w.run_command("view.togglePreview") if not w.state()["preview"] else None
    w.key("ctrl+2", "ctrl+f")
    w.type("one")
    w.sees("a search in the preview", lambda s: s["find"] and s["find"]["group"] == 2)
    w.run_command("view.togglePreview")
    w.sees("goes with it", lambda s: not s["preview"] and not s["find"] and s["keys"] == "Editor(0)")
    w.type("x")
    w.sees("and the text takes what is typed", lambda s: "x" in now(s)["file"]["text"])
    w.key("ctrl+z")


def marks_on_the_tabs(w):
    w.usual_keys()
    w.start()
    at, find, enter = shown_terminal(w)
    names = lambda s: [t["title"] for t in s["terminalTabs"]]
    w.key("ctrl+shift+grave")
    w.sees("two", lambda s: len(names(s)) == 2)
    time.sleep(0.8)
    say = lambda later, what: enter(f"(sleep {later}; printf '{what}') &")
    say(1, "\\a")
    w.key("ctrl+Prior")
    w.sees("a dot for a bell out of sight", lambda s: names(s)[1].startswith("● "))
    assert not names(w.state())[0].startswith("●")
    w.key("ctrl+Next")
    w.sees("gone when it is looked at", lambda s: not names(s)[1].startswith("●"))
    enter("printf '\\a'")
    w.stays("no dot for a bell in sight", lambda s: not names(s)[1].startswith("●"))
    enter("printf '\\033]9;4;1;42\\a'")
    w.sees("the progress", lambda s: names(s)[1].endswith(" 42%") and s["taskbar"] == [1, 42])
    w.key("ctrl+Prior")
    enter("printf '\\033]9;4;1;80\\a'")
    w.sees("the furthest one", lambda s: s["taskbar"] == [1, 80])
    enter("printf '\\033]9;4;2;10\\a'")
    w.sees("an error wins", lambda s: s["taskbar"] == [2, 10])
    enter("printf '\\033]9;4;9;5\\a\\033]9;4;x\\a'")
    w.stays("what makes no sense changes nothing", lambda s: s["taskbar"] == [2, 10])
    enter("printf '\\033]9;4;3\\a'")
    w.sees("one that says no number comes last", lambda s: names(s)[0].endswith(" …") and s["taskbar"] == [1, 42])
    w.key("ctrl+Next")
    enter("printf '\\033]9;4;1;250\\a'")
    w.sees("not over 100", lambda s: s["taskbar"] == [1, 100])
    enter("printf '\\033]9;4;0\\a'")
    w.sees("the other one is left", lambda s: s["taskbar"][0] == 3)
    w.key("ctrl+Prior")
    enter("printf '\\033]9;4;0\\a'")
    w.sees("none", lambda s: s["taskbar"] == [0, 0] and not any("%" in n or n.endswith(" …") for n in names(s)))


def links_in_the_terminal(w):
    w.file("a.txt", "".join(f"line {i}\n" for i in range(1, 9)))
    (w.work / "src").mkdir()
    (w.work / "src/only.txt").write_text("1\n2\n3\n")
    bin = w.base / "bin"
    bin.mkdir()
    (bin / "xdg-open").write_text(f'#!/bin/sh\necho "$1" >> {w.base}/opened\n')
    (bin / "xdg-open").chmod(0o755)
    path = os.environ["PATH"]
    os.environ["PATH"] = f"{bin}:{path}"
    w.usual_keys()
    try:
        w.start()
    finally:
        os.environ["PATH"] = path
    at, find, enter = shown_terminal(w)

    def press(text, ctrl=True):
        x, y = find(text, 2)
        w.tool("mousemove", "--window", w.place(), x, y)
        if ctrl:
            w.tool("keydown", "ctrl", "mousemove", "--window", w.place(), x + 1, y)
        link = w.state()["terminalLook"]["link"]
        w.tool("click", 1)
        if ctrl:
            w.tool("keyup", "ctrl")
        return link

    carets = lambda s: now(s)["file"] and now(s)["file"]["selections"]
    enter("echo a.txt:3:5 'a.txt(2,1)' none.txt:1 src/only.txt:2")
    press("a.txt:3:5", False)
    w.stays("a click alone opens nothing", lambda s: not titles(s))
    press("a.txt:3:5")
    w.sees("the line and the column", lambda s: titles(s) == ["a.txt"] and carets(s) == [[[3, 5], [3, 5]]])
    press("a.txt(2,1)")
    w.sees("as compilers of Windows write it", lambda s: carets(s) == [[[2, 1], [2, 1]]])
    assert not press("none.txt:1")
    w.stays("no file, no link", lambda s: titles(s) == ["a.txt"])
    press("src/only.txt:2")
    w.sees("below the folder", lambda s: len(titles(s)) == 2 and carets(s) == [[[2, 1], [2, 1]]])
    w.key("ctrl+w", "ctrl+3")
    enter("clear; echo only.txt:3")
    press("only.txt:3")
    w.stays("not in the folder of the shell", lambda s: titles(s) == ["a.txt"])
    w.key("ctrl+3")
    enter("cd src; printf '\\033]9;9;%s\\a' \"$PWD\"; clear; echo only.txt:3")
    press("only.txt:3")
    w.sees("but where the shell went", lambda s: titles(s) == ["a.txt", "only.txt"] and carets(s) == [[[3, 1], [3, 1]]])
    w.key("ctrl+3")
    columns = w.state()["terminalLook"]["grid"][0]
    enter(f"cd ..; printf '\\033]9;9;%s\\a' \"$PWD\"; clear; printf '%{columns - 4}s%s\\n' '' a.txt:4")
    x, y = at(1, 1)
    w.tool("mousemove", "--window", w.place(), x, y, "keydown", "ctrl", "mousemove", "--window", w.place(), x + 1, y, "click", 1, "keyup", "ctrl")
    w.sees("a name that goes on in the next row", lambda s: carets(s) == [[[4, 1], [4, 1]]] and titles(s)[now(s)["current"]] == "a.txt")
    w.key("ctrl+3")
    enter("clear; echo 'see https://example.org/a?b=1, or file:///etc/passwd'")
    press("https://")
    d = w.answer("Open External Link", "Cancel")
    assert "https://example.org/a?b=1" in d["text"] and "b=1," not in d["text"], d
    press("https://")
    w.answer("Open External Link", "Open")
    w.until(lambda: (w.base / "opened").is_file() and (w.base / "opened").read_text() == "https://example.org/a?b=1\n", "the address handed on")
    press("file:///")
    w.stays("no other kind", lambda s: not s["dialog"] and "passwd" not in titles(s))
    assert (w.base / "opened").read_text().count("\n") == 1


def copying_in_the_terminal(w):
    w.usual_keys()
    w.start()
    at, find, enter = shown_terminal(w)
    clip = lambda text: subprocess.run(["xclip", "-selection", "clipboard"], input=text, env={**os.environ, "DISPLAY": SCREEN}, text=True, check=True)
    right = lambda text: w.tool("mousemove", "--window", w.place(), *find(text, 1), "click", 3)
    double = lambda text: w.tool("mousemove", "--window", w.place(), *find(text, 1), "click", "--repeat", 2, "--delay", 60, 1)
    enter("clear; echo marker other")
    clip("before")
    double("marker")
    w.sees("the word", lambda s: s["terminalLook"]["selection"] == "marker")
    right("marker")
    w.until(lambda: w.clipboard() == "marker", "the copied word")
    w.sees("nothing is selected then, and nothing pasted", lambda s: not s["terminalLook"]["selection"] and s["terminalText"].rstrip().endswith("$"))
    right("other")
    w.sees("pasted", lambda s: s["terminalText"].rstrip().endswith("$ marker"))
    w.key("ctrl+u")
    double("other")
    w.key("ctrl+c")
    w.until(lambda: w.clipboard() == "other", "Ctrl+C copies what is selected")
    w.stays("and stops nothing", lambda s: "^C" not in s["terminalText"])
    clip("kept")
    w.key("ctrl+u")
    w.click(*at(0, 60))
    w.key("ctrl+shift+c")
    time.sleep(0.2)
    assert w.clipboard() == "kept"
    w.type("echo ")
    w.key("ctrl+shift+v")
    w.sees("pasted once", lambda s: s["terminalText"].rstrip().endswith("$ echo kept"))
    assert not w.state()["preview"]
    w.key("ctrl+u")
    clip("x" * (1 << 20) + "y")
    w.key("ctrl+v")
    w.sees("why nothing comes", lambda s: "1 MiB" in s["terminalNotice"])
    assert w.state()["terminalText"].rstrip().endswith("$")
    clip("secret")
    enter("clear; read -rs -t 1 -d x answer < <(printf ''); printf '\\033]52;c;?\\a'; read -rs -t 1 -n 8 answer; echo \"[$answer]\"")
    w.sees("a program cannot read the clipboard", lambda s: "\n[]" in s["terminalText"] or s["terminalText"].startswith("[]"))
    enter("clear; printf '\\033]52;c;%s\\a' $(printf 'from a program 20 ok' | base64)")
    w.until(lambda: w.clipboard() == "from a program 20 ok", "what a program copies")
    w.sees("and it is said", lambda s: "20" in s["terminalNotice"] + s["message"])


def from_command_to_command(w):
    w.usual_keys()
    w.start()
    at, find, enter = shown_terminal(w)
    # As a shell marks its prompts.
    enter("PS1='\\[\\033]133;A\\a\\]> '; clear")
    for n in range(4):
        enter(f"echo part{n}; seq 60")
    top = lambda s: s["terminalLook"]["top"]
    w.choose("Previous Terminal Command")
    s = w.sees("the prompt above", lambda s: top(s) == "> echo part3; seq 60")
    assert s["terminalLook"]["scroll"][1] > 0
    w.choose("Previous Terminal Command")
    w.sees("one more", lambda s: top(s) == "> echo part2; seq 60")
    # Another size in between: a narrower terminal, and back.
    w.tool("windowsize", w.place(), 700, 860)
    time.sleep(0.5)
    w.tool("windowsize", w.place(), 1280, 700)
    time.sleep(0.5)
    w.choose("Next Terminal Command")
    w.choose("Next Terminal Command")
    w.choose("Next Terminal Command")
    w.sees("the end", lambda s: s["terminalLook"]["scroll"][1] == 0)
    w.choose("Previous Terminal Command")
    w.sees("the prompt above, still", lambda s: top(s) == "> echo part3; seq 60")
    w.type("x")
    w.sees("typing goes to the end", lambda s: s["terminalLook"]["scroll"][1] == 0)


def stop_and_the_most_tabs(w):
    w.usual_keys()
    w.start()
    at, find, enter = shown_terminal(w)
    names = lambda s: [t["title"] for t in s["terminalTabs"]]
    enter("sleep 66")
    w.click(1117, 571)
    if w.state()["dialog"]:
        w.key("Return")
    w.sees("a stopped shell says so", lambda s: "[process stopped]" in s["terminalText"] and not s["terminalLook"]["running"])
    w.until(lambda: subprocess.run(["pgrep", "-f", "^sleep 66$"], capture_output=True).returncode == 1, "its command to end")
    w.click(1143, 571)
    w.sees("it runs again", lambda s: s["terminalLook"]["running"])
    time.sleep(0.6)
    enter("echo again")
    w.sees("and takes what is typed", lambda s: "\nagain" in s["terminalText"])
    w.click(1169, 571)
    w.sees("only the prompt", lambda s: "again" not in s["terminalText"] and s["terminalText"].strip()[-1:] in "$#" and "\n" not in s["terminalText"].strip())
    for n in range(9):
        w.key("ctrl+shift+grave")
        time.sleep(0.2)
    w.sees("ten", lambda s: len(names(s)) == 10 and s["terminalLook"]["full"])
    w.choose("Duplicate Terminal Tab")
    w.sees("no more than ten", lambda s: len(names(s)) == 10 and "10" in s["message"])
    time.sleep(0.6)
    w.choose("Close Other Terminal Tabs")
    w.sees("only this one, with no question", lambda s: len(names(s)) == 1 and not s["dialog"])
    w.key("ctrl+shift+w")
    w.sees("the panel goes with the last one", lambda s: not s["terminal"] and not names(s))


def looking_in_the_terminal(w):
    w.usual_keys()
    w.start()
    at, find, enter = shown_terminal(w)
    enter("clear; printf 'alpha beta\\nBETA gamma\\nbeta\\ngame beta\\n'")
    w.key("ctrl+f")
    w.sees("the field", lambda s: s["find"] and s["find"]["group"] == 3)
    w.type("beta")
    result = lambda s: s["find"]["result"]
    # The typed command holds it three times more.
    first = w.sees("counted while typing", lambda s: result(s))
    count = lambda s: int(result(s).split()[-1])
    all = count(first)
    w.key("alt+c")
    w.sees("with its case", lambda s: count(s) < all)
    w.key("alt+c")
    w.sees("without", lambda s: count(s) == all)
    before = result(w.state())
    w.key("Return")
    w.sees("the next one", lambda s: result(s) != before and count(s) == all)
    w.key("shift+Return")
    w.sees("and back", lambda s: result(s) == before)
    w.key("ctrl+a")
    w.type("gam")
    w.sees("a part of a word", lambda s: result(s)[0].isdigit())
    w.key("alt+w")
    w.sees("no whole word", lambda s: not result(s)[0].isdigit())
    w.key("alt+w", "alt+r", "ctrl+a")
    w.type("b(")
    w.sees("no expression", lambda s: s["find"]["error"])
    w.key("BackSpace")
    w.type(".ta")
    w.sees("one", lambda s: not s["find"]["error"] and count(s) == all)
    w.key("alt+r", "Escape")
    w.sees("closed, and the shell has the keys", lambda s: not s["find"] and s["keys"] == "Terminal")
    enter("printf '\\033[?1049h'")
    w.key("ctrl+f")
    w.stays("a full-screen program keeps Ctrl+F", lambda s: not s["find"])
    w.key("F6")
    w.stays("and F6", lambda s: s["keys"] == "Terminal")
    w.key("ctrl+1")
    w.sees("but not what leaves the terminal", lambda s: s["keys"] != "Terminal")
    w.key("ctrl+3")
    enter("")
    enter("printf '\\033[?1049l'")
    w.key("F6")
    w.sees("the window has it again", lambda s: s["keys"] != "Terminal")


Window.paste = lambda w, text: (subprocess.run(["xclip", "-selection", "clipboard"], input=text, env={**os.environ, "DISPLAY": SCREEN}, text=True, check=True), w.key("ctrl+v"))


TESTS = [start_page, two_groups, document_only, document_only_with_nothing_open, reading, run_and_selection, comparing, writing_tools, encodings, the_terminal_and_its_place, the_terminal_goes_along, letters_of_the_terminal, finding_in_files, the_disk_and_what_is_open, what_comes_back,
         tabs_and_their_names, lists_to_pick_from, keys_of_the_file, the_settings_window, bookmarks_and_folds, writing_markdown, names_of_terminals,
         showing_and_measuring, other_windows_wait, claude_code_and_its_limits,
         names_for_files, a_page_on_paper, files_in_the_tree, a_preview_beside, from_part_to_part,
         agents_in_the_terminal, files_that_a_command_writes, shells_and_their_tabs,
         all_as_at_first, picking_a_language_and_a_look, back_and_forward, which_part_gives_way, what_an_agent_asks, no_link, a_preview_that_goes, marks_on_the_tabs, links_in_the_terminal, copying_in_the_terminal, from_command_to_command, stop_and_the_most_tabs, looking_in_the_terminal]


def main():
    wanted = sys.argv[1:]
    tests = [t for t in TESTS if not wanted or t.__name__ in wanted]
    screen = subprocess.Popen(["Xvfb", SCREEN, "-screen", "0", "1280x860x24", "-nolisten", "tcp", "-noreset"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    failed = 0
    try:
        for t in tests:
            base = Path(tempfile.mkdtemp(prefix="euklid-behaviour-"))
            w = Window(base)
            began = time.time()
            try:
                t(w)
                assert not (w.config / "crash.log").exists(), (w.config / "crash.log").read_text()
                print(f"ok      {t.__name__} ({time.time() - began:.1f} s)", flush=True)
            except AssertionError as e:
                failed += 1
                line = next(f"line {tb.tb_lineno}" for tb in frames(e.__traceback__) if tb.tb_frame.f_code is t.__code__)
                print(f"FAILED  {t.__name__}, {line}: {e}", flush=True)
                if shutil.which("scrot"):
                    subprocess.run(["scrot", "-o", f"{base}.png"], env={**os.environ, "DISPLAY": SCREEN})
                    print(f"        {base}.png")
            finally:
                w.stop()
                shutil.rmtree(base, ignore_errors=True)
    finally:
        screen.terminate()
        screen.wait()
    print(f"{len(tests) - failed} of {len(tests)} passed")
    sys.exit(failed > 0)


def frames(tb):
    while tb:
        yield tb
        tb = tb.tb_next


if __name__ == "__main__":
    main()
