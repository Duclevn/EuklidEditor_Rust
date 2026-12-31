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
        raise AssertionError(f"{what}\n        " + json.dumps(short(s), ensure_ascii=False)[:1800])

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
        print("       ", name, s["compare"] or s["dialog"] or s["message"])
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


Window.paste = lambda w, text: (subprocess.run(["xclip", "-selection", "clipboard"], input=text, env={**os.environ, "DISPLAY": SCREEN}, text=True, check=True), w.key("ctrl+v"))


TESTS = [start_page, two_groups, document_only, document_only_with_nothing_open, reading, run_and_selection, comparing, writing_tools, encodings]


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
