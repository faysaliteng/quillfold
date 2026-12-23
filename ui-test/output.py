"""Printing, portfolios, messages with the file attached, and pages of the web."""
from common import *
import email, email.policy
from PIL import ImageFilter
S0 = str(OUT / "sample.pdf"); ALL = list(range(1, 9)); A4 = (595.28, 841.89); FILE = "\nfile"
JOBS = folder("jobs")
# The files are made once, before the window is opened. Checking only reads them.
MAKE = sys.argv[1:] == []
if MAKE: sample(OUT / "sample.pdf"); pictures()

# ---- Printing
def ask(f, name, *more, n=1):
    """Prints with these settings. The sheets go to `name` in the folder for jobs."""
    return [["press", "print"], ["dialog", "Print"], ["set", {"paper": "a4", **f}], *more, ["ok"], ["done"], ["sent", [str(JOBS / f"{name} {i + 1}.pdf") for i in range(n)]]]
def job(name, n=1): return str(JOBS / f"{name} {n}.pdf")
def told(o, *want, no=()):
    said = o["sent"]; assert len(said) == 1, f"{len(said)} jobs"; line = " ".join(said[0])
    for w in want: assert w in line, f"not told {w}: {line}"
    for w in no: assert w not in line, f"told {w}: {line}"
def on_paper(p, paper=A4):
    for q in reader(p).pages: assert near(float(q.mediabox.width), paper[0], 1) and near(float(q.mediabox.height), paper[1], 1) and not q.rotation, f"{q.mediabox} {q.rotation}"
def P(name, f, want, *told_, no=(), more=(), paper=A4, extra=None, **kw):
    def check(o, _):
        p = job(name); told(o, *told_, no=no); on_paper(p, paper); assert sheets(p) == want, sheets(p); assert not o["changed"]
        if extra: extra(o, p)
    case(name, ask(f, name, *more), check, **kw)

P("print all", {}, ALL, "-d Office", "-t sample.pdf", "-n 1", "media=A4", "sides=one-sided", "print-scaling=none", no=["monochrome"], toast="Sent to Office")
P("print now", {"which": "now"}, [1])
P("print some", {"which": "some", "some": "2-4, 7"}, [2, 3, 4, 7])
P("print odd", {"parity": "odd"}, [1, 3, 5, 7])
P("print even of some", {"which": "some", "some": "3-", "parity": "even"}, [4, 6, 8])
P("print reverse", {"reverse": True}, ALL[::-1])
P("print reverse both sides", {"reverse": True, "sides": "book", "which": "some", "some": "1-3"}, [3, 0, 1, 2], "sides=two-sided-long-edge")
P("print notepad", {"sides": "pad"}, ALL, "sides=two-sided-short-edge")
P("print copies", {"copies": 3}, ALL, "-n 3", "collate=true")
P("print copies unsorted", {"copies": 2, "collate": False}, ALL, "-n 2", "collate=false")
P("print letter", {"paper": "letter"}, ALL, "media=Letter", paper=(612, 792))
P("print own paper", {"paper": "own", "w": 100, "h": 200}, ALL, "media=Custom.283x567", paper=(283.46, 566.93))
P("print other printer", {"printer": "Label maker"}, ALL, "-d Label maker")

def scale(want, i=0):
    """The gray box of the sample is 200 points wide."""
    def f(o, p):
        # The edges of letters are gray too, but no area of that is as large as nine points.
        im = shots(p, 72)[i].convert("L").point(lambda v: 255 if 200 < v < 232 else 0).filter(ImageFilter.MinFilter(9)); box = im.getbbox()
        assert near(box[2] - box[0] + 8, 200 * want, 2.5), f"{(box[2] - box[0] + 8) / 200:.3f}, not {want:.3f}"
    return f
P("print fit", {"size": "fit"}, ALL, extra=scale((595.28 - 2 * 14.2) / 612))
P("print actual size", {"size": "actual"}, ALL, extra=scale(1))
P("print percent", {"size": "scale", "percent": 50}, ALL, extra=scale(.5))
P("print shrink small", {"size": "shrink", "paper": "a3"}, ALL, extra=scale(1), paper=(841.89, 1190.55))
P("print shrink large", {"size": "shrink", "paper": "a5"}, ALL, extra=scale((419.53 - 2 * 14.2) / 612), paper=(419.53, 595.28))
def spots(p, i): return [(m[2], float(m[0]), float(m[1])) for m in re.findall(r'xMin="([\d.]+)" yMin="([\d.]+)"[^>]*>(\d)</word>', run("pdftotext", "-bbox", "-f", i + 1, "-l", i + 1, p, "-"))]
def several(n, across=True):
    def f(o, p):
        s = [sorted({int(x) for x in re.findall(r"Sheet (\d)", raw(p, i))}) for i in range(len(reader(p).pages))]
        assert s == [ALL[k:k + n] for k in range(0, 8, n)], s
    return f
def G(name, f, n, **kw): case(name, ask({"way": "several", **f}, name), lambda o, _: (on_paper(job(name)), several(n)(o, job(name)), told(o, "media=A4")), **kw)
for n in [2, 4, 6, 9]: G(f"print {n} on a sheet", {"grid": str(n)}, n)
G("print own grid", {"grid": "own", "cols": 2, "rows": 4, "direction": "upright"}, 8)
G("print grid down with lines", {"grid": "4", "order": "down", "lines": True}, 4)
def book(o, _):
    p = job("print booklet"); on_paper(p); told(o, "sides=two-sided-short-edge")
    s = [[int(x) for x in re.findall(r"Sheet (\d)", raw(p, i))] for i in range(4)]; assert s == [[8, 1], [2, 7], [6, 3], [4, 5]], s
case("print booklet", ask({"way": "booklet"}, "print booklet"), book)
def halves(o, _):
    a = [[int(x) for x in re.findall(r"Sheet (\d)", raw(job("print booklet by hand", n), i))] for n in (1, 2) for i in range(2)]; assert a == [[8, 1], [6, 3], [2, 7], [4, 5]], a
    assert all("sides=one-sided" in s for s in o["sent"])
case("print booklet by hand", ask({"way": "booklet", "side": "front"}, "none", n=0)[:-1] + ask({"way": "booklet", "side": "back"}, "print booklet by hand", n=2), halves)
def poster(o, _):
    p = job("print poster"); on_paper(p); n = len(reader(p).pages); assert n >= 4, n
    said = [re.search(r"Page 1, row (\d) of (\d), column (\d) of (\d)", raw(p, i)) for i in range(n)]; assert all(said) and n == int(said[0][2]) * int(said[0][4]), [bool(s) for s in said]
case("print poster", ask({"way": "poster", "larger": 200, "which": "now"}, "print poster"), poster)
P("print poster leaves small pages", {"way": "poster", "larger": 90}, ALL)
def gray(o, p): assert all(max(abs(a - b) for a, b in ((r, g), (g, b))) < 5 for im in shots(p) for r, g, b in set(im.get_flattened_data()))
def colours(path):
    w = pypdf.PdfWriter(); p = w.add_blank_page(300, 400); s = DecodedStreamObject(); s.set_data(b"1 0 0 rg 0 0 100 400 re f 0 1 0 rg 100 0 100 400 re f 0 0 1 rg 200 0 100 400 re f"); p[N("/Contents")] = w._add_object(s); w.write(path)
if MAKE: colours(OUT / "colours.pdf")
case("print black and white", ask({"gray": True}, "print black and white"), lambda o, _: (told(o, "print-color-mode=monochrome"), gray(o, job("print black and white"))), file="colours.pdf")
case("print in colour", ask({}, "print in colour"), lambda o, _: must(any(r > 200 and g < 60 for r, g, b in shots(job("print in colour"))[0].get_flattened_data())), file="colours.pdf")
def pictures_(o, _):
    p = job("print as pictures"); on_paper(p); im = [i.image for q in reader(p).pages for i in q.images]
    assert [i.size for i in im] == [(827, 1169)] * 2 and not raw(p, 0).strip(), [i.size for i in im]
case("print as pictures", ask({"picture": True, "dpi": 100, "which": "some", "some": "1-2"}, "print as pictures"), pictures_)

def marked(path):
    w = pypdf.PdfWriter(clone_from=S0); p = w.pages[0]
    def rect(*r): return ArrayObject([FloatObject(v) for v in r])
    def look(data, box): f = DecodedStreamObject(); f.set_data(data); f.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Form"), N("/BBox"): rect(*box), N("/Resources"): DictionaryObject({N("/Font"): p["/Resources"]["/Font"]})}); return DictionaryObject({N("/N"): w._add_object(f)})
    note = DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Square"), N("/Rect"): rect(100, 100, 200, 160), N("/F"): NumberObject(4), N("/AP"): look(b"1 0 0 rg 0 0 100 60 re f", (0, 0, 100, 60))})
    field = DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Widget"), N("/FT"): N("/Tx"), N("/T"): TextStringObject("name"), N("/V"): TextStringObject("FILLED"), N("/DA"): TextStringObject("/Helv 12 Tf 0 g"), N("/Rect"): rect(300, 100, 420, 120), N("/F"): NumberObject(4), N("/AP"): look(b"/Tx BMC BT /F1 12 Tf 2 5 Td (FILLED) Tj ET EMC", (0, 0, 120, 20))})
    r = [w._add_object(o) for o in (note, field)]; p[N("/Annots")] = ArrayObject(r); w._root_object[N("/AcroForm")] = DictionaryObject({N("/Fields"): ArrayObject([r[1]]), N("/DA"): TextStringObject("/Helv 12 Tf 0 g")}); w.write(path)
if MAKE: marked(OUT / "marked.pdf")
for k, want in {"all": (True, True, True), "fields": (True, True, False), "page": (True, False, False), "filled": (False, True, False)}.items():
    def f(o, _, k=k, want=want):
        p = job(f"print content {k}"); t = raw(p, 0); got = ("Sheet 1" in t, "FILLED" in t, any(r > 240 and g < 20 and b < 20 for r, g, b in shots(p)[0].get_flattened_data())); assert got == want, got
    case(f"print content {k}", ask({"content": k, "which": "now"}, f"print content {k}"), f, file="marked.pdf")

def saved(o, _):
    p = str(MADE / "sheets.pdf"); assert not o["sent"]; assert len(reader(p).pages) == 4
    q = reader(p).pages[0]; assert size(p, 0)[0] > size(p, 0)[1] and q.rotation == 90, "two pages beside each other are shown upright"
case("print to a file", [["press", "print"], ["dialog", "Print"], ["set", {"printer": FILE, "paper": "a4", "way": "several", "grid": "2"}], ["ok"], ["type", str(MADE / "sheets.pdf")], ["done"], ["sent"]], saved, toast="Saved as sheets.pdf")
case("print without a printer", [["printers", []], ["press", "print"], ["dialog", "Print"], ["read"], ["choices", "printer"], ["shut"], ["printers", None]], lambda o, p: (must("No printer is set up" in o["read"][0]), must(o["choices"][0] == ["Save the sheets as a PDF"], o["choices"])))
case("print remembers how", ask({"way": "several", "grid": "9", "gray": True, "copies": 4, "which": "now", "printer": "Label maker"}, "remembers") + [["press", "print"], ["dialog", "Print"], ["fields"], ["shut"]], lambda o, p: must([o["fields"][k] for k in ("way", "grid", "gray", "copies", "which", "printer")] == ["several", "9", True, "1", "all", "Label maker"], o["fields"]))
SET = [["press", "print"], ["dialog", "Print"], ["set", {"way": "several", "grid": "6", "gray": True}], ["click", "Save settings…"], ["name", "Handouts"], ["set", {"way": "booklet", "gray": False}], ["field", "Saved settings", "Handouts"], ["fields"]]
case("print presets", SET + [["click", "Forget “Handouts”"], ["choicesof", "Saved settings"], ["shut"]], lambda o, p: (must([o["fields"][k] for k in ("way", "grid", "gray")] == ["several", "6", True], o["fields"]), must(o["choicesof"] == ["No saved settings"], o["choicesof"])))
def seen(o, p):
    a, b, c = o["previews"]; assert (a["name"], b["name"]) == ("Sheet 1 of 8", "Sheet 2 of 8") and a["h"] > a["w"] and a["dark"] > .001, a
    assert "Page 1. 8 sheets of paper." == a["say"] and "Page 2." in b["say"], (a["say"], b["say"])
    assert c["name"] == "Side 1 of 4" and c["w"] > c["h"] and "Pages 1, 8. 2 sheets of paper, printed on both sides." == c["say"], c
case("print preview", [["press", "print"], ["dialog", "Print"], ["set", {"paper": "a4"}], ["preview"], ["click", "Sheet after"], ["preview"], ["set", {"way": "booklet"}], ["click", "Sheet before"], ["preview"], ["shut"]], seen)
for name, f, why in [("no page", {"which": "some", "some": "99"}, "does not fit"), ("no copies", {"copies": ""}, "copies"), ("wide margin", {"edge": 150}, "no room|from the|less|value"), ("no size", {"size": "scale", "percent": ""}, "percent")]:
    case(f"print {name}", [["press", "print"], ["dialog", "Print"], ["set", {"paper": "a4", **f}], ["ok"]], refused=why)
case("print by shortcut", [["key", "p", ["Mod"]], ["dialog", "Print"], ["shut"]], None)

# A file may say how it wants to be printed. The person sees that, and it does not become a habit.
def asking(path, v, **more):
    w = pypdf.PdfWriter(clone_from=S0); w._root_object[N("/ViewerPreferences")] = w._add_object(pypdf.generic.DictionaryObject({N(k): x for k, x in v.items()})); w.write(path)
NUMS = lambda *n: pypdf.generic.ArrayObject([pypdf.generic.NumberObject(i) for i in n])
if MAKE: asking(OUT / "asks.pdf", {"/PrintScaling": N("/None"), "/Duplex": N("/DuplexFlipLongEdge"), "/NumCopies": pypdf.generic.NumberObject(2), "/PrintPageRange": NUMS(1, 2, 5, 5)}); asking(OUT / "rtl.pdf", {"/Direction": N("/R2L")})
KEYS = ("size", "sides", "copies", "which", "some")
def as_asked(o, _):
    b = [o["fields"][k] for k in KEYS]
    assert b == ["fit", "one", "1", "all", ""], b; assert "This file asks for: actual size, both sides, 2 copies, pages 1-2, 5." in o["read"][0], o["read"][0]
    told(o, "-n 2", "sides=two-sided-long-edge"); assert sheets(job("print as asked")) == [1, 2, 5], sheets(job("print as asked"))
case("print as the file asks", [["press", "print"], ["dialog", "Print"], ["read"], ["set", {"paper": "a4"}], ["ok"], ["done"], ["sent", [job("print as asked")]], ["open2", S0, []], ["press", "print"], ["dialog", "Print"], ["fields"], ["shut"]], as_asked, file="asks.pdf")
case("print from right to left", [["press", "print"], ["dialog", "Print"], ["set", {"way": "booklet"}], ["fields"], ["shut"]], lambda o, _: must(o["fields"]["bound"] == "right", o["fields"]), file="rtl.pdf")

def lock(path, flags):
    w = pypdf.PdfWriter(clone_from=S0); w.encrypt("", "own-1", permissions_flag=flags, algorithm="AES-256"); w.write(path)
R = pypdf.constants.UserAccessPermissions
if MAKE: lock(OUT / "noprint.pdf", R.EXTRACT); lock(OUT / "coarse.pdf", R.PRINT | R.EXTRACT)
case("print not allowed", [["press", "print"], ["rest"]], None, file="noprint.pdf", toast="does not allow printing")
def coarse(o, _):
    p = job("print coarse"); im = [i.image for i in reader(p).pages[0].images]; assert im and im[0].size[0] <= 1241 and not raw(p, 0).strip(), [i.size for i in im]
    assert "coarse picture" in o["read"][0]
case("print coarse", [["press", "print"], ["dialog", "Print"], ["read"], ["set", {"paper": "a4", "which": "now"}], ["ok"], ["done"], ["sent", [job("print coarse")]]], coarse, file="coarse.pdf")

if MAKE: other(OUT / "three.pdf", 3)
def many(o, _):
    assert [s[1] + "|" + s[3] for s in o["sent"]] == ["Office|sample.pdf", "Office|three.pdf"], o["sent"]
    assert sheets(job("print files", 1)) == [1, 2] and len(reader(job("print files", 2)).pages) == 2; on_paper(job("print files", 2)); assert "2 of 2 files sent" in o["read"][0], o["read"]
case("print files", [["press", "print-files"], ["type", f"{S0},{OUT / 'three.pdf'}"], ["dialog", "Print several"], ["set", {"paper": "a4", "which": "some", "some": "1-2"}], ["ok"], ["until", "files sent"], ["read"], ["shut"], ["sent", [job("print files", 1), job("print files", 2)]]], many)
def filed(o, _):
    d = MADE / "print-files"; assert sorted(q.name for q in d.iterdir()) == ["sample sheets.pdf", "three sheets.pdf"], list(d.iterdir()); assert not o["sent"]
    assert "is not a" in o["read"][0] or "1 of" in o["read"][0] or "2 of 3" in o["read"][0], o["read"]
if MAKE: (OUT / "broken.pdf").write_bytes(b"this is no PDF")
case("print files to a folder", [["press", "print-files"], ["type", f"{S0},{OUT / 'broken.pdf'},{OUT / 'three.pdf'}"], ["dialog", "Print several"], ["set", {"paper": "a4", "printer": FILE}], ["ok"], ["type", str(folder("print-files"))], ["until", "files saved"], ["read"], ["shut"], ["sent"]], filed)

# ---- Portfolios
if MAKE: (OUT / "notes.txt").write_bytes(b"Some notes\nof two lines"); (OUT / "table.csv").write_bytes(b"a,b\n1,2\n"); (OUT / "data.bin").write_bytes(bytes(range(256)))
MIX = ",".join([S0, str(OUT / "notes.txt"), str(OUT / "oval.png"), str(OUT / "data.bin")])
def inside(p): return [l.split(": ", 1)[1] for l in run("pdfdetach", "-list", p).splitlines()[1:]]
def content(p):
    d = Path(p).with_suffix(".d"); d.mkdir(exist_ok=True); run("pdfdetach", "-saveall", "-o", d, p); return {q.name: q.read_bytes() for q in d.iterdir()}
NEW = [["press", "portfolio-new"], ["type", MIX], ["dialog", "New portfolio"], ["set", {"title": "Plans: 2027"}], ["ok"], ["folio"]]
def made(o, p):
    assert sorted(inside(p)) == ["data.bin", "notes.txt", "oval.png", "sample.pdf"], inside(p); c = content(p); assert c["data.bin"] == bytes(range(256)) and c["sample.pdf"] == Path(S0).read_bytes()
    root = reader(p).trailer["/Root"]; assert root["/Collection"]["/Schema"], root; assert "Plans: 2027" in raw(p, 0) and reader(p).attachments["notes.txt"][0] == b"Some notes\nof two lines"
    f = o["folio"][0]; assert f["title"] == "4 files" and [r[0] for r in f["rows"]] == ["data.bin", "notes.txt", "oval.png", "sample.pdf"], f; assert all(r[1] and r[2] for r in f["rows"]), f["rows"]
case("portfolio new", NEW, made, last=True)
row = lambda name: ["hitit", "#folio tbody >> " + name]
case("portfolio preview", NEW + [row("sample.pdf"), ["folio"], row("notes.txt"), ["folio"], row("oval.png"), ["folio"], row("data.bin"), ["folio"]], lambda o, p: (must("Page 1 of 8" in o["folio"][1]["peek"] and o["folio"][1]["canvas"], o["folio"][1]), must("of two lines" in o["folio"][2]["peek"]), must(o["folio"][3]["img"] == 200, o["folio"][3]), must("no preview" in o["folio"][4]["peek"])), last=True)
case("portfolio open in a tab", NEW + [row("sample.pdf"), ["hitit", "#folio >> Open in a tab"], ["tabs"], ["folio"]], lambda o, p: (must(o["tabs"][0][-1] == "sample.pdf", o["tabs"]), must(o["folio"][1] is None), must(sheets(p) == ALL)), last=True)
case("portfolio save one", NEW + [["hitit", "#folio >> Save notes.txt"], ["type", str(MADE / "saved.txt")], ["rest"]], lambda o, p: must((MADE / "saved.txt").read_text() == "Some notes\nof two lines"), last=True)
case("portfolio save all", NEW + [["hitit", "#folio >> Save all…"], ["type", str(folder("all"))], ["done"]], lambda o, p: must(sorted(q.name for q in folder("all").iterdir()) == ["data.bin", "notes.txt", "oval.png", "sample.pdf"]), last=True, toast="4 files saved")
case("portfolio add", NEW + [["hitit", "#folio >> Add files…"], ["type", f"{OUT / 'table.csv'},{OUT / 'notes.txt'}"], ["done"], ["folio"]], lambda o, p: (must(sorted(inside(p)) == ["data.bin", "notes.txt", "notes.txt", "oval.png", "sample.pdf", "table.csv"], inside(p)), must(o["folio"][1]["title"] == "6 files")), last=True)
case("portfolio take out", NEW + [["hitit", "#folio >> Take out notes.txt"], ["folio"]], lambda o, p: (must(sorted(inside(p)) == ["data.bin", "oval.png", "sample.pdf"]), must(b"Some notes" not in Path(p).read_bytes()), must(o["folio"][1]["title"] == "3 files")), last=True)
case("portfolio describe", NEW + [["hitit", "#folio >> Describe notes.txt"], ["answer", "First thoughts"], ["done"], ["folio"]], lambda o, p: (must([r[3] for r in o["folio"][1]["rows"]] == ["", "First thoughts", "", ""], o["folio"][1]), must([a.description for a in reader(p).attachment_list if a.name == "notes.txt"] == ["First thoughts"] if hasattr(reader(p), "attachment_list") and hasattr(next(iter(reader(p).attachment_list)), "description") else True)), last=True)
case("portfolio pages", NEW + [["hitit", "#folio >> Show the pages"], ["folio"], ["press", "portfolio-show"], ["folio"]], lambda o, p: must(o["folio"][1] is None and o["folio"][2]["title"] == "4 files"), last=True)
def one_pdf(o, p): assert sheets(p)[:8] == ALL or 1 in sheets(p); t = "".join(texts(p)); assert "Some notes" in t and len(reader(p).pages) == 10 and not inside(p), (len(reader(p).pages), inside(p)); assert "data.bin" in o["toast"], o["toast"]
case("portfolio combine", NEW + [["hitit", "#folio >> Combine into one PDF…"], ["dialog", "Files to PDF"], ["ok"], ["work"], ["done"]], one_pdf, last=True)
w_ = pypdf.PdfWriter(clone_from=S0) if MAKE else None
if MAKE: w_.add_attachment("inner.txt", b"inner"); w_.write(OUT / "withfile.pdf")
case("portfolio from attachments", [["folio"], ["press", "portfolio-show"], ["folio"]], lambda o, p: (must(o["folio"][0] is None and o["folio"][1]["rows"][0][0] == "inner.txt", o["folio"]), must("/Collection" in reader(p).trailer["/Root"])), file="withfile.pdf", undo="Make portfolio")
if MAKE: w_._root_object[N("/Collection")] = DictionaryObject({N("/Type"): N("/Collection")}); w_.write(OUT / "foreign.pdf")
case("portfolio of others", [["folio"], ["press", "portfolio-show"], ["folio"]], lambda o, p: (must(o["folio"][0]["title"] == "1 file" and o["folio"][1] is None), must("/Collection" not in reader(p).trailer["/Root"] and inside(p) == ["inner.txt"])), file="foreign.pdf")
case("portfolio without files", [["press", "portfolio-show"], ["rest"]], None, toast="No files are attached")

# ---- A message with the file
def letter(name): return email.message_from_bytes((MADE / f"{name}.eml").read_bytes(), policy=email.policy.default)
def L(name, f, check, **kw): case(name, [["press", "send-mail"], ["dialog", "Send by email"], ["read"], ["set", f], ["ok"], ["done"], ["drafted", str(MADE / f"{name}.eml")]], check, toast="opens in your mail program", **kw)
def enclosed(name, want, subject):
    def f(o, _):
        m = letter(name); assert m["X-Unsent"] == "1" and m["Subject"] == subject and m["To"] is None, dict(m); a = list(m.iter_attachments()); assert [x.get_filename() for x in a] == ["sample.pdf"] and a[0].get_content_type() == "application/pdf"
        q = MADE / f"{name}.pdf"; q.write_bytes(a[0].get_content()); assert sheets(str(q)) == want, sheets(str(q)); assert "Nothing is sent before" in o["read"][0]
    return f
L("mail all", {}, enclosed("mail all", ALL, "sample")); L("mail some", {"which": "some", "some": "2, 5", "subject": "Zwölf Größen – 報告"}, enclosed("mail some", [2, 5], "Zwölf Größen – 報告"))
case("mail with changes", [["run", "rotate_pages", {"pages": [0], "turns": 1}], ["press", "send-mail"], ["dialog", "Send by email"], ["ok"], ["done"], ["drafted", str(MADE / "changed.eml")]], lambda o, p: must(pypdf.PdfReader(io.BytesIO(next(letter("changed").iter_attachments()).get_content())).pages[0].rotation == 90))

# ---- The structure as XML
def X(name, *more): return [["press", "to-xml"], ["dialog", "To XML"], *more, ["ok"], ["work"], ["type", str(folder(name) / "out.xml")], ["work"], ["done"]]
def xml(name, tags, want, gone=()):
    import xml.etree.ElementTree as ET
    def f(o, p):
        r = ET.parse(folder(name) / "out.xml").getroot(); t = " ".join("".join(r.itertext()).split()); assert r.tag == "document" and r.get("structure") == tags and not o["changed"], r.attrib
        for w in want: assert w in t, (w, t[:400])
        for w in gone: assert w not in t, (w, t[:400])
        return r
    return f
def outline(o, p): r = xml("xml1", "guessed", [f"Sheet {i}" for i in ALL])(o, p); assert r.get("pages") == "8" and {e.get("page") for e in r.find("content").iter() if e.get("page")} == {str(i) for i in ALL}
case("xml all pages", X("xml1"), outline, toast="Saved as out.xml")
case("xml some pages", X("xml2", ["set", {"which": "some"}], ["set", {"some": "2, 5"}]), xml("xml2", "guessed", ["Sheet 2", "Sheet 5"], ["Sheet 1", "Sheet 3"]), toast="Saved as out.xml")
def with_tags(path):
    w = pypdf.PdfWriter(clone_from=S0); [w.remove_page(w.pages[-1]) for _ in range(7)]; pg = w.pages[0]; D = pypdf.generic.DictionaryObject; A = pypdf.generic.ArrayObject; I = pypdf.generic.NumberObject
    s = pypdf.generic.DecodedStreamObject(); s.set_data(b"/H1 <</MCID 0>> BDC BT /F1 20 Tf 72 700 Td (Tea & cake) Tj ET EMC /P <</MCID 1>> BDC BT /F1 12 Tf 72 660 Td (For two) Tj ET EMC"); pg[N("/Contents")] = w._add_object(s)
    root = D({N("/Type"): N("/StructTreeRoot")}); r = w._add_object(root)
    root[N("/K")] = A([w._add_object(D({N("/S"): N(k), N("/P"): r, N("/Pg"): pg.indirect_reference, N("/K"): I(i)})) for i, k in enumerate(["/H1", "/P"])])
    w._root_object[N("/StructTreeRoot")] = r; w.write(path)
with_tags(OUT / "structured.pdf")
def by_tags(o, p): c = xml("xml3", "tags", ["Tea & cake", "For two"])(o, p).find("content"); assert [(e.tag, e.text) for e in c] == [("H1", "Tea & cake"), ("P", "For two")], [(e.tag, e.text) for e in c]
case("xml of a file with tags", X("xml3"), by_tags, file="structured.pdf", toast="Saved as out.xml")

# ---- A page of the web. It comes from the test server itself, and is loaded by the web view of the system.
def W(name, f, check, *more, **kw): case(name, [["press", "web-page"], ["dialog", "PDF from a web page"], ["set", f], ["here", "/test/web/page.html"], ["ok"], ["dialog", "This address is in your own network"], ["read"], ["click", "Open It"], ["dialog", "PDF from a web page"], ["work"], ["done"], ["tabs"], *more], check, last=True, **kw)
def links(p): return [a.get_object()["/A"]["/URI"] for q in reader(p).pages for a in q.get("/Annots", []) if "/URI" in a.get_object().get("/A", {})]
def red(p): return sum(1 for im in shots(p) for r, g, b in im.get_flattened_data() if r > 220 and g < 60 and b < 60)
def web(paper, keep=True, box=True):
    def f(o, p):
        t = " ".join("".join(texts(p)).split()); assert "A page of the web" in t and "The end of the page." in t, t[:300]
        assert "The command was reached" not in t and ("The command was refused." in t or "There is no command." in t), t[:300]
        w, h = size(p, 0); assert near(w, paper[0], 1.5) and near(h, paper[1], 1.5), (w, h); assert len(reader(p).pages) >= 2
        got = links(p); assert ("https://example.com/garden" in got) == keep, got
        assert (red(p) > 50) == box, red(p); assert o["tabs"][0][-1] == "Garden plans 2027.pdf", o["tabs"]; assert "127.0.0.1" in o["read"][0]
    return f
W("web a4", {"paper": "a4", "turned": False}, web(A4)); W("web letter sideways", {"paper": "letter", "turned": True}, web((792, 612)))
W("web no links", {"paper": "a4", "links": "drop"}, web(A4, keep=False)); W("web no colours", {"paper": "a4", "background": False}, web(A4, box=False))
def margin(o, p):
    im = shots(p, 72)[0]; box = ImageChops.difference(im, Image.new("RGB", im.size, "white")).getbbox(); assert near(box[0], 40 * MM, 4) and box[1] >= 40 * MM - 3, box
W("web margin", {"paper": "a4", "margin": 40}, margin)
case("web own network refused", [["press", "web-page"], ["dialog", "PDF from"], ["here", "/test/web/page.html"], ["ok"], ["dialog", "This address"], ["click", "Cancel"], ["done"], ["tabs"]], lambda o, p: must(o["tabs"] == [["sample.pdf"]], o["tabs"]))
for name, url, why in [("file", "file:///etc/passwd", "http or https"), ("script", "javascript:alert(1)", "address of a web page|http or https"), ("password", "https://a:b@example.com/", "name or password")]:
    case(f"web {name}", [["press", "web-page"], ["dialog", "PDF from"], ["set", {"url": url}], ["ok"], ["rest"]], None, toast=why)
case("web nobody there", [["press", "web-page"], ["dialog", "PDF from"], ["set", {"url": "http://127.0.0.1:9/"}], ["ok"], ["dialog", "This address"], ["click", "Open It"], ["dialog", "PDF from a web page"], ["work"], ["done"]], None, toast="does not answer")
case("web empty", [["press", "web-page"], ["dialog", "PDF from"], ["ok"]], refused="Type the address")

main()
