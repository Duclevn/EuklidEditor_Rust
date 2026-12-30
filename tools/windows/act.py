#!/usr/bin/env python3
"""What the port does to files and to other programs on a real Windows: every way a window can end with unsaved work, files that
are locked or may not be written, programs left behind by the terminal, letters as Vietnamese input programs send them.

    python act.py PORT.exe FOLDER_OF_1.1.1 REPORT_FOLDER [name of a test ...]

The same steps are given to 1.1.1 where they make sense, and what it does is written down beside it; only the port can fail."""
import ctypes, os, shutil, stat, subprocess, sys, time, traceback
from ctypes import wintypes as w
from pathlib import Path

import look
from look import OUT, Program, click, key, text, u, k32

WORK = look.WORK
WANTED = sys.argv[4:]
CHARS = "Tiếng Việt: ấ ộ ữ Đ"
u.SendMessageW.argtypes = u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
k32.CreateFileW.restype = w.HANDLE
k32.CreateFileW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p, w.DWORD, w.DWORD, w.HANDLE]
k32.CloseHandle.argtypes = [w.HANDLE]


def say(*a):
    print(*a, flush=True)
    with open(OUT / "acts.txt", "a", encoding="utf-8") as f:
        print(*a, file=f)


def until(true, seconds=6):
    end = time.time() + seconds
    while time.time() < end:
        if true():
            return True
        time.sleep(0.05)
    return False


def expect(true, what):
    if not true:
        raise AssertionError(what)


def file(name, content):
    p = WORK / name
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(content if isinstance(content, bytes) else content.encode())
    return p


def held(p):
    """The text of the tab in front, by way of the clipboard."""
    subprocess.run(["cmd", "/c", "echo off | clip"], capture_output=True)
    click(700, 700)
    key("ctrl+a", "ctrl+c", wait=0.3)
    out = subprocess.run(["powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"], capture_output=True).stdout
    p.front()
    return out.decode("utf-8", "replace").removesuffix("\r\n")


def programs():
    out = subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | % { \"$($_.ProcessId)|$($_.ParentProcessId)|$($_.Name)|$($_.CommandLine)\" }"], capture_output=True, text=True, errors="replace").stdout
    return {int(a[0]): (int(a[1]), a[2], a[3]) for a in (l.split("|", 3) for l in out.splitlines()) if len(a) == 4 and a[0].isdigit()}


def below(pid):
    all_ = programs()
    ids = {pid}
    while True:
        more = {i for i, v in all_.items() if v[0] in ids} | ids
        if more == ids:
            return {i: all_[i][1] for i in ids if i in all_ and i != pid}
        ids = more


def gone(p, seconds=10):
    try:
        p.run.wait(seconds)
        return True
    except subprocess.TimeoutExpired:
        return False


def dialogs(p):
    """Titles and texts of windows of the program beside the main one (1.1.1 asks in windows of their own)."""
    found = []
    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        pid = w.DWORD()
        u.GetWindowThreadProcessId(h, ctypes.byref(pid))
        if pid.value == p.run.pid and u.IsWindowVisible(h) and h != p.hwnd:
            b = ctypes.create_unicode_buffer(200)
            u.GetWindowTextW(h, b, 200)
            if b.value:
                found.append(b.value)
        return True
    u.EnumWindows(each, 0)
    return found


TESTS = {}


def test(both=True):
    def keep(f):
        TESTS[f.__name__] = (f, both)
        return f
    return keep


# ---- The ways a window ends with unsaved work ----

def ends_with_unsaved(p, end, name):
    f = file("unsaved.txt", "một\r\nhai\r\n")
    p.start(f, settings={})
    key("ctrl+end")
    text(CHARS)
    end(p)
    expect(gone(p), "it did not end")
    expect(f.read_bytes() == "một\r\nhai\r\n".encode(), f"the file was written: {f.read_bytes()!r}")
    p.start(clean=False)
    got = held(p)
    expect(got == "một\r\nhai\r\n" + CHARS, f"it came back as {got!r}")


@test()
def the_x_of_the_window(p):
    ends_with_unsaved(p, lambda p: click(1257, 18), "x")


@test()
def alt_f4(p):
    ends_with_unsaved(p, lambda p: key("alt+f4"), "alt+f4")


@test()
def ended_politely(p):
    """As the Task Manager's "End task" and other programs do it."""
    ends_with_unsaved(p, lambda p: subprocess.run(["taskkill", "/PID", str(p.run.pid)], capture_output=True), "taskkill")


@test()
def windows_shuts_down(p):
    def end(p):
        # At once after the last letter: no timer has had its time.
        text("!", wait=0)
        t = time.time()
        may = u.SendMessageW(p.hwnd, 0x11, 0, 0)
        u.SendMessageW(p.hwnd, 0x16, 1, 0)
        say(p.name, f"asked by Windows: {may}, in {(time.time() - t) * 1000:.0f} ms")
        p.run.kill()
    f = file("unsaved.txt", "một\r\nhai\r\n")
    p.start(f, settings={})
    key("ctrl+end")
    time.sleep(3)
    text(CHARS[:-1], wait=0)
    end(p)
    expect(gone(p), "it did not end")
    p.start(clean=False)
    got = held(p)
    expect(got == "một\r\nhai\r\n" + CHARS[:-1] + "!", f"it came back as {got!r}")


@test()
def killed(p):
    def end(p):
        time.sleep(3.5)
        p.run.kill()
    ends_with_unsaved(p, end, "kill")


# ---- Files that say no ----

@test()
def a_locked_file(p):
    f = file("locked.txt", "a\r\nb\r\n")
    p.start(f, settings={})
    key("ctrl+end")
    text("mới")
    h = k32.CreateFileW(str(f), 0x80000000, 0, None, 3, 0, None)
    expect(h not in (None, w.HANDLE(-1).value), "the lock could not be had")
    key("ctrl+s", wait=1.5)
    p.shot("locked", still=True)
    say(p.name, "asks:", dialogs(p))
    k32.CloseHandle(h)
    expect(f.read_bytes() == b"a\r\nb\r\n", "the locked file changed")
    key("esc", wait=0.6)
    p.front()
    got = held(p)
    expect(got == "a\r\nb\r\nmới", f"the text is now {got!r}")
    key("ctrl+s", wait=1)
    expect(until(lambda: f.read_bytes() == "a\r\nb\r\nmới".encode()), f"not saved once the lock was gone: {f.read_bytes()!r}")
    left = [x.name for x in WORK.iterdir() if "locked" in x.name and x != f]
    expect(not left, f"left behind: {left}")


@test()
def a_read_only_file(p):
    f = file("readonly.txt", "a\r\n")
    os.chmod(f, stat.S_IREAD)
    try:
        p.start(f, settings={})
        key("ctrl+end")
        text("x")
        key("ctrl+s", wait=1.5)
        p.shot("read-only", still=True)
        say(p.name, "asks:", dialogs(p), "file:", f.read_bytes(), "still read-only:", not os.access(f, os.W_OK))
        expect(f.read_bytes() == b"a\r\n", "a file marked read-only was written without a question")
        key("esc", wait=0.6)
        p.front()
        got = held(p)
        expect(got in ("a\r\nx", "a\r\n"), f"the text is now {got!r}")
    finally:
        os.chmod(f, stat.S_IWRITE | stat.S_IREAD)


@test()
def a_file_without_rights(p):
    d = WORK / "denied"
    f = file("denied/a.txt", "a\r\n")
    me = os.environ["USERNAME"]
    subprocess.run(["icacls", str(d), "/deny", f"{me}:(OI)(CI)(WD,AD,WEA,WA,DE,DC)"], capture_output=True)
    try:
        p.start(f, settings={})
        key("ctrl+end")
        text("x")
        key("ctrl+s", wait=1.5)
        p.shot("no-right", still=True)
        say(p.name, "asks:", dialogs(p))
        expect(f.read_bytes() == b"a\r\n", "written against the rights of the file")
        key("esc", wait=0.6)
        p.front()
        got = held(p)
        expect(got == "a\r\nx", f"the text is now {got!r}")
        expect([x.name for x in d.iterdir()] == ["a.txt"], f"left behind: {list(d.iterdir())}")
    finally:
        subprocess.run(["icacls", str(d), "/remove:d", me], capture_output=True)


@test()
def what_a_file_carries_stays(p):
    """Its second stream, its hidden mark, its time of birth and its rights are the same after a save."""
    # Hidden by the round before, a file cannot be written over.
    subprocess.run(["attrib", "-h", str(WORK / "carries.txt")], capture_output=True)
    f = file("carries.txt", "a\r\n")
    with open(str(f) + ":note", "w") as s:
        s.write("beside")
    subprocess.run(["icacls", str(f), "/grant", "Guests:(R)"], capture_output=True)
    subprocess.run(["attrib", "+h", str(f)], capture_output=True)
    rights = lambda: subprocess.run(["icacls", str(f)], capture_output=True, text=True).stdout
    before, born = rights(), f.stat().st_ctime
    p.start(f, settings={})
    key("ctrl+end")
    text("x")
    key("ctrl+s", wait=1)
    until(lambda: f.read_bytes() == b"a\r\nx")
    hidden = bool(f.stat().st_file_attributes & 2)
    try:
        beside = open(str(f) + ":note").read()
    except OSError as e:
        beside = str(e)
    say(p.name, f"written: {f.read_bytes()!r}, hidden: {hidden}, stream: {beside!r}, same rights: {rights() == before}, same birth: {abs(f.stat().st_ctime - born) < 0.01}")
    expect(f.read_bytes() == b"a\r\nx" and hidden and beside == "beside" and rights() == before, "something of the file was lost")


@test()
def a_link_stays_a_link(p):
    target, link = file("far/target.txt", "a\r\n"), WORK / "link.txt"
    if link.is_symlink():
        link.unlink()
    os.symlink(target, link)
    p.start(link, settings={})
    key("ctrl+end")
    text("x")
    key("ctrl+s", wait=1)
    until(lambda: target.read_bytes() == b"a\r\nx", 3)
    say(p.name, f"link still one: {link.is_symlink()}, target: {target.read_bytes()!r}")
    expect(link.is_symlink() and target.read_bytes() == b"a\r\nx", "the link was replaced or the target not written")


# ---- The terminal ----

@test()
def nothing_is_left_of_the_terminal(p):
    p.start(settings=look.DARK_BLUE)
    key("ctrl+shift+t", wait=5)
    text("start-process -nonewwindow ping '-t','127.0.0.1'; ping -t 127.0.0.1")
    key("enter", wait=3)
    mine = below(p.run.pid)
    say(p.name, "runs:", sorted(mine.values()))
    expect(sum("ping" in n.lower() for n in mine.values()) >= 1, "the command did not start")
    click(1257, 18)
    time.sleep(1.5)
    p.shot("running-command", still=True)
    say(p.name, "asks:", dialogs(p), "ended without a question:", p.run.poll() is not None)
    expect(p.run.poll() is None, "it closed without a question")
    if p.port:
        key("shift+tab", "enter")
    else:
        key("tab", "enter")
    if not gone(p, 8):
        say(p.name, "still there; the other answer")
        key("left", "enter")
    expect(gone(p, 8), "it did not end")
    time.sleep(1)
    left = [n for i, n in mine.items() if i in programs() and programs()[i][1] == n]
    expect(not left, f"left behind: {left}")


@test()
def nothing_is_left_after_a_kill(p):
    p.start(settings=look.DARK_BLUE)
    key("ctrl+shift+t", wait=5)
    text("ping -t 127.0.0.1")
    key("enter", wait=2)
    mine = below(p.run.pid)
    p.run.kill()
    time.sleep(3)
    now = programs()
    left = [n for i, n in mine.items() if i in now and now[i][1] == n]
    say(p.name, "left after a kill:", left)
    expect(not left, f"left behind: {left}")


@test()
def vietnamese_in_the_terminal(p):
    f = WORK / "typed.txt"
    f.unlink(missing_ok=True)
    p.start(settings=look.DARK_BLUE)
    key("ctrl+shift+t", wait=5)
    text(f"[IO.File]::WriteAllText('{f}', '{CHARS}')")
    p.shot("vietnamese-typed", still=True)
    key("enter", wait=1)
    until(f.exists, 3)
    got = f.read_text(encoding="utf-8") if f.exists() else None
    say(p.name, "typed:", got)
    expect(got == CHARS, f"it was typed as {got!r}")


@test()
def an_input_program_that_takes_letters_back(p):
    """Unikey and its kind send Backspace and the letter with its mark: `viet65` gives `việt`."""
    f = file("ime.txt", "")
    p.start(f, settings={})
    click(700, 500)
    for part, back in (("v", 0), ("i", 0), ("e", 0), ("ê", 1), ("ệ", 1), ("t", 0), (" ", 0), ("đ", 0), ("u", 0), ("o", 0), ("ươ", 2), ("ờ", 1), ("n", 0), ("g", 0)):
        for _ in range(back):
            u.keybd_event(8, 14, 0, 0)
            u.keybd_event(8, 14, 2, 0)
        text(part, wait=0)
        time.sleep(0.02)
    key("ctrl+s", wait=0.8)
    until(lambda: f.read_bytes(), 3)
    got = f.read_text(encoding="utf-8")
    expect(got == "việt đường", f"it became {got!r}")


@test()
def two_windows_one_session(p):
    """A second start with a file goes to the first window, and the unsaved text of the first stays."""
    a, b = file("one.txt", "one\r\n"), file("two.txt", "two\r\n")
    p.start(a, settings={})
    key("ctrl+end")
    text("x")
    env = dict(os.environ)
    args = [str(p.exe)]
    if p.port:
        env["EUKLID_CONFIG"] = str(p.config)
    else:
        args += ["--profile", "look"]
    second = subprocess.Popen(args + [str(b)], env=env)
    ended = until(lambda: second.poll() is not None, 6)
    time.sleep(1)
    p.front()
    got = held(p)
    say(p.name, f"the second one ended: {ended}; in front: {got!r}")
    if not ended:
        second.kill()
    expect(ended and got == "two\r\n", "the file did not come to the first window")
    key("ctrl+shift+tab", wait=0.6)
    got = held(p)
    expect(got == "one\r\nx", f"the first file is now {got!r}")


@test()
def replaced_by_another_program(p):
    """Git, OneDrive and editors put a new file in the place of the old one."""
    f = file("swapped.txt", "old\r\n")
    p.start(f, settings={})
    n = file("new.tmp", "new\r\n")
    os.replace(n, f)
    time.sleep(2)
    got = held(p)
    expect(got == "new\r\n", f"it still shows {got!r}")
    key("ctrl+end")
    text("mine")
    os.replace(file("new.tmp", "newer\r\n"), f)
    time.sleep(2)
    p.shot("conflict", still=True)
    say(p.name, "asks:", dialogs(p))
    key("esc", wait=0.5)
    p.front()
    got = held(p)
    say(p.name, f"after the change under unsaved text: {got!r}, on disk {f.read_bytes()!r}")
    expect("mine" in got, "the unsaved text is gone")
    expect(f.read_bytes() == b"newer\r\n", "the file was written over")


@test()
def ctrl_c_stops_a_program(p):
    p.start(settings=look.DARK_BLUE)
    key("ctrl+shift+t", wait=5)
    text("ping -n 40 127.0.0.1")
    key("enter", wait=0.2)
    pings = lambda: [n for n in below(p.run.pid).values() if n.lower() == "ping.exe"]
    expect(until(pings, 8), "it did not start")
    key("ctrl+c", wait=0.5)
    ended = until(lambda: not pings(), 5)
    p.shot("ctrl-c", still=True)
    say(p.name, "stopped by Ctrl+C:", ended)
    expect(ended, "it runs on")


@test()
def a_lost_folder(p):
    d = WORK / "lost"
    f = file("lost/a.txt", "a\r\n")
    p.start(f, settings={})
    key("ctrl+end")
    text("x")
    shutil.rmtree(d)
    time.sleep(1.5)
    key("ctrl+s", wait=1.5)
    p.shot("lost-folder", still=True)
    say(p.name, "asks:", dialogs(p), "written:", f.read_bytes() if f.exists() else None)
    if not f.exists():
        key("esc", wait=0.6)
        p.front()
        got = held(p)
        expect(got == "a\r\nx", f"the text is now {got!r}")
    else:
        expect(f.read_bytes() == b"a\r\nx", "written wrong")


@test()
def a_full_disk(p):
    """A small disk of its own; what was there and what was typed both stay."""
    image = WORK / "small.vhdx"
    script = WORK / "disk.txt"
    def disk(*lines):
        script.write_text("\n".join(lines))
        return subprocess.run(["diskpart", "/s", str(script)], capture_output=True, text=True, errors="replace").stdout
    made = disk(f"create vdisk file={image} maximum=16 type=fixed", f"select vdisk file={image}", "attach vdisk", "create partition primary", "format fs=ntfs quick", "assign letter=V")
    root = Path("V:/")
    try:
        if not root.exists():
            raise RuntimeError(made)
        f = root / "a.txt"
        old = b"0123456789abcde\n" * 65536
        f.write_bytes(old)
        p.start(f, settings={})
        filler = open(root / "filler", "wb", buffering=0)
        for size in (1 << 20, 1 << 16, 4096, 512):
            try:
                while True:
                    if filler.write(b"x" * size) != size:
                        break
            except OSError:
                pass
        filler.close()
        say(p.name, "left on the disk:", shutil.disk_usage(root).free)
        key("ctrl+end")
        text("mới")
        key("ctrl+s", wait=2)
        p.shot("full-disk", still=True)
        now = f.read_bytes()
        say(p.name, "asks:", dialogs(p), "the file:", "as it was" if now == old else f"{len(now)} bytes", "beside it:", [x.name for x in root.iterdir() if x.name not in ("a.txt", "filler", "System Volume Information", "$RECYCLE.BIN")])
        expect(now == old, "the file was touched")
        key("esc", wait=0.6)
        p.front()
        os.remove(root / "filler")
        key("ctrl+s", wait=2)
        expect(until(lambda: f.read_bytes() == old + "mới".encode()), "it could not be saved once there was room")
    finally:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.run.pid)], capture_output=True) if p.run else None
        time.sleep(1)
        disk(f"select vdisk file={image}", "detach vdisk")
        image.unlink(missing_ok=True)


@test()
def killed_while_saving(p):
    """Whole, old or new, whenever the end comes."""
    old, more = b"0123456789abcde\n" * (1 << 19), b"mm"
    f = file("whole.txt", old)
    counts = {"old": 0, "new": 0}
    for i in range(10):
        f.write_bytes(old)
        p.start(f, settings={})
        key("ctrl+end", wait=0.3)
        text("mm", wait=0.1)
        key("ctrl+s", wait=0)
        time.sleep(i * 0.012)
        p.run.kill()
        p.run.wait()
        now = f.read_bytes()
        expect(now in (old, old + more), f"round {i}: {len(now)} bytes, neither the old text nor the new")
        counts["old" if now == old else "new"] += 1
    say(p.name, "found after the end:", counts, "beside it:", [x.name for x in WORK.iterdir() if x.name.startswith("whole.txt") and x.name != "whole.txt"])


def main():
    look.large_screen()
    if WORK.exists():
        shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(exist_ok=True)
    failed = []
    for name, (f, both) in TESTS.items():
        if WANTED and name not in WANTED:
            continue
        for p in ([Program("new"), Program("old")] if both else [Program("new")]):
            if not p.exe:
                continue
            try:
                f(p)
                say("ok     ", p.name, name)
            except Exception as e:
                say("FAILED ", p.name, name, "-", e)
                if not isinstance(e, AssertionError):
                    traceback.print_exc()
                try:
                    p.shot(f"act-{name}", still=True)
                except Exception:
                    pass
                if p.port:
                    failed.append(name)
            finally:
                if p.run and p.run.poll() is None:
                    subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.run.pid)], capture_output=True)
                time.sleep(0.5)
            fault = p.config / "crash.log"
            if fault.exists():
                say(p.name, name, "crash.log:", fault.read_text())
                fault.unlink()
    say("failed:", failed or "none")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
