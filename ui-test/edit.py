"""Changing words, pictures and drawings on the page: every choice of the Edit tools, on files of different programs."""
from collections import Counter
import html, unicodedata
from common import *
FRESH = sys.argv[1:] == []
OUT.mkdir(parents=True, exist_ok=True)
FILES_ = {
    # file: (page place that opens the paragraph, words that get a new look, area of the paragraph, size of its text)
    "report.pdf": ([200, 112], ("about", "our"), (55, 103, 500, 46), 12),
    "quartz.pdf": ([150, 45], ("your", "order"), (3, 36, 494, 30), 12),
    "form.pdf": ([200, 104], ("entry", "is"), (58, 95.5, 520, 21), 7),
}
LATEX = HERE.parent.parent.parent / "latex.pdf"
if LATEX.exists():      # Not part of the project: a paper made with pdfTeX.
    if FRESH: shutil.copy(LATEX, OUT / "latex.pdf")
    FILES_["latex.pdf"] = ([300, 80], ("tables", "and"), (120, 70, 372, 45), 12)

# ---- What poppler finds in a file

@functools.lru_cache(4096)
def places(path, i=0):
    """Every word with its box, in points from the top left."""
    t = run("pdftotext", "-bbox", "-f", i + 1, "-l", i + 1, path, "-")
    return [(html.unescape(m[5]), *(float(m[k]) for k in (1, 2, 3, 4))) for m in re.finditer(r'<word xMin="([-\d.]+)" yMin="([-\d.]+)" xMax="([-\d.]+)" yMax="([-\d.]+)">(.*?)</word>', t)]
@functools.lru_cache(4096)
def runs(path, i=0):
    """Pieces of text with one look: text, x, y, width, height, font, size, colour, bold, italic."""
    t = run("pdftohtml", "-xml", "-i", "-stdout", "-fontfullname", "-zoom", 4, "-f", i + 1, "-l", i + 1, path)
    fonts = {m[1]: (m[3], int(m[2]) / 3, m[4]) for m in re.finditer(r'<fontspec id="(\d+)" size="(-?\d+)" family="(.*?)" color="(.*?)"/>', t)}
    return [(html.unescape(re.sub("<.*?>", "", m[6])), int(m[2]) / 3, int(m[1]) / 3, int(m[3]) / 3, int(m[4]) / 3, *fonts[m[5]], "<b>" in m[6] or "Bold" in fonts[m[5]][0], "<i>" in m[6] or bool(re.search("Italic|Oblique", fonts[m[5]][0])))
            for m in re.finditer(r'<text top="(-?\d+)" left="(-?\d+)" width="(-?\d+)" height="(-?\d+)" font="(\d+)">(.*?)</text>', t)]
def look(path, word, i=0):
    """The looks of the pieces that hold a word."""
    r = [r for r in runs(path, i) if word in r[0]]; assert r, f"no piece with {word}"; return r
def spaceless(path, i=0): return Counter(c for c in unicodedata.normalize("NFKC", raw(path, i)) if c.isalnum())
def grown(r, d): return (r[0] - d, r[1] - d, r[2] + 2 * d, r[3] + 2 * d)
def within(w, r): x, y = (w[1] + w[3]) / 2, (w[2] + w[4]) / 2; return r[0] <= x <= r[0] + r[2] and r[1] <= y <= r[1] + r[3]
def base(name): return CHECKS[name]["file"]

def others(o, path, area, *more, loose=False, tall=0.0, i=0, text=True):
    """Everything but the paragraph is where it was, to the pixel. Returns the words that are new or in another place."""
    old = base(o["name"]); new = list(places(path, i))
    if text: gone = spaceless(old, i) - spaceless(path, i); assert not gone, f"letters are gone: {dict(gone)}"
    for w in places(old, i):
        if within(w, area) or w[4] - w[2] < 0.5: continue        # Without height: a joined letter that poppler cannot place.
        hit = next((n for n in new if n[0] == w[0] and all(near(a, b, 0.6) for a, b in zip(n[1:], w[1:]))), None)
        if hit: new.remove(hit)
        elif not loose: raise AssertionError(f"“{w[0]}” is not where it was")
    a, b = shots(old, 72)[i], shots(path, 72)[i]
    d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 40 else 0); g = ImageDraw.Draw(d)
    for r in [grown(area, 3), *(grown(m, 3) for m in more), *(grown((w[1], w[2] - tall, w[3] - w[1], w[4] - w[2] + tall), 3 + 0.35 * (w[4] - w[2])) for w in new)]:
        if r[2] > 0 and r[3] > 0: g.rectangle([r[0], r[1], r[0] + r[2], r[1] + r[3]], fill=0)
    n = d.histogram()[255]; assert n <= 3, f"{n} other points of the page changed, in {d.getbbox()}"
    return [w for w in new if w[4] - w[2] >= 0.5]
def rows(ws):
    """Words by line."""
    out = []
    for w in sorted(ws, key=lambda w: (w[4], w[1])):
        if out and abs(out[-1][-1][4] - w[4]) < 2.5: out[-1].append(w)
        else: out.append([w])
    return [sorted(r, key=lambda w: w[1]) for r in out]
def find(ws, *words):
    """The first place where these words follow each other."""
    names = [w[0] for w in ws]
    for k in range(len(ws)):
        if names[k:k + len(words)] == list(words): return ws[k:k + len(words)]
    raise AssertionError(f"no “{' '.join(words)}” in {names[:12]}")
def ruled(path, ws, low, high, i=0):
    """Whether a line goes through these words at a part of their height."""
    k = 3; im = shots(path, 72 * k)[i].convert("L"); x0, x1 = (min(w[1] for w in ws) + 1) * k, (max(w[3] for w in ws) - 1) * k; y0, y1 = ws[0][2], ws[0][4]
    for y in range(int((y0 + (y1 - y0) * low) * k), int((y0 + (y1 - y0) * high) * k) + 1):
        row = [im.getpixel((x, y)) for x in range(int(x0), int(x1))]
        if sum(v < 150 for v in row) > 0.97 * len(row): return True
    return False

# ---- Steps
EDIT = [["press", "edit-all"], ["rest"]]
APPLY = [["hitit", "#props >> Apply"], ["pause", 60]]
def button(label): return ["hitit", f'#props [aria-label^="{label}"]']
def T(name, file, steps, check, mark=None, all_=False, tag="", **more):
    """A change of the open paragraph of a file."""
    at, words, area, big = FILES_[file]
    pre = EDIT + [["edtap", 0, at]] + ([["key", "a", ["Mod"]]] if all_ else [["edmark", *(mark or words)]])
    case(f"{name} [{file[:-4]}]", pre + steps + APPLY, lambda o, p: check(o, p, file, *FILES_[file]), file=file, **more)
def each(name, steps, check, files=None, **more):
    for f in files or FILES_: T(name, f, steps, check, **more)

# ---- The font section
def says(k, flag):
    def f(o, p, file, at, words, area, big):
        others(o, p, area)
        r = [x for w in words for x in look(p, w)]
        assert any(x[k] for x in r) == flag, r
    return f
def two(b): return [button(b), button(b)]
each("bold on", [button("Bold")], says(8, True)); each("italic on", [button("Italic")], says(9, True))
def plain(o, p, file, at, words, area, big):
    others(o, p, area)
    a, b = look(base(o["name"]), words[0])[0], look(p, words[0])[0]
    must(a[8:] == b[8:] and near(a[6], b[6], 0.4) and a[7] == b[7], (a, b))
for b in ("Bold", "Italic", "Underline", "Strike through", "Raised", "Lowered"): each(b.lower() + " on and off", two(b), plain)
def lined(low, high, all_=False):
    def f(o, p, file, at, words, area, big):
        new = others(o, p, area); must(ruled(p, find(places(p), *words), low, high) and not ruled(base(o["name"]), find(places(base(o["name"])), *words), low, high), "no line")
        if all_: must(all(ruled(p, r, low, high) for r in rows(new)), "not every line")
    return f
each("underline words", [button("Underline")], lined(0.7, 1.05)); each("strike words", [button("Strike through")], lined(0.4, 0.75))
each("underline all", [button("Underline")], lined(0.7, 1.05, True), all_=True); each("strike all", [button("Strike through")], lined(0.4, 0.75, True), all_=True)
def script(up):
    def f(o, p, file, at, words, area, big):
        others(o, p, area); a, b = find(places(base(o["name"])), *words)[0], find(places(p), *words)[0]
        must(near((b[4] - b[2]) / (a[4] - a[2]), 0.62, 0.04), "size"); must(b[4] < a[4] - 0.25 * big if up else b[4] > a[4] - 0.12 * big, (a, b))
    return f
each("raised", [button("Raised")], script(True)); each("lowered", [button("Lowered")], script(False))
def sized(want, loose=False, letters=True):
    def f(o, p, file, at, words, area, big):
        others(o, p, area, loose=loose, tall=want if want > big else 0, text=letters)
        s = [r[6] for r in look(p, words[0]) ]
        must(any(near(x, want, max(0.4, want * 0.02)) for x in s), s)
    return f
for f_ in FILES_:
    b_ = FILES_[f_][3]
    T("size smaller", f_, [button("Smaller")], sized(b_ - 1)); T("size larger", f_, [button("Larger")], sized(b_ + 1))
def field(label, v): return ["edfield", label, v]
each("size 1", [field("Size", 1), ["values"]], lambda o, p, *a: (must(o["values"][0]["Size"] == "1"), others(o, p, a[3])))
each("size 8.5", [field("Size", 8.5)], sized(8.5)); each("size 30", [field("Size", 30)], sized(30, True))
def big_(v):
    """The field shows it, and another program finds a letter of that size in the file."""
    return lambda o, p, *a: (must(o["values"][-1]["Size"] == v, o["values"][-1]["Size"]), must(o["changed"] and any(near(r[6], 500, 3) for r in runs(p)), sorted({r[6] for r in runs(p)})))
each("size 500", [field("Size", 500), ["values"]], big_("500"), files=["report.pdf"])
def shows(label, v): return lambda o, p, *a: must(float(o["values"][-1][label]) == v, o["values"][-1][label])
each("size 0 becomes 1", [field("Size", 0), ["values"]], shows("Size", 1)); each("size 9999 becomes 500", [field("Size", 9999), ["values"]], big_("500"), files=["report.pdf"])
def nothing(label, o, area, big): must(not o["changed"], "changed the page")
for lab in ("Size", "Indent", "First line", "Lines", "Before paragraph", "Letters", "Words", "Letter width"):
    each(f"{lab.lower()} abc is put back", [["values"], field(lab, "abc"), ["values"]], lambda o, p, *a, lab=lab: must(not o["changed"] and o["values"][0][lab] == o["values"][1][lab], (o["values"][0][lab], o["values"][1][lab])), files=["report.pdf"])
COLOURS = {"Grey": "#5f6368", "Red": "#b3261e", "Orange": "#d9632a", "Yellow": "#e3a008", "Green": "#2e7d32", "Teal": "#14666b", "Blue": "#1f5fbf", "Purple": "#6a3fb5", "White": "#ffffff"}
def hexes(want):
    def f(o, p, file, at, words, area, big):
        others(o, p, area); c = [r[7] for r in look(p, words[0])]
        must(any(all(near(int(x[k:k + 2], 16), int(want[k:k + 2], 16), 2) for k in (1, 3, 5)) for x in c), c)
    return f
for n, c in COLOURS.items(): each(f"colour {n}", [button(f"Colour: {n}")], hexes(c))
each("colour black after red", [button("Colour: Red"), button("Colour: Black")], hexes("#000000"))
each("colour of the system", [["setit", '#props input[type=color]', "#0a64c8"]], hexes("#0a64c8"))
def fonted(name):
    def f(o, p, file, at, words, area, big):
        others(o, p, area); r = look(p, words[0]); must(any(name.replace(" ", "").lower() in x[5].replace(" ", "").lower() for x in r), [x[5] for x in r])
    return f
for n in ("Arial", "Times New Roman", "Courier New", "Verdana", "Georgia", *([] if os.name == "nt" else ["Helvetica"])): each(f"font {n}", [["font", n]], fonted(n))
each("two looks at once", [button("Bold"), button("Colour: Blue"), field("Size", 16), button("Underline")], lambda o, p, *a: (hexes("#1f5fbf")(o, p, *a), sized(16, True)(o, p, *a), says(8, True)(o, p, *a)))
def every(o, p, *a):
    """Every font of the computer: the words can be read, with that font in the file, or it says why not."""
    bad = []
    d = folder_of("allfonts")
    for k, n, w in o["fonts"]:
        f = d / f"font{k}.pdf"
        if w: bad.append((n, w)); continue
        t = raw(str(f), 0)
        names = run("pdffonts", "-l", 1, f)
        if spaceless(str(OUT / "one.pdf")) - spaceless(str(f)): bad.append((n, "letters gone: " + repr(t[:40])))
        if "no  no" in names.split("\n", 2)[2]: bad.append((n, "not embedded"))
    o["tried"] = len(o["fonts"]); must(not bad and o["fonts"], f"{len(bad)} of {len(o['fonts'])}: {bad[:6]}")
def folder_of(n): return MADE / n
if FRESH:
    w_ = pypdf.PdfWriter(); w_.append(str(SAMPLES / "report.pdf")); w_.write(OUT / "one.pdf"); folder("allfonts")
case("every font of the computer", EDIT + [["allfonts", 0, [100, 74], str(MADE / "allfonts")]], every, file="one.pdf")

# ---- The paragraph section
def mine(o, p, area, **k): return rows(others(o, p, area, loose=k.pop("loose", True), **k))
def edges(ls): return [r[0][1] for r in ls], [r[-1][3] for r in ls]
def aligned(how):
    def f(o, p, file, at, words, area, big):
        ls = mine(o, p, area); l, r = edges(ls)
        if how == "left": ok = max(l) - min(l) < 1.5
        elif how == "right": ok = max(r) - min(r) < 1.5
        elif how == "center": c = [(a + b) / 2 for a, b in zip(l, r)]; ok = max(c) - min(c) < 1.5
        else: ok = max(l) - min(l) < 1.5 and max(r[:-1]) - min(r[:-1]) < 1.5
        must(ok and len(ls) > 1, (l, r))
    return f
for f_ in FILES_:
    if f_ == "form.pdf": continue           # Its first line begins further left than the others.
    for lab, how in (("Left", "left"), ("Centre", "center"), ("Right", "right"), ("Both edges", "both")):
        first = "Right" if how == "left" else "Left"
        T(f"align {how}", f_, [button(first), button(lab)], aligned(how), all_=True)
def listed(mark):
    def f(o, p, file, at, words, area, big):
        ls = mine(o, p, area); must(ls[0][0][0].startswith(mark), ls[0][:3]); must(near(ls[0][1][1] - ls[0][0][1], 18, 3.5), ls[0][:2]); 

        if file == "latex.pdf":         # Its lines have one middle, which stays so for what follows the mark.
            c = [(l[0][1] + l[-1][3]) / 2 for l in [ls[0][1:], *ls[1:]]]; must(len(c) > 1 and max(c) - min(c) < 1.5, c)
        else: must(len(ls) < 2 or near(ls[1][0][1], ls[0][1][1], 14), "second line")
    return f
each("bullets on", [button("Bullets")], listed("•")); each("numbers on", [button("Numbers")], listed("1."))
each("bullets on and off", two("Bullets"), plain); each("numbers on and off", two("Numbers"), plain)
def numbered(o, p, file, at, words, area, big): t = " ".join(raw(p, 0).split()); must("1." in t and "2." in t and "3." in t, t[:200])
each("numbers count", [button("Numbers"), ["key", "End"], ["key", "Enter"], ["write", "second"], ["key", "Enter"], ["write", "third"]], numbered)
# Other signs in front of the entries. They count on in the same way, also when the text is opened again.
ENTRIES = [["key", "End"], ["key", "Enter"], ["write", "second"], ["key", "Enter"], ["write", "third"]]
def signs_(*want): return lambda o, p, file, at, words, area, big: (lambda n: must(all(n[m] >= want.count(m) for m in want), (want, n)))(Counter(w[0] for w in places(p)))
for s_ in ("◦", "▪", "–", "›"): each(f"bullets like {s_}", [button("Bullets"), ["hitit", f"#props >> {s_}"], ["pause", 60]], lambda o, p, file, at, words, area, big, s_=s_: must(mine(o, p, area)[0][0][0].startswith(s_), mine(o, p, area)[0][:3]), files=["report.pdf", "quartz.pdf"])
for s_, *want in (("1)", "1)", "2)", "3)"), ("(1)", "(1)", "(2)", "(3)"), ("a.", "a.", "b.", "c."), ("A.", "A.", "B.", "C."), ("i.", "i.", "ii.", "iii."), ("I.", "I.", "II.", "III.")): each(f"numbers like {s_}{' in capitals' if s_ in ('A.', 'I.') else ''}", [button("Numbers"), ["hitit", f"#props >> {s_}"], ["pause", 60], *ENTRIES], signs_(*want), files=["report.pdf"])
each("numbers begin with 5", [button("Numbers"), field("Begin with", 5), ["key", "ArrowRight"], *ENTRIES, ["values"]], signs_("5.", "6.", "7."), files=["report.pdf"])
LETTERS = [button("Numbers"), ["hitit", "#props >> A."], ["pause", 60]]
each("the sign is kept when the text is opened again", [*LETTERS, *ENTRIES, *APPLY, ["edtap", 0, FILES_["report.pdf"][0]], ["key", "a", ["Mod"]], ["key", "ArrowRight"], ["key", "Enter"], ["write", "fourth"]], signs_("A.", "B.", "C.", "D."), files=["report.pdf"], changes=2)
each("the next list has the last sign", [*LETTERS, *APPLY, ["edtap", 0, [300, 176]], button("Numbers"), ["pause", 60]], signs_("A.", "A."), files=["report.pdf"], changes=2)
# One undo takes back a word, not all that was typed.
def by_word(o, p, *a): t = [x.split()[-3:] for x in o["typed"]]; must(t[0] == ["red", "green", "blue"] and t[1][-2:] == ["red", "green"] and t[2][-1] == "red" and t[3][-2:] == ["red", "green"], t)
each("undo while typing goes word by word", [["key", "a", ["Mod"]], ["key", "ArrowRight"], *[["key", c] for c in " red green blue"], ["typed"], ["key", "z", ["Mod"]], ["typed"], ["key", "z", ["Mod"]], ["typed"], ["key", "z", ["Mod", "Shift"]], ["typed"]], by_word, files=["report.pdf"])
def stays(o, p=None): must(o["panel"][0][0] > 40 and all(near(a[0], o["panel"][0][0], 1) for a in o["panel"]), o["panel"])
case("the panel stays where it was scrolled to while one types", EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["panelwheel", 2000], ["panelat"], ["write", "abc"], ["panelat"], ["key", "ArrowLeft"], ["panelat"], ["key", "Escape"]], stays, file="report.pdf")
case("the panel stays where it was scrolled to when a value changes", EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["panelwheel", 2000], ["panelat"], field("Letter width", 90), ["panelat"]] + APPLY, stays, file="report.pdf")
case("another thing that is chosen begins at the top of the panel", EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["panelwheel", 2000], ["panelat"], ["key", "Escape"], ["key", "Escape"], ["panelat"]], lambda o, p=None: must(o["panel"][0][0] > 40 and o["panel"][1][0] == 0, o["panel"]), file="report.pdf")
case("a button far down in the panel pressed right after the caret moved gets its click", EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["writepress", "x", '#props [title^="The text after the caret"]', "ArrowLeft"], ["pause", 200]], lambda o, p: must("x" in raw(p, 0)), file="report.pdf")
case("a button pressed right after typing gets its click", EDIT + [["edtap", 0, FILES_["report.pdf"][0]], ["key", "a", ["Mod"]], ["key", "ArrowRight"], ["writepress", " Held.", "#props .primary"]], lambda o, p: must("Held." in raw(p, 0), raw(p, 0)[:300]), file="report.pdf")
def left(by):
    def f(o, p, file, at, words, area, big):
        a = min(w[1] for w in places(base(o["name"])) if within(w, area)); b = min(w[1] for r in mine(o, p, area) for w in r); must(near(b - a, by, 1.2), (a, b))
    return f
FLAT = [f for f in FILES_ if f not in ("form.pdf", "latex.pdf")]
each("indent more", [button("Indent more")], left(18), files=FLAT); each("indent more, more, less", [button("Indent more"), button("Indent more"), button("Indent less")], left(18), files=FLAT); each("indent less at the edge", [button("Indent less"), ["values"]], lambda o, p, *a: must(o["values"][0]["Indent"] == "0"), files=FLAT)
each("indent 40", [field("Indent", 40)], left(40), files=FLAT); each("indent 400", [field("Indent", 400)], left(400), files=["report.pdf"])
each("indent -5 becomes 0", [button("Indent more"), field("Indent", -5), ["values"]], shows("Indent", 0), files=FLAT); each("indent 9999 becomes 400", [field("Indent", 9999), ["values"]], shows("Indent", 400), files=FLAT)
def firstline(by):
    def f(o, p, file, at, words, area, big): ls = mine(o, p, area); must(near(ls[0][0][1] - ls[1][0][1], by, 1.5), [r[0] for r in ls[:2]])
    return f
each("first line 30", [field("First line", 30)], firstline(30), files=FLAT); each("first line -200", [field("First line", -200), ["values"]], shows("First line", -200), files=FLAT)
each("first line 9999 becomes 400", [field("First line", 9999), ["values"]], shows("First line", 400), files=FLAT); each("first line -9999 becomes -200", [field("First line", -9999), ["values"]], shows("First line", -200), files=FLAT)

# ---- The spacing section
def leading(k):
    def f(o, p, file, at, words, area, big):
        ys = [r[0][4] for r in mine(o, p, area)]; must(all(near(b - a, k * big, 0.08 * big) for a, b in zip(ys, ys[1:])) and len(ys) > 1, ys)
    return f
for k in (1, 1.5, 2): each(f"lines {k}", [field("Lines", k)], leading(k))
each("lines 0.6", [field("Lines", 0.6), ["values"]], shows("Lines", 0.6)); each("lines 5", [field("Lines", 5), ["values"]], shows("Lines", 5))
each("lines 0 becomes 0.6", [field("Lines", 0), ["values"]], shows("Lines", 0.6), files=FLAT); each("lines 99 becomes 5", [field("Lines", 99), ["values"]], shows("Lines", 5), files=FLAT)
def before(v):
    def f(o, p, file, at, words, area, big):
        ys = [r[0][4] for r in mine(o, p, area)]; steps = [b - a for a, b in zip(ys, ys[1:])]; must(near(max(steps) - min(steps), v, 0.1 * big + 0.5), steps)
    return f
# In front of the marked words: with them marked, Enter would take their place.
SPLIT = [["key", "ArrowLeft"], ["key", "Enter"]]
each("before paragraph 20", SPLIT + [field("Before paragraph", 20)], before(20), files=FLAT)
each("before paragraph 200", SPLIT + [field("Before paragraph", 200), ["values"]], shows("Before paragraph", 200), files=FLAT); each("before paragraph 999 becomes 200", SPLIT + [field("Before paragraph", 999), ["values"]], shows("Before paragraph", 200), files=FLAT)
each("before paragraph -99 becomes -20", SPLIT + [field("Before paragraph", -99), ["values"]], shows("Before paragraph", -20), files=FLAT)
def wider(fn):
    def f(o, p, file, at, words, area, big):
        others(o, p, area, loose=True)
        a, b = (next(r for r in look(x, words[0])) for x in (base(o["name"]), p)); fn(o, p, words, area, big)
    return f
def word_wide(path, w): r = [x for x in places(path) if x[0] == w]; assert r, f"no {w}"; return r[0][3] - r[0][1]
def letters(v):
    def f(o, p, file, at, words, area, big):
        others(o, p, area, loose=True); w = words[0]; a, b = word_wide(base(o["name"]), w), word_wide(p, w); must(near((b - a) / len(w), v, 0.25 * abs(v) + 0.05), (a, b))
    return f
each("letters 0.5", [field("Letters", 0.5)], letters(0.5), files=FLAT); each("letters 1", [field("Letters", 1)], letters(1), files=FLAT)
each("letters 40", [field("Letters", 40), ["values"]], shows("Letters", 40), files=FLAT); each("letters 999 becomes 40", [field("Letters", 999), ["values"]], shows("Letters", 40), files=FLAT)
for f_ in FLAT: T("letters -99 becomes a tenth of the size", f_, [field("Letters", -99), ["values"]], lambda o, p, *a: (shows("Letters", -1.2)(o, p), others(o, p, a[3])))
def gaps(v):
    def f(o, p, file, at, words, area, big):
        others(o, p, area, loose=True); g = lambda path: (lambda x: x[1][1] - x[0][3])(find(places(path), *words)); a, b = g(base(o["name"])), g(p); must(near(b - a, v, 0.6), (a, b))
    return f
each("words 6", [field("Words", 6)], gaps(6), files=FLAT); each("words 60", [field("Words", 60), ["values"]], shows("Words", 60), files=FLAT); each("words 999 becomes 60", [field("Words", 999), ["values"]], shows("Words", 60), files=FLAT)
each("words -99 stay apart", [field("Words", -99)], lambda o, p, file, at, words, area, big: (others(o, p, area, loose=True), find(places(p), *words)), files=FLAT)
def scaled(v):
    def f(o, p, file, at, words, area, big):
        others(o, p, area, loose=True); w = words[0]; a, b = word_wide(base(o["name"]), w), word_wide(p, w); must(near(b / a, v, 0.05 * v + 0.02), (a, b))
    return f
for v in (30, 80, 150, 300): each(f"letter width {v}", [field("Letter width", v), ["pause", 200]], scaled(v / 100))
each("letter width 1 becomes 30", [field("Letter width", 1), ["pause", 200], ["values"]], shows("Letter width", 30), files=FLAT); each("letter width 999 becomes 300", [field("Letter width", 999), ["pause", 200], ["values"]], shows("Letter width", 300), files=FLAT)

# ---- The direction of text
# Programs do not agree on what a bracket in right-to-left text says: what it means or how it looks. Quartz writes the second, as we do,
# browsers the first. Poppler reads the samples of both in different ways, so brackets are compared without their side.
def level(t): return t.replace(")", "(")
def told(p): return level(" ".join("".join(c for c in run("pdftotext", "-l", 1, p, "-") if not "\u200e" <= c <= "\u202e").split()))
def inside(path, area): return [w for w in places(path, 0) if within(w, area) and w[4] - w[2] >= 0.5]
def line(r): return level("".join(w[0] for w in r).replace("fi", "").replace("\ufb01", ""))        # Poppler cannot place this joined letter in one of the samples.
def as_it_was(o, p, area, by=0.6):
    if not o["changed"]: return         # Nothing at all to save.
    others(o, p, area, loose=True); a, b = rows(inside(base(o["name"]), area)), rows(inside(p, area))
    must([line(r) for r in a] == [line(r) for r in b], ([line(r) for r in a], [line(r) for r in b]))
    for k in (0, 1): must(all(near(x, y, by) for x, y in zip(edges(a)[k], edges(b)[k])), (edges(a), edges(b)))
def to_right(o, p, file, at, words, area, big):
    ls = mine(o, p, area); l, r = edges(ls); must(o["values"][0]["Right to left"] == "true" and o["values"][0]["Left to right"] == "false", o["values"])
    old = rows(inside(base(o["name"]), area)); ol, or_ = edges(old); must(len(ls) == len(old), (len(ls), len(old)))
    if file == "latex.pdf": must(all(near(a + b, c + d, 2) for a, b, c, d in zip(l, r, ol, or_)), "its lines are not centred any more")
    # A first line that begins further out on the left does so on the right now.
    else: must(max(r[1:]) - min(r[1:]) < 1.5 and near(r[0] - r[1], ol[1] - ol[0], 1.5), (l, r))
    # Words of a left-to-right language keep their order. Only the signs at the end go to the other side, the last one outermost.
    was = line(old[-1]); end = was[len(was.rstrip(".(")):]; must(end and line(ls[-1]) == end[::-1] + was[:-len(end)], (line(ls[-1]), was))
each("right to left", [button("Right to left"), ["values"]], to_right, all_=True)
each("right to left and back", [button("Right to left"), button("Left to right")], lambda o, p, f, at, w, area, big: as_it_was(o, p, area), all_=True)
each("right to left stays when the text is opened again", [button("Right to left"), *APPLY, ["pause", 200], ["edtap", 0, None], ["values"]], lambda o, p, *a: must(o["values"][0]["Right to left"] == "true", o["values"]), files=["report.pdf", "quartz.pdf"], all_=True)
for c_ in CASES:        # The place of the paragraph of each file.
    if "opened again" in c_["name"]: c_["steps"] = [["edtap", 0, FILES_[Path(c_["file"]).name][0]] if q[0] == "edtap" else q for q in c_["steps"]]
RTL = {     # file: (page place that opens the paragraph, its area)
    "rtl.pdf": ([400, 130], (64, 121, 484, 55)), "rtl-web.pdf": ([400, 124], (64, 114, 484, 36)), "rtl-quartz.pdf": ([400, 140], (64, 130, 484, 36)),
}
for f_, (at_, area_) in RTL.items():
    n_ = f_[:-4]; open_ = EDIT + [["edtap", 0, at_]]; whole = [["key", "a", ["Mod"]]]
    def shown_(o, p, area=area_):
        # pypdf leaves out words of the Quartz sample after a change that poppler and PDFium read, so poppler counts the letters.
        count = lambda f: Counter(c for c in told(f) if c.isalnum()); must(count(p) == count(base(o["name"])), "letters are gone")
        ls = mine(o, p, area, text=False); l, r = edges(ls); must(o["values"][0]["Right to left"] == "true" and o["values"][1]["Left to right"] == "true", o["values"])
        must(max(l) - min(l) < 1.5 and near(min(l), min(edges(rows(inside(base(o["name"]), area)))[0]), 1.5), (l, r)); must("שלום עולם" in told(p) and "1,250" in told(p) and "Quillfold" in told(p), told(p)[:200])
    case(f"left to right in a right-to-left text [{n_}]", open_ + whole + [["values"], button("Left to right"), ["values"]] + APPLY, shown_, file=f_)
    case(f"left to right and back in a right-to-left text [{n_}]", open_ + whole + [button("Left to right"), button("Right to left")] + APPLY, lambda o, p, area=area_: as_it_was(o, p, area, 1.0), file=f_)
    def typed_(o, p, area=area_):
        ls = mine(o, p, area, text=False); must("שלישי (בדיקה( עם מספר 1,250" in told(p) and "ראשון" not in told(p), told(p)[:300]); must(near(max(edges(ls)[1]), 540, 1.5), edges(ls))
    case(f"typing in a right-to-left text [{n_}]", open_ + [["edmark", "ראשון"], ["write", "שלישי"]] + APPLY, typed_, file=f_)

# The last line ends at about 497, so these points are beside its words.
O_ = EDIT + [["edtap", 0, RTL["rtl.pdf"][0]]]
def last_(want, gone=""):          # Poppler puts the space on either side of a sign, so spaces do not count.
    return lambda o, p: (lambda t: must(want.replace(" ", "") in t and (not gone or gone not in t), told(p)[:300]))(told(p).replace(" ", ""))
case("click past the end of a right-to-left line", O_ + [["tap", 0, [480, 167]], ["write", " סוף"]] + APPLY, last_("נשברות. סוף"), file="rtl.pdf")
case("click before the start of a right-to-left line", O_ + [["tap", 0, [540.5, 167]], ["write", "אחרי "]] + APPLY, last_("אחרי נשברות."), file="rtl.pdf")
case("drag over a right-to-left line", O_ + [["drag", 0, [480, 167], [540.5, 167]], ["write", "סיום"]] + APPLY, last_("השורות סיום", "נשברות"), file="rtl.pdf")
case("drag back over a right-to-left line", O_ + [["drag", 0, [540.5, 167], [480, 167]], ["write", "סיום"]] + APPLY, last_("השורות סיום", "נשברות"), file="rtl.pdf")

# ---- Text that runs on over pages
def flow_file(path):
    """Two pages that are nearly full, with a heading and a number each, and a third one."""
    w = pypdf.PdfWriter(); font = lambda n: w._add_object(DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N(n)}))
    a, b = font("/Helvetica"), font("/Times-Roman")
    texts = [[(740, "F1", "Garden notes"), (150, "F1", "Apples stand in the first row, next to the wall that keeps them warm."), (136, "F1", "They need water in May and again when the fruit begins to grow."), (108, "F1", "Pears stand behind them. They like the same soil but more light."), (94, "F1", "Both are cut in winter."), (30, "F1", "1")],
             [(740, "F1", "Garden notes"), (712, "F2", "Beans climb along the fence until late in summer."), (698, "F2", "Peas are sown early and picked before the heat."), (400, "F1", "A picture of the fence was here."), (30, "F1", "2")], [(740, "F1", "The end"), (30, "F1", "3")]]
    for page in texts:
        p = w.add_blank_page(612, 792); s = DecodedStreamObject(); s.set_data("".join(f"BT /{f} 11 Tf {306 if t.isdigit() else 72} {y} Td ({t}) Tj ET\n" for y, f, t in page).encode())
        p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): a, N("/F2"): b})})
    w.write(path)
if FRESH: flow_file(OUT / "flow.pdf")
MORE_ = " " + "The wall was built of old bricks and holds the sun for hours after dark. " * 5
def lines_(p, i): return [" ".join(w[0] for w in r) for r in rows(places(p, i))]
def all_words(p): return Counter(w[0] for i in range(len(reader(p).pages)) for w in places(p, i))
def apart_(p, i):
    """No line lies on another one, and none lies beyond the page."""
    ys = [r[0][4] for r in rows(places(p, i))]; must(all(b - a > 9 for a, b in zip(ys, ys[1:])) and (not ys or ys[-1] < 780), ys)
APPLES, BEANS = [200, 650], [200, 90]
OPEN_A = EDIT + [["edtap", 0, APPLES], ["key", "a", ["Mod"]], ["key", "ArrowRight"]]
GROW = OPEN_A + [["write", MORE_.rstrip()]] + APPLY + [["pause", 200], ["hitit", "#toast >> Go on on a new page"], ["pause", 300]]
def ran_on(o, p):
    a, b = lines_(p, 0), lines_(p, 1); must(len(reader(p).pages) == 4, "no new page"); must(a[0] == "Garden notes" and a[-1] == "1", a)
    must(b[-1].endswith("cut in winter.") and "Pears stand" in " ".join(b), b); [apart_(p, i) for i in (0, 1)]
    must(all_words(p) == all_words(base(o["name"])) + Counter(MORE_.split()), "words are gone or twice"); must(lines_(p, 2)[1].startswith("Beans"), lines_(p, 2))
    must(near(places(p, 1)[0][1], 72, 1) and {round(r[6]) for r in runs(p, 1)} == {11}, runs(p, 1))
case("over pages, what has no room goes on on a new page", GROW, ran_on, file="flow.pdf")
case("over pages, the new page can stay away", OPEN_A + [["write", MORE_.rstrip()]] + APPLY, lambda o, p: must(len(reader(p).pages) == 3), toast="the page is full", file="flow.pdf")
case("over pages, more words push the others on", GROW + [["goto", 0]] + OPEN_A[2:] + [["write", MORE_]] + APPLY, lambda o, p: (must(len(reader(p).pages) == 4), apart_(p, 0), apart_(p, 1), must(all_words(p) == all_words(base(o["name"])) + Counter((MORE_ * 2).split()), "words are gone or twice")), file="flow.pdf", changes=2)
JOIN_ = [["press", "edit-join"], ["rest"], ["tap", 0, APPLES], ["goto", 1], ["tap", 1, BEANS]]
LINKED = JOIN_ + [["hitit", "#props >> Let the text run on"], ["pause", 300]]
case("over pages, linking moves nothing", LINKED, lambda o, p: (same(base(o["name"]), p, "after linking"), must(all_words(p) == all_words(base(o["name"])))), toast="runs on over 2 pages", file="flow.pdf")
JOIN = [["press", "edit-join"], ["rest"]]
LINE_ = " A gate leads out to the road that runs along the river, and it is never locked by day."
TO_A = [["goto", 0], ["press", "edit-all"], ["rest"], ["edtap", 0, APPLES]]
def pushed_on(o, p):
    a, b = lines_(p, 0), lines_(p, 1); must(len(reader(p).pages) == 3); must(a[1].startswith("Apples") and "locked by day." in " ".join(b) and not "locked by day." in " ".join(a), (a, b))
    t = " ".join(b); must(t.index("locked by day.") < t.index("Beans climb") and "Pears stand" in " ".join(a), t); must(all_words(p) == all_words(base(o["name"])) + Counter(LINE_.split()), "words are gone or twice")
    must({r[5].split("+")[-1][:5] for r in runs(p, 1) if "locked" in r[0]} == {"Helve"} and {r[5].split("+")[-1][:5] for r in runs(p, 1) if "Beans" in r[0]} == {"Times"}, runs(p, 1))
JOIN_AB = [["press", "edit-join"], ["rest"], ["tap", 0, APPLES], ["tap", 0, [200, 692]], ["goto", 1], ["tap", 1, BEANS], ["hitit", "#props >> Let the text run on"], ["pause", 300]]
FULL = JOIN_AB + TO_A + [["key", "a", ["Mod"]], ["key", "ArrowRight"], ["write", LINE_]] + APPLY + [["pause", 200]]
case("over pages, typing in one box moves lines on to the next", FULL, pushed_on, file="flow.pdf", changes=2)
def back_again(o, p): must([lines_(p, i) for i in range(3)] == [lines_(base(o["name"]), i) for i in range(3)], [lines_(p, i) for i in range(2)])
# Its end has gone over to page 2 and follows as soon as there is room for it here, so it can be taken away here too.
case("over pages, lines come back when there is room again", FULL + TO_A + [["edmark", "A gate", "along"], ["key", "Backspace"], ["key", "Backspace"]] + APPLY + [["pause", 200]] + TO_A + [["edmark", "the river,", "day."], ["key", "Backspace"], ["key", "Backspace"]] + APPLY + [["pause", 200]], back_again, file="flow.pdf", changes=4)
FIRST_ = "Apples stand in the first row, next to the wall that keeps them warm. They need water in May and again when the fruit begins to grow."
def came_back(o, p):
    a, b = lines_(p, 0), lines_(p, 1); must("Beans climb" in " ".join(a) and "Beans" not in " ".join(b), (a, b)); must({r[5].split("+")[-1][:5] for r in runs(p, 0) if "Beans" in r[0]} == {"Times"}, runs(p, 0)); apart_(p, 0)
    must(all_words(p) == all_words(base(o["name"])) - Counter(FIRST_.split()), "words are gone or twice")
case("over pages, a shorter text takes lines back from the next page", JOIN_AB + TO_A + [["edmark", "Apples", "grow."], ["key", "Backspace"], ["key", "Delete"]] + APPLY, came_back, file="flow.pdf", changes=2)
case("over pages, a box without words takes them in again", JOIN_AB + TO_A + [["edmark", "Apples", "grow."], ["key", "Backspace"], ["key", "Delete"]] + APPLY + TO_A + [["key", "a", ["Mod"]], ["key", "ArrowRight"], ["write", MORE_.rstrip()]] + APPLY, lambda o, p: (must("dark." in " ".join(lines_(p, 1)) and "Beans" in " ".join(lines_(p, 0)), (lines_(p, 0), lines_(p, 1))), apart_(p, 0), apart_(p, 1), must(all_words(p) == all_words(base(o["name"])) - Counter(FIRST_.split()) + Counter(MORE_.split()), "words are gone or twice")), file="flow.pdf", changes=3)
case("over pages, boxes that stand for themselves again", JOIN_AB + [["goto", 0], ["tap", 0, APPLES], ["hitit", "#props >> Stop running on"], ["pause", 300]] + TO_A + [["key", "a", ["Mod"]], ["key", "ArrowRight"], ["write", LINE_]] + APPLY, lambda o, p: must(lines_(p, 1) == lines_(base(o["name"]), 1) and "by day." in " ".join(lines_(p, 0)), lines_(p, 1)), file="flow.pdf", changes=3)
case("over pages, buttons are off until there is something to do", JOIN + [["off"], ["tap", 0, APPLES], ["off"], ["goto", 1], ["tap", 1, BEANS], ["off"]], lambda o, p: must(["Let the text run on" in x for x in o["off"]] == [True, True, False] and all("Stop running on" in x for x in o["off"]) and "Link as one box" in o["off"][2], o["off"]), file="flow.pdf")

if __name__ == "__main__": main()
