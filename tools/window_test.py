#!/usr/bin/env python3
"""Drives the real window under Xvfb with keys and the mouse, and looks at what comes of it: files, tabs kept, the clipboard.

    cargo build --workspace && python3 tools/window_test.py [name of a test ...]

Needs Xvfb, xdotool and xclip. Everything happens in a folder of its own that is thrown away; pictures of what failed stay
beside it when `scrot` is there."""
import base64, json, os, shutil, socket, struct, subprocess, sys, tempfile, time
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
BINARY = Path(os.environ.get("EUKLID_BINARY", REPO / "target/debug/euklid-editor"))
SCREEN = os.environ.get("EUKLID_TEST_DISPLAY", ":93")
WAIT = 6.0


class Window:
    """One run of the program in a folder of its own."""

    def __init__(self, base: Path, **settings):
        self.base, self.config, self.work = base, base / "config", base / "work"
        self.config.mkdir(exist_ok=True)
        self.work.mkdir(exist_ok=True)
        self.settings = {"version": 3, "themeName": "Dark", "readMode": False, "workspacePath": str(self.work), **settings}
        (self.config / "settings.json").write_text(json.dumps(self.settings))
        self.run = None

    def start(self, *arguments):
        self.log = open(self.base / "log.txt", "w+")
        env = {**os.environ, "DISPLAY": SCREEN, "EUKLID_CONFIG": str(self.config), "EUKLID_LOG": "frames", "CLAUDE_CONFIG_DIR": str(self.base / "claude"), "LC_ALL": "C.UTF-8", "XMODIFIERS": "", "SHELL": "/bin/bash"}
        self.run = subprocess.Popen([BINARY, *map(str, arguments)], env=env, cwd=self.work, stdout=self.log, stderr=self.log)
        self.until(lambda: " frame " in self.said(), "the first frame")
        time.sleep(0.4)
        # There is no window manager to give it the keyboard.
        self.tool("windowfocus", self.place())
        self.click(640, 400)

    def said(self):
        return (self.base / "log.txt").read_text(errors="replace")

    def until(self, true, what):
        end = time.time() + WAIT
        while time.time() < end:
            assert self.run.poll() in (None, 0), f"the program ended with {self.run.returncode}:\n{self.said()[-800:]}"
            if true():
                return
            time.sleep(0.04)
        raise AssertionError(f"waited in vain for {what}")

    def tool(self, *a):
        subprocess.run(["xdotool", *map(str, a)], env={**os.environ, "DISPLAY": SCREEN, "LC_ALL": "C.UTF-8"}, check=True)
        time.sleep(0.12)

    def place(self):
        out = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "Euklid Editor"], env={**os.environ, "DISPLAY": SCREEN}, capture_output=True, text=True).stdout.split()
        return out[-1]

    def place_of(self, process):
        """The visible window of a process."""
        ask = lambda *a: subprocess.run(["xdotool", *a], env={**os.environ, "DISPLAY": SCREEN}, capture_output=True, text=True).stdout.split()
        return [w for w in ask("search", "--onlyvisible", "--name", "Euklid Editor") if ask("getwindowpid", w) == [str(process)]]

    def key(self, *k):
        self.tool("key", "--delay", 30, *k)

    def type(self, text):
        # xdotool gives letters that the keyboard lacks a key for a moment each.
        self.tool("type", "--delay", 12 if text.isascii() else 120, text)

    def click(self, x, y, button=1):
        self.tool("mousemove", "--window", self.place(), x, y, "click", button)

    def clipboard(self):
        return subprocess.run(["timeout", "2", "xclip", "-selection", "clipboard", "-t", "UTF8_STRING", "-o"], env={**os.environ, "DISPLAY": SCREEN}, capture_output=True, text=True).stdout

    def first_ink(self):
        """Where the first dark spot of the preview is."""
        picture = f"{self.base}/ink.ppm"
        subprocess.run(["import", "-window", "root", "-crop", "900x600+286+74", "+repage", "-depth", "8", picture], env={**os.environ, "DISPLAY": SCREEN}, check=True)
        data = Path(picture).read_bytes()
        pixels = data[-900 * 600 * 3:]
        for y in range(600):
            row = pixels[y * 2700:(y + 1) * 2700]
            for x in range(900):
                if row[x * 3] < 110 and row[x * 3 + 1] < 110:
                    return 74 + y, 286 + x
        return 0, 0

    def open(self, name):
        self.key("ctrl+p")
        time.sleep(0.3)
        self.type(name)
        self.key("Return")
        time.sleep(0.2)

    def file(self, name, text=None):
        p = self.work / name
        if text is not None:
            p.write_text(text)
        return p

    def holds(self, name, text):
        p = self.work / name
        self.until(lambda: p.is_file() and p.read_text() == text, f"{name} to hold {text!r}, not {p.read_text() if p.is_file() else None!r}")

    def ends(self):
        self.until(lambda: self.run.poll() is not None, "the program to end")
        assert self.run.returncode == 0

    def stop(self):
        if self.run and self.run.poll() is None:
            self.run.kill()
            self.run.wait()


def typing_and_saving(w):
    w.file("a.txt", "một\nhai\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+End")
    w.type("ba")
    w.key("ctrl+s")
    w.holds("a.txt", "một\nhai\nba")
    w.key("ctrl+z", "ctrl+s")
    w.holds("a.txt", "một\nhai\n")


def keys_on_the_start_page(w):
    w.start()
    w.key("ctrl+n")
    w.type("chưa lưu")
    w.key("ctrl+a", "ctrl+c")
    w.until(lambda: w.clipboard() == "chưa lưu", "the copied text")


def the_keys_stay_with_a_caret_out_of_sight(w):
    # Slint takes the keys from a part that is clipped away, and the field of the keys goes where the caret is.
    long = "".join(f"{i}\n" for i in range(400))
    w.file("a.txt", long)
    w.start()
    w.open("a.txt")
    w.click(700, 300)
    w.tool("click", "--repeat", 30, "--delay", 10, 5)
    w.type("x")
    w.key("ctrl+s")
    w.until(lambda: "x" in w.file("a.txt").read_text(), "the letter typed after the text was scrolled away")
    w.key("ctrl+a", "ctrl+c")
    w.until(lambda: w.clipboard() == w.file("a.txt").read_text(), "the whole text copied")
    w.type("neu")
    w.key("ctrl+s")
    w.holds("a.txt", "neu")
    # The caret of a terminal goes out of sight when what came before is read.
    w.key("ctrl+shift+t")
    time.sleep(1.2)
    w.type("seq 500")
    w.key("Return")
    time.sleep(0.6)
    w.tool("mousemove", "--window", w.place(), 700, 740, "click", "--repeat", 20, "--delay", 10, 4)
    time.sleep(0.3)
    w.type("echo da > out.txt")
    w.key("Return")
    w.holds("out.txt", "da\n")


def shortcuts_work_while_a_part_is_out_of_sight(w):
    w.file("a.txt", "x\n")
    w.start()
    w.open("a.txt")
    # The Explorer has the keys, and finds no room in a narrow window.
    w.key("ctrl+shift+e")
    time.sleep(0.3)
    w.tool("windowsize", w.place(), 548, 670)
    time.sleep(0.5)
    w.key("ctrl+shift+p")
    w.until(lambda: "nobody has the keys" in w.said(), "the part with the keys to be out of sight")
    w.type("new file")
    w.until(lambda: '"w" in Field(Palette)' in w.said(), "the commands")
    w.key("Escape")
    w.tool("windowsize", w.place(), 1200, 800)
    time.sleep(0.5)
    w.key("ctrl+1")
    w.type("y")
    w.key("ctrl+s")
    w.holds("a.txt", "yx\n")


def document_only_shows_the_group_in_use(w):
    w.file("a.txt", "first\n")
    w.file("b.txt", "second\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+backslash")
    w.open("b.txt")
    w.key("ctrl+alt+v")
    time.sleep(0.4)
    w.key("ctrl+a", "ctrl+c")
    w.until(lambda: w.clipboard() == "second\n", "the text of the group in use")


def unsaved_work_comes_back(w):
    w.file("a.txt", "x\n")
    w.start()
    w.open("a.txt")
    w.type("mới ")
    w.click(1257, 18)
    w.ends()
    assert w.file("a.txt").read_text() == "x\n"
    w.start()
    w.key("ctrl+s")
    w.holds("a.txt", "mới x\n")


def every_way_to_close(w):
    # Alt+F4 is the window manager's here.
    for close in (lambda: w.click(1257, 18), lambda: (w.key("alt+f"), w.key("Up", "Return"))):
        w.start()
        close()
        w.ends()


def replacing(w):
    w.file("a.txt", "foo Foo FOO food\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+h")
    w.type("foo")
    w.key("alt+w", "Tab")
    w.type("bar")
    w.key("ctrl+alt+Return", "Escape", "ctrl+s")
    w.holds("a.txt", "bar bar bar food\n")


class Agent:
    """What Claude Code does over the link: it finds the lock file and asks through a WebSocket."""

    def __init__(self, w):
        self.window, folder = w, w.base / "claude" / "ide"
        w.until(lambda: any(folder.glob("*.lock")), "the lock file")
        lock = next(folder.glob("*.lock"))
        token = json.loads(lock.read_text())["authToken"]
        self.s = socket.create_connection(("127.0.0.1", int(lock.stem)), 5)
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall(f"GET / HTTP/1.1\r\nHost: 127.0.0.1:{lock.stem}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: mcp\r\nx-claude-code-ide-authorization: {token}\r\n\r\n".encode())
        head = b""
        while b"\r\n\r\n" not in head:
            head += self.s.recv(1)
        assert b" 101 " in head, head
        self.id = 0

    def ask(self, tool, **arguments):
        self.id += 1
        data = json.dumps({"jsonrpc": "2.0", "id": self.id, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}).encode()
        size = bytes([0x80 | len(data)]) if len(data) < 126 else b"\xfe" + struct.pack(">H", len(data)) if len(data) < 65536 else b"\xff" + struct.pack(">Q", len(data))
        self.s.sendall(b"\x81" + size + bytes(4) + data)

    def close(self):
        self.s.close()

    def pressed(self, key, before=None):
        """The answer to a key. One pressed right after the change came up does nothing, and a busy computer shows it late."""
        for _ in range(4):
            if before:
                before()
            time.sleep(1)
            self.window.key(key)
            if (said := self.answer(1.5)) is not None:
                return said
        return [None]

    def answer(self, seconds=5.0):
        """The texts of the next answer, or None when there is none in that time."""
        self.s.settimeout(seconds)
        def take(n):
            got = b""
            while len(got) < n:
                more = self.s.recv(n - len(got))
                assert more, "the link was closed"
                got += more
            return got
        while True:
            try:
                kind, size = take(2)
            except TimeoutError:
                return None
            if size == 126:
                size = struct.unpack(">H", take(2))[0]
            text = take(size)
            message = json.loads(text) if kind == 0x81 else {}
            if message.get("id") == self.id:
                return [c["text"] for c in message["result"]["content"]]


# "Review Claude Code's change" in the status bar.
REVIEW_WAITS = (900, 846)


def a_change_is_reviewed(w):
    """A change of Claude Code is answered by nothing but an answer, and never lost over a look elsewhere."""
    w.file("a.txt", "one\r\ntwo\r\n")
    w.file("b.txt", "other\n")
    w.start()
    w.open("b.txt")
    w.key("ctrl+grave")
    time.sleep(1)
    agent = Agent(w)
    path = str(w.work / "a.txt")
    change = dict(old_file_path=path, new_file_path=path, tab_name="t")
    # Keys that were meant for the terminal.
    agent.ask("openDiff", new_file_contents="one\nTWO\n", **change)
    time.sleep(0.15)
    w.key("Escape", "ctrl+Return")
    assert agent.answer(0.8) is None, "a key pressed at once answers nothing"
    # A look at another file, and back by the status bar.
    w.open("b.txt")
    assert agent.answer(0.5) is None, "to look elsewhere is no answer"
    assert (said := agent.pressed("ctrl+Return", lambda: w.click(*REVIEW_WAITS))) == ["FILE_SAVED", "one\nTWO\n"], said
    # Claude Code writes it now; for a program that does not, the editor does it a while later, with the ends of its lines.
    assert w.file("a.txt").read_bytes() == b"one\r\ntwo\r\n", "nobody writes under Claude Code's hands"
    w.until(lambda: w.file("a.txt").read_bytes() == b"one\r\nTWO\r\n", "the change in the file")
    agent.ask("openDiff", new_file_contents="one\nTWO\nthree\n", **change)
    assert (said := agent.pressed("ctrl+Return")) == ["FILE_SAVED", "one\nTWO\nthree\n"], said
    w.file("a.txt").write_bytes(b"one\r\nTWO\r\nthree\r\n# and what a hook added\r\n")
    time.sleep(3.6)
    assert w.file("a.txt").read_bytes().endswith(b"added\r\n"), "what Claude Code wrote stays"
    w.file("a.txt").write_bytes(b"one\r\nTWO\r\n")
    time.sleep(1.2)
    agent.ask("openDiff", new_file_contents="no\n", **change)
    assert (said := agent.pressed("Escape"))[0] == "DIFF_REJECTED", said
    assert w.file("a.txt").read_bytes() == b"one\r\nTWO\r\n"
    # Unsaved words are not written over.
    w.open("a.txt")
    w.key("ctrl+Home")
    w.type("mine ")
    agent.ask("openDiff", new_file_contents="no\n", **change)
    assert agent.answer()[0] == "DIFF_REJECTED"


def replacing_in_a_part(w):
    """Replace All in the chosen lines stays there when the text above changes, and ends with the tab."""
    five = "".join(f"foo {n}\n" for n in range(1, 6))
    w.file("a.txt", five)
    w.file("b.txt", five)
    w.start()
    w.open("a.txt")
    w.key("ctrl+Home", "Down", "shift+Down", "shift+Down", "ctrl+h", "alt+l")
    w.type("foo")
    # Two lines more above it, typed with the bar open.
    w.key("Down", "ctrl+Home")
    w.type("foo 0\nfoo 0\n")
    w.key("ctrl+h", "Tab")
    w.type("bar")
    w.key("ctrl+alt+Return")
    time.sleep(0.3)
    w.key("ctrl+s")
    after = "foo 0\nfoo 0\nfoo 1\nbar 2\nbar 3\nfoo 4\nfoo 5\n"
    w.holds("a.txt", after)
    # Another tab: the whole text again.
    w.open("b.txt")
    w.key("ctrl+h", "Tab", "ctrl+alt+Return", "Escape")
    time.sleep(0.3)
    w.key("ctrl+s")
    w.holds("b.txt", five.replace("foo", "bar"))
    # One after the other, from the caret on.
    w.open("a.txt")
    w.key("ctrl+End", "ctrl+h")
    w.type("bar")
    w.key("Tab", "ctrl+a")
    w.type("x")
    w.key("Return", "Return", "Escape", "ctrl+s")
    w.holds("a.txt", after.replace("bar", "x"))


def the_tree_takes_the_keys(w):
    w.file("a.txt", "text\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+shift+f", "ctrl+shift+e", "F2")
    time.sleep(0.2)
    w.key("ctrl+a")
    w.type("b.txt")
    w.key("Return")
    w.holds("b.txt", "text\n")
    assert not w.file("a.txt").exists()


def the_disk_changes(w):
    p = w.file("a.txt", "một\nhai\nba\n")
    w.start()
    w.open("a.txt")
    w.key("ctrl+End")
    p.write_text("một\n2\nba\n")
    time.sleep(1.2)
    w.type("bốn")
    w.key("ctrl+s")
    w.holds("a.txt", "một\n2\nba\nbốn")


def a_folder_that_comes_back(w):
    """As a change of branch does it: the folder goes, comes back, and its files change once more later."""
    d = w.work / "sub"
    d.mkdir()
    (d / "a.txt").write_text("one\n")
    w.start()
    w.open("a.txt")
    time.sleep(0.3)
    shutil.rmtree(d)
    d.mkdir()
    (d / "a.txt").write_text("two\n")
    time.sleep(1.5)
    assert text_of(w) == "two\n"
    (d / "a.txt").write_text("three\n")
    time.sleep(1.5)
    assert text_of(w) == "three\n"
    # Gone for longer than a moment.
    shutil.rmtree(d)
    time.sleep(1.5)
    d.mkdir()
    (d / "a.txt").write_text("four\n")
    time.sleep(1.5)
    assert text_of(w) == "four\n"


def a_folder_elsewhere_that_comes_back(w):
    """No other folder that is shown tells of this one: the file is looked for as long as it is missed."""
    d = w.base / "elsewhere"
    d.mkdir()
    (d / "a.txt").write_text("one\n")
    w.start(d / "a.txt")
    time.sleep(0.5)
    shutil.rmtree(d)
    time.sleep(2)
    d.mkdir()
    (d / "a.txt").write_text("two\n")
    time.sleep(4.5)
    assert text_of(w) == "two\n"
    (d / "a.txt").write_text("three\n")
    time.sleep(1.5)
    assert text_of(w) == "three\n"


def more_tabs_than_fit(w):
    names = [f"tài-liệu-số-{i}.txt" for i in range(14)]
    for n in names:
        w.file(n, n)
    w.start()
    for n in names:
        w.open(n)
    assert text_of(w) == names[13]
    # The buttons at the right bring the tabs that are not seen. At the end they are off, and pressing on makes no new file.
    for _ in range(12):
        w.click(1143, 53)
    w.click(330, 53)
    assert text_of(w) == names[0]
    # The button beside the "+" lists them all.
    w.click(1226, 53)
    time.sleep(0.3)
    w.type("số-7")
    w.key("Return")
    time.sleep(0.2)
    assert text_of(w) == names[7]


def many_tabs_and_all_the_menus(w):
    # The window comes up in its last size: nothing tells it that it was resized.
    files = [w.file(f"the weekly report number {i} of the group.txt", f"một {i}") for i in range(12)]
    w.start(*files)
    geometry = subprocess.run(["xdotool", "getwindowgeometry", "--shell", w.place()], env={**os.environ, "DISPLAY": SCREEN}, capture_output=True, text=True).stdout
    wide = int(geometry.split("WIDTH=")[1].split()[0])
    assert text_of(w) == "một 11"
    # The tab in front is the last one, and its cross stands before the buttons of the strip.
    w.click(wide - 162, 54)
    time.sleep(0.4)
    assert text_of(w) == "một 10"
    # Tools has a title of its own: URL Encode.
    w.key("ctrl+a")
    w.click(258, 18)
    time.sleep(0.2)
    w.key("Up", "Up", "Return")
    time.sleep(0.3)
    assert text_of(w) == "m%E1%BB%99t%2010", text_of(w)


def a_narrow_window(w):
    w.file("a.txt", "một")
    w.start()
    w.open("a.txt")
    w.tool("windowsize", w.place(), 380, 480)
    time.sleep(0.5)
    # Run, Tools and Help stand behind "…": Tools, URL Encode.
    w.key("ctrl+a")
    w.click(206, 18)
    time.sleep(0.2)
    w.key("Down", "Down", "Right", "Up", "Up", "Return")
    time.sleep(0.3)
    assert text_of(w) == "m%E1%BB%99t"


def a_terminal_gets_a_name(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.5)
    def rename(name, *k):
        w.key("ctrl+shift+p")
        time.sleep(0.3)
        w.type("Rename Terminal Tab")
        w.key("Return")
        time.sleep(0.3)
        w.type(name)
        w.key(*k)
        time.sleep(0.3)
    # The keys go to the shell again when the name is done, also when it is given up.
    rename("bản dựng", "Return")
    w.type("echo a > one.txt")
    w.key("Return")
    rename("khác", "Escape")
    w.type("echo b > two.txt")
    w.key("Return")
    time.sleep(0.5)
    assert (w.work / "one.txt").exists() and (w.work / "two.txt").exists(), w.said()


def the_terminal(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.2)
    w.type("echo $((6*7)) > out.txt; pwd >> out.txt")
    w.key("Return")
    w.holds("out.txt", f"42\n{w.work}\n")
    w.type("exit")
    w.key("Return")


def runs(command):
    """Whether a command line runs, and is no zombie."""
    for p in Path("/proc").glob("[0-9]*"):
        try:
            if (p / "cmdline").read_bytes().replace(b"\0", b" ").decode().strip() == command:
                return True
        except OSError:
            pass
    return False


def a_running_command_is_asked_about(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.0)
    w.type("sleep 9001 & nohup sleep 9002 & sleep 9003")
    w.key("Return")
    w.until(lambda: runs("sleep 9003"), "the command to start")
    # Enter takes the answer that ends nothing.
    w.click(1257, 18)
    time.sleep(0.3)
    w.key("Return")
    time.sleep(0.3)
    assert w.run.poll() is None and runs("sleep 9003"), "Enter closed the window"
    # The same for the tab.
    w.click(640, 700)
    w.key("ctrl+shift+w")
    time.sleep(0.3)
    w.key("Escape")
    time.sleep(0.2)
    assert runs("sleep 9003"), "the tab was closed"
    w.click(1257, 18)
    time.sleep(0.3)
    w.key("shift+Tab", "Return")
    w.ends()
    left = [n for n in (9001, 9002, 9003) if runs(f"sleep {n}")]
    assert not left, f"left running: {left}"


def a_shell_starts_again(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.0)
    w.type("cd /; X=1; exit 3")
    w.key("Return")
    time.sleep(0.6)
    # Only Enter does it, and in the folder it was started in.
    w.type("no")
    w.key("Return")
    time.sleep(0.8)
    w.type('echo "[$X] $PWD" > out.txt')
    w.key("Return")
    w.holds("out.txt", f"[] {w.work}\n")


def pasting_into_a_plain_shell(w):
    # `sh` marks no pasted text: every line would run at once.
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.0)
    w.type("exec sh")
    w.key("Return")
    time.sleep(0.4)
    copy = lambda text: subprocess.run(["xclip", "-selection", "clipboard"], input=text, env={**os.environ, "DISPLAY": SCREEN}, text=True, check=True)
    copy("echo một >> out.txt\necho hai >> out.txt\n")
    w.key("ctrl+v")
    time.sleep(0.3)
    w.key("Return")
    time.sleep(0.4)
    assert not w.file("out.txt").exists(), "Enter pasted the lines"
    w.key("ctrl+v")
    time.sleep(0.3)
    w.key("shift+Tab", "Return")
    w.holds("out.txt", "một\nhai\n")
    # One line waits at the prompt, whatever ends it.
    copy("echo ba >> out.txt \n\n")
    w.key("ctrl+v")
    time.sleep(0.4)
    w.holds("out.txt", "một\nhai\n")
    w.key("Return")
    w.holds("out.txt", "một\nhai\nba\n")


def terminal_tabs(w):
    w.start()
    w.key("ctrl+shift+t")
    time.sleep(1.0)
    for n in range(12):
        w.key("ctrl+shift+grave")
        time.sleep(0.15)
    time.sleep(0.8)
    shells = lambda: int(subprocess.run(["pgrep", "-cP", str(w.run.pid), "bash"], capture_output=True, text=True).stdout)
    assert shells() == 10, f"{shells()} shells"
    for n in range(9):
        w.key("ctrl+shift+w")
        time.sleep(0.15)
    w.until(lambda: shells() == 1, "one shell to be left")
    w.type("echo last > out.txt")
    w.key("Return")
    w.holds("out.txt", "last\n")


def text_of(w):
    """What the editor holds, by way of the clipboard."""
    w.key("ctrl+a", "ctrl+c")
    time.sleep(0.2)
    return w.clipboard()


def a_conflict_is_asked_about(w):
    p = w.file("a.txt", "one\n")
    w.start()
    w.open("a.txt")
    w.type("mine ")
    p.write_text("theirs\n")
    time.sleep(1.2)
    # Escape: nothing is written and nothing is lost.
    w.key("ctrl+s")
    time.sleep(0.4)
    w.key("Escape")
    time.sleep(0.2)
    assert p.read_text() == "theirs\n"
    assert text_of(w) == "mine one\n"
    # Save As… is what Enter would do, so that no version is lost by one key; Overwrite stands two before it.
    w.key("ctrl+s")
    time.sleep(0.4)
    w.key("Left", "Left", "Return")
    w.holds("a.txt", "mine one\n")
    # Revert takes the text of the file.
    w.key("ctrl+Home")
    w.type("more ")
    p.write_text("theirs again\n")
    time.sleep(1.2)
    w.key("ctrl+s")
    time.sleep(0.4)
    w.key("Left", "Return")
    time.sleep(0.4)
    assert p.read_text() == "theirs again\n"
    assert text_of(w) == "theirs again\n"


def a_file_that_is_gone(w):
    p = w.file("a.txt", "one\n")
    w.start()
    w.open("a.txt")
    time.sleep(0.3)
    p.unlink()
    time.sleep(1.5)
    w.key("ctrl+s")
    time.sleep(0.4)
    w.key("Left", "Return")
    w.holds("a.txt", "one\n")


def bytes_that_are_no_text(w):
    p = w.work / "old.txt"
    p.write_bytes(b"caf\xe9 \xff\r\nb\r\n")
    w.start()
    w.open("old.txt")
    w.type("x")
    w.key("ctrl+s")
    time.sleep(0.4)
    assert p.read_bytes() == b"caf\xe9 \xff\r\nb\r\n", "it asks before raw bytes are written"
    # Enter alone is Cancel.
    w.key("Return")
    time.sleep(0.4)
    assert p.read_bytes() == b"caf\xe9 \xff\r\nb\r\n", "Enter alone writes no raw bytes"
    w.key("ctrl+s")
    time.sleep(0.4)
    w.key("Left", "Return")
    w.until(lambda: p.read_bytes() == b"xcaf\xe9 \xff\r\nb\r\n", "the same bytes and one more")


def a_crash_loses_nothing(w):
    w.file("a.txt", "saved\n")
    w.start()
    w.open("a.txt")
    w.type("chưa lưu ")
    w.key("ctrl+n")
    w.type("untitled text")
    time.sleep(3)
    w.run.kill()
    w.run.wait()
    assert w.file("a.txt").read_text() == "saved\n"
    w.start()
    assert text_of(w) == "untitled text"
    w.key("ctrl+shift+Tab")
    time.sleep(0.3)
    assert text_of(w) == "chưa lưu saved\n"


def two_texts_of_one_name(w):
    """Two outputs of one Terminal, and one text shown in both groups."""
    import hashlib
    kept = w.config / "Session"
    kept.mkdir()
    tabs = []
    for text, group in (("first", 0), ("second", 0), ("second", 1)):
        name = hashlib.sha256(text.encode()).hexdigest()[:32]
        (kept / f"{name}.txt").write_text(text)
        tabs.append({"untitledName": "bash output", "backupId": name, "group": group, "current": text == "second"})
    (kept / "session.json").write_text(json.dumps({"tabs": tabs}))
    w.start()
    w.click(1257, 18)
    w.ends()
    after = json.loads((kept / "session.json").read_text())["tabs"]
    texts = [(kept / f"{t['backupId']}.txt").read_text() for t in after]
    assert texts == ["first", "second", "second"], texts


def replacing_in_files(w):
    w.file("a.txt", "foo Foo FOO food\n")
    b = w.work / "sub" / "b.txt"
    b.parent.mkdir()
    b.write_bytes("\ufefffoo một\r\nfoo\r\n".encode())
    w.start()
    w.open("a.txt")
    w.key("ctrl+shift+h")
    time.sleep(0.4)
    w.type("foo")
    time.sleep(1)
    w.click(200, 114)
    w.type("bar")
    w.key("ctrl+alt+Return")
    time.sleep(0.5)
    # Enter is Cancel: files that are not open cannot be undone.
    w.key("Return")
    time.sleep(0.4)
    assert b.read_bytes().count(b"foo") == 2
    w.click(200, 114)
    w.key("ctrl+alt+Return")
    time.sleep(0.5)
    w.key("Left", "Return")
    w.until(lambda: b.read_bytes() == "\ufeffbar một\r\nbar\r\n".encode(), "the file that is not open")
    assert w.file("a.txt").read_text() == "foo Foo FOO food\n", "an open file stays unsaved"
    w.click(800, 400)
    assert text_of(w) == "bar bar bar bard\n"
    w.key("ctrl+z")
    assert text_of(w) == "foo Foo FOO food\n", "one step takes it back"


def previews_of_every_kind(w):
    """Nothing falls over; what they look like is for the eye."""
    w.file("a.md", "# Tiêu đề\n\n- [x] a\n\n```mermaid\nflowchart LR\n A --> B\n```\n\n$x^2$\n")
    w.file("b.yaml", "a: [1, 2]\nb: {c: d}\n")
    w.file("c.csv", "a,b\n1,2\n")
    w.file("d.svg", '<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><rect width="9" height="9"/></svg>')
    w.file("e.puml", "@startuml\nA -> B\n@enduml\n")
    w.file("f.html", "<h1>x</h1><script>alert(1)</script>")
    w.file("g.json", '{"openapi": "3.0.0", "info": {"title": "t", "version": "1"}, "paths": {}}')
    w.file("h.pdf", "%PDF-1.4 damaged")
    w.start()
    for name in "a.md b.yaml c.csv d.svg e.puml f.html g.json h.pdf".split():
        w.open(name)
        w.key("ctrl+shift+b")
        time.sleep(0.5)
    assert not (w.config / "crash.log").exists(), (w.config / "crash.log").read_text()


def a_broken_drawing_shows_its_text(w):
    p = w.file("d.svg", '<svg xmlns="http://www.w3.org/2000/svg"><g>chưa đóng</svg>')
    w.settings["readMode"] = True
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start()
    w.open("d.svg")
    time.sleep(0.8)
    w.click(700, 500)
    w.key("ctrl+a", "ctrl+c")
    w.until(lambda: "<g>chưa đóng" in w.clipboard(), "the text of the drawing")
    # Once it is whole it is drawn: nothing is left to copy as text.
    p.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="900" height="700"><rect width="900" height="700"/></svg>')
    w.until(lambda: w.first_ink() != (0, 0) and w.first_ink()[0] < 140, "the drawing")


def tables_and_trees(w):
    """A table is chosen by keys and the mouse and copied; a tree is filtered and its text copied."""
    w.file("a.csv", "Mã;Tên;Giá\n1;\"Bàn, gỗ\";1200000\n2;Ghế;350000\n")
    yaml = "name: Đơn\nservers:\n  - {host: a, port: 1}\n  - {host: b, port: 22}\n"
    w.file("b.yaml", yaml)
    w.settings["readMode"] = True
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start(w.work / "a.csv")
    w.click(320, 150)
    w.key("Right", "shift+Right", "shift+Down", "ctrl+c")
    assert w.clipboard() == "Bàn, gỗ\t1200000\nGhế\t350000", w.clipboard()
    w.key("ctrl+a", "ctrl+c")
    assert w.clipboard().splitlines() == ["1\tBàn, gỗ\t1200000", "2\tGhế\t350000"], w.clipboard()
    w.open("b.yaml")
    time.sleep(0.3)
    # Into the filter, and out of it into the tree.
    w.click(700, 92)
    w.type("22")
    w.click(1000, 700)
    w.key("ctrl+a", "ctrl+c")
    assert "      port: 22\n" in w.clipboard() and "{  2 props  { host, port } }" in w.clipboard(), w.clipboard()
    w.click(1235, 92)
    assert w.clipboard() == yaml, w.clipboard()
    assert w.file("b.yaml").read_text() == yaml and not (w.config / "crash.log").exists()


def a_page_with_its_styles(w):
    """An HTML page: its text is chosen and copied, a link goes to its place, one to elsewhere goes nowhere, and an edit is seen."""
    page = """<!DOCTYPE html><style>body{margin:0;font:20px/30px Arial}p,h2{margin:0;height:30px}i::before{content:"dấu"}</style>
<p><a href="#b">Tới phần hai</a></p><p><a href="https://example.invalid/">Ra ngoài</a></p><script>document.body.innerHTML = "chạy"</script>
<div style="height:3000px"></div><h2 id="b">Phần cuối <i></i></h2><div style="height:3000px"></div>"""
    w.file("a.html", page)
    w.settings["readMode"] = True
    (w.config / "settings.json").write_text(json.dumps(w.settings))
    w.start(w.work / "a.html")
    time.sleep(0.5)
    w.click(700, 400)
    w.key("ctrl+a", "ctrl+c")
    assert w.clipboard().split() == "Tới phần hai Ra ngoài Phần cuối dấu".split(), w.clipboard()
    w.click(700, 400)
    top, left = w.first_ink()
    w.click(left + 20, top + 38)
    time.sleep(0.3)
    assert w.first_ink() == (top, left), "a link to elsewhere did something"
    w.click(left + 20, top + 8)
    time.sleep(0.3)
    top, left = w.first_ink()
    w.click(left + 10, top + 8)
    w.click(left + 10, top + 8)
    w.key("ctrl+c")
    assert w.clipboard() == "Phần", w.clipboard()
    (w.work / "a.html").write_text(page.replace("Tới phần hai", "Đi tiếp"))
    time.sleep(1.5)
    w.key("ctrl+a", "ctrl+c")
    assert w.clipboard().startswith("Đi tiếp"), w.clipboard()
    # Lengths beyond counting, and elements in elements without end.
    w.file("b.html", "<style>td{padding:9e999px}</style><table><tr><td>x y</table>" + "<div>" * 9000 + "đáy")
    w.open("b.html")
    time.sleep(3)
    w.open("a.html")
    w.click(700, 400)
    w.key("ctrl+a", "ctrl+c")
    assert w.clipboard().startswith("Đi tiếp"), w.clipboard()

def the_preview_goes_along(w):
    """Beside the text, the preview shows the part that the text shows, however that was reached."""
    w.file("long.md", "".join(f"## Section {i}\n\nWords of it.\n\n" + ("Dark block\n\n" * 6 if i % 2 else "") for i in range(80)))
    w.start()
    w.open("long.md")
    w.key("ctrl+shift+b")
    time.sleep(1)

    def preview():
        out = subprocess.run(["import", "-window", "root", "-crop", "300x600+900+120", "-depth", "8", "rgb:-"], env={**os.environ, "DISPLAY": SCREEN}, capture_output=True).stdout
        return out

    last = preview()
    for keys in (["ctrl+End"], ["Prior", "Prior"], ["ctrl+Home"], ["Next", "Next", "Next"]):
        w.click(500, 500)
        w.key(*keys)
        w.until(lambda: preview() != last, f"the preview to move after {keys}")
        time.sleep(0.4)
        last = preview()


def another_start(w):
    """Files of a later start go to the window that is open; one that is closing or hangs loses none of them."""
    w.file("a.txt", "một\nhai\nba\n")
    w.file("b.txt", "khác\n")
    environment = {**os.environ, "DISPLAY": SCREEN, "EUKLID_CONFIG": str(w.config), "EUKLID_LOG": "frames", "LC_ALL": "C.UTF-8", "SHELL": "/bin/bash"}

    def second(*a):
        return subprocess.Popen([BINARY, *a], env=environment, cwd=w.work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    w.start()
    assert second("a.txt:2:3").wait(5) == 0
    time.sleep(0.4)
    w.type("X")
    w.key("ctrl+s")
    w.holds("a.txt", "một\nhaXi\nba\n")
    waits = second("--wait", "b.txt")
    time.sleep(1)
    assert waits.poll() is None, "it returned while its tab was open"
    w.key("ctrl+w")
    assert waits.wait(5) == 0
    # A program in the terminal that takes its time to end keeps the old window's program alive for a moment.
    w.key("ctrl+grave")
    time.sleep(1.2)
    w.type("trap '' HUP TERM; exec 3>slow; sleep 1000 &")
    w.key("Return")
    time.sleep(0.5)
    w.click(1257, 18)
    late = second("b.txt")
    try:
        w.ends()
        end = time.time() + 12
        while time.time() < end and not w.place_of(late.pid):
            assert late.poll() is None, f"the later start ended with {late.returncode} and nothing shows its file"
            time.sleep(0.1)
        assert w.place_of(late.pid), "no window for the later start"
        time.sleep(0.6)
        # The window hangs: the file is shown in a window of its own.
        os.kill(late.pid, 19)
        began = time.time()
        third = second("a.txt")
        try:
            while time.time() < began + 25 and not w.place_of(third.pid):
                assert third.poll() is None, f"it ended with {third.returncode}"
                time.sleep(0.2)
            assert w.place_of(third.pid), "no window beside the one that hangs"
        finally:
            third.kill()
    finally:
        late.kill()


TESTS = [f for f in list(globals().values()) if callable(f) and getattr(f, "__module__", "") == "__main__" and f.__name__ not in ("Window", "text_of", "runs")]


def main():
    wanted = sys.argv[1:]
    tests = [t for t in TESTS if t.__name__ != "main" and (not wanted or t.__name__ in wanted)]
    screen = subprocess.Popen(["Xvfb", SCREEN, "-screen", "0", "1280x860x24", "-nolisten", "tcp", "-noreset"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.8)
    failed = 0
    try:
        for t in tests:
            base = Path(tempfile.mkdtemp(prefix="euklid-window-"))
            w = Window(base, windowBounds=[0, 0, 1280, 860])
            began = time.time()
            try:
                t(w)
                assert not (w.config / "crash.log").exists(), (w.config / "crash.log").read_text()
                print(f"ok      {t.__name__} ({time.time() - began:.1f} s)", flush=True)
            except AssertionError as e:
                failed += 1
                print(f"FAILED  {t.__name__}: {e}", flush=True)
                if shutil.which("scrot"):
                    picture = f"{base}.png"
                    subprocess.run(["scrot", "-o", picture], env={**os.environ, "DISPLAY": SCREEN})
                    print(f"        {picture}")
            finally:
                w.stop()
                shutil.rmtree(base, ignore_errors=True)
    finally:
        screen.terminate()
        screen.wait()
    print(f"{len(tests) - failed} of {len(tests)} passed")
    sys.exit(failed > 0)


if __name__ == "__main__":
    main()
