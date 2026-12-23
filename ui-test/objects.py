"""Text boxes, pictures, drawings, new shapes, white-out, spelling and finding: every button and field once, on files of different programs."""
import edit as E
import unicodedata
from collections import Counter
from common import *
from edit import EDIT, APPLY, FRESH, FILES_, button, field, find, grown, level, look, places, rows, runs, spaceless, within
for x in (CASES, CHECKS): x.clear()
B = lambda n: CHECKS[n]["file"]
_case = case
# A colon cannot be in the name of a file.
def case(name, *a, **k): _case(name.replace(":", " -"), *a, **k)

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
def outside(o, p, *areas, text=True, i=0, least=40):
    """Nothing but these areas looks different, and no letter is lost."""
    if text: gone = spaceless(B(o["name"]), i) - spaceless(p, i); assert not gone, f"letters are gone: {dict(gone)}"
    a, b = pages_(o, p, i); assert a.size == b.size
    d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > least else 0); assert d.getbbox(), "nothing looks different"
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
if "latex.pdf" in FILES_: BOX["latex.pdf"] = ((306, 72.2), "Provided", (120, 70, 372, 45), ((306, 200), "Attention"), (0, -40))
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
# Text boxes are copied with their look, here and to another page.
# Letters are counted, as other programs do not always see the same words in them.
def letters(ws): return Counter(c for w in ws for c in unicodedata.normalize("NFKC", w[0]) if not c.isspace())
# Poppler puts one ligature of quartz.pdf at another place of the page.
def pasted(dx, dy, left=True):
    def g(o, p, f):
        was = places(B(o["name"])); w = letters(x for x in was if within(x, BOX[f][2])); w += Counter("fi" if f == "quartz.pdf" else ""); old, new = letters(was), letters(places(p)); must(len(w) > 8 and new == old + (w if left else Counter()), (new - old, old - new))
        a, b = o["chosen"][0], o["chosen"][-1]; must(len(b) == 1 and b[0][0] == "text" and near(b[0][1] - a[0][1], dx, 1) and near(b[0][2] - a[0][2], dy, 1) and near(b[0][3], a[0][3], 1.5), (a, b)); must({r[5:10] for r in runs(p)} == {r[5:10] for r in runs(B(o["name"]))}, "other fonts, sizes or colours")
    return g
box("box copied and pasted", [["chosen"], button("Copy ("), button("Paste what was copied"), ["pause", 200], ["chosen"]], pasted(12, 12)); box("box duplicated by key", [["chosen"], ["key", "d", ["Mod"]], ["pause", 200], ["chosen"]], pasted(12, 12))
box("box from the menu, Copy and Paste", lambda f: [["chosen"], ["context", 0, BOX[f][0], "Copy"], ["context", 0, BOX[f][0], "Paste what was copied in Quillfold"], ["pause", 200], ["chosen"]], pasted(12, 12), files=["report.pdf"])
def unmoved(o, p, f): pasted(0, 0, False)(o, p, f); d = ImageChops.difference(*pages_(o, p)).convert("L").point(lambda v: 255 if v > 60 else 0); must(d.histogram()[255] < 40, f"{d.histogram()[255]} points differ")
box("box cut and pasted in the same place", [["chosen"], button("Cut ("), button("Paste it in the same place"), ["pause", 200], ["chosen"]], unmoved, changes=2)
# Poppler counts letters that lie exactly on the same ones only once, so it is moved away afterwards.
box("box pasted in the same place by key", [["chosen"], button("Copy ("), ["key", "v", ["Mod", "Shift"]], ["pause", 200], ["key", "ArrowDown", ["Shift"], 3], ["pause", 650], ["chosen"]], pasted(0, 30), changes=2)
box("box cut", [button("Cut ("), ["pause", 100], ["chosen"]], lambda o, p, f: must(o["chosen"][-1] == [] and letters(x for x in places(B(o["name"])) if not within(x, BOX[f][2])) == letters(places(p)) + Counter("fi" if f == "quartz.pdf" else ""), o["chosen"]))
if FRESH and not (OUT / "flow.pdf").exists(): E.flow_file(OUT / "flow.pdf")
def a_missing(a, b): return Counter(a) - Counter(b)
# The newest copy is the one that is pasted, wherever it was made. The clipboard is one of the driver's own.
box("box copied and pasted by key", [["chosen"], ["key", "c", ["Mod"]], ["pasteclip"], ["pause", 200], ["chosen"]], pasted(12, 12))
box("box copied by button and pasted by key", [["chosen"], button("Copy ("), ["pasteclip", None, True], ["pause", 200], ["chosen"]], pasted(12, 12))
# Nobody waits for the end of the copying before pasting.
box("box copied and pasted at once", [["chosen"], ["slowly", "copy_objects", 400], ["quickcopy"], ["pause", 200], ["chosen"]], pasted(12, 12))
ELSEWHERE = [["pasteclip", "Words from elsewhere"], ["dialog", "From clipboard"], ["read"], ["click", "Cancel"], ["pause", 60]]
def asked(o, p, *a): must("Words from elsewhere" in o["read"][0], o["read"]); must(not o["changed"])
box("words copied elsewhere after a box", [["key", "c", ["Mod"]], *ELSEWHERE], asked, files=["report.pdf"])
box("a box copied again after words from elsewhere", [["chosen"], ["key", "c", ["Mod"]], *ELSEWHERE, ["key", "c", ["Mod"]], ["pasteclip"], ["pause", 200], ["chosen"]], pasted(12, 12), files=["report.pdf"])
def first_again(o, p): a, b = o["chosen"][0], o["chosen"][-1]; must(len(a) == len(b) == 1 and near(a[0][3], b[0][3], 1) and near(a[0][4], b[0][4], 1) and near(b[0][1] - a[0][1], 12, 1), (a, b))
case("duplicating leaves alone what was copied", EDIT + [["tap", 0, [100, 200]], ["chosen"], ["key", "c", ["Mod"]], ["tap", 0, [410, 150]], ["key", "d", ["Mod"]], ["pause", 100], ["pasteclip"], ["pause", 150], ["chosen"]], first_again, file="pictures.pdf", changes=2)
case("text pasted in the same place on another page", EDIT + [["menu", "edit-objects", "Text"], ["rest"], ["tap", 1, E.BEANS], button("Copy ("), ["goto", 2], button("Paste it in the same place"), ["pause", 200], ["chosen"]], lambda o, p: (lambda a, b: (must(a and not a_missing(a, b), (a, b)), must(len(o["chosen"][-1]) == 1)))([(x[0], round(x[1]), round(x[2])) for x in places(p, 1) if 70 < x[2] < 100], [(x[0], round(x[1]), round(x[2])) for x in places(p, 2) if 70 < x[2] < 100]), file="flow.pdf", before=[["goto", 1]])
case("a text box and a picture pasted together", [["menu", "edit-objects", "All"], ["rest"], ["tap", 0, [100, 107]], ["tap", 0, [320, 270], {"held": ["Shift"]}], ["chosen"], button("Copy ("), button("Paste what was copied"), ["pause", 250], ["chosen"]], lambda o, p: (lambda a, b: must(len(a) == len(b) == 2 and all(near(y[1] - x[1], 12, 1) and near(y[2] - x[2], 12, 1) for x, y in zip(sorted(a, key=str), sorted(b, key=str))), (a, b)))([c[:5] for c in o["chosen"][0]], [c[:5] for c in o["chosen"][1]]), file="pictures.pdf")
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
box("box split at the caret", lambda f: [["edmark", after(f)], ["key", "ArrowLeft"], ["hitit", "#props >> Split at the caret"], ["pause", 200], ["tap", 0, [BOX[f][2][0] + 40 if f != "latex.pdf" else 306, BOX[f][0][1]]], ["chosen"]], split_ok, start=open_)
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
typed("at the end", END + [["write", " Ende"]], "Ende"); typed("in the bold word", [["edmark", "important"], ["write", "weighty"]], lambda o, p, f: (lambda t: must("weighty" in t and "This" not in t, t))("".join(q[0] for q in runs(p) if q[8] and near(q[2], 105, 6))), files=["report.pdf"])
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
new("in Bengali", [["write", "বাংলা ভাষায়"]], lambda o, p, f, at: must("বাংলা" in raw(p, 0), raw(p, 0)[-60:])); # Read with poppler, which knows the text that a word says as a whole. pypdf does not, and finds signs without width in it.
new("mixed", [["write", "Total মোট 25 টাকা"]], lambda o, p, f, at: (lambda t: must("Total মোট 25 টাকা" in t, t[-80:]))(" ".join(run("pdftotext", "-l", 1, p, "-").split())))
def leftwards(t):
    """The words of a right-to-left text stand from right to left on one line, each with all its letters."""
    def f(o, p, *a):
        must(o["values"][0]["Right to left"] == "true", o["values"]); ws = places(p); at = []
        for w in t.split():         # Poppler gives the letters of such words as they stand, from left to right.
            hit = [x for x in ws if sorted(level(x[0])) == sorted(level(w)) and x[0].strip("()") in (w.strip("()")[::-1], w.strip("()"))]; must(hit, (w, [x[0] for x in ws[-8:]])); at.append(hit[-1])
        must(all(a[1] >= b[3] and near(a[4], b[4], 4) for a, b in zip(at, at[1:])), at)
    return f
for k_, t_ in (("Hebrew", "שלום עולם (כן) 12"), ("Arabic", "مرحبا بالعالم")): new(f"in {k_}", [["write", t_], ["values"]], leftwards(t_))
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
def now(fn, by=1.0, text=True, hidden=()):
    """The chosen thing is where it should be, by its frame and by the picture of the page, unless that cannot show it."""
    def g(o, p, r, n):
        want = fn(*rect(o, 0)); got = rect(o); must(all(near(a, b, by) for a, b in zip(got, want)), (got, want))
        if n in hidden: must(o["changed"] and not ImageChops.difference(*pages_(o, p)).getbbox(), "something else moved"); return
        outside(o, p, rect(o, 0), want, text=text, least=8 if n == "drawing" else 40)
    return g
PW = {"pictures.pdf": (612, 792), "form.pdf": (612, 792), "turned.pdf": (500, 400)}
obj("click chooses it, Escape lets go", [["key", "Escape"]], lambda o, p, r, n: must(len(o["chosen"][0]) == 1 and all(near(a, b, 1.5) for a, b in zip(rect(o, 0), r)) and o["chosen"][1] == [] and not o["changed"], o["chosen"]))
obj("dragged", lambda r: [["drag", 0, [r[0] + 5 if r[2] > 20 else r[0] + 4, r[1] + r[3] / 2], [r[0] + 5 + 30, r[1] + r[3] / 2 + 20]]], now(lambda x, y, w, h: (x + 30, y + 20, w, h), 1.8))
obj("dragged with Shift", lambda r: [["drag", 0, [r[0] + 5, r[1] + r[3] / 2], [r[0] + 35, r[1] + r[3] / 2 + 12], ["Shift"]]], now(lambda x, y, w, h: (x + 30, y, w, h), 1.8), only=BIG)
for k, d in {"ArrowLeft": (-1, 0), "ArrowRight": (1, 0), "ArrowUp": (0, -1), "ArrowDown": (0, 1)}.items():
    for m, held in ((1, []), (10, ["Shift"])): obj(("Shift " if held else "") + k, [["key", k, held], ["pause", 650]], now(lambda x, y, w, h, m=m, d=d: (x + d[0] * m, y + d[1] * m, w, h), 0.1, hidden=["drawing"] if m == 1 else ()))   # Its wide outline, an object of its own, still covers the edge.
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
# The picture is clipped to a circle, which is as large as before when it is turned.
for v in (30, -45, 90): obj(f"turned by {v}", [field("Turn by", v)], lambda o, p, r, n, v=v: now(span(v) if n != "picture" else span(0), 1.2)(o, p, r, n), only=["picture", "turned picture"])
for v in (360, 999, -999): obj(f"turned by {v} changes nothing", [field("Turn by", v)], lambda o, p, r, n: must(not o["changed"]), only=["picture"])
FAINT = lambda n: 20 if n == "drawing" else 40      # The drawing is light grey on white.
def one_less(o, p, r, n): outside(o, p, r, least=FAINT(n)); must(o["chosen"][-1] == [], o["chosen"])
for k in ("Delete", "Backspace"): obj(f"{k} key", [["key", k]], one_less)
obj("delete button", [["hitit", '#props [aria-label="Delete"]']], one_less)
def twice(o, p, r, n): a, b = rect(o, 0), rect(o); must(near(b[0] - a[0], 12, 0.5) and near(b[1] - a[1], 12, 0.5) and near(b[2], a[2], 1), (a, b)); outside(o, p, r, b)
obj("duplicate button", [button("Duplicate")], twice); obj("duplicate by key", [["key", "d", ["Mod"]]], twice)
obj("copied and pasted by key", [["key", "c", ["Mod"]], ["pasteclip", ""], ["pause", 100]], twice); obj("cut and pasted by key", [["cutclip"], ["pasteclip", ""], ["pause", 100]], lambda o, p, r, n: outside(o, p, r, rect(o)), changes=2)
obj("copied by button and pasted by key", [button("Copy ("), ["pasteclip"], ["pause", 100]], twice)
obj("copied and pasted at once", [["slowly", "copy_objects", 400], ["quickcopy"], ["pause", 100]], twice)
def thrice(o, p, r, n): a, b = rect(o, 0), rect(o); must(near(b[0] - a[0], 24, 0.5) and near(b[1] - a[1], 24, 0.5) and near(b[2], a[2], 1), (a, b))
obj("copied and pasted twice at once", [["slowly", "copy_objects", 400], ["quickcopy", 2], ["pause", 100]], thrice, only=["picture", "drawing"], changes=2)
obj("words copied elsewhere after it", [["key", "c", ["Mod"]], *ELSEWHERE], asked, only=["picture", "drawing"])
obj("menu Duplicate", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Duplicate"]], twice, only=["picture", "form box"]); obj("menu Delete", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Delete"]], one_less, only=["picture", "drawing"]); obj("menu Cut", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Cut"]], one_less, only=["picture"])
obj("menu Copy and Paste", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Copy"], ["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Paste what was copied in Quillfold"], ["pause", 100]], twice, only=["picture"])
EDGES = {"left edges": lambda P, x, y, w, h: (0, y, w, h), "centres, side to side": lambda P, x, y, w, h: (P[0] / 2 - w / 2, y, w, h), "right edges": lambda P, x, y, w, h: (P[0] - w, y, w, h), "top edges": lambda P, x, y, w, h: (x, 0, w, h), "middles, up and down": lambda P, x, y, w, h: (x, P[1] / 2 - h / 2, w, h), "bottom edges": lambda P, x, y, w, h: (x, P[1] - h, w, h)}
for e, fn in EDGES.items(): obj(f"to the page, {e}", [button(f"To the page: {e}")], lambda o, p, r, n, fn=fn: now(lambda *a: fn(PW[OBJ[n][0]], *a), 0.8)(o, p, r, n))
CENTRES = {"side to side": (1, 0), "up and down": (0, 1), "both ways": (1, 1)}
for c_, (a_, d_) in CENTRES.items(): obj(f"centred on the page, {c_}", [button(f"Centre on the page: {c_}")], lambda o, p, r, n, a_=a_, d_=d_: now(lambda x, y, w, h: (PW[OBJ[n][0]][0] / 2 - w / 2 if a_ else x, PW[OBJ[n][0]][1] / 2 - h / 2 if d_ else y, w, h), 0.8)(o, p, r, n))
def alpha(v):
    def g(o, p, r, n):
        outside(o, p, r, least=10 if n == "drawing" else 40); (a, b), (x, y) = pages_(o, p), (r[0] + r[2] * 0.3, r[1] + r[3] * 0.3); q = color(a, x, y); want = [255 - (255 - c) * v / 100 for c in q]; must(close(color(b, x, y), want, 12), (q, color(b, x, y), want))
    return g
for v in (0, 25, 50, 99): obj(f"opacity {v}", [["setit", "#props input[type=range]", v]], alpha(v) if v < 99 else (lambda o, p, r, n: must(o["changed"])), only=BIG)
# How wide something is when it leans: the picture is a circle and becomes an ellipse.
def leant(n, w, more): return math.hypot(w, more) if n == "picture" else w + more
for l, k in (("Lean sideways", 0), ("Lean upwards", 1)):
    for v, t in ((20, 20), (-20, 20), (75, 75), (999, 75)): obj(f"{l.lower()} {v}", [field(l, v)], lambda o, p, r, n, k=k, t=t: must(near(rect(o)[2 + k], leant(n, rect(o, 0)[2 + k], rect(o, 0)[3 - k] * math.tan(math.radians(t))), 1) and near(rect(o)[3 - k], rect(o, 0)[3 - k], 0.5), (rect(o), rect(o, 0))), only=["picture", "drawing"])
CROP = lambda how: lambda r: [["hitit", f'#props >> {how}'], ["handle", ".cropping [data-corner=se]", [-0.4 * r[2], -0.4 * r[3]]]]
def cropped(o, p, r, n):
    outside(o, p, r, least=FAINT(n)); a, b = pages_(o, p); must(close(color(b, r[0] + r[2] * 0.3, r[1] + r[3] * 0.4), color(a, r[0] + r[2] * 0.3, r[1] + r[3] * 0.4)) and close(color(b, r[0] + r[2] * 0.8, r[1] + r[3] * 0.8), (255, 255, 255)), "wrong part"); must(near(rect(o)[2], 0.6 * r[2], 3), rect(o))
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
# The button at the top does the same from every tool. The picture is yellow with a green corner, 160 by 120 dots.
def added(o, p): r = rect(o); outside(o, p, r); im = pages_(o, p)[1]; must(near(r[2], 120, 1) and near(r[3], 90, 1), r); must(close(color(im, r[0] + r[2] * .8, r[1] + r[3] * .8), (250, 200, 40)) and close(color(im, r[0] + r[2] * .25, r[1] + r[3] * .3), (20, 120, 60)), "another picture")
case("picture added from the ribbon", [["press", "picture"], ["type", str(OUT / "swap.png")], ["rest"], ["pause", 200], ["chosen"]], added, file="report.pdf")
case("picture from the ribbon, given up", [["press", "picture"], ["pause", 100], ["key", "Escape"], ["rest"]], lambda o, p: must(not o["changed"]), file="report.pdf")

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
def evenly(i): return lambda o, p: (all_out(o, p), (lambda a: must(near(a[1][i] - a[0][i] - a[0][i + 2], a[2][i] - a[1][i] - a[1][i + 2], 0.5), a))([rects(o)[k] for k in sorted(range(3), key=lambda k: rects(o, 0)[k][i])]))
three("spread side to side", [button("Same room between, side to side")], evenly(0)); three("spread up and down", [button("Same room between, up and down")], evenly(1))
case("two pictures cannot be spread", THREE + [["tap", 0, P3[2], {"held": ["Shift"]}], ["values"]], lambda o, p: must(o["values"][0]["Same room between, side to side"] == "off", o["values"]), file="pictures.pdf")
three("moved together", [["drag", 0, P3[0], [115, 220]]], lambda o, p: (all_out(o, p), must(all(near(b[0] - a[0], 15, 1) and near(b[1] - a[1], 20, 1) for a, b in zip(rects(o, 0), rects(o)))))); three("made smaller together", [field("Width", 202.5)], lambda o, p: (all_out(o, p), must(near(hull(rects(o))[2], 202.5, 0.5))))
three("deleted together", [["key", "Delete"]], lambda o, p: outside(o, p, *rects(o, 0))); three("copied together", [button("Duplicate"), ["pause", 100]], all_out); three("opacity 50 together", [["setit", "#props input[type=range]", 50]], lambda o, p: outside(o, p, *rects(o)))
for c_, (a_, d_) in CENTRES.items(): three(f"centred together, {c_}", [button(f"Centre on the page: {c_}")], lambda o, p, a_=a_, d_=d_: (all_out(o, p), (lambda a, b: must(near(b[0] + b[2] / 2, 306 if a_ else a[0] + a[2] / 2, 0.8) and near(b[1] + b[3] / 2, 396 if d_ else a[1] + a[3] / 2, 0.8), (a, b)))(hull(rects(o, 0)), hull(rects(o)))))
case("a frame chooses what is in it", EDIT + [["drag", 0, [52, 118], [480, 300]], ["chosen"]], lambda o, p: must(len(o["chosen"][0]) == 3 and not o["changed"], o["chosen"]), file="pictures.pdf")
case("choose all by key", EDIT + [["tap", 0, P3[2]], ["key", "a", ["Mod"]], ["chosen"]], lambda o, p: must(len(o["chosen"][0]) > 8, len(o["chosen"][0])), file="pictures.pdf")
for l, k, n in (("Text", "text", 4), ("Pictures", "image", 3), ("Shapes", "path", 5)): case(f"only {l} can be chosen", EDIT + [["hitit", f"#props >> {l}"], ["drag", 0, [20, 20], [590, 700]], ["chosen"], ["key", "Escape"], ["hitit", "#props >> All"]], lambda o, p, k=k, n=n: must({c[0] for c in o["chosen"][0]} == {k} and len(o["chosen"][0]) >= n, o["chosen"]), file="pictures.pdf")
OVER = lambda o, p: (outside(o, p, R3[0], R3[1]), must(color(pages_(o, p)[0], 270, 233) != color(pages_(o, p)[1], 270, 233)))
case("brought to front", EDIT + [["tap", 0, P3[0]], button("Bring to front"), ["pause", 60], ["chosen"]], OVER, file="pictures.pdf"); case("sent to back", EDIT + [["tap", 0, P3[1]], button("Send to back"), ["pause", 60], ["chosen"]], OVER, file="pictures.pdf")
case("menu Bring to front", EDIT + [["tap", 0, P3[0]], ["context", 0, P3[0], "Bring to front"]], OVER, file="pictures.pdf"); case("menu Send to back", EDIT + [["tap", 0, P3[1]], ["context", 0, P3[1], "Send to back"]], OVER, file="pictures.pdf")

# One step passes only the next thing that overlaps. Three squares lie on each other like stairs.
STEPS = [(100, 500, "1 0 0"), (130, 530, "0 0.6 0"), (160, 560, "0 0 1")]
if FRESH:
    w_ = pypdf.PdfWriter(); s_ = DecodedStreamObject(); s_.set_data("\n".join(f"q {c} rg {x} {y} 100 100 re f Q" for x, y, c in STEPS).encode()); w_.add_blank_page(612, 792)[N("/Contents")] = w_._add_object(s_); w_.write(OUT / "stairs.pdf")
def on_top(all_, two, last=(0, 0, 255)):
    def g(o, p):
        im = pages_(o, p)[1]; got = [color(im, *q) for q in ((180, 212), (140, 240), (220, 175))]; must(all(close(a, b, 12) for a, b in zip(got, (all_, two, last))), got)
        must(o["chosen"][-1] == o["chosen"][0], o["chosen"])
    return g
R_, G_, B_ = (255, 0, 0), (0, 153, 0), (0, 0, 255)
def step(name, at, do, check, **more): case(f"order: {name}", EDIT + [["tap", 0, at], ["chosen"], *do, ["pause", 60], ["chosen"]], check, file="stairs.pdf", **more)
UP, DOWN = button("One step forward"), button("One step back")
step("one step forward", [110, 285], [UP], on_top(B_, R_)); step("two steps forward", [110, 285], [UP, ["pause", 60], UP], on_top(R_, R_), changes=2)
step("one step back", [250, 140], [DOWN], on_top(G_, G_, G_)); step("forward and back again", [110, 285], [UP, ["pause", 60], DOWN, ["pause", 60], UP], on_top(B_, R_), changes=3)
case("order: two objects forward together", EDIT + [["tap", 0, [110, 285]], ["tap", 0, [140, 175], {"held": ["Shift"]}], ["chosen"], UP, ["pause", 60], ["chosen"]], lambda o, p: on_top(G_, G_, G_)(dict(o, chosen=[sorted(c) for c in o["chosen"]]), p), file="stairs.pdf")
step("nothing lies over the topmost", [250, 140], [UP], lambda o, p: must("Nothing lies over this" in o["toast"] and not o["changed"], o["toast"]))
case("order: menu One step forward", EDIT + [["tap", 0, [110, 285]], ["chosen"], ["context", 0, [110, 285], "One step forward"], ["pause", 60], ["chosen"]], on_top(B_, R_), file="stairs.pdf")
case("order: ribbon One step back", EDIT + [["tap", 0, [250, 140]], ["chosen"], ["menu", "object-order", "One step back"], ["pause", 60], ["chosen"]], on_top(G_, G_, G_), file="stairs.pdf")

# ---- New shapes
SPOT = {"report.pdf": (100, 420), "quartz.pdf": (80, 320), "turned.pdf": (60, 230)}
def draw(kind, x, y):
    if kind in ("polygon", "polyline"): return [["tap", 0, [x, y]], ["tap", 0, [x + 100, y + 10]], ["tap", 0, [x + 60, y + 80]], ["key", "Enter"], ["pause", 80]]
    if kind == "curve": return [["path", 0, [[x + k * 5, y + 40 + 35 * math.sin(k / 4)] for k in range(24)]]]
    return [["drag", 0, [x, y], [x + 110, y + 80]]]
AREA = lambda f: (SPOT[f][0] - 14, SPOT[f][1] - 14, 142, 112)
KINDS = ["line", "arrow", "rect", "rounded", "ellipse", "polygon", "polyline", "curve"]
CLOSED = ["rect", "rounded", "ellipse", "polygon"]
def base_look(k): return ([button("Fill: Red"), ["hitit", '#props [aria-label="One colour only"]'], button("Border: Black")] if k in CLOSED else [button("Line: Black")]) + [field("Thickness", 2), ["setit", "#props select", "solid"], field("Opacity", 100)]
def shape(name, k, steps, check, files=("report.pdf",), then=(), least=40, **more):
    for f in files: case(f"{k} {name} [{f[:-4]}]", [["press", f"shape-{k}"], ["rest"], *base_look(k), *steps, *draw(k, *SPOT[f]), ["chosen"], *then], lambda o, p, f=f: (outside(o, p, AREA(f), least=least), must(o["chosen"][0] and o["chosen"][0][0][5], f"not chosen as a shape: {o['chosen']}"), check(o, p, SPOT[f], f)), file=f, **more)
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
BLUE_, GREEN_ = (31, 95, 191), (46, 125, 50)
at_ = lambda o, p, s, x, y: cut(o, p, s).getpixel((6 + x, 6 + y))
def is_(o, p, s, *want):
    for (x, y), c in want: must(close(at_(o, p, s, x, y), c, 45), ((x, y), at_(o, p, s, x, y), c))
RUNS = [button("Second colour: Blue"), field("Direction", 0)]
BETWEEN = lambda n, c: ["setit", f'#props [aria-label="Colour between {n}"]', c]
shape("three colours", "rect", RUNS + [["hitit", "#props >> Add a colour between"], BETWEEN(1, "#2e7d32")], lambda o, p, s, f: is_(o, p, s, ((4, 40), RED), ((55, 40), GREEN_), ((106, 40), BLUE_)), files=("report.pdf", "quartz.pdf"))
shape("a colour between in another place", "rect", RUNS + [["hitit", "#props >> Add a colour between"], BETWEEN(1, "#2e7d32"), field("Place of colour 1", 80), ["values"]], lambda o, p, s, f: (is_(o, p, s, ((88, 40), GREEN_)), must(not close(at_(o, p, s, 55, 40), GREEN_, 25), at_(o, p, s, 55, 40))))
shape("two colours between, one taken away", "rect", RUNS + [["hitit", "#props >> Add a colour between"], BETWEEN(1, "#2e7d32"), ["hitit", "#props >> Add a colour between"], ["hitit", '#props [aria-label="Remove colour 1"]'], ["values"]], lambda o, p, s, f: must("Colour between 1" in o["values"][0] and "Colour between 2" not in o["values"][0] and len(o["chosen"][0][0][5]["more"]) == 1, o["chosen"]))
for k in CLOSED: shape("from the middle", k, RUNS + [button("From the middle")], lambda o, p, s, f, k=k: (has(BLUE_, 20, 45)(o, p, s, f), is_(o, p, s, ((55 if k != "polygon" else 50, 40), RED)), k == "ellipse" and is_(o, p, s, ((55, 3), BLUE_), ((3, 40), BLUE_), ((107, 40), BLUE_))))
shape("from the middle, then straight again", "rect", RUNS + [button("From the middle"), button("Straight")], lambda o, p, s, f: is_(o, p, s, ((4, 40), RED), ((106, 40), BLUE_)))
shape("colours that run, changed later", "rect", [], lambda o, p, s, f: (is_(o, p, s, ((55, 40), RED), ((3, 3), BLUE_)), must(o["chosen"][-1][0][5]["radial"], o["chosen"][-1])), then=[*RUNS, ["pause", 60], button("From the middle"), ["pause", 80], ["chosen"]], changes=3)
for deg in (360, -360, 999): shape(f"direction {deg}", "rect", [button("Second colour: Blue"), field("Direction", deg), ["values"]], lambda o, p, s, f, d=deg: must(o["values"][0]["Direction"] == str(min(360, d)), o["values"]))
for k in KINDS:
    for d in ("dashed", "dotted"): shape(d, k, [["setit", "#props select", d], field("Thickness", 3)], lambda o, p, s, f: must(re.search(rb"\[[^\]]*\d[^\]]*\][^\[]{1,6}d\b", drawings(p)) or b"Fm" in drawings(p) or b" Do" in drawings(p), "no pattern"))
for v, w in ((0.1, 0.1), (20, 20), (100, 100), (0, 0.1), (999, 100)): shape(f"thickness {v}", "line", [field("Thickness", v), ["values"]], lambda o, p, s, f, w=w: must(float(o["values"][0]["Thickness"]) == w and near(o["chosen"][0][0][5]["width"], w, 0.01), (o["values"], o["chosen"])) ) if v not in (100, 999) else case(f"line thickness {v} [report]", [["press", "shape-line"], ["rest"], *base_look("line"), field("Thickness", v), ["values"], *draw("line", 100, 420), ["chosen"]], lambda o, p, w=w: must(float(o["values"][0]["Thickness"]) == w and near(o["chosen"][0][0][5]["width"], w, 0.01)), file="report.pdf")
for v, w in ((0, 0), (25, 25), (500, 500), (9999, 500), (-3, 0)): shape(f"corners {v}", "rounded", [field("Corners", v), ["values"]], lambda o, p, s, f, w=w: must(float(o["values"][0]["Corners"]) == w and close(cut(o, p, s).getpixel((9, 9)), (255, 255, 255) if w > 10 else RED, 40), (o["values"][0]["Corners"], cut(o, p, s).getpixel((9, 9)))))
for v, w in ((5, 5), (50, 50), (0, 5), (999, 100)): shape(f"opacity {v}", "rect", [field("Opacity", v), ["values"]], lambda o, p, s, f, w=w: must(float(o["values"][0]["Opacity"]) == w and close(cut(o, p, s).getpixel((60, 45)), [255 - (255 - c) * w / 100 for c in RED], 6), cut(o, p, s).getpixel((60, 45))), least=4)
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
case("white-out on a grey ground", [["press", "whiteout"], ["rest"], WO((230, 350, 60, 40))], lambda o, p: must(not ImageChops.difference(*(im.crop((190, 330, 410, 460)) for im in pages_(o, p))).getbbox(), "it shows"), file="sample.pdf")
for c, v in CN.items(): case(f"white-out {c}", [["press", "whiteout"], ["rest"], button(f"Colour: {c}"), WO((56, 60, 210, 28)), ["hitit", '#props [aria-label="The colour of the page there"]']], covered("Quarterly", (56, 60, 210, 28), v), file="report.pdf")
case("white-out: redact instead", [["press", "whiteout"], ["rest"], ["hitit", "#props >> Redact instead"], ["see"]], lambda o, p: must(o["see"][0]["tool"] == "redact"), file="report.pdf")
case("white-out changed later", [["press", "whiteout"], ["rest"], WO((56, 60, 210, 28)), ["press", "edit-all"], ["rest"], ["tap", 0, [160, 74]], ["chosen"], ["values"]], lambda o, p: must(o["chosen"][0], "cannot be chosen"), file="report.pdf")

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
# The words of the last search are still there, and so are those to put in their place.
def find_(name, words, opts, check, steps=(), file="report.pdf", **more):
    case(f"find {name} [{file[:-4]}]", [["press", "find"], ["rest"], *[["hitit", f'.find [data-option="{x}"]'] for x in opts], ["hitit", '.find [aria-label="Find in document"]'], ["key", "a", ["Mod"]], ["write", words], ["pause", 350], ["see"], *steps, *[["hitit", f'.find [data-option="{x}"]'] for x in reversed(opts)]], check, file=file, **more)
def hits(n): return lambda o, p: must(re.search(rf"\b\d+ of {n}\b" if n else "Nothing found", o["see"][0]["side"]), o["see"][0]["side"][:200])
find_("plain", "words", [], hits(3)); find_("small letters stand for capitals", "THIS", [], hits(1)); find_("with capitals", "THIS", ["case"], hits(0)); find_("part of a word", "sent", [], hits(1)); find_("whole words", "sent", ["words"], hits(0))
find_("over the end of a line", "that the text wraps", [], hits(1)); find_("a wildcard", "sent*s", ["wild"], hits(1)); find_("a pattern", r"\$\d+\.\d\d", ["pattern"], hits(4)); find_("a broken pattern", "(ab", ["pattern"], lambda o, p: must("pattern is not complete" in o["see"][0]["side"], o["see"][0]["side"][:200])); find_("Bengali", "বাংলা", [], hits(1)); find_("nothing", "zebra", [], hits(0))
RW = lambda t, b: [["hitit", '.find [aria-label="Replace with"]'], ["key", "a", ["Mod"]], ["write", t], ["hitit", f".find >> {b}"], ["pause", 250], ["see"]]
def replaced(want, n=None): return lambda o, p: must(want in P0(p) and (n is None or P0(p).count(want) == n), P0(p)[:400])
find_("and replace one", "words", [], lambda o, p: must(P0(p).count("terms") == 1, P0(p)[:300]), steps=RW("terms", "Replace")); find_("and replace all", "words", [], lambda o, p: must(P0(p).count("terms") == 3 and "3 matches replaced" in o["toast"], (P0(p)[:300], o["toast"])), steps=RW("terms", "Replace all"))
find_("and replace over the end of a line", "that the text wraps", [], replaced("so this wraps onto"), steps=RW("this wraps", "Replace")); find_("and replace with a pattern", r"\$(\d+)\.(\d\d)", ["pattern"], replaced("12,50 euros"), steps=RW("$1,$2 euros", "Replace all")); find_("and replace with nothing", "important ", [], lambda o, p: must("an paragraph" in P0(p), P0(p)[:80]), steps=[["hitit", '.find [aria-label="Replace with"]'], ["key", "a", ["Mod"]], ["key", "Backspace"], ["hitit", ".find >> Replace"], ["pause", 250]])
def style_kept(o, p): r = look(p, "crimson"); must(r[0][7] == "#cc0000", r)
find_("and replace keeps the look", "red", ["words"], style_kept, steps=RW("crimson", "Replace"))
find_("in another program’s file", "order", [], replaced("parcel"), steps=RW("parcel", "Replace"), file="quartz.pdf"); find_("a price", "€1,250.00", [], replaced("€990.00"), steps=RW("€990.00", "Replace"), file="quartz.pdf")


# ---- Clipping to a shape. Every shape is drawn over the object with the mouse, in the window that the panel or the ribbon opens.
CLIPS = {"Circle": "drag", "Ellipse": "drag", "Rectangle": "drag", "Polygon": "taps", "Connected lines": "taps", "Free curve": "path"}
def over(k, r):
    x, y, w, h = r
    if CLIPS[k] == "drag": return [["drag", 0, [x + 0.2 * w, y + 0.2 * h], [x + 0.8 * w, y + 0.8 * h]]]
    if CLIPS[k] == "taps": return [["tap", 0, [x + 0.5 * w, y + 0.2 * h]], ["tap", 0, [x + 0.8 * w, y + 0.8 * h]], ["tap", 0, [x + 0.2 * w, y + 0.8 * h]], ["key", "Enter"]]
    return [["path", 0, [[x + w * (0.5 + 0.3 * math.cos(a / 4)), y + h * (0.5 + 0.3 * math.sin(a / 4))] for a in range(26)]]]
def seen(r, least=40):
    """Nothing outside of the shape is left, what is inside looks as before, and the frame is as small as the shape."""
    def g(o, p, *_):
        outside(o, p, r, least=least); a, b = pages_(o, p); x, y, w, h = r
        for u, v in ((0.08, 0.08), (0.92, 0.08), (0.08, 0.92), (0.92, 0.92), (0.5, 0.1), (0.1, 0.5)): must(color(b, x + u * w, y + v * h) == (255, 255, 255), f"something is left at {u}, {v}")
        must(close(color(b, x + 0.5 * w, y + 0.55 * h), color(a, x + 0.5 * w, y + 0.55 * h), 30), (color(b, x + 0.5 * w, y + 0.55 * h), color(a, x + 0.5 * w, y + 0.55 * h)))
        q = rect(o); must(q[2] < 0.66 * w and q[3] < 0.66 * h and len(o["chosen"][-1]) == 1, q)
    return g
UNCLIP = [["hitit", "#props >> Remove clipping"], ["pause", 120]]
# The round picture is itself clipped in its file: all of it is shown then.
def whole(o, p, r, n):
    if n == "picture": r = (357.75, 141.75, 120, 90); outside(o, p, r); must(all(near(x, y, 1) for x, y in zip(rect(o), r)) and color(pages_(o, p)[1], 361, 145) != (255, 255, 255), rect(o)); return
    a, b = pages_(o, p); d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 40 else 0); must(d.histogram()[255] <= 3, d.getbbox()); must(all(near(x, y, 1) for x, y in zip(rect(o), r)), (rect(o), r))
for k in CLIPS:
    obj(f"clipped to a shape, {k}", lambda r, k=k: [button(f"Clip to a shape: {k}"), ["pause", 60], *over(k, r), ["pause", 150]], lambda o, p, r, n: seen(r, 20)(o, p), only=BIG)
    obj(f"clipped from the ribbon, {k}", lambda r, k=k: [["menu", "object-clip", k], ["pause", 60], *over(k, r), ["pause", 150]], lambda o, p, r, n: seen(r)(o, p), only=["picture"])
    obj(f"clipping taken away, {k}", lambda r, k=k: [button(f"Clip to a shape: {k}"), ["pause", 60], *over(k, r), ["pause", 150], *UNCLIP], whole, only=BIG, changes=2)
obj("clipping taken away from the ribbon", lambda r: [button("Clip to a shape: Circle"), ["pause", 60], *over("Circle", r), ["pause", 150], ["menu", "object-clip", "Remove clipping"], ["pause", 120]], whole, only=["picture"], changes=2)
obj("clipping taken away from the menu", lambda r: [button("Clip to a shape: Circle"), ["pause", 60], *over("Circle", r), ["pause", 150], ["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Remove clipping"], ["pause", 120]], whole, only=["picture"], changes=2)
obj("a circle is as wide as high", lambda r: [button("Clip to a shape: Circle"), ["pause", 60], ["drag", 0, [r[0] + 5, r[1] + 5], [r[0] + 65, r[1] + 45]], ["pause", 150]], lambda o, p, r, n: must(near(rect(o)[2], rect(o)[3], 0.6), rect(o)), only=["picture"])
for n_, s_ in (("Escape", [["key", "Escape"]]), ("Cancel", [["hitit", "#props >> Cancel"]])): obj(f"clipping given up with {n_}", lambda r, s_=s_: [button("Clip to a shape: Rectangle"), ["pause", 60], *s_, ["pause", 100]], lambda o, p, r, n: must(not o["changed"] and len(o["chosen"][-1]) == 1, o["chosen"]), only=["picture"])
obj("clipping beside the object is refused", lambda r: [button("Clip to a shape: Rectangle"), ["pause", 60], ["drag", 0, [r[0] + r[2] + 20, 30], [r[0] + r[2] + 60, 60]]], lambda o, p, r, n: must(not o["changed"]), only=["picture"], toast="shape")
three("clipped together", [button("Clip to a shape: Ellipse"), ["pause", 60], ["drag", 0, [150, 150], [440, 280]], ["pause", 150]], lambda o, p: (outside(o, p, *R3), must(len(rects(o)) == 3 and near(hull(rects(o))[0], 150, 1) and near(hull(rects(o))[1], 150, 6), rects(o))))
three("clipping taken away together", [button("Clip to a shape: Ellipse"), ["pause", 60], ["drag", 0, [150, 150], [440, 280]], ["pause", 150], *UNCLIP], lambda o, p: must(all(near(a, b, 1) for x, y in zip(rects(o), R3[:2] + [(357.75, 141.75, 120, 90)]) for a, b in zip(x, y)), rects(o)), changes=2)
case("a clipped shape keeps its clipping when its colour changes", [["press", "shape-rect"], ["rest"], *base_look("rect"), *draw("rect", 100, 420), ["chosen"], button("Clip to a shape: Ellipse"), ["pause", 60], ["drag", 0, [110, 430], [200, 490]], ["pause", 150], button("Fill: Blue"), ["pause", 150]], lambda o, p: (outside(o, p, AREA("report.pdf")), must(color(pages_(o, p)[1], 104, 424) == (255, 255, 255) and close(color(pages_(o, p)[1], 155, 460), (31, 95, 191), 6))), file="report.pdf", changes=3)

# Clippings that other programs made: around one picture (safe), and around a group in a form (it has to stay).
if FRESH:
    def program(name, content, **forms):
        w = pypdf.PdfWriter(); w.append(str(SAMPLES / "report.pdf")); pg = w.pages[0]; res = pg["/Resources"].get_object(); xo = res.get("/XObject", DictionaryObject()).get_object()
        x = DecodedStreamObject(); x.set_data(im_.tobytes()); x.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Image"), N("/Width"): NumberObject(40), N("/Height"): NumberObject(30), N("/ColorSpace"): N("/DeviceRGB"), N("/BitsPerComponent"): NumberObject(8)}); xo[N("/Zpic")] = w._add_object(x)
        for k, c in forms.items():
            s = DecodedStreamObject(); s.set_data(c); s.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Form"), N("/BBox"): ArrayObject([NumberObject(v) for v in (100, 300, 160, 380)]), N("/Resources"): DictionaryObject()}); xo[N("/" + k)] = w._add_object(s)
        res[N("/XObject")] = xo
        res[N("/Shading")] = DictionaryObject({N("/Zs"): DictionaryObject({N("/ShadingType"): NumberObject(2), N("/ColorSpace"): N("/DeviceRGB"), N("/Coords"): ArrayObject([NumberObject(v) for v in (300, 0, 420, 0)]), N("/Function"): DictionaryObject({N("/FunctionType"): NumberObject(2), N("/Domain"): ArrayObject([NumberObject(0), NumberObject(1)]), N("/C0"): ArrayObject([NumberObject(v) for v in (1, 0, 0)]), N("/C1"): ArrayObject([NumberObject(v) for v in (0, 0, 1)]), N("/N"): NumberObject(1)})})})
        s = DecodedStreamObject(); s.set_data(b"q " + pg.get_contents().get_data() + b"\nQ " + content); pg[N("/Contents")] = w._add_object(s); w.write(OUT / name)
    im_ = im.convert("RGB").resize((40, 30))
    program("clipped.pdf", b"q 120 310 80 50 re W n 160 0 0 120 80 280 cm /Zpic Do Q")
    program("group.pdf", b"/Zf Do", Zf=b"0.8 0.1 0.1 rg 90 290 40 60 re f 0.1 0.3 0.8 rg 140 320 50 50 re f")
    program("shading.pdf", b"q 300 300 120 80 re W n /Zs sh Q")
case("a clipping from another program is taken away", EDIT + [["tap", 0, [150, 460]], ["chosen"], *UNCLIP, ["chosen"]], lambda o, p: (outside(o, p, (80, 392, 160, 120)), must(near(rect(o, 0)[2], 80, 1) and near(rect(o)[2], 160, 1) and near(rect(o)[3], 120, 1), o["chosen"]), must(color(pages_(o, p)[1], 86, 398) != (255, 255, 255))), file="clipped.pdf")
case("a clipping around a group stays, and the panel says why", EDIT + [["tap", 0, [115, 460]], ["values"], ["see"]], lambda o, p: must(not o["changed"] and "belongs to a group" in o["see"][0]["props"], o["see"][0]["props"]), file="group.pdf")
case("an object of a group can be clipped", EDIT + [["tap", 0, [115, 460]], ["chosen"], button("Clip to a shape: Rectangle"), ["pause", 60], ["drag", 0, [105, 450], [120, 480]], ["pause", 150], ["chosen"]], lambda o, p: (outside(o, p, (99, 440, 33, 54)), must(near(rect(o)[2], 15, 1.2) and near(rect(o)[3], 30, 1.2), rect(o))), file="group.pdf")

# The clipping itself is moved and sized, and the picture stays where it is.
CLIPBOX = [["hitit", "#props >> Change clipping…"], ["pause", 60]]
def reclipped(o, p): outside(o, p, (80, 392, 160, 120)); must(all(near(a, b, 1.5) for a, b in zip(rect(o), (120, 432, 40, 50))) and color(pages_(o, p)[1], 170, 440) == (255, 255, 255) and color(pages_(o, p)[1], 130, 440) == color(pages_(o, p)[0], 130, 440), rect(o))
RECLIP = lambda *end: EDIT + [["tap", 0, [150, 460]], ["chosen"], *CLIPBOX, ["handle", ".cropping [data-corner=se]", [-40, 0]], *end, ["pause", 200], ["chosen"]]
case("a clipping from another program is made smaller", RECLIP(["hitit", "#props >> Apply"]), reclipped, file="clipped.pdf"); case("a clipping made smaller with Enter", RECLIP(["key", "Enter"]), reclipped, file="clipped.pdf")
case("a changed clipping given up with Escape", RECLIP(["key", "Escape"]), lambda o, p: must(not o["changed"]), file="clipped.pdf")
case("a clipping dragged to another part", EDIT + [["tap", 0, [150, 460]], ["chosen"], *CLIPBOX, ["drag", 0, [150, 460], [110, 440]], ["hitit", "#props >> Apply"], ["pause", 200], ["chosen"]], lambda o, p: (outside(o, p, (80, 392, 160, 120)), must(all(near(a, b, 2) for a, b in zip(rect(o), (80, 412, 80, 50))), rect(o))), file="clipped.pdf")
obj("a round clipping is made larger", lambda r: [button("Clip to a shape: Circle"), ["pause", 60], *over("Circle", r), ["pause", 150], ["chosen"], *CLIPBOX, ["handle", ".cropping [data-corner=se]", [0.12 * r[2], 0.12 * r[3]]], ["hitit", "#props >> Apply"], ["pause", 200]], lambda o, p, r, n: must(rect(o)[2] > rect(o, 1)[2] + 0.05 * r[2] and near(rect(o)[0], rect(o, 1)[0], 1) and color(pages_(o, p)[1], rect(o)[0] + 2, rect(o)[1] + 2) == (255, 255, 255), (rect(o, 1), rect(o))), only=["picture"], changes=2)

# Shadings are things of their own.
SH = (300, 412, 120, 80)
def shade(name, steps, check, **more): case(f"shading: {name}", EDIT + [["menu", "edit-objects", "Shadings"], ["tap", 0, [360, 450]], ["chosen"], *steps, ["pause", 80], ["chosen"]], check, file="shading.pdf", **more)
shade("chosen", [], lambda o, p: must(not o["changed"] and o["chosen"][0][0][0] == "shading" and all(near(a, b, 1) for a, b in zip(rect(o), SH)), o["chosen"]))
shade("moved", [["drag", 0, [330, 440], [310, 500]]], lambda o, p: (outside(o, p, SH, rect(o)), must(near(rect(o)[0], 280, 1.8) and near(rect(o)[1], 472, 1.8), rect(o))))
shade("width 60", [field("Width", 60)], lambda o, p: (outside(o, p, SH), must(near(rect(o)[2], 60, 0.5) and color(pages_(o, p)[1], 356, 450)[2] > 200, rect(o))))
shade("deleted", [["key", "Delete"]], lambda o, p: (outside(o, p, SH), must(color(pages_(o, p)[1], 360, 450) == (255, 255, 255))))
shade("opacity 50", [["setit", "#props input[type=range]", 50]], lambda o, p: (outside(o, p, SH), must(min(color(pages_(o, p)[1], 360, 450)) > 115)))
shade("clipped to a circle", [button("Clip to a shape: Circle"), ["pause", 60], ["drag", 0, [320, 420], [380, 480]], ["pause", 150]], lambda o, p: (outside(o, p, SH), must(near(rect(o)[2], 60, 1) and color(pages_(o, p)[1], 303, 415) == (255, 255, 255), rect(o))))

# The colours of what other programs drew.
def filled(name, steps, check, **more): case(f"fill of a drawing: {name}", EDIT + [["tap", 0, [405, 80]], ["chosen"], *steps, ["pause", 100], ["chosen"]], check, file="turned.pdf", **more)
TRI = (390, 50, 70, 60)         # Green, with its wide side on the left as the page is turned.
def tri(o, p, *want):
    outside(o, p, TRI); must(all(near(a, b, 1.5) for a, b in zip(rect(o), TRI)), rect(o))
    for (x, y), c in want: must(close(color(pages_(o, p)[1], x, y), c, 40), ((x, y), color(pages_(o, p)[1], x, y), c))
filled("another colour", [button("Fill: Red")], lambda o, p: tri(o, p, ((394, 80), RED), ((445, 80), RED)))
filled("two colours", [button("Second colour: Blue")], lambda o, p: (tri(o, p, ((393, 80), (0, 153, 0)), ((453, 80), BLUE_)), must(o["chosen"][1][0][0] == "shading", o["chosen"])))
filled("two colours, the other way round", [button("Second colour: Blue"), ["pause", 80], field("Direction", 180)], lambda o, p: tri(o, p, ((393, 80), BLUE_), ((453, 80), (0, 153, 0))), changes=2)
filled("from the middle, with one between", [button("Second colour: Blue"), ["pause", 80], button("From the middle"), ["pause", 80], ["hitit", "#props >> Add a colour between"], ["pause", 80], BETWEEN(1, "#b3261e")], lambda o, p: tri(o, p, ((425, 80), (0, 153, 0)), ((393, 54), BLUE_)), changes=4)
filled("two colours and back to one", [button("Fill: Red"), ["pause", 80], button("Second colour: Blue"), ["pause", 80], ["hitit", '#props [aria-label="One colour only"]']], lambda o, p: tri(o, p, ((394, 80), RED), ((445, 80), RED)), changes=3)
def mid(o, p, x, y): return color(pages_(o, p)[1], x, y)
shade("another colour at the end", [button("Second colour: Green")], lambda o, p: (outside(o, p, SH), must(close(mid(o, p, 303, 450), (255, 0, 0), 25) and close(mid(o, p, 417, 450), GREEN_, 25), (mid(o, p, 303, 450), mid(o, p, 417, 450)))))
shade("a colour between", [["hitit", "#props >> Add a colour between"], ["pause", 80], BETWEEN(1, "#2e7d32")], lambda o, p: (outside(o, p, SH), must(close(mid(o, p, 360, 450), GREEN_, 25) and close(mid(o, p, 417, 450), (0, 0, 255), 25), mid(o, p, 360, 450))), changes=2)
shade("one colour only", [["hitit", '#props [aria-label="One colour only"]']], lambda o, p: (outside(o, p, SH), must(close(mid(o, p, 303, 450), (255, 0, 0), 5) and close(mid(o, p, 417, 450), (255, 0, 0), 5), mid(o, p, 417, 450))))
shade("from the middle is refused where it ends", [button("From the middle")], lambda o, p: must(not o["changed"]), toast="only its colours")

# ---- The tools of the ribbon: what each one reaches
def reached(kinds): return lambda o, p: must({c[0] for c in o["chosen"][0]} == kinds and not o["changed"], o["chosen"][0])
ALLOF = [["drag", 0, [20, 20], [590, 700]], ["chosen"]]
for l, kinds in (("All", {"text", "image", "path"}), ("Text", {"text"}), ("Pictures", {"image"}), ("Shapes", {"path"})): case(f"Edit objects reaches {l}", [["menu", "edit-objects", l], ["rest"], *ALLOF], reached(kinds), file="pictures.pdf")
case("Edit objects reaches Shadings", [["menu", "edit-objects", "Shadings"], ["rest"], *ALLOF], reached({"shading"}), file="shading.pdf")
case("Edit text leaves pictures alone", [["press", "edit-text"], ["rest"], ["tap", 0, P3[2]], ["chosen"]], lambda o, p: must(o["chosen"] == [[]] and not o["changed"], o["chosen"]), file="pictures.pdf")
for f in BOX:
    case(f"Edit text opens the words [{f[:-4]}]", [["press", "edit-text"], ["rest"], ["edtap", 0, FILES_[f][0]], *END, ["write", " Fin"], *APPLY], lambda o, p, f=f: (E.others(o, p, BOX[f][2]), must("Fin" in raw(p, 0))), file=f)
    case(f"Edit objects chooses a text box as a whole [{f[:-4]}]", [["menu", "edit-objects", "All"], ["rest"], ["tap", 0, FILES_[f][0]], ["typed"], ["chosen"]], lambda o, p: must(o["typed"] == [None] and o["chosen"][0][0][0] == "text" and not o["changed"], o), file=f)
    case(f"Edit objects drags a text box by its words [{f[:-4]}]", [["menu", "edit-objects", "All"], ["rest"], ["drag", 0, FILES_[f][0], [FILES_[f][0][0] + BOX[f][4][0], FILES_[f][0][1] + BOX[f][4][1]]]], lambda o, p, f=f: moved(lambda f: BOX[f][4], None, 1.5)(o, p, f), file=f)
    case(f"Edit objects opens the words with Enter [{f[:-4]}]", [["menu", "edit-objects", "Text"], ["rest"], ["tap", 0, FILES_[f][0]], ["key", "Enter"], ["pause", 250], ["typed"], ["key", "Escape"]], lambda o, p: must(o["typed"][0], o["typed"]), file=f)
case("Edit objects opens the words with a double click", [["menu", "edit-objects", "Text"], ["rest"], ["double", 0, FILES_["report.pdf"][0]], ["pause", 250], ["typed"], ["key", "Escape"]], lambda o, p: must(o["typed"][0] and "This" in o["typed"][0], o["typed"]), file="report.pdf")
case("the panel shows what there is, switched off, while nothing is chosen", EDIT + [["see"], ["values"]], lambda o, p: must(all(t in o["see"][0]["props"] for t in ("Arrange", "Effect", "Clipping", "Centre on the page")) and all(o["values"][0][k] == "off" for k in ("Bring to front", "Centre on the page: both ways", "Clip to a shape: Circle", "Mirror left to right", "To the page: left edges")), o["values"]), file="report.pdf")
case("Edit text shows the text style, switched off, while nothing is chosen", [["press", "edit-text"], ["rest"], ["see"], ["values"]], lambda o, p: must(all(t in o["see"][0]["props"] for t in ("Font", "Paragraph", "Spacing")) and all(any(l.startswith(k) and v == "off" for l, v in o["values"][0].items()) for k in ("Bold", "Italic", "Bullets", "Indent more")) and not o["changed"], (o["see"][0]["props"], o["values"])), file="report.pdf")
HELD = {"shapes": ["shape-line", "shape-arrow", "shape-rect", "shape-rounded", "shape-ellipse", "shape-polygon", "shape-polyline", "shape-curve"], "web-links": ["link-find", "link-list", "link-remove"], "insert": ["attach", "media-add", "insert-pdf", "insert-blank", "whiteout"]}
case("the buttons with a menu hold their tools", [["held"]], lambda o, p: must(all(o["held"][k] == v for k, v in HELD.items()), o["held"]), file="report.pdf")
for m_, c_, check in (("object-order", "Bring to front", OVER), ("object-order", "Send to back", OVER)): case(f"ribbon: {c_}", EDIT + [["tap", 0, P3[0] if "front" in c_ else P3[1]], ["menu", m_, c_], ["pause", 60]], check, file="pictures.pdf")
for c_, (a_, d_) in CENTRES.items(): obj(f"ribbon: Centre on the page: {c_}", [["menu", "object-align", f"Centre on the page: {c_}"], ["pause", 60]], lambda o, p, r, n, a_=a_, d_=d_: now(lambda x, y, w, h: (306 - w / 2 if a_ else x, 396 - h / 2 if d_ else y, w, h), 0.8)(o, p, r, n), only=["picture"])
for e, fn in EDGES.items(): obj(f"ribbon: To the page: {e}", [["menu", "object-align", f"To the page: {e}"], ["pause", 60]], lambda o, p, r, n, fn=fn: now(lambda *a: fn((612, 792), *a), 0.8)(o, p, r, n), only=["picture"])
for e, g in SAME.items(): three(f"ribbon: To each other: {e}", [["menu", "object-align", f"To each other: {e}"]], lambda o, p, g=g: (all_out(o, p), must(max(map(g, rects(o))) - min(map(g, rects(o))) < 0.5, rects(o))))
three("ribbon: spread side to side", [["menu", "object-align", "Same room between, side to side"]], evenly(0)); three("ribbon: spread up and down", [["menu", "object-align", "Same room between, up and down"]], evenly(1))
for c_ in ("Turn left", "Turn right"): obj(f"ribbon: {c_}", [["menu", "object-turn", c_], ["pause", 60]], now(SPIN, 1.2), only=["picture", "turned picture"])
for c_, a_ in (("Mirror left to right", True), ("Mirror top to bottom", False)): obj(f"ribbon: {c_}", [["menu", "object-turn", c_], ["pause", 60]], mirrored(a_), only=["picture"])

# ---- Link and join
JOIN = [["press", "edit-join"], ["rest"]]
TWO = {"report.pdf": ([300, 125], [300, 200]), "quartz.pdf": ([200, 50], [100, 84])}
if "latex.pdf" in FILES_: TWO["latex.pdf"] = ([306, 94], [300, 157])
def kept(o, p): gone = spaceless(B(o["name"])) - spaceless(p); must(o["changed"] and not gone, gone)
for f, (a, b) in TWO.items():
    BOTH = JOIN + [["tap", 0, a], ["tap", 0, b], ["chosen"]]
    def join(name, steps, check, start=BOTH, f=f, **more): case(f"link and join: {name} [{f[:-4]}]", start + steps, check, file=f, **more)
    join("clicks add boxes and leave them out", [["tap", 0, a], ["chosen"]], lambda o, p: must([len(c) for c in o["chosen"]] == [2, 1] and not o["changed"], o["chosen"]))
    join("joined as one paragraph", [["hitit", "#props >> Join as one paragraph"], ["pause", 200], ["chosen"]], lambda o, p: (kept(o, p), must(len(o["chosen"][1]) == 1, o["chosen"])))
    join("linked as one box", [["hitit", "#props >> Link as one box"], ["pause", 200], ["chosen"]], lambda o, p: (kept(o, p), must(len(o["chosen"][1]) == 1, o["chosen"])))
    join("linked, then unlinked", [["hitit", "#props >> Link as one box"], ["pause", 250], ["chosen"], ["hitit", "#props >> Unlink the paragraphs"], ["pause", 250], ["key", "Escape"], ["tap", 0, a], ["chosen"]], lambda o, p: (kept(o, p), must(len(o["chosen"][1]) == 1 and o["chosen"][2][0][4] < o["chosen"][1][0][4] - 15, o["chosen"])), changes=2)
    join("split into lines", [["hitit", "#props >> Split into lines"], ["pause", 250], ["key", "Escape"], ["tap", 0, a], ["chosen"]], lambda o, p: (kept(o, p), must(len(o["chosen"][1]) == 1 and o["chosen"][1][0][4] < 20 < o["chosen"][0][0][4], o["chosen"])), start=JOIN + [["tap", 0, a], ["chosen"]])
case("link and join: buttons are off until there is something to do", JOIN + [["see"], ["off"], ["tap", 0, TWO["report.pdf"][0]], ["off"]], lambda o, p: must({"Join as one paragraph", "Link as one box", "Unlink the paragraphs", "Split into lines"} <= set(o["off"][0]) and "Split into lines" not in o["off"][1] and "Link as one box" in o["off"][1], o["off"]), file="report.pdf")
case("link and join: a frame chooses boxes", JOIN + [["drag", 0, [30, 90], [580, 230]], ["chosen"]], lambda o, p: must(len(o["chosen"][0]) == 2 and {c[0] for c in o["chosen"][0]} == {"text"}, o["chosen"]), file="report.pdf")

# ---- In a view that is turned: the mouse and the arrow keys go where they go on the screen
for t in (1, 2, 3):
    TURN = [["press", "view-right"]] * t + [["rest"]]
    case(f"turned view {t}: picture dragged", TURN + EDIT + [["tap", 0, [410, 150]], ["chosen"], ["drag", 0, [380, 180], [350, 230]], ["pause", 60], ["chosen"]], lambda o, p: now(lambda x, y, w, h: (x - 30, y + 50, w, h), 1.8)(o, p, R3[2], "picture"), file="pictures.pdf")
    case(f"turned view {t}: arrow key", TURN + EDIT + [["tap", 0, [410, 150]], ["chosen"], ["key", "ArrowRight", ["Shift"]], ["pause", 650], ["chosen"]], lambda o, p, t=t: now(lambda x, y, w, h: (x + (0, 0, -10, 0)[t], y + (0, -10, 0, 10)[t], w, h), 0.2)(o, p, R3[2], "picture"), file="pictures.pdf")
    case(f"turned view {t}: text box dragged by its edge", TURN + EDIT + [["drag", 0, [350, 106], [370, 356]]], lambda o, p: moved(20, 250, 1.5)(o, p, "report.pdf"), file="report.pdf")
    case(f"turned view {t}: open text box dragged", TURN + EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["handle", ".grip.s", [0, 50]], *APPLY], lambda o, p, t=t: moved(*((0, 0), (50, 0), (0, -50), (-50, 0))[t], 1.5)(o, p, "report.pdf"), file="report.pdf")
    case(f"turned view {t}: words typed at the click", TURN + EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["write", "zz"], *APPLY], lambda o, p: (E.others(o, p, BOX["report.pdf"][2]), must("zz" in raw(p, 0))), file="report.pdf")
    case(f"turned view {t}: clipped to a circle", TURN + EDIT + [["tap", 0, [410, 150]], ["chosen"], button("Clip to a shape: Circle"), ["pause", 60], *over("Circle", R3[2]), ["pause", 150], ["chosen"]], lambda o, p: seen(R3[2])(o, p), file="pictures.pdf")

# ---- In another app. The server only notes what it would open, and plays the app that saves the file.
if FRESH: (OUT / "nopicture.png").write_bytes(b"this is no picture"); Image.new("RGB", (90, 90), (20, 160, 60)).save(OUT / "green.png"); Image.new("RGB", (90, 90), (30, 60, 200)).save(OUT / "blue.jpg")
USUAL = [["hitit", "#props .fill[aria-haspopup=menu]:enabled"], ["menuitem", "The usual app for pictures"], ["pause", 200]]
def isc(c): return lambda o, p, r, n: (outside(o, p, r), must(close(color(pages_(o, p)[1], r[0] + r[2] / 2, r[1] + r[3] / 2), c, 14), color(pages_(o, p)[1], r[0] + r[2] / 2, r[1] + r[3] / 2)))
WAIT = [["pause", 3300]]
TWOP = ["picture", "turned picture"]
obj("other app: opened in the usual one", USUAL + [["play", None]], lambda o, p, r, n: must(not o["changed"] and o["play"][0][1] == "" and o["play"][0][0].endswith((".png", ".jpg")), o["play"]), only=TWOP)
obj("other app: saved once", USUAL + [["play", str(OUT / "green.png")], *WAIT], isc((20, 160, 60)), only=TWOP)
obj("other app: saved twice is two steps", USUAL + [["play", str(OUT / "green.png")], *WAIT, ["play", str(OUT / "blue.jpg")], *WAIT], isc((30, 60, 200)), only=TWOP, changes=2)
obj("other app: moved here in the meantime", lambda r: USUAL + [["key", "ArrowLeft", ["Shift"]], ["pause", 650], ["play", str(OUT / "green.png")], *WAIT], lambda o, p, r, n: (outside(o, p, r, rect(o)), must(near(rect(o)[0], r[0] - 10, 0.5) and close(color(pages_(o, p)[1], rect(o)[0] + 40, rect(o)[1] + 40), (20, 160, 60)), rect(o))), only=["picture"], changes=2)
obj("other app: what it saved is no picture", USUAL + [["play", str(OUT / "nopicture.png")], ["pause", 12000]], lambda o, p, r, n: must(not o["changed"]), only=["picture"], toast="not a PNG or JPEG")
obj("other app: the picture was deleted here", USUAL + [["key", "Delete"], ["pause", 100], ["play", str(OUT / "green.png")], *WAIT], lambda o, p, r, n: outside(o, p, r), only=["picture"], toast="no longer in the document")
obj("other app: no longer waiting", USUAL + [["hitit", "#props >> Stop waiting"], ["see"], *WAIT], lambda o, p, r, n: must(not o["changed"] and "open in another app" not in o["see"][0]["props"]), only=["picture"])
obj("other app: from the menu of the picture", lambda r: [["context", 0, [r[0] + r[2] / 2, r[1] + r[3] / 2], "Edit in another app"], ["pause", 200], ["play", str(OUT / "green.png")], *WAIT], isc((20, 160, 60)), only=["picture"])
obj("other app: chosen by the person", [["menu", "object-outside", "Choose an app…"], ["type", "/Applications/Paint Example.app"], ["pause", 200], ["play", str(OUT / "green.png")], *WAIT, ["see"], ["menu", "object-outside", "Paint Example"], ["pause", 200], ["play", None], ["hitit", "#props >> Stop waiting"], *USUAL], lambda o, p, r, n: (isc((20, 160, 60))(o, p, r, n), must(o["play"][0][1] == o["play"][1][1] == "/Applications/Paint Example.app" and "Edit in Paint Example" in o["see"][0]["props"], (o["play"], o["see"][0]["props"]))), only=["picture"])
case("other app: a picture of the page's own format goes out as it is", EDIT + [["hitit", "#props >> Add picture"], ["type", str(OUT / "swap.jpg")], ["pause", 200], *USUAL, ["play", None]], lambda o, p: must(o["play"][0][0].endswith(".jpg"), o["play"]), file="report.pdf")

if __name__ == "__main__": main()
