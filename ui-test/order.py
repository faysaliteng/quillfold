"""Crop, resize, turn, order, split, exchange, insert, delete and extract pages."""
from common import *
S0 = str(OUT / "sample.pdf"); ALL = list(range(1, 9)); LOCKED = SAMPLES / "locked-aes256.pdf"
# A second file, with sheets called A to D, one of them wide.
other(OUT / "other3.pdf", 3); other(OUT / "other10.pdf", 10)
def names(p): return [(m[0] if (m := re.search(r"(Sheet|Other) \d+", raw(p, i))) else "blank") for i in range(len(reader(p).pages))]
def seq(want, more=None):
    want = [f"Sheet {x}" if isinstance(x, int) else {"-": "blank"}.get(x, x.replace("o", "Other ")) for x in want]
    def f(o, p):
        assert names(p) == want, f"order is {names(p)}"
        assert o["pages"], "the window shows another number of pages"
        a, b = shots(S0), shots(p)
        for i, w in enumerate(want):
            if w.startswith("Sheet") and more is None: assert ImageChops.difference(a[int(w[6:]) - 1], b[i]).getbbox() is None if a[int(w[6:]) - 1].size == b[i].size else False, f"{w} looks different"
        if more: more(o, p)
    return f

# ---- Crop: with numbers, with the mouse is tried by hand
C = lambda cut, **sel: [["press", "crop"], *([["panel", "Pages", sel["which"]]] if "which" in sel else []), *([["panel", "Which pages", sel["some"]]] if "some" in sel else []), *([["panel", "Of these", sel["parity"]]] if "parity" in sel else []),
                        *[["panel", f"{k} (mm)", v] for k, v in cut.items()], ["panelclick", "Crop"]]
def cropped(cut, pages):
    l, r, t, b = [round(cut.get(k, 0) * MM, 2) for k in ("Left", "Right", "Top", "Bottom")]
    def f(o, p):
        assert names(p) == [f"Sheet {i}" for i in ALL]
        for i in ALL:
            (w, h), (nw, nh) = size(S0, i - 1), size(p, i - 1)
            want = (w - l - r, h - t - b) if i in pages else (w, h)
            assert near(nw, want[0], .6) and near(nh, want[1], .6), f"sheet {i} is {nw:.1f} × {nh:.1f}, not {want[0]:.1f} × {want[1]:.1f}"
            if i in pages:
                a, z = shots(S0, 72)[i - 1], shots(p, 72)[i - 1]
                cutout = a.crop((round(l), round(t), round(l) + z.width, round(t) + z.height))
                d = ImageChops.difference(cutout.convert("L"), z.convert("L")); gone = sum(d.point(lambda v: 255 if v > 200 else 0).histogram()[255:])
                assert gone < 60, f"sheet {i}: other content is left ({gone})"
    return f
for k in ["Left", "Right", "Top", "Bottom"]: case(f"crop {k}", C({k: 25.4}, which="all"), cropped({k: 25.4}, ALL), undo="Crop pages")
c4 = {"Left": 10, "Right": 20, "Top": 30, "Bottom": 40}
case("crop all sides", C(c4, which="all"), cropped(c4, ALL), toast="8 pages cropped. What was cut off is hidden, not deleted")
case("crop this page", [["goto", 2], *C(c4)], cropped(c4, [3])); case("crop some", C(c4, which="some", some="2,4-5"), cropped(c4, [2, 4, 5]))
case("crop odd", C(c4, which="all", parity="odd"), cropped(c4, [1, 3, 5, 7])); case("crop turned page", [["goto", 3], *C(c4)], cropped(c4, [4]))
case("crop twice", C(c4, which="all") + [["sleep", 200], ["panel", "Left (mm)", 10], ["panelclick", "Crop"]], cropped({**c4, "Left": 20}, ALL), changes=2)
case("crop back", C(c4, which="all") + [["sleep", 200], ["panelclick", "Show full pages"]], lambda o, p: same(S0, p, "shown in full"), toast="shown in full again", changes=2)
case("crop back of nothing", [["press", "crop"], ["panelclick", "Show full pages"], ["sleep", 100]], lambda o, p: must(not o["changed"]), toast="not cropped")
case("crop clear", [["press", "crop"], ["panel", "Left (mm)", 10], ["panelclick", "Clear frame"], ["sleep", 50]], lambda o, p: must(not o["changed"]))

# ---- Resize
R = lambda f: [["press", "resize"], ["dialog", "Resize pages"], ["set", f], ["ok"], ["done"]]
SIZES = {"a3": (841.89, 1190.55), "a4": (595.28, 841.89), "a5": (419.53, 595.28), "letter": (612, 792), "legal": (612, 1008), "tabloid": (792, 1224)}
def resized(want, scale, pages=ALL):
    def f(o, p):
        assert names(p) == [f"Sheet {i}" for i in ALL]
        for i in ALL:
            (w, h), (nw, nh) = size(S0, i - 1), size(p, i - 1); x = want(w, h) if i in pages else (w, h)
            assert near(nw, x[0], .3) and near(nh, x[1], .3), f"sheet {i} is {nw:.1f} × {nh:.1f}, not {x}"
            k = min(x[0] / w, x[1] / h) if scale else 1
            box = lambda im: ImageChops.difference(im.convert("L"), Image.new("L", im.size, 255)).getbbox()
            seen = Image.new("RGB", (w_ := round(w), h_ := round(h)), "white"); keep = [round(v) for v in (max(0, w / 2 - x[0] / 2 / k), max(0, h / 2 - x[1] / 2 / k), min(w, w / 2 + x[0] / 2 / k), min(h, h / 2 + x[1] / 2 / k))]
            seen.paste(shots(S0, 72)[i - 1].crop(keep), keep[:2])
            a, b = box(seen), box(shots(p, 72)[i - 1]); to = [(a[0] - w / 2) * k + x[0] / 2, (a[1] - h / 2) * k + x[1] / 2, (a[2] - w / 2) * k + x[0] / 2, (a[3] - h / 2) * k + x[1] / 2]
            to = [max(0, to[0]), max(0, to[1]), min(x[0], to[2]), min(x[1], to[3])]
            assert all(near(q, r, 2.5) for q, r in zip(b, to)), f"sheet {i}: content at {b}, not {[round(v) for v in to]}"
    return f
for k, (a, b) in SIZES.items():
    case(f"size {k} fit stay", R({"paper": k, "turn": "yes", "scale": "yes"}), resized(lambda w, h, a=a, b=b: (b, a) if w > h else (a, b), True), undo="Resize pages")
    case(f"size {k} keep upright", R({"paper": k, "turn": "", "scale": ""}), resized(lambda w, h, a=a, b=b: (a, b), False))
case("size a4 fit upright", R({"paper": "a4", "turn": "", "scale": "yes"}), resized(lambda w, h: SIZES["a4"], True)); case("size a4 keep stay", R({"paper": "a4", "turn": "yes", "scale": ""}), resized(lambda w, h: SIZES["a4"][::-1] if w > h else SIZES["a4"], False))
case("size own", R({"paper": "own", "w": 100, "h": 300}), resized(lambda w, h: (100 * MM, 300 * MM), True)); case("size own some", R({"paper": "own", "w": 200, "h": 200, "which": "some", "some": "3-4"}), resized(lambda w, h: (200 * MM, 200 * MM), True, [3, 4]))
case("size own smallest", R({"paper": "own", "w": 7, "h": 7}), lambda o, p: must(near(size(p, 0)[0], 7 * MM, .2)))
for w in [0, 6, 6000, ""]: case(f"size own {'empty' if w == '' else w} wide", [*R({"paper": "own", "w": w, "h": 100})[:-1], ["sleep", 80]], lambda o, p: must(not o["changed"], "accepted"), toast="7 mm to 5 m")
case("size and back", R({"paper": "a5"}) + R({"paper": "letter", "turn": "yes"}), lambda o, p: must(near(size(p, 0)[0], 612, .3) and names(p) == [f"Sheet {i}" for i in ALL]), changes=2)

# ---- Turn
case("turn right", [["goto", 1], ["press", "rotate-right"], ["sleep", 80]], lambda o, p: must([pg.rotation for pg in reader(p).pages] == [0, 90, 0, 90, 0, 0, 180, 0], [pg.rotation for pg in reader(p).pages]))
case("turn left", [["goto", 3], ["press", "rotate-left"], ["sleep", 80]], lambda o, p: must([pg.rotation for pg in reader(p).pages] == [0, 0, 0, 0, 0, 0, 180, 0], [pg.rotation for pg in reader(p).pages]))
case("turn chosen", [["choose", [0, 6]], ["press", "rotate-right"], ["sleep", 80]], lambda o, p: must([pg.rotation for pg in reader(p).pages] == [90, 0, 0, 90, 0, 0, 270, 0], [pg.rotation for pg in reader(p).pages]))
case("turn four times", [["press", "rotate-right"], ["sleep", 40]] * 4, lambda o, p: same(S0, p, "a full turn"), changes=4)

# ---- Order
D = lambda f: [["press", "duplicate"], ["dialog", "Duplicate pages"], ["set", f], ["ok"], ["done"]]
case("copy this", [["goto", 2], *D({})], seq([1, 2, 3, 3, 4, 5, 6, 7, 8]), undo="Duplicate pages"); case("copy some after", D({"which": "some", "some": "2,4"}), seq([1, 2, 3, 4, 2, 4, 5, 6, 7, 8]))
case("copy some end", D({"which": "some", "some": "2,4", "to": "end"}), seq([*ALL, 2, 4])); case("copy some start", D({"which": "some", "some": "7-8", "to": "start"}), seq([7, 8, *ALL])); case("copy all", D({"which": "all"}), seq([*ALL, *ALL]))
case("copy chosen", [["choose", [0, 7]], *D({"to": "start"})], seq([1, 8, *ALL])); case("copy even end", D({"which": "all", "parity": "even", "to": "end"}), seq([*ALL, 2, 4, 6, 8])); case("copy wrong", D({"which": "some", "some": "12"}), refused="8 pages")
V = lambda f: [["press", "reverse"], ["dialog", "Reverse pages"], ["set", f], ["ok"], ["done"]]
case("reverse all", V({}), seq(ALL[::-1])); case("reverse some", V({"which": "some", "some": "2-4"}), seq([1, 4, 3, 2, 5, 6, 7, 8])); case("reverse odd", V({"parity": "odd"}), seq([7, 2, 5, 4, 3, 6, 1, 8])); case("reverse one", V({"which": "some", "some": "2"}), refused="at least two"); case("reverse chosen", [["choose", [0, 1, 7]], *V({})], seq([8, 2, 3, 4, 5, 6, 7, 1]))
case("reverse in one page", [["press", "reverse"], ["sleep", 60]], lambda o, p: must(not o["changed"]), file="report.pdf", toast="only one page")
X = lambda f: [["press", "swap"], ["dialog", "Swap two pages"], ["set", f], ["ok"], ["done"]]
case("swap default", X({}), seq([2, 1, 3, 4, 5, 6, 7, 8])); case("swap far", X({"a": 8, "b": 2}), seq([1, 8, 3, 4, 5, 6, 7, 2])); case("swap at the end", [["goto", 7], *X({})], seq([1, 2, 3, 4, 5, 6, 8, 7])); case("swap chosen", [["choose", [2, 5]], *X({})], seq([1, 2, 6, 4, 5, 3, 7, 8]))
case("swap same", X({"a": 3, "b": 3}), refused="same page"); case("swap 9", X({"a": 9, "b": 3}), refused="Page"); case("swap 0", X({"a": 0, "b": 3}), refused="Page"); case("swap empty", X({"a": "", "b": 3}), refused="Type two")

# ---- With another file
E = lambda f, pick="other3.pdf": [["press", "replace-pages"], ["type", str(OUT / pick)], ["dialog", "Replace with"], ["set", f], ["ok"], ["done"]]
case("exchange this", [["goto", 1], *E({})], seq([1, "o1", 3, 4, 5, 6, 7, 8]), undo="Replace pages"); case("exchange some", E({"which": "some", "some": "2,5", "from": 2}), seq([1, "o2", 3, 4, "o3", 6, 7, 8]))
case("exchange too many", [*E({"which": "some", "some": "1-4"})[:-1], ["sleep", 100]], lambda o, p: must(not o["changed"], "changed"), toast="."); case("exchange from 9", [*E({"from": 9})[:-1], ["sleep", 100]], lambda o, p: must(not o["changed"], "changed"), toast=".")
case("exchange all", E({"which": "all"}, "other10.pdf"), seq([f"o{i}" for i in ALL]))
case("exchange missing file", [["press", "replace-pages"], ["type", str(OUT / "none.pdf")], ["set", {}], ["ok"], ["sleep", 100]], lambda o, p: must(not o["changed"]), toast="Could not read")
I = lambda f, pick: [["press", "interleave"], ["type", str(OUT / pick)], ["dialog", "Interleave with"], ["set", f], ["ok"], ["done"]]
case("mix short", I({}, "other3.pdf"), seq([1, "o1", 2, "o2", 3, "o3", 4, 5, 6, 7, 8])); case("mix short back", I({"backwards": "yes"}, "other3.pdf"), seq([1, "o3", 2, "o2", 3, "o1", 4, 5, 6, 7, 8]))
case("mix long", I({}, "other10.pdf"), seq([x for i in ALL for x in (i, f"o{i}")] + ["o9", "o10"])); case("mix long back", I({"backwards": "yes"}, "other10.pdf"), seq([x for i in ALL for x in (i, f"o{11-i}")] + ["o2", "o1"]))
case("insert file", [["goto", 1], ["press", "insert-pdf"], ["type", str(OUT / "other3.pdf")], ["sleep", 150]], seq([1, 2, "o1", "o2", "o3", 3, 4, 5, 6, 7, 8])); case("insert blank", [["goto", 1], ["press", "insert-blank"], ["sleep", 80]], seq([1, 2, "-", 3, 4, 5, 6, 7, 8]))
def pw(tool, title=None): return [["press", tool], ["type", str(LOCKED)], *([["dialog", title], ["ok"]] if title else []), ["until", "Password"], ["pass", "reader"], ["sleep", 200]]
case("insert locked", pw("insert-pdf"), lambda o, p: must(len(reader(p).pages) == 9)); case("mix locked", pw("interleave", "Interleave"), lambda o, p: must(len(reader(p).pages) == 9)); case("exchange locked", pw("replace-pages", "Replace"), lambda o, p: must(len(reader(p).pages) == 8 and names(p)[1] == "Sheet 2" and names(p)[0] == "blank", names(p)))

# ---- Delete and extract
case("delete this", [["goto", 4], ["press", "delete-pages"], ["sleep", 80]], seq([1, 2, 3, 4, 6, 7, 8]), toast="1 page deleted"); case("delete chosen", [["choose", [0, 3, 7]], ["press", "delete-pages"], ["sleep", 80]], seq([2, 3, 5, 6, 7]))
case("delete all", [["choose", list(range(8))], ["press", "delete-pages"], ["sleep", 80]], lambda o, p: must(not o["changed"], "all pages went"), toast=".")
x1 = folder("extract") / "one.pdf"; x2 = folder("extract") / "three.pdf"
case("extract this", [["goto", 4], ["press", "extract-pages"], ["type", str(x1)], ["sleep", 100]], lambda o, p: must(not o["changed"] and names(str(x1)) == ["Sheet 5"], ""), toast="1 page saved"); case("extract chosen", [["choose", [1, 2, 6]], ["press", "extract-pages"], ["type", str(x2)], ["sleep", 100]], lambda o, p: must(names(str(x2)) == ["Sheet 2", "Sheet 3", "Sheet 7"]))

# ---- Split
def L(f, name, **k): return [["press", "split"], ["dialog", "Split into"], ["set", f], ["ok"], ["type", str(folder(name))], ["sleep", 60], ["done"]]
def parts(name, want):
    def f(o, p):
        got = {q.stem: names(str(q)) for q in sorted(folder(name).glob("*.pdf"))}
        want_ = {k: [f"Sheet {i}" for i in v] for k, v in want.items()}
        assert got == want_, got
        assert not o["changed"], "the document changed"
        for q in folder(name).glob("*.pdf"):
            for i, s in enumerate(names(str(q))): assert ImageChops.difference(shots(str(q))[i], shots(S0)[int(s[6:]) - 1]).getbbox() is None, f"{q.stem}: {s} looks different"
    return f
case("split every 1", L({}, "every1"), parts("every1", {f"sample page {i}": [i] for i in ALL}), toast="8 files saved"); case("split every 3", L({"every": 3}, "every3"), parts("every3", {"sample pages 1-3": [1, 2, 3], "sample pages 4-6": [4, 5, 6], "sample pages 7-8": [7, 8]}))
case("split at", L({"how": "at", "at": "3, 7"}, "at"), parts("at", {"sample pages 1-2": [1, 2], "sample pages 3-6": [3, 4, 5, 6], "sample pages 7-8": [7, 8]})); case("split at bookmarks", L({"how": "marks"}, "marks"), parts("marks", {"01 First part": [1, 2, 3], "02 Second part": [4, 5, 6], "03 Third part three": [7, 8]}))
for bad in [0, 8]: case(f"split every {bad}", [["press", "split"], ["dialog", "Split into"], ["set", {"every": bad}], ["ok"]], refused="Pages in each")
case("split at 9", [["press", "split"], ["dialog", "Split into"], ["set", {"how": "at", "at": "9"}], ["ok"]], refused="8 pages")
def bysize(o, p):
    fs = sorted(folder("size").glob("*.pdf")); total = sum((names(str(q)) for q in fs), [])
    assert len(fs) > 1 and sum(len(reader(str(q)).pages) for q in fs) == 6 and all(q.stat().st_size <= 50000 or len(reader(str(q)).pages) == 1 for q in fs), [(q.name, q.stat().st_size) for q in fs]
case("split by size", L({"how": "size", "mb": 0.05}, "size"), bysize, file="form.pdf"); case("split one page", [["press", "split"], ["sleep", 60]], lambda o, p: must(not o["changed"]), file="report.pdf", toast="only one page")
# ---- Pages with numbers of their own, read back with pypdf
def labels(p): return list(reader(p).page_labels)
def labelled(src, path, *ranges):
    w = pypdf.PdfWriter(clone_from=str(src))
    for a, b, kw in ranges: w.set_page_label(a, b, **kw)
    w.write(path)
BOOK = OUT / "book.pdf"; labelled(S0, BOOK, (0, 2, {"style": "/r"}), (3, 6, {"style": "/D"}), (7, 7, {"style": "/D", "prefix": "A-"}))
labelled(OUT / "other3.pdf", OUT / "book3.pdf", (0, 2, {"style": "/A"}))
B = "i ii iii 1 2 3 4 A-1".split()
def called(want, sheets=None, box=None):
    want = want.split()
    def f(o, p):
        assert labels(p) == ["" if w == "-" else w for w in want], labels(p)
        if sheets: assert names(p) == [f"Sheet {x}" if isinstance(x, int) else {"-": "blank"}.get(x, x.replace("o", "Other ")) for x in sheets], names(p)
        shown = " ".join(f"({i+1})" if w == "-" else w for i, w in enumerate(want)); assert o["called"][-1][2] == shown, o["called"]
        if box: assert o["called"][-1][:2] == box, o["called"]
    return f
lab = lambda name, steps, *check, file="book.pdf", **kw: case(f"labels {name}", steps + [["called"]], called(*check), file=file, **kw)
def eq_(a, b): assert a == b, a
case("labels shown", [["called"], ["goto", 3], ["called"]], lambda o, p: eq_([o["called"][0], o["called"][1][:2]], [["i", "(1 of 8)", " ".join(B)], ["1", "(4 of 8)"]]), file="book.pdf")
GO = lambda t: [["hitit", ".page-number"], ["write", t], ["key", "Enter"], ["key", "Tab"], ["see"]]
for t, i in {"2": 4, "iii": 2, "III": 2, "a-1": 7, "8": 7, "(3)": 2, "no such page": 0}.items(): case(f"labels go to {t}", GO(t), lambda o, p, i=i: must(o["see"][-1]["page"] == i, o["see"][-1]["page"]), file="book.pdf")
case("labels none", [["called"]], lambda o, p: eq_(o["called"][0], ["1", "of 8", "1 2 3 4 5 6 7 8"]))
lab("delete", [["choose", [1, 3]], ["press", "delete-pages"], ["done"]], "i iii 2 3 4 A-1", [1, 3, 5, 6, 7, 8])
lab("insert blank", [["goto", 1], ["press", "insert-blank"], ["done"]], "i ii - iii 1 2 3 4 A-1", [1, 2, "-", 3, 4, 5, 6, 7, 8])
lab("insert file", [["goto", 1], ["press", "insert-pdf"], ["type", str(OUT / "book3.pdf")], ["done"]], "i ii A B C iii 1 2 3 4 A-1", [1, 2, "o1", "o2", "o3", 3, 4, 5, 6, 7, 8])
lab("insert file without numbers", [["goto", 1], ["press", "insert-pdf"], ["type", str(OUT / "other3.pdf")], ["done"]], "i ii 1 2 3 iii 1 2 3 4 A-1", [1, 2, "o1", "o2", "o3", 3, 4, 5, 6, 7, 8])
lab("insert into a file without", [["goto", 7], ["press", "insert-pdf"], ["type", str(OUT / "book3.pdf")], ["done"]], "1 2 3 4 5 6 7 8 A B C", file="sample.pdf")
lab("reverse", [["press", "reverse"], ["dialog", "Reverse pages"], ["ok"], ["done"]], "A-1 4 3 2 1 iii ii i", [8, 7, 6, 5, 4, 3, 2, 1])
x5 = folder("extract") / "labels.pdf"
case("labels extract", [["choose", [1, 4, 7]], ["press", "extract-pages"], ["type", str(x5)], ["sleep", 100]], lambda o, p: eq_(labels(str(x5)), ["ii", "2", "A-1"]), file="book.pdf")
NUM = lambda **f: [["press", "number-pages"], ["dialog", "Number pages"], *[["set", {k: v}] for k, v in f.items()], ["ok"], ["done"]]
N3 = dict(which="some", some="1-3", style="romanSmall")
lab("number", NUM(**N3), "i ii iii 4 5 6 7 8", ALL, ["i", "(1 of 8)"], file="sample.pdf", undo="Number pages")
lab("number twice", NUM(**N3) + NUM(which="some", some="4-", style="digits", prefix="A-", start=5), "i ii iii A-5 A-6 A-7 A-8 A-9", ALL, file="sample.pdf", changes=2)
# After Z the format counts AA, BB, CC (ISO 32000, page labels). pypdf goes on with AB, so what the file itself says is read here.
case("labels number letters", NUM(style="lettersLarge", start=25) + [["called"]], lambda o, p: eq_([str(reader(p).trailer["/Root"]["/PageLabels"]["/Nums"]), o["called"][0][2]], ["[0, {'/S': '/A', '/St': 25}]", "Y Z AA BB CC DD EE FF"]))
lab("number only text", NUM(which="now", style="nothing", prefix="Cover"), "Cover 2 3 4 5 6 7 8", ALL, file="sample.pdf")
lab("number taken away", NUM(), "1 2 3 4 5 6 7 8", ALL, ["1", "of 8"])
case("labels number says what comes", [["press", "number-pages"], ["dialog", "Number pages"], ["set", {"style": "romanLarge"}], ["set", {"start": 4}], ["read"], ["shut"]], lambda o, p: must("called IV, V, …, XI." in o["read"][0] and not o["changed"], o["read"][0]))
for n, f, why in [("no text", {"style": "nothing"}, "in front"), ("no start", {"start": ""}, "begin with"), ("wrong pages", {"which": "some", "some": "9"}, "has 8 pages")]: case(f"labels number {n}", [["press", "number-pages"], ["dialog", "Number pages"], *[["set", {k: v}] for k, v in f.items()], ["ok"]], refused=why)
main()
