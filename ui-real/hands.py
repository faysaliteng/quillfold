"""Mouse, keyboard, clipboard and windows of the computer itself, the same for a Mac and for Windows.

This takes the whole computer for itself: it moves the real pointer and overwrites the real clipboard. So it only runs on
computers of GitHub, which are thrown away afterwards."""
import os, re, subprocess, sys, time
from pathlib import Path
from PIL import Image

HERE = Path(__file__).resolve().parent
NAME = "io.github.faysaliteng.quillfold"
if os.environ.get("GITHUB_ACTIONS") != "true":
    sys.exit("This takes over mouse, keyboard and clipboard. It only runs on GitHub's computers.")


class Thing:
    """Something in a window that has a name."""
    def __init__(self, line):
        *n, self.kind, self.name = line.split("\t", 6)
        self.x, self.y, self.w, self.h, self.on = map(int, n)
    @property
    def middle(self): return self.x + self.w / 2, self.y + self.h / 2
    def __repr__(self): return f"{self.kind} “{self.name}” at {self.x},{self.y} {self.w}x{self.h}{'' if self.on else ' (off)'}"

def things(text): return [Thing(l) for l in text.splitlines() if l.count("\t") >= 6]
def run(*a, **k): return subprocess.run([str(x) for x in a], capture_output=True, timeout=k.pop("timeout", 60), **k)
def until(f, seconds, step=0.4):
    end = time.time() + seconds
    while True:
        if r := f(): return r
        if time.time() > end: return r
        time.sleep(step)


class Mac:
    mod = "cmd"
    def __init__(self, app, work):
        self.app = Path(app)
        self.data = Path.home() / "Library/Application Support" / NAME
        self.tool = work / "hands"
        subprocess.run(["swiftc", "-O", "-o", self.tool, HERE / "hands.swift"], check=True)
        self.width = int(self.hands("screen"))
        print("may use the keyboard, post events, take pictures:", self.hands("trusted"), flush=True)
    def hands(self, *a):
        r = run(self.tool, *a)
        if r.returncode: raise RuntimeError(f"{a}: {r.stderr.decode().strip()}")
        return r.stdout.decode()
    def pids(self): return [int(x) for x in run("pgrep", "-f", "Quillfold.app/Contents/MacOS/quillfold").stdout.split()]
    @property
    def pid(self): return (self.pids() or [0])[0]
    def start(self, *files): subprocess.run(["open", "-a", self.app, *files], check=True)
    # Whoever opens a file in Finder does the same as this.
    again = start
    def kill(self):
        for p in self.pids(): os.kill(p, 9)
    def front(self): self.hands("front", self.pid)
    def frame(self):
        try: return tuple(map(int, self.hands("frame", self.pid).split()))
        except RuntimeError: return None
    def find(self, name, pid=None): return things(self.hands("find", pid or self.pid, name))
    def tree(self, pid=None): return self.hands("tree", pid or self.pid)
    def click(self, x, y, how="left"): self.hands("click", x, y, how)
    def drag(self, x, y, x2, y2): self.hands("drag", x, y, x2, y2)
    def wheel(self, x, y, lines): self.hands("wheel", x, y, lines)
    def key(self, k): self.hands("key", k.replace("mod", "cmd"))
    def type(self, t): self.hands("type", t)
    def menu(self, menu, entry): self.hands("menu", self.pid, menu, entry)
    def shot(self, to):
        subprocess.run(["screencapture", "-x", to], check=True)
        return Image.open(to).convert("RGB")
    def clip(self): return run("pbpaste", env={**os.environ, "LANG": "en_US.UTF-8"}).stdout.decode()
    def setclip(self, t): subprocess.run(["pbcopy"], input=t.encode(), env={**os.environ, "LANG": "en_US.UTF-8"}, check=True)
    def save_as(self, path):
        """In the window of the system that asks where to save."""
        time.sleep(2.5)
        self.key("cmd+a"); self.type(path.stem); time.sleep(0.4)
        self.key("cmd+shift+g"); time.sleep(1.2)
        self.type(str(path.parent)); time.sleep(0.8)
        self.key("enter"); time.sleep(1.5)
        self.key("enter"); time.sleep(1.5)
    def folder(self, at):
        """Shows a folder, and tells of the things in its window and where that window is."""
        subprocess.run(["open", at], check=True)
        time.sleep(4)
        finder = int(run("pgrep", "-x", "Finder").stdout.split()[0])
        return lambda name: self.find(name, finder), tuple(map(int, self.hands("frame", finder).split()))


class Windows:
    mod = "ctrl"
    VK = {"ctrl": 0x11, "shift": 0x10, "alt": 0x12, "enter": 0x0D, "tab": 9, "space": 0x20, "backspace": 8, "esc": 0x1B, "delete": 0x2E, "home": 0x24, "end": 0x23,
          "left": 0x25, "up": 0x26, "right": 0x27, "down": 0x28, "f5": 0x74, "f4": 0x73, ",": 0xBC, "=": 0xBB, "-": 0xBD}
    FAR = {0x2E, 0x24, 0x23, 0x25, 0x26, 0x27, 0x28}
    def __init__(self, app, work):
        import ctypes
        from ctypes import wintypes as w
        self.c, self.u = ctypes, ctypes.WinDLL("user32", use_last_error=True)
        self.w = w
        self.u.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]
        self.u.SetProcessDpiAwarenessContext(-4)
        ptr = ctypes.c_size_t
        class Key(ctypes.Structure): _fields_ = [("vk", w.WORD), ("scan", w.WORD), ("flags", w.DWORD), ("time", w.DWORD), ("more", ptr)]
        class Mouse(ctypes.Structure): _fields_ = [("x", w.LONG), ("y", w.LONG), ("data", w.DWORD), ("flags", w.DWORD), ("time", w.DWORD), ("more", ptr)]
        class Both(ctypes.Union): _fields_ = [("key", Key), ("mouse", Mouse)]
        class Input(ctypes.Structure): _fields_ = [("type", w.DWORD), ("is_", Both)]
        self.Key, self.Mouse, self.Both, self.Input = Key, Mouse, Both, Input
        for f, a, r in [("SendInput", [w.UINT, ctypes.POINTER(Input), ctypes.c_int], w.UINT), ("GetMenu", [w.HWND], w.HMENU), ("GetSubMenu", [w.HMENU, ctypes.c_int], w.HMENU),
                        ("GetMenuItemCount", [w.HMENU], ctypes.c_int), ("GetMenuStringW", [w.HMENU, w.UINT, w.LPWSTR, ctypes.c_int, w.UINT], ctypes.c_int),
                        ("GetMenuItemRect", [w.HWND, w.HMENU, w.UINT, ctypes.POINTER(w.RECT)], w.BOOL), ("GetForegroundWindow", [], w.HWND), ("MapVirtualKeyW", [w.UINT, w.UINT], w.UINT)]:
            g = getattr(self.u, f); g.argtypes, g.restype = a, r
        self.app = Path(app)
        self.data = Path(os.environ["LOCALAPPDATA"]) / NAME
        self.width = self.u.GetSystemMetrics(0)
        print("screen:", self.u.GetSystemMetrics(0), "x", self.u.GetSystemMetrics(1), flush=True)
    def _send(self, **k):
        i = self.Input(1 if "key" in k else 0, self.Both(**k))
        if self.u.SendInput(1, self.c.byref(i), self.c.sizeof(i)) != 1: raise RuntimeError(f"the system took no input: {self.c.get_last_error()}")
        time.sleep(0.012)
    def _vk(self, vk, down): self._send(key=self.Key(vk, self.u.MapVirtualKeyW(vk, 0), (0 if down else 2) | (1 if vk in self.FAR else 0), 0, 0))
    def _mouse(self, flags, x=None, y=None):
        if x is not None:
            w, h = self.u.GetSystemMetrics(0), self.u.GetSystemMetrics(1)
            self._send(mouse=self.Mouse(int((x + 0.5) * 65536 / w), int((y + 0.5) * 65536 / h), 0, flags | 0x8001, 0, 0))
        else: self._send(mouse=self.Mouse(0, 0, 0, flags, 0, 0))
    def windows(self, wanted):
        """Windows that can be seen: [(handle, process, title, class)]."""
        out = []
        @self.c.WINFUNCTYPE(self.w.BOOL, self.w.HWND, self.w.LPARAM)
        def each(h, _):
            if self.u.IsWindowVisible(h):
                t, k, p = self.c.create_unicode_buffer(300), self.c.create_unicode_buffer(300), self.w.DWORD()
                self.u.GetWindowTextW(h, t, 300); self.u.GetClassNameW(h, k, 300); self.u.GetWindowThreadProcessId(h, self.c.byref(p))
                if wanted(p.value, t.value, k.value): out.append((h, p.value, t.value, k.value))
            return True
        self.u.EnumWindows(each, 0)
        return out
    def pids(self): return [int(x) for x in re.findall(r'"quillfold\.exe","(\d+)"', run("tasklist", "/FI", "IMAGENAME eq quillfold.exe", "/FO", "CSV", "/NH").stdout.decode(errors="replace"))]
    @property
    def pid(self): return (self.pids() or [0])[0]
    @property
    def hwnd(self):
        mine = set(self.pids())
        w = self.windows(lambda p, t, k: p in mine and "Quillfold" in t)
        return w[0][0] if w else 0
    def start(self, *files, **env): subprocess.Popen([str(self.app), *map(str, files)], env={**os.environ, **env})
    again = start
    def kill(self):
        for p in self.pids(): run("taskkill", "/F", "/PID", p)
    def front(self):
        # Only a program that has just had a key may put another window in front.
        h = self.hwnd
        if self.u.GetForegroundWindow() != h: self._vk(0x12, True); self.u.SetForegroundWindow(h); self._vk(0x12, False); time.sleep(0.4)
    def _client(self, h):
        r, p = self.w.RECT(), self.w.POINT(0, 0)
        self.u.GetClientRect(h, self.c.byref(r)); self.u.ClientToScreen(h, self.c.byref(p))
        return p.x, p.y, r.right, r.bottom
    def frame(self): return self._client(self.hwnd) if self.hwnd else None
    def _uia(self, h, name=None):
        r = run("powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", HERE / "find.ps1", "-Window", h, *(["-Name", name] if name else []), timeout=90)
        if r.returncode: print("find:", r.stderr.decode(errors="replace")[:500], flush=True)
        return r.stdout.decode("utf-8", errors="replace")
    def find(self, name, h=None): return things(self._uia(h or self.hwnd, name))
    def tree(self, h=None): return self._uia(h or self.hwnd)
    def click(self, x, y, how="left"):
        down, up = (8, 16) if how == "right" else (2, 4)
        self._mouse(1, x, y); time.sleep(0.08)
        for _ in range(2 if how == "double" else 1): self._mouse(down); time.sleep(0.03); self._mouse(up); time.sleep(0.05)
    def drag(self, x, y, x2, y2):
        self._mouse(1, x, y); time.sleep(0.08); self._mouse(2); time.sleep(0.25)
        for k in range(1, 31): self._mouse(1, x + (x2 - x) * k / 30, y + (y2 - y) * k / 30); time.sleep(0.015)
        time.sleep(0.4); self._mouse(4)
    def wheel(self, x, y, lines):
        self._mouse(1, x, y); time.sleep(0.08)
        # Three lines are one notch of a wheel.
        for _ in range(max(1, round(abs(lines) / 3))): self._send(mouse=self.Mouse(0, 0, (120 if lines > 0 else -120) & 0xFFFFFFFF, 0x800, 0, 0)); time.sleep(0.06)
    def key(self, k):
        codes = [self.VK.get(p) or ord(p.upper()) for p in k.replace("mod", "ctrl").split("+")]
        for c in codes: self._vk(c, True)
        for c in reversed(codes): self._vk(c, False)
    def type(self, t):
        for ch in t:
            v = self.u.VkKeyScanW(self.w.WCHAR(ch)) & 0xFFFF
            if v == 0xFFFF or v >> 9:
                for up in (0, 2): self._send(key=self.Key(0, ord(ch), 4 | up, 0, 0))
            else:
                if v >> 8 & 1: self._vk(0x10, True)
                self._vk(v & 255, True); self._vk(v & 255, False)
                if v >> 8 & 1: self._vk(0x10, False)
            time.sleep(0.015)
    def menu(self, menu, entry):
        """Opens a menu of the window with the mouse and chooses an entry."""
        def at(m, name, owner):
            names = []
            for i in range(self.u.GetMenuItemCount(m)):
                b = self.c.create_unicode_buffer(200); self.u.GetMenuStringW(m, i, b, 200, 0x400)
                names.append(b.value)
                if b.value.replace("&", "").split("\t")[0] == name:
                    r = self.w.RECT()
                    if not self.u.GetMenuItemRect(owner, m, i, self.c.byref(r)): raise RuntimeError(f"no place for {name}")
                    return i, ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
            raise RuntimeError(f"no {name} in {names}")
        bar = self.u.GetMenu(self.hwnd)
        if not bar: raise RuntimeError("the window has no menu bar")
        i, p = at(bar, menu, self.hwnd)
        self.click(*p); time.sleep(0.8)
        _, p = at(self.u.GetSubMenu(bar, i), entry, None)
        self.click(*p)
    def shot(self, to):
        from PIL import ImageGrab
        im = ImageGrab.grab().convert("RGB"); im.save(to)
        return im
    def clip(self): return run("powershell", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; [Console]::Out.Write((Get-Clipboard -Raw))").stdout.decode("utf-8").replace("\r\n", "\n")
    def setclip(self, t): subprocess.run(["powershell", "-NoProfile", "-Command", "Set-Clipboard -Value $env:WORDS"], env={**os.environ, "WORDS": t}, check=True)
    def save_as(self, path):
        time.sleep(2.5)
        self.key("ctrl+a"); self.type(str(path)); time.sleep(0.5); self.key("enter"); time.sleep(1.5)
    def folder(self, at):
        subprocess.Popen(["explorer.exe", str(at)])
        w = until(lambda: self.windows(lambda p, t, k: k == "CabinetWClass"), 20)
        if not w: raise RuntimeError("no window of a folder")
        time.sleep(2)
        h = w[0][0]
        self.u.MoveWindow(h, 0, 0, 760, 520, True); time.sleep(1.5)
        r = self.w.RECT(); self.u.GetWindowRect(h, self.c.byref(r))
        return lambda name: self.find(name, h), (r.left, r.top, r.right - r.left, r.bottom - r.top)


def computer(app, work): return (Mac if sys.platform == "darwin" else Windows)(app, work)
