#!/usr/bin/env python3
"""Shows the same scenes in the port and in the 1.1.1 release on Windows, and takes a picture of each.

    python look.py PORT.exe FOLDER_OF_1.1.1 PICTURES [scene ...]

Only Python's own library. The programs are driven with keys and the mouse as a person would, so both get the same."""
import ctypes, json, os, random, shutil, struct, subprocess, sys, time, traceback, zlib
from ctypes import wintypes as w
from pathlib import Path

u, g, k32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("gdi32"), ctypes.WinDLL("kernel32")
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
for f, r in ((u.GetDC, w.HDC), (g.CreateCompatibleDC, w.HDC), (g.CreateCompatibleBitmap, w.HBITMAP), (g.SelectObject, w.HGDIOBJ), (u.GetForegroundWindow, w.HWND)):
    f.restype = r
g.SelectObject.argtypes = [w.HDC, w.HGDIOBJ]
g.CreateCompatibleDC.argtypes = [w.HDC]
g.CreateCompatibleBitmap.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int]
g.BitBlt.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.HDC, ctypes.c_int, ctypes.c_int, w.DWORD]
g.GetDIBits.argtypes = [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
g.DeleteObject.argtypes = [w.HGDIOBJ]
g.DeleteDC.argtypes = [w.HDC]
u.ReleaseDC.argtypes = [w.HWND, w.HDC]
u.GetDC.argtypes = [w.HWND]
u.SetWindowPos.argtypes = [w.HWND, w.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.UINT]

HERE = Path(__file__).resolve().parent
PORT, OLD, OUT = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(sys.argv[3]).resolve()
WANTED = sys.argv[4:]
SIZE = (1280, 900)
WORK = Path(r"C:\orbit")
OUT.mkdir(parents=True, exist_ok=True)


def note(*a):
    print(*a, flush=True)
    with open(OUT / "notes.txt", "a", encoding="utf-8") as f:
        print(*a, file=f)


# ---- The screen ----

class DevMode(ctypes.Structure):
    _fields_ = [("name", w.WCHAR * 32), ("spec", w.WORD), ("driver", w.WORD), ("size", w.WORD), ("extra", w.WORD), ("fields", w.DWORD),
                ("x", w.LONG), ("y", w.LONG), ("orient", w.DWORD), ("fixed", w.DWORD), ("color", w.SHORT), ("duplex", w.SHORT), ("yres", w.SHORT),
                ("tt", w.SHORT), ("collate", w.SHORT), ("form", w.WCHAR * 32), ("log", w.WORD), ("bits", w.DWORD), ("w", w.DWORD), ("h", w.DWORD),
                ("flags", w.DWORD), ("freq", w.DWORD), ("rest", w.DWORD * 8)]


def large_screen():
    d, modes, i = DevMode(), set(), 0
    d.size = ctypes.sizeof(DevMode)
    while u.EnumDisplaySettingsW(None, i, ctypes.byref(d)):
        modes.add((d.w, d.h))
        i += 1
    note("screen modes:", sorted(modes))
    for want in ((2560, 1440), (1920, 1200), (1920, 1080), (1680, 1050), (1600, 1200)):
        if want in modes:
            d.w, d.h, d.fields = *want, 0x80000 | 0x100000
            note("set", want, "->", u.ChangeDisplaySettingsW(ctypes.byref(d), 0))
            break
    time.sleep(1)
    note("screen now:", u.GetSystemMetrics(0), u.GetSystemMetrics(1), "dpi", u.GetDpiForSystem())


def pixels(x, y, cx, cy, window=None):
    """What stands on the screen; with a window, what that window has drawn, which the screen shows some milliseconds later."""
    dc = u.GetDC(window)
    m = g.CreateCompatibleDC(dc)
    b = g.CreateCompatibleBitmap(dc, cx, cy)
    old = g.SelectObject(m, b)
    g.BitBlt(m, 0, 0, cx, cy, dc, x, y, 0x00CC0020 | 0x40000000)
    g.SelectObject(m, old)
    head = struct.pack("<IiiHHIIiiII", 40, cx, -cy, 1, 32, 0, 0, 0, 0, 0, 0)
    info = ctypes.create_string_buffer(head, 64)
    data = ctypes.create_string_buffer(cx * cy * 4)
    g.GetDIBits(m, b, 0, cy, data, info, 0)
    g.DeleteObject(b)
    g.DeleteDC(m)
    u.ReleaseDC(window, dc)
    return data.raw


def picture(path, x, y, cx, cy):
    raw = pixels(x, y, cx, cy)
    rgb = bytearray(cx * cy * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
    rows = b"".join(b"\0" + rgb[i * cx * 3:(i + 1) * cx * 3] for i in range(cy))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    Path(path).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", cx, cy, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))


# ---- Keys and the mouse ----

KEYS = {"ctrl": 0x11, "alt": 0x12, "shift": 0x10, "enter": 0x0D, "esc": 0x1B, "tab": 9, "down": 0x28, "up": 0x26, "left": 0x25, "right": 0x27, "home": 0x24,
        "end": 0x23, "delete": 0x2E, "space": 0x20, ",": 0xBC, "`": 0xC0, "\\": 0xDC, "pagedown": 0x22, **{f"f{i}": 0x6F + i for i in range(1, 13)}}


def key(*chords, wait=0.25):
    for c in chords:
        codes = [KEYS.get(p) or ord(p.upper()) for p in c.split("+")]
        for v in codes:
            u.keybd_event(v, u.MapVirtualKeyW(v, 0), 1 if v in range(0x21, 0x2F) else 0, 0)
        for v in reversed(codes):
            u.keybd_event(v, u.MapVirtualKeyW(v, 0), (1 if v in range(0x21, 0x2F) else 0) | 2, 0)
        time.sleep(wait)


class Input(ctypes.Structure):
    _fields_ = [("type", w.DWORD), ("pad", w.DWORD), ("vk", w.WORD), ("scan", w.WORD), ("flags", w.DWORD), ("time", w.DWORD), ("pad2", w.DWORD), ("extra", ctypes.c_ulonglong), ("rest", ctypes.c_ulonglong)]


def text(s, wait=0.012):
    for ch in s:
        for up in (0, 2):
            i = Input(type=1, vk=0, scan=ord(ch), flags=4 | up)
            u.SendInput(1, ctypes.byref(i), ctypes.sizeof(Input))
        time.sleep(wait)
    time.sleep(0.3)


def click(x, y, button="left"):
    down, up = {"left": (2, 4), "right": (8, 16)}[button]
    u.SetCursorPos(x, y)
    time.sleep(0.12)
    u.mouse_event(down, 0, 0, 0, 0)
    time.sleep(0.05)
    u.mouse_event(up, 0, 0, 0, 0)
    time.sleep(0.25)


def away():
    u.SetCursorPos(u.GetSystemMetrics(0) - 3, u.GetSystemMetrics(1) - 3)
    time.sleep(0.15)


# ---- The programs ----

class Program:
    def __init__(self, name):
        self.name = name
        self.port = name == "new"
        if self.port:
            self.exe = PORT
            self.config = Path(os.environ["TEMP"]) / "euklid-look"
        else:
            self.exe = next((p for p in OLD.rglob("*.exe") if "euklid" in p.name.lower()), None)
            self.config = Path(os.environ["LOCALAPPDATA"]) / "WorkspaceProfiles" / "Profile-look"
        self.run = None

    def start(self, *files, settings=None, clean=True, size=SIZE):
        # A window that is still open would take the files of every later start.
        if getattr(self, "run", None) and self.run.poll() is None:
            self.close()
        if clean and self.config.exists():
            shutil.rmtree(self.config, ignore_errors=True)
        self.config.mkdir(parents=True, exist_ok=True)
        if settings is not None:
            (self.config / "settings.json").write_text(json.dumps({"version": 3, "workspacePath": str(WORK), "claudeCodeLink": False, "readMode": False, **settings}))
        env = dict(os.environ)
        args = [str(self.exe)]
        if self.port:
            env["EUKLID_CONFIG"], env["EUKLID_LOG"] = str(self.config), "frames"
        else:
            args += ["--profile", "look"]
        self.began = time.perf_counter()
        self.run = subprocess.Popen(args + [str(f) for f in files], env=env, stdout=subprocess.DEVNULL, stderr=open(OUT / f"{self.name}.log", "a"), cwd=str(WORK))
        self.hwnd = None
        end = time.time() + 25
        while time.time() < end and not self.hwnd:
            self.hwnd = self.window()
            time.sleep(0.01)
        self.shown = time.perf_counter() - self.began
        if not self.hwnd:
            raise RuntimeError(f"{self.name}: no window; ended with {self.run.poll()}")
        time.sleep(1.5 if self.port else 3)
        self.hwnd = self.window() or self.hwnd
        u.SetWindowPos(self.hwnd, None, 0, 0, *size, 0x4)
        self.front()
        time.sleep(0.8)
        r = w.RECT()
        u.GetWindowRect(self.hwnd, ctypes.byref(r))
        self.rect = (r.left, r.top, r.right - r.left, r.bottom - r.top)

    def window(self):
        found = []
        @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def each(h, _):
            pid, r = w.DWORD(), w.RECT()
            u.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if pid.value == self.run.pid and u.IsWindowVisible(h):
                u.GetWindowRect(h, ctypes.byref(r))
                if r.right - r.left > 300 and r.bottom - r.top > 200:
                    found.append(((r.right - r.left) * (r.bottom - r.top), h))
            return True
        u.EnumWindows(each, 0)
        return max(found)[1] if found else None

    def front(self):
        u.keybd_event(0x12, 0, 0, 0)
        u.SetForegroundWindow(self.hwnd)
        u.keybd_event(0x12, 0, 2, 0)
        time.sleep(0.2)
        key("esc", wait=0.05)

    def shot(self, scene, still=False, size=SIZE):
        if not still:
            away()
        # Never the desktop or another program: the picture is of this window alone.
        pid = w.DWORD()
        u.GetWindowThreadProcessId(u.GetForegroundWindow(), ctypes.byref(pid))
        if pid.value != self.run.pid:
            note(self.name, scene, "no picture: the window is not in front")
            return
        picture(OUT / f"{scene}-{self.name}.png", 0, 0, *size)

    def memory(self):
        out = subprocess.run(["powershell", "-NoProfile", "-Command",
            f"$all=Get-CimInstance Win32_Process; $ids=@({self.run.pid}); do {{ $n=$ids.Count; $ids=@($ids + ($all | ? {{ $ids -contains $_.ParentProcessId }} | % {{ $_.ProcessId }}) | select -Unique) }} while ($ids.Count -gt $n); "
            "(Get-Process -Id $ids -ErrorAction SilentlyContinue | measure WorkingSet64 -Sum).Sum / 1MB; $ids.Count"], capture_output=True, text=True).stdout.split()
        return f"{float(out[0]):.0f} MB in {out[1]} processes" if len(out) == 2 else str(out)

    def palette(self, words):
        key("ctrl+shift+p", wait=0.5)
        text(words)
        key("enter", wait=0.6)

    def close(self):
        u.PostMessageW(self.hwnd, 0x10, 0, 0)
        try:
            self.run.wait(6)
            return True
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(self.run.pid)], capture_output=True)
            return False


# ---- Scenes ----

SCENES = {}


def scene(f):
    SCENES[f.__name__.lstrip("_")] = f
    return f


DARK_BLUE = {"terminalColorScheme": "Campbell Powershell"}


@scene
def first_start(p):
    p.start(settings=None)
    p.shot("00-first-start")


@scene
def reading(p):
    p.start(WORK / "README.md", settings={**DARK_BLUE, "readMode": True})
    time.sleep(3)
    p.shot("01-reading")
    key("f11", wait=2)
    p.shot("02-document-only")


@scene
def tools(p):
    p.start(WORK / "docs" / "sync-design.md", settings=DARK_BLUE)
    key("ctrl+shift+b", wait=2.5)
    p.shot("03a-live-preview")
    key("ctrl+f", wait=0.4)
    text("Both sides")
    p.shot("03-find")
    key("ctrl+h", wait=0.5)
    p.shot("03b-replace")


@scene
def openapi(p):
    p.start(WORK / "api" / "openapi.yaml", settings=DARK_BLUE)
    key("ctrl+shift+b", wait=5)
    p.shot("05-openapi")
    key("ctrl+3", wait=0.5)
    key("f11", wait=2)
    p.shot("05-openapi-only")


@scene
def openapi_open(p):
    p.start(WORK / "api" / "openapi.yaml", settings={**DARK_BLUE, "previewRatio": 0.6})
    key("ctrl+shift+b", wait=5)
    click(1000, 365)
    time.sleep(1.5)
    p.shot("06-openapi-parameters")
    click(1000, 365)
    time.sleep(1.5)
    click(1000, 430)
    time.sleep(1.5)
    p.shot("06-openapi-get")
    u.SetCursorPos(1000, 700)
    for n in range(1, 4):
        for _ in range(4):
            u.mouse_event(0x800, 0, 0, ctypes.c_uint32(-120).value, 0)
            time.sleep(0.05)
        time.sleep(0.8)
        p.shot(f"06-openapi-get-{n}", still=True)



MODELS = """openapi: 3.0.3
info: { title: Shop, version: '2', description: 'With **marks** and `code`.' }
servers: [{ url: /v2, description: Main }]
paths: {}
components:
  schemas:
    Pet:
      type: object
      description: A pet of the shop.
      required: [name]
      properties:
        name: { type: string, example: Rex, description: What it is called. }
        kind: { type: string, enum: [cat, dog], default: cat }
        weight: { type: number, format: float, minimum: 0, maximum: 99 }
        owner: { $ref: '#/components/schemas/Owner' }
        tags: { type: array, items: { type: string } }
    Owner:
      type: object
      properties:
        id: { type: integer, format: int64 }
"""


@scene
def models(p):
    f = WORK / "api" / "shop.yaml"
    f.write_text(MODELS, encoding="utf-8")
    p.start(f, settings={**DARK_BLUE, "previewRatio": 0.6})
    key("ctrl+shift+b", wait=5)
    p.shot("06-openapi-models-shut")
    if p.name == "old":
        # The buttons take the keyboard: the servers, "Schemas", then each model.
        click(1000, 100)
        for n in range(1, 5):
            key("tab", wait=0.3)
        key("enter", wait=1)
        p.shot("06-openapi-models")
        key("tab", wait=0.3)
        key("enter", wait=1)
        p.shot("06-openapi-models-2")
    f.unlink()

PLAIN = """# One

A line with **bold**, *italic*, `code`, ~~gone~~ and [a link](https://example.com).

## Two

| Area | State |
|---|---:|
| Sync | 1 |
| Queue | 22 |

### Three

> A quote of one line.

- first
- second
  - under it
1. one
2. two

- [x] done
- [ ] to do

#### Four

```js
const a = 1; // a comment
```

---

##### Five

###### Six
"""


@scene
def plain(p):
    f = WORK.parent / "plain.md"
    f.write_text(PLAIN, encoding="utf-8")
    p.start(f, settings={**DARK_BLUE, "readMode": True})
    time.sleep(1)
    key("f11", wait=2)
    p.shot("04-plain")


@scene
def documents(p):
    p.start(WORK / "docs" / "sync-sequence.puml", settings={**DARK_BLUE, "readMode": True})
    time.sleep(5)
    key("f11", wait=3)
    p.shot("07-plantuml")
    p.close()
    p.start(WORK / "docs" / "backoff-math.md", settings={**DARK_BLUE, "readMode": True})
    time.sleep(3)
    key("f11", wait=2)
    p.shot("08-formulas")
    p.close()
    p.start(WORK / "docs" / "status.html", settings={**DARK_BLUE, "readMode": True})
    time.sleep(4)
    key("f11", wait=2)
    p.shot("08-page")
    p.close()
    p.start(WORK / "docs" / "signs.md", settings=DARK_BLUE)
    time.sleep(3)
    p.shot("08-signs")


@scene
def menus(p):
    p.start(WORK / "docs" / "sync-design.md", settings=DARK_BLUE)
    p.shot("10-editor")
    for name, letter in (("file", "f"), ("edit", "e"), ("view", "v"), ("go", "g"), ("run", "r"), ("tools", "t"), ("help", "h")):
        key(f"alt+{letter}", wait=0.6)
        p.shot(f"11-menu-{name}")
        key("esc", "esc", wait=0.2)
    click(640, 400, "right")
    time.sleep(0.4)
    p.shot("12-menu-editor")
    key("esc")
    click(150, 170, "right")
    time.sleep(0.4)
    p.shot("12-menu-tree")
    key("esc")
    click(345, 54, "right")
    time.sleep(0.4)
    p.shot("12-menu-tab")
    key("esc")


@scene
def boxes(p):
    p.start(WORK / "docs" / "sync-design.md", settings=DARK_BLUE)
    key("ctrl+p", wait=0.6)
    p.shot("13-go-to-file")
    key("esc")
    key("ctrl+shift+p", wait=0.6)
    p.shot("13-commands")
    text("term")
    p.shot("13-commands-typed")
    key("esc", "esc")
    key("ctrl+shift+f", wait=0.5)
    text("note")
    key("enter", wait=1.2)
    p.shot("14-search")
    key("ctrl+shift+h", wait=0.6)
    p.shot("14-search-replace")
    key("ctrl+shift+e", wait=0.4)
    key("ctrl+1")
    text("x")
    key("ctrl+\\", wait=0.8)
    p.shot("15-two-groups")
    key("ctrl+,", wait=1)
    p.shot("16-settings")
    for i in range(1, 4):
        key("down", wait=0.4)
        p.shot(f"16-settings-{i}")
    key("esc")


@scene
def terminal(p):
    p.start(WORK / "README.md", settings=DARK_BLUE)
    key("ctrl+shift+t", wait=6)
    text("dir")
    key("enter", wait=2)
    p.shot("20-terminal")
    text("cmd")
    key("enter", wait=1.5)
    text("dir /b > C:\\orbit\\listed-" + p.name + ".txt")
    key("enter", wait=1)
    p.shot("21-terminal-cmd")
    f = WORK / f"listed-{p.name}.txt"
    note(p.name, "cmd in the terminal wrote:", f.read_text().split() if f.exists() else "nothing")
    if f.exists():
        f.unlink()
    click(1205, 649)  # Move to the right side.
    time.sleep(1.5)
    p.shot("22-terminal-right")


DIAGRAMS = """# Biểu đồ

Dùng `git status` rồi `git push`, bấm <kbd>Ctrl</kbd>+<kbd>S</kbd>.

```mermaid
flowchart LR
  A[Thiết bị của người dùng] -->|đẩy thay đổi| B(Máy chủ đồng bộ)
  B --> C{Có xung đột?}
  C -->|Có| D[Gộp theo từng trường]
  C -->|Không| E[(Kho)]
```

```mermaid
sequenceDiagram
  participant A as Thiết bị
  participant B as Máy chủ
  A->>B: gửi phiên bản 41
  Note over A,B: Mã được giữ nguyên
  B-->>A: đã lưu
```

```mermaid
pie title Thời gian
  "Đọc" : 40
  "Viết" : 60
```
"""


@scene
def diagrams(p):
    f = WORK.parent / "diagrams.md"
    f.write_text(DIAGRAMS, encoding="utf-8")
    p.start(f, settings={**DARK_BLUE, "readMode": True})
    time.sleep(6)
    p.shot("07-mermaid")
    u.SetCursorPos(800, 600)
    for _ in range(8):
        u.mouse_event(0x800, 0, 0, ctypes.c_uint32(-120).value, 0)
        time.sleep(0.05)
    time.sleep(1.5)
    p.shot("07-mermaid-2")


@scene
def questions(p):
    f = WORK.parent / "ask.txt"
    f.write_text("one line\n", encoding="utf-8")
    p.start(f, settings=DARK_BLUE)
    u.SetCursorPos(184, 53)
    time.sleep(2)
    p.shot("17-tooltip", still=True)
    u.SetCursorPos(700, 600)
    click(700, 600)
    text("new ")
    key("ctrl+w", wait=1)
    p.shot("17-unsaved")
    key("esc", wait=0.5)
    key("ctrl+g", wait=0.6)
    p.shot("17-go-to-line")
    key("esc")
    p.palette("about")
    time.sleep(1)
    p.shot("17-about")
    key("esc")


@scene
def scaled(p):
    # What a screen at 125, 150 and 200 % shows: both toolkits take the scale from the environment.
    for k in (1.25, 1.5, 2):
        os.environ["SLINT_SCALE_FACTOR"] = os.environ["QT_SCALE_FACTOR"] = str(k)
        size = (int(960 * k), int(min(1080, 700 * k)))
        for name, file, settings in (("reading", "README.md", {"readMode": True}), ("editor", "docs/sync-design.md", {})):
            p.start(WORK / file, settings={**DARK_BLUE, **settings}, size=size)
            time.sleep(2)
            p.shot(f"50-{name}-{int(k * 100)}", size=size)
            if name == "editor":
                key("alt+v", wait=0.6)
                p.shot(f"51-menu-{int(k * 100)}", size=size)
                key("esc", "esc")
            p.close()
    del os.environ["SLINT_SCALE_FACTOR"], os.environ["QT_SCALE_FACTOR"]


@scene
def many_tabs(p):
    folder = WORK / "docs" / "many"
    folder.mkdir(exist_ok=True)
    files = []
    for i in range(12):
        files.append(folder / f"báo cáo tuần {i + 1} của nhóm đồng bộ.md")
        files[-1].write_text(f"# Tuần {i + 1}\n", encoding="utf-8")
    p.start(*files[:5], settings=DARK_BLUE)
    time.sleep(1)
    p.shot("18-tabs-5")
    p.start(*files, settings=DARK_BLUE)
    time.sleep(1.5)
    p.shot("18-tabs-12")
    for f in files:
        f.unlink()
    folder.rmdir()


@scene
def memory_of_tabs(p):
    """Twenty documents that are read, each of them looked at once: diagrams, formulas, tables and code."""
    folder = WORK / "docs" / "tabs"
    folder.mkdir(exist_ok=True)
    files = []
    for i in range(20):
        files.append(folder / f"note-{i + 1}.md")
        files[-1].write_text(f"# Note {i + 1}\n\n```mermaid\nflowchart LR\nA{i}[Start] --> B{i}{{Check}} --> C{i}[Done]\n```\n\n$$\\sum_{{k={i}}}^n k^2$$\n\n" + "| a | b |\n|---|---|\n" + "".join(f"| {k} | {k * i} |\n" for k in range(40)) + "\nSome words of it.\n" * 60, encoding="utf-8")
    p.start(*files, settings={"readMode": True})
    time.sleep(3)
    note(p.name, "20 tabs, just opened: memory:", p.memory())
    for _ in files:
        key("ctrl+tab", wait=1.2)
    time.sleep(2)
    note(p.name, "20 tabs, each seen once: memory:", p.memory())
    p.close()
    for f in files:
        f.unlink()
    folder.rmdir()


@scene
def compare(p):
    a, b = (HERE / "scene/compare" / n for n in ("shot-a.cpp", "shot-b.cpp"))
    p.start(b, a, settings=DARK_BLUE)
    p.palette("compare files")
    time.sleep(1)
    p.shot("09-compare-choice")
    key("enter", wait=1.5)
    p.shot("09-compare")


@scene
def themes(p):
    for t in ("Dark", "Light"):
        p.start(WORK / "docs" / "sync-design.md", settings={"themeName": t})
        key("ctrl+shift+b", wait=2.5)
        p.shot(f"30-{t.lower()}")
        p.close()
    p.start(WORK / "package.json", settings={})
    p.shot("31-json")


@scene
def speed(p):
    """Seen from outside, the same way for both: from the key until the picture on the screen changes."""
    big = WORK.parent / "big.py"
    if not big.exists():
        with open(big, "w", encoding="utf-8", newline="\n") as f:
            for n in range(33000):
                f.write(f"def ham_{n}(x, y={n}):\n    \"\"\"Function {n}\"\"\"\n    if x > y:  # compare\n        return [i * {n % 97} for i in range(x)]\n    return 'hello %d' % y\n\n")
    starts = []
    for _ in range(3):
        p.start(WORK / "README.md", settings={})
        starts.append(p.shown)
        p.close()
    note(p.name, "start until the window shows, s:", [round(s, 2) for s in starts])
    p.start(WORK / "README.md", settings={"readMode": True})
    time.sleep(6)
    note(p.name, "README with its diagram, read: memory:", p.memory())
    u.SetCursorPos(800, 500)
    wheel = lambda i: u.mouse_event(0x800, 0, 0, ctypes.c_uint32(-120 if i // 4 % 2 == 0 else 120).value, 0)
    answers(p, "wheel until a read document moves on the screen", (500, 300, 420, 200), wheel, 60, 0.3)
    p.close()
    for name, file in (("small", WORK / "package.json"), ("200k lines", big)):
        p.start(file, settings={})
        time.sleep(3)
        note(p.name, name, "memory:", p.memory())
        click(700, 500)

        def press(i):
            u.keybd_event(0x41 + i % 20, 0, 0, 0)
            u.keybd_event(0x41 + i % 20, 0, 2, 0)

        # From the text's left edge, so that the first letter is seen as well as the last.
        area = (334, 60, 480, 40)
        key("ctrl+home", wait=0.8)
        answers(p, f"{name}: key until the window has drawn it", area, press, 60, 0.12, p.hwnd)
        key("ctrl+z", "ctrl+z", "ctrl+z", "ctrl+home", wait=0.4)
        answers(p, f"{name}: key until it is on the screen", area, press, 60, 0.12)
        p.shot(f"40-speed-{name.split()[0]}")
        p.close()


def answers(p, what, area, act, count, pause, window=None):
    """Does something many times, each time at another moment between two pictures of the screen, and takes the time until a place changes."""
    took, none, steps = [], 0, []
    for i in range(count):
        time.sleep(pause + random.random() * 0.02)
        before = pixels(*area, window)
        t = last = time.perf_counter()
        act(i)
        while True:
            now = pixels(*area, window)
            at = time.perf_counter()
            steps.append(at - last)
            last = at
            if now != before:
                took.append((at - t) * 1000)
                break
            if at - t > 0.5:
                none += 1
                break
    if not took:
        return note(p.name, what, "- nothing changed")
    took.sort()
    steps.sort()
    note(p.name, f"{what}, ms: median {took[len(took) // 2]:.1f}, mean {sum(took) / len(took):.1f}, 95 % {took[int(len(took) * 0.95)]:.1f}, most {took[-1]:.1f};",
         f"{none} of {count} without a change; one look takes {steps[len(steps) // 2] * 1000:.1f}")


def main():
    large_screen()
    if WORK.exists():
        shutil.rmtree(WORK)
    shutil.copytree(HERE / "scene/orbit", WORK)
    programs = [Program("new"), Program("old")]
    note("port:", programs[0].exe, "| 1.1.1:", programs[1].exe)
    for name, f in SCENES.items():
        if WANTED and name not in WANTED:
            continue
        for p in programs:
            if not p.exe:
                continue
            try:
                f(p)
                closed = p.run.poll() is not None or p.close()
                note(p.name, name, "ok" if closed else "done, but did not close by itself")
            except Exception as e:
                note(p.name, name, "FAILED:", e)
                traceback.print_exc()
                try:
                    p.shot(f"failed-{name}")
                    p.close()
                except Exception:
                    pass
            fault = p.config / "crash.log"
            if fault.exists():
                note(p.name, name, "crash.log:", fault.read_text())


if __name__ == "__main__":
    main()
