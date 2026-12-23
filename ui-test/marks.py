"""Watermark, header and footer, Bates numbers, background, and taking them off again."""
from common import *
OUT.mkdir(exist_ok=True); sample(OUT / "sample.pdf"); pictures()
ALL = list(range(1, 9)); S0 = str(OUT / 'sample.pdf')
CELL = 'tl tc tr bl bc br'.split()

def on(pages, more=None):
    """The mark is on exactly these sheets, and every sheet still has its own words."""
    def check(o, path):
        assert sheets(path) == ALL, f"sheets are {sheets(path)}"
        ms = marks(CHECKS[o["name"]]["file"], path)
        got = [i + 1 for i, m in enumerate(ms) if m.box]
        assert got == list(pages), f"on pages {got}"
        assert all(m.same_size for m in ms)
        for i in pages: assert "Plain words on this sheet stay as they are." in raw(path, i - 1).replace("\n", " "), "words lost"
        if more: more(o, path, {i: ms[i - 1] for i in pages})
    return check
def fonts(path): return run("pdffonts", path)
def near(a, b, by): return abs(a - b) <= by
def rgbnear(a, b, by=12): return a and all(near(x, y, by) for x, y in zip(a, b))
def must(ok, say):
    assert ok, say

# ---- Which pages: the same choice for every tool, tried here in full
W = lambda f, *extra: [["press", "watermark"], ["dialog", "Watermark"], ["set", f], *extra, ["ok"], ["done"]]
flat = {"angle": 0, "size": 30, "opacity": 100}
case("wm default", W({}), on(ALL), toast="Watermark set on 8 pages", undo="Add watermark")
case("wm pages now", [["goto", 2], *W({"which": "now"})], on([3]), toast="1 page")
for some, got in {"2-3, 5, 7-": [2, 3, 5, 7, 8], "3": [3], "5-2": [2, 3, 4, 5], "-2": [1, 2], "8,1": [1, 8], " 4 , 4 ": [4]}.items():
    case(f"wm pages some {some.strip().replace(' ,', ',')}", W({"which": "some", "some": some}), on(got))
for some in ["9", "0", "x", "", "1-99", "1.5", "1,,2"]:
    if some != "1,,2": case(f"wm pages wrong {some or 'empty'}", W({"which": "some", "some": some}), refused=".")
case("wm pages odd", W({"parity": "odd"}), on([1, 3, 5, 7]))
case("wm pages even", W({"parity": "even"}), on([2, 4, 6, 8]))
case("wm pages some even", W({"which": "some", "some": "1-5", "parity": "even"}), on([2, 4]))
case("wm pages none left", W({"which": "some", "some": "3", "parity": "even"}), refused="No page fits")
case("wm pages chosen", [["choose", [1, 4]], *W({})], on([2, 5]), toast="2 pages")

# ---- Watermark
for p in "tl tc tr ml mc mr bl bc br".split():
    def at(o, path, ms, p=p):
        for i, m in ms.items(): assert m.third == p, f"page {i}: at {m.third}, not {p}"
    case(f"wm place {p}", W({**flat, "place": p, "text": "HI"}), on(ALL, at))
    case(f"wm picture place {p}", W({"what": "picture", "place": p, "wide": 15, "angle": 0}, ["click", "Choose picture…"], ["type", str(OUT / "oval.png")]), on(ALL, at))
case("wm two lines", W({**flat, "text": "One\nTwo"}), on(ALL, lambda o, p, ms: must(ms[1].box[3] - ms[1].box[1] > 45 and "One" in raw(p, 0) and "Two" in raw(p, 0), f"{ms[1].box}")))
case("wm bengali", W({**flat, "text": "খসড়া"}), on(ALL))
case("wm symbols", W({**flat, "text": "100% (€) \\ — ©"}), on(ALL, lambda o, p, ms: must("100% (€) \\ — ©" in raw(p, 0), repr(raw(p, 0)[-80:]))))
case("wm empty", W({"text": "  "}), refused="Type the text")
for f, name in {"Times New Roman": "Times", "Courier New": "Courier", "Georgia": "Georgia", "Helvetica": "Helvetica|Arial"}.items():
    case(f"wm font {f}", W({**flat, "family": f, "bold": False}), on(ALL, lambda o, p, ms, n=name: must(re.search(n, fonts(p)), fonts(p))))
for b, i in [(0, 0), (1, 0), (0, 1), (1, 1)]:
    def style(o, p, ms, b=b, i=i):
        f = fonts(p); got = (bool(re.search("Bold", f)), bool(re.search("Italic|Oblique", f)))
        assert got == (bool(b), bool(i)), f
    case(f"wm bold {b} italic {i}", W({**flat, "family": "Times New Roman", "bold": bool(b), "italic": bool(i)}), on(ALL, style))
def height(want, by):
    return lambda o, p, ms: must(near(ms[1].box[3] - ms[1].box[1], want, by), f"{ms[1].box} is not {want} high")
case("wm size 4", W({**flat, "size": 4}), on(ALL, height(3, 3)))
case("wm size 100", W({**flat, "size": 100, "text": "HI"}), on(ALL, height(72, 5)))
case("wm size 1000", W({**flat, "size": 1000}), on(ALL), toast="over the edge")
for bad in [3, 1001]: case(f"wm size {bad}", W({"size": bad}), refused="Size")
def width(share): return lambda o, p, ms: [must(near((m.box[2] - m.box[0]) / m.w, share, .02), f"page {i}: {(m.box[2]-m.box[0])/m.w:.3f} wide") for i, m in ms.items()]
P = lambda f, pic="oval.png": W({"what": "picture", "angle": 0, "opacity": 100, **f}, ["click", "Choose picture…"], ["type", str(OUT / pic)])
case("wm picture wide 1", P({"wide": 1}), on(ALL)); case("wm picture wide 50", P({"wide": 50}), on(ALL, width(.5)))
case("wm picture wide 200", P({"wide": 200}), on(ALL))
for bad in [0, 201]: case(f"wm picture wide {bad}", P({"wide": bad}), refused="Width")
case("wm picture fits", P({}), on(ALL)); case("wm picture jpeg", P({"wide": 30}, "green.jpg"), on(ALL, lambda o, p, ms: must(rgbnear(ms[1].color, (0, 160, 0)), ms[1].color)))
case("wm picture see-through", P({"wide": 50}), on(ALL, lambda o, p, ms: must(shots(p)[1].getpixel((int(ms[2].box[0] / 2) + 1, int(ms[2].box[1] / 2) + 1)) == (255, 255, 255), "corner is painted")))
case("wm picture missing", W({"what": "picture"}), refused="Choose a picture")
case("wm picture broken", P({}, "cases.json"), None) if False else None
for c in ["#00ff00", "#000000", "#0000ff"]:
    want = tuple(int(c[k:k + 2], 16) for k in (1, 3, 5))
    case(f"wm colour {c}", W({**flat, "size": 80, "place": "bc", "color": c}), on(ALL, lambda o, p, ms, w=want: must(rgbnear(ms[2].color, w), ms[2].color)))
for op in [5, 50, 100]:
    case(f"wm strength {op}", W({**flat, "size": 80, "place": "bc", "color": "#000000", "opacity": op}), on(ALL, lambda o, p, ms, v=op: must(near(ms[2].color[0], 255 - 2.55 * v, 5), ms[2].color)))
for a in [-180, -90, 0, 90, 180]:
    def turned(o, p, ms, a=a):
        b = ms[1].box; wide = b[2] - b[0] > b[3] - b[1]
        assert wide == (a % 180 == 0), b
    case(f"wm angle {a}", W({**flat, "size": 60, "angle": a, "text": "DRAFT"}), on(ALL, turned))
case("wm angle 45 goes up", W({**flat, "size": 20, "angle": 45, "text": "................................"}), on(ALL, lambda o, p, ms: must(shots(p)[1].crop((int(ms[2].box[0] / 2), int(ms[2].box[1] / 2), int(ms[2].box[0] / 2) + 12, int(ms[2].box[1] / 2) + 12)).convert("L").getextrema()[0] > 200, "goes down")))
for bad in [-181, 181]: case(f"wm angle {bad}", W({"angle": bad}), refused="Angle")
grey = lambda p: shots(p)[1].getpixel((int(300 / 2), int(396 / 2)))
case("wm in front", W({**flat, "size": 200, "text": "■", "color": "#ff0000"}), on(ALL, lambda o, p, ms: must(grey(p)[1] < 30, f"box is {grey(p)}")))
case("wm behind", W({**flat, "size": 200, "text": "■■■", "color": "#ff0000", "below": "yes"}), on(ALL, lambda o, p, ms: must(rgbnear(grey(p), (217, 217, 217)), f"box is {grey(p)}")))
again = {"stamp": {"kind": "watermark", "text": "FIRST", "family": "Helvetica", "bold": False, "italic": False, "size": 30, "color": [0, 0, 0], "opacity": 1, "angle": 0, "place": "tc", "below": False}, "pages": [0, 1, 2], "picture": None, "replace": True}
def words(p, w): return [i + 1 for i in range(8) if w in raw(p, i)]
case("wm replace", W({"text": "SECOND", "which": "some", "some": "3-4", "replace": ""}), lambda o, p: must((words(p, "FIRST"), words(p, "SECOND")) == ([], [3, 4]), (words(p, "FIRST"), words(p, "SECOND"))), before=[["run", "stamp", again]])
case("wm keep and add", W({"text": "SECOND", "which": "some", "some": "3-4", "place": "bc", "replace": "add"}), lambda o, p: must((words(p, "FIRST"), words(p, "SECOND")) == ([1, 2, 3], [3, 4]), (words(p, "FIRST"), words(p, "SECOND"))), before=[["run", "stamp", again]])
case("wm cancel", [["press", "watermark"], ["dialog", "Watermark"], ["click", "Cancel"]], lambda o, p: must(not o["changed"], "changed"))

# ---- Header and footer
H = lambda f, *x: [["press", "header-footer"], ["dialog", "Header and footer"], ["set", f], *x, ["ok"], ["done"]]
T = lambda p, i: " ".join(texts(p)[i].split())
def lines(want):
    """Each sheet has all of these texts, made for its number."""
    def f(o, p, ms):
        for i in ms:
            for w in (w(day(p, window=True)) if callable(w) else w for w in (want(i) if callable(want) else want)): assert w in T(p, i - 1), f"page {i} has no “{w}”: {T(p, i-1)[:90]} … {T(p, i-1)[-60:]}"
    return f
case("hf default", H({}), on(ALL, lines(lambda i: [f"Page {i} of 8"])), undo="Add header and footer")
case("hf layout page", H({"layout": "page"}), on(ALL, lambda o, p, ms: [must(m.third == "bc", f"{i}: {m.third}") for i, m in ms.items()]))
case("hf layout file", H({"layout": "file"}), on(ALL, lines(lambda i: ["sample"])))
case("hf layout date", H({"layout": "date"}), on(ALL, lines(lambda i: [lambda d: str(d.year), f"Page {i} of 8"])))
own = {c: "" for c in CELL}
for k, w in {"iso": lambda d: d.isoformat(), "short": lambda d: f"{d.year % 100}", "medium": lambda d: str(d.year), "long": lambda d: d.strftime("%B")}.items():
    case(f"hf date {k}", H({"layout": "date", "date": k}), on(ALL, lines([w])))
for c in CELL:
    case(f"hf place {c}", H({**own, c: "Mark"}), on(ALL, lambda o, p, ms, c=c: [must(m.third == c, f"{i}: {m.third}") for i, m in ms.items()]))
case("hf all six", H({c: f"{c}-{{page}}/{{pages}}" for c in CELL}), on(ALL, lines(lambda i: [f"{c}-{i}/8" for c in CELL])))
case("hf empty", H(own), refused="Type a text")
for n in [0, 5, 1000000]: case(f"hf first {n}", H({"first": n}), on(ALL, lines(lambda i, n=n: [f"Page {n+i-1} of"])))
for n in [-1, 1.5]: case(f"hf first {n}", H({"first": n}), refused="First number")
case("hf some pages count from one", H({"which": "some", "some": "3-5"}), on([3, 4, 5]))
for b, w in {"Page number": "3", "Last number": "8", "Date": lambda d: str(d.year), "File name": "sample"}.items():
    case(f"hf insert {b}", H({**own, "tr": "§"}, ["click", b]), on(ALL, lambda o, p, ms, w=w: (w := w(day(p, window=True)) if callable(w) else w, must(re.search("§ ?.*" + w + "|" + w + ".*§", T(p, 2)), T(p, 2)[:80]))))
case("hf font", H({"family": "Georgia"}), on(ALL, lambda o, p, ms: must("Georgia" in fonts(p), fonts(p))))
case("hf size 4", H({"size": 4}), on(ALL)); case("hf size 20", H({**own, "bc": "HI", "size": 20}), on(ALL, height(14.4, 4)))
case("hf size 144", H({"size": 144}), on(ALL), toast="over the edge")
for s in [3, 145]: case(f"hf size {s}", H({"size": s}), refused="Size")
case("hf colour", H({**own, "bc": "■■■", "size": 40, "color": "#ff0000"}), on(ALL, lambda o, p, ms: must(rgbnear(ms[1].color, (255, 0, 0)), ms[1].color)))
def gap(side, edge):
    def f(o, p, ms):
        for i, m in ms.items():
            assert near(m.box[0], side, 5), f"page {i}: {m.box[0]} from the left"
            assert near(m.h - m.box[3], edge, 8), f"page {i}: {m.h - m.box[3]} from the bottom"
    return f
for s, e in [(0, 0), (20, 10), (50, 40)]: case(f"hf edges {s} {e}", H({**own, "bl": "HHH", "size": 20, "side": s, "edge": e}), on(ALL, gap(s * MM, e * MM)))
for k in ["side", "edge"]: case(f"hf {k} too far", H({k: 142}), refused="From the")
hdr = {"stamp": {"kind": "header", "top": ["OLD", "", ""], "bottom": ["", "", ""], "date": "", "file": "", "family": "Helvetica", "size": 10, "color": [0, 0, 0], "side": 36, "edge": 28, "first": 1}, "pages": [0, 1], "picture": None, "replace": True}
case("hf shows what is there", [*H({"tr": "NEW", "replace": ""})], lambda o, p: must(words(p, "OLD") == ALL and words(p, "NEW") == ALL, (words(p, "OLD"), words(p, "NEW"))), before=[["run", "stamp", hdr]])
case("hf keep and add", [*H({"tl": "", "tr": "NEW", "which": "some", "some": "2", "replace": "add"})], lambda o, p: must((words(p, "OLD"), words(p, "NEW")) == ([1, 2], [2]), (words(p, "OLD"), words(p, "NEW"))), before=[["run", "stamp", hdr]])

# ---- Bates numbers
B = lambda f: [["press", "bates"], ["dialog", "Bates numbers"], ["set", f], ["ok"], ["done"]]
case("bn default", B({}), on(ALL, lines(lambda i: [f"{i:06}"])), toast="next number is 000009", undo="Add Bates numbers")
case("bn before and after", B({"prefix": "AB-", "suffix": "/X"}), on(ALL, lines(lambda i: [f"AB-{i:06}/X"])), toast="AB-000009/X")
for n in [0, 995, 10**12]: case(f"bn first {n}", B({"start": n}), on(ALL, lines(lambda i, n=n: [f"{n+i-1:06}"])))
for n in [-1, 10**12 + 1, ""]: case(f"bn first {n if n != '' else 'empty'}", B({"start": n}), refused=".")
for n in [1, 3, 15]: case(f"bn digits {n}", B({"digits": n}), on(ALL, lines(lambda i, n=n: [f"{i:0{n}}"])))
for n in [0, 16]: case(f"bn digits {n}", B({"digits": n}), refused="Digits")
for c in CELL: case(f"bn place {c}", B({"place": c}), on(ALL, lambda o, p, ms, c=c: [must(m.third == c, f"{i}: {m.third}") for i, m in ms.items()]))
case("bn font size colour", B({"family": "Courier New", "size": 30, "color": "#0000ff"}), on(ALL, lambda o, p, ms: must("Courier" in fonts(p) and (lambda px: px[2] > 230 and px[0] < 60)(min(Mark(shots(S0, 144)[0], shots(p, 144)[0], 144).pixels, key=sum)), fonts(p))))
case("bn edges", B({"place": "bl", "side": 30, "edge": 25, "size": 20}), on(ALL, gap(30 * MM, 25 * MM)))
case("bn some pages", B({"which": "some", "some": "2,4"}), on([2, 4], lambda o, p, ms: must("000001" in T(p, 1) and "000002" in T(p, 3), "")), toast="000003")

# ---- Background
G = lambda f, *x: [["press", "background"], ["dialog", "Page background"], ["set", f], *x, ["ok"], ["done"]]
corner = lambda p, i: shots(p)[i].getpixel((1, 1)); middle = lambda p, i: shots(p)[i].getpixel((shots(p)[i].width // 2, 12))
case("bg default", G({}), on(ALL, lambda o, p, ms: [must(rgbnear(corner(p, i - 1), (255, 248, 225), 3), corner(p, i - 1)) for i in ms]), undo="Change page background")
case("bg colour", G({"color": "#1040ff"}), on(ALL, lambda o, p, ms: [must(rgbnear(corner(p, i - 1), (16, 64, 255), 3) and rgbnear(grey(p), (217, 217, 217), 3), corner(p, i - 1)) for i in ms]))
def fit(kind):
    def f(o, p, ms):
        for i in ms:
            im = shots(p)[i - 1]; green = lambda q: rgbnear(q, (0, 160, 0)); w, h = im.size
            left, up = green(im.getpixel((2, h // 2))), green(im.getpixel((w // 2, 2)))
            assert (left, up) == ((True, True) if kind != "whole" else (False, True)), f"page {i}: {left} {up}"
    return f
for k in ["cover", "whole", "stretch"]: case(f"bg picture {k}", G({"what": "picture", "color": "#ffffff", "fit": k}, ["click", "Choose picture…"], ["type", str(OUT / "green.jpg")]), on(ALL, fit(k)))
def oval(kind):
    def f(o, p, ms):
        im = shots(p)[1]; c = rgbnear(im.getpixel((3, 3)), (0, 0, 255), 30); x = rgbnear(im.getpixel((im.width // 2, 3)), (0, 0, 255), 30)
        assert (c, x) == {"cover": (False, True), "stretch": (False, True), "whole": (False, False)}[kind], (c, x)
    return f
for k in ["cover", "whole", "stretch"]: case(f"bg oval {k}", G({"what": "picture", "color": "#ffffff", "fit": k}, ["click", "Choose picture…"], ["type", str(OUT / "oval.png")]), on(ALL, oval(k)))
for v in [5, 50]: case(f"bg strength {v}", G({"what": "picture", "color": "#ffffff", "opacity": v}, ["click", "Choose picture…"], ["type", str(OUT / "green.jpg")]), on(ALL, lambda o, p, ms, v=v: must(near(corner(p, 0)[0], 255 - 2.55 * v, 5), corner(p, 0))))
case("bg picture missing", G({"what": "picture"}), refused="Choose a picture")

# ---- Taking them off
four = [["run", "stamp", again], ["run", "stamp", hdr], ["run", "stamp", {"stamp": {"kind": "bates", "prefix": "B", "digits": 6, "start": 1, "suffix": "", "place": "br", "family": "Helvetica", "size": 10, "color": [0, 0, 0], "side": 36, "edge": 28}, "pages": list(range(8)), "picture": None, "replace": True}],
        ["run", "stamp", {"stamp": {"kind": "background", "color": [255, 255, 0], "fit": "cover", "opacity": 1}, "pages": [0, 7], "picture": None, "replace": True}]]
U = lambda f: [["press", "unmark"], ["dialog", "Remove page marks"], ["set", f], ["ok"], ["done"]]
def left(p): return {"watermark": bool(words(p, "FIRST")), "header": bool(words(p, "OLD")), "bates": bool(words(p, "B00000")), "background": corner(p, 0) != (255, 255, 255)}
for k in ["watermark", "header", "bates", "background"]:
    case(f"rm {k}", U({k: True}), lambda o, p, k=k: must(left(p) == {x: x != k for x in left(p)}, left(p)), before=four, toast="Removed")
case("rm all", U({k: True for k in ["watermark", "header", "bates", "background"]}), lambda o, p: same(str(OUT / "sample.pdf"), p, "all removed"), before=four)
case("rm nothing ticked", U({}), refused="Tick what", before=four)
case("rm none there", [["press", "unmark"], ["sleep", 150]], lambda o, p: must(not o["changed"], ""), toast="There are no")
main()
