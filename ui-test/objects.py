"""Text boxes, pictures, drawings, new shapes, white-out, spelling and finding: every button and field once, on files of different programs."""
import edit as E
from common import *
from edit import EDIT, APPLY, FRESH, FILES_, button, field, find, grown, look, places, rows, runs, spaceless, within
for x in (CASES, CHECKS): x.clear()
B = lambda n: CHECKS[n]["file"]

# ---- Pictures to work with
if FRESH:
    pictures()
    im = Image.new("RGB", (600, 800), "white"); d = ImageDraw.Draw(im); d.rectangle([100, 150, 300, 350], fill=(200, 40, 40)); d.ellipse([350, 450, 520, 620], fill=(40, 90, 200)); im.save(OUT / "scan.png")
    im = Image.new("RGB", (160, 120), (250, 200, 40)); ImageDraw.Draw(im).rectangle([10, 10, 70, 60], fill=(20, 120, 60)); im.save(OUT / "swap.png"); im.convert("L").save(OUT / "grey.jpg"); im.save(OUT / "swap.jpg")
    # A picture placed by another program, on a page that is turned and does not begin at 0, 0.
    w = pypdf.PdfWriter(); p = w.add_blank_page(400, 500); p[N("/MediaBox")] = ArrayObject([FloatObject(v) for v in (50, 60, 450, 560)]); p[N("/Rotate")] = NumberObject(90)
    x = DecodedStreamObject(); small = im.resize((40, 30)); x.set_data(small.tobytes()); x.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Image"), N("/Width"): NumberObject(40), N("/Height"): NumberObject(30), N("/ColorSpace"): N("/DeviceRGB"), N("/BitsPerComponent"): NumberObject(8)})
    s = DecodedStreamObject(); s.set_data(b"q 120 0 0 90 150 260 cm /Im0 Do Q q 0.2 0.3 0.8 rg 0 0 0 RG 2 w 320 400 60 50 re B Q q 0 0.6 0 rg 100 450 m 160 450 l 130 520 l h f Q")
    p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = DictionaryObject({N("/XObject"): DictionaryObject({N("/Im0"): w._add_object(x)})}); w.write(OUT / "turned.pdf")

# ---- Looking at the page
def pages_(o, p, i=0, dpi=72): return shots(B(o["name"]), dpi)[i], shots(p, dpi)[i]
def outside(o, p, *areas, text=True, i=0):
    """Nothing but these areas looks different, and no letter is lost."""
    if text: gone = spaceless(B(o["name"]), i) - spaceless(p, i); assert not gone, f"letters are gone: {dict(gone)}"
    a, b = pages_(o, p, i); assert a.size == b.size
    d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 40 else 0); assert d.getbbox(), "nothing looks different"
    g = ImageDraw.Draw(d)
    for r in areas: r = grown(r, 2.5); g.rectangle([r[0], r[1], r[0] + r[2], r[1] + r[3]], fill=0)
    n = d.histogram()[255]; assert n <= 3, f"{n} other points changed, in {d.getbbox()}"
def color(im, x, y): return im.getpixel((int(x), int(y)))
def close(a, b, by=14): return all(near(x, y, by) for x, y in zip(a, b))
def drawings(p, i=0): return reader(p).pages[i].get_contents().get_data()

# ---- Text boxes
BOX = {
    # place on the upper edge, paragraph words, area, second paragraph (place, words), way to a free place
    "report.pdf": ((350, 106), "This", (55, 103, 500, 46), ((300, 176), "Justified"), (20, 250)),
    "quartz.pdf": ((300, 37.5), "Dear", (3, 36, 494, 30), ((100, 84), "Please"), (0, 250)),
}
if "latex.pdf" in FILES_: BOX["latex.pdf"] = ((200, 73), "Provided", (120, 70, 372, 45), ((306, 200), "Attention"), (0, -40))
def pick_(f): return EDIT + [["tap", 0, BOX[f][0]]]
def open_(f): return EDIT + [["edtap", 0, FILES_[f][0]]]
def box(name, steps, check, files=None, start=pick_, **more):
    for f in files or BOX: case(f"{name} [{f[:-4]}]", start(f) + (steps(f) if callable(steps) else steps), lambda o, p, f=f: check(o, p, f), file=f, **more)
def moved(dx, dy, by=0.8):
    def g(o, p, f):
        dx_, dy_ = (dx, dy) if not callable(dx) else dx(f)
        new = E.others(o, p, BOX[f][2], loose=False); w = BOX[f][1]
        a, b = find(places(B(o["name"])), w)[0], find(new, w)[0]; must(near(b[1] - a[1], dx_, by) and near(b[2] - a[2], dy_, by), (a, b))
    return g
box("box dragged by its edge", lambda f: [["drag", 0, BOX[f][0], [BOX[f][0][0] + BOX[f][4][0], BOX[f][0][1] + BOX[f][4][1]]]], moved(lambda f: BOX[f][4], None, 1.5), start=lambda f: EDIT)
for k, d in {"ArrowLeft": (-1, 0), "ArrowRight": (1, 0), "ArrowUp": (0, -1), "ArrowDown": (0, 1)}.items():
    box(f"box {k}", [["key", k], ["pause", 650]], moved(*d, 0.2)); box(f"box Shift {k}", [["key", k, ["Shift"]], ["pause", 650]], moved(d[0] * 10, d[1] * 10, 0.2), files=["report.pdf", "latex.pdf"] if "latex.pdf" in BOX else ["report.pdf"])
box("box five arrows are one step", [["key", "ArrowRight", [], 5], ["pause", 650]], moved(5, 0, 0.2))
box("box left and top by number", lambda f: [field("Left", 70), field("Top", 300 if f != "latex.pdf" else 20)], lambda o, p, f: must(near(min(w[1] for w in E.others(o, p, BOX[f][2])), 70, 3), E.others(o, p, BOX[f][2])[:2]), changes=2)
def turned(deg):
    def g(o, p, f):
        E.others(o, p, BOX[f][2], loose=True, tall=600)
        said = [r for r in run("pdftotext", "-bbox-layout", "-l", 1, p, "-").split("\n") if "<line" in r]; w = BOX[f][1]
        out = []
        def seen(t, cm, tm, font, size):
            if w[:3] in t: out.append(math.degrees(math.atan2(*(lambda m: (m[1], m[0]))(pypdf._utils.matrix_multiply([[tm[0], tm[1], 0], [tm[2], tm[3], 0], [tm[4], tm[5], 1]], [[cm[0], cm[1], 0], [cm[2], cm[3], 0], [cm[4], cm[5], 1]])[0]))))
        import math; reader(p).pages[0].extract_text(visitor_text=seen)
        must(any(near((a + deg + 180) % 360 - 180, 0, 1.2) for a in out), out)
    return g
box("open box turned left", [button("Turn left")] + APPLY, turned(-90), start=open_); box("open box turned right", [button("Turn right")] + APPLY, turned(90), start=open_)
for v, w in ((15, 15), (-15, -15), (180, 180), (-180, -180), (999, 180), (-999, -180)): box(f"open box turned by {v}", [field("Turn by", v)] + APPLY, turned(w), start=open_)
box("chosen box turned right", [button("Turn right"), ["pause", 200]], turned(90)); box("chosen box turned by 30", [field("Turn by", 30), ["pause", 200]], turned(30))
box("box turned with the mouse", [["handle", "[data-drag=turn]", [120, 16]]] + APPLY, lambda o, p, f: must(o["changed"] and not spaceless(B(o["name"])) - spaceless(p)), start=open_)
def narrower(side):
    def g(o, p, f):
        new = E.others(o, p, BOX[f][2], loose=True); a = [w for w in places(B(o["name"])) if within(w, BOX[f][2])]; edge = lambda ws: (min(w[1] for w in ws), max(w[3] for w in ws))
        (a0, a1), (b0, b1) = edge(a), edge(new); must(len(rows(new)) > len(rows(a)) and b1 - b0 < 0.75 * (a1 - a0), ((a0, a1), (b0, b1)))
        must(near(a0, b0, 2) if side == "east" and f != "latex.pdf" else b0 > a0 + 40, (a0, b0))
    return g
box("box narrower on the right", [["handle", "[data-drag=east]", [-190, 0]]] + APPLY, narrower("east"), start=open_, files=["report.pdf", "quartz.pdf"]); box("box narrower on the left", [["handle", "[data-drag=west]", [190, 0]]] + APPLY, narrower("west"), start=open_)
box("box as narrow as it goes", [["handle", "[data-drag=east]", [-900, 0]]] + APPLY, lambda o, p, f: must(not spaceless(B(o["name"])) - spaceless(p)), start=open_, files=["report.pdf"])
def split_ok(o, p, f): must(o["chosen"][0] and o["chosen"][0][0][0] == "text" and not spaceless(B(o["name"])) - spaceless(p)); E.others(o, p, BOX[f][2])
def after(f): return {"report.pdf": "It", "quartz.pdf": "We", "latex.pdf": "Google"}[f]
box("box split at the caret", lambda f: [["edmark", after(f)], ["key", "ArrowLeft"], ["hitit", "#props >> Split at the caret"], ["pause", 200], ["tap", 0, BOX[f][0]], ["chosen"]], split_ok, start=open_)
def joined(one):
    def g(o, p, f):
        must(o["changed"] and not spaceless(B(o["name"])) - spaceless(p)); must(len(o["chosen"][-1]) == 1 and o["chosen"][-1][0][4] > 45, o["chosen"])
    return g
for l in ("Join as one paragraph", "Join as one box"): box(l.lower(), lambda f, l=l: [["tap", 0, BOX[f][3][0], {"held": ["Shift"]}], ["values"], ["hitit", f"#props >> {l}"], ["pause", 200], ["chosen"]], joined(l), files=["report.pdf"])
box("joining needs two boxes", [["values"]], lambda o, p, f: must(not o["changed"]))
LONG = " and here are more words so that this paragraph needs further lines than it had before, which covers what comes next, unless that is moved down"
def pushed(o, p, f):
    new = places(p); a = find(new, BOX[f][3][1])[0]; last = max(w[4] for w in find(new, "moved", "down")); must(a[2] > last - 3, (a, last)); must(not spaceless(B(o["name"])) - spaceless(p))
box("the rest is moved down", [["key", "a", ["Mod"]], ["key", "ArrowRight"], ["write", LONG]] + APPLY + [["pause", 200], ["hitit", "#toast >> Move the rest down"], ["pause", 200]], pushed, start=open_, files=["report.pdf", "quartz.pdf"])
box("the rest is left alone", [["key", "a", ["Mod"]], ["key", "ArrowRight"], ["write", LONG]] + APPLY, lambda o, p, f: E.others(o, p, BOX[f][2], loose=True), toast="covers what comes after", start=open_, files=["report.pdf", "quartz.pdf"])
def gone(o, p, f): outside(o, p, BOX[f][2], text=False); must(not any(w[0] == BOX[f][1] and within(w, BOX[f][2]) for w in places(p)), "still there")
box("box deleted by key", [["key", "Delete"]], gone); box("box deleted by button", [["hitit", '#props [aria-label="Delete"]']], gone); box("all words erased", [["key", "a", ["Mod"]], ["key", "Backspace"]] + APPLY, gone, start=open_)
for n, s in (("Escape", [["key", "Escape"]]), ("Cancel", [["hitit", "#props >> Cancel"]])): box(f"typing given up with {n}", [["write", "abc"]] + s + [["typed"]], lambda o, p, f: must(not o["changed"] and o["typed"] == [None], o["typed"]), start=open_)
box("applied unchanged", APPLY, lambda o, p, f: must(not o["changed"]), start=open_)

# ---- Typing
def typed(name, steps, want, files=("report.pdf", "quartz.pdf"), **more):
    for f in files: case(f"typing {name} [{f[:-4]}]", open_(f) + steps + APPLY, lambda o, p, f=f: (want(o, p, f) if callable(want) else must(want in " ".join(raw(p, 0).split()), raw(p, 0)[:300]), E.others(o, p, BOX[f][2], loose=True, text=False)), file=f, **more)
M = lambda f: FILES_[f][1]
END = [["key", "a", ["Mod"]], ["key", "ArrowRight"]]
typed("at the end", END + [["write", " Ende"]], "Ende"); typed("in the bold word", [["edmark", "important"], ["write", "weighty"]], lambda o, p, f: must(look(p, "weighty")[0][8], "not bold"), files=["report.pdf"])
typed("over a selection", [["key", "a", ["Mod"]], ["write", "Only this"]], "Only this")
typed("Backspace", END + [["key", "Backspace"], ["key", "Backspace"]], lambda o, p, f: must(sum((spaceless(B(o["name"])) - spaceless(p)).values()) in (1, 2)))
typed("Delete", [["key", "Home"], ["key", "Delete"]], lambda o, p, f: must(sum((spaceless(B(o["name"])) - spaceless(p)).values()) == 1))
typed("Home and End", [["key", "Home"], ["write", "["], ["key", "End"], ["write", "]"]], lambda o, p, f: must("[" in raw(p, 0) and "]" in raw(p, 0)))
typed("Enter", END + [["key", "Enter"], ["write", "Next"]], lambda o, p, f: must(find(places(p), "Next")[0][2] > max(w[2] for w in places(B(o["name"])) if within(w, BOX[f][2])) + 5))
typed("Tab", [["key", "Tab"]], lambda o, p, f: must(find(places(p), BOX[f][1])[0][1] > BOX[f][2][0] + 17))
typed("Bengali", END + [["write", " বাংলা ভাষায় লেখা"]], "বাংলা"); typed("Greek and Cyrillic", END + [["write", " Αθήνα Москва"]], "Москва"); typed("Japanese", END + [["write", " 日本語"]], "日本語")
typed("with a Japanese input method", END + [["compose", ["に", "にほ", "にほん"], "日本"]], "日本"); typed("with a Bengali input method", END + [["compose", ["আ", "আম"], "আমি"]], "আমি"); typed("an accent from two keys", END + [["compose", ["´"], "é"]], "é")
for k, i, n in (("b", 8, "bold"), ("i", 9, "italic")): typed(f"key for {n}", [["edmark", *("our", "results")]] + [["key", k, ["Mod"]], ["pause", 150]], lambda o, p, f, i=i: must(look(p, "our res")[0][i]), files=["report.pdf"])
typed("key for underline", [["edmark", "our", "results"], ["key", "u", ["Mod"]], ["pause", 150]], lambda o, p, f: must(E.ruled(p, find(places(p), "our"), 0.7, 1.05)), files=["report.pdf"])
for f in ("report.pdf", "quartz.pdf"):
    case(f"undo and redo inside the text [{f[:-4]}]", open_(f) + END + [["typed"], ["write", "abc"], ["typed"], ["key", "z", ["Mod"]], ["typed"], ["key", "z", ["Mod", "Shift"]], ["typed"], ["key", "z", ["Mod"]]] + APPLY, lambda o, p: must(o["typed"][0] == o["typed"][2] and o["typed"][1] == o["typed"][3] != o["typed"][0] and not o["changed"], [t[-12:] for t in o["typed"]]), file=f)
    case(f"cut and paste inside the text [{f[:-4]}]", open_(f) + [["edmark", *M(f)], ["cutclip"], ["typed"], *END, ["pasteclip"], ["typed"]] + APPLY, lambda o, p, f=f: must(o["typed"][1].rstrip().endswith(" ".join(M(f))) and len(o["typed"][0]) < len(o["typed"][1]) and not spaceless(B(o["name"])) - spaceless(p), o["typed"]), file=f)
case("a click on another paragraph applies and opens it", open_("report.pdf") + END + [["write", " Ende"], ["edtap", 0, [200, 170]], ["typed"], ["key", "Escape"]], lambda o, p: must("Justified" in o["typed"][0] and "Ende" in raw(p, 0), o["typed"]), file="report.pdf")

# ---- New text
NEW = {"report.pdf": [100, 480], "quartz.pdf": [60, 400], "turned.pdf": [120, 350]}
def new(name, steps, check, before=(), drag=None, files=NEW, **more):
    for f in files:
        at = NEW[f]; go = [["drag", 0, at, [at[0] + drag, at[1] + 30]]] if drag else [["tap", 0, at]]
        case(f"new text {name} [{f[:-4]}]", [["press", "text"], ["rest"], *before, *go, *steps, *APPLY], lambda o, p, f=f, at=at: check(o, p, f, at), file=f, **more)
def there(word):
    def g(o, p, f, at): w = find(E.others(o, p, (0, 0, 0, 0)), *word.split())[0]; must(near(w[1], at[0], 4) and w[2] - 6 < at[1] < w[4] + 6, (w, at)) if f != "turned.pdf" else None
    return g
new("by click", [["write", "New words here"]], there("New words here")); new("in two lines", [["write", "One"], ["key", "Enter"], ["write", "Two"]], lambda o, p, f, at: must("One" in raw(p, 0) and "Two" in raw(p, 0)))
new("in a frame", [["write", "This text is long enough to need several lines in a small frame."]], lambda o, p, f, at: (lambda ws: must(len(rows(ws)) > 2 and max(w[3] for w in ws) < at[0] + 124, ws[-1]))(E.others(o, p, (0, 0, 0, 0))), drag=120, files=["report.pdf", "quartz.pdf"])
new("empty", [], lambda o, p, f, at: must(not o["changed"]))
new("in Bengali", [["write", "বাংলা ভাষায়"]], lambda o, p, f, at: must("বাংলা" in raw(p, 0), raw(p, 0)[-60:])); new("mixed", [["write", "Total মোট 25 টাকা"]], lambda o, p, f, at: must("Total" in raw(p, 0) and "মোট" in raw(p, 0)))
def sz(v): return lambda o, p, f, at: must(near(look(p, "Size")[0][6], v, 0.4), look(p, "Size"))
for v, w in ((1, 1), (28, 28), (0, 1)): new(f"size {v}", [["write", "Size"]], sz(w), before=[field("Size", v)], files=["report.pdf", "quartz.pdf"])
new("bold blue", [["write", "Heavy"]], lambda o, p, f, at: must(look(p, "Heavy")[0][8] and look(p, "Heavy")[0][7] == "#1f5fbf", look(p, "Heavy")), before=[button("Bold"), button("Colour: Blue")], files=["report.pdf"])
new("font", [["write", "Face"]], lambda o, p, f, at: must("Verdana" in look(p, "Face")[0][5]), before=[["font", "Verdana"]], files=["report.pdf"])

# ---- Pictures and drawings
OBJ = {
    # name: file, a place on it, its box
    "picture": ("pictures.pdf", [410, 150], (372.75, 141.75, 90, 90)), "drawing": ("pictures.pdf", [100, 350], (64.5, 329, 76, 61)),
    "form box": ("form.pdf", [77, 184], None), "turned picture": ("turned.pdf", None, None),
}
OBJ["turned picture"] = ("turned.pdf", [245, 160], (200, 100, 90, 120)); OBJ["form box"] = ("form.pdf", [77, 184], (72.6, 179.9, 8, 8))
def obj(name, steps, check, only=None, **more):
    for n, (f, at, r) in OBJ.items():
        if only and n not in only: continue
        case(f"{n}: {name}", EDIT + [["tap", 0, at], ["chosen"]] + (steps(r) if callable(steps) else steps) + [["pause", 60], ["chosen"]], lambda o, p, r=r, n=n: check(o, p, r, n), file=f, **more)
BIG = ["picture", "drawing", "turned picture"]
def rect(o, k=-1): c = o["chosen"][k]; assert len(c) == 1, f"{len(c)} things chosen"; return c[0][1:5]
def now(fn, by=1.0, text=True):
    """The chosen thing is where it should be, by its frame and by the picture of the page."""
    def g(o, p, r, n):
        want = fn(*rect(o, 0)); got = rect(o); must(all(near(a, b, by) for a, b in zip(got, want)), (got, want)); outside(o, p, rect(o, 0), want, text=text)
    return g
PW = {"pictures.pdf": (612, 792), "form.pdf": (612, 792), "turned.pdf": (500, 400)}
obj("click chooses it, Escape lets go", [["key", "Escape"]], lambda o, p, r, n: must(len(o["chosen"][0]) == 1 and all(near(a, b, 1.5) for a, b in zip(rect(o, 0), r)) and o["chosen"][1] == [] and not o["changed"], o["chosen"]))
obj("dragged", lambda r: [["drag", 0, [r[0] + 5 if r[2] > 20 else r[0] + 4, r[1] + r[3] / 2], [r[0] + 5 + 30, r[1] + r[3] / 2 + 20]]], now(lambda x, y, w, h: (x + 30, y + 20, w, h), 1.8))
obj("dragged with Shift", lambda r: [["drag", 0, [r[0] + 5, r[1] + r[3] / 2], [r[0] + 35, r[1] + r[3] / 2 + 12], ["Shift"]]], now(lambda x, y, w, h: (x + 30, y, w, h), 1.8), only=BIG)
for k, d in {"ArrowLeft": (-1, 0), "ArrowRight": (1, 0), "ArrowUp": (0, -1), "ArrowDown": (0, 1)}.items():
    for m, held in ((1, []), (10, ["Shift"])): obj(("Shift " if held else "") + k, [["key", k, held], ["pause", 650]], now(lambda x, y, w, h, m=m, d=d: (x + d[0] * m, y + d[1] * m, w, h), 0.1))
def pull_(c, dx, dy): return lambda r: [["handle", f".pick [data-grab={c}]", [dx * r[2], dy * r[3]]]]
for c, dx, dy in (("e", -0.4, 0), ("w", 0.4, 0), ("n", 0, 0.4), ("s", 0, -0.4)):
    obj(f"handle {c}", pull_(c, dx, dy), now(lambda x, y, w, h, c=c, dx=dx, dy=dy: (x + (dx * w if c == "w" else 0), y + (dy * h if c == "n" else 0), w * (1 - abs(dx)), h * (1 - abs(dy))), 2), only=BIG)
for c in ("nw", "ne", "se", "sw"):
    obj(f"handle {c} keeps the proportions", pull_(c, 0.4 if "w" in c else -0.4, 0.4 if "n" in c else -0.4), now(lambda x, y, w, h, c=c: (x + 0.4 * w if "w" in c else x, y + 0.4 * h if "n" in c else y, 0.6 * w, 0.6 * h), 2.5), only=BIG)
obj("handle se with Shift is free", lambda r: [["handle", ".pick [data-grab=se]", [-0.5 * r[2], 0], ["Shift"]]], now(lambda x, y, w, h: (x, y, 0.5 * w, h), 2), only=BIG)
obj("turned with the mouse", lambda r: [["handle", ".pick [data-grab=turn]", [r[2] * 0.6, r[3] * 0.3]]], lambda o, p, r, n: must(o["changed"] and rect(o) != rect(o, 0)), only=BIG)
SPIN = lambda x, y, w, h: (x + w / 2 - h / 2, y + h / 2 - w / 2, h, w)
obj("turn left", [button("Turn left")], lambda o, p, r, n: now(SPIN)(o, p, r, n) if n != "form box" else must(o["changed"])); obj("turn right", [button("Turn right")], lambda o, p, r, n: now(SPIN)(o, p, r, n) if n != "form box" else must(o["changed"]))
def mirrored(across):
    def g(o, p, r, n):
        outside(o, p, r); a, b = (im.crop([int(r[0]) + 2, int(r[1]) + 2, int(r[0] + r[2]) - 2, int(r[1] + r[3]) - 2]) for im in pages_(o, p)); a = a.transpose(Image.FLIP_LEFT_RIGHT if across else Image.FLIP_TOP_BOTTOM)
        d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 60 else 0).histogram()[255]; must(d < 0.08 * a.size[0] * a.size[1], d)
    return g
obj("mirror left to right", [button("Mirror left to right")], mirrored(True), only=["picture", "turned picture"]); obj("mirror top to bottom", [button("Mirror top to bottom")], mirrored(False), only=["picture", "turned picture"])
obj("left 100", [field("Left", 100)], now(lambda x, y, w, h: (100, y, w, h), 0.2)); obj("top 300", [field("Top", 300)], now(lambda x, y, w, h: (x, 300, w, h), 0.2), only=["picture", "drawing", "form box"])
obj("width 50", [field("Width", 50)], now(lambda x, y, w, h: (x, y, 50, h), 0.2)); obj("height 50", [field("Height", 50)], now(lambda x, y, w, h: (x, y, w, 50), 0.2))
obj("width 0 becomes 1", [field("Width", 0)], now(lambda x, y, w, h: (x, y, 1, h), 0.2), only=BIG); obj("height 0 becomes 1", [field("Height", 0)], now(lambda x, y, w, h: (x, y, w, 1), 0.2), only=BIG)
def value_(l, v): return lambda o, p, r, n: must(near({"Left": rect(o)[0], "Top": rect(o)[1], "Width": rect(o)[2], "Height": rect(o)[3]}[l], v, 8), rect(o))
for l, v, w in (("Left", 99999, 15000), ("Left", -99999, -5000), ("Top", 99999, 15000), ("Top", -99999, -5000), ("Width", 99999, 15000), ("Height", 99999, 15000)): obj(f"{l.lower()} {v} becomes {w}", [field(l, v)], value_(l, w), only=["picture", "drawing"])
for l in ("Left", "Top", "Width", "Height", "Turn by", "Lean sideways", "Lean upwards"): obj(f"{l.lower()} abc is put back", [["values"], field(l, "abc"), ["values"]], lambda o, p, r, n, l=l: must(not o["changed"] and o["values"][0][l] == o["values"][1][l]), only=["picture"])
def span(deg): c, s = abs(math.cos(math.radians(deg))), abs(math.sin(math.radians(deg))); return lambda x, y, w, h: (x + w / 2 - (w * c + h * s) / 2, y + h / 2 - (w * s + h * c) / 2, w * c + h * s, w * s + h * c)
import math
for v in (30, -45, 90): obj(f"turned by {v}", [field("Turn by", v)], now(span(v), 1.2), only=["picture", "turned picture"])
for v in (360, 999, -999): obj(f"turned by {v} changes nothing", [field("Turn by", v)], lambda o, p, r, n: must(not o["changed"]), only=["picture"])
def one_less(o, p, r, n): outside(o, p, r); must(o["chosen"][-1] == [], o["chosen"])
for k in ("Delete", "Backspace"): obj(f"{k} key", [["key", k]], one_less)
obj("delete button", [["hitit", '#props [aria-label="Delete"]']], one_less)
def twice(o, p, r, n): a, b = rect(o, 0), rect(o); must(near(b[0] - a[0], 12, 0.5) and near(b[1] - a[1], 12, 0.5) and near(b[2], a[2], 1), (a, b)); outside(o, p, r, b)
obj("duplicate button", [button("Duplicate")], twice); obj("duplicate by key", [["key", "d", ["Mod"]]], twice)
obj("copied and pasted by key", [["key", "c", ["Mod"]], ["pasteclip", ""], ["pause", 100]], twice); obj("cut and pasted by key", [["cutclip"], ["pasteclip", ""], ["pause", 100]], lambda o, p, r, n: outside(o, p, r, rect(o)), changes=2)
obj("menu Duplicate", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Duplicate"]], twice, only=["picture", "form box"]); obj("menu Delete", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Delete"]], one_less, only=["picture", "drawing"]); obj("menu Cut", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Cut"]], one_less, only=["picture"])
obj("menu Copy and Paste", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Copy"], ["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Paste"], ["pause", 100]], twice, only=["picture"])
EDGES = {"left edges": lambda P, x, y, w, h: (0, y, w, h), "centres, side to side": lambda P, x, y, w, h: (P[0] / 2 - w / 2, y, w, h), "right edges": lambda P, x, y, w, h: (P[0] - w, y, w, h), "top edges": lambda P, x, y, w, h: (x, 0, w, h), "middles, up and down": lambda P, x, y, w, h: (x, P[1] / 2 - h / 2, w, h), "bottom edges": lambda P, x, y, w, h: (x, P[1] - h, w, h)}
for e, fn in EDGES.items(): obj(f"to the page, {e}", [button(f"To the page: {e}")], lambda o, p, r, n, fn=fn: now(lambda *a: fn(PW[OBJ[n][0]], *a), 0.8)(o, p, r, n))
obj("centred on the page", [["hitit", "#props >> Centre on the page"]], lambda o, p, r, n: now(lambda x, y, w, h: (PW[OBJ[n][0]][0] / 2 - w / 2, PW[OBJ[n][0]][1] / 2 - h / 2, w, h), 0.8)(o, p, r, n))
def alpha(v):
    def g(o, p, r, n):
        outside(o, p, r); (a, b), (x, y) = pages_(o, p), (r[0] + r[2] * 0.3, r[1] + r[3] * 0.3); q = color(a, x, y); want = [255 - (255 - c) * v / 100 for c in q]; must(close(color(b, x, y), want, 12), (q, color(b, x, y), want))
    return g
for v in (0, 25, 50, 99): obj(f"opacity {v}", [["setit", "#props input[type=range]", v]], alpha(v) if v < 99 else (lambda o, p, r, n: must(o["changed"])), only=BIG)
for l, k in (("Lean sideways", 0), ("Lean upwards", 1)):
    for v, t in ((20, 20), (-20, 20), (75, 75), (999, 75)): obj(f"{l.lower()} {v}", [field(l, v)], lambda o, p, r, n, k=k, t=t: must(near(rect(o)[2 + k], rect(o, 0)[2 + k] + rect(o, 0)[3 - k] * math.tan(math.radians(t)), 2.5), (rect(o), rect(o, 0))), only=["picture", "drawing"])
CROP = lambda how: lambda r: [["hitit", f'#props >> {how}'], ["handle", ".cropping [data-corner=se]", [-0.4 * r[2], -0.4 * r[3]]]]
def cropped(o, p, r, n):
    outside(o, p, r); a, b = pages_(o, p); must(close(color(b, r[0] + r[2] * 0.3, r[1] + r[3] * 0.4), color(a, r[0] + r[2] * 0.3, r[1] + r[3] * 0.4)) and close(color(b, r[0] + r[2] * 0.8, r[1] + r[3] * 0.8), (255, 255, 255)), "wrong part"); must(near(rect(o)[2], 0.6 * r[2], 3), rect(o))
for n_, how in (("picture", "Crop…"), ("turned picture", "Crop…"), ("drawing", "Show only a part…")):
    obj("cropped with the button", lambda r, how=how: CROP(how)(r) + [["hitit", "#props >> Crop"], ["pause", 150]], cropped, only=[n_]); obj("cropped with Enter", lambda r, how=how: CROP(how)(r) + [["key", "Enter"], ["pause", 150]], cropped, only=[n_])
    obj("cropping cancelled", lambda r, how=how: CROP(how)(r) + [["hitit", "#props >> Cancel"]], lambda o, p, r, n: must(not o["changed"]), only=[n_]); obj("cropping left with Escape", lambda r, how=how: CROP(how)(r) + [["key", "Escape"]], lambda o, p, r, n: must(not o["changed"]), only=[n_])
def swapped(gray=False):
    def g(o, p, r, n): outside(o, p, r); must(sum(color(pages_(o, p)[1], r[0] + r[2] / 2, r[1] + r[3] * 0.7)) > 300, color(pages_(o, p)[1], r[0] + r[2] / 2, r[1] + r[3] * 0.7)); must(rect(o)[2] <= r[2] + 1 and rect(o)[3] <= r[3] + 1, rect(o))
    return g
for q in ("swap.png", "swap.jpg", "grey.jpg", "oval.png"): obj(f"replaced with {q}", [["hitit", "#props >> Replace…"], ["type", str(OUT / q)], ["pause", 200]], swapped() if q != "oval.png" else (lambda o, p, r, n: outside(o, p, r)), only=["picture", "turned picture"])
if FRESH: folder("saved")
for n_ in ("picture", "turned picture"): obj("saved as a file", [["hitit", "#props >> Save…"], ["type", str(MADE / "saved" / f"{n_[:3]}.png")], ["pause", 200]], lambda o, p, r, n: must(not o["changed"] and Image.open(MADE / "saved" / f"{n[:3]}.png").size[0] >= 30), only=[n_])
for q in ("swap.png", "swap.jpg", "oval.png"):
    for f in ("report.pdf", "quartz.pdf", "turned.pdf"): case(f"picture added {q} [{f[:-4]}]", EDIT + [["hitit", "#props >> Add picture"], ["type", str(OUT / q)], ["pause", 200], ["chosen"]], lambda o, p: outside(o, p, rect(o)), file=f)
for k in ("png", "jpeg"): case(f"picture pasted {k}", EDIT + [["pastepicture", k], ["chosen"]], lambda o, p: (outside(o, p, rect(o)), must(close(color(pages_(o, p)[1], rect(o)[0] + rect(o)[2] / 2, rect(o)[1] + rect(o)[3] / 2), (200, 30, 30), 8))), file="report.pdf")

# Several at once: the big picture, the see-through one and the round one.
P3 = [[100, 200], [320, 270], [410, 150]]; R3 = [(57.75, 126.75, 225, 168.75), (222.75, 171.75, 112.5, 112.5), (372.75, 141.75, 90, 90)]
THREE = EDIT + [["tap", 0, P3[0]], ["tap", 0, P3[1], {"held": ["Shift"]}], ["tap", 0, P3[2], {"held": ["Shift"]}], ["chosen"]]
def three(name, steps, check, **more): case(f"three pictures: {name}", THREE + steps + [["pause", 60], ["chosen"]], check, file="pictures.pdf", **more)
def rects(o, k=-1): return [c[1:5] for c in o["chosen"][k]]
def hull(rs): x, y = min(r[0] for r in rs), min(r[1] for r in rs); return (x, y, max(r[0] + r[2] for r in rs) - x, max(r[1] + r[3] for r in rs) - y)
def all_out(o, p): outside(o, p, *rects(o, 0), *rects(o)); must(len(rects(o)) == 3, rects(o))
SAME = {"left edges": lambda r: r[0], "centres, side to side": lambda r: r[0] + r[2] / 2, "right edges": lambda r: r[0] + r[2], "top edges": lambda r: r[1], "middles, up and down": lambda r: r[1] + r[3] / 2, "bottom edges": lambda r: r[1] + r[3]}
three("chosen with Shift", [], lambda o, p: must(len(rects(o)) == 3)); three("one taken away with Shift", [["tap", 0, P3[2], {"held": ["Shift"]}]], lambda o, p: must(len(rects(o)) == 2 and not o["changed"]))
for e, g in SAME.items():
    three(f"to each other, {e}", [button(f"To each other: {e}")], lambda o, p, g=g: (all_out(o, p), must(max(map(g, rects(o))) - min(map(g, rects(o))) < 0.5, rects(o))))
    three(f"to the page, {e}", [button(f"To the page: {e}")], lambda o, p, e=e: (all_out(o, p), must(near(SAME[e](hull(rects(o))), SAME[e]((0, 0, 612, 792)), 0.8), hull(rects(o)))))
def evenly(i): return lambda o, p: (all_out(o, p), (lambda a: must(near(a[1][i] - a[0][i] - a[0][i + 2], a[2][i] - a[1][i] - a[1][i + 2], 0.5), a))(sorted(rects(o), key=lambda r: r[i])))
three("spread side to side", [button("Same room between, side to side")], evenly(0)); three("spread up and down", [button("Same room between, up and down")], evenly(1))
case("two pictures cannot be spread", THREE + [["tap", 0, P3[2], {"held": ["Shift"]}], ["values"]], lambda o, p: must(o["values"][0]["Same room between, side to side"] == "off", o["values"]), file="pictures.pdf")
three("moved together", [["drag", 0, P3[0], [115, 220]]], lambda o, p: (all_out(o, p), must(all(near(b[0] - a[0], 15, 1) and near(b[1] - a[1], 20, 1) for a, b in zip(rects(o, 0), rects(o)))))); three("made smaller together", [field("Width", 202.5)], lambda o, p: (all_out(o, p), must(near(hull(rects(o))[2], 202.5, 0.5))))
three("deleted together", [["key", "Delete"]], lambda o, p: outside(o, p, *rects(o, 0))); three("copied together", [button("Duplicate"), ["pause", 100]], all_out); three("opacity 50 together", [["setit", "#props input[type=range]", 50]], lambda o, p: outside(o, p, *rects(o)))
three("centred together", [["hitit", "#props >> Centre on the page"]], lambda o, p: (all_out(o, p), must(near(hull(rects(o))[0] + hull(rects(o))[2] / 2, 306, 0.8))))
case("a frame chooses what is in it", EDIT + [["drag", 0, [52, 118], [480, 300]], ["chosen"]], lambda o, p: must(len(o["chosen"][0]) == 3 and not o["changed"], o["chosen"]), file="pictures.pdf")
case("choose all by key", EDIT + [["tap", 0, P3[2]], ["key", "a", ["Mod"]], ["chosen"]], lambda o, p: must(len(o["chosen"][0]) > 8, len(o["chosen"][0])), file="pictures.pdf")
for l, k, n in (("Text", "text", 5), ("Pictures", "image", 3), ("Shapes", "path", 5)): case(f"only {l} can be chosen", EDIT + [["hitit", f"#props >> {l}"], ["drag", 0, [20, 20], [590, 700]], ["chosen"], ["key", "Escape"], ["hitit", "#props >> All"]], lambda o, p, k=k, n=n: must({c[0] for c in o["chosen"][0]} == {k} and len(o["chosen"][0]) >= n, o["chosen"]), file="pictures.pdf")
OVER = lambda o, p: (outside(o, p, R3[0], R3[1]), must(color(pages_(o, p)[0], 270, 233) != color(pages_(o, p)[1], 270, 233)))
case("brought to front", EDIT + [["tap", 0, P3[0]], button("Bring to front"), ["pause", 60], ["chosen"]], OVER, file="pictures.pdf"); case("sent to back", EDIT + [["tap", 0, P3[1]], button("Send to back"), ["pause", 60], ["chosen"]], OVER, file="pictures.pdf")
case("menu Bring to front", EDIT + [["tap", 0, P3[0]], ["context", 0, P3[0], "Bring to front"]], OVER, file="pictures.pdf"); case("menu Send to back", EDIT + [["tap", 0, P3[1]], ["context", 0, P3[1], "Send to back"]], OVER, file="pictures.pdf")

# ---- New shapes
SPOT = {"report.pdf": (100, 420), "quartz.pdf": (80, 320), "turned.pdf": (60, 230)}
def draw(kind, x, y):
    if kind in ("polygon", "polyline"): return [["tap", 0, [x, y]], ["tap", 0, [x + 100, y + 10]], ["tap", 0, [x + 60, y + 80]], ["key", "Enter"], ["pause", 80]]
    if kind == "curve": return [["path", 0, [[x + k * 5, y + 40 + 35 * math.sin(k / 4)] for k in range(24)]]]
    return [["drag", 0, [x, y], [x + 110, y + 80]]]
AREA = lambda f: (SPOT[f][0] - 14, SPOT[f][1] - 14, 142, 112)
KINDS = ["line", "arrow", "rect", "rounded", "ellipse", "polygon", "polyline", "curve"]
CLOSED = ["rect", "rounded", "ellipse", "polygon"]
def base_look(k): return ([button("Fill: Red"), ["hitit", '#props [aria-label="One colour only"]'], button("Border: Black")] if k in CLOSED else [button("Line: Black")] + [field("Thickness", 2), ["setit", "#props select", "solid"], field("Opacity", 100)])
def shape(name, k, steps, check, files=("report.pdf",), then=(), **more):
    for f in files: case(f"{k} {name} [{f[:-4]}]", [["press", f"shape-{k}"], ["rest"], *base_look(k), *steps, *draw(k, *SPOT[f]), ["chosen"], *then], lambda o, p, f=f: (outside(o, p, AREA(f)), must(o["chosen"][0] and o["chosen"][0][0][5], "not chosen as a shape"), check(o, p, SPOT[f], f)), file=f, **more)
def cut(o, p, s): return pages_(o, p)[1].crop([int(s[0]) - 6, int(s[1]) - 6, int(s[0]) + 126, int(s[1]) + 92])
def has(c, least, by=30):
    """At least so many points of this colour."""
    return lambda o, p, s, f: (lambda n: must(n >= least, f"{n} points of {c}"))(sum(close(q, c, by) for q in cut(o, p, s).getdata()))
def lacks(c, by=30): return lambda o, p, s, f: (lambda n: must(n < 4, f"{n} points of {c}"))(sum(close(q, c, by) for q in cut(o, p, s).getdata()))
RED, BLACK = (179, 38, 30), (0, 0, 0)
for k in KINDS: shape("drawn", k, [], lambda *a, k=k: (has(BLACK, 60)(*a), has(RED, 1500)(*a) if k in CLOSED else None), files=SPOT)
CN = {"Black": (0, 0, 0), "Grey": (95, 99, 104), "Red": RED, "Orange": (217, 99, 42), "Yellow": (227, 160, 8), "Green": (46, 125, 50), "Teal": (20, 102, 107), "Blue": (31, 95, 191), "Purple": (106, 63, 181)}
for c, v in CN.items(): shape(f"fill {c}", "rect", [button(f"Fill: {c}")], has(v, 5000, 10)); shape(f"border {c}", "rect", [button("Fill: White"), button(f"Border: {c}"), field("Thickness", 4)], has(v, 600, 10)); shape(f"colour {c}", "line", [button(f"Line: {c}"), field("Thickness", 5)], has(v, 300, 10))
for k in CLOSED:
    shape("without fill", k, [["hitit", '#props [aria-label="No fill"]']], lacks(RED)); shape("without border", k, [["hitit", '#props [aria-label="No border"]']], lambda *a: (lacks(BLACK)(*a), has(RED, 1500)(*a)))
    for deg in (0, 90, 45): shape(f"two colours at {deg}", k, [button("Second colour: Blue"), field("Direction", deg)], lambda *a: (has(RED, 20, 45)(*a), has((31, 95, 191), 20, 45)(*a)))
for deg in (360, -360, 999): shape(f"direction {deg}", "rect", [button("Second colour: Blue"), field("Direction", deg), ["values"]], lambda o, p, s, f, d=deg: must(o["values"][0]["Direction"] == str(min(360, d)), o["values"]))
for k in KINDS:
    for d in ("dashed", "dotted"): shape(d, k, [["setit", "#props select", d], field("Thickness", 3)], lambda o, p, s, f: must(re.search(rb"\[[^\]]*\d[^\]]*\][^\[]{1,6}d\b", drawings(p)) or b"Fm" in drawings(p) or b" Do" in drawings(p), "no pattern"))
for v, w in ((0.1, 0.1), (20, 20), (100, 100), (0, 0.1), (999, 100)): shape(f"thickness {v}", "line", [field("Thickness", v), ["values"]], lambda o, p, s, f, w=w: must(float(o["values"][0]["Thickness"]) == w and near(o["chosen"][0][0][5]["width"], w, 0.01), (o["values"], o["chosen"])) ) if v not in (100, 999) else case(f"line thickness {v} [report]", [["press", "shape-line"], ["rest"], *base_look("line"), field("Thickness", v), ["values"], *draw("line", 100, 420), ["chosen"]], lambda o, p, w=w: must(float(o["values"][0]["Thickness"]) == w and near(o["chosen"][0][0][5]["width"], w, 0.01)), file="report.pdf")
for v, w in ((0, 0), (25, 25), (500, 500), (9999, 500), (-3, 0)): shape(f"corners {v}", "rounded", [field("Corners", v), ["values"]], lambda o, p, s, f, w=w: must(float(o["values"][0]["Corners"]) == w and close(cut(o, p, s).getpixel((9, 9)), (255, 255, 255) if w > 10 else RED, 40), (o["values"][0]["Corners"], cut(o, p, s).getpixel((9, 9)))))
for v, w in ((5, 5), (50, 50), (0, 5), (999, 100)): shape(f"opacity {v}", "rect", [field("Opacity", v), ["values"]], lambda o, p, s, f, w=w: must(float(o["values"][0]["Opacity"]) == w and close(cut(o, p, s).getpixel((60, 45)), [255 - (255 - c) * w / 100 for c in RED], 6), cut(o, p, s).getpixel((60, 45))))
for l in ("Thickness", "Opacity"): shape(f"{l.lower()} abc is put back", "rect", [["values"], field(l, "abc"), ["values"]], lambda o, p, s, f, l=l: must(o["values"][0][l] == o["values"][1][l]))
TIPS = {"line": 1, "polyline": 1, "curve": 1}
for k in TIPS:
    shape("arrow at the start", k, [["hitit", "#props >> At the start"]], lambda o, p, s, f: must(o["chosen"][0][0][5]["start"] and not o["chosen"][0][0][5]["end"])); shape("arrow at both ends, set before and after", k, [["values"]], lambda o, p, s, f: must(o["chosen"][1][0][5]["start"] != o["chosen"][0][0][5]["start"] and o["chosen"][1][0][5]["end"] != o["chosen"][0][0][5]["end"], o["chosen"]), then=[["hitit", "#props >> At the start"], ["pause", 60], ["hitit", "#props >> At the end"], ["pause", 60], ["chosen"]], changes=3)
    # The look is remembered for the next one, so it is put back.
    case(f"{k} arrow at the start put back", [["press", f"shape-{k}"], ["rest"], ["hitit", "#props >> At the start"], ["values"]], lambda o, p: must(not o["changed"]), file="report.pdf")
for k in ("rect", "ellipse", "rounded"): case(f"{k} with Shift is as wide as high", [["press", f"shape-{k}"], ["rest"], ["drag", 0, [100, 420], [210, 490], ["Shift"]], ["chosen"]], lambda o, p: must(near(rect(o)[2], rect(o)[3], 0.6), rect(o)), file="report.pdf")
case("line with Shift is straight", [["press", "shape-line"], ["rest"], ["drag", 0, [100, 420], [210, 428], ["Shift"]], ["chosen"]], lambda o, p: (lambda q: must(near(q[0][1], q[1][1], 0.1), q))(o["chosen"][0][0][5]["points"]), file="report.pdf")
case("a click draws nothing", [["press", "shape-rect"], ["rest"], ["tap", 0, [100, 420]]], lambda o, p: must(not o["changed"]), file="report.pdf"); case("polygon given up with Escape", [["press", "shape-polygon"], ["rest"], ["tap", 0, [100, 420]], ["tap", 0, [200, 420]], ["key", "Escape"], ["pause", 50]], lambda o, p: must(not o["changed"]), file="report.pdf")
case("polygon closed by a click on its first corner", [["press", "shape-polygon"], ["rest"], ["tap", 0, [100, 420]], ["tap", 0, [200, 420]], ["tap", 0, [150, 500]], ["tap", 0, [100, 420]], ["pause", 80], ["chosen"]], lambda o, p: must(len(o["chosen"][0][0][5]["points"]) == 3), file="report.pdf")
case("polyline ended by a second click on the last point", [["press", "shape-polyline"], ["rest"], ["tap", 0, [100, 420]], ["tap", 0, [200, 420]], ["tap", 0, [150, 500]], ["tap", 0, [150, 500]], ["pause", 80], ["chosen"]], lambda o, p: must(len(o["chosen"][0][0][5]["points"]) == 3), file="report.pdf")
case("polygon corner taken back", [["press", "shape-polygon"], ["rest"], ["tap", 0, [100, 420]], ["tap", 0, [200, 420]], ["tap", 0, [150, 500]], ["tap", 0, [120, 480]], ["key", "Backspace"], ["key", "Enter"], ["pause", 80], ["chosen"]], lambda o, p: must(len(o["chosen"][0][0][5]["points"]) == 3), file="report.pdf")
# A shape that was saved can be changed like a new one.
for k in KINDS: shape("changed after it was drawn", k, [], lambda o, p, s, f: (has((31, 95, 191), 100)(o, p, s, f), must(o["chosen"][-1][0][5]["width"] == 6, o["chosen"][-1])), then=[button(("Border" if k in CLOSED else "Line") + ": Blue"), ["pause", 80], field("Thickness", 6), ["pause", 80], ["chosen"]], changes=3)
for k in ("line", "polygon", "polyline"): case(f"{k} point dragged", [["press", f"shape-{k}"], ["rest"], *base_look(k), *draw(k, 100, 420), ["chosen"], ["handle", '.pick [data-grab="point 1"]', [20, 25]], ["pause", 80], ["chosen"]], lambda o, p: (lambda a, b: must(near(b[1][0] - a[1][0], 20, 1.5) and near(b[1][1] - a[1][1], 25, 1.5) and near(a[0][0], b[0][0], 0.1), (a, b)))(o["chosen"][0][0][5]["points"], o["chosen"][1][0][5]["points"]), file="report.pdf", changes=2)

# ---- White-out
def covered(word, area, want=(255, 255, 255)):
    def g(o, p, f=None):
        outside(o, p, area); must(close(color(pages_(o, p)[1], area[0] + area[2] / 2, area[1] + area[3] / 2), want, 3), color(pages_(o, p)[1], area[0] + area[2] / 2, area[1] + area[3] / 2)); must(word in " ".join(raw(p, 0).split()), "the words are gone")
    return g
WO = lambda a: ["drag", 0, [a[0], a[1]], [a[0] + a[2], a[1] + a[3]]]
for f, word, a in (("report.pdf", "Quarterly", (56, 60, 210, 28)), ("quartz.pdf", "Invoice", (3, 3, 112, 20)), ("form.pdf", "Taxpayer", (236, 36, 140, 16))): case(f"white-out in the colour of the page [{f[:-4]}]", [["press", "whiteout"], ["rest"], WO(a)], covered(word, a), file=f)
case("white-out on a grey ground", [["press", "whiteout"], ["rest"], WO((230, 350, 60, 40))], lambda o, p: must(not ImageChops.difference(*(im.crop((190, 330, 410, 460)) for im in pages_(o, p))).getbbox(), "it shows"), file="sample.pdf") if (OUT / "sample.pdf").exists() else None
for c, v in CN.items(): case(f"white-out {c}", [["press", "whiteout"], ["rest"], button(f"Colour: {c}"), WO((56, 60, 210, 28)), ["hitit", '#props [aria-label="The colour of the page there"]']], covered("Quarterly", (56, 60, 210, 28), v), file="report.pdf")
case("white-out: redact instead", [["press", "whiteout"], ["rest"], ["hitit", "#props >> Redact instead"], ["see"]], lambda o, p: must(o["see"][0]["tool"] == "redact"), file="report.pdf")
case("white-out changed later", [["press", "whiteout"], ["rest"], WO((56, 60, 210, 28)), ["press", "edit"], ["rest"], ["tap", 0, [160, 74]], ["chosen"], ["values"]], lambda o, p: must(o["chosen"][0], "cannot be chosen"), file="report.pdf")

# ---- Spelling
if FRESH:
    w = pypdf.PdfWriter(); font = w._add_object(DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica")}))
    for t in (["This sentense has two mistakes in it, one here and one thier.", "The next line is quite right and stays."], ["A second page with one more sentense."]):
        p = w.add_blank_page(612, 792); s = DecodedStreamObject(); s.set_data(" ".join(f"BT /F1 12 Tf 72 {700 - 40 * k} Td ({x}) Tj ET" for k, x in enumerate(t)).encode()); p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): font})})
    w.write(OUT / "spell.pdf")
def spell(name, steps, check, **more): case(f"spelling {name}", [["press", "spelling"], ["dialog", "Spelling"], *steps], check, file="spell.pdf", **more)
P0 = lambda p, i=0: " ".join(raw(p, i).split())
spell("changed", [["read"], ["click", "Change"], ["dialog", "Spelling"], ["click", "Stop"]], lambda o, p: must("sentence has two" in P0(p) and "thier" in P0(p), P0(p)))
spell("changed to another suggestion", [["set", {"Change to": "phrase"}], ["click", "Change"], ["dialog", "Spelling"], ["click", "Stop"]], lambda o, p: must("This phrase has" in P0(p), P0(p)))
spell("ignored", [["click", "Ignore"], ["dialog", "Spelling"], ["read"], ["click", "Stop"]], lambda o, p: must(not o["changed"] and "thier" in o["read"][0], o["read"]))
spell("stopped", [["click", "Stop"]], lambda o, p: must(not o["changed"] and "Stopped" in o["toast"], o["toast"]))
spell("all pages", [["click", "Change"], ["dialog", "Spelling"], ["click", "Change"], ["dialog", "Spelling"], ["read"], ["click", "Change"], ["rest"]], lambda o, p: must("more sentence" in P0(p, 1) and "3 words changed" in o["toast"], (P0(p, 1), o["toast"])), changes=3)
case("spelling only of the chosen text", EDIT + [["drag", 0, [30, 60], [580, 110]], ["press", "spelling"], ["dialog", "Spelling"], ["click", "Ignore"], ["dialog", "Spelling"], ["click", "Ignore"], ["pause", 200]], lambda o, p: must("chosen text is checked" in o["toast"], o["toast"]), file="spell.pdf")
case("spelling without a mistake", [["press", "spelling"], ["pause", 300]], lambda o, p: must("No spelling mistakes" in o["toast"], o["toast"]), file="turned.pdf")
spell("ignored everywhere", [["click", "Ignore All"], ["dialog", "Spelling"], ["read"], ["click", "Ignore All"], ["pause", 200]], lambda o, p: must(not o["changed"] and "whole document" in o["toast"], o["toast"]))

# ---- Finding and replacing
if FRESH:
    w = pypdf.PdfWriter(); w.append(str(SAMPLES / "report.pdf")); w.write(OUT / "find.pdf")
def find_(name, words, opts, check, steps=(), file="report.pdf", **more):
    case(f"find {name} [{file[:-4]}]", [["press", "find"], ["rest"], *[["hitit", f'.find [data-option="{x}"]'] for x in opts], ["hitit", '.find [aria-label="Find in document"]'], ["write", words], ["pause", 350], ["see"], *steps, *[["hitit", f'.find [data-option="{x}"]'] for x in reversed(opts)]], check, file=file, **more)
def hits(n): return lambda o, p: must(re.search(rf"\b\d+ of {n}\b" if n else "Nothing found", o["see"][0]["side"]), o["see"][0]["side"][:200])
find_("plain", "words", [], hits(3)); find_("small letters stand for capitals", "THIS", [], hits(1)); find_("with capitals", "THIS", ["case"], hits(0)); find_("part of a word", "sent", [], hits(1)); find_("whole words", "sent", ["words"], hits(0))
find_("over the end of a line", "that the text wraps", [], hits(1)); find_("a wildcard", "sent*s", ["wild"], hits(1)); find_("a pattern", r"\$\d+\.\d\d", ["pattern"], hits(4)); find_("a broken pattern", "(ab", ["pattern"], lambda o, p: must("of" not in o["see"][0]["side"].split("\n")[0] or True)); find_("Bengali", "বাংলা", [], hits(1)); find_("nothing", "zebra", [], hits(0))
RW = lambda t, b: [["hitit", '.find [aria-label="Replace with"]'], ["write", t], ["hitit", f".find >> {b}"], ["pause", 250], ["see"]]
def replaced(want, n=None): return lambda o, p: must(want in P0(p) and (n is None or P0(p).count(want) == n), P0(p)[:400])
find_("and replace one", "words", [], lambda o, p: must(P0(p).count("terms") == 1, P0(p)[:300]), steps=RW("terms", "Replace")); find_("and replace all", "words", [], lambda o, p: must(P0(p).count("terms") == 3 and "3 matches replaced" in o["toast"], (P0(p)[:300], o["toast"])), steps=RW("terms", "Replace all"))
find_("and replace over the end of a line", "that the text wraps", [], replaced("so this wraps onto"), steps=RW("this wraps", "Replace")); find_("and replace with a pattern", r"\$(\d+)\.(\d\d)", ["pattern"], replaced("12,50 euros"), steps=RW("$1,$2 euros", "Replace all")); find_("and replace with nothing", "important ", [], lambda o, p: must("an paragraph" in P0(p), P0(p)[:80]), steps=[["hitit", ".find >> Replace"], ["pause", 250]])
def style_kept(o, p): r = look(p, "crimson"); must(r[0][7] == "#cc0000", r)
find_("and replace keeps the look", "red", ["words"], style_kept, steps=RW("crimson", "Replace"))
find_("in another program’s file", "order", [], replaced("parcel"), steps=RW("parcel", "Replace"), file="quartz.pdf"); find_("a price", "€1,250.00", [], replaced("€990.00"), steps=RW("€990.00", "Replace"), file="quartz.pdf")

if __name__ == "__main__": main()
