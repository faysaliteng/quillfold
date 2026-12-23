"""Text boxes, shapes, marks on text, stamps, measuring, answers, links, bookmarks, attached files, reports, comparing, articles, sound and video."""
import csv, hashlib
import xml.etree.ElementTree as ET
from collections import Counter
import common
from common import *
FRESH = sys.argv[1:] == []
H = 842
S = str(OUT / "plan.pdf")

# ---- Documents to work on

ONE = [(22, 770, "Garden plan"), (15, 725, "1. The beds"), (11, 700, "The first bed is four metres long and holds the herbs. It gets sun"), (11, 685, "from the morning until noon. Read more at https://example.org/herbs"), (11, 670, "and write to garden@example.org with questions."),
    (15, 620, "2. The paths"), (11, 595, "Paths are covered with gravel. They are one metre wide, so that a cart fits."), (11, 580, "Rain runs off to both sides.")]
TWO = [(15, 770, "3. Watering"), (11, 745, "Water early in the day. A barrel collects the rain from the roof."), (11, 730, "See www.example.com for a table of plants and their needs."), (15, 680, "4. Tools"), (11, 655, "A spade, a rake and a watering can are enough to begin with."), (11, 640, "An old wheelbarrow stands behind the shed.")]
THREE = [(15, 770, "5. Harvest"), (11, 745, "Pick beans in July and pumpkins in October.")]
def D(**k): return DictionaryObject({N("/" + a): N(v) if type(v) is str else v for a, v in k.items()})
def nums(*l): return ArrayObject([FloatObject(v) for v in l])
def text(v): return TextStringObject(v)
def plan(path, pages, colour="0.3 0.5 0.9", notes=()):
    """Three pages; the last one is turned, so its text runs down the page."""
    w = pypdf.PdfWriter()
    f1, f2 = [w._add_object(D(Type="/Font", Subtype="/Type1", BaseFont=b)) for b in ("/Helvetica", "/Helvetica-Bold")]
    draw = ["0.8 0.9 0.8 rg 60 300 240 120 re f", f"{colour} rg 380 420 90 90 re f", ""]
    for k, lines in enumerate(pages):
        p = w.add_blank_page(595, H)
        s = DecodedStreamObject()
        s.set_data((f"q {draw[k]} Q " + " ".join(f"BT /F{1 + (z > 12)} {z} Tf 60 {y} Td ({t}) Tj ET" for z, y, t in lines)).encode())
        p[N("/Contents")] = w._add_object(s)
        p[N("/Resources")] = D(Font=D(F1=f1, F2=f2))
        if k == 2: p[N("/Rotate")] = NumberObject(90)
    made = []
    for page, a, to in notes:
        a = w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/F"): NumberObject(4), **a}))
        if to is not None: a.get_object()[N("/IRT")] = made[to]
        made.append(a)
        w.pages[page].setdefault(N("/Annots"), ArrayObject()).append(a)
    w.write(path)
def remark(kind, rect, words, who, when, **more):
    a = D(Subtype=kind, Rect=nums(*rect), Contents=text(words), M=text(f"D:{when}120000Z"), C=nums(0.8, 0.2, 0.2), **more)
    if who: a[N("/T")] = text(who)
    return a
TALK = [(0, remark("/Highlight", (177, 592, 208, 604), "Too dusty", "Ben Example", "20260301", QuadPoints=nums(177, 604, 208, 604, 177, 592, 208, 592)), None), (0, remark("/Text", (177, 592, 197, 612), "Use bark; \"soft\", quiet", "Ada Example", "20260302"), 0),
    (0, remark("/Text", (177, 592, 197, 612), "", "Ada Example", "20260303", StateModel=text("Review"), State=text("Accepted")), 0), (0, remark("/Square", (320, 320, 400, 380), "Check this", "Ada Example", "20260105"), None),
    (1, remark("/Text", (300, 560, 320, 580), "Buy soon", "", "20260201"), None), (2, remark("/Square", (100, 100, 200, 160), "", "Cyd Example", "20260401"), None), (2, remark("/Text", (100, 100, 120, 120), "", "Cyd Example", "20260402", StateModel=text("Review"), State=text("Rejected")), 5)]
FDF = """%FDF-1.2
1 0 obj << /FDF << /Annots [2 0 R 3 0 R] >> >> endobj
2 0 obj << /Type /Annot /Subtype /Square /Page 0 /Rect [320 320 400 380] /C [0 0 1] /Contents (From a file) /T (Dan Example) /NM (made-by-hand-1) /M (D:20260501120000Z) /F 4 /BS << /W 2 >> >> endobj
3 0 obj << /Type /Annot /Subtype /Text /Page 9 /Rect [10 10 30 30] /Contents (No such page) /NM (made-by-hand-2) >> endobj
trailer << /Root 1 0 R >>
%%EOF
"""
XFDF = """<?xml version="1.0" encoding="UTF-8"?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve"><annots>
<highlight page="0" rect="177,592,208,604" coords="177,604,208,604,177,592,208,592" color="#FFE26E" title="Eva &amp; Co" name="made-x1" date="D:20260502120000Z"><contents>Grüße &lt;here&gt;</contents></highlight>
<text page="0" rect="177,592,197,612" inreplyto="made-x1" name="made-x2" title="Dan Example"><contents>An answer</contents></text>
<ink page="1" rect="95,295,205,405" color="#0000FF" width="3" name="made-x3"><inklist><gesture>100,300;150,400;200,300</gesture></inklist></ink>
</annots></xfdf>
"""
NOTE_FILE, PROGRAM = OUT / "note.txt", OUT / "tool.sh"
if FRESH:
    OUT.mkdir(exist_ok=True)
    pictures()
    plan(S, [ONE, TWO, THREE])
    plan(OUT / "talk.pdf", [ONE, TWO, THREE], notes=TALK)
    plan(OUT / "plan2.pdf", [[(z, y, t.replace("gravel", "bark")) for z, y, t in ONE] + [(11, 540, "A new gate closes the garden at night.")], TWO[:-1], THREE], "0.9 0.5 0.2")
    plan(OUT / "short.pdf", [ONE, TWO])
    shutil.copy(S, OUT / "twin.pdf")
    NOTE_FILE.write_text("Hello\n"); PROGRAM.write_text("#!/bin/sh\necho hi\n"); (OUT / "Grüße 花.txt").write_text(""); (OUT / "fake.png").write_text("no picture")
    (OUT / "in.fdf").write_text(FDF); (OUT / "in.xfdf").write_text(XFDF); (OUT / "bad.fdf").write_text("nothing of the kind")
    im = Image.new("RGB", (60, 30), (0, 0, 0)); im.paste((40, 90, 220), (0, 0, 30, 30)); e = Image.Exif(); e[274] = 6; im.save(OUT / "phone.jpg", quality=95, exif=e)

def case(*a, file="plan.pdf", **more): common.case(*a, file=file, **more)

# ---- Ways to look

def made(name, f): return str(folder(name) / f)
def see(o, k=-1): return o["see"][k]
def annots(p, i=0): return [a.get_object() for a in reader(p).pages[i].get("/Annots", [])]
def floats(l): return [float(v) for v in l]
def close(a, b, by=1.0): return len(a) == len(b) and all(near(float(x), float(y), by) for x, y in zip(a, b))
def rgb(a, key="/C"): return tuple(round(float(v) * 255) for v in a[key])
def hexed(s): return tuple(int(s[k:k + 2], 16) for k in (1, 3, 5))
def seen(p, i, box, dpi=72):
    """The colours in an area of a page, given from the top left, with how often each is there."""
    k = dpi / 72; return Counter(shots(p, dpi)[i].crop([int(v * k) for v in box]).get_flattened_data())
def has(p, i, box, colour, by=4, least=3): return sum(n for c, n in seen(p, i, box).items() if close(c, colour, by)) >= least
def drawn(p, i, dpi=72, base=S): return Mark(shots(base, dpi)[i], shots(p, dpi)[i], dpi).box
def others_same(p, *pages, base=S):
    for i, (a, b) in enumerate(zip(shots(base), shots(p))): must(i in pages or not ImageChops.difference(a, b).getbbox(), f"page {i + 1} has changed as well")
def one(o, p, kind, i=1, base=S):
    l = annots(p, i); assert len(l) == 1, [a["/Subtype"] for a in l]
    assert l[0]["/Subtype"] == kind, l[0]["/Subtype"]
    assert drawn(p, i, base=base), "not drawn"
    others_same(p, i, base=base)
    must(l[0].get("/NM") and l[0].get("/M"), "no name or date")
    return l[0]
def form(a): return a["/AP"]["/N"].get_object()
def inside(a):
    """The drawing of a text box: what it says and the names of its fonts."""
    x = form(a)["/Resources"]["/XObject"]["/T"].get_object()
    return x.get_data().decode("latin1"), [f.get_object()["/BaseFont"] for f in x["/Resources"].get("/Font", {}).values()]
def nothing(o, p): must(not o["changed"], "changed the document all the same")
def says(what): return lambda o, p: must(re.search(what, see(o)["toast"]) and not o["changed"], see(o)["toast"])
SELECT = ["press", "select"]

# ---- Text boxes and callouts
def TB(**more):
    look = {"Font": "", "Size of the letters": 12, "Colour of the letters": "#1e1e1e", "Bold": False, "Frame, on or off": True, "Frame": "#d22d2d", "Width of the frame": 1, "Background, on or off": False, **more}
    return [["press", "mark-textbox"], *[["field", k, v] for k, v in look.items() if not (k == "Frame" and look["Frame, on or off"] is False)]]
OUTSIDE = ["tap", 1, [520, 700]]
def BOX(words="Seen by Kim", at=(80, 260)): return [["tap", 1, list(at)], ["write", words], OUTSIDE]
def tb(name, look, check, words="Seen by Kim"): case(f"textbox {name}", TB(**look) + BOX(words), lambda o, p: check(one(o, p, "/FreeText"), p))
def plain(a, p):
    must(a["/Contents"] == "Seen by Kim" and close(a["/Rect"][:1], [80]) and float(a["/BS"]["/W"]) == 1, (a["/Contents"], a["/Rect"]))
    must(has(p, 1, (75, 255, 200, 290), (210, 45, 45), least=60), "no red frame")
tb("usual look", {}, plain)
for v, want in [("Times New Roman", "Times"), ("Courier New", "Courier"), ("Arial", "Arial"), ("Georgia", "Georgia"), ("Verdana", "Verdana"), ("", "Arial" if os.name == "nt" else "Helvetica")]: tb(f"font {v or 'as it comes'}", {"Font": v}, lambda a, p, want=want: must(all(want in f for f in inside(a)[1]), inside(a)[1]))
for v, want in [(4, 4), (200, 200), (1, 4), (999, 200), (-5, 4)]: tb(f"letters of {v}", {"Size of the letters": v}, lambda a, p, want=want: must({float(x) for x in re.findall(r"([\d.]+) Tf", inside(a)[0])} == {want}, inside(a)[0][:200]), "Ab")
case("textbox letters of no size", TB(**{"Size of the letters": 20}) + [["field", "Size of the letters", ""]] + BOX(), lambda o, p: must(" 20 Tf" in inside(one(o, p, "/FreeText"))[0]))
tb("colour of the letters", {"Colour of the letters": "#0000ff"}, lambda a, p: must(re.search(r"\b0 0 1 rg", inside(a)[0].replace(".00", "")) and has(p, 1, (80, 260, 200, 290), (0, 0, 255), 60), inside(a)[0][:200]))
for b in (True, False): tb(f"bold {'on' if b else 'off'}", {"Bold": b}, lambda a, p, b=b: must(all(("Bold" in f) == b for f in inside(a)[1]), inside(a)[1]))
tb("frame off", {"Frame, on or off": False}, lambda a, p: must(float(a["/BS"]["/W"]) == 0 and not has(p, 1, (75, 255, 200, 290), (210, 45, 45), 60, 1)))
tb("frame in a colour", {"Frame": "#00aa00"}, lambda a, p: must(has(p, 1, (75, 255, 200, 290), (0, 170, 0), least=60)))
for v, want in [(0.5, 0.5), (12, 12), (50, 12), (0, 0.5)]: tb(f"frame of {v}", {"Width of the frame": v}, lambda a, p, want=want: must(float(a["/BS"]["/W"]) == want, a["/BS"]))
tb("background", {"Background, on or off": True, "Background": "#aaddff"}, lambda a, p: must(has(p, 1, (82, 262, 140, 275), (170, 221, 255), least=300)))
case("textbox drawn by dragging", TB() + [["drag", 1, [100, 300], [320, 380]], ["write", "In a wide box"], OUTSIDE], lambda o, p: must(close(one(o, p, "/FreeText")["/Rect"], [100, H - 380, 320, H - 300], 2), annots(p, 1)[0]["/Rect"]))
LONG = "The gate should be painted green before the summer starts, because the wood is getting old and wet."
case("textbox with a long text and a second line", TB() + [["tap", 1, [80, 260]], ["write", LONG], ["key", "Enter"], ["write", "Second line"], OUTSIDE], lambda o, p: (lambda a: must(a["/Contents"] == LONG + "\nSecond line" and float(a["/Rect"][3] - a["/Rect"][1]) > 40 and "Second line" in reader(p).pages[1].extract_text() + a["/Contents"], (a["/Contents"], a["/Rect"])))(one(o, p, "/FreeText")))
case("textbox with other scripts", TB() + BOX("Café Ωμέγα Сад 花园"), lambda o, p: must(one(o, p, "/FreeText")["/Contents"] == "Café Ωμέγα Сад 花园"))
case("textbox left empty", TB() + [["tap", 1, [80, 260]], OUTSIDE], nothing)
case("textbox given up", TB() + [["tap", 1, [80, 260]], ["write", "Not this"], ["key", "Escape"]], nothing)
case("textbox ended by keys", TB() + [["tap", 1, [80, 260]], ["write", "Quick"], ["key", "Enter", ["Mod"]]], lambda o, p: must(one(o, p, "/FreeText")["/Contents"] == "Quick"))
case("textbox on a turned page", TB() + [["tap", 2, [200, 200]], ["write", "Upright"], ["tap", 2, [500, 500]]], lambda o, p: (lambda b: must(b[2] - b[0] > 1.5 * (b[3] - b[1]) and near(b[0], 200, 2) and near(b[1], 200, 2), b))((one(o, p, "/FreeText", 2), drawn(p, 2))[1]))
PUTBOX = TB() + BOX() + [SELECT]
def words_are(w, kind="/FreeText"): return lambda o, p: must(one(o, p, kind)["/Contents"] == w, annots(p, 1)[0]["/Contents"])
case("textbox changed by a double click", [["double", 1, [110, 268]], ["key", "End"], ["write", " now"], OUTSIDE], words_are("Seen by Kim now"), before=PUTBOX)
case("textbox changed by its card", [["tap", 1, [110, 268]], ["hitit", ".card >> Edit text"], ["key", "End"], ["write", " again"], OUTSIDE], words_are("Seen by Kim again"), before=PUTBOX)
case("textbox moved", [["tap", 1, [110, 268]], ["drag", 1, [110, 268], [160, 318]]], lambda o, p: must(close(one(o, p, "/FreeText")["/Rect"][:1] + [H - float(annots(p, 1)[0]["/Rect"][3])], [130, 310], 1.5), annots(p, 1)[0]["/Rect"]), before=PUTBOX)
case("textbox resized", [["tap", 1, [110, 268]], ["shift", ".picked .corner.se", [80, 40]]], lambda o, p: (lambda a, b: must(" 12 Tf" in inside(a)[0] and near(b[2] - b[0], 160 + 80, 2) and near(b[3] - b[1], 30 + 40, 2), (b, a["/Rect"])))(one(o, p, "/FreeText"), drawn(p, 1)), before=PUTBOX)
case("textbox deleted", [["tap", 1, [110, 268]], ["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1)), before=PUTBOX)
def CALLOUT(a, b, i=1): return TB() + [["press", "mark-callout"], ["drag", i, a, b], ["write", "Look here"], ["tap", i, [540, 60 if i == 2 else 780]]]
for name, a, b in [("right", [100, 500], [260, 520]), ("left", [480, 560], [300, 580]), ("up", [300, 640], [260, 480]), ("down", [300, 460], [260, 640])]:
    case(f"callout to the {name}", CALLOUT(a, b), lambda o, p, a=a: (lambda x: must(x["/IT"] == "/FreeTextCallout" and close(x["/CL"][:2], [a[0], H - a[1]], 1.5) and has(p, 1, (a[0] - 12, a[1] - 12, a[0] + 12, a[1] + 12), (210, 45, 45), 60, 8), x.get("/CL")))(one(o, p, "/FreeText")))
case("callout by a click", TB() + [["press", "mark-callout"], ["tap", 1, [200, 600]], ["write", "Short"], ["tap", 1, [540, 780]]], lambda o, p: must(close(one(o, p, "/FreeText")["/CL"][:2], [200, H - 600], 1.5), annots(p, 1)[0]["/CL"]))
case("callout on a turned page", CALLOUT([200, 200], [400, 300], 2), lambda o, p: must(one(o, p, "/FreeText", 2)["/IT"] == "/FreeTextCallout" and has(p, 2, (190, 190, 210, 210), (210, 45, 45), 60, 8)))
case("callout with its tip moved", [["double", 1, [290, 520]], ["shift", ".knob", [-40, 60]], ["tap", 1, [540, 780]]], lambda o, p: must(close(one(o, p, "/FreeText")["/CL"][:2], [60, H - 560], 2), annots(p, 1)[0]["/CL"]), before=CALLOUT([100, 500], [260, 520]) + [SELECT])

# ---- Polygon, cloud, open shape, area highlight
PTS = [[100, 260], [240, 280], [220, 380], [110, 360]]
def taps(l): return [["tap", 1, p] for p in l]
def SHAPE(id, **more): return [["press", f"mark-{id}"], *[["field", k, v] for k, v in {"Colour": "#d22d2d", "Line width": 2, **({} if id == "polyline" else {"Fill, on or off": False}), **more}.items()]]
def corners(a): return len(a["/Vertices"]) // 2
for id, kind in [("polygon", "/Polygon"), ("cloud", "/Polygon"), ("polyline", "/PolyLine")]:
    shut = id != "polyline"
    def whole(o, p, id=id, kind=kind):
        a = one(o, p, kind); must(close(a["/Vertices"], [v for x, y in PTS for v in (x, H - y)]), a["/Vertices"]); must((a.get("/BE", {}).get("/S") == "/C") == (id == "cloud"), "cloud or not"); b = drawn(p, 1); must(close(b, [100, 260, 240, 380], 9 if id == "cloud" else 3), b)
    case(f"{id} by clicks and Enter", SHAPE(id) + taps(PTS) + [["key", "Enter"]], whole)
    case(f"{id} ended by a double click", SHAPE(id) + taps(PTS[:3]) + [["double", 1, PTS[3]]], lambda o, p, k=kind: must(corners(one(o, p, k)) == 4, annots(p, 1)[0]["/Vertices"]))
    if shut: case(f"{id} ended on the first corner", SHAPE(id) + taps(PTS + PTS[:1]), lambda o, p, k=kind: must(corners(one(o, p, k)) == 4))
    case(f"{id} with a corner taken back", SHAPE(id) + taps(PTS) + [["key", "Backspace"], ["key", "Enter"]], lambda o, p, k=kind: must(corners(one(o, p, k)) == 3))
    case(f"{id} given up", SHAPE(id) + taps(PTS) + [["key", "Escape"]], nothing)
    case(f"{id} with too few corners", SHAPE(id) + taps(PTS[:2 if shut else 1]) + [["key", "Enter"]], nothing)
    case(f"{id} with Shift", SHAPE(id) + [["tap", 1, [100, 260]], ["tap", 1, [240, 275], {"held": ["Shift"]}], ["tap", 1, [240, 380]], ["key", "Enter"]], lambda o, p, k=kind: must(near(one(o, p, k)["/Vertices"][1], annots(p, 1)[0]["/Vertices"][3], .05)))
    case(f"{id} in a colour", SHAPE(id, **{"Colour": "#0044cc"}) + taps(PTS) + [["key", "Enter"]], lambda o, p, k=kind: must(rgb(one(o, p, k)) == (0, 68, 204) and has(p, 1, (90, 250, 250, 390), (0, 68, 204), 40, 60)))
    for v, want in [(0.5, 0.5), (30, 30), (0, 0.5), (90, 30)]: case(f"{id} line of {v}", SHAPE(id, **{"Line width": v}) + taps(PTS) + [["key", "Enter"]], lambda o, p, k=kind, want=want: must(float(one(o, p, k)["/BS"]["/W"]) == want))
    if shut: case(f"{id} filled", SHAPE(id, **{"Fill, on or off": True, "Fill": "#ff8800"}) + taps(PTS) + [["key", "Enter"]], lambda o, p, k=kind: must(rgb(one(o, p, k), "/IC") == (255, 136, 0) and not has(p, 1, (150, 300, 190, 340), (255, 255, 255), 2, 1)))
    case(f"{id} moved and deleted", [["tap", 1, [170, 270]], ["drag", 1, [170, 270], [220, 310]], ["see"], ["tap", 1, [220, 310]], ["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1)), before=SHAPE(id) + taps(PTS) + [["key", "Enter"], SELECT], changes=2)
    case(f"{id} moved", [["tap", 1, [170, 270]], ["drag", 1, [170, 270], [220, 310]]], lambda o, p, k=kind: must(close(one(o, p, k)["/Vertices"][:2], [150, H - 300], 1.5), annots(p, 1)[0]["/Vertices"]), before=SHAPE(id) + taps(PTS) + [["key", "Enter"], SELECT])
AREA = [["press", "mark-area"], ["field", "Colour", "#ffe26e"]]
case("area highlight", AREA + [["drag", 0, [55, 125], [420, 195]]], lambda o, p: must(close(one(o, p, "/Highlight", 0)["/QuadPoints"], [55, 717, 420, 717, 55, 647, 420, 647], 1.5) and has(p, 0, (55, 125, 420, 195), (255, 226, 110), least=9000) and has(p, 0, (55, 125, 420, 195), (0, 0, 0), 60, 100), "the letters must stay readable"))
case("area highlight in a colour", AREA + [["field", "Colour", "#88ff88"], ["drag", 1, [100, 260], [300, 330]]], lambda o, p: must(rgb(one(o, p, "/Highlight")) == (136, 255, 136)))
case("area highlight only clicked", AREA + [["tap", 1, [100, 260]]], nothing)

# ---- Marks on text, suggestions, eraser
case("squiggly line", [["press", "mark-squiggly"], ["field", "Colour", "#d22d2d"], ["dragtext", 0, "holds", "morning"]], lambda o, p: must(len(one(o, p, "/Squiggly", 0)["/QuadPoints"]) == 16 and rgb(annots(p)[0]) == (210, 45, 45)))
case("squiggly line in a colour", [["press", "mark-squiggly"], ["field", "Colour", "#00aa88"], ["dragtext", 0, "holds", "herbs"]], lambda o, p: must(rgb(one(o, p, "/Squiggly", 0)) == (0, 170, 136)))
MORE = lambda a, b, item: [["dragtext", 0, a, b], ["hitit", ".selection-bar >> More"], ["hitit", item]]
case("squiggly line from the selection", MORE("holds", "herbs", "Squiggly line"), lambda o, p: one(o, p, "/Squiggly", 0))
# On the turned page the text runs down: the line must lie to the left of the letters, along all of them.
for id, kind, at in [("underline", "/Underline", 0.07), ("strikeout", "/StrikeOut", 0.45), ("squiggly", "/Squiggly", 0.08)]:
    def along(o, p, kind=kind):
        q = floats(one(o, p, kind, 2)["/QuadPoints"]); b = drawn(p, 2, 144); must(b[3] - b[1] > 8 * (b[2] - b[0]), b); must(near(b[1], min(q[::2]), 2) and near(b[3], max(q[::2]), 2), (b, q))
    case(f"{id} on text that runs down", [["press", f"mark-{id}"], ["field", "Colour", "#d22d2d"], ["dragtext", 2, "beans", "pumpkins"]], along)
def pair(o, p, words="bark", i=0):
    l = annots(p, i); by = {a["/Subtype"]: a for a in l}; must(set(by) == {"/Caret", "/StrikeOut"} and len(l) == 2, [a["/Subtype"] for a in l])
    must(by["/Caret"]["/Contents"] == words and by["/StrikeOut"]["/RT"] == "/Group" and by["/StrikeOut"]["/IRT"].get_object()["/NM"] == by["/Caret"]["/NM"], "not one group"); return by
SUGGEST = [["press", "mark-replace"], ["field", "Colour", "#d22d2d"], ["dragtext", 0, "gravel", "gravel"], ["write", "bark"], ["hitit", ".card >> Suggest"]]
case("replace", SUGGEST, lambda o, p: (lambda by: must(close(by["/StrikeOut"]["/QuadPoints"][:1], [177], 3)))(pair(o, p)))
case("replace in a colour", SUGGEST[:1] + [["field", "Colour", "#aa00aa"]] + SUGGEST[2:], lambda o, p: must(all(rgb(a) == (170, 0, 170) for a in pair(o, p).values())))
case("replace from the selection", MORE("gravel", "gravel", "Suggest other words") + [["write", "stones"], ["hitit", ".card >> Suggest"]], lambda o, p: pair(o, p, "stones"))
case("replace on text that runs down", SUGGEST[:2] + [["dragtext", 2, "beans", "beans"], ["write", "peas"], ["hitit", ".card >> Suggest"]], lambda o, p: (lambda r: must(r[3] - r[1] < r[2] - r[0], r))(floats(pair(o, p, "peas", 2)["/Caret"]["/Rect"])))
case("replace given up", SUGGEST[:4] + [["hitit", ".card >> Cancel"]], nothing)
case("replace without words", SUGGEST[:3] + [["hitit", ".card >> Suggest"]], nothing)
case("replace changed later", [["tap", 0, [208, 246]], ["hitit", "[aria-label='Comment text']"], ["key", "a", ["Mod"]], ["write", "wood chips"], ["hitit", ".card >> Save"]], lambda o, p: pair(o, p, "wood chips"), before=SUGGEST + [SELECT])
case("replace deleted", [["tap", 0, [208, 246]], ["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p)), before=SUGGEST + [SELECT])
INSERT = [["press", "mark-caret"], ["field", "Colour", "#d22d2d"], ["tap", 0, [157, 139]], ["write", "and a half"], ["hitit", ".card >> Suggest"]]
case("insert", INSERT, lambda o, p: must(one(o, p, "/Caret", 0)["/Contents"] == "and a half" and near(sum(floats(annots(p)[0]["/Rect"])[::2]) / 2, 157, 5), annots(p)[0]["/Rect"]))
case("insert in a colour", INSERT[:1] + [["field", "Colour", "#008800"]] + INSERT[2:], lambda o, p: must(rgb(one(o, p, "/Caret", 0)) == (0, 136, 0)))
case("insert given up", INSERT[:4] + [["hitit", ".card >> Cancel"]], nothing)
PEN = [["press", "mark-pen"], ["panel", "Line width", "4"], ["panel", "Colour", "#0044cc"], ["drag", 1, [100, 300], [400, 300]]]
for v, want in [(2, 2), (10, 10), (100, 100), (1, 2), (500, 100)]:
    def gap(o, p, want=want): l = [floats(x) for x in one(o, p, "/Ink")["/InkList"]]; must(len(l) == 2 and near(min(l[1][::2]) - max(l[0][::2]), want, 1.5), [x[:2] + x[-2:] for x in l])
    case(f"eraser of {v}", [["press", "mark-eraser"], ["field", "Size of the eraser", v], ["drag", 1, [250, 220], [250, 380]]], gap, before=PEN)
case("eraser over all of it", [["press", "mark-eraser"], ["field", "Size of the eraser", 40], ["drag", 1, [90, 300], [410, 300]]], lambda o, p: must(not annots(p, 1)), before=PEN)
case("eraser beside it", [["press", "mark-eraser"], ["field", "Size of the eraser", 10], ["drag", 1, [100, 500], [200, 500]]], nothing, before=PEN)
case("eraser without a drawing", [["press", "mark-eraser"], ["drag", 1, [100, 500], [200, 500]], ["see"]], says("no drawings"))

# ---- Stamps and tick marks
DATE = r"\d+ \w+ \d{4}|\w+ \d+, \d{4}"
def ST(design="APPROVED", date=True, name=False): return [["press", "stamps"], ["field", "Today’s date", date], ["field", "My name", name], ["hitit", f".stamp-pick[title='{design}']"]]
AT = ["tap", 1, [250, 300]]
def where(a): r = floats(a["/Rect"]); return (r[0] + r[2]) / 2, H - (r[1] + r[3]) / 2, r[2] - r[0], r[3] - r[1]
for t, c in {"APPROVED": (34, 120, 60), "DRAFT": (95, 100, 105), "CONFIDENTIAL": (185, 35, 35), "PAID": (20, 105, 130), "FINAL": (40, 60, 140), "FOR REVIEW": (200, 100, 20)}.items():
    case(f"stamp {t}", ST(t) + [AT], lambda o, p, t=t, c=c: must(t in one(o, p, "/Stamp")["/Contents"] and re.search(DATE, annots(p, 1)[0]["/Contents"]) and close(where(annots(p, 1)[0])[:2], [250, 300]) and has(p, 1, (100, 250, 400, 350), c, 3, 100), annots(p, 1)[0]["/Contents"]))
case("stamp without the date", ST(date=False) + [AT], lambda o, p: must(one(o, p, "/Stamp")["/Contents"] == "APPROVED"))
NAME = lambda n: [["press", "comments-name"], ["dialog", "Your name"], ["field", "Name", n], ["click", "Save"]]
case("stamp with a name that is not known", NAME("") + ST() + [["field", "My name", True], ["dialog", "Your name"], ["click", "Save"], ["rest"], AT], lambda o, p: must(re.fullmatch(rf"APPROVED\W+({DATE})", one(o, p, "/Stamp")["/Contents"]), annots(p, 1)[0]["/Contents"]))
case("stamp with name and date", NAME("Kim Reader") + ST(name=True) + [AT, *NAME("")], lambda o, p: must("Kim Reader" in one(o, p, "/Stamp")["/Contents"] and re.search(DATE, annots(p, 1)[0]["/Contents"]) and annots(p, 1)[0]["/T"] == "Kim Reader", annots(p, 1)[0]["/Contents"]))
OWN = lambda t, look="frame", colour="#aa22cc": ST()[:-1] + [["hitit", "Words…"], ["dialog", "A stamp of your own"], ["set", {"title": t, "color": colour, "look": look}], ["ok"], ["rest"]]
for look in ("frame", "double", "solid"): case(f"stamp of own words, {look}", OWN(f"Got {look}", look) + [AT], lambda o, p, look=look: must(f"Got {look}" in one(o, p, "/Stamp")["/Contents"] and has(p, 1, (100, 250, 400, 350), (170, 34, 204), 3, 60 if look != "solid" else 2000)))
case("stamp of no words", OWN("  "), refused="words")
case("stamp of very many words", OWN("W" * 90) + [AT], lambda o, p: must("W" * 60 in one(o, p, "/Stamp")["/Contents"] and "W" * 61 not in annots(p, 1)[0]["/Contents"] and drawn(p, 1)[0] >= 0 and drawn(p, 1)[2] <= 595))
case("stamp of own words removed", OWN("Short life") + [["hitit", "[aria-label='Remove Short life']"], ["see"]], lambda o, p: must("Short life" not in str(see(o)["labels"]) and not o["changed"], see(o)["labels"]))
PIC = lambda f, wide=120: ST()[:1] + [["field", "Width of picture stamps in points", wide], ["hitit", "Picture…"], ["type", str(OUT / f)], ["rest"]]
case("stamp of a picture with clear parts", PIC("oval.png") + [["tap", 1, [425, 377]]], lambda o, p: must(close(where(one(o, p, "/Stamp")), [425, 377, 120, 60]) and has(p, 1, (400, 360, 450, 390), (0, 0, 255), 6, 500) and has(p, 1, (380, 347, 392, 352), (77, 128, 230), 4, 5), where(annots(p, 1)[0])))
case("stamp of a photo", PIC("green.jpg") + [AT], lambda o, p: must(close(where(one(o, p, "/Stamp"))[2:], [120, 240]) and has(p, 1, (200, 200, 300, 400), (0, 160, 0), 6, 5000)))
case("stamp of a photo from a phone", PIC("phone.jpg") + [AT], lambda o, p: must(close(where(one(o, p, "/Stamp"))[2:], [120, 240]) and has(p, 1, (200, 190, 300, 290), (40, 90, 220), 12, 4000), "not upright"))
case("stamp of what is no picture", PIC("fake.png") + [["see"]], says("(?i)picture"))
for v, want in [(10, 10), (600, 595), (5, 10), (9999, 595)]: case(f"stamp picture width {v}", PIC("oval.png", v) + [AT], lambda o, p, want=want: must(near(where(one(o, p, "/Stamp"))[2], want, 6) and floats(annots(p, 1)[0]["/Rect"])[0] >= -.5, annots(p, 1)[0]["/Rect"]))
case("stamp in the corner of the page", ST() + [["tap", 0, [4, 4]]], lambda o, p: (lambda r: must(r[0] >= 0 and r[3] <= H, r))(floats(one(o, p, "/Stamp", 0)["/Rect"])))
case("stamp on a turned page", ST() + [["tap", 2, [300, 200]]], lambda o, p: (lambda b: must(b[2] - b[0] > 1.8 * (b[3] - b[1]) and near((b[0] + b[2]) / 2, 300, 2) and near((b[1] + b[3]) / 2, 200, 2), b))((one(o, p, "/Stamp", 2), drawn(p, 2))[1]))
PUTSTAMP = ST() + [AT, SELECT]
case("stamp moved", [["tap", 1, [250, 300]], ["drag", 1, [250, 300], [300, 420]]], lambda o, p: must(close(where(one(o, p, "/Stamp"))[:2], [300, 420], 1.5)), before=PUTSTAMP)
case("stamp resized", [["tap", 1, [250, 300]], ["shift", ".picked .corner.se", [60, 5]]], lambda o, p: (lambda w: must(w[2] > 190 and near(w[2] / w[3], 151 / 51, .2), w))(where(one(o, p, "/Stamp"))), before=PUTSTAMP)
case("stamp deleted", [["tap", 1, [250, 300]], ["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1)), before=PUTSTAMP)
TICK = lambda name="Check", size=18, colour="#c82828": [["press", "ticks"], ["hitit", f".ticks [title='{name}']"], ["field", "Colour", colour], ["field", "Size in points", size]]
for name in ["Check", "Double check", "Cross", "Dot", "Ring", "Dash", "Plus", "Triangle", "Star", "Question mark"]:
    case(f"tick mark {name}", TICK(name) + [["tap", 1, [150, 300]]], lambda o, p: (lambda b: must(near((b[0] + b[2]) / 2, 150, 2) and near((b[1] + b[3]) / 2, 300, 2) and has(p, 1, (135, 285, 165, 315), (200, 40, 40), 40, 5), b))((annots(p, 1)[0], drawn(p, 1, 144))[1]))
case("tick mark in a colour", TICK(colour="#0055ff") + [["tap", 1, [150, 300]]], lambda o, p: must(has(p, 1, (135, 285, 165, 315), (0, 85, 255), 30, 5)))
for v, want in [(4, 4), (200, 200), (1, 4), (1000, 200)]: case(f"tick mark of {v}", TICK("Ring", v) + [["tap", 1, [250, 400]]], lambda o, p, want=want: (lambda b: must(near(max(b[2] - b[0], b[3] - b[1]), want, want * .25 + 1.5), b))(drawn(p, 1, 144)))

# ---- Measuring
def SC(way, paper=1, unit="in", real=1, runit="m", width=1, colour="#c82828"): return [["press", f"measure-{way}"], ["field", "Length on paper", paper], ["field", "Unit on paper", unit], ["field", "Length in reality", real], ["field", "Unit in reality", runit], ["field", "Line width", width], ["field", "Colour", colour]]
TWOIN = ["drag", 1, [100, 300], [244, 300]]      # Two inches
def value(a): return float(re.sub(r"[ ,\u202f](?=\d{3})", "", a["/Contents"]).split()[0])
def dist(a, want, unit="m"): must(a["/Subtype"] == "/Line" and a["/IT"] == "/LineDimension" and near(value(a), want, abs(want) * .007 + .005) and a["/Contents"].endswith(" " + unit), a["/Contents"])
for u, per in {"in": 1, "cm": 2.54, "mm": 25.4, "pt": 72}.items(): case(f"distance on paper in {u}", SC("distance", unit=u) + [TWOIN, ["see"]], lambda o, p, per=per: (dist(one(o, p, "/Line"), 2 * per), must(close(annots(p, 1)[0]["/L"], [100, 542, 244, 542]) and annots(p, 1)[0]["/Contents"] in see(o)["props"], annots(p, 1)[0]["/L"])))
for u in ["mm", "cm", "m", "km", "in", "ft", "yd", "mi", "steps"]: case(f"distance in reality in {u}", SC("distance", real=10, runit=u) + [TWOIN], lambda o, p, u=u: dist(one(o, p, "/Line"), 20, u))
for real in (0.001, 1000000): case(f"distance with a scale of 1 to {real}", SC("distance", real=real) + [TWOIN], lambda o, p, real=real: dist(one(o, p, "/Line"), 2 * real))
for v in ("0", "-3", ""): case(f"distance with a wrong scale {v or 'left empty'}", SC("distance", real=5) + [["field", "Length in reality", v], ["field", "Length on paper", v], TWOIN], lambda o, p: dist(one(o, p, "/Line"), 10))
case("distance without a unit", SC("distance", real=5) + [["field", "Unit in reality", ""], TWOIN], lambda o, p: dist(one(o, p, "/Line"), 10))
for v, want in [(0.5, 0.5), (10, 10), (0, 0.5), (50, 10)]: case(f"distance line of {v}", SC("distance", width=v) + [TWOIN], lambda o, p, want=want: must(float(one(o, p, "/Line")["/BS"]["/W"]) == want))
case("distance in a colour", SC("distance", colour="#0066aa") + [TWOIN], lambda o, p: must(rgb(one(o, p, "/Line")) == (0, 102, 170) and has(p, 1, (90, 280, 250, 310), (0, 102, 170), 30, 80)))
case("distance with Shift", SC("distance") + [["drag", 1, [100, 300], [244, 312], ["Shift"]]], lambda o, p: must(near(one(o, p, "/Line")["/L"][1], annots(p, 1)[0]["/L"][3], .05)))
case("distance by two clicks", SC("distance") + taps([[100, 300], [244, 300]]), lambda o, p: dist(one(o, p, "/Line"), 2))
case("distance on a turned page", SC("distance") + [["drag", 2, [200, 300], [416, 300]]], lambda o, p: dist(one(o, p, "/Line", 2), 3))
KNOWN = lambda length, unit: SC("distance") + [["hitit", "From a known length…"], TWOIN, ["dialog", "How long"], ["set", {"real": length, "unit": unit}], ["ok"], ["rest"]]
case("scale from a known length", KNOWN("12", "ft") + [TWOIN], lambda o, p: dist(one(o, p, "/Line"), 12, "ft"))
for l, u, name in [("", "m", "no length"), ("0", "m", "length 0"), ("-4", "m", "a negative length"), ("5", "", "no unit"), ("5", "a very long unit name", "a long unit")]: case(f"scale from {name}", KNOWN(l, u), refused="(?i)length|unit|type|letters")
WAY = [[100, 260], [244, 260], [244, 404]]
case("path length", SC("path") + taps(WAY) + [["key", "Enter"], ["see"]], lambda o, p: must(one(o, p, "/PolyLine")["/IT"] == "/PolyLineDimension" and near(value(annots(p, 1)[0]), 4, .03) and annots(p, 1)[0]["/Contents"] in see(o)["props"], annots(p, 1)[0]["/Contents"]))
case("path length by a double click", SC("path") + taps(WAY[:1]) + [["double", 1, WAY[1]]], lambda o, p: must(near(value(one(o, p, "/PolyLine")), 2, .02)))
case("path length with a corner taken back", SC("path") + taps(WAY) + [["key", "Backspace"], ["key", "Enter"]], lambda o, p: must(near(value(one(o, p, "/PolyLine")), 2, .02)))
case("path length given up", SC("path") + taps(WAY) + [["key", "Escape"]], nothing)
SQUARE = WAY + [[100, 404]]
def area(o, p, want, unit): a = one(o, p, "/Polygon"); must(a["/IT"] == "/PolygonDimension" and near(value(a), want, want * .012) and a["/Contents"].endswith(unit), a["/Contents"])
case("area", SC("area") + taps(SQUARE) + [["key", "Enter"], ["see"]], lambda o, p: (area(o, p, 4, "m²"), must(annots(p, 1)[0]["/Contents"] in see(o)["props"])))
case("area closed on the first corner", SC("area") + taps(SQUARE + SQUARE[:1]), lambda o, p: area(o, p, 4, "m²"))
case("area with a scale", SC("area", real=10, runit="ft") + taps(SQUARE) + [["key", "Enter"]], lambda o, p: area(o, p, 400, "ft²"))
case("area with two corners", SC("area") + taps(SQUARE[:2]) + [["key", "Enter"]], nothing)
case("measurement deleted", [["tap", 1, [170, 300]], ["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1)), before=SC("distance") + [TWOIN, SELECT])

# ---- Answers, status, name, list
SQ = NAME("Kim Reader") + [["press", "mark-square"], ["panel", "Line width", "2"], ["panel", "Colour", "#0044cc"], ["drag", 1, [100, 300], [220, 360]], SELECT]
CARD = [["tap", 1, [160, 330]], ["rest"]]
def thread(o, p, i=1): l = annots(p, i); must(l[0]["/Subtype"] == "/Square", "order"); return l[0], [a for a in l[1:] if a["/Subtype"] == "/Text"]
def answered(*want): return lambda o, p: (lambda a, l: must([x["/Contents"] for x in l] == list(want) and all(x["/IRT"].get_object()["/NM"] == a["/NM"] and x["/T"] == "Kim Reader" for x in l), [x["/Contents"] for x in l]))(*thread(o, p))
case("answer sent by its button", CARD + [["field", "Answer", "Agreed"], ["hitit", ".card [aria-label='Send the answer']"]], answered("Agreed"), before=SQ)
case("answer sent by Enter", CARD + [["hitit", ".card [aria-label='Answer']"], ["write", "Agreed"], ["key", "Enter"]], answered("Agreed"), before=SQ)
case("answer not sent is kept", CARD + [["field", "Answer", "Half done"], ["hitit", ".card >> Save"]], answered("Half done"), before=SQ)
case("answer of blanks", CARD + [["field", "Answer", "   "], ["hitit", ".card [aria-label='Send the answer']"]], nothing, before=SQ)
ANSWER = CARD + [["field", "Answer", "First"], ["hitit", ".card [aria-label='Send the answer']"], ["rest"]]
case("answer deleted", CARD + [["hitit", ".card [aria-label='Delete this answer']"]], answered(), before=SQ + ANSWER)
case("second answer", CARD + [["field", "Answer", "Second"], ["hitit", ".card [aria-label='Send the answer']"]], answered("First", "Second"), before=SQ + ANSWER)
case("comment with answers deleted", CARD + [["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1), annots(p, 1)), before=SQ + ANSWER)
for s in ("Accepted", "Rejected", "Cancelled", "Completed"): case(f"status {s}", CARD + [["field", "Status", s]], lambda o, p, s=s: (lambda a, l: must(len(l) == 1 and l[0]["/State"] == s and l[0]["/StateModel"] == "Review" and l[0]["/IRT"].get_object()["/NM"] == a["/NM"], l))(*thread(o, p)), before=SQ)
case("status taken back", CARD + [["field", "Status", "None"], ["rest"], *CARD, ["see"]], lambda o, p: must([a.get("/State") for a in annots(p, 1)[1:]][-1:] in (["None"], []), [a.get("/State") for a in annots(p, 1)]), before=SQ + CARD + [["field", "Status", "Accepted"]])
case("name on new comments", SQ, lambda o, p: must(one(o, p, "/Square")["/T"] == "Kim Reader"))
case("no name on new comments", NAME("  ") + SQ[len(NAME("")):], lambda o, p: must(not one(o, p, "/Square").get("/T")))
SIDE = [["hitit", "#strip [aria-label='Comments']"], ["rest"]]
def SORT(t): return SIDE + [["hitit", "[aria-label='Order of the list']"], ["hitit", t], ["see"], ["hitit", "[aria-label='Order of the list']"], ["hitit", "By page"]]
def listed(want, heads): return lambda o, p: (lambda s: must(sorted(want, key=s.find) == want and all(w in s for w in want + heads), s))(see(o)["side"].split("Completed", 1)[1])
TALKED = dict(file="talk.pdf")
case("list by page", SIDE + [["see"]], listed(["Page 1", "Too dusty", "Check this", "Page 2", "Buy soon", "Page 3"], ["Accepted", "Rejected", "Use bark"]), **TALKED)
case("list newest first", SORT("Newest first"), listed(["Cyd Example", "Too dusty", "Buy soon", "Check this"], ["2026"]), **TALKED)
case("list by name", SORT("By name"), listed(["No name", "Buy soon", "Check this", "Too dusty", "Cyd Example"], []), **TALKED)
case("list by kind", SORT("By kind"), listed(["Too dusty", "Buy soon", "Check this"], ["Highlight", "Rectangle"]), **TALKED)
def kept(yes, no): return lambda o, p: must(all(w in see(o)["side"] for w in yes) and not any(w in see(o)["side"] for w in no), see(o)["side"])
WORDS = "Only comments with these words"
case("list filtered by words", SIDE + [["field", WORDS, "DUSTY"], ["see"], ["field", WORDS, ""]], kept(["Too dusty"], ["Buy soon", "Check this"]), **TALKED)
case("list filtered by words of an answer", SIDE + [["field", WORDS, "quiet"], ["see"], ["field", WORDS, ""]], kept(["Too dusty"], ["Buy soon"]), **TALKED)
case("list filtered by words that are nowhere", SIDE + [["field", WORDS, "zebra"], ["see"], ["field", WORDS, ""]], kept(["No comment fits"], ["Too dusty"]), **TALKED)
case("list of one person", SIDE + [["field", "Whose comments", "Ada Example"], ["see"], ["field", "Whose comments", ""]], kept(["Too dusty", "Check this"], ["Buy soon", "Page 3"]), **TALKED)
for s, yes, no in [("Accepted", ["Too dusty"], ["Check this"]), ("Rejected", ["Page 3"], ["Too dusty"]), ("None", ["Check this", "Buy soon"], ["Too dusty"]), ("Completed", ["No comment fits"], ["Too dusty"])]: case(f"list with status {s}", SIDE + [["field", "Status", s], ["see"], ["field", "Status", ""]], kept(yes, no), **TALKED)
case("list leads to a comment", SIDE + [["hitit", "#side .remark", 3], ["see"]], lambda o, p: must(see(o)["page"] == 2, see(o)["page"]), **TALKED)
case("list without comments", SIDE + [["see"]], kept(["No comments yet"], []))
case("tool put away after one use", [["press", "keep-tool"], ["see"], ["press", "mark-square"], ["drag", 1, [100, 300], [220, 360]], ["rest"], ["see"], ["press", "keep-tool"]], lambda o, p: must("Select comes back" in see(o, 0)["toast"] and see(o)["tool"] == "select", see(o)["tool"]))
case("tool kept after one use", [["press", "keep-tool"], ["press", "keep-tool"], ["see"], ["press", "mark-square"], ["drag", 1, [100, 300], [220, 360]], ["rest"], ["see"]], lambda o, p: must("stay in the hand" in see(o, 0)["toast"] and see(o)["tool"] == "comment", see(o)["tool"]))

# ---- Reports, export and import
def REPORT(name, f, format): return [["press", "comments-report"], ["dialog", "Report"], ["set", {"format": format}], ["ok"], ["type", made(name, f)], ["rest"], ["done"]]
FACTS = ["Too dusty", "Ben Example", "Ada Example", "2026-03-01", "Accepted", "gravel", "Check this", "Buy soon", "Rejected"]
def all_of(t, extra=()): t = " ".join(t.split()); must(all(f in t for f in FACTS + list(extra)), [f for f in FACTS + list(extra) if f not in t])
def text_report(o, p): all_of(open(made("r1", "r.txt"), encoding="utf-8").read(), ['Use bark; "soft", quiet'])
case("report as text", REPORT("r1", "r.txt", "text"), text_report, **TALKED)
case("report as Markdown", REPORT("r2", "r.md", "markdown"), lambda o, p: (all_of(open(made("r2", "r.md"), encoding="utf-8").read(), ["# "])), **TALKED)
def table(o, p):
    rows = list(csv.reader(open(made("r3", "r.csv"), encoding="utf-8-sig", newline=""))); must(len({len(r) for r in rows}) == 1 and len(rows) >= 5, rows); all_of(" ".join(" ".join(r) for r in rows)); must(any('Use bark; "soft", quiet' in c for r in rows for c in r), rows)
case("report as a table", REPORT("r3", "r.csv", "csv"), table, **TALKED)
case("report as PDF", REPORT("r4", "r.pdf", "pdf"), lambda o, p: (all_of(run("pdftotext", "-layout", made("r4", "r.pdf"), "-")), must("Error" not in run("pdfinfo", made("r4", "r.pdf")))), **TALKED)
case("report without comments", [["press", "comments-report"], ["dialog", "Report"], ["ok"], ["rest"], ["see"]], says("no comments"))
case("report given up", [["press", "comments-report"], ["dialog", "Report"], ["click", "Cancel"]], nothing, **TALKED)
def EXPORT(name, f, kind): return [["press", "comments-export"], ["dialog", "Export comments"], ["set", {"kind": kind}], ["ok"], ["type", made(name, f)], ["rest"], ["see"]]
def fdf_out(o, p):
    b = open(made("e1", "e.fdf"), "rb").read(); must(b.startswith(b"%FDF") and b.count(b"/IRT") >= 3 and all(k in b for k in (b"/Highlight", b"/Square", b"Too dusty", b"/Page 2")), b[:300]); must("exported" in see(o)["toast"], see(o)["toast"])
case("export as FDF", EXPORT("e1", "e.fdf", "fdf"), fdf_out, **TALKED)
def xfdf_out(o, p):
    r = ET.parse(made("e2", "e.xfdf")).getroot(); l = list(r.find("{*}annots")); k = [a.tag.split("}")[1] for a in l]
    must(sorted(k) == sorted(["highlight", "text", "text", "square", "text", "square", "text"]), k); t = next(a for a in l if a.tag.endswith("highlight")); must(t.get("title") == "Ben Example" and t.get("page") == "0" and t.findtext("{*}contents") == "Too dusty", t.attrib)
case("export as XFDF", EXPORT("e2", "e.xfdf", "xfdf"), xfdf_out, **TALKED)
case("export of a stamp alone as XFDF", EXPORT("e3", "e.xfdf", "xfdf"), says("Choose FDF"), before=PUTSTAMP)
case("export of a stamp among others as XFDF", EXPORT("e5", "e.xfdf", "xfdf"), lambda o, p: must("1 comment exported. 1 left out" in see(o)["toast"], see(o)["toast"]), before=PUTSTAMP + PEN)
case("export of a stamp as FDF", EXPORT("e6", "e.fdf", "fdf"), lambda o, p: must("1 comment exported." in see(o)["toast"] and b"/Stamp" in open(made("e6", "e.fdf"), "rb").read(), see(o)["toast"]), before=PUTSTAMP)
IMPORT = lambda f: [["press", "comments-import"], ["type", str(f)], ["rest"], ["see"]]
def fdf_in(o, p): a = one(o, p, "/Square", 0); must(a["/Contents"] == "From a file" and a["/T"] == "Dan Example" and close(a["/Rect"], [320, 320, 400, 380], .5) and rgb(a) == (0, 0, 255) and "1 left out" in see(o)["toast"], (a["/Contents"], see(o)["toast"]))
case("import FDF", IMPORT(OUT / "in.fdf"), fdf_in)
def xfdf_in(o, p):
    a, b = annots(p), annots(p, 1); must([x["/Subtype"] for x in a] == ["/Highlight", "/Text"] and a[0]["/Contents"] == "Grüße <here>" and a[0]["/T"] == "Eva & Co" and a[1]["/IRT"].get_object()["/NM"] == a[0]["/NM"], a); must(b[0]["/Subtype"] == "/Ink" and close(b[0]["/InkList"][0], [100, 300, 150, 400, 200, 300]) and has(p, 1, (95, 435, 205, 545), (0, 0, 255), 60, 60), b)
case("import XFDF", IMPORT(OUT / "in.xfdf"), xfdf_in)
case("import twice", IMPORT(OUT / "in.xfdf"), lambda o, p: must("Nothing was added" in see(o)["toast"] and not o["changed"], see(o)["toast"]), before=IMPORT(OUT / "in.xfdf"))
case("import what is no comment file", IMPORT(OUT / "bad.fdf"), lambda o, p: must(not o["changed"] and see(o)["toast"], see(o)["toast"]))
case("export and import again", [["open", S], *IMPORT(made("e4", "e.fdf"))], lambda o, p: must([(a["/Subtype"], a.get("/Contents"), a.get("/T")) for i in range(3) for a in annots(p, i)] == [(a["/Subtype"], a.get("/Contents"), a.get("/T")) for i in range(3) for a in annots(str(OUT / "talk.pdf"), i)], [a["/Subtype"] for a in annots(p)]), before=EXPORT("e4", "e.fdf", "fdf"), last=True, **TALKED)

# ---- Links
def links(p, i=0): return [a for a in annots(p, i) if a["/Subtype"] == "/Link"]
def target(p, a):
    x = a.get("/A", {}); x = x.get_object() if hasattr(x, "get_object") else x
    if "/URI" in x: return str(x["/URI"])
    d = a.get("/Dest", x.get("/D")); return [k for k, g in enumerate(reader(p).pages) if g.indirect_reference == d[0]][0], [float(v) for v in d[2:] if isinstance(v, (int, float))]
def LINK(a=(100, 560), b=(260, 600), i=0, tool="link-add"): return [["press", tool], ["rest"], ["drag", i, list(a), list(b)], ["rest"]]
PAGE = lambda n: [["set", {"kind": "page"}], ["set", {f"page": n}], ["ok"]]
def to_page(n, rect=(100, 242, 260, 282), i=0): return lambda o, p: (lambda l: must(len(l) == 1 and target(p, l[0])[0] == n and close(l[0]["/Rect"], rect, 1.5), (l, [target(p, a) for a in l])))(links(p, i))
for n in (1, 3): case(f"link to page {n}", LINK() + PAGE(n), to_page(n - 1))
for v in ("", "0", "99", "1.5"): case(f"link to page {v or 'none'}", LINK() + PAGE(v), refused="page|Page")
WEB = lambda u: [["set", {"kind": "web"}], ["set", {"url": u}], ["ok"]]
for u, want in [("https://example.org/a?b=1", "https://example.org/a?b=1"), ("example.org", "https?://example.org/?"), ("someone@example.org", "mailto:someone@example.org")]: case(f"link to {re.sub('[^a-z@.]', '', u)}", LINK() + WEB(u), lambda o, p, want=want: must(len(links(p)) == 1 and (target(p, links(p)[0]) == want or re.fullmatch(want, target(p, links(p)[0]))), target(p, links(p)[0])))
case("link to nothing", LINK() + WEB(""), refused="address")
for u, name in [("javascript:alert(1)", "a script"), ("file:///etc/hosts", "a file"), ("not an address", "words")]: case(f"link to {name}", LINK() + [["set", {"kind": "web"}], ["set", {"url": u}], ["ok"], ["rest"], ["see"]], lambda o, p: must(not o["changed"] and see(o)["toast"], "took it"))
case("link given up", LINK() + [["click", "Cancel"]], nothing)
case("link on a turned page", LINK((200, 200), (300, 260), 2) + PAGE(1), to_page(0, (200, 200, 260, 300), 2))
MADE_LINK = LINK() + PAGE(2)
case("link changed", [["tap", 0, [180, 580]], ["dialog", "Change link"], *PAGE(3)], to_page(2), before=MADE_LINK)
case("link changed to an address", [["tap", 0, [180, 580]], ["dialog", "Change link"], *WEB("https://example.org/x")], lambda o, p: must(target(p, links(p)[0]) == "https://example.org/x"), before=MADE_LINK)
case("link changed back to a page", [["tap", 0, [180, 580]], ["dialog", "Change link"], *PAGE(2)], to_page(1), before=LINK() + WEB("https://example.org/x"))
case("link moved", [["drag", 0, [180, 580], [230, 610]]], to_page(1, (150, 212, 310, 252)), before=MADE_LINK)
case("link resized", [["hover", 0, [180, 580]], ["shift", ".linked .corner.se", [40, 20]]], to_page(1, (100, 222, 300, 282)), before=MADE_LINK)
case("link deleted by key", [["drag", 0, [180, 580], [200, 590]], ["key", "Delete"]], lambda o, p: must(not links(p)), before=MADE_LINK, changes=2)
case("link from selected text", [SELECT] + MORE("gravel", "gravel", "Link") + [["dialog", "Add link"], *PAGE(2)], lambda o, p: (lambda l: must(len(l) == 1 and target(p, l[0])[0] == 1 and close(l[0]["/Rect"][::2], [175, 205], 4), l))(links(p)))
FOLLOW = [["tap", 0, [180, 580]], ["pause", 200], ["see"]]
for t in ("select", "hand"): case(f"link followed with {t}", [["press", t]] + FOLLOW, lambda o, p: must(see(o)["page"] == 1 and not o["changed"], see(o)["page"]), before=MADE_LINK)
PLACE = lambda k: [["dialog", "Cross reference"], ["set", {"place": k}], ["ok"]]
def cross(o, p): l = links(p); t = target(p, l[0]); must(t[0] == 1 and any(near(v, 692, 14) for v in t[1]), t)
case("cross reference from selected text", [SELECT] + MORE("bed", "bed", "Cross reference") + PLACE(4), cross)
case("cross reference from an area", LINK(tool="link-cross") + PLACE(0), lambda o, p: must(target(p, links(p)[0])[0] == 0))
FIND = [["press", "link-find"], ["until", "found"]]
def urls(p): return sorted(t for i in range(3) for a in links(p, i) if isinstance(t := target(p, a), str))
ALL = ["http://www.example.com", "https://example.org/herbs", "mailto:garden@example.org"]
case("addresses found", FIND + [["click", "Make Links"]], lambda o, p: must([u.rstrip("/") for u in urls(p)] == ALL, urls(p)))
case("addresses found, one left out", FIND + [["hitit", ".pick-list input", 1], ["click", "Make Links"]], lambda o, p: must([u.rstrip("/") for u in urls(p)] == ALL[:2], urls(p)))
case("addresses found, none wanted", FIND + [["click", "Cancel"]], nothing)
FOUND = FIND + [["click", "Make Links"], ["rest"]]
case("addresses found twice", [["press", "link-find"], ["pause", 200], ["see"]], says("No web or mail"), before=FOUND)
WEBLINK = [SELECT, ["tap", 0, [310, 154]], ["dialog", "Open this web page"], ["see"]]
case("web link followed, Cancel", WEBLINK + [["click", "Cancel"]], lambda o, p: must("https://example.org/herbs" in see(o)["dialog"], see(o)["dialog"]), before=FOUND)
case("web link followed, Copy", WEBLINK + [["click", "Copy"], ["clip"]], lambda o, p: must(o["clip"] == "https://example.org/herbs", o["clip"]), before=FOUND)
case("mail link followed", [SELECT, ["tap", 0, [170, 169]], ["dialog", "Write a mail"], ["see"], ["click", "Cancel"]], lambda o, p: must("garden@example.org" in see(o)["dialog"], see(o)["dialog"]), before=FOUND)
case("all links, one shown", [["press", "link-list"], ["dialog", "All links"], ["read"], ["hitit", ".pick-list button", -1], ["pause", 200], ["see"]], lambda o, p: must(see(o)["page"] == 1 and all(u.split("/")[2] in o["read"][0] for u in ALL[:2]), (see(o)["page"], o["read"])), before=FOUND)
REMOVE = [["press", "link-remove"], ["dialog", "Remove 3 web links"]]
case("web links removed", REMOVE + [["click", "Remove"], ["rest"]], lambda o, p: must(not urls(p) and len(links(p)) == 1, urls(p)), before=MADE_LINK + FOUND)
case("web links not removed", REMOVE + [["click", "Cancel"]], nothing, before=FOUND)
case("web links removed from the list", [["press", "link-list"], ["dialog", "All links"], ["click", "Remove Web Links…"], ["dialog", "Remove 3 web links"], ["click", "Remove"], ["rest"]], lambda o, p: must(not urls(p)), before=FOUND)
case("web links removed where none are", [["press", "link-remove"], ["pause", 200], ["see"]], says("no web links"))

# ---- Bookmarks
def tree(p):
    """[title, page, height, kids] for each bookmark, and as one line of text."""
    r = reader(p)
    def walk(l):
        out = []
        for x in l:
            if isinstance(x, list): out[-1][3] = walk(x)
            else: out.append([x.title, r.get_destination_page_number(x), x.get("/Top"), []])
        return out
    return walk(r.outline)
def line(l): return " | ".join(t + (f"({line(k)})" if k else "") for t, _, _, k in l)
def flat(l): return [y for x in l for y in [x, *flat(x[3])]]
def books(want): return lambda o, p: must(line(tree(p)) == want, line(tree(p)))
USUAL = "Garden plan(1. The beds | 2. The paths | 3. Watering | 4. Tools)"
HEAD = [["press", "bookmark-headings"], ["until", "Make bookmarks"]]
MAKE = HEAD + [["click", "Make Bookmarks"], ["rest"]]
case("bookmarks from headings", MAKE, lambda o, p: (books(USUAL)(o, p), must([b[1] for b in flat(tree(p))] == [0, 0, 0, 1, 1] and near(flat(tree(p))[1][2], 740, 14), tree(p))))
case("bookmarks from some headings, in place of the others", HEAD + [["hitit", ".pick-list input", 2], ["field", "Instead of the bookmarks that are there", True], ["click", "Make Bookmarks"], ["rest"]], books(USUAL.replace("2. The paths | ", "")), before=MAKE)
case("bookmarks from headings, added to the others", HEAD + [["field", "Instead of the bookmarks that are there", False], ["click", "Make Bookmarks"], ["rest"]], books(f"{USUAL} | {USUAL}"), before=MAKE)
case("bookmarks from headings given up", HEAD + [["click", "Cancel"]], nothing)
OPEN = MAKE + [["hitit", "[aria-label='Open all']"]]
LEAF = lambda t: f".leaf[title='{t}']"
MENU = lambda t, item: [["hitit", LEAF(t), 0, {"button": "right"}], ["hitit", item], ["rest"]]
def bm(name, steps, check, **more): case(f"bookmark {name}", steps, check, before=OPEN, **more)
bm("clicked", [["hitit", LEAF("4. Tools")], ["pause", 100], ["see"]], lambda o, p: must(see(o)["page"] == 1 and not o["changed"], see(o)["page"]))
bm("list folded and opened", [["hitit", "[aria-label='Fold all']"], ["see"], ["hitit", "[aria-label='Open all']"], ["see"]], lambda o, p: must("4. Tools" not in see(o, 0)["side"] and "4. Tools" in see(o)["side"], see(o, 0)["side"]))
bm("folded by its arrow", [["hitit", ".twist"], ["see"]], lambda o, p: must("4. Tools" not in see(o)["side"], see(o)["side"]))
bm("renamed", MENU("3. Watering", "Rename") + [["key", "a", ["Mod"]], ["write", "Water – für Käfer 花"], ["key", "Enter"]], books(USUAL.replace("3. Watering", "Water – für Käfer 花")))
bm("not renamed after all", MENU("3. Watering", "Rename") + [["key", "a", ["Mod"]], ["write", "Never"], ["key", "Escape"]], nothing)
bm("renamed to nothing", MENU("3. Watering", "Rename") + [["key", "a", ["Mod"]], ["key", "Backspace"], ["key", "Enter"]], nothing)
bm("renamed by F2", [["hitit", LEAF("4. Tools")], ["key", "F2"], ["key", "a", ["Mod"]], ["write", "Things"], ["key", "Enter"]], books(USUAL.replace("4. Tools", "Things")))
bm("pointed to another place", [["goto", 2], ["rest"], *MENU("4. Tools", "Point to what is on screen")], lambda o, p: must(flat(tree(p))[-1][:2] == ["4. Tools", 2], tree(p)))
bm("added below another", MENU("4. Tools", "Add one below it") + [["key", "a", ["Mod"]], ["write", "Spades"], ["key", "Enter"]], books(USUAL.replace("4. Tools", "4. Tools(Spades)")), changes=2)
bm("moved up", MENU("4. Tools", "Move up"), books(USUAL.replace("3. Watering | 4. Tools", "4. Tools | 3. Watering")))
bm("moved down", MENU("1. The beds", "Move down"), books(USUAL.replace("1. The beds | 2. The paths", "2. The paths | 1. The beds")))
bm("moved out", MENU("4. Tools", "Move out"), books(USUAL.replace(" | 4. Tools)", ") | 4. Tools")))
bm("moved in", MENU("4. Tools", "Move in, below the one before"), books(USUAL.replace("3. Watering | 4. Tools", "3. Watering(4. Tools)")))
bm("moves that cannot be done", MENU("Garden plan", "Move up") + [["key", "Escape"], *MENU("Garden plan", "Move out"), ["key", "Escape"], *MENU("Garden plan", "Move down"), ["key", "Escape"]], nothing)
bm("dragged into another", [["onto", LEAF("4. Tools"), LEAF("1. The beds")]], books("Garden plan(1. The beds(4. Tools) | 2. The paths | 3. Watering)"))
bm("dragged before another", [["onto", LEAF("4. Tools"), LEAF("2. The paths"), .1]], books("Garden plan(1. The beds | 4. Tools | 2. The paths | 3. Watering)"))
bm("dragged after another", [["onto", LEAF("1. The beds"), LEAF("4. Tools"), .92]], books("Garden plan(2. The paths | 3. Watering | 4. Tools | 1. The beds)"))
bm("dragged into its own child", [["onto", LEAF("Garden plan"), LEAF("2. The paths")]], nothing)
bm("deleted", MENU("2. The paths", "Delete"), books(USUAL.replace("2. The paths | ", "")))
bm("deleted by key", [["hitit", LEAF("1. The beds")], ["key", "ArrowDown"], ["key", "Delete"]], books(USUAL.replace("2. The paths | ", "")))
bm("with others below kept", MENU("Garden plan", "Delete") + [["until", "Delete"], ["click", "Cancel"]], nothing)
bm("with others below deleted alone", MENU("Garden plan", "Delete") + [["until", "Delete"], ["click", "Delete Only This One"], ["rest"]], books("1. The beds | 2. The paths | 3. Watering | 4. Tools"))
bm("with others below deleted with them", MENU("Garden plan", "Delete") + [["until", "Delete"], ["click", "Delete All of Them"], ["rest"]], lambda o, p: must(not tree(p), tree(p)))
case("bookmark for the page on screen", [["goto", 1], ["rest"], ["press", "bookmark-add"], ["rest"], ["key", "a", ["Mod"]], ["write", "Second page"], ["key", "Enter"]], lambda o, p: must([b[:2] for b in flat(tree(p))] == [["Second page", 1]], tree(p)), changes=2)
case("bookmark in another document than the last", [["open", S], ["goto", 1], ["rest"], ["press", "bookmark-add"], ["rest"], ["key", "a", ["Mod"]], ["write", "Fresh"], ["key", "Enter"]], lambda o, p: must([b[:2] for b in flat(tree(p))] == [["Fresh", 1]], tree(p)), before=OPEN + [["hitit", LEAF("3. Watering")], ["hitit", "#strip [aria-label='Comments']"]], file="twin.pdf", last=True)
case("bookmark for selected text", [SELECT] + MORE("morning", "noon", "Bookmark") + [["rest"], ["key", "Enter"]], lambda o, p: must(flat(tree(p))[0][:2] == ["morning until noon", 0] and near(flat(tree(p))[0][2], 697, 12), tree(p)), changes=2)

# ---- Attached files
def sha(f): return hashlib.sha1(Path(f).read_bytes()).hexdigest()
def files(p): return {k: [hashlib.sha1(b).hexdigest() for b in v] for k, v in reader(p).attachments.items()}
ATTACH = lambda *f: [["press", "attach"], ["type", ", ".join(str(OUT / x) for x in f)], ["rest"]]
def attached(*f): return lambda o, p: must(files(p) == {x: [sha(OUT / x)] for x in f} and all(x in run("pdfdetach", "-list", p) for x in f), files(p))
case("file attached", ATTACH("note.txt"), attached("note.txt"))
case("files attached at once", ATTACH("note.txt", "oval.png", "plan2.pdf"), attached("note.txt", "oval.png", "plan2.pdf"), changes=3)
case("empty file with another script in its name", ATTACH("Grüße 花.txt"), attached("Grüße 花.txt"))
case("file attached twice", ATTACH("note.txt"), lambda o, p: must(run("pdfdetach", "-list", p).startswith("2 "), run("pdfdetach", "-list", p)), before=ATTACH("note.txt"))
case("file attached that is not there", ATTACH("missing.bin") + [["see"]], says("Could not read|missing"))
def out(name, f, src): return lambda o, p: must(sha(made(name, f)) == sha(OUT / src))
case("attached file saved", [["hitit", ".item.file [aria-label^='Save']"], ["type", made("f1", "again.png")], ["rest"]], out("f1", "again.png", "oval.png"), before=ATTACH("oval.png"))
case("attached program not saved", [["hitit", ".item.file [aria-label^='Save']"], ["until", "is a program"], ["read"], ["click", "Cancel"]], lambda o, p: must("harm" in o["read"][0], o["read"]), before=ATTACH("tool.sh"))
case("attached program saved", [["hitit", ".item.file [aria-label^='Save']"], ["until", "is a program"], ["click", "Save It Anyway"], ["type", made("f2", "again.sh")], ["rest"]], out("f2", "again.sh", "tool.sh"), before=ATTACH("tool.sh"))
case("attached file removed", [["hitit", ".item.file [aria-label^='Remove']", 0]], attached("oval.png"), before=ATTACH("note.txt", "oval.png"))
PIN = lambda f, words="", i=1: [["press", "pin"], ["tap", i, [200, 400]], ["type", str(OUT / f)], ["until", "Attach a file here"], *([["write", words]] if words else []), ["click", "Attach"], ["rest"]]
def pinned(i, f, words): return lambda o, p: (lambda a: must((a.get("/Contents") == words) and hashlib.sha1(a["/FS"]["/EF"]["/F"].get_object().get_data()).hexdigest() == sha(OUT / f) and close([(drawn(p, i)[0] + drawn(p, i)[2]) / 2, (drawn(p, i)[1] + drawn(p, i)[3]) / 2], [200, 400], 12), (a.get("/Contents"), a["/Rect"])))(one(o, p, "/FileAttachment", i))
case("file on a page with a note", PIN("note.txt", "Read this first"), pinned(1, "note.txt", "Read this first"))
case("file on a turned page without a note", PIN("oval.png", i=2), pinned(2, "oval.png", "oval.png"))
case("file on a page given up", [["press", "pin"], ["tap", 1, [200, 400]], ["type", str(NOTE_FILE)], ["until", "Attach a file here"], ["click", "Cancel"]], nothing)
case("file on a page saved from its card", [SELECT, ["tap", 1, [200, 400]], ["hitit", ".card >> Save file…"], ["type", made("f3", "p.png")], ["rest"]], out("f3", "p.png", "oval.png"), before=PIN("oval.png"))
case("file on a page moved", [SELECT, ["tap", 1, [200, 400]], ["drag", 1, [200, 400], [260, 440]]], lambda o, p: must(close(where(one(o, p, "/FileAttachment"))[:2], [260, 440], 12)), before=PIN("oval.png"))
case("file on a page removed in the list", [["hitit", "#strip [aria-label='Attached files']"], ["rest"]] + [["hitit", ".item.file [aria-label^='Remove']"]], lambda o, p: must(not annots(p, 1)), before=PIN("oval.png"))

# ---- Comparing
COMPARE = lambda f, older="other", looks=True, mine="", theirs="": [["press", "compare"], ["type", str(OUT / f)], ["until", "Which one is the older one"], ["set", {"older": older, "looks": looks, "mine": mine, "theirs": theirs}], ["ok"], ["until", "Report…" if f != "twin.pdf" else "No differences"], ["pause", 300], ["read"]]
def differences(*want): return lambda o, p: must(all(w in o["read"][0] for w in want) and not o["changed"], o["read"][0])
def count(o): return {k: int(n) for n, k in re.findall(r"(\d+) (added|removed|changed|looks different)", o["read"][0])}
case("compare, this one is newer", COMPARE("plan2.pdf") + [["shut"]], lambda o, p: (differences("bark", "gravel")(o, p), must(count(o) == {"removed": 1, "changed": 2, "looks different": 1}, count(o)), must(re.search(r"Removed.*\n+.*gate", o["read"][0]), o["read"][0])))
case("compare, this one is older", COMPARE("plan2.pdf", "this") + [["shut"]], lambda o, p: must(count(o) == {"added": 1, "changed": 2, "looks different": 1} and re.search(r"Added.*\n+.*gate", o["read"][0]), o["read"][0]))
case("compare without the looks", COMPARE("plan2.pdf", looks=False) + [["shut"]], lambda o, p: must("looks different" not in count(o) and count(o)["changed"] == 2, count(o)))
case("compare with the same", COMPARE("twin.pdf") + [["shut"]], differences("No differences were found"))
case("compare with a shorter one", COMPARE("short.pdf") + [["shut"]], differences("Harvest", "Added"))
case("compare, step through", COMPARE("plan2.pdf") + [["hitit", "[aria-label='Next difference']"], ["read"], ["hitit", "[aria-label='Previous difference']"], ["hitit", "[aria-label='Previous difference']"], ["read"], ["shut"]], lambda o, p: must("1 of 4" in o["read"][0] and "2 of 4" in o["read"][1] and "4 of 4" in o["read"][2], [re.findall(r"\d of \d", r) for r in o["read"]]))
for k, (fmt, f) in enumerate([("pdf", "d.pdf"), ("markdown", "d.md"), ("text", "d.txt")]):
    def report(o, p, k=k, f=f):
        t = run("pdftotext", "-layout", made(f"c{k}", f), "-") if f == "d.pdf" else open(made(f"c{k}", f), encoding="utf-8").read(); must(all(w in t for w in ("gravel", "bark", "wheelbarrow", "gate", "plan2.pdf", "plan.pdf")), t[:300])
    case(f"compare, report as {fmt}", COMPARE("plan2.pdf") + [["click", "Report…"], ["until", "Report of the differences"], ["set", {"format": fmt}], ["ok"], ["type", made(f"c{k}", f)], ["rest"], ["shut"]], report)
case("compare one page of each", COMPARE("plan2.pdf", mine="2", theirs="2") + [["shut"]], lambda o, p: (differences("wheelbarrow", "page 2")(o, p), must(count(o).get("changed") == 1 and not {"added", "removed"} & set(count(o)) and "gravel" not in o["read"][0], o["read"][0])))
case("compare pages with other numbers", COMPARE("plan2.pdf", mine="1-2", theirs="2", looks=False) + [["shut"]], lambda o, p: must(count(o)["changed"] == 1 and count(o)["added"] >= 3 and "removed" not in count(o) and re.search(r"Changed\s+page 2\b", o["read"][0]), o["read"][0]))
case("compare one page, report", COMPARE("plan2.pdf", mine="2", theirs="2-3") + [["click", "Report…"], ["until", "Report of the differences"], ["set", {"format": "text"}], ["ok"], ["type", made("c7", "d.txt")], ["rest"], ["shut"]], lambda o, p: (lambda t: must("plan.pdf (pages 2)" in t and "plan2.pdf (pages 2-3)" in t and "Pages only in the first document: 3." in t and "page 2 of the first document, page 2 of the second" in t, t))(open(made("c7", "d.txt"), encoding="utf-8").read()))
for v in ("4", "0", "2-1", "all"): case(f"compare page {v}", [["press", "compare"], ["type", str(OUT / "plan2.pdf")], ["until", "Which one is the older one"], ["set", {"theirs": v}], ["ok"]], refused="page numbers of .plan2.pdf. from 1 to 3")
case("compare, swapped", COMPARE("plan2.pdf") + [["click", "Swap Older and Newer"], ["until", "Report…"], ["pause", 300], ["read"], ["click", "Swap Older and Newer"], ["until", "Report…"], ["pause", 300], ["read"], ["shut"]], lambda o, p: must(count(o) == {"removed": 1, "changed": 2, "looks different": 1} and count({"read": o["read"][1:]}) == {"added": 1, "changed": 2, "looks different": 1} and re.search(r"bark\W+gravel", o["read"][0]) and re.search(r"gravel\W+bark", o["read"][1]) and o["read"][2] == o["read"][0], o["read"]))
OWN = COMPARE("plan2.pdf") + [["click", "Colours…"], ["set", {"changed": "#1020c0"}], ["ok"], ["style", ".compare .item.changed", "borderLeftColor"], ["style", ".compare .item.removed", "borderLeftColor"]]
case("compare with own colours", OWN + [["shut"]] + COMPARE("plan2.pdf") + [["style", ".compare .item.changed", "borderLeftColor"], ["shut"]], lambda o, p: must(o["style"] == ["rgb(16, 32, 192)", "rgb(200, 54, 43)", "rgb(16, 32, 192)"], o["style"]))
case("compare with the usual colours again", OWN + [["click", "Colours…"], ["set", {"usual": True}], ["ok"], ["style", ".compare .item.changed", "borderLeftColor"], ["shut"]], lambda o, p: must(o["style"][-1] == "rgb(201, 138, 16)", o["style"]))
# ---- The list of cross references, and the letters of the bookmarks
REFS = [SELECT] + MORE("gravel", "gravel", "Link") + [["dialog", "Add link"], *PAGE(3), SELECT] + MORE("bed", "bed", "Link") + [["dialog", "Add link"], *PAGE(2), ["press", "link-refs"], ["rest"], ["pause", 200]]
def listed(o, n, *words): t = o["count"][n]; at = [t[1].find(w) for w in words]; must(t[0] == len(words) and -1 not in at and at == sorted(at), t)
def frames(p): return [([round(float(v) * 255) for v in a["/C"]], float(a["/BS"]["/W"])) if "/BS" in a else None for i in range(3) for a in links(p, i)]
case("list of cross references", REFS + [["count", ".ref"], ["field", "Order of the references", "goal"], ["count", ".ref"], ["field", "Order of the references", "text"], ["count", ".ref"], ["field", "Order of the references", "place"], ["count", ".ref"]], lambda o, p: (listed(o, 0, "bed", "gravel"), listed(o, 1, "bed", "gravel"), listed(o, 2, "bed", "gravel"), listed(o, 3, "bed", "gravel"), must("Page 1 to page 2: 3. Watering" in o["count"][0][1] and "Page 1 to page 3: 5. Harvest" in o["count"][0][1], o["count"][0])), changes=2)
case("cross references by where they lead", [SELECT] + MORE("gravel", "gravel", "Link") + [["dialog", "Add link"], *PAGE(2), SELECT] + MORE("bed", "bed", "Link") + [["dialog", "Add link"], *PAGE(3), ["press", "link-refs"], ["rest"], ["pause", 200], ["count", ".ref"], ["field", "Order of the references", "goal"], ["count", ".ref"]], lambda o, p: (listed(o, 0, "bed", "gravel"), listed(o, 1, "gravel", "bed")), changes=2)
case("cross references filtered", REFS + [["field", "Only references with these words", "harvest"], ["count", ".ref"], ["field", "Only references with these words", ""], ["count", ".ref"]], lambda o, p: (listed(o, 0, "gravel"), listed(o, 1, "bed", "gravel")), changes=2)
case("cross reference gone to", REFS + [["hitit", "#side [aria-label^='Go where gravel']"], ["pause", 200], ["see"]], lambda o, p: must(see(o)["page"] == 2, see(o)["page"]), changes=2)
case("cross reference changed in the list", REFS + [["hitit", "#side [aria-label^='Change gravel']"], ["dialog", "Change link"], *PAGE(2), ["pause", 200], ["count", ".ref"]], lambda o, p: must(sorted(target(p, a)[0] for a in links(p)) == [1, 1] and "Harvest" not in o["count"][0][1], o["count"]), changes=3)
case("cross reference removed in the list", REFS + [["hitit", "#side [aria-label^='Remove gravel']"], ["pause", 200], ["count", ".ref"]], lambda o, p: (listed(o, 0, "bed"), must(len(links(p)) == 1)), changes=3)
case("look of all cross references", REFS + [["hitit", "#side [aria-label='Look of all cross references']"], ["set", {"frame": "solid"}], ["set", {"color": "#c01010", "width": "2"}], ["ok"]], lambda o, p: must(frames(p) == [([192, 16, 16], 2)] * 2, frames(p)), changes=3)
case("look of all cross references is one step", REFS + [["hitit", "#side [aria-label='Look of all cross references']"], ["set", {"frame": "solid"}], ["set", {"width": "2"}], ["ok"], ["rest"], ["key", "z", ["Mod"]]], lambda o, p: must(not any(f and f[1] for f in frames(p)), frames(p)), changes=2)
case("new cross reference gets the usual look", [["press", "link-refs"], ["rest"], ["hitit", "#side [aria-label='Look of all cross references']"], ["set", {"frame": "dashed"}], ["set", {"color": "#1020c0", "width": "1.5"}], ["ok"], SELECT] + MORE("bed", "bed", "Cross reference") + PLACE(4), lambda o, p: must(frames(p) == [([16, 32, 192], 1.5)], frames(p)))
LETTERS = lambda way, n: [["hitit", f"#side [aria-label='{way} letters']"]] * n + [["style", ".leaf .name", "fontSize"]]
case("letters of the bookmarks", MAKE + LETTERS("Bigger", 0) + LETTERS("Bigger", 2) + LETTERS("Smaller", 3) + [["count", "#side [aria-label='Smaller letters']:enabled"]], lambda o, p: must(o["style"] == ["13px", "17px", "12px"] and o["count"][0][0] == 1, (o["style"], o["count"])))
# ---- Saved, closed and opened again
def AGAIN(name, steps, panel, check):
    f = made(f"s-{name}", f"{name}.pdf")
    case(f"{name} opened again", steps + [["rest"], ["press", "save-as"], ["type", f], ["rest"], ["close"], ["rest"], ["open", f], ["hitit", "#strip [aria-label='Pages']"], ["hitit", f"#strip [aria-label='{panel}']"], ["rest"], ["see"]], lambda o, p: must(see(o)["name"] == f"{name}.pdf" and all(w in see(o)["side"] for w in check), see(o)["side"]), last=True)
AGAIN("textbox", TB() + BOX(), "Comments", ["Text box", "Seen by Kim"])
AGAIN("callout", CALLOUT([100, 500], [260, 520]), "Comments", ["Callout", "Look here"])
for id, name in [("polygon", "Polygon"), ("cloud", "Cloud"), ("polyline", "Open shape")]: AGAIN(id, SHAPE(id) + taps(PTS) + [["key", "Enter"]], "Comments", [name])
AGAIN("squiggly", [["press", "mark-squiggly"], ["dragtext", 0, "holds", "herbs"]], "Comments", ["Squiggly"])
AGAIN("replace", SUGGEST, "Comments", ["Replace", "bark"])
AGAIN("insert", INSERT, "Comments", ["Insert", "and a half"])
AGAIN("stamp", ST() + [AT], "Comments", ["Stamp", "APPROVED"])
AGAIN("measurement", SC("distance") + [TWOIN], "Comments", ["Distance", "2.00 m"])
AGAIN("answer", SQ + ANSWER + CARD + [["field", "Status", "Accepted"]], "Comments", ["Rectangle", "First", "Accepted", "Kim Reader"])
AGAIN("bookmarks", MAKE, "Bookmarks", ["Garden plan"])
AGAIN("files", ATTACH("note.txt", "oval.png"), "Attached files", ["note.txt", "oval.png"])
AGAIN("pinned file", PIN("oval.png"), "Attached files", ["oval.png", "page 2"])
case("link opened again", MADE_LINK + [["press", "save-as"], ["type", made("s-link", "l.pdf")], ["rest"], ["close"], ["rest"], ["open", made("s-link", "l.pdf")], SELECT] + FOLLOW, lambda o, p: must(see(o)["page"] == 1, see(o)["page"]), last=True)
# ---- Articles
def threads(p):
    """The articles as another program follows them: (words, [(page, [left, top, right, bottom as shown])])."""
    r = reader(p); pages = [g.indirect_reference for g in r.pages]; out = []
    for t in r.trailer["/Root"].get("/Threads", []):
        first = t.get_object().raw_get("/F"); b, boxes = first, []
        while True:
            x = b.get_object(); must(x.raw_get("/T") == t and x["/N"].raw_get("/V") == b, "boxes are not tied together"); i = pages.index(x.raw_get("/P"))
            must(list(r.pages[i]["/B"]).count(b) == 1, "the page does not know its box"); l, d, q, u = floats(x["/R"])
            boxes.append((i, [d, l, u, q] if i == 2 else [l, H - u, q, H - d])); b = x.raw_get("/N")
            if b == first: break
        out.append((dict(t.get_object().get("/I", {})), boxes))
    must(sum(len(g.get("/B", [])) for g in r.pages) == sum(len(b) for _, b in out), "a page knows a box that is in no article")
    return out
def same_boxes(a, b, by=1.5): return len(a) == len(b) and all(i == j and close(x, y, by) for (i, x), (j, y) in zip(a, b))
def art(want, words=None, before=()):
    """Articles with these boxes and words. Undo brings back `before`, redo the same again: the pictures of the pages do not show it."""
    def check(o, p):
        t = threads(p); must(len(t) == len(want) and all(same_boxes(b, w) for (_, b), w in zip(t, want)), t); must(words is None or [i for i, _ in t] == words, [i for i, _ in t]); others_same(p)
        u, r = [threads(p[:-4] + f".{k}.pdf") for k in ("undo", "redo")]; must([b for _, b in u] == list(before) or len(u) == len(before) and all(same_boxes(b, w) for (_, b), w in zip(u, before)), ("undo", u)); must(r == t, ("redo", r))
    return check
A1, A2, A3, A4 = (0, [50, 50, 290, 200]), (0, [310, 60, 540, 210]), (1, [60, 80, 400, 300]), (2, [100, 60, 500, 260])
def DRAW(*l): return [["drag", i, r[:2], r[2:]] for i, r in l]
ART = [["press", "article-draw"], ["rest"]]
FOUR = ART + DRAW(A1, A2, A3, A4)
TWOART = ART + DRAW(A1, A2) + [["panelclick", "New article"], ["rest"]] + DRAW(A3)
case("article of one box", ART + DRAW(A1), art([[A1]], [{}]))
case("article over three pages", FOUR, art([[A1, A2, A3, A4]]), changes=4)
case("article, a second one", TWOART, art([[A1, A2], [A3]]), changes=3)
case("article gets a box in between", [["tap", 0, [170, 120]]] + DRAW(A4), art([[A1, A4, A2, A3]], before=[[A1, A2, A3]]), before=ART + DRAW(A1, A2, A3))
case("article gone on with after another tool", ART + [["tap", 0, [420, 120]]] + DRAW(A3), art([[A1, A2, A3]], before=[[A1, A2]]), before=ART + DRAW(A1, A2) + [SELECT])
case("article box drawn from below", ART + [["drag", 0, [290, 200], [50, 50]]], art([[A1]]))
case("article box over the edge", ART + [["drag", 0, [450, 60], [640, 210]]], art([[(0, [450, 60, 595, 210])]]))
case("article box too small", ART + [["drag", 0, [50, 50], [53, 52]]], nothing)
case("article, only a click", ART + [["tap", 0, [300, 500]]], nothing)
for k, v in [("Title", "Über Gärten 花"), ("Subject", "Beds (and paths)"), ("Author", "Kim Reader"), ("Keywords", "soil, water")]:
    case(f"article {k.lower()}", [["field", k, v]], art([[A1]], [{f"/{k}": v}], [[A1]]), before=ART + DRAW(A1))
case("article title taken away", [["field", "Title", ""]], art([[A1]], [{"/Author": "Kim"}], [[A1]]), before=ART + DRAW(A1) + [["field", "Title", "Old"], ["field", "Author", "Kim"]])
case("article title shown", ART + DRAW(A1) + [["field", "Title", "My beds"], ["see"], ["hitit", "[aria-label^='My beds, box 1']"]], lambda o, p: must("My beds" in see(o)["side"] and "1 box" in see(o)["side"], see(o)["side"]), changes=2)
M = lambda r, x, y: (r[0], [r[1][0] + x, r[1][1] + y, r[1][2] + x, r[1][3] + y])
case("article box moved", [["drag", 0, [170, 150], [200, 200]]], art([[M(A1, 30, 50), A2]], before=[[A1, A2]]), before=ART + DRAW(A1, A2))
case("article box moved by key", [["tap", 0, [170, 150]], ["key", "ArrowRight"], ["key", "ArrowDown", ["Shift"]], ["pause", 700]], art([[M(A1, 1, 10)]], before=[[A1]]), before=ART + DRAW(A1))
case("article box resized", [["hover", 0, [170, 150]], ["shift", ".bead .corner.se", [40, 60]]], art([[(0, [50, 50, 330, 260])]], before=[[A1]]), before=ART + DRAW(A1))
case("article box resized in shape", [["hover", 0, [170, 150]], ["shift", ".bead .corner.se", [48, 0], ["Shift"]]], art([[(0, [50, 50, 338, 230])]], before=[[A1]]), before=ART + DRAW(A1))
case("article box on a turned page moved", [["drag", 2, [200, 100], [240, 180]]], art([[M(A4, 40, 80)]], before=[[A4]]), before=ART + DRAW(A4))
case("article box deleted by key", [["tap", 0, [420, 120]], ["key", "Delete"]], art([[A1, A3]], before=[[A1, A2, A3]]), before=ART + DRAW(A1, A2, A3))
case("article box deleted by button", [["tap", 0, [170, 120]], ["panelclick", "Remove box"]], art([[A2, A3]], before=[[A1, A2, A3]]), before=ART + DRAW(A1, A2, A3))
case("article gone with its last box", [["panelclick", "Remove box"]], art([], before=[[A1]]), before=ART + DRAW(A1))
case("article removed", [["tap", 0, [170, 120]], ["panelclick", "Remove article"]], art([[A3]], before=[[A1, A2], [A3]]), before=TWOART)
ROW = lambda what, n: ["hitit", f"#side [aria-label='{what} {n}']"]
case("article panel, box later", [["hitit", "#side [aria-label='Read box 1 later']"]], art([[A2, A1, A3]], before=[[A1, A2, A3]]), before=ART + DRAW(A1, A2, A3))
case("article panel, box earlier", [["hitit", "#side [aria-label='Read box 3 earlier']"]], art([[A1, A3, A2]], before=[[A1, A2, A3]]), before=ART + DRAW(A1, A2, A3))
case("article panel, box removed", [ROW("Remove box", 2)], art([[A1, A3]], before=[[A1, A2, A3]]), before=ART + DRAW(A1, A2, A3))
case("article panel, article removed", [ROW("Remove Article", 1)], art([[A3]], before=[[A1, A2], [A3]]), before=TWOART)
case("article panel, going to a box", [SELECT, ["hitit", "#side >> Box 3, page 2"], ["see"]], lambda o, p: must(see(o)["page"] == 1 and not o["changed"], see(o)["page"]), before=ART + DRAW(A1, A2, A3))
case("article panel, no article", ART + [["see"]], lambda o, p: must("No articles yet" in see(o)["side"] and not o["changed"], see(o)["side"]))
case("article in a turned view", [["press", "view-right"], ["rest"]] + ART + DRAW(A1, A4) + [["drag", 0, [170, 150], [200, 200]], ["press", "view-left"]], art([[M(A1, 30, 50), A4]]), changes=3)
case("article stays with its pages", [["goto", 0], ["press", "delete-pages"], ["rest"]], lambda o, p: must(len(threads(p)) == 1 and [b[0] for b in threads(p)[0][1]] == [0], threads(p)), before=ART + DRAW(A1, A2, A3))
# Reading along
def reads(o, k=-1): return o["reading"][k]
def fits(r):
    """The box is as wide as the window, and its top or bottom is in it."""
    x, y, w, h = r["box"]; must(w <= r["room"][0] and (w > 0.9 * r["room"][0] - 60 or near(r["zoom"], 3, .1)) and x >= 0 and x + w <= r["room"][0] + 1, r); return r
READ = [["press", "article-read"], ["reading"]]
case("article read, on and back", READ + [["hitit", "[aria-label='Read on']"], ["reading"], ["hitit", "[aria-label='Read on']"], ["reading"], ["hitit", ".speaker [aria-label='Back']"], ["reading"], ["hitit", "[aria-label='Stop reading']"], ["reading"]],
    lambda o, p: must([(fits(r)["page"], re.search(r"box (\d) of 3", r["text"])[1]) for r in o["reading"][:4]] == [(0, "1"), (0, "2"), (1, "3"), (0, "2")] and reads(o)["text"] is None and near(reads(o)["zoom"], o["see"][0]["zoom"] / 75, .01) and not o["changed"], o["reading"]), before=ART + DRAW(A1, A2, A3) + [SELECT, ["see"]])
case("article read with keys", READ + [["key", " "], ["reading"], ["key", "ArrowRight"], ["reading"], ["key", "ArrowLeft"], ["reading"], ["key", "PageDown"], ["reading"], ["key", " ", ["Shift"]], ["reading"], ["key", "Escape"], ["reading"]],
    lambda o, p: must([r["text"] and re.search(r"box (\d)", r["text"])[1] for r in o["reading"]] == ["1", "2", "3", "2", "3", "2", None], [r["text"] for r in o["reading"]]), before=ART + DRAW(A1, A2, A3) + [SELECT])
case("article read to the end", READ + [["key", "Enter"], ["key", "Enter"], ["reading"]], lambda o, p: must(reads(o)["text"] is None and "end of" in o["toast"], o["toast"]), before=ART + DRAW(A1, A2) + [SELECT])
TALL = (0, [50, 40, 200, 800])
case("article box taller than the window", READ + [["key", " "], ["reading"], ["key", " "], ["reading"], ["key", "ArrowLeft"], ["reading"]], lambda o, p: (lambda t: must(t[0] > t[1] > t[2] and t[3] == t[1], t))([x["box"][1] for x in o["reading"]]), before=ART + DRAW(TALL, A3) + [SELECT])
case("article read from its panel", TWOART + [["hitit", "#side [aria-label='Read Article 2']"], ["reading"]], lambda o, p: must(reads(o)["page"] == 1 and "box 1 of 1" in reads(o)["text"], reads(o)), changes=3)
case("article read from the Format panel", [["panelclick", "Read it"], ["reading"]], lambda o, p: must(reads(o)["page"] == 0 and reads(o)["tool"] == "hand" and not o["changed"], reads(o)), before=ART + DRAW(A1))
case("article chosen from several", [["menu", "article-read", "Article 2"], ["reading"]], lambda o, p: must(reads(o)["page"] == 1 and "Article 2" in reads(o)["text"], reads(o)), before=TWOART + [SELECT])
case("article read in a turned view", [["press", "view-right"], ["rest"]] + READ + [["key", " "], ["reading"], ["key", " "], ["reading"], ["press", "view-left"]], lambda o, p: must([fits(r)["page"] for r in o["reading"]] == [0, 0, 1], o["reading"]), before=ART + DRAW(A1, A3) + [SELECT])
case("article read, none there", [["press", "article-read"], ["see"]], says("no articles"))
AGAIN("article", FOUR + [["field", "Title", "My beds"]], "Articles", ["My beds", "4 boxes"])

# ---- Sound and video
import wave, struct, math
CLIP, TONE, FAKE = HERE / "clip.mp4", OUT / "tone.wav", OUT / "fake.mp4"
if FRESH:
    with wave.open(str(TONE), "wb") as w: w.setnchannels(1); w.setsampwidth(2); w.setframerate(8000); w.writeframes(b"".join(struct.pack("<h", int(900 * math.sin(k / 3))) for k in range(16000)))
    FAKE.write_text("no video at all"); (OUT / "empty.mp3").write_bytes(b""); shutil.copy(FAKE, OUT / "old.avi")
SPOT = [100, 260, 340, 395]
def MEDIA(f=CLIP, i=1, r=SPOT, more=(), after=(), **v): return [["press", "media-add"], ["rest"], ["drag", i, r[:2], r[2:]] if r else ["tap", i, [300, 400]], ["type", str(f)], ["until", "Add this"], ["set", {"controls": True, "repeat": False, "volume": 100, "about": "", **v}], *more, ["ok"], *after, ["rest"]]
def screen(p, i=1):
    l = [a for a in annots(p, i) if a["/Subtype"] == "/Screen"]; must(len(l) == 1 and len(annots(p, i)) == 1, l); a = l[0]; x = a["/A"]
    must(x["/S"] == "/Rendition" and x["/OP"] == 0 and x["/AN"] == a and x["/R"]["/S"] == "/MR" and x["/R"]["/C"]["/S"] == "/MCD" and x["/R"]["/C"]["/P"]["/TF"] == "TEMPACCESS", x); return a
def how(a): return a["/A"]["/R"]["/P"]["/BE"]
def media(f=CLIP, i=1, r=SPOT, look=None, mime="video/mp4", **want):
    def check(o, p):
        a = screen(p, i); c = a["/A"]["/R"]["/C"]; must(c["/CT"] == mime and c["/D"]["/UF"] == Path(f).name and hashlib.sha1(c["/D"]["/EF"]["/F"].get_object().get_data()).hexdigest() == sha(f), c); others_same(p, i)
        b = drawn(p, i); must(close(b, r, 2), b); mid = [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]; must(has(p, i, (mid[0] - 6, mid[1] - 6, mid[0] + 6, mid[1] + 6), (255, 255, 255), 2, 10), "no sign to play")
        if look: must(has(p, i, (r[0] + 4, r[1] + 4, r[0] + 20, r[1] + 20), look, 24, 150), seen(p, i, (r[0] + 4, r[1] + 4, r[0] + 20, r[1] + 20)).most_common(2))
        got = {"C": how(a)["/C"].value, "V": int(how(a)["/V"]), "RC": int(how(a)["/RC"]), "about": a["/Contents"]}; must(got == {"C": True, "V": 100, "RC": 1, "about": "", **want}, got)
    return check
RED, BLUE, DARK = (217, 26, 26), (26, 51, 217), (33, 41, 48)
case("video, first moment", MEDIA(cover="frame", second=0), media(look=RED))
case("video, later moment", MEDIA(cover="frame", second=1.5), media(look=BLUE))
case("video, own picture", MEDIA(cover="picture", after=[["type", str(OUT / "green.jpg")]]), lambda o, p: (media()(o, p), must(has(p, 1, (195, 270, 245, 285), (0, 160, 0), 8, 300) and has(p, 1, (102, 262, 130, 390), DARK, 6, 1000))))
case("video, own picture not chosen", [["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(CLIP)], ["until", "Add this"], ["set", {"cover": "picture"}], ["ok"], ["click", "Cancel"]], nothing)
case("video, only its name", MEDIA(cover="plain"), lambda o, p: (media(look=DARK)(o, p), must("clip.mp4" in reader(p).pages[1].extract_text() or b"Words" in form(screen(p)).get_data())))
for v in (True, False): case(f"video, buttons {'on' if v else 'off'}", MEDIA(controls=v), media(C=v))
for v in (True, False): case(f"video, again and again {'on' if v else 'off'}", MEDIA(repeat=v), media(RC=0 if v else 1))
for v in (0, 35, 100): case(f"video, loudness {v}", MEDIA(volume=v), media(V=v))
for v in (-1, 101, ""): case(f"video, loudness {v or 'left empty'}", MEDIA(volume=v), refused="oudness" if v != "" else "loud")
case("video, moment after its end", MEDIA(cover="frame", second=9), refused="Moment")
case("video, what it is about", MEDIA(about="A Grüße film"), media(about="A Grüße film"))
case("video by a click", MEDIA(r=None), media(r=[140, 310, 460, 490], look=RED))
case("video on a turned page", MEDIA(i=2, cover="frame", second=0), media(i=2, look=RED))
case("video near the edge", [["press", "media-add"], ["tap", 1, [590, 838]], ["type", str(CLIP)], ["until", "Add this"], ["ok"], ["rest"]], media(r=[275, 662, 595, 842]))
case("video in a turned view", [["press", "view-right"], ["rest"]] + MEDIA() + [["press", "view-left"]], media(look=RED))
TINY = [100, 260, 320, 320]
case("sound", MEDIA(TONE, r=TINY), media(TONE, r=TINY, look=DARK, mime="audio/wav"))
case("sound by a click", MEDIA(TONE, r=None), media(TONE, r=[190, 370, 410, 430], mime="audio/wav"))
case("sound with a picture", MEDIA(TONE, r=SPOT, cover="picture", after=[["type", str(OUT / "green.jpg")]]), media(TONE, mime="audio/wav"))
case("video that cannot play here", [["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(OUT / "old.avi")], ["until", "cannot play this kind"], ["ok"], ["rest"]], media(OUT / "old.avi", mime="video/x-msvideo", look=DARK))
case("video, a file of another kind", [["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(NOTE_FILE)], ["see"]], says("not a kind of sound or video"))
case("video, an empty file", [["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(OUT / "empty.mp3")], ["until", "cannot play this kind"], ["ok"], ["see"]], says("empty"))
case("video, a missing file", [["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(OUT / "gone.mp4")], ["see"]], says("Could not read"))
case("video given up", [["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(CLIP)], ["until", "Add this"], ["click", "Cancel"]], nothing)
HAVE = MEDIA(cover="frame", second=0)
CHANGE = lambda **v: [["tap", 1, [220, 280]], ["until", "Change video"], ["set", v], ["ok"], ["rest"]]
def again(look=RED, **want): return lambda o, p: media(look=look, **want)(o, p)
case("video changed, picture kept", CHANGE(controls=False, repeat=True, volume=20, about="New words"), again(C=False, RC=0, V=20, about="New words"), before=HAVE)
case("video changed, other moment", CHANGE(cover="frame", second=1.5), again(BLUE), before=HAVE)
case("video changed, only its name", CHANGE(cover="plain"), again(DARK), before=HAVE)
case("video changed, own picture", CHANGE(cover="picture") + [["type", str(OUT / "green.jpg")], ["rest"]], again(None), before=HAVE)
case("video moved", [["drag", 1, [220, 280], [260, 330]]], media(look=RED, r=[140, 310, 380, 445]), before=HAVE)
case("video resized", [["hover", 1, [220, 280]], ["shift", ".media .corner.se", [100, 60], ["Shift"]]], media(r=[100, 260, 440, 455]), before=HAVE)
case("video deleted", [["drag", 1, [220, 280], [260, 330]], ["key", "Delete"]], lambda o, p: must(not annots(p, 1) and b"clip.mp4" not in open(p, "rb").read()), before=HAVE, changes=2)
case("video saved from the page", [["tap", 1, [220, 280]], ["until", "Change video"], ["click", "Save the file…"], ["type", made("v1", "v.mp4")], ["rest"], ["click", "Cancel"]], lambda o, p: must(sha(made("v1", "v.mp4")) == sha(CLIP)), before=HAVE)
def plays(o, k=0): return o["player"][k]
START = ["hitit", ".media-spot"]
for t in ("select", "hand"): case(f"video played with {t}", [["press", t], ["rest"], START, ["player"]], lambda o, p: (lambda v: must(v["kind"] == "video" and v["size"] == [160, 90] and not v["paused"] and v["time"] > 0 and not v["error"] and close([b / v["scale"] for b in v["box"]], [240, 135], 1.5) and v["controls"] and not v["loop"] and v["volume"] == 1 and not o["changed"], v))(plays(o)), before=HAVE)
case("video played as chosen", [SELECT, ["rest"], START, ["player"], ["pause", 2300], ["player"], ["tap", 1, [220, 280]], ["player"], ["tap", 1, [220, 280]], ["player"]], lambda o, p: must([v["paused"] for v in o["player"]] == [False, False, True, False] and plays(o)["loop"] and not plays(o)["controls"] and near(plays(o)["volume"], .2, .01), o["player"]), before=MEDIA(controls=False, repeat=True, volume=20))
case("video closed", [SELECT, START, ["player"], ["hitit", ".player [aria-label='Stop and close']"], ["player"], START, ["player"], ["key", "Escape"], ["player"], START, ["player"], ["press", "hand"], ["player"]], lambda o, p: must([bool(v) for v in o["player"]] == [True, False] * 3, o["player"]), before=HAVE)
case("video saved while it plays", [SELECT, START, ["hitit", ".player [aria-label^='Save']"], ["type", made("v2", "v.mp4")], ["rest"]], lambda o, p: must(sha(made("v2", "v.mp4")) == sha(CLIP)), before=HAVE)
case("sound played", [SELECT, START, ["player"]], lambda o, p: must(plays(o)["kind"] == "audio" and not plays(o)["paused"] and plays(o)["time"] > 0, plays(o)), before=MEDIA(TONE, r=TINY))
case("video played in a turned view", [SELECT, ["press", "view-right"], ["rest"], START, ["player"], ["press", "view-left"]], lambda o, p: must(plays(o) and not plays(o)["paused"], plays(o)), before=HAVE)
case("video that cannot play says so", [SELECT, START, ["pause", 300], ["player"]], lambda o, p: must(not plays(o) and "cannot play old.avi" in o["toast"], o["toast"]), before=[["press", "media-add"], ["drag", 1, SPOT[:2], SPOT[2:]], ["type", str(OUT / "old.avi")], ["until", "cannot play this kind"], ["ok"], ["rest"]])
case("video opened again", HAVE + [["press", "save-as"], ["type", made("s-video", "v.pdf")], ["rest"], ["close"], ["rest"], ["open", made("s-video", "v.pdf")], SELECT, ["goto", 1], ["rest"], START, ["player"]], lambda o, p: must(plays(o) and not plays(o)["paused"], plays(o)), last=True)

# ---- The same in a view that is turned, to the right and to the left: what is drawn lands where the mouse was
for way, back in (("right", "left"), ("left", "right")):
    def turned(name, steps, check, before=(), **more): case(f"turned {way}, {name}", [["press", f"view-{way}"], ["rest"]] + steps + [["press", f"view-{back}"]], check, before=list(before), **more)
    turned("link", LINK() + PAGE(2), to_page(1))
    turned("link moved", [["press", "link-add"], ["rest"], ["drag", 0, [180, 580], [230, 610]]], to_page(1, (150, 212, 310, 252)), before=MADE_LINK)
    turned("link followed", [SELECT] + FOLLOW, lambda o, p: must(see(o)["page"] == 1, see(o)["page"]), before=MADE_LINK)
    turned("link from selected text", [SELECT] + MORE("gravel", "gravel", "Link") + [["dialog", "Add link"], *PAGE(2)], lambda o, p: (lambda l: must(len(l) == 1 and close(l[0]["/Rect"][::2], [178, 205], 6), l))(links(p)))   # The mouse goes down in the middle of the first letter.
    turned("bookmark clicked", [["hitit", LEAF("4. Tools")], ["pause", 100], ["see"]], lambda o, p: must(see(o)["page"] == 1, see(o)["page"]), before=OPEN)
    turned("bookmark for the page on screen", [["goto", 1], ["rest"], ["press", "bookmark-add"], ["rest"], ["key", "Enter"]], lambda o, p: must([b[1] for b in flat(tree(p))] == [1], tree(p)))
    turned("file on a page", PIN("oval.png"), lambda o, p: must(close([(drawn(p, 1)[k] + drawn(p, 1)[k + 2]) / 2 for k in (0, 1)], [200, 400], 2), drawn(p, 1)))
    turned("text box", TB() + BOX(), lambda o, p: plain(one(o, p, "/FreeText"), p))
    turned("text box drawn", TB() + [["drag", 1, [100, 300], [320, 380]], ["write", "In a wide box"], OUTSIDE], lambda o, p: must(close(one(o, p, "/FreeText")["/Rect"], [100, H - 380, 320, H - 300], 2)))
    turned("callout", CALLOUT([100, 500], [260, 520]), lambda o, p: must(close(one(o, p, "/FreeText")["/CL"][:2], [100, H - 500], 1.5)))
    for id, kind in [("polygon", "/Polygon"), ("cloud", "/Polygon"), ("polyline", "/PolyLine")]: turned(id, SHAPE(id) + taps(PTS) + [["key", "Enter"]], lambda o, p, k=kind: must(close(one(o, p, k)["/Vertices"], [v for x, y in PTS for v in (x, H - y)])))
    turned("area highlight", AREA + [["drag", 0, [55, 125], [420, 195]]], lambda o, p: must(close(one(o, p, "/Highlight", 0)["/QuadPoints"], [55, 717, 420, 717, 55, 647, 420, 647], 1.5)))
    turned("squiggly line", [["press", "mark-squiggly"], ["dragtext", 0, "holds", "herbs"]], lambda o, p: must(len(one(o, p, "/Squiggly", 0)["/QuadPoints"]) == 8))
    turned("replace", SUGGEST, lambda o, p: pair(o, p))
    turned("insert", INSERT, lambda o, p: must(near(sum(floats(one(o, p, "/Caret", 0)["/Rect"])[::2]) / 2, 157, 5)))
    turned("eraser", [["press", "mark-eraser"], ["field", "Size of the eraser", 10], ["drag", 1, [250, 220], [250, 380]]], lambda o, p: must(len(one(o, p, "/Ink")["/InkList"]) == 2), before=PEN)
    turned("stamp", ST() + [AT], lambda o, p: must(close(where(one(o, p, "/Stamp"))[:2], [250, 300])))
    turned("stamp moved", [["tap", 1, [250, 300]], ["drag", 1, [250, 300], [300, 420]]], lambda o, p: must(close(where(one(o, p, "/Stamp"))[:2], [300, 420], 1.5)), before=PUTSTAMP)
    turned("tick mark", TICK() + [["tap", 1, [150, 300]]], lambda o, p: must(close([(drawn(p, 1, 144)[k] + drawn(p, 1, 144)[k + 2]) / 2 for k in (0, 1)], [150, 300], 2)))
    turned("distance", SC("distance") + [TWOIN], lambda o, p: (dist(one(o, p, "/Line"), 2), must(close(annots(p, 1)[0]["/L"], [100, 542, 244, 542]))))
    turned("video moved", [["press", "media-add"], ["rest"], ["drag", 1, [220, 280], [260, 330]]], media(look=RED, r=[140, 310, 380, 445]), before=HAVE)
    turned("article box", ART + DRAW(A1, A4), art([[A1, A4]]), changes=2)

# ---- The look of comments that are there
RED, INK = (210, 45, 45), (30, 120, 200)
def BOXED(a=(100, 260), b=(240, 340), kind="square", i=1): return [["press", f"mark-{kind}"], ["field", "Colour", "#d22d2d"], ["field", "Line width", 2], ["drag", i, list(a), list(b)]]
SQUARE = BOXED() + [SELECT]
LOOK = lambda at=(170, 300): [["tap", 1, list(at)], ["hitit", ".card summary"]]
def lk(name, steps, check, before=SQUARE, at=(170, 300), **more): case(f"look {name}", LOOK(at) + steps, check, before=before, **more)
def half(c): return tuple(round((v + 255) / 2) for v in c)
def wide(a): return float(a["/BS"]["/W"] if "/BS" in a else a["/Border"][2])
def sq(o, p): return one(o, p, "/Square")
lk("colour by a click", [["hitit", ".card >> Blue"]], lambda o, p: must(rgb(sq(o, p)) == INK and has(p, 1, (98, 258, 242, 342), INK, least=300) and not has(p, 1, (98, 258, 242, 342), RED, least=1), rgb(sq(o, p))))
lk("another colour", [["field", "Another colour", "#00aa55"]], lambda o, p: must(rgb(sq(o, p)) == (0, 170, 85) and has(p, 1, (98, 258, 242, 342), (0, 170, 85), least=300)))
lk("fill", [["field", "Fill, on or off", True], ["field", "Fill", "#ffcc00"]], lambda o, p: must(rgb(sq(o, p), "/IC") == (255, 204, 0) and has(p, 1, (150, 280, 200, 320), (255, 204, 0), least=1500)), changes=2)
lk("fill taken away", [["field", "Fill, on or off", False]], lambda o, p: must(not sq(o, p).get("/IC") and has(p, 1, (150, 280, 200, 320), (255, 255, 255), least=1500)), before=SQUARE + LOOK() + [["field", "Fill, on or off", True], ["press", "hand"], SELECT], at=(101, 300))
lk("opacity", [["field", "Opacity in percent", 50]], lambda o, p: must(near(float(sq(o, p)["/CA"]), .5, .001) and has(p, 1, (98, 258, 242, 342), half(RED), 6, 300) and not has(p, 1, (98, 258, 242, 342), RED, least=1)))
for v, want in [(8, 8), (0, .5), (99, 30)]: lk(f"line width {v}", [["field", "Line width", v]], lambda o, p, want=want: must(float(sq(o, p)["/BS"]["/W"]) == want and close(drawn(p, 1), [100, 260, 240, 340], 2), (annots(p, 1)[0]["/BS"], drawn(p, 1))))
def share(p, y=261): return sum(close(c, RED, 40) for c in [shots(p, 72)[1].getpixel((x, y)) for x in range(106, 234)]) / 128
for v, lo, hi in [("dashed", .4, .75), ("long", .5, .85), ("dotted", .25, .65), ("mixed", .4, .8)]: lk(f"line {v}", [["field", "Line", v]], lambda o, p, lo=lo, hi=hi: must(sq(o, p)["/BS"]["/S"] == "/D" and len(annots(p, 1)[0]["/BS"]["/D"]) and lo < share(p) < hi, share(p)))
lk("cloud", [["field", "Line", "cloud"]], lambda o, p: must(sq(o, p)["/BE"]["/S"] == "/C" and "/RD" in annots(p, 1)[0]))
lk("back to a solid line", [["field", "Line", "solid"]], lambda o, p: must(share(p) == 1 and "/BE" not in sq(o, p) and close(drawn(p, 1), [100, 260, 240, 340], 1.5)), before=SQUARE + LOOK() + [["field", "Line", "cloud"], ["press", "hand"], SELECT])
LINE = BOXED((100, 300), (240, 300), "line") + [SELECT]
for v in ("OpenArrow", "ClosedArrow", "Butt", "Square", "Circle", "Diamond"): lk(f"end {v}", [["field", "End", v]], lambda o, p, v=v: must([str(x) for x in one(o, p, "/Line")["/LE"]] == ["/None", "/" + v] and drawn(p, 1)[3] - drawn(p, 1)[1] > 6, (annots(p, 1)[0]["/LE"], drawn(p, 1))), before=LINE)
lk("both ends", [["field", "Start", "Circle"], ["field", "End", "ClosedArrow"]], lambda o, p: must([str(x) for x in one(o, p, "/Line")["/LE"]] == ["/Circle", "/ClosedArrow"]), before=LINE, changes=2)
lk("pen line", [["field", "Line", "dashed"], ["field", "Opacity in percent", 40], ["hitit", ".card >> Green"]], lambda o, p: (lambda a: must(rgb(a) == (30, 135, 60) and a["/BS"]["/S"] == "/D" and near(float(a["/CA"]), .4, .001)))(one(o, p, "/Ink")), before=[*PEN, SELECT], at=(250, 300), changes=3)
lk("text box", [["field", "Size of the letters", 18], ["field", "Bold", True], ["field", "Font", "Times New Roman"], ["field", "Fill, on or off", True], ["field", "Frame", "#00aa00"], ["field", "Line", "dashed"]],
    lambda o, p: (lambda a: must(a["/Contents"] == "Seen by Kim" and " 18 Tf" in inside(a)[0] and all("Times" in f and "Bold" in f for f in inside(a)[1]) and a["/BS"]["/S"] == "/D" and has(p, 1, (75, 255, 260, 300), (0, 170, 0), 40, 60) and has(p, 1, (75, 255, 260, 300), (255, 240, 170), least=300), (inside(a), a["/BS"])))(one(o, p, "/FreeText")), before=PUTBOX, at=(110, 268), changes=6)
lk("text box see-through", [["field", "Opacity in percent", 50]], lambda o, p: must(near(float(one(o, p, "/FreeText")["/CA"]), .5, .001) and has(p, 1, (75, 255, 260, 300), half(RED), 6, 60)), before=PUTBOX, at=(110, 268))
NOTED = [["press", "mark-note"], ["field", "Colour", "#ff8800"], ["tap", 1, [300, 300]], ["write", "Look"], ["hitit", ".card .primary"], SELECT]
for v, name in [("Star", "Star"), ("Question", "Help"), ("Key", "Key"), ("Speech bubble", "Comment")]: lk(f"note picture {v}", [["hitit", f".card >> {v}"]], lambda o, p, name=name: must(one(o, p, "/Text")["/Name"] == "/" + name and annots(p, 1)[0]["/Contents"] == "Look" and has(p, 1, (300, 300, 320, 320), (255, 136, 0), 30, 25)), before=NOTED, at=(310, 310))
def stamped(o, p): a = one(o, p, "/Stamp"); must(near(float(a["/CA"]), .5, .001) and not has(p, 1, (100, 250, 400, 350), (34, 120, 60), 3, 1) and has(p, 1, (100, 250, 400, 350), half((34, 120, 60)), 6, 100))
lk("stamp see-through", [["field", "Opacity in percent", 50]], stamped, before=PUTSTAMP, at=(250, 300))
lk("words typed before a change of colour are kept", [["hitit", "[aria-label='Comment text']"], ["write", "Typed first"], ["hitit", ".card >> Blue"]], lambda o, p: must(sq(o, p)["/Contents"] == "Typed first" and rgb(sq(o, p)) == INK), changes=2)
case("look of a suggestion to replace", [["tap", 0, [208, 246]], ["hitit", ".card >> Blue"]], lambda o, p: must(all(rgb(a) == INK for a in pair(o, p).values())), before=SUGGEST + [SELECT])
case("look of a distance", [["tap", 1, [170, 300]], ["hitit", ".card summary"], ["hitit", ".card >> Blue"], ["field", "Line width", 3]], lambda o, p: (lambda a: must(a["/IT"] == "/LineDimension" and rgb(a) == INK and float(a["/BS"]["/W"]) == 3 and a["/Contents"], a))(one(o, p, "/Line")), before=SC("distance") + [TWOIN, SELECT], changes=2)

# What was made the usual look is that of the next one.
USUALLY = lambda *steps: LOOK() + list(steps) + [["hitit", ".card >> Make this the usual look"]]
case("usual look taken from a rectangle", USUALLY(["hitit", ".card >> Violet"], ["field", "Line width", 5], ["field", "Line", "dashed"], ["field", "Opacity in percent", 60]) + [["press", "mark-square"], ["drag", 1, [300, 260], [420, 340]]],
    lambda o, p: (lambda a, b: must(all(rgb(x) == (120, 70, 190) and float(x["/BS"]["/W"]) == 5 and x["/BS"]["/S"] == "/D" and near(float(x["/CA"]), .6, .001) for x in (a, b)) and close(b["/Rect"], [300, H - 340, 420, H - 260], 4)))(*annots(p, 1)), before=SQUARE, changes=5)
case("usual look taken from a text box", [["tap", 1, [110, 268]], ["hitit", ".card summary"], ["field", "Size of the letters", 20], ["hitit", ".card >> Make this the usual look"], ["press", "mark-textbox"], ["tap", 1, [300, 400]], ["write", "Next"], OUTSIDE], lambda o, p: must(all(" 20 Tf" in inside(a)[0] for a in annots(p, 1)) and len(annots(p, 1)) == 2), before=PUTBOX, changes=2)
for id, kind in [("square", "/Square"), ("circle", "/Circle"), ("line", "/Line"), ("pen", "/Ink")]: case(f"opacity of a new {id}", BOXED(kind=id)[:-1] + [["field", "Opacity in percent", 30], ["drag", 1, [100, 260], [240, 340]]], lambda o, p, k=kind: must(near(float(one(o, p, k)["/CA"]), .3, .001) and not has(p, 1, (98, 258, 242, 342), RED, 20, 1)))
case("opacity of a new highlight", [["press", "mark-highlight"], ["field", "Colour", "#ffe26e"], ["field", "Opacity in percent", 50], ["dragtext", 0, "gravel", "gravel"]], lambda o, p: must(near(float(one(o, p, "/Highlight", 0)["/CA"]), .5, .001) and has(p, 0, (170, 238, 210, 252), half((255, 226, 110)), 6, 60)))
case("opacity of a new polygon", SHAPE("polygon") + [["field", "Opacity in percent", 50]] + taps(PTS) + [["key", "Enter"]], lambda o, p: must(near(float(one(o, p, "/Polygon")["/CA"]), .5, .001)))
case("arrow with a full tip from the panel", BOXED(kind="arrow")[:-1] + [["field", "End", "ClosedArrow"], ["drag", 1, [100, 300], [240, 300]]], lambda o, p: must([str(x) for x in one(o, p, "/Line")["/LE"]] == ["/None", "/ClosedArrow"]))
case("new note with a star", [["press", "mark-note"], ["hitit", "#props >> Star"], ["tap", 1, [300, 300]], ["write", "Look"], ["hitit", ".card .primary"]], lambda o, p: must(one(o, p, "/Text")["/Name"] == "/Star"))

# ---- The words that a mark covers
def covers(p, i=0): return min(floats(annots(p, i)[0]["/QuadPoints"])[::2]), max(floats(annots(p, i)[0]["/QuadPoints"])[::2])
def MARKED(id="highlight", a="gravel", b="gravel", i=0): return [["press", f"mark-{id}"], ["field", "Colour", "#ffe26e" if id == "highlight" else "#d22d2d"], ["dragtext", i, a, b], SELECT]
GRAVEL = ["tap", 0, [190, 243]]
for id, kind in [("highlight", "/Highlight"), ("underline", "/Underline"), ("strikeout", "/StrikeOut"), ("squiggly", "/Squiggly")]:
    case(f"{id} made longer by its end", [GRAVEL, ["shift", ".mark-end[data-end=last]", [80, 0]]], lambda o, p, k=kind: must(one(o, p, k, 0) and near(covers(p)[0], 177, 4) and 275 < covers(p)[1] < 300, covers(p)), before=MARKED(id))
    case(f"{id} made longer by its beginning", [GRAVEL, ["shift", ".mark-end[data-end=first]", [-60, 0]]], lambda o, p, k=kind: must(one(o, p, k, 0) and 108 < covers(p)[0] < 126 and near(covers(p)[1], 206, 4), covers(p)), before=MARKED(id))
case("highlight made longer by a line", [GRAVEL, ["shift", ".mark-end[data-end=last]", [0, 15]]], lambda o, p: must(len(one(o, p, "/Highlight", 0)["/QuadPoints"]) == 16), before=MARKED())
case("highlight made shorter", [["tap", 0, [190, 243]], ["shift", ".mark-end[data-end=last]", [-60, 0]]], lambda o, p: must(near(covers(p)[0], 177, 4) and 206 < covers(p)[1] < 285, covers(p)), before=MARKED(b="wide"))
case("highlight changed where the text runs down", [["tap", 2, [749, 70]], ["shift", ".mark-end[data-end=last]", [0, 60]]], lambda o, p: (lambda a, q: must(max(q[1::2]) - min(q[1::2]) < 25 and max(q[::2]) - min(q[::2]) > 70, q))(one(o, p, "/Highlight", 2), floats(annots(p, 2)[0]["/QuadPoints"])), before=MARKED(a="Pick", b="Pick", i=2))
NEWMARK = [["press", "mark-highlight"], ["field", "Colour", "#ffe26e"], ["dragtext", 0, "gravel", "gravel"]]
case("new mark given another colour", NEWMARK + [["hitit", ".mark-bar >> Green"]], lambda o, p: must(rgb(one(o, p, "/Highlight", 0)) == (160, 228, 150)))
case("new mark given two colours is one step", NEWMARK + [["hitit", ".mark-bar >> Green"], ["hitit", ".mark-bar >> Pink"], ["key", "z", ["Mod"]]], nothing)
case("new mark deleted", NEWMARK + [["hitit", ".mark-bar >> Delete the mark"]], lambda o, p: must(not annots(p)), changes=2)
case("new mark with a comment", NEWMARK + [["hitit", ".mark-bar >> Write a comment to it"], ["write", "Which kind?"], ["hitit", ".card .primary"]], lambda o, p: must(one(o, p, "/Highlight", 0)["/Contents"] == "Which kind?"), changes=2)
case("area highlight made larger", [["tap", 1, [200, 460]], ["shift", ".picked .corner.se", [40, 20]]], lambda o, p: must(close(one(o, p, "/Highlight")["/Rect"], [100, H - 520, 340, H - 430], 1.5), annots(p, 1)[0]["/Rect"]), before=AREA + [["drag", 1, [100, 430], [300, 500]], SELECT])

# ---- Handles
for c, by, want in [("e", [40, 9], [100, 260, 280, 340]), ("w", [-30, 9], [70, 260, 240, 340]), ("s", [9, 30], [100, 260, 240, 370]), ("n", [9, -20], [100, 240, 240, 340]), ("se", [40, 10], [100, 260, 280, 350])]:
    case(f"rectangle pulled at {c}", [["tap", 1, [170, 300]], ["shift", f".picked .corner.{c}", by]], lambda o, p, want=want: must(wide(sq(o, p)) == 2 and close(drawn(p, 1), want, 1.6), drawn(p, 1)), before=SQUARE)
case("rectangle pulled at a corner with Shift", [["tap", 1, [170, 300]], ["shift", ".picked .corner.se", [70, 3], ["Shift"]]], lambda o, p: must(close(drawn(p, 1), [100, 260, 310, 380], 2), drawn(p, 1)), before=SQUARE)
case("rectangle pulled at a side with Shift", [["tap", 1, [170, 300]], ["shift", ".picked .corner.e", [70, 3], ["Shift"]]], lambda o, p: must(close(drawn(p, 1), [100, 240, 310, 360], 2), drawn(p, 1)), before=SQUARE)
case("drawing pulled at a corner", [["tap", 1, [170, 300]], ["shift", ".picked .corner.se", [40, 20]]], lambda o, p: must(wide(one(o, p, "/Ink")) == 2 and close(drawn(p, 1), [99, 259, 281, 361], 3), drawn(p, 1)), before=BOXED(kind="pen") + [SELECT])
GUIDE = lambda way, at: [["press", "ruler"], ["rest"], ["lead", way, 1, at], ["leads"], ["tap", 1, [170, 300]]]
case("left side snaps to a guide", GUIDE("down", [60, 500]) + [["shift", ".picked .corner.w", [-37, 0]]], lambda o, p: must(near(drawn(p, 1)[0], o["leads"][0][0][2], 1.2) and near(drawn(p, 1)[2], 240, 1.2), (drawn(p, 1), o["leads"])), before=SQUARE)
case("upper side snaps to a guide", GUIDE("across", [400, 220]) + [["shift", ".picked .corner.n", [0, -37]]], lambda o, p: must(near(drawn(p, 1)[1], o["leads"][0][0][2], 1.2) and near(drawn(p, 1)[3], 340, 1.2), (drawn(p, 1), o["leads"])), before=SQUARE)
case("text box pulled at a side", [["tap", 1, [110, 268]], ["shift", ".picked .corner.e", [60, 0]]], lambda o, p: must(" 12 Tf" in inside(one(o, p, "/FreeText"))[0] and near(drawn(p, 1)[2] - drawn(p, 1)[0], 220, 2), drawn(p, 1)), before=PUTBOX)
for c, by, want in [("e", [40, 5], (100, 242, 300, 282)), ("n", [5, -20], (100, 242, 260, 302))]: case(f"link pulled at {c}", [["hover", 0, [180, 580]], ["shift", f".linked .corner.{c}", by]], to_page(1, want), before=MADE_LINK)

# ---- Several at once
def boxes(p, i=1): return [[round(float(v)) for v in (a["/Rect"][0], H - float(a["/Rect"][3]), a["/Rect"][2], H - float(a["/Rect"][1]))] for a in annots(p, i)]
THREEBOX = BOXED((100, 260), (160, 300)) + [["drag", 1, [220, 280], [300, 330]], ["drag", 1, [420, 360], [460, 380]], SELECT]
ADD = lambda *l: [["tap", 1, list(l[0])]] + [["tap", 1, list(p), {"held": ["Shift"]}] for p in l[1:]]
ALL3 = ADD((130, 280), (260, 305), (440, 370))
def several(name, steps, check, pick=ALL3, before=THREEBOX, **more): case(f"several {name}", pick + steps, check, before=before, **more)
def places(want, by=1.2): return lambda o, p: must(all(close(a, b, by) for a, b in zip(boxes(p), want)), boxes(p))
several("all have a frame", [["looks", ".picked", "boxShadow"], ["hitit", ".card summary"], ["looks", ".picked", "boxShadow"]], lambda o, p: must(all(len(l) == 3 and "none" not in l for l in o["looks"]) and not o["changed"], o["looks"]))
several("given a colour", [["hitit", ".card >> Blue"]], lambda o, p: must([rgb(a) for a in annots(p, 1)] == [INK] * 3))
several("given a line width and a fill", [["hitit", ".card summary"], ["field", "Line width", 4], ["field", "Fill, on or off", True]], lambda o, p: must(all(float(a["/BS"]["/W"]) == 4 and rgb(a, "/IC") == (255, 240, 170) for a in annots(p, 1))), changes=2)
several("moved", [["drag", 1, [130, 280], [150, 320]]], places([[120, 300, 180, 340], [240, 320, 320, 370], [440, 400, 480, 420]], 1.6))
several("moved by keys", [["key", "ArrowDown", ["Shift"], 2], ["pause", 700]], places([[100, 280, 160, 320], [220, 300, 300, 350], [420, 380, 460, 400]]))
several("deleted", [["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1)))
several("deleted by key", [["key", "Delete"]], lambda o, p: must(not annots(p, 1)))
several("one taken away again", [["tap", 1, [260, 305], {"held": ["Shift"]}], ["hitit", ".card >> Blue"]], lambda o, p: must([rgb(a) for a in annots(p, 1)] == [INK, RED, INK]))
several("all of the page by keys", [["key", "a", ["Mod"]], ["hitit", ".card >> Blue"]], lambda o, p: must([rgb(a) for a in annots(p, 1)] == [INK] * 3), pick=ADD((130, 280)))
for b, want in {"Left sides in line": [[100, 260, 160, 300], [100, 280, 180, 330], [100, 360, 140, 380]], "Right sides in line": [[100, 260, 160, 300], [80, 280, 160, 330], [120, 360, 160, 380]], "Middles in line, one above the other": [[100, 260, 160, 300], [90, 280, 170, 330], [110, 360, 150, 380]],
    "Tops in line": [[100, 260, 160, 300], [220, 260, 300, 310], [420, 260, 460, 280]], "Bottoms in line": [[100, 260, 160, 300], [220, 250, 300, 300], [420, 280, 460, 300]], "Middles in line, side by side": [[100, 260, 160, 300], [220, 255, 300, 305], [420, 270, 460, 290]],
    "Same room between them, side by side": [[100, 260, 160, 300], [250, 280, 330, 330], [420, 360, 460, 380]], "Same room between them, one above the other": [[100, 260, 160, 300], [220, 305, 300, 355], [420, 360, 460, 380]],
    "As wide as the first one": [[100, 260, 160, 300], [220, 280, 280, 330], [420, 360, 480, 380]], "As high as the first one": [[100, 260, 160, 300], [220, 280, 300, 320], [420, 360, 460, 400]], "As large as the first one": [[100, 260, 160, 300], [220, 280, 280, 320], [420, 360, 480, 400]]}.items():
    several(b.lower(), [["hitit", f".card >> {b}"]], places(want))
def grouped(o, p): a, b, c = annots(p, 1); must("/IRT" not in a and all(x["/RT"] == "/Group" and x["/IRT"].get_object()["/NM"] == a["/NM"] for x in (b, c)))
GROUP = ALL3 + [["hitit", ".card >> Group"]]
case("group made", GROUP, grouped, before=THREEBOX)
GROUPED = THREEBOX + GROUP + [["press", "hand"], SELECT]
case("group moved by one of them", [["tap", 1, [440, 370]], ["drag", 1, [440, 370], [450, 400]]], places([[110, 290, 170, 330], [230, 310, 310, 360], [430, 390, 470, 410]], 1.6), before=GROUPED)
case("group given a colour", [["tap", 1, [260, 305]], ["hitit", ".card >> Blue"]], lambda o, p: (grouped(o, p), must([rgb(a) for a in annots(p, 1)] == [INK] * 3)), before=GROUPED)
case("group with a text", [["tap", 1, [260, 305]], ["hitit", "[aria-label='Comment text']"], ["write", "All of them"], ["hitit", ".card .primary"]], lambda o, p: (grouped(o, p), must(annots(p, 1)[0]["/Contents"] == "All of them")), before=GROUPED)
case("group taken apart", [["tap", 1, [260, 305]], ["hitit", ".card >> Ungroup"]], lambda o, p: must(not any("/IRT" in a for a in annots(p, 1)) and len(annots(p, 1)) == 3), before=GROUPED)
case("group deleted", [["tap", 1, [260, 305]], ["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p, 1)), before=GROUPED)

# ---- Copies
COPY = [["tap", 1, [170, 300]], ["key", "c", ["Mod"]]]
case("comment copied and pasted beside it", COPY + [["press", "comments-paste"]], lambda o, p: must(boxes(p) == [[100, 260, 240, 340], [112, 272, 252, 352]] and len({a["/NM"] for a in annots(p, 1)}) == 2, boxes(p)), before=SQUARE)
case("comment copied, then words copied elsewhere", COPY + [["paste", {"text": "Words of another program"}], ["dialog", "From clipboard"], ["click", "Cancel"], ["rest"]], lambda o, p: must(not o["changed"]), before=SQUARE)
case("comment copied with the button, then words copied elsewhere", [["tap", 1, [170, 300]], ["press", "comments-copy"], ["paste", {"text": "Words of another program"}], ["dialog", "From clipboard"], ["click", "Cancel"], ["rest"]], lambda o, p: must(not o["changed"]), before=SQUARE)
case("comment copied, then a picture copied elsewhere", COPY + [["pastepicture", "png"], ["dialog", "From clipboard"], ["click", "Cancel"], ["rest"]], lambda o, p: must(not o["changed"]), before=SQUARE)
case("comment copied and pasted by the clipboard", [["tap", 1, [170, 300]], ["quickcopy", 1]], lambda o, p: must(boxes(p) == [[100, 260, 240, 340], [112, 272, 252, 352]], boxes(p)), before=SQUARE)
case("comment copied and pasted twice at once", [["tap", 1, [170, 300]], ["slowly", "copy_annots", 400], ["quickcopy", 2]], lambda o, p: must(sorted(boxes(p)) == [[100, 260, 240, 340], [112, 272, 252, 352], [124, 284, 264, 364]], boxes(p)), before=SQUARE, changes=2)
case("comment copied again after words from elsewhere", COPY + [["paste", {"text": "Words of another program"}], ["dialog", "From clipboard"], ["click", "Cancel"], ["rest"], ["tap", 1, [170, 300]], ["quickcopy", 1]], lambda o, p: must(len(boxes(p)) == 2, boxes(p)), before=SQUARE)
case("comment copied with the button", [["tap", 1, [170, 300]], ["hitit", "#ribbon-tabs >> Comment"], ["hitit", ".ribbon-more"], ["hitit", "#ribbon-rest [data-id=comments-copy]"], ["rest"], ["press", "comments-paste"]], lambda o, p: must(len(boxes(p)) == 2 and rgb(annots(p, 1)[1]) == RED, boxes(p)), before=SQUARE)
case("comment pasted twice", COPY + [["press", "comments-paste"], ["press", "comments-paste"]], lambda o, p: must(boxes(p)[2] == [124, 284, 264, 364], boxes(p)), before=SQUARE, changes=2)
case("comment pasted by the paste event", COPY + [["pasteclip", ""]], lambda o, p: must(len(boxes(p)) == 2), before=SQUARE)
case("comment pasted in the same place of a turned page", COPY + [["goto", 2], ["rest"], ["press", "comments-paste-same"]], lambda o, p: must(close(drawn(p, 2), [100, 260, 240, 340], 1.5) and len(annots(p, 1)) == 1, drawn(p, 2)), before=SQUARE)
case("comment pasted in the same place by keys", COPY + [["goto", 0], ["rest"], ["key", "v", ["Mod", "Shift"]]], lambda o, p: must(boxes(p, 0) == [[100, 260, 240, 340]], boxes(p, 0)), before=SQUARE)
case("text box pasted on a turned page", [["tap", 1, [110, 268]], ["press", "comments-copy"], ["goto", 2], ["rest"], ["press", "comments-paste-same"]], lambda o, p: (lambda a, b: must(a["/Contents"] == "Seen by Kim" and close(b, [80, 260, 240, b[3]], 2) and b[3] < 295, b))(annots(p, 2)[0], drawn(p, 2)), before=PUTBOX)
case("several comments copied", ALL3 + [["press", "comments-copy"], ["press", "comments-paste"]], lambda o, p: must([[a - 12 for a in b] for b in boxes(p)[3:]] == boxes(p)[:3], boxes(p)), before=THREEBOX)
case("comment cut", [["tap", 1, [170, 300]], ["cutclip"], ["rest"], ["press", "comments-paste-same"]], lambda o, p: must(boxes(p) == [[100, 260, 240, 340]], boxes(p)), before=SQUARE, changes=2)
case("comment pasted into another document", COPY + [["open", str(OUT / "talk.pdf")], ["press", "comments-paste-same"]], lambda o, p: must(len(annots(p)) == len(annots(str(OUT / "talk.pdf"))) + 1 and annots(p)[-1]["/Subtype"] == "/Square", len(annots(p))), before=SQUARE, last=True)
case("nothing chosen to copy", [["press", "comments-copy"], ["pause", 100], ["see"]], says("Click the comment"))

# ---- Looking at all, or at none
def red(o, k=-1): return o["ink"][k]
INKS = ["ink", 1, [98, 258, 242, 342], [210, 45, 45]]
case("comments hidden and shown", [INKS, ["press", "comments-hide"], INKS, ["press", "comments-hide"], INKS], lambda o, p: must(red(o, 0) > 100 and red(o, 1) == 0 and red(o, 2) > 400 and not o["changed"], o["ink"]), before=SQUARE)
case("hidden comments are not opened", [["press", "comments-hide"], ["tap", 1, [170, 300]], ["key", "Delete"]], nothing, before=SQUARE)
case("a new comment shows the hidden ones", [["press", "comments-hide"], *BOXED((300, 400), (400, 450)), INKS], lambda o, p: must(red(o) > 100 and len(annots(p, 1)) == 2, o["ink"]), before=SQUARE)
WITHTEXT = SQUARE + [["tap", 1, [170, 300]], ["hitit", "[aria-label='Comment text']"], ["write", "Mind the pipes"], ["hitit", ".card .primary"]]
case("all notes opened and closed", [["press", "notes-open"], ["count", ".note-paper"], ["hitit", ".note-paper"], ["count", ".card"], ["press", "notes-open"], ["count", ".note-paper"]], lambda o, p: must(o["count"] == [[1, "Mind the pipes"], [1, "Mind the pipes"], [0, ""]] or (o["count"][0][0] == 1 and "Mind the pipes" in o["count"][0][1] and o["count"][1][0] == 1 and o["count"][2][0] == 0), o["count"]), before=WITHTEXT)
case("open notes have the colour of their comment", [["press", "notes-open"], ["looks", ".note-paper", "borderLeftColor"], ["looks", ".note-paper", "justifyContent"], ["press", "notes-open"]], lambda o, p: must(o["looks"] == [["rgb(210, 45, 45)"], ["start"]], o["looks"]), before=WITHTEXT)
FILTERED = lambda label, v: [["hitit", "Comments"], ["field", label, v], ["see"]]
MIXED = SQUARE + [["press", "mark-circle"], ["field", "Colour", "#1e78c8"], ["drag", 1, [300, 400], [400, 450]], SELECT]
case("list only of one kind", FILTERED("Kind of comment", "Ellipse"), lambda o, p: must(".remark" and "Ellipse" in see(o)["side"].split("Any colour")[-1] and see(o)["side"].count("Rectangle") <= 1, see(o)["side"]), before=MIXED)
case("list only of one colour", FILTERED("Colour of the comment", "Red") + [["count", "#side .remark"]], lambda o, p: must(o["count"][0][0] == 1 and "Rectangle" in o["count"][0][1], o["count"]), before=MIXED)

# ---- Links with frames, files, views and steps
def FRAME(kind, colour="#d22d2d", width=2): return [["set", {"frame": kind}], ["set", {"color": colour, "width": width}]]
GOES = [["set", {"kind": "page"}], ["set", {"page": 2}]]
def ringed(o, p): a, = links(p); must(rgb(a) == RED and float(a["/BS"]["/W"]) == 2 and has(p, 0, (100, 560, 260, 600), RED, least=300) and target(p, a)[0] == 1, a); return a
case("link with a frame", LINK() + GOES + FRAME("solid") + [["ok"]], ringed)
case("link with a dashed frame", LINK() + GOES + FRAME("dashed") + [["ok"]], lambda o, p: must(ringed(o, p)["/BS"]["/S"] == "/D"))
case("link with a line below", LINK() + GOES + FRAME("under") + [["ok"]], lambda o, p: (lambda a: must(a["/BS"]["/S"] == "/U" and has(p, 0, (110, 597, 250, 601), RED, least=200) and not has(p, 0, (100, 560, 260, 590), RED, least=1)))(links(p)[0]))
case("link given a frame later", [["tap", 0, [180, 580]], ["dialog", "Change link"], *FRAME("solid"), ["ok"]], ringed, before=MADE_LINK)
case("link without its frame again", [["tap", 0, [180, 580]], ["dialog", "Change link"], ["set", {"frame": "none"}], ["ok"]], lambda o, p: must(not has(p, 0, (90, 550, 270, 610), RED, least=1)), before=LINK() + GOES + FRAME("solid") + [["ok"]])
def act(a): return a["/A"].get_object()
def fname(x): f = x["/F"].get_object(); return str(f["/UF"] if hasattr(f, "keys") else f)
case("link to another file", LINK() + [["set", {"kind": "file"}], ["set", {"file": str(OUT / "talk.pdf")}], ["ok"]], lambda o, p: must(act(links(p)[0])["/S"] == "/GoToR" and fname(act(links(p)[0])).endswith("talk.pdf"), act(links(p)[0])))
case("link to no file", LINK() + [["set", {"kind": "file"}], ["ok"]], refused="file")
TOFILE = LINK() + [["set", {"kind": "file"}], ["set", {"file": str(OUT / "talk.pdf")}], ["ok"]]
case("link to another file followed", [["press", "select"], ["tap", 0, [180, 580]], ["dialog", "Open this file"], ["click", "Open"], ["pause", 300], ["see"]], lambda o, p: must(see(o)["name"] == "talk.pdf", see(o)["name"]), before=TOFILE, last=True)
case("link to a file that is gone", [["press", "select"], ["tap", 0, [180, 580]], ["dialog", "This file is not there"], ["shut"]], nothing, before=LINK() + [["set", {"kind": "file"}], ["set", {"file": str(OUT / "never.pdf")}], ["ok"]])
case("link to a file that is no PDF", [["press", "select"], ["tap", 0, [180, 580]], ["dialog", "This file is not opened"], ["shut"]], nothing, before=LINK() + [["set", {"kind": "file"}], ["set", {"file": str(OUT / "bad.fdf")}], ["ok"]])
def view(p, a): d = a["/Dest"]; return target(p, a)[0], [float(v) for v in d[2:5]]
TOVIEW = LINK() + [["set", {"kind": "view"}], ["ok"], ["goto", 1], ["view", 2.6667], ["rest"], ["hitit", ".aim-bar >> Use This View"], ["rest"]]
case("link to a view", TOVIEW, lambda o, p: must(view(p, links(p)[0])[0] == 1 and near(view(p, links(p)[0])[1][2], 2, .01), view(p, links(p)[0])))
case("link to a view followed", [["press", "zoom-100"], ["goto", 0], ["press", "select"], ["tap", 0, [180, 580]], ["pause", 200], ["see"]], lambda o, p: must(see(o)["page"] == 1 and near(see(o)["zoom"], 200, 1), (see(o)["page"], see(o)["zoom"])), before=TOVIEW)
case("link to a view given up", LINK() + [["set", {"kind": "view"}], ["ok"], ["hitit", ".aim-bar >> Cancel"], ["rest"]], nothing)
MORESTEPS = LINK() + GOES + [["hitit", "Then also open…"], ["dialog", "And then"], ["set", {"kind": "web"}], ["set", {"url": "https://example.org/next"}], ["click", "Add Step"], ["rest"], ["dialog", "Add link"], ["ok"]]
case("link with two steps", MORESTEPS, lambda o, p: (lambda x: must(x["/S"] == "/GoTo" and x["/Next"].get_object()["/URI"] == "https://example.org/next", x))(act(links(p)[0])))
case("link with two steps followed", [["press", "select"], ["tap", 0, [180, 580]], ["dialog", "Open this web page"], ["see"], ["click", "Cancel"]], lambda o, p: must(see(o)["page"] == 1 and "example.org/next" in see(o)["dialog"], see(o)["page"]), before=MORESTEPS)
case("link with a step taken away", [["tap", 0, [180, 580]], ["dialog", "Change link"], ["hitit", "[aria-label='Remove this step']"], ["ok"]], lambda o, p: must(target(p, links(p)[0])[0] == 1 and "/A" not in links(p)[0], links(p)[0]), before=MORESTEPS)

# ---- Bookmarks: finding, and from a sample
bm("searched", [["setit", "[aria-label='Find a bookmark']", "wat"], ["count", ".leaf"], ["setit", "[aria-label='Find a bookmark']", "zzz"], ["count", ".leaf"], ["setit", "[aria-label='Find a bookmark']", ""], ["count", ".leaf"]], lambda o, p: must([n for n, _ in o["count"]] == [1, 0, 5] and "3. Watering" in o["count"][0][1] and not o["changed"], o["count"]))
HERE = lambda *go: [["hitit", "[aria-label='Fold all']"], *go, ["rest"], ["hitit", "[aria-label='Find the bookmark for this place']"], ["rest"], ["count", ".leaf[aria-selected=true]"]]
bm("for the place on the screen", HERE(["goto", 1]), lambda o, p: must("3. Watering" in o["count"][0][1] and not o["changed"], o["count"]))
bm("for the last page is the last one", HERE(["goto", 2]), lambda o, p: must("4. Tools" in o["count"][0][1], o["count"]))
bm("for the place, from the ribbon", [["goto", 1], ["rest"], ["press", "bookmark-here"], ["rest"], ["count", ".leaf[aria-selected=true]"]], lambda o, p: must(o["count"][0][0] == 1 and "3. Watering" in o["count"][0][1] and not o["changed"], o["count"]))
SAMPLE = MORE("The", "beds", "Bookmarks like this") + [["dialog", "Bookmarks like this text"]]
case("bookmarks like a sample", SAMPLE + [["click", "Make Bookmarks"], ["rest"]], books("1. The beds | 2. The paths | 3. Watering | 4. Tools"))
case("bookmarks like a sample without some words", SAMPLE + [["field", "Words to leave out", "paths, TOOLS"], ["pause", 100], ["click", "Make Bookmarks"], ["rest"]], books("1. The beds | 3. Watering"))
case("bookmarks like two samples", MORE("Garden", "plan", "Bookmarks like this") + [["dialog", "Bookmarks like this text"], ["click", "Add Another Sample"], ["rest"], *SAMPLE, ["click", "Make Bookmarks"], ["rest"]], books("Garden plan(1. The beds | 2. The paths | 3. Watering | 4. Tools)"))
case("bookmarks like a sample without a selection", [["press", "bookmark-sample"], ["pause", 100], ["see"]], says("Select some words"))

# ---- Single keys for the tools
DRAWN = ["drag", 1, [100, 260], [240, 340]]
for k, kind in [("r", "/Square"), ("o", "/Circle"), ("l", "/Line"), ("a", "/Line"), ("d", "/Ink")]: case(f"key {k}", [SELECT, ["focusview"], ["key", k], DRAWN], lambda o, p, kind=kind: one(o, p, kind))
case("key h marks what is selected", [SELECT, ["dragtext", 0, "gravel", "gravel"], ["key", "h"]], lambda o, p: one(o, p, "/Highlight", 0))
case("key v goes back", [["press", "mark-square"], ["focusview"], ["key", "v"], ["see"]], lambda o, p: must(see(o)["tool"] == "select" and not o["changed"], see(o)["tool"]))
case("keys while writing are letters", [["press", "mark-note"], ["tap", 1, [300, 300]], ["write", "h"], ["key", "r"], ["hitit", ".card .primary"]], lambda o, p: must(one(o, p, "/Text")["/Contents"].startswith("h")))
case("keys switched off", [["press", "single-keys"], ["dialog", "Keys for comment tools"], ["field", "Use single keys", False], ["click", "Save"], SELECT, ["focusview"], ["key", "r"], ["see"]], lambda o, p: must(see(o)["tool"] == "select" and not o["changed"], see(o)["tool"]))
# ---- The calculator and its tape
CALC = [["press", "calculator"], ["dialog", "Calculator"]]
def typed(*l): return [x for v in l for x in ([["key", v]] if v in ("+", "-", "*", "/", "=", "Enter") else [["write", v]])]
def tape(o, p, i=0): a = one(o, p, "/Stamp", i); must(a["/Subj"] == "Calculator tape" and "/QuillfoldTape" in a); return a["/Contents"].replace("\r", "\n").split("\n")
PUTTAPE = [["click", "Put on the Page"], ["rest"]]
def calc(name, steps, want, **more): case(f"calculator {name}", CALC + steps + PUTTAPE, lambda o, p: must(tape(o, p) == want, annots(p)[0]["/Contents"]), **more)
calc("adds up exactly", typed("0.1", "+", "0.2", "="), ["+ 0.10", "+ 0.20", "= 0.30  Subtotal"])
calc("with all keys", typed("100", "-", "10%", "*", "3", "/", "4", "=") + [["hitit", "dialog >> Total"]], ["+ 100.00", "- 10%", "× 3.00", "÷ 4.00", "= 67.50  Subtotal", "= 67.50  Total"])
calc("with buttons, a title and notes", typed("1200") + [["field", "Note in line 1", "Wood"], ["hitit", "dialog >> Minus"], *typed("200"), ["hitit", "dialog >> Total"], ["field", "Title of the tape", "Shed"]], ["Shed", "+ 1,200.00  Wood", "- 200.00", "= 1,000.00  Total"])
calc("with an earlier line corrected", typed("1200", "+", "80.5", "=") + [["field", "Number in line 1", "1000"]], ["+ 1,000.00", "+ 80.50", "= 1,080.50  Subtotal"])
calc("with a line taken out", typed("1", "+", "2", "+", "3", "=") + [["hitit", "dialog >> Remove line 2"]], ["+ 1.00", "+ 3.00", "= 4.00  Subtotal"])
calc("with other decimal places", typed("2", "/", "3", "=") + [["field", "Decimal places", "4"]], ["+ 2.0000", "÷ 3.0000", "= 0.6667  Subtotal"])
# What was not used is kept for the next time, so the case clears it at its end.
case("calculator says what is wrong", CALC + typed("5", "+", "abc") + [["rest"], ["pause", 150], ["count", "dialog .complaint"], *PUTTAPE, ["count", "dialog .complaint"], ["hitit", "dialog >> Clear"], ["shut"]], lambda o, p: must(all(n == 1 and "Line 2" in t and "abc" in t for n, t in o["count"]) and not o["changed"], o["count"]))
case("calculator keeps what was not used", CALC + typed("5", "+", "6") + [["click", "Close"], ["press", "calculator"], ["dialog", "Calculator"], *PUTTAPE], lambda o, p: must(tape(o, p) == ["+ 5.00", "+ 6.00"]))
case("calculator cleared", CALC + typed("5", "+", "6") + [["hitit", "dialog >> Clear"], *typed("7"), *PUTTAPE], lambda o, p: must(tape(o, p) == ["+ 7.00"]))
SHED = CALC + typed("1200", "+", "80.5", "=") + PUTTAPE
case("tape moved", [["shift", ".picked", [40, 30]]], lambda o, p: must(len(tape(o, p)) == 3), before=SHED)
case("tape changed", [["hitit", ".card >> Change the tape"], ["dialog", "Calculator"], ["field", "Number in line 2", "100"], ["click", "Change the Tape"], ["rest"]], lambda o, p: must(tape(o, p) == ["+ 1,200.00", "+ 100.00", "= 1,300.00  Subtotal"], annots(p)[0]["/Contents"]), before=SHED)
case("tape taken back in one step", SHED + [["key", "z", ["Mod"]]], nothing)
# The words of the page lie above what cannot be moved, so that they can be marked, and below what can.
WORD = [120, H - 729.5]
case("stamp moved by a word under it", [["tap", 0, WORD], ["drag", 0, WORD, [260, 420]]], lambda o, p: must(close(where(one(o, p, "/Stamp", 0))[:2], [260, 420], 1.5)), before=ST() + [["tap", 0, WORD], SELECT])
case("words under a chosen highlight are marked", [["tap", 0, WORD], ["count", ".box.picked"], ["dragtext", 0, "bed", "bed"], ["count", ".selection-bar"], ["count", ".box.picked"]], lambda o, p: must([n for n, _ in o["count"]] == [1, 1, 0], o["count"]), before=[SELECT, ["dragtext", 0, "bed", "bed"], ["hitit", ".selection-bar >> Highlight"], ["rest"]], changes=0)

main()
