#!/usr/bin/env python3
"""Uses the installed app as a person does, with the mouse, the keyboard and the clipboard of the computer.

  real.py APP FOLDER [PART …]

What comes out is judged by the saved files (poppler) and by the clipboard as another program sees it. FOLDER gets a
picture of every step, the files, and results.json. A part that fails does not stop the others."""
import functools, http.server, json, shutil, sys, threading, time, traceback
from pathlib import Path
from PIL import Image
import look
from hands import computer, until

APP, OUT = sys.argv[1], Path(sys.argv[2]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
pc = computer(APP, OUT)
results, now, shots = [], "", 0

def ok(what, good, info=""):
    results.append({"part": now, "what": what, "ok": bool(good), "info": str(info)[:600]})
    print("  ok  " if good else "  FAIL", what, f"— {info}" if info != "" and not good else "", flush=True)
    (OUT / "results.json").write_text(json.dumps(results, indent=1))
    return bool(good)
def note(what): print("      ", what, flush=True); results.append({"part": now, "note": what})
def shot(name):
    global shots
    shots += 1
    return pc.shot(OUT / f"{shots:02}-{now}-{name}.png")

# ---- The window

def fresh(*files, keep=False):
    """Starts the app anew. Unsaved work of the part before is thrown away."""
    pc.kill(); until(lambda: not pc.pids(), 10)
    if not keep: shutil.rmtree(pc.data / "Unsaved", ignore_errors=True)
    began = time.time()
    pc.start(*files)
    if files: opened(files[-1])
    # A question at the start hides all else.
    else: until(lambda: pc.find("Search tools or the document") or pc.find("Unsaved work was found"), 60)
    note(f"started after {time.time() - began:.1f} s")
    pc.front(); time.sleep(0.8)
def opened(path): return until(lambda: pc.find(f"Close {Path(path).name}"), 60) or note(f"{Path(path).name} does not show")
def press(name, how="left", kind=None, seconds=8):
    """Presses what has this name."""
    def look_():
        all_ = [t for t in pc.find(name) if t.on and t.w > 1 and t.h > 1 and (not kind or kind.lower() in t.kind.lower())]
        # The button, not the words in it.
        return sorted(all_, key=lambda t: ("text" in t.kind.lower(), -t.w * t.h))
    t = until(look_, seconds)
    if not t: raise RuntimeError(f"nothing is called “{name}”")
    pc.click(*t[0].middle, how); time.sleep(0.6)
def tool(name):
    """Chooses a tool in the search field of the top row."""
    press("Search tools or the document"); pc.type(name); time.sleep(0.9); pc.key("enter"); time.sleep(1.2)
def objects():
    """Things as a whole can be chosen. The tool has a menu, whose first entry is everything."""
    tool("Edit objects"); pc.key("enter"); time.sleep(0.8)
def key(*keys):
    for k in keys: pc.key(k); time.sleep(0.5)
def there(name, seconds=6): return until(lambda: pc.find(name), seconds)
def saved(path):
    was = Path(path).stat().st_mtime_ns
    key("mod+s")
    return until(lambda: Path(path).stat().st_mtime_ns != was, 10) or note("nothing was saved")

class Sheet:
    """Where the page is on the screen. Found by the square, which has not been moved yet. The panel of a tool makes the page
    smaller, so the tool comes first."""
    def __init__(self, exact=False):
        p = until(self._seen, 15, 0.7)
        if not p: raise RuntimeError("the page cannot be seen")
        x, y, w, _ = look.SQUARE
        self.k = self._width(p) / look.W if exact else (p[2] - p[0]) / w
        self.x, self.y = p[0] - x * self.k, p[1] - y * self.k
    def _width(self, p):
        """How wide the page is, along a row above the square. The square is so small that one dot more makes everything one
        or two per cent too large, which is too much where places on the page are compared."""
        im = Image.open(OUT / "now.png").convert("RGB"); s = im.width / pc.width
        y = round((p[1] - (p[2] - p[0]) / 10) * s); left = right = round((p[0] + p[2]) / 2 * s)
        while left > 0 and im.getpixel((left - 1, y)) == (255, 255, 255): left -= 1
        while right < im.width and im.getpixel((right, y)) == (255, 255, 255): right += 1
        return (right - left) / s
    def _area(self, im):
        x, y, w, h = pc.frame()
        s = im.width / pc.width
        # The page, without the panels beside it, which have colours too.
        return [v * s for v in (x + 288, y + 195, x + w - 272, y + h - 32)], s
    def _seen(self, hue=look.PINK):
        im = pc.shot(OUT / "now.png")
        area, s = self._area(im)
        p = look.patch(im, hue, area)
        return p and [v / s for v in p[:4]]
    def seen(self, hue=look.PINK):
        """Where a colour is, in points of the page: left, top, right, bottom."""
        p = self._seen(hue)
        return p and [round((v - o) / self.k, 1) for v, o in zip(p, (self.x, self.y, self.x, self.y))]
    def at(self, x, y): return self.x + x * self.k, self.y + y * self.k
    def click(self, x, y, how="left"): pc.click(*self.at(x, y), how); time.sleep(0.7)
    def word(self, new):
        """Marks the first word of the line as a person does, copies it and types another one. On Windows the gap after it is marked too."""
        self.click(FIRST, LINE); self.click(FIRST, LINE, "double"); key("mod+c")
        self.gap = " " if pc.clip().endswith(" ") else ""
        if new: pc.type(new + self.gap)
MIDDLE = (100, 100)
EMPTY = (520, 330)
LINE = 235  # The words, from the top.
FIRST = 60 + 379 * look.FIRST

def close(a, b, d=3): return a is not None and b is not None and all(abs(p - q) <= d for p, q in zip(a, b))
def grown(s, n):
    """The square, and copies of it that lie further right and down."""
    x, y, w, h = look.SQUARE
    want = [x, y, x + w + 12 * n, y + h + 12 * n]
    got = until(lambda: (g := s.seen()) and close(g, want) and g, 4) or s.seen()
    return close(got, want), f"seen {got}, wanted {want}"

# ---- The parts

PARTS = {}
def part(f): PARTS[f.__name__] = f; return f
def file(name, **k): return look.make(OUT / f"{name}.pdf", **k)

@part
def page_text():
    f = file("copytext"); fresh(f); tool("Select"); s = Sheet(); shot("open")
    pc.setclip("something older")
    pc.drag(*s.at(56, LINE), *s.at(460, LINE)); time.sleep(0.8); shot("marked")
    key("mod+c"); time.sleep(0.5)
    ok("words of the page are copied by key", pc.clip().strip() == look.WORDS, repr(pc.clip()))
    pc.setclip("something older")
    try: press("Copy", kind="button"); ok("words of the page are copied by the button beside them", pc.clip().strip() == look.WORDS, repr(pc.clip()))
    except RuntimeError as e: ok("words of the page are copied by the button beside them", False, e)
    pc.setclip("something older"); pc.menu("Edit", "Copy"); time.sleep(0.6)
    ok("words of the page are copied by the menu bar", pc.clip().strip() == look.WORDS, repr(pc.clip()))

@part
def clipboard():
    f = file("clipboard"); fresh(f); objects(); s = Sheet()
    pc.setclip("something older"); s.click(*EMPTY); key("mod+c"); time.sleep(0.6)
    ok("copying nothing leaves the clipboard as it was", pc.clip().strip() == "something older", repr(pc.clip()))
    pc.setclip("something older"); s.click(*MIDDLE); shot("chosen")
    key("mod+c"); time.sleep(0.6)
    ok("a copied drawing puts older words away", pc.clip().strip() == "", repr(pc.clip()))
    key("mod+v"); time.sleep(1.5); shot("pasted")
    ok("key, key: a second one appears", *grown(s, 1))
    s.click(*MIDDLE, "right"); shot("menu")
    first, last = ([t for t in there(n) if "menu" in t.kind.lower()] for n in ("Cut", "Delete"))
    ok("the menu is as high as its entries need", first and last and last[0].y - first[0].y < 420, (first, last))
    press("Copy", kind="menu"); key("mod+v"); time.sleep(1.5); shot("pasted-from-menu")
    ok("menu, key: a third one appears", *grown(s, 2))
    ok("no window asks what to do", not pc.find("Put on This Page"))
    saved(f); a = look.square(f)
    note(f"pink in the file: {a}"); ok("both copies are in the file", a and a[4] > 80 * 80 + 2 * 1500, a)
    before = s.seen()

    # Somebody copies words elsewhere in between.
    pc.setclip("Words from elsewhere"); s.click(*EMPTY); key("mod+v"); time.sleep(1.2); shot("newer-words")
    ok("newer words open the window for them", there("Put on This Page") and there("Words from elsewhere"))
    key("esc"); time.sleep(0.8)
    ok("and no drawing is pasted", close(s.seen(), before), f"{s.seen()} was {before}")
    press("Paste what was copied in Quillfold"); time.sleep(1.2); shot("pasted-by-button")
    ok("the button still pastes the drawing", not close(s.seen(), before), f"{s.seen()} was {before}")
    # A browser would now load its page anew.
    before = s.seen(); key("mod+r"); time.sleep(2); ok("the window is not loaded anew", close(s.seen(), before))
    x, y, w, _ = pc.frame(); pc.click(x + w / 2, y + 170, "right"); time.sleep(0.6); shot("no-menu-of-the-browser"); key("esc")

@part
def boxes():
    f = file("boxes"); fresh(f); objects(); s = Sheet()
    pc.setclip("Older words from elsewhere"); s.click(FIRST, LINE, "right"); shot("menu")
    press("Copy", kind="menu"); time.sleep(0.5)
    ok("a box copied by the menu gives its words to other programs", pc.clip().strip() == look.WORDS, repr(pc.clip()))
    s.click(*EMPTY); key("mod+v"); time.sleep(1.5); shot("pasted")
    ok("no window asks what to do", not pc.find("Put on This Page"))
    saved(f); ok("the box is in the file twice", look.text(f, "-raw").count(look.WORDS) == 2, look.text(f, "-raw"))
    s.click(*MIDDLE); key("mod+x"); time.sleep(1.2); shot("cut")
    ok("cut takes the drawing away", s.seen() is None, s.seen())
    key("mod+v"); time.sleep(1.2); ok("and paste brings it back", s.seen() is not None)

@part
def words():
    f = file("words"); fresh(f); tool("Edit text"); s = Sheet()
    s.word(""); shot("word-marked"); ok("a word is copied out of open text", pc.clip().strip() == "Marigold", repr(pc.clip()))
    pc.type("Lavender" + s.gap); time.sleep(0.6); shot("typed"); saved(f); time.sleep(0.5)
    want = look.WORDS.replace("Marigold", "Lavender")
    ok("the word is in the file after the key for saving", want in look.text(f), look.text(f))
    key("mod+w"); ok("the document closes", until(lambda: not pc.find(f"Close {f.name}"), 6)); shot("closed")
    pc.again(f); opened(f); time.sleep(1.5); shot("open-again")
    tool("Edit text"); s = Sheet(); s.word("")
    ok("opened again, it has the new word", pc.clip().strip() == "Lavender", repr(pc.clip()))
    # What somebody copied elsewhere goes into the text.
    pc.setclip("Rosemary"); key("mod+v"); pc.type(s.gap); key("mod+enter"); time.sleep(1); saved(f)
    pasted = want.replace("Lavender", "Rosemary")
    ok("a word from another program is pasted into the text", pasted in look.text(f), look.text(f))
    def step(name, do, wanted):
        try: do()
        except RuntimeError as e: return ok(name, False, e)
        time.sleep(1.2); saved(f); ok(name, wanted in look.text(f), look.text(f))
    step("undo by the menu bar", lambda: pc.menu("Edit", "Undo"), want); shot("undone")
    step("redo by the menu bar", lambda: pc.menu("Edit", "Redo"), pasted)
    step("undo by key", lambda: key("mod+z"), want)
    step("redo by key", lambda: key("cmd+shift+z" if pc.mod == "cmd" else "ctrl+y"), pasted)
    tool("Edit text"); s.click(FIRST, LINE); key("end"); pc.type(" now"); key("mod+z"); shot("undone-in-text"); key("mod+enter"); time.sleep(0.8)
    saved(f); note(f"after undo while the text is open: {look.text(f)}")

@part
def drawing():
    """Lines that follow the mouse: the pen, an arrow and a signature. Judged by the saved file."""
    from pypdf import PdfReader
    f = file("drawing"); fresh(f)
    def marks(kind):
        saved(f); page = PdfReader(f).pages[0]; high = float(page.mediabox.height)
        found = [a for a in (r.get_object() for r in page.get("/Annots") or []) if a["/Subtype"] == kind]
        flat = lambda l: [(float(x), high - float(y)) for x, y in zip(l[::2], l[1::2])]
        return [[flat(l) for l in a["/InkList"]] if kind == "/Ink" else [flat(a["/L"])] for a in found]
    def follows(line, a, b): return len(line) > 5 and close(line[0], a, 4) and close(line[-1], b, 4)
    a, b, c = (300, 80), (480, 160), (480, 90)
    tool("Pen"); s = Sheet(exact=True); pc.drag(*s.at(*a), *s.at(*b)); time.sleep(1.2); shot("pen")
    got = marks("/Ink"); ok("the pen follows the mouse", len(got) == 1 and follows(got[0][0], a, b), [[l[0], l[-1], len(l)] for i in got for l in i])
    tool("Arrow"); s = Sheet(exact=True); pc.drag(*s.at(*a), *s.at(*c)); time.sleep(1.2); pc.click(*s.at(520, 200)); time.sleep(0.6); shot("arrow")
    got = marks("/Line"); ok("an arrow ends where the mouse lets go", len(got) == 1 and close(got[0][0][0], a, 4) and close(got[0][0][1], c, 4), got)
    tool("Sign"); shot("pad"); pad = there("Draw your signature here")
    if not pad: return ok("the pad for a signature is there", False)
    t = pad[0]; at = lambda x, y: (t.x + t.w * x, t.y + t.h * y)
    pc.drag(*at(.1, .7), *at(.5, .2)); time.sleep(0.4); pc.drag(*at(.5, .7), *at(.9, .3)); time.sleep(0.4); shot("signature")
    press("Use Signature"); time.sleep(0.8); press("Place here"); time.sleep(1.5); shot("signed")
    got = [i for i in marks("/Ink") if len(i) == 2]
    lines = [[round(l[-1][0] - l[0][0]), round(l[-1][1] - l[0][1]), len(l)] for i in got for l in i]
    ok("a signature is drawn with the mouse", len(lines) == 2 and all(x > 20 and y < -5 and n > 5 for x, y, n in lines), lines)

@part
def copied_comments():
    """Comments go by the real clipboard, and what another program puts there later is newer. Judged by the saved file."""
    from pypdf import PdfReader
    f = file("copied"); fresh(f)
    def lines(): return sum(a.get_object()["/Subtype"] == "/Line" for a in PdfReader(f).pages[0].get("/Annots") or [])
    pc.setclip("Older words"); tool("Arrow"); s = Sheet(exact=True); pc.drag(*s.at(300, 80), *s.at(480, 90)); time.sleep(1.2)
    tool("Select"); s = Sheet(exact=True); pc.click(*s.at(390, 85)); time.sleep(0.8); shot("chosen")
    key("mod+c"); time.sleep(0.6); key("mod+v"); time.sleep(1.2); shot("pasted")
    saved(f); ok("a comment is copied and pasted by key", lines() == 2 and not pc.find("New Document"), lines())
    pc.setclip("Words of another program"); key("esc"); key("mod+v"); time.sleep(1.2); shot("newer")
    ok("newer words of another program are not taken for the comment", there("New Document")); key("esc"); time.sleep(0.5)
    # A change makes sure that there is something to save.
    tool("Arrow"); s = Sheet(exact=True); pc.drag(*s.at(300, 330), *s.at(480, 340)); time.sleep(1.2); saved(f)
    ok("and nothing was put on the page but the next arrow", lines() == 3, lines())

@part
def crash():
    f = file("crash"); fresh(f); tool("Edit text"); s = Sheet()
    s.word("Lavender"); key("mod+enter")
    began = time.time()
    kept = until(lambda: list((pc.data / "Unsaved").glob("*/*.pdf")), 60)
    ok("a copy is kept while one pauses", kept, list((pc.data / "Unsaved").glob("**/*")))
    note(f"the first copy was there {time.time() - began:.1f} s after the change"); time.sleep(1); shot("before")
    ok("the file itself is untouched", look.WORDS in look.text(f), look.text(f))
    fresh(keep=True); time.sleep(1.5); shot("offered")
    ok("the work is offered at the next start", there("Unsaved work was found", 15))
    key("enter"); opened(f); time.sleep(1.5); shot("back")
    saved(f); ok("it comes back and can be saved", "Lavender keeps" in look.text(f), look.text(f))
    fresh(keep=True); time.sleep(2); shot("after")
    ok("it is not offered once more", not pc.find("Unsaved work was found"))

@part
def last_time():
    a, b = file("one"), file("two", words="Two keeps the garden"); fresh(a); pc.again(b); opened(b); time.sleep(1); shot("both")
    ok("a second file opens in the same window", pc.find("Close one.pdf") and len(pc.pids()) == 1, pc.pids())
    key("mod+q"); ok("the app ends by key", until(lambda: not pc.pids(), 10), pc.pids())
    fresh(); ok("the documents of last time are open again", there("Close one.pdf", 15) and there("Close two.pdf")); time.sleep(1); shot("again")

@part
def settings():
    fresh(file("settings")); press("Print", "right"); shot("menu-of-a-button")
    ok("a right click on a button opens its menu", there("Change the quick bar…")); key("esc"); key("mod+,"); shot("window")
    ok("the settings open by key", there("When the app starts"))
    press("Keyboard"); press("Search commands or keys"); pc.type("shortcuts"); time.sleep(0.6); shot("keys")
    press("Keys for Shortcuts"); key("mod+shift+k"); time.sleep(0.5); shot("own-key"); key("esc"); time.sleep(0.6)
    key("mod+shift+k"); ok("an own key works", there("Keyboard shortcuts")); shot("own-key-used"); key("esc")
    key("mod+q"); until(lambda: not pc.pids(), 10); fresh(OUT / "settings.pdf")
    key("mod+shift+k"); ok("also after the next start", there("Keyboard shortcuts")); key("esc")

@part
def dropped():
    place = OUT / "drop"; place.mkdir(exist_ok=True)
    f = look.make(place / "dropped.pdf"); fresh(file("under"))
    find, (fx, fy, fw, fh) = pc.folder(place); shot("folder")
    icon = until(lambda: find("dropped.pdf") or find("dropped"), 10)
    if not icon: return ok("the file is in the window of its folder", False)
    x, y, w, h = pc.frame()
    spots = [(x + w * i / 10, y + h * j / 10) for i in range(9, 2, -1) for j in range(5, 9)]
    to = next(p for p in spots if not (fx - 10 <= p[0] <= fx + fw + 10 and fy - 10 <= p[1] <= fy + fh + 10))
    pc.drag(*icon[0].middle, *to); shot("dropped")
    ok("a file dragged onto the window opens", there(f"Close {f.name}", 15))

@part
def printing():
    f = file("print"); fresh(f); key("mod+p"); time.sleep(2); shot("window")
    ok("the print window opens by key", there("Printer"))
    if not pc.find("Save…"):
        # There is a printer. The sheets are to go into a file.
        key("shift+tab"); pc.type("Save"); time.sleep(0.8); shot("to-a-file")
    press("Save…"); to = OUT / "sheets.pdf"; time.sleep(1); shot("where"); pc.save_as(to)
    done = until(to.exists, 15); time.sleep(1); shot("done")
    ok("the sheets are saved as a PDF", done and look.WORDS in look.text(to), done and look.text(to))

@part
def web():
    site = OUT / "site"; site.mkdir(exist_ok=True)
    (site / "index.html").write_text("<!doctype html><title>Lighthouse log</title><h1 style='color:#f0f'>Lighthouse log</h1>" + "".join(f"<p>Night {n}: the lamp was lit at dusk and the sea was calm.</p>" for n in range(1, 61)))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 8123), functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(site)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    fresh(); tool("Web page"); shot("window"); pc.type("http://localhost:8123/"); time.sleep(0.4); key("enter"); time.sleep(1.5); shot("own-network")
    press("Open It"); done = there("Close Lighthouse log.pdf", 40); time.sleep(1); shot("done")
    ok("the web page is open as a PDF", done)
    to = OUT / "web.pdf"; key("mod+s"); pc.save_as(to); until(to.exists, 15)
    ok("it can be saved, with all its text", to.exists() and "Night 60" in look.text(to) and "Lighthouse log" in look.text(to), to.exists() and look.text(to)[:300])
    server.shutdown()

@part
def models():
    """3D models: seen, turned, brought nearer and closed. Judged by the dots on the screen."""
    from3d = Path(__file__).parents[1] / "tests-pdf/3d"
    # What must be seen at first, and after turning. The corners of the first box are green, blue and black. (The program that made
    # it has swapped the red and the blue of its text.) The second one is lit from the front, and glows by itself.
    all_ = [("Coloured box", from3d / "box_vertex_color.u3d", (200, 20, 392, 190), [look.GREEN], [look.GREEN, look.BLUE]),
            ("Orange box", from3d / "box.u3d", (200, 262, 392, 124), [(255, 228, 173)], [(242, 184, 144)])]
    f = file("models", models=[m[:3] for m in all_]); fresh(f); tool("Select")
    for name, _, (x, y, w, h), front, sides in all_:
        s = Sheet(); a, b = s.at(x + 6, y + 6), s.at(x + w - 6, y + h - 6)
        def see(what):
            im = shot(f"{name.split()[0].lower()}-{what}"); k = im.width / pc.width
            return im.crop([round(v * k) for v in (*a, *b)])
        press(f"Open the 3D model: {name}")
        shut = until(lambda: pc.find("Close the 3D model") or pc.find(NO_3D), 20)
        if not shut or shut[0].name.startswith(NO_3D):
            see("not-opened")
            # Without a graphics card there may be no 3D here. Then the window has to say so.
            ok(f"{name}: it opens, or the window says why not", shut, "nothing was said"); note(f"{name}: no 3D on this computer")
            continue
        # The buttons lie on the picture.
        if shut[0].y > (a[1] + b[1]) / 2: b = (b[0], min(b[1], shut[0].y - 8))
        else: a = (a[0], max(a[1], shut[0].y + shut[0].h + 8))
        time.sleep(1.5); first = see("open"); time.sleep(1); still = see("still")
        ok(f"{name}: its colours are there", all(look.share(first, c) > 0.05 for c in front), [look.share(first, c) for c in front])
        ok(f"{name}: it stands still", look.changed(first, still) < 0.002, look.changed(first, still))
        c = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
        pc.drag(*c, c[0] + 90, c[1] + 25); time.sleep(0.8); turned = see("turned")
        ok(f"{name}: dragging turns it", look.changed(first, turned) > 0.03 and all(look.share(turned, c) > 0.05 for c in sides), f"{look.changed(first, turned):.3f} is new, {[look.share(turned, c) for c in sides]}")
        pc.wheel(*c, -9); time.sleep(0.8); far = see("wheel"); p, q = look.inked(turned), look.inked(far)
        ok(f"{name}: the wheel makes it smaller", p and q and q[1] < p[1] * 0.85, f"{p} then {q}")
        pc.wheel(*c, 9); time.sleep(0.8); back = see("wheel-back")
        ok(f"{name}: and as large as before", look.changed(turned, back) < 0.03, look.changed(turned, back))
        press("Show it as at first"); time.sleep(0.6); again = see("as-at-first")
        ok(f"{name}: it can be shown as at first", look.changed(first, again) < 0.01, look.changed(first, again))
        press("Close the 3D model"); time.sleep(0.8); see("closed")
        ok(f"{name}: it closes", not pc.find("Close the 3D model"))
NO_3D = "This window cannot draw 3D models on this computer. The picture stays on the page."

# ---- All of them

def main():
    global now
    for name in sys.argv[3:] or PARTS:
        now = name
        print(f"\n{name}", flush=True)
        try:
            PARTS[name]()
        except Exception as e:
            traceback.print_exc()
            ok("the part came to its end", False, f"{type(e).__name__}: {e}")
            try: shot("stopped"); (OUT / f"{name}-tree.txt").write_text(pc.tree(), encoding="utf-8")
            except Exception as e2: note(f"no picture: {e2}")
    pc.kill()
    bad = [r for r in results if r.get("ok") is False]
    print(f"\n{sum(r.get('ok') is True for r in results)} ok, {len(bad)} failed")
    for r in bad: print(f"  {r['part']}: {r['what']}: {r['info']}")
    return bool(bad)

if __name__ == "__main__": sys.exit(main())
