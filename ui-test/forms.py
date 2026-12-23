"""Designing forms, finding fields, tab order, calculations, form data, and accessibility."""
from common import *
FRESH = sys.argv[1:] == []

# ---- Documents

def plain(w, parts, box=(0, 0, 595, 842), **more):
    """A page of texts [x, y from the top, size, words] and drawing commands."""
    p = w.add_blank_page(box[2] - box[0], box[3] - box[1])
    font = DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica")})
    body = "\n".join(a if isinstance(a, str) else f"BT /F1 {a[2]} Tf {a[0]} {box[3] - a[1]} Td ({a[3]}) Tj ET" for a in parts)
    s = DecodedStreamObject(); s.set_data(body.encode("latin-1"))
    p[N("/Contents")] = w._add_object(s)
    p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): w._add_object(font)}), **more})
    return p
def write(w, name): w.write(OUT / name); return name
def rule(x, y, w): return f"0.8 w {x} {842 - y} m {x + w} {842 - y} l S"
def square(x, y, w, h): return f"0.8 w {x} {842 - y - h} {w} {h} re S"
if FRESH:
    OUT.mkdir(exist_ok=True)
    w = pypdf.PdfWriter()
    for k in range(3): plain(w, [[400, 800, 12, f"Paper {k + 1}"]])
    p = plain(w, [[400, 800, 12, "Turned paper"]])
    p[N("/CropBox")] = ArrayObject([FloatObject(v) for v in (20, 30, 575, 812)]); p[N("/Rotate")] = NumberObject(90)
    write(w, "paper.pdf")
    w = pypdf.PdfWriter()
    for k in range(2):
        plain(w, [[72, 80, 20, "Membership"], [72, 130, 11, "First name:"], rule(160, 133, 200), [72, 160, 11, "Date of birth:"], rule(160, 163, 120), [72, 190, 11, "E-mail: ______________________________"],
                  square(72, 220, 11, 11), [90, 230, 11, "Adult"], square(180, 220, 11, 11), [198, 230, 11, "Student"], [72, 270, 11, "Comments"], square(72, 280, 400, 80), [72, 420, 11, "Signature:"], rule(160, 423, 200),
                  "0.8 g", [72, 500, 11, "This line is far too pale."], "0 g", [72, 800, 9, f"Page {k + 1}"]])
    write(w, "flat.pdf")
    # A document from another program, with its structure taken out.
    w = pypdf.PdfWriter(clone_from=SAMPLES / "pictures.pdf")
    for k in ("/StructTreeRoot", "/MarkInfo", "/Lang"): w._root_object.pop(N(k), None)
    w.metadata = {}
    write(w, "untagged.pdf")
    Image.new("RGB", (80, 40), (0, 0, 220)).save(OUT / "blue.png")
    (OUT / "rows.csv").write_text("name;agree;size;amount\nAnn;yes;S;1\nBen;no;M;2,5\n")
    (OUT / "misfit.csv").write_text("name,unknown,colour,size,when,amount\nBob,x,Purple,XL,soon,many\n")
    (OUT / "none.csv").write_text("other\nx\n")
    (OUT / "broken.json").write_text('{"a":'); (OUT / "broken.xfdf").write_text("<xfdf"); (OUT / "broken.fdf").write_text("nothing"); (OUT / "empty.csv").write_text("")
PAPER, FLAT = "paper.pdf", "flat.pdf"

# ---- Looking at fields without our own engine

def up(a, key):
    """A setting of a field, also from the groups above."""
    while a is not None:
        if key in a: return a[key].get_object()
        a = a.get("/Parent"); a = a and a.get_object()
def title(a):
    names = []
    while a is not None:
        if "/T" in a: names.insert(0, str(a["/T"]))
        a = a.get("/Parent"); a = a and a.get_object()
    return ".".join(names)
def fields(path):
    """All widgets as (page, name, widget), without the hidden ones that calculations use."""
    return [(i, title(a), a) for i, p in enumerate(reader(path).pages) for a in (x.get_object() for x in p.get("/Annots", [])) if a.get("/Subtype") == "/Widget" and not int(a.get("/F", 0)) & 2]
def field(path, name, n=0):
    v = [a for _, t, a in fields(path) if t == name]
    assert len(v) > n, f"no field {name} in {[t for _, t, _ in fields(path)]}"
    return v[n]
def names(path, page=None): return [t for i, t, _ in fields(path) if page in (None, i)]
def value(path, name, n=0):
    v = up(field(path, name, n), "/V")
    return [str(x) for x in v] if isinstance(v, list) else None if v is None else str(v)
def flag(path, name, bit): return bool(int(up(field(path, name), "/Ff") or 0) & 1 << bit)
def place(path, name, n=0):
    """Left, top, width and height as they are seen on a page that is not turned."""
    l, b, r, t = (float(v) for v in field(path, name, n)["/Rect"])
    return [round(v, 1) for v in (l, 842 - t, r - l, t - b)]
def script(path, name, key): return str(field(path, name)["/AA"][key]["/JS"])
def ink(path, box, near_to, page=0, by=60):
    """How many points in a box (from the top left, in points) have about this colour."""
    a = shots(path, 144)[page].crop([int(v * 2) for v in (box[0], box[1], box[0] + box[2], box[1] + box[3])])
    return sum(all(abs(x - y) <= by for x, y in zip(p, near_to)) for p in a.get_flattened_data())
def words(path): return run("pdftotext", path, "-")
def eq(a, b): assert a == b, f"{a!r}, not {b!r}"
def said(text): return lambda o, p: must(text in o["toast"], o["toast"])

# ---- Making fields

NAMES = dict(text="Text", check="Box", radio="Group", combo="Choice", list="List", date="Date", signature="Signature", button="Button", picture="Picture", barcode="Barcode")
def draw(kind, x=100, y=100, w=150, h=24, page=0):
    if kind in ("check", "radio"): w = h = 18
    return [["press", f"field-{kind}"], ["drag", page, [x, y], [x + w, y + h], ["Alt"]]]
def made(kind, label, sets, check, **more):
    """One new field, with these settings given one after the other in the panel."""
    case(f"{kind} {label}", draw(kind) + [["setting", k, v] for k, v in sets], lambda o, p: check(p), file=PAPER, changes=99, **more)
BOX, SMALL = (100, 100, 150, 24), (100, 100, 18, 18)
def is_(what, want): return lambda p: eq(what(p), want)
def on(name, bit, want=True): return lambda p: eq(flag(p, name, bit), want)
def look(name, key): return lambda p: field(p, name)[key]

TYPES = dict(text="/Tx", check="/Btn", radio="/Btn", combo="/Ch", list="/Ch", date="/Tx", signature="/Sig", button="/Btn", picture="/Btn", barcode="/Tx")
for kind, name in NAMES.items():
    def drawn(p, kind=kind, name=name):
        a = field(p, name); eq(str(up(a, "/FT")), TYPES[kind]); must("/AP" in a, "no appearance")
        eq(place(p, name)[:2], [100, 100]); must(ink(p, SMALL if kind in ("check", "radio") else BOX, (140, 140, 140), by=70) > 20, "no frame")
        must(reader(p).trailer["/Root"]["/AcroForm"]["/Fields"], "not in the form")
    made(kind, "drawn", [], drawn)
    made(kind, "tooltip", [("tip", "Tell us – ষ")], is_(lambda p, n=name: str(up(field(p, n), "/TU")), "Tell us – ষ"))
    made(kind, "tooltip taken out", [("tip", "x"), ("tip", "")], lambda p, n=name: must(not up(field(p, n), "/TU"), "still there"))
    if kind != "barcode":
        made(kind, "read-only", [("readonly", True)], on(name, 0))
        made(kind, "read-only off", [("readonly", True), ("readonly", False)], on(name, 0, False))
    if kind not in ("button", "picture", "barcode"):
        made(kind, "required", [("required", True)], on(name, 1))
        made(kind, "required off", [("required", True), ("required", False)], on(name, 1, False))
    made(kind, "background", [("fill-on", True), ("fill", "#ffff00")], lambda p, n=name: must(ink(p, place(p, n), (255, 255, 0)) > 300, "no colour"))
    made(kind, "background off", [("fill-on", True), ("fill-on", False)], lambda p, n=name: must("/BG" not in field(p, n)["/MK"], "still there"))
    made(kind, "frame colour", [("border", "#ff0000")], lambda p, n=name: must(ink(p, place(p, n), (255, 0, 0)) > 20, "no colour"))
    made(kind, "frame off", [("border-on", False)], lambda p, n=name: must(ink(p, (102, 100, 10, 1), (140, 140, 140)) < 5 and "/BC" not in field(p, n).get("/MK", {}), "still there"))
    for v in (0, 1, 12): made(kind, f"frame width {v}", [("width", 5), ("width", v)], lambda p, n=name, v=v: eq(float(field(p, n)["/BS"]["/W"]), v))
    made(kind, "frame width 13", [("width", 13)], is_(lambda p, n=name: float(field(p, n)["/BS"]["/W"]), 1), toast="from 0 to 12")
    made(kind, "frame width -1", [("width", -1)], is_(lambda p, n=name: float(field(p, n)["/BS"]["/W"]), 1), toast="from 0 to 12")
    for v, sign in dict(dashed="/D", raised="/B", sunken="/I", underline="/U").items(): made(kind, f"frame {v}", [("line", v)], is_(lambda p, n=name: str(field(p, n)["/BS"]["/S"]), sign))
    made(kind, "frame plain again", [("line", "dashed"), ("line", "solid")], is_(lambda p, n=name: str(field(p, n)["/BS"]["/S"]), "/S"))
    for v, bits in dict(hidden=6, screen=0, print=36, visible=4).items():
        def seen(p, name=name, bits=bits):
            a = [x.get_object() for x in reader(p).pages[0]["/Annots"] if title(x.get_object()) == name][0]; eq(int(a.get("/F", 0)) & 38, bits)
        made(kind, f"seen {v}", [("seen", "screen" if v != "screen" else "hidden"), ("seen", v)], seen)
    for v in (90, 180, 270): made(kind, f"turned {v}", [("turn", str(v))], is_(lambda p, n=name: int(field(p, n)["/MK"]["/R"]), v))
    if kind != "radio": case(f"{kind} locked", draw(kind) + [["setting", "locked", True], ["pullfield", name, None, [50, 30], ["Alt"]]], lambda o, p, n=name: (eq(int(field(p, n)["/F"]) & 128, 128), eq(place(p, n)[:2], [100, 100])), file=PAPER, changes=99, toast="locked")
WRITTEN = dict(text=("Text", "value", "Words"), date=("Date", "value", "2026-03-09"), combo=("Choice", "value", "First choice"), list=("List", "value", "First choice"), button=("Button", "caption", "Words"))
for kind, (name, id, v) in WRITTEN.items():
    for f, short in (("Helvetica", "Helv"), ("Times", "TiRo"), ("Courier", "Cour")):
        def font(p, name=name, f=f):
            da = str(up(field(p, name), "/DA")).split()[0]
            eq(str(reader(p).trailer["/Root"]["/AcroForm"]["/DR"]["/Font"][da]["/BaseFont"]).strip("/").split("-")[0], f)
        made(kind, f"font {f}", [("font", "Courier"), ("font", f), (id, v)], font)
    for n in ("", 0.5, 300): made(kind, f"size {n or 'fits by itself'}", [("size", 9), ("size", n), (id, v)], lambda p, name=name, n=n: eq(float(str(up(field(p, name), "/DA")).split()[1]), n or 0))
    for n in (301, -4): made(kind, f"size {n}", [("size", n)], lambda p, name=name: eq(float(str(up(field(p, name), "/DA")).split()[1]), 11), toast="from 0 to 300")
    made(kind, "text colour", [(id, v), ("size", 14), ("color", "#ff0000")], lambda p: must(ink(p, BOX, (255, 0, 0)) > 20, "no colour"))
for kind in ("check", "radio"):
    n = NAMES[kind]
    made(kind, "sign colour", [("value", True), ("color", "#ff0000")], lambda p: must(ink(p, SMALL, (255, 0, 0)) > 30, "no colour"))
    for m, sign in dict(check="4", cross="8", circle="l", square="n", diamond="u", star="H").items():
        def mark(p, n=n, sign=sign):
            eq(str(field(p, n)["/MK"]["/CA"]), sign); must(ink(p, (103, 103, 12, 12), (0, 0, 0)) > 20, "no sign")
        made(kind, f"sign {m}", [("mark", "cross"), ("mark", m), ("value", True)], mark)
    for e in ("Agreed to all", "Ja ü"): made(kind, f"stands for {e}", [("export", e), ("value", True)], lambda p, n=n, e=e: eq(value(p, n).strip("/"), e))
    made(kind, "stands for Off", [("export", "Off")], lambda p: None, toast="Off")
    made(kind, "stands for nothing", [("export", "")], lambda p, n=n: must("/Yes" in str(field(p, n)["/AP"]["/N"]) or len(field(p, n)["/AP"]["/N"]) == 2, "no state"), toast=".")
    made(kind, "off at the start", [("value", True), ("value", False)], lambda p, n=n: eq(str(field(p, n)["/AS"]), "/Off"))

# ---- Text
for v in ("Start", "Größe", "বাংলা ভাষা"): made("text", f"start value {v}", [("value", v)], lambda p, v=v: (eq(value(p, "Text"), v), eq(str(up(field(p, "Text"), "/DV")), v), must(ink(p, (102, 102, 146, 20), (0, 0, 0)) > 20, "not drawn")))
made("text", "start value emptied", [("value", "x"), ("value", "")], lambda p: must(not value(p, "Text"), "still there"))
made("text", "several lines", [("multiline", True), ("value", "One\nTwo")], lambda p: (eq(flag(p, "Text", 12), True), eq(value(p, "Text").split(), ["One", "Two"])))
made("text", "several lines off", [("multiline", True), ("multiline", False)], on("Text", 12, False))
for n in (1, 32000): made("text", f"most characters {n}", [("max_len", n)], is_(lambda p: int(up(field(p, "Text"), "/MaxLen")), n))
for n in (0, -5, 32001, 1.5): made("text", f"most characters {n}", [("max_len", n)], lambda p: must(up(field(p, "Text"), "/MaxLen") is None, "taken"), toast="from 1 to 32000")
made("text", "most characters taken out", [("max_len", 5), ("max_len", "")], lambda p: must(up(field(p, "Text"), "/MaxLen") is None, "still there"))
made("text", "most characters under the value", [("value", "Longer"), ("max_len", 3)], lambda p: must(up(field(p, "Text"), "/MaxLen") is None, "taken"), toast="more than 3 characters")
made("text", "comb", [("max_len", 8), ("comb", True), ("value", "12345")], lambda p: (eq(flag(p, "Text", 24), True), must(ink(p, (100, 104, 150, 16), (140, 140, 140), by=70) > 60, "no lines between")))
made("text", "comb off", [("max_len", 8), ("comb", True), ("comb", False)], on("Text", 24, False))
made("text", "comb without a limit", [("comb", True)], on("Text", 24, False), toast=".")
made("text", "comb with several lines", [("max_len", 8), ("comb", True), ("multiline", True)], lambda p: must(not (flag(p, "Text", 24) and flag(p, "Text", 12)), "both"), toast=".")
made("text", "password", [("value", "secret"), ("password", True)], lambda p: (eq(flag(p, "Text", 13), True), must(not value(p, "Text") and up(field(p, "Text"), "/DV") is None, "the value is in the file")))
made("text", "password off", [("password", True), ("password", False)], on("Text", 13, False))
for a, say in enumerate(("left", "centre", "right")):
    def side(p, a=a):
        eq(int(up(field(p, "Text"), "/Q") or 0), a)
        eq([ink(p, (x, 103, 45, 18), (0, 0, 0)) > 10 for x in (102, 152, 203)], [a == 0, a == 1, a == 2])
    made("text", f"position {say}", [("value", "Word"), ("align", "1"), ("align", str(a))], side)

# ---- Formats
def shows(v, js=None):
    def f(p):
        must(v in words(p), f"shows {words(p)!r}")
        if js: eq(script(p, "Text", "/F"), js)
    return f
NUM = ("format", "number")
for s, (typed, v) in {"0": ("1234567.891", "1,234,567.89"), "1": ("1234567.891", "1234567.89"), "2": ("1234567,891", "1.234.567,89"), "3": ("1234567,891", "1234567,89")}.items():
    made("text", f"number written {v}", [NUM, ("style", "1"), ("style", s), ("value", typed)], lambda p, s=s, v=v: (shows(v, f'AFNumber_Format(2, {s}, 0, 0, "", true);')(p), eq(value(p, "Text"), "1234567.891")))
for n, v in ((0, "3"), (10, "2.5000000000")): made("text", f"decimals {n}", [NUM, ("decimals", 1), ("decimals", n), ("value", "2.5")], shows(v))
for n in (11, -1, 1.5): made("text", f"decimals {n}", [NUM, ("decimals", n)], lambda p: must(script(p, "Text", "/F").startswith("AFNumber_Format(2,"), script(p, "Text", "/F")), toast="from 0 to 10")
made("text", "currency in front", [NUM, ("symbol", "$"), ("before", "false"), ("before", "true"), ("value", "5")], shows("$5.00"))
made("text", "unit behind", [NUM, ("symbol", " kg"), ("before", "false"), ("value", "5")], shows("5.00 kg", 'AFNumber_Format(2, 0, 0, 0, " kg", false);'))
made("text", "unit taken out", [NUM, ("symbol", "$"), ("symbol", ""), ("value", "5")], shows("5.00", 'AFNumber_Format(2, 0, 0, 0, "", true);'))
made("text", "number below zero", [NUM, ("value", "-5")], shows("-5.00"))
made("text", "number that is none", [NUM, ("value", "abc")], lambda p: must(not value(p, "Text"), "taken"), toast="takes a number")
made("text", "format off again", [NUM, ("format", "none"), ("value", "x")], lambda p: must("/AA" not in field(p, "Text") and value(p, "Text") == "x", "still there"))
for f, v in {"dd/mm/yyyy": "09/03/2026", "mm/dd/yyyy": "03/09/2026", "dd.mm.yyyy": "09.03.2026", "yyyy-mm-dd": "2026-03-09", "d mmmm yyyy": "9 March 2026", "mmmm d, yyyy": "March 9, 2026", "dd/mm/yy": "09/03/26", "mm/dd/yy": "03/09/26"}.items():
    made("text", f"date {f.replace('/', ' ')}", [("format", "date"), ("pattern", "yyyy-mm-dd"), ("pattern", f), ("value", "2026-03-09")], shows(v, f'AFDate_FormatEx("{f}");'))
made("text", "date that is none", [("format", "date"), ("value", "31/02/2026")], lambda p: must(not value(p, "Text"), "taken"), toast="takes a date")

def typed_(kind, key=None): return lambda p: must(script(p, "Text", key or "/K") == kind, script(p, "Text", key or "/K"))
for v, want in {"50%": "0.5", "0.125": "0.125"}.items(): made("text", f"percentage {v.replace('%', ' in hundred')}", [("format", "percent"), ("decimals", 1), ("value", v)], lambda p, want=want: (eq(value(p, "Text"), want), shows({"0.5": "50.0%", "0.125": "12.5%"}[want], "AFPercent_Format(1, 0);")(p)))
for f, js, v in (("HH:MM", "AFTime_Format(0);", "14:05"), ("h:MM tt", "AFTime_Format(1);", "2:05 pm"), ("HH:MM:ss", "AFTime_Format(2);", "14:05:00")): made("text", f"time {f.replace(':', ' ')}", [("format", "time"), ("pattern", f), ("value", "14:05")], shows(v, js))
made("text", "time that is none", [("format", "time"), ("value", "25:00")], lambda p: must(not value(p, "Text"), "taken"), toast="takes a time")
for i, (w, v, want) in enumerate((("zip", "12345", "12345"), ("zip4", "123456789", "12345-6789"), ("phone", "2025550123", "(202) 555-0123"), ("ssn", "000000000", "000-00-0000"))): made("text", f"US number {w}", [("format", "special"), ("what", "zip4" if w == "zip" else "zip"), ("what", w), ("value", v)], shows(want, f"AFSpecial_Format({i});"))
made("text", "own pattern", [("format", "mask"), ("mask", "AA-99"), ("value", "xy-12")], lambda p: (eq(value(p, "Text"), "xy-12"), eq(script(p, "Text", "/K"), 'AFSpecial_KeystrokeEx("AA-99");')))
made("text", "own pattern that does not fit", [("format", "mask"), ("mask", "AA-99"), ("value", "12-xy")], lambda p: must(not value(p, "Text"), "taken"), toast="AA-99")
made("text", "own date pattern", [("format", "date"), ("pattern-own", "d.m.yyyy"), ("value", "2026-03-09")], shows("9.3.2026", 'AFDate_FormatEx("d.m.yyyy");'))
made("text", "below zero in brackets", [NUM, ("below", "2"), ("value", "-5")], shows("(5.00)", 'AFNumber_Format(2, 0, 2, 0, "", true);'))
made("text", "below zero in red", [NUM, ("below", "1"), ("size", 14), ("value", "-5")], lambda p: (shows("5.00")(p), must(ink(p, BOX, (255, 0, 0)) > 15, "not red")))
RANGE = [NUM, ("least", 1), ("most", 10)]
made("text", "allowed range", RANGE + [("value", "7")], lambda p: (eq(value(p, "Text"), "7"), eq(script(p, "Text", "/V"), "AFRange_Validate(true, 1, true, 10);")))
made("text", "outside of the range", RANGE + [("value", "11")], lambda p: must(not value(p, "Text"), "taken"), toast="from 1 to 10")
made("text", "range off again", RANGE + [("least", ""), ("most", ""), ("value", "11")], lambda p: (eq(value(p, "Text"), "11"), must("/V" not in field(p, "Text")["/AA"], "still there")))

# ---- Choices
def options(p, n): return [str(x) if not isinstance(x, list) else [str(y) for y in x] for x in up(field(p, n), "/Opt")]
for kind in ("combo", "list"):
    n = NAMES[kind]
    made(kind, "choices", [("options", "One\nTwo\n\n 3 | Three "), ("value", "Three")], lambda p, n=n: (eq(options(p, n), ["One", "Two", ["3", "Three"]]), eq(value(p, n), "3"), must("Three" in words(p), "not shown")))
    made(kind, "a choice twice", [("options", "a\na")], lambda p, n=n: must("a" not in options(p, n), "taken"), toast=".")
    made(kind, "no choices", [("options", " \n")], lambda p, n=n: must(len(options(p, n)) > 1, "taken"), toast=".")
    made(kind, "nothing chosen", [("value", "First choice"), ("value", "")], lambda p, n=n: must(not value(p, n), "still there"))
    made(kind, "chosen one is gone", [("value", "First choice"), ("options", "x\ny")], lambda p, n=n: must(not value(p, n), value(p, n)))
made("combo", "other text", [("custom", True)], on("Choice", 18))
made("combo", "other text off", [("custom", True), ("custom", False)], on("Choice", 18, False))
made("list", "several", [("several", True)], on("List", 21))
made("list", "several off", [("several", True), ("several", False)], on("List", 21, False))
made("list", "a choice far down", [("options", "\n".join(f"Choice {i}" for i in range(1, 41))), ("value", "Choice 33")], lambda p: must("Choice 33" in words(p) and int(field(p, "List")["/TI"]) > 25, words(p)))

# ---- Buttons and pictures
for v in ("Empty it", "Löschen – মুছুন", ""): made("button", f"words {v or 'none'}", [("caption", v)], lambda p, v=v: eq(str(field(p, "Button")["/MK"].get("/CA", "")), v))
made("button", "does nothing", [("action", "none")], lambda p: must("/A" not in field(p, "Button"), "still there"))
made("button", "resets", [("action", "none"), ("action", "reset")], is_(lambda p: str(field(p, "Button")["/A"]["/S"]), "/ResetForm"))
for u in ("https://example.org/a?b=1", "http://example.org", "mailto:someone@example.org"): made("button", f"opens {re.sub('[:/?]+', ' ', u)}", [("action", "web"), ("url", u)], lambda p, u=u: eq((str(field(p, "Button")["/A"]["/S"]), str(field(p, "Button")["/A"]["/URI"])), ("/URI", u)))
for u in ("javascript:alert(1)", "file:///etc/hosts"): made("button", f"opens {u.split(':')[0]}", [("action", "web"), ("url", u)], lambda p: eq(str(field(p, "Button")["/A"]["/URI"]), "https://example.com"), toast=".")
made("button", "opens a page", [("action", "go"), ("act-to", "number"), ("act-page", 3)], lambda p: (eq(str(field(p, "Button")["/A"]["/S"]), "/GoTo"), eq(field(p, "Button")["/A"]["/D"][0].idnum, reader(p).pages[2].indirect_reference.idnum)))
made("button", "opens the next page", [("action", "go")], lambda p: eq((str(field(p, "Button")["/A"]["/S"]), str(field(p, "Button")["/A"]["/N"])), ("/Named", "/NextPage")))
made("button", "prints", [("action", "print")], lambda p: eq((str(field(p, "Button")["/A"]["/S"]), str(field(p, "Button")["/A"]["/N"])), ("/Named", "/Print")))
for f, bits in dict(fdf=0, xfdf=32, html=4, pdf=256).items(): made("button", f"sends {f}", [("action", "submit"), ("url", "https://example.com/in"), ("act-format", f)], lambda p, bits=bits: (eq(str(field(p, "Button")["/A"]["/S"]), "/SubmitForm"), eq(str(field(p, "Button")["/A"]["/F"]["/F"]), "https://example.com/in"), eq(int(field(p, "Button")["/A"].get("/Flags", 0)) & 292, bits)))
PIC = draw("picture", h=60)
def blue(p, box=(100, 100, 150, 60)): return ink(p, box, (0, 0, 220))
case("picture chosen", PIC + [["hitit", ".inspector >> Choose picture…"], ["type", str(OUT / "blue.png")]], lambda o, p: must(blue(p) > 5000, blue(p)), file=PAPER, changes=9)
case("picture taken out", PIC + [["hitit", ".inspector >> Choose picture…"], ["type", str(OUT / "blue.png")], ["rest"], ["hitit", ".inspector >> Take out"]], lambda o, p: eq(blue(p), 0), file=PAPER, changes=9)
case("picture that is none", PIC + [["hitit", ".inspector >> Choose picture…"], ["type", str(OUT / PAPER)]], lambda o, p: eq(blue(p), 0), file=PAPER, changes=9, toast="could not be read")

# ---- Calculations
def new(kind, name, x, y, w=120, h=20, page=0, **more): return dict(page=page, kind=kind, name=name, rect=dict(x=x, y=y, w=w, h=h), border=[120, 120, 120], size=10, **more)
NUMBER = dict(kind="number", decimals=2, style=0, symbol="", before=True)
def add(*f): return ["run", "add_fields", dict(fields=list(f))]
ABC = [add(*(new("text", n, 50, 300 + 30 * i, value=v, format=NUMBER) for i, (n, v) in enumerate((("A", "10"), ("B", "4"), ("C", "2.5")))))]
def sum_(label, sets, want, js=None, **more):
    def f(o, p):
        eq(value(p, "Text"), want)
        if js: eq(script(p, "Text", "/C"), js)
    case(f"calculate {label}", draw("text") + [["setting", k, v] for k, v in sets], f, file=PAPER, before=ABC, changes=20, **more)
def picks(*n): return [(f"calc {x}", True) for x in n]
def simple(op, *n): return f'AFSimple_Calculate("{op}", new Array({", ".join(chr(34) + x + chr(34) for x in n)}));'
sum_("sum", [("calc", "sum"), *picks("A", "B", "C")], "16.5", simple("SUM", "A", "B", "C"))
sum_("product", [("calc", "product"), *picks("A", "B")], "40", simple("PRD", "A", "B"))
sum_("average", [("calc", "average"), *picks("A", "B")], "7", simple("AVG", "A", "B"))
sum_("smallest", [("calc", "min"), *picks("A", "B", "C")], "2.5", simple("MIN", "A", "B", "C"))
sum_("largest", [("calc", "max"), *picks("A", "B")], "10", simple("MAX", "A", "B"))
sum_("difference", [("calc", "difference"), ("calc-first", "A"), *picks("B", "C")], "3.5")
sum_("without one again", [("calc", "sum"), *picks("A", "B"), ("calc B", False)], "10", simple("SUM", "A"))
sum_("nothing again", [("calc", "sum"), *picks("A"), ("calc", "none")], "10")
sum_("formula", [("calc", "formula"), ("formula", "round((A + B) * C / 3, 1)")], "11.7")
sum_("formula that is wrong", [("calc", "formula"), ("formula", "A + * B")], None, toast=".")
sum_("formula with an unknown field", [("calc", "formula"), ("formula", "A + Nobody")], None, toast="Nobody")
def refill(o, p): eq([value(p, n) for n in ("sum", "minus", "twice")], ["1012.5", "987.5", "2025"]); must("1,012.50" in words(p), words(p))
SUMS = ABC + [add(new("text", "sum", 250, 300, format=NUMBER, calc=dict(op="sum", of=["A", "B", "C"])), new("text", "minus", 250, 330, calc=dict(op="difference", of=["A", "B", "C"]))), add(new("text", "twice", 250, 360, calc=dict(op="sum", of=["sum", "sum"])))]
case("calculate while filling", [["fill", "A", "1,000"], ["fill", "B", "10"]], refill, file=PAPER, before=SUMS, changes=9)
case("calculate in a circle", [["press", "form-fields"], ["pickfield", "sum"], ["setting", "calc twice", True]], lambda o, p: must(not o["changed"], "taken"), file=PAPER, before=SUMS, toast=".")
case("calculate typed over", [["fill", "sum", "1"]], lambda o, p: eq(value(p, "sum") if o["changed"] else "16.5", "16.5"), file=PAPER, before=SUMS)

# ---- Barcodes. What they say is read by another decoder in the tests of the engine.
def holds(p, name="Barcode"): b = field(p, name)["/QuillfoldBarcode"]; return b
for code, text in dict(qr="Größe – ষ", pdf417="Any text", datamatrix="Any text", code128="ABC-123", code39="ABC 123", ean13="400638133393").items():
    def bars(p, code=code):
        eq(str(holds(p)["/Code"]).strip("/").lower(), code); eq("/PMD" in field(p, "Barcode"), code in ("qr", "pdf417", "datamatrix")); must(ink(p, (100, 100, 200, 120), (0, 0, 0)) > 400, "no bars")
    case(f"barcode {code}", draw("barcode", w=200, h=120) + [["setting", "bar-text", "123456789012"], ["setting", "bar-code", code], ["setting", "bar-text", text]], lambda o, p, bars=bars: bars(p), file=PAPER, changes=9)
case("barcode that cannot hold it", draw("barcode", w=200, h=120) + [["setting", "bar-code", "code39"], ["aside"]], lambda o, p: must("cannot hold" in o["aside"][0], o["aside"]), file=PAPER, changes=9)
FOLLOW = ABC + draw("barcode", w=120, h=120) + [["setting", "bar-from", "fields"], ["setting", "bar A", True], ["setting", "bar B", True], ["setting", "bar-layout", "named"], ["key", "Escape"], ["press", "select"]]
def follows(o, p):
    a, b = o["patch"]; must(a != b, "the barcode did not change")
    eq([str(x) for x in holds(p)["/Of"]], ["A", "B"])
case("barcode follows the fields", [["patch", 0, [100, 100, 120, 120]], ["fill", "A", "77"], ["patch", 0, [100, 100, 120, 120]]], follows, file=PAPER, before=FOLLOW, changes=9)
case("barcode on the page", [["press", "barcode"], ["panel", "Text of the barcode", "https://example.org"], ["drag", 0, [100, 100], [220, 220]]], lambda o, p: (eq(fields(p), []), must(ink(p, (100, 100, 120, 120), (0, 0, 0)) > 3000, "no bars")), file=PAPER)
case("barcode on a turned page", [["press", "barcode"], ["panel", "Kind of barcode", "code128"], ["panel", "Text of the barcode", "ABC"], ["drag", 3, [100, 100], [300, 160]], ["panel", "Kind of barcode", "qr"]], lambda o, p: must(ink(p, (100, 100, 200, 60), (0, 0, 0), 3) > 2000, "no bars"), file=PAPER)
case("barcode without a text", [["press", "barcode"], ["panel", "Text of the barcode", ""], ["drag", 0, [100, 100], [220, 220]]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, toast="text of the barcode")

# ---- Placing
ONE = [add(new("text", "a", 100, 100), new("check", "c", 300, 300, 20, 20)), ["press", "form-fields"], ["pickfield", "a"]]
def at(label, steps, want, name="a", **more): case(f"place {label}", steps, lambda o, p: eq(place(p, name), want), file=PAPER, before=ONE, changes=20, **more)
for id, v, want in (("at-x", 0, [0, 100, 120, 20]), ("at-x", 9999, [475, 100, 120, 20]), ("at-y", 0, [100, 0, 120, 20]), ("at-y", 9999, [100, 822, 120, 20]), ("at-w", 3, [100, 100, 3, 20]), ("at-h", 3, [100, 100, 120, 3]), ("at-w", 595, [0, 100, 595, 20]), ("at-h", 842, [100, 0, 120, 842])):
    at(f"{id} {v}", [["setting", id, v]], want)
for id, v in (("at-x", -5), ("at-y", -5), ("at-w", 2), ("at-h", 2)): case(f"place {id} {v}", [["setting", id, v]], lambda o, p: must(not o["changed"], "taken"), file=PAPER, before=ONE, toast="Give a number")
at("by dragging", [["pullfield", "a", None, [50, 30], ["Alt"]]], [150, 130, 120, 20])
at("over the corner", [["pullfield", "a", None, [-150, -150], ["Alt"]]], [0, 0, 120, 20])
TALL = [add(new("text", "a", 100, 100, 120, 60)), ["press", "form-fields"], ["pickfield", "a"]]
for c, want in dict(nw=[110, 110, 110, 50], n=[100, 110, 120, 50], ne=[100, 110, 130, 50], e=[100, 100, 130, 60], se=[100, 100, 130, 70], s=[100, 100, 120, 70], sw=[110, 100, 110, 70], w=[110, 100, 110, 60]).items(): case(f"place handle {c}", [["pullfield", "a", c, [10, 10], ["Alt"]]], lambda o, p, want=want: eq(place(p, "a"), want), file=PAPER, before=TALL)
case("place handle past the other side", [["pullfield", "a", "se", [-200, -200], ["Alt"]]], lambda o, p: eq(place(p, "a")[2:], [4, 4]), file=PAPER, before=TALL)
at("tick box stays square", [["pickfield", "c"], ["pullfield", "c", "se", [20, 5], ["Alt"]]], [300, 300, 40, 40], "c")
at("tick box of any shape", [["pickfield", "c"], ["pullfield", "c", "se", [20, 0], ["Alt", "Shift"]]], [300, 300, 40, 20], "c")
for k, want in dict(ArrowLeft=[99, 100], ArrowRight=[101, 100], ArrowUp=[100, 99], ArrowDown=[100, 101]).items():
    at(f"key {k}", [["key", k], ["pause", 700]], want + [120, 20]); at(f"key Shift {k}", [["key", k, ["Shift"]], ["pause", 700]], [100 + 10 * (want[0] - 100), 100 + 10 * (want[1] - 100), 120, 20])
def there(want): return lambda o, p: eq(names(p), want)
more = dict(file=PAPER, before=ONE, changes=9)
case("field duplicated by key", [["key", "d", ["Mod"]]], lambda o, p: eq(sorted(names(p)), ["a", "a 2", "c"]), **more)
case("field duplicated", [["hitit", ".inspector >> Duplicate"]], lambda o, p: eq(sorted(names(p)), ["a", "a 2", "c"]), **more)
case("field deleted by key", [["key", "Delete"]], there(["c"]), **more)
case("field deleted", [["hitit", ".inspector >> Delete"]], there(["c"]), **more)
case("fields all deleted", [["key", "a", ["Mod"]], ["key", "Delete"]], there([]), **more)
case("fields framed", [["key", "Escape"], ["drag", 0, [60, 60], [350, 350]], ["key", "Delete"]], there([]), **more)
case("field put into the selection and out", [["pickfield", "c", ["Shift"]], ["pickfield", "a", ["Shift"]], ["key", "Delete"]], there(["a"]), **more)
for v, want, t in (("x.y", "x.y", None), ("বাংলা", "বাংলা", None), ("", "a", "."), ("c", "a", "."), (".x", "a", ".")):
    case(f"field named {v or 'nothing'}", [["setting", "name", v]], (lambda o, p, want=want: eq(names(p)[0], want)) if t is None else (lambda o, p: must(not o["changed"], "taken")), toast=t, **more)
case("field on a turned page", draw("text", 200, 200, page=3) + [["setting", "value", "Turned"]], lambda o, p: (eq(int(field(p, "Text")["/MK"]["/R"]), 90), must(ink(p, (202, 202, 146, 20), (0, 0, 0), 3) > 30, "not drawn upright")), file=PAPER, changes=9)
case("field drawn and moved at once", draw("text") + [["pullfield", "Text", None, [50, 30], ["Alt"]]], lambda o, p: eq(place(p, "Text")[:2], [150, 130]), file=PAPER, changes=2)
case("field in line with another", [["pullfield", "c", None, [0, -201]]], lambda o, p: eq(place(p, "c")[1], 100.0), **more)

THREE = [add(new("text", "a", 50, 100, 100, 20), new("text", "b", 200, 130, 60, 30), new("text", "c", 400, 200, 80, 50)), ["press", "form-fields"], ["rest"], ["key", "a", ["Mod"]]]
for how, want in {
    "Align left": [(50, 100, 100, 20), (50, 130, 60, 30), (50, 200, 80, 50)], "Align centres": [(215, 100, 100, 20), (235, 130, 60, 30), (225, 200, 80, 50)], "Align right": [(380, 100, 100, 20), (420, 130, 60, 30), (400, 200, 80, 50)],
    "Align tops": [(50, 100, 100, 20), (200, 100, 60, 30), (400, 100, 80, 50)], "Align middles": [(50, 165, 100, 20), (200, 160, 60, 30), (400, 150, 80, 50)], "Align bottoms": [(50, 230, 100, 20), (200, 220, 60, 30), (400, 200, 80, 50)],
    "Same width": [(50, 100, 100, 20), (200, 130, 100, 30), (400, 200, 100, 50)], "Same height": [(50, 100, 100, 20), (200, 130, 60, 20), (400, 200, 80, 20)], "Same size": [(50, 100, 100, 20), (200, 130, 100, 20), (400, 200, 100, 20)],
    "Spread evenly across": [(50, 100, 100, 20), (245, 130, 60, 30), (400, 200, 80, 50)], "Spread evenly down": [(50, 100, 100, 20), (200, 145, 60, 30), (400, 200, 80, 50)], "Centre on the page": [(82.5, 100, 100, 20), (232.5, 130, 60, 30), (432.5, 200, 80, 50)],
}.items(): case(f"fields {how}", [["hitit", ".inspector >> Align"], ["hitit", f".menu >> {how}"]], lambda o, p, want=want: eq([tuple(place(p, n)) for n in "abc"], [tuple(map(float, w)) for w in want]), file=PAPER, before=THREE)
for id, v, get in (("required", True, lambda p, n: flag(p, n, 1)), ("size", 9, lambda p, n: " 9 Tf" in str(up(field(p, n), "/DA"))), ("line", "dashed", lambda p, n: field(p, n)["/BS"]["/S"] == "/D"), ("seen", "print", lambda p, n: int(field(p, n)["/F"]) & 38 == 36), ("turn", "90", lambda p, n: field(p, n)["/MK"]["/R"] == 90), ("align", "2", lambda p, n: up(field(p, n), "/Q") == 2)):
    case(f"fields together {id}", [["setting", id, v]], lambda o, p, get=get: must(all(get(p, n) for n in "abc"), "not all"), file=PAPER, before=THREE)
for pages, how, want in (("2-3", "same", ["a", "a", "a"]), ("2-3", "own", ["a", "a 2", "a 3"]), ("2, 4", "same", ["a", None, "a"]), ("1-3", "same", ["a", "a", "a"])):
    case(f"copies on {pages} {how}", [["hitit", ".inspector >> Other pages…"], ["dialog", ""], ["set", dict(pages=pages, same=how)], ["ok"]], lambda o, p, pages=pages, how=how: eq([(i + 1, n) for i, n, _ in fields(p) if n != "c"], {("2-3", "same"): [(1, "a"), (2, "a"), (3, "a")], ("2-3", "own"): [(1, "a"), (2, "a 2"), (3, "a 3")], ("2, 4", "same"): [(1, "a"), (2, "a"), (4, "a")], ("1-3", "same"): [(1, "a"), (2, "a"), (3, "a")]}[pages, how]), **more)
for pages in ("", "x", "0", "5", "3-2", "1"): case(f"copies on page {pages or 'nothing'}", [["hitit", ".inspector >> Other pages…"], ["dialog", ""], ["set", dict(pages=pages)], ["ok"]], file=PAPER, before=ONE, refused=".")

# ---- Finding fields, tab order, tooltips
def found(o, p):
    v = {n: str(up(a, "/FT")) for i, n, a in fields(p) if i == 0}
    for n, t in {"First name": "/Tx", "Date of birth": "/Tx", "E-mail": "/Tx", "Adult": "/Btn", "Student": "/Btn", "Comments": "/Tx", "Signature": "/Sig"}.items(): eq(v.get(n), t)
    eq(len(fields(p)), 14); must("AFDate" in script(p, "Date of birth", "/F"), "no date"); must(all(up(a, "/TU") for _, _, a in fields(p)), "no tooltip")
case("find fields", [["press", "form-find"], ["rest"], ["hitit", ".inspector >> Add 14 fields"]], found, file=FLAT, toast="14 fields added")
case("find fields and leave one out", [["press", "form-find"], ["rest"], ["hitit", ".fbox.found", 0], ["hitit", ".inspector >> Add 13 fields"]], lambda o, p: eq(len(fields(p)), 13), file=FLAT)
case("find fields and take it back in", [["press", "form-find"], ["rest"], ["hitit", ".fbox.found", 0], ["hitit", ".fbox.off", 0], ["hitit", ".inspector >> Add 14 fields"]], lambda o, p: eq(len(fields(p)), 14), file=FLAT)
case("find fields and discard", [["press", "form-find"], ["rest"], ["hitit", ".inspector >> Discard"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT)
case("find fields where none are", [["press", "form-find"]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, toast="No places to fill in were found")
ORDER = [add(*(new("text", n, x, y) for n, x, y in (("d", 300, 200), ("a", 50, 100), ("c", 50, 200), ("b", 300, 100))))]
def ordered(want): return lambda o, p: eq("".join(names(p, 0)), want)
for how, want in (("Row by row", "abcd"), ("Column by column", "acbd")): case(f"tab order {how}", [["press", "form-order"], ["rest"], ["hitit", f".inspector >> {how}"]], ordered(want), file=PAPER, before=ORDER)
case("tab order by clicking", [["press", "form-order"], ["rest"], *[["tap", 0, [x, y]] for x, y in ((60, 210), (310, 210), (60, 110))], ["hitit", ".inspector >> Save order"]], ordered("cdab"), file=PAPER, before=ORDER)
case("tab order started over", [["press", "form-order"], ["rest"], ["tap", 0, [60, 210]], ["hitit", ".inspector >> Start over"], ["hitit", ".inspector >> Done"]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, before=ORDER)
case("tab key follows the order", [["tap", 0, [60, 110]], ["write", "one"], ["key", "Tab"], ["write", "two"], ["key", "Tab"]], lambda o, p: eq((value(p, "a"), value(p, "c")), ("one", "two")), file=PAPER, before=ORDER, changes=2)
def tips(o, p): eq([str(up(a, "/TU") or "") for _, _, a in fields(p)][:3], ["Tooltip 1", "Second", ""])
case("tooltips", [["press", "form-tips"], ["dialog", "Tooltips"], ["hitit", "[open] table input", 0], ["key", "a", ["Mod"]], ["write", "Tooltip 1"], ["key", "Enter"], ["write", "Second"], ["ok"]], tips, file=PAPER, before=ORDER, toast="2 tooltips saved")
SUGGEST = [add(new("text", "x", 160, 118, 200, 16), new("text", "y", 160, 148, 120, 16))]
case("tooltips suggested", [["press", "form-tips"], ["dialog", "Tooltips"], ["click", "Use the suggestions for empty ones"], ["ok"]], lambda o, p: eq([str(up(a, "/TU")) for _, _, a in fields(p)], ["First name", "Date of birth"]), file=FLAT, before=SUGGEST)
case("tooltips cancelled", [["press", "form-tips"], ["dialog", "Tooltips"], ["click", "Use the suggestions for empty ones"], ["click", "Cancel"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT, before=SUGGEST)
for id, t in {"form-order": "no form fields", "form-tips": "no form fields", "form-required": "no form fields", "form-import": "no form fields", "form-export": "no form fields", "form-reset": "no form fields"}.items():
    case(f"without a form {id}", [["press", id]], lambda o, p: must(not o["changed"], "changed"), file=FLAT, toast=t)

# ---- Filling in, required fields and data
def form(**v):
    n = lambda kind, name, y, h=20, x=50, w=160, **m: new(kind, name, x, y, w, h, **m)
    return [add(n("text", "name", 40, required=True), n("text", "notes", 70, 30, multiline=True), n("check", "agree", 110, 16, w=16, required=True, export="Agreed"), n("radio", "size", 140, 16, w=16, export="S"), n("radio", "size", 140, 16, 90, 16, export="M"),
        n("combo", "colour", 170, options=["r | Red", "g | Green"], required=True), n("list", "many", 200, 50, options=["One", "Two", "Three"], several=True), n("text", "when", 260, format=dict(kind="date", pattern="dd/mm/yyyy")), n("text", "amount", 290, format={**NUMBER, "symbol": "$"}, value="3"),
        n("text", "secret", 320, password=True), n("combo", "place", 350, options=["Rome", "Oslo"], custom=True), n("text", "fixed", 380, readonly=True), n("text", "sum", 410, format=NUMBER, calc=dict(op="sum", of=["amount"])),
        n("button", "reset", 440, caption="Reset", action=dict(kind="reset")), n("button", "none", 470, caption="Nothing", action=dict(kind="none")), n("button", "web", 500, caption="Web", action=dict(kind="web", url="https://example.com")), n("picture", "photo", 530, 40))]
FULL = [["fill", "name", "Ada \"A\", B"], ["fill", "notes", "One\nTwo"], ["fill", "agree", True], ["tap", 0, [98, 148]], ["fill", "colour", "Green"], ["fill", "many", ["One", "Three"]], ["fill", "when", "24.12.2026"], ["fill", "amount", "1,234.5"], ["fill", "secret", "hidden"], ["fill", "place", "Lima"]]
def filled(p, secret="hidden"):
    v = {n: value(p, n) for n in ("name", "agree", "size", "colour", "many", "when", "amount", "place", "sum")}
    eq(v, dict(name='Ada "A", B', agree="/Agreed", size="/M", colour="g", many=["One", "Three"], when="24/12/2026", amount="1234.5", place="Lima", sum="1234.5"))
    eq(value(p, "notes").split(), ["One", "Two"]); eq(value(p, "secret") or "", secret)
    for t in ("$1,234.50", "Green", "Lima", "24/12/2026"): must(t in words(p), f"{t} is not shown")
    must("hidden" not in words(p), "the password can be read")
case("fill in every kind", FULL, lambda o, p: filled(p), file=PAPER, before=form(), changes=20)
for n, v, t in (("when", "30/02/2026", "takes a date"), ("amount", "x", "takes a number")): case(f"fill in a wrong {n}", [["fill", n, v]], lambda o, p: must(not o["changed"], "taken"), file=PAPER, before=form(), toast=t)
case("fill in a list with nothing", [["fill", "many", ["Two"]], ["fill", "many", []]], lambda o, p: must(not value(p, "many"), value(p, "many")), file=PAPER, before=form(), changes=2)
case("field under a message", [["undertoast", "agree"]], lambda o, p: eq(value(p, "agree"), "/Agreed"), file=PAPER, before=form())
case("required fields", [["press", "form-required"], ["aside"], ["fill", "name", "x"], ["aside"], ["fill", "agree", True], ["fill", "colour", "Red"], ["aside"]], lambda o, p: must("3 of 3 required fields are still empty" in o["aside"][0] and "2 of 3" in o["aside"][1] and "name" not in o["aside"][1].split("\n") and "empty" not in o["aside"][2].replace("still empty. ", ""), o["aside"]), file=PAPER, before=form(), changes=9)
case("required fields where none are", [["press", "form-required"]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, before=ORDER)
def handed(kind, path):
    t = Path(path).read_bytes().decode("utf-8", "replace")
    must("hidden" not in t and "secret" not in t, "a password is in it")
    if kind == "json": eq({k: json.loads(t)[k] for k in ("name", "agree", "size", "many", "amount", "notes")}, dict(name='Ada "A", B', agree=True, size="M", many=["One", "Three"], amount="1234.5", notes="One\nTwo"))
    if kind == "csv":
        import csv
        a, b = list(csv.reader(io.StringIO(t.lstrip("\ufeff")))); v = dict(zip(a, b)); eq((v["name"], v["size"], v["when"], v["notes"]), ('Ada "A", B', "M", "24/12/2026", "One\nTwo"))
    if kind == "xfdf":
        import xml.etree.ElementTree as E
        ns = "{http://ns.adobe.com/xfdf/}"; v = {f.get("name"): [x.text for x in f.findall(ns + "value")] for f in E.fromstring(t.encode()).iter(ns + "field")}; eq((v["name"], v["many"], v["size"]), (['Ada "A", B'], ["One", "Three"], ["M"]))
    if kind == "fdf": must("/T <73697A65>/V /M" in t, "the radio button is not in the file: " + t[:900]); must(t.startswith("%FDF-1.2") and '/T <6E616D65>/V <416461202241222C2042>'.replace(" ", "") in t.replace(" ", ""), t[:200])
for k in ("fdf", "xfdf", "csv", "json"):
    f = str(folder("data") / f"data.{k}")
    case(f"export {k} and import it", [["press", "form-export"], ["dialog", "Export"], ["set", dict(kind=k)], ["ok"], ["type", f], ["rest"], ["press", "form-reset"], ["dialog", "Reset"], ["click", "Reset"], ["rest"], ["press", "form-import"], ["type", f]],
         lambda o, p, k=k, f=f: (handed(k, f), filled(p, "")), file=PAPER, before=form() + FULL, changes=2, toast="11 fields filled in")
case("export cancelled", [["press", "form-export"], ["dialog", "Export"], ["click", "Cancel"]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, before=form())
def emptied(o, p):
    for n in ("name", "notes", "when", "colour", "place", "many", "secret"): must(not value(p, n), f"{n} holds {value(p, n)}")
    eq((value(p, "amount"), value(p, "sum")), ("3", "3")); eq([str(field(p, n)["/AS"]) for n in ("agree", "size")], ["/Off", "/Off"])
case("reset", [["press", "form-reset"], ["dialog", "Reset"], ["click", "Reset"]], emptied, file=PAPER, before=form() + FULL)
case("reset cancelled", [["press", "form-reset"], ["dialog", "Reset"], ["click", "Cancel"]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, before=form() + FULL)
case("reset by its button", [["tap", 0, [100, 450]], ["dialog", "Reset"], ["click", "Reset"]], emptied, file=PAPER, before=form() + FULL)
case("button without a task", [["tap", 0, [100, 480]]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, before=form(), toast="Nothing happens")
case("button with an address", [["tap", 0, [100, 510]], ["read"], ["click", "Cancel"]], lambda o, p: must("https://example.com" in o["read"][0], o["read"]), file=PAPER, before=form())
case("picture field while filling", [["tap", 0, [100, 550]], ["type", str(OUT / "blue.png")]], lambda o, p: must(blue(p, (50, 530, 160, 40)) > 2000, "no picture"), file=PAPER, before=form())
# What buttons do
ACTS = [add(new("text", "one", 50, 100, value="start"), new("text", "two", 50, 130), new("check", "more", 50, 160, 16, 16, action=dict(kind="show", of=["two"], hide=True)), new("button", "do", 50, 200, caption="Do"))]
def does(label, action, steps, check, **more): case(f"button {label}", [["tap", 0, [100, 210]], *steps], check, file=PAPER, before=[add(new("text", "one", 50, 100, value="start"), new("text", "two", 50, 130), new("text", "pin", 50, 160, password=True), new("button", "do", 50, 200, caption="Do", action=action)), ["fill", "one", "Ada"], ["fill", "two", "Lovelace"]], **more)
does("goes to page 3", dict(kind="go", to="3"), [["rest"], ["see"]], lambda o, p: (must(not o["changed"], "changed"), eq(o["see"][0]["page"], 2)))
does("goes to the last page", dict(kind="go", to="last"), [["rest"], ["see"]], lambda o, p: eq(o["see"][0]["page"], 3))
does("hides a field", dict(kind="show", of=["two"], hide=True), [["rest"]], lambda o, p: eq(names(p, 0), ["one", "pin", "do"]))
does("resets one field", dict(kind="reset", of=["one"]), [["dialog", "Reset"], ["read"], ["click", "Reset"]], lambda o, p: (eq((value(p, "one"), value(p, "two")), ("start", "Lovelace")), must("one" in o["read"][0] and "two" not in o["read"][0], o["read"])))
does("does two things", dict(kind="several", list=[dict(kind="show", of=["two"], hide=True), dict(kind="go", to="next")]), [["rest"], ["see"]], lambda o, p: (eq(names(p, 0), ["one", "pin", "do"]), eq(o["see"][0]["page"], 1)))
SEND = dict(kind="submit", url="http://127.0.0.1:9/in", format="fdf")
does("asks before it sends", SEND, [["dialog", "Send this form"], ["read"], ["click", "Cancel"]], lambda o, p: (must(not o["changed"], "changed"), must(all(t in o["read"][0] for t in ("http://127.0.0.1:9/in", "not encrypted", "2 fields", "one", "two")) and "pin" not in o["read"][0], o["read"])))
does("says when nobody is there", SEND, [["dialog", "Send this form"], ["click", "Send"]], lambda o, p: must(not o["changed"], "changed"), toast="could not be sent")
case("tick box that hides a field", [["tap", 0, [58, 168]], ["rest"]], lambda o, p: (eq(names(p, 0), ["one", "more", "do"]), eq(value(p, "more"), "/Yes")), file=PAPER, before=ACTS, changes=2)
case("button set up by hand", [["press", "form-fields"], ["pickfield", "do"], ["setting", "action", "show"], ["setting", "act two", True], ["hitit", ".inspector >> Add another action"], ["setting", "act-to-2", "last"], ["key", "Escape"], ["press", "select"], ["tap", 0, [100, 210]], ["rest"], ["see"]], lambda o, p: (eq(names(p, 0), ["one", "more", "do"]), eq(o["see"][0]["page"], 3)), file=PAPER, before=ACTS, changes=9)
if FRESH:
    # A form of another program, with one script that is known and one that is not.
    w = pypdf.PdfWriter(); p_ = plain(w, [[72, 60, 12, "Scripts"]]); all_ = ArrayObject()
    for k, (n, js) in enumerate((("price", {"/F": 'AFNumber_Format(2, 0, 0, 0, "", true);', "/K": 'AFNumber_Keystroke(2, 0, 0, 0, "", true);'}), ("odd", {"/V": "if (event.value == 1) app.alert('no');"}))):
        a = DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Widget"), N("/FT"): N("/Tx"), N("/T"): TextStringObject(n), N("/F"): NumberObject(4), N("/DA"): TextStringObject("/Helv 11 Tf 0 g"), N("/Rect"): ArrayObject([FloatObject(v) for v in (72, 700 - 40 * k, 222, 720 - 40 * k)]),
            N("/AA"): DictionaryObject({N(t): DictionaryObject({N("/S"): N("/JavaScript"), N("/JS"): TextStringObject(j)}) for t, j in js.items()})})
        all_.append(w._add_object(a))
    all_.append(w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Widget"), N("/FT"): N("/Btn"), N("/Ff"): NumberObject(1 << 16), N("/T"): TextStringObject("mail"), N("/F"): NumberObject(4), N("/Rect"): ArrayObject([FloatObject(v) for v in (72, 600, 222, 620)]),
        N("/A"): DictionaryObject({N("/S"): N("/SubmitForm"), N("/F"): DictionaryObject({N("/FS"): N("/URL"), N("/F"): TextStringObject("mailto:someone@example.org")})})})))
    p_[N("/Annots")] = all_
    font = DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica")})
    w._root_object[N("/AcroForm")] = w._add_object(DictionaryObject({N("/Fields"): ArrayObject(all_), N("/DR"): DictionaryObject({N("/Font"): DictionaryObject({N("/Helv"): w._add_object(font)})}), N("/DA"): TextStringObject("/Helv 11 Tf 0 g")}))
    write(w, "scripts.pdf")
case("scripts that do not run are named", [["fill", "price", "1234.5"]], lambda o, p: (eq(value(p, "price"), "1234.5"), must("1,234.50" in words(p), words(p))), file="scripts.pdf", toast="1 script that Quillfold does not run")
case("button sends no e-mail", [["tap", 0, [100, 232]]], lambda o, p: must(not o["changed"], "changed"), file="scripts.pdf", toast="by e-mail")
case("scripts in a list", [["press", "form-scripts"], ["dialog", "1 script"], ["read"], ["shut"]], lambda o, p: must("odd" in o["read"][0] and "price" not in o["read"][0], o["read"]), file="scripts.pdf")
case("scripts are kept", [["fill", "odd", "1"]], lambda o, p: (eq(value(p, "odd"), "1"), eq(script(p, "odd", "/V"), "if (event.value == 1) app.alert('no');")), file="scripts.pdf")
case("scripts where none are", [["press", "form-scripts"]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, toast="No script")

# Colours and earlier entries
OPTIONS = [["press", "form-filling"], ["dialog", "Filling in"]]
case("remember nothing unasked", [["fill", "name", "Ada Example"], ["rest"], ["stored"]], lambda o, p: must("Ada Example" not in o["stored"], "remembered"), file=PAPER, before=form())
case("remember entries", OPTIONS + [["set", dict(remember=True)], ["ok"], ["fill", "name", "Ada Example"], ["fill", "secret", "hidden"], ["fill", "notes", "A long text"], ["fill", "sum", "1"], ["fill", "name", ""], ["rest"], ["stored"], ["tap", 0, [100, 50]], ["earlier"], *OPTIONS, ["set", dict(remember=False)], ["ok"]],
     lambda o, p: (must("Ada Example" in o["stored"], "not remembered"), must("hidden" not in o["stored"] and "A long text" not in o["stored"], "a secret is stored"), eq(o["earlier"], [["Ada Example"]])), file=PAPER, before=form(), changes=9)
case("forget entries", OPTIONS + [["set", dict(remember=True)], ["ok"], ["fill", "name", "Ada Example"], *OPTIONS, ["click", "Forget 1 entry"], ["ok"], ["stored"], *OPTIONS, ["set", dict(remember=False)], ["ok"]], lambda o, p: must("Ada Example" not in o["stored"], "still there"), file=PAPER, before=form(), changes=9)
case("colours of fields", [["hover", 0, [400, 700]], ["fieldlook", "amount"], *OPTIONS, ["set", dict(color="#ffff00")], ["ok"], ["fieldlook", "amount"], *OPTIONS, ["set", dict(tint=False, wanted=False)], ["ok"], ["fieldlook", "amount"], ["fieldlook", "name"], *OPTIONS, ["set", dict(tint=True, wanted=True)], ["ok"], *OPTIONS, ["set", dict(color="#d9e6ff")], ["ok"], ["fieldlook", "name"]],
     lambda o, p: (must(not o["changed"], "changed"), must((lambda a, b, c: a[0] < a[2] and b[2] < b[0] and min(c) == 255)(*[v["back"] for v in o["fieldlook"][:3]]), o["fieldlook"]), eq([v["frame"] for v in o["fieldlook"]], ["none", "none", "none", "none", "solid"])), file=PAPER, before=form())
for n, v in ((1, "Ann"), (2, "Ben")):
    case(f"import line {n}", [["press", "form-import"], ["type", str(OUT / "rows.csv")], ["dialog", "Choose a line"], ["setone", str(n - 1)], ["ok"]], lambda o, p, v=v, n=n: eq((value(p, "name"), value(p, "amount"), value(p, "size")), (v, "1" if n == 1 else "2.5", "/S" if n == 1 else "/M")), file=PAPER, before=form())
case("import what does not fit", [["press", "form-import"], ["type", str(OUT / "misfit.csv")], ["until", "do not fit"], ["read"], ["shut"]], lambda o, p: (eq((value(p, "name"), value(p, "colour")), ("Bob", None)), must(all(t in o["read"][0] for t in ("Purple", "XL", "takes a date", "takes a number", "unknown")), o["read"])), file=PAPER, before=form())
for f, t in {"broken.json": "JSON file could not be read", "broken.xfdf": "XFDF file could not be read", "broken.fdf": "No form data", "empty.csv": "No form data", "gone.csv": "gone.csv", "none.csv": "None of the fields"}.items():
    case(f"import {f}", [["press", "form-import"], ["type", str(OUT / f)]], lambda o, p: must(not o["changed"], "changed"), file=PAPER, before=form(), toast=t)
FA = folder("forms")
def table(o, p):
    import csv
    r = list(csv.reader(io.StringIO((FA / "all.csv").read_text("utf-8-sig")))); eq(len(r), 3); v = [dict(zip(r[0], x)) for x in r[1:]]; eq([(x["name"], x["amount"]) for x in v], [("One", "3"), ("Two", "3")])
def kept(n): return [["fill", "name", n], ["press", "save-as"], ["type", str(FA / f"{n}.pdf")], ["rest"]]
case("forms to a table", kept("One") + kept("Two") + [["press", "form-merge"], ["type", ",".join(str(FA / f"{n}.pdf") for n in ("One", "Two"))], ["type", str(FA / "all.csv")]], table, file=PAPER, before=form(), changes=2, toast="2 forms")
case("forms to a table with others", [["press", "form-merge"], ["type", ",".join(map(str, (SAMPLES / "form.pdf", OUT / FLAT, OUT / "gone.pdf", SAMPLES / "locked-aes256.pdf")))], ["until", "3 files cannot be used"], ["read"], ["click", "Go On Without"], ["type", str(folder("others") / "all.csv")]], lambda o, p: must("password" in o["read"][0] and (MADE / "others" / "all.csv").exists(), o["read"]), file=FLAT, toast="1 form")
case("forms to a table without any", [["press", "form-merge"], ["type", str(OUT / FLAT)], ["until", "None of these files"], ["shut"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT)

# ---- Repeating pages
def again(n):
    def f(o, p):
        eq(len(reader(p).pages), 4 + n); eq([names(p, i)[0] for i in range(n + 1)], ["name"] + [f"name {i + 1}" for i in range(1, n + 1)]); eq([value(p, "name"), value(p, "name 2")], ['Ada "A", B', None])
        eq(value(p, "amount 2"), "3"); eq(script(p, "sum 2", "/C"), simple("SUM", "amount 2")); must("Paper 1" in raw(p, 1), "other page")
    return f
def repeat(page, times): return [["press", "form-repeat"], ["dialog", ""], ["set", dict(page=page, times=times)], ["ok"]]
for n in (1, 2, 100): case(f"repeat page {n} times", repeat(1, n), again(n), file=PAPER, before=form() + FULL)
case("repeat the last page", repeat(4, 1), lambda o, p: (eq(len(reader(p).pages), 5), must("Turned" in raw(p, 4) and reader(p).pages[4].rotation == 90, "other page")), file=PAPER)
for page, times in ((0, 1), (5, 1), ("", 1), (1, 0), (1, 101), (1, 1.5), (1, "")): case(f"repeat page {page or 'nothing' if page != 0 else 0}, {times if times != '' else 'no'} times", repeat(page, times), file=PAPER, refused=".")

# ---- Saving and opening again
RE = folder("again")
case("save and open again", FULL + [["press", "save-as"], ["type", str(RE / "again.pdf")], ["rest"], ["close"], ["rest"], ["open", str(RE / "again.pdf")], ["press", "form-fields"], ["pickfield", "sum"], ["aside"]], lambda o, p: (filled(str(RE / "again.pdf")), must("Calculation" in o["aside"][0] and "The sum" in o["aside"][0], o["aside"])), file=PAPER, before=form(), last=True)
case("protected against changes", draw("text"), lambda o, p: must(not o["changed"], "changed"), file="restricted.pdf", toast="protected this file")
case("protected with a password", draw("text") + [["setting", "value", "Zoë"]], lambda o, p: must("Zoë" in run("pdftotext", "-opw", "author", p, "-"), "not there"), file="locked-aes256.pdf", password="author", changes=9)

# ---- Accessibility
def tags(p): return run("pdfinfo", "-struct-text", p)
def root(p): return reader(p).trailer["/Root"]
CHECK = [["press", "access-check"], ["rest"]]
def report(o, k=-1): return o["aside"][k]
def lacks(o, p, *v): must(all(t in report(o, 0) for t in v), report(o, 0))
case("check a plain document", CHECK + [["aside"]], lambda o, p: lacks(o, p, "No tags", "No title", "No language", "Text that is hard to see", "This line is far too pale", "not a certificate"), file=FLAT)
case("check counts pictures", CHECK + [["aside"]], lambda o, p: lacks(o, p, "Pictures without a description"), file="untagged.pdf")
case("check a tagged document", CHECK + [["aside"]], lambda o, p: (lacks(o, p, "The document has tags", "The headings follow each other"), must("No tags" not in report(o), "wrong")), file="report.pdf")
case("check and give a title", CHECK + [["hitit", ".inspector >> Set title…"], ["dialog", "Title"], ["setone", "Größe"], ["ok"], ["rest"], ["aside"]], lambda o, p: (eq(str(reader(p).metadata.title), "Größe"), eq(bool(root(p)["/ViewerPreferences"]["/DisplayDocTitle"]), True), must("The title is “Größe”" in report(o), report(o))), file=FLAT)
case("check and give no title", CHECK + [["hitit", ".inspector >> Set title…"], ["dialog", "Title"], ["setone", "  "], ["ok"]], lambda o, p: must(not o["changed"], "taken"), file=FLAT, toast="title is empty")
for v in ("de-AT", "bn"): case(f"check and give the language {v}", CHECK + [["hitit", ".inspector >> Set language…"], ["dialog", "Language"], ["setone", v], ["ok"], ["rest"]], lambda o, p, v=v: eq(str(root(p)["/Lang"]), v), file=FLAT)
for v in ("", "english please"): case(f"check and give the language {v or 'nothing'}", CHECK + [["hitit", ".inspector >> Set language…"], ["dialog", "Language"], ["setone", v], ["ok"]], lambda o, p: must(not o["changed"], "taken"), file=FLAT, toast="short code")
case("check and mend the tab order", CHECK + [["hitit", ".inspector >> Fix"], ["rest"], ["aside"]], lambda o, p: (must("Tab order not set" not in report(o), report(o)), eq("".join(names(p, 0)), "abcd")), file=PAPER, before=ORDER)
case("check and give tooltips", CHECK + [["hitit", ".inspector >> Tooltips…"], ["dialog", "Tooltips"], ["click", "Use the suggestions for empty ones"], ["ok"], ["rest"], ["aside"]], lambda o, p: must("All form fields have a tooltip" in report(o), report(o)), file=FLAT, before=SUGGEST)
case("check, change and check again", CHECK + [["press", "rotate-right"], ["rest"], ["aside"], ["hitit", ".inspector >> Check again"], ["aside"]], lambda o, p: must("has changed since" in o["aside"][0] and "has changed since" not in o["aside"][1], o["aside"]), file=FLAT)
for k in ("text", "markdown", "csv", "pdf"):
    def saved(o, p, k=k):
        f = MADE / "check" / f"check.{k}"; t = run("pdftotext", str(f), "-") if k == "pdf" else f.read_text("utf-8")
        for w_ in ("No tags", "No title", "This line is far too pale", "not a certificate" if k != "csv" else "To fix"): must(w_ in t, f"{w_} is not in {t[:600]}")
    folder("check"); case(f"save the check as {k}", CHECK + [["hitit", ".inspector >> Save report…"], ["dialog", "Save the report"], ["set", dict(format=k)], ["ok"], ["type", str(MADE / "check" / f"check.{k}")]], saved, file=FLAT, toast="Saved as")
TAG = [["press", "access-tag"], ["dialog", "Tag this"]]
def tagged(o, p):
    t = tags(p); eq(str(root(p)["/Lang"]), "en"); must(root(p)["/MarkInfo"]["/Marked"], "not marked")
    at = 0
    for w_ in ("H1", "Membership", "First name:", "Date of birth:", "E-mail:", "Adult", "Student", "Comments", "Signature:"): i = t.find(w_, at); must(i >= 0, f"{w_} is not in its place: {t}"); at = i
    must("Page 1" not in t, "the footer is read"); eq(texts(p), texts(str(OUT / FLAT)))
case("tag", TAG + [["set", dict(lang="en")], ["ok"], ["dialog", "The document has tags"], ["shut"]], tagged, file=FLAT)
def tagged_form(o, p):
    t = [x.strip() for x in tags(p).splitlines()]; i = t.index('"First name:"'); eq(t[i + 1], "Form"); i = t.index('"Date of birth:"'); eq(t[i + 1], "Form")
case("tag a form", TAG + [["set", dict(lang="en")], ["ok"], ["dialog", "The document has tags"], ["shut"]], tagged_form, file=FLAT, before=SUGGEST)
for v in ("", "nonsense language"): case(f"tag with the language {v or 'nothing'}", TAG + [["set", dict(lang=v)], ["ok"]], file=FLAT, refused="language")
case("tag cancelled", TAG + [["click", "Cancel"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT)
case("tag again", [["press", "access-tag"]], lambda o, p: must(not o["changed"], "changed"), file="report.pdf", toast="already has tags")
case("tag and look at the order", TAG + [["set", dict(lang="en")], ["ok"], ["dialog", "The document has tags"], ["click", "Look at the Order"], ["units"]], lambda o, p: must(o["units"][0][0].startswith("1 Heading 1 Membership"), o["units"]), file=FLAT)
# Poppler for Windows writes a zero after each of them.
def alts(p): return re.findall(r'Figure \["(.*?)"\]', tags(p).replace("\0", ""))
case("tag and describe pictures", TAG + [["set", dict(lang="en")], ["ok"], ["dialog", "The document has tags"], ["click", "Describe Pictures"], ["dialog", "Picture 1 of 3"], ["setone", "One"], ["click", "Next"], ["dialog", "Picture 2 of 3"], ["setone", "Two"], ["click", "Next"], ["dialog", "Picture 3 of 3"], ["setone", "Three"], ["click", "Done"]], lambda o, p: eq(alts(p), ["One", "Two", "Three"]), file="untagged.pdf", changes=9)
D = [["press", "access-pictures"], ["dialog", "Picture 1 of"]]
TAGGED = [*TAG, ["set", dict(lang="en")], ["ok"], ["dialog", "The document has tags"], ["shut"]]
case("describe and go back", D + [["setone", "Fiirst"], ["click", "Next"], ["dialog", "Picture 2"], ["click", "Back"], ["dialog", "Picture 1"], ["setone", "First – ষ"], ["click", "Close"]], lambda o, p: eq(alts(p), ["First – ষ"]), file="untagged.pdf", before=TAGGED, changes=9)
case("describe as decoration", D + [["click", "Only Decoration"], ["dialog", "Picture 1 of 2"], ["click", "Close"]], lambda o, p: eq(tags(p).count("Figure"), 2), file="untagged.pdf", before=TAGGED, changes=9)
case("describe all as decoration", D + [["click", "Only Decoration"], ["dialog", "Picture 1 of 2"], ["click", "Only Decoration"], ["dialog", "Picture 1 of 1"], ["click", "Only Decoration"]], lambda o, p: eq(tags(p).count("Figure"), 0), file="untagged.pdf", before=TAGGED, changes=9, toast="decoration")
case("describe with nothing", D + [["click", "Close"]], lambda o, p: must(not o["changed"], "changed"), file="untagged.pdf", before=TAGGED)
for id in ("access-pictures", "access-order"):
    case(f"{id} without tags", [["press", id], ["dialog", "This document has no tags"], ["click", "Cancel"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT)
    case(f"{id} tags first", [["press", id], ["dialog", "This document has no tags"], ["click", "Tag Document…"], ["dialog", "Tag this"], ["set", dict(lang="en")], ["ok"], ["dialog", "The document has tags"], ["shut"]], lambda o, p: must("H1" in tags(p), "no tags"), file=FLAT)
READ = [["press", "access-order"], ["units"]]
def order(o, p, want):
    t = tags(p); v = [t.find(w_) for w_ in want]; must(-1 not in v and v == sorted(v), t[:600])
case("reading order earlier", READ + [["hitit", ".units li >> Earlier", 1], ["units"]], lambda o, p: order(o, p, ["This is an", "Quarterly Report", "Justified text"]), file="report.pdf")
case("reading order later", READ + [["hitit", ".units li >> Later", 1], ["units"]], lambda o, p: order(o, p, ["Quarterly Report", "Justified text", "This is an"]), file="report.pdf")
case("reading order by clicking", READ + [["hitit", ".inspector >> Set a new order"], ["hitit", ".box.readbox", 2], ["hitit", ".box.readbox", 0], ["hitit", ".inspector >> Save order"]], lambda o, p: order(o, p, ["Justified text", "Quarterly Report", "This is an"]), file="report.pdf")
case("reading order cancelled", READ + [["hitit", ".inspector >> Set a new order"], ["hitit", ".box.readbox", 2], ["hitit", ".inspector >> Cancel"]], lambda o, p: must(not o["changed"], "changed"), file="report.pdf")
for k in range(1, 7): case(f"reading order kind Heading {k}", READ + [["hitit", ".units li", 1], ["hitit", ".inspector .more"], ["hitit", f".menu >> Heading {k}"]], lambda o, p, k=k: must(re.search(rf"H{k} \(block\)\s+NonStruct\s+\"This is an", tags(p)), tags(p)[:300]), file="report.pdf")
case("reading order kind Paragraph", READ + [["hitit", ".units li", 0], ["hitit", ".inspector .more"], ["hitit", ".menu >> Paragraph"]], lambda o, p: must("H1" not in tags(p), tags(p)[:300]), file="report.pdf")
TABLES = [["press", "access-tables"], ["dialog", "Table 1 of"]]
def heads(p): return re.findall(r"^\s*(T[HD])\b", tags(p), re.M)
case("table headings", TABLES + [["ticks"], ["set", dict(top=False, side=True)], ["click", "Close"]], lambda o, p: (must("TH" in heads(p) and "TD" in heads(p), heads(p)), must(heads(p)[:2] == ["TH", "TD"], heads(p))), file="report.pdf", changes=9)
case("table headings in both", TABLES + [["set", dict(top=True, side=True)], ["click", "Close"]], lambda o, p: eq(heads(p)[:2], ["TH", "TH"]), file="report.pdf", changes=9)
case("table headings where no tables are", [["press", "access-tables"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT, before=TAGGED, toast="no tables")
STEP = lambda t: ["until_bar", t]
NEXT = ["hitit", ".setup-bar >> Next"]
def set_up(o, p):
    eq(str(reader(p).metadata.title), "Membership"); eq(str(root(p)["/Lang"]), "en"); t = tags(p); must("H1" in t and "Form" in t, t[:300]); eq([str(up(a, "/TU")) for _, _, a in fields(p)], ["First name", "Date of birth"])
    must("In order" in o["aside"][0] and "No tags" not in o["aside"][0], o["aside"])
case("set up step by step", [["press", "access-setup"], STEP("Step 1 of 8"), ["hitit", ".setup-bar >> Set title…"], ["dialog", "Title"], ["setone", "Membership"], ["ok"], STEP("The title is “Membership”"), NEXT,
     STEP("Step 2 of 8"), ["hitit", ".setup-bar >> Set language…"], ["dialog", "Language"], ["setone", "en"], ["ok"], STEP("The language is English"), NEXT,
     STEP("Step 3 of 8"), ["hitit", ".setup-bar >> Tag document…"], ["dialog", "Tag this"], ["ok"], ["dialog", "The document has tags"], ["shut"], STEP("The document has tags"), NEXT,
     STEP("2 of 2 fields have no tooltip"), ["hitit", ".setup-bar >> Tooltips…"], ["dialog", "Tooltips"], ["click", "Use the suggestions for empty ones"], ["ok"], STEP("All form fields have a tooltip"), NEXT,
     STEP("Step 5 of 8"), ["hitit", ".setup-bar >> Look at it"], ["units"], NEXT, STEP("There are no pictures"), NEXT, STEP("The tags know of no tables"), NEXT, STEP("Step 8 of 8"), ["hitit", ".setup-bar >> Run the check"], ["rest"], ["aside"], ["hitit", ".setup-bar >> Finish"], ["gone", ".setup-bar"]], set_up, file=FLAT, before=SUGGEST, changes=9)
case("set up without tags", [["press", "access-setup"], STEP("Step 1 of 8"), ["hitit", ".setup-steps button", 5], STEP("This step needs tags"), ["hitit", ".setup-bar >> Close the setup"], ["gone", ".setup-bar"]], lambda o, p: must(not o["changed"], "changed"), file=FLAT)
# ---- 3D models. What should be seen is worked out here from the corners that the text of the scene names.

SCENES = SAMPLES / "3d"
def corners(name):
    t = (SCENES / f"{name}.idtf").read_text(); rows = re.search(r"MODEL_POSITION_LIST\s*{(.*?)}", t, re.S)[1].strip().splitlines()
    return [tuple(a + b for a, b in zip(map(float, r_.split()), (-3.336568, -63.002571, 0))) for r_ in rows]
def dot(a, b): return sum(x * y for x, y in zip(a, b))
def cross(a, b): return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])
def seen(points, up_, ahead, eye, k, w, h, flat=False):
    """The sides of what is seen, as parts of the area. `k`: points of the paper for one unit, at the distance 1."""
    right = cross(ahead, up_); out = []
    for q in points:
        v = [a - b for a, b in zip(q, eye)]; f = k / (1 if flat else dot(v, ahead))
        out.append((.5 + dot(v, right) * f / w, .5 - dot(v, up_) * f / h))
    return [f(o_[i] for o_ in out) for f, i in ((min, 0), (min, 1), (max, 0), (max, 1))]
CUBE = corners("box"); W3, H3 = 300, 200
def of(up_, ahead, eye, side=(1, 0, 0)): return [*side, *up_, *ahead, *eye]
FRONT = ((0, 0, 1), (0, 1, 0), (-20, -300, 10)); LEFT = ((0, 0, 1), (1, 0, 0), (-250, -80, 0)); TOP = ((0, 1, 0), (0, 0, -1), (-3, -63, 200))
def nums(v): return ArrayObject([FloatObject(x) for x in v])
def named_view(name, at, side, **more): return DictionaryObject({N("/XN"): TextStringObject(name), N("/IN"): TextStringObject(name), N("/MS"): N("/M"), N("/C2W"): nums(of(*at, side)), **{N("/" + k): v for k, v in more.items()}})
def lens(kind, **more): return DictionaryObject({N("/Subtype"): N(kind), **{N("/" + k): v for k, v in more.items()}})
if FRESH:
    w = pypdf.PdfWriter()
    def model(page, name, kind="/U3D", at=(100, 442, 100 + W3, 442 + H3), **more):
        s = DecodedStreamObject(); s.set_data((SCENES / name).read_bytes() if (SCENES / name).exists() else name.encode())
        for k, v in dict(Type=N("/3D"), Subtype=N(kind), **more).items(): s[N("/" + k)] = v
        page[N("/Annots")] = ArrayObject([w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/3D"), N("/Rect"): nums(at), N("/Contents"): TextStringObject("A box"), N("/3DD"): w._add_object(s)}))])
    # Most programs write the side to the right as if it were the left one, some do as the standard says.
    views = ArrayObject([named_view("Front", FRONT, (-1, 0, 0), CO=NumberObject(240), P=lens("/P", FOV=NumberObject(30), PS=N("/Min"))),
                         named_view("Front by the book", FRONT, (1, 0, 0), CO=NumberObject(240), P=lens("/P", FOV=NumberObject(30), PS=N("/Min"))),
                         named_view("Left", LEFT, (0, 1, 0), P=lens("/P", FOV=NumberObject(40), PS=N("/W")), BG=DictionaryObject({N("/C"): nums((0, 0, 0))}), RM=lens("/Wireframe")),
                         named_view("Top", TOP, (-1, 0, 0), P=lens("/O", OS=FloatObject(.01), OB=N("/Min")), RM=lens("/SolidWireframe")),
                         named_view("Hidden", FRONT, (1, 0, 0), P=lens("/P", FOV=NumberObject(30), PS=N("/Min")), SA=ArrayObject([DictionaryObject()]), NA=ArrayObject([DictionaryObject({N("/N"): TextStringObject("Box01"), N("/V"): pypdf.generic.BooleanObject(False)})]))])
    model(plain(w, [[72, 80, 20, "A model"]]), "box.u3d", VA=views)
    model(plain(w, [[72, 80, 20, "Another kind"]]), "PRC and more", "/PRC")
    model(plain(w, [[72, 80, 20, "Damaged"]]), "U3D\0 and nothing that makes sense")
    model(plain(w, [[72, 80, 20, "No views"]]), "box_vertex_color.u3d")
    write(w, "models.pdf")
OPEN3 = [["press", "select"], ["model", 0]]
def look3(k): return ["field", "View", k]
def drawn3(m, at, k, flat=False, by=.012):
    want = seen(CUBE, *at, k, W3, H3, flat); must(m and all(near(a, b, by) for a, b in zip(m["sides"], want)), (m, want)); return m
import math
def angle(a, side): return side / 2 / math.tan(math.radians(a / 2))
F30 = angle(30, H3)
def m3(o, i=0): return o["model"][i]
def quiet(o): must(not o["changed"], "changed the document")
case("model opened", OPEN3, lambda o, p: (quiet(o), drawn3(m3(o), FRONT, F30), eq(m3(o)["views"], ["Front", "Front by the book", "Left", "Top", "Hidden"]), eq(m3(o)["mode"], "solid"), must(near(m3(o)["size"][0], W3, 1) and near(m3(o)["size"][1], H3, 1), m3(o)), must(m3(o)["back"] == [255] * 3 and m3(o)["tone"][0] > m3(o)["tone"][1] > m3(o)["tone"][2], m3(o))), file="models.pdf")
case("model views", OPEN3 + [look3(1), ["model"], look3(2), ["model"], look3(3), ["model"]], lambda o, p: (quiet(o), drawn3(m3(o, 1), FRONT, F30), drawn3(m3(o, 2), LEFT, angle(40, W3)), drawn3(m3(o, 3), TOP, H3 / 100, True), eq([m["mode"] for m in o["model"]], ["solid", "solid", "wire", "both"]), eq(m3(o, 2)["back"], [0, 0, 0])), file="models.pdf")
case("model view that is not shown whole", OPEN3 + [look3(4), ["model"]], lambda o, p: must(m3(o, 1)["share"] == 0, m3(o, 1)), file="models.pdf", toast="without the cut through the model")
case("model as lines", OPEN3 + [["field", "How it is drawn", "wire"], ["model"], ["field", "How it is drawn", "both"], ["model"], ["field", "How it is drawn", "solid"], ["model"]], lambda o, p: ([drawn3(m, FRONT, F30) for m in o["model"]], must(m3(o, 1)["share"] < m3(o)["share"] / 3, o["model"]), must(m3(o, 2)["tone"] != m3(o)["tone"], o["model"]), eq(m3(o, 3)["tone"], m3(o)["tone"])), file="models.pdf")
# A side of the box that is nearer to the eye moves a tenth further than its middle.
def shifted(o, dx, dy, i=1): must(all(near(b - a, d, .1 * abs(d) + .008) for a, b, d in zip(m3(o)["sides"], m3(o, i)["sides"], (dx, dy, dx, dy))), o["model"])
case("model moved", OPEN3 + [["spin", .1, -.15, ["Shift"]], ["model"], ["hitit", "Move it by dragging"], ["spin", -.1, .15], ["model"]], lambda o, p: (shifted(o, .1, -.15), shifted(o, 0, 0, 2)), file="models.pdf")
def turned3(at, right, orbit, a, b):
    """The eye after turning around a point ahead: `a` sideways, `b` upwards, in points of the screen."""
    u, z, e = at; x = cross(z, u); c = [p + q * orbit for p, q in zip(e, z)]; a, b = -a * .008, b * .008
    turn = lambda v, q, t: tuple(i * math.cos(t) + j * math.sin(t) for i, j in zip(v, q))
    x, z = turn(x, z, -a), turn(z, x, a); u, z = turn(u, z, b), turn(z, u, -b)
    return u, z, [p - q * orbit for p, q in zip(c, z)]
case("model turned", OPEN3 + [["spin", .2, 0], ["model"], ["hitit", "Show it as at first"], ["model"]], lambda o, p: (drawn3(m3(o, 1), turned3(FRONT, None, 240, .2 * W3 * m3(o)["scale"], 0), F30, by=.03), eq(m3(o, 2)["sides"], m3(o)["sides"])), file="models.pdf")
def grown(o, k, i=1): a, b = [m["sides"][3] - m["sides"][1] for m in (m3(o), m3(o, i))]; must(near(b / a, k, .12), o["model"])
case("model nearer and farther", OPEN3 + [["hitit", "Nearer"], ["model"], ["hitit", "Farther away"], ["hitit", "Farther away"], ["model"]], lambda o, p: (grown(o, 1.25), grown(o, .8, 2)), file="models.pdf")
case("model by keyboard", OPEN3 + [["key", "+"], ["model"], ["key", "Home"], ["key", "ArrowRight", ["Shift"]], ["model"], ["key", "Home"], ["key", "ArrowUp"], ["model"], ["key", "Escape"], ["model"]], lambda o, p: (grown(o, 1.25), must(m3(o, 2)["sides"][0] > m3(o)["sides"][0] + .02, o["model"]), must(m3(o, 3)["sides"] != m3(o)["sides"], o["model"]), eq(m3(o, 4), None)), file="models.pdf")
case("model closed", OPEN3 + [["hitit", "Close the 3D model"], ["model"], ["model", 0], ["press", "hand"], ["model"]], lambda o, p: (quiet(o), eq([bool(m) for m in o["model"]], [True, False, True, False])), file="models.pdf")
case("model without views", [["press", "select"], ["model", 3]], lambda o, p: (eq(m3(o)["views"], None), must(m3(o)["share"] > .02 and max(m3(o)["tone"]) > min(m3(o)["tone"]) + 5, m3(o))), file="models.pdf")
case("model while the videos of the page are still looked for", [["press", "select"], ["slowly", "media", 400], ["model", 3]], lambda o, p: must(m3(o)["share"] > .02, m3(o)), file="models.pdf")
case("model of a kind that is not opened", [["press", "select"], ["model", 1]], lambda o, p: (quiet(o), eq(m3(o), None)), file="models.pdf", toast="PRC format, which cannot be opened here. Its picture stays")
case("model that is damaged", [["press", "select"], ["model", 2]], lambda o, p: (quiet(o), eq(m3(o), None)), file="models.pdf", toast="3D")
case("model where nothing can be drawn", [["press", "select"], ["flat", True], ["model", 0], ["flat", False], ["model", 0]], lambda o, p: (eq(m3(o), None), drawn3(m3(o, 1), FRONT, F30)), file="models.pdf", toast="cannot draw 3D models on this computer. The picture stays")
main()
