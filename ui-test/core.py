"""Opening, saving, passwords, combining, finding, redacting, forms, comments and signatures, with a real mouse and keyboard."""
from common import *
FRESH = sys.argv[1:] == []
S0 = str(OUT / "sample.pdf")
if FRESH:
    sample(S0)
    pictures()
def work(name):
    """A copy that a case may write over."""
    p = OUT / f"work-{name}.pdf"
    if FRESH: shutil.copy(S0, p)
    return p.name
def made(case_name, f): return str(folder(case_name) / f)
def see(o, k=-1): return o["see"][k]
def crypt(path): return pypdf.PdfReader(path)
def annots(path, i=0): return [a.get_object() for a in reader(path).pages[i].get("/Annots", [])]
def words(path, i=0): return " ".join(raw(path, i).split())
LINE = "Plain words on this sheet stay as they are."

# ---- Opening, saving and closing
case("open", [["see"]], lambda o, p: must(see(o)["tabs"] == ["Start", "sample.pdf*"] and see(o)["count"] == 8 and see(o)["title"].startswith("sample.pdf") and not see(o)["dirty"], see(o)["tabs"]))
case("open two and the same again", [["open", str(SAMPLES / "report.pdf")], ["see"], ["open", S0], ["see"]], lambda o, p: must(see(o, 0)["tabs"] == ["Start", "sample.pdf", "report.pdf*"] and see(o)["tabs"] == ["Start", "sample.pdf*", "report.pdf"], [s["tabs"] for s in o["see"]]))
case("open by its button", [["press", "open"], ["type", str(SAMPLES / "report.pdf")], ["rest"], ["see"]], lambda o, p: must(see(o)["name"] == "report.pdf"))
case("open a missing file", [["open", str(OUT / "gone.pdf")], ["see"]], lambda o, p: must("gone.pdf" in see(o)["toast"] and see(o)["name"] == "sample.pdf", see(o)["toast"]))
case("open what is no pdf", [["open", str(OUT / "green.jpg")], ["read"], ["key", "Escape"], ["see"]], lambda o, p: must(o["read"][0].startswith("Files to PDF") and see(o)["name"] == "sample.pdf", o["read"]))
def saved_as(o, p):
    f = made("a1", "New name.pdf"); s = see(o)
    must(s["name"] == "New name.pdf" and not s["dirty"] and see(o, 0)["dirty"], (s["name"], s["dirty"]))
    assert reader(f).pages[0].rotation == 90 and reader(S0).pages[0].rotation == 0
case("save as", [["press", "rotate-right"], ["see"], ["press", "save-as"], ["type", made("a1", "New name.pdf")], ["rest"], ["see"]], saved_as)
f = work("save")
case("save", [["press", "rotate-right"], ["rest"], ["press", "save"], ["see"]], lambda o, p: must(not see(o)["dirty"] and pypdf.PdfReader(OUT / "work-save.pdf").pages[0].rotation == 90), file=f, before=[["rest"]])
f = work("key")
case("save by key", [["press", "rotate-right"], ["key", "s", ["Mod"]], ["see"]], lambda o, p: must(not see(o)["dirty"] and pypdf.PdfReader(OUT / "work-key.pdf").pages[0].rotation == 90), file=f, before=[["rest"]])
case("close without changes", [["press", "close"], ["rest"], ["see"]], lambda o, p: must(see(o)["tabs"] == ["Start*"] and see(o)["dialog"] == "", see(o)["tabs"]))
f = work("drop")
case("close and drop changes", [["press", "rotate-right"], ["close"], ["dialog", "Save the changes"], ["click", "Don’t Save"], ["rest"], ["see"]], lambda o, p: must(see(o)["tabs"] == ["Start*"] and pypdf.PdfReader(OUT / "work-drop.pdf").pages[0].rotation == 0), file=f)
f = work("stay")
case("close and stay", [["press", "rotate-right"], ["close"], ["dialog", "Save the changes"], ["click", "Cancel"], ["rest"], ["see"]], lambda o, p: must(see(o)["dirty"] and see(o)["name"] == "work-stay.pdf"), file=f)
f = work("keep")
case("close and save", [["press", "rotate-right"], ["close"], ["dialog", "Save the changes"], ["click", "Save"], ["rest"], ["see"]], lambda o, p: must(see(o)["tabs"] == ["Start*"] and pypdf.PdfReader(OUT / "work-keep.pdf").pages[0].rotation == 90), file=f)
case("undo while the buttons are drawn anew", [["press", "rotate-right"], ["press", "rotate-right"], ["slowpress", "Undo"], ["see"], ["slowpress", "Undo"], ["see"], ["slowpress", "Redo"], ["see"], ["slowpress", "Redo"], ["see"]],
     lambda o, p: must(all(o["anew"]) and [bool(s["undo"]) for s in o["see"]] == [True, False, True, True] and [bool(s["redo"]) for s in o["see"]] == [True, True, True, False], (o["anew"], [(s["undo"], s["redo"]) for s in o["see"]])), changes=2)
case("undo and redo by button and key", [["press", "rotate-right"], ["press", "rotate-right"], ["hitit", "Undo"], ["see"], ["key", "z", ["Mod"]], ["see"], ["key", "z", ["Mod", "Shift"]], ["hitit", "Redo"], ["see"]], lambda o, p: must(see(o, 1)["undo"] is None and see(o, 0)["redo"] and see(o)["redo"] is None and reader(p).pages[0].rotation == 180, [(s["undo"], s["redo"]) for s in o["see"]]), changes=2)

# ---- Passwords
case("open a locked file", [["see"]], lambda o, p: must(see(o)["tabs"][-1] == "locked-aes256.pdf*#", see(o)["tabs"]), file="locked-aes256.pdf", password="reader")
case("open a locked file with a wrong password first", [["see"]], lambda o, p: must(see(o)["name"] == "locked-aes128.pdf"), file="sample.pdf", before=[["open2", str(SAMPLES / "locked-aes128.pdf"), ["wrong", "reader"]]])
def locked(o, p):
    r = crypt(p); assert r.is_encrypted and not r.decrypt("no") and r.decrypt("test-pw"); assert "AES" in str(run("pdfinfo", "-upw", "test-pw", p)), run("pdfinfo", "-upw", "test-pw", p)
PW = lambda a, b: [["press", "password"], ["dialog", "Protect"], ["set", {"New password": a, "The same password again": b}], ["click", "Set Password"]]
case("password set", PW("test-pw", "test-pw") + [["rest"], ["see"]], lambda o, p: (locked(o, p), must(see(o)["tabs"][-1].endswith("#") or "!" in see(o)["tabs"][-1])), free=True)
case("password not the same", PW("test-pw", "other") + [["read"], ["click", "Cancel"]], lambda o, p: must("not the same" in o["read"][0] and not o["changed"], o["read"]))
case("password empty", PW("", "") + [["read"], ["click", "Cancel"]], lambda o, p: must("Type a password first" in o["read"][0] and not o["changed"], o["read"]))
case("password removed", [["press", "password"], ["dialog", "Change or remove"], ["click", "Remove Password"], ["rest"]], lambda o, p: must(not crypt(p).is_encrypted and "Invoice" in raw(p, 0)), file="locked-aes256.pdf", password="reader")
case("password changed", [["press", "password"], ["dialog", "Change or remove"], ["set", {"New password": "test-pw", "The same password again": "test-pw"}], ["click", "Set Password"], ["rest"]], lambda o, p: (locked(o, p), must(not crypt(p).decrypt("reader"), "the old one still opens it")), file="locked-aes256.pdf", password="reader")
case("restricted file", [["see"], ["press", "rotate-right"], ["see"]], lambda o, p: must("does not allow changes" in see(o, 0)["notice"] and see(o)["toast"] and not o["changed"], (see(o)["notice"], see(o)["toast"])), file="restricted.pdf")
case("restricted file unlocked", [["hitit", "Enter owner’s password…"], ["passw", "wrong"], ["read"], ["passw", "author"], ["rest"], ["press", "rotate-right"], ["see"]], lambda o, p: must("not the owner" in o["read"][0] and see(o)["notice"] == "" and see(o)["dirty"], (o["read"], see(o)["notice"])), file="restricted.pdf", last=True)

# ---- Making one PDF
O3 = str(OUT / "other3.pdf"); other(O3, 3)
def combined(want): return lambda o, p: must(sheets(p) == want or [w for w in want if w] == [s for s in sheets(p) if s], sheets(p))
case("combine", [["press", "combine"], ["type", f"{S0}, {O3}"], ["dialog", "Combine"], ["click", "Combine"], ["rest"], ["see"]], lambda o, p: must(len(reader(p).pages) == 11 and sheets(p)[:8] == list(range(1, 9)) and see(o)["path"] is None and see(o)["name"] != "sample.pdf", (sheets(p), see(o)["name"])), last=True)
case("combine moved up", [["press", "combine"], ["type", f"{S0}, {O3}"], ["dialog", "Combine"], ["hitit", "[aria-label='Move up']", 1], ["click", "Combine"], ["rest"]], lambda o, p: must(sheets(p)[3:] == list(range(1, 9)), sheets(p)), last=True)
case("combine moved down", [["press", "combine"], ["type", f"{S0}, {O3}"], ["dialog", "Combine"], ["hitit", "[aria-label='Move down']", 0], ["click", "Combine"], ["rest"]], lambda o, p: must(sheets(p)[3:] == list(range(1, 9)), sheets(p)), last=True)
case("combine left out", [["press", "combine"], ["type", f"{S0}, {O3}"], ["dialog", "Combine"], ["hitit", "[aria-label='Leave out']", 0], ["click", "Combine"], ["rest"]], lambda o, p: must(len(reader(p).pages) == 3), last=True)
case("combine more", [["press", "combine"], ["type", O3], ["dialog", "Combine"], ["click", "Add more…"], ["type", S0], ["click", "Combine"], ["rest"]], lambda o, p: must(sheets(p)[3:] == list(range(1, 9)), sheets(p)), last=True)
case("combine cancelled", [["press", "combine"], ["type", S0], ["dialog", "Combine"], ["click", "Cancel"], ["rest"], ["see"]], lambda o, p: must(len(see(o)["tabs"]) == 2 and not o["changed"]))
def two_pictures(o, p):
    a, b = shots(p); assert a.getpixel((a.width // 2, a.height // 2)) == (0, 0, 255), a.getpixel((a.width // 2, a.height // 2))
    r, g, bb = b.getpixel((b.width // 2, b.height // 2)); assert g > 140 and r < 25 and bb < 25, (r, g, bb)
case("pictures to pdf", [["press", "pictures"], ["type", f"{OUT / 'oval.png'}, {OUT / 'green.jpg'}"], ["dialog", "Pictures"], ["click", "Make PDF"], ["rest"]], two_pictures, last=True)
case("pictures to pdf turned round", [["press", "pictures"], ["type", f"{OUT / 'green.jpg'}, {OUT / 'oval.png'}"], ["dialog", "Pictures"], ["hitit", "[aria-label='Move up']", 1], ["click", "Make PDF"], ["rest"]], two_pictures, last=True)

# ---- Saving in another form
def page_png(o, p):
    i = Image.open(made("x2", "p.png")).convert("RGB"); assert abs(i.width / i.height - 792 / 612) < .01, i.size
    assert i.getpixel((int(i.width * 300 / 792), int(i.height * 306 / 612))) == (217, 217, 217), i.getpixel((int(i.width * 300 / 792), int(i.height * 306 / 612)))
case("page as picture", [["goto", 2], ["press", "export-png"], ["type", made("x2", "p.png")], ["rest"]], page_png, toast="Saved as p.png")

# ---- Finding and replacing
FIND = lambda t: [["press", "find"], ["write", t], ["pause", 300]]
def counted(o, k): m = re.search(r"(\d+) of (\d+)|Nothing found", see(o, k)["side"]); return m and m[0]
case("find", FIND("sheet") + [["see"], ["key", "Enter"], ["see"], ["key", "Enter", ["Shift"]], ["key", "Enter", ["Shift"]], ["see"], ["hitit", "#side >> Next match"], ["see"]], lambda o, p: must([counted(o, k) for k in range(4)] == ["1 of 16", "2 of 16", "16 of 16", "1 of 16"] and see(o, 2)["page"] == 7, [counted(o, k) for k in range(4)]))
# Opening the search again shows the last words, but the page stays until something is asked for.
case("find again stays on the page", FIND("Sheet 4") + [["see"], ["hitit", "First page"], ["see"], ["hitit", "#strip >> Pages"], ["press", "find"], ["pause", 300], ["see"], ["write", "sheet"], ["pause", 300], ["see"]],
     lambda o, p: must([see(o, k)["page"] for k in range(4)] == [3, 0, 0, 0] and counted(o, 3) == "1 of 16", [(see(o, k)["page"], counted(o, k)) for k in range(4)]))
case("find nothing", FIND("zebra") + [["see"]], lambda o, p: must(counted(o, 0) == "Nothing found", see(o)["side"]))
case("find other capitals", FIND("PLAIN WORDS") + [["see"]], lambda o, p: must(counted(o, 0) == "1 of 8", see(o)["side"]))
case("find by key next and back", FIND("Plain") + [["key", "g", ["Mod"]], ["see"], ["key", "g", ["Mod", "Shift"]], ["see"]], lambda o, p: must([counted(o, 0), counted(o, 1)] == ["2 of 8", "1 of 8"]))
case("find jumps to a match in the list", FIND("Plain") + [["hitit", "#side .item", 4], ["see"]], lambda o, p: must(see(o)["page"] == 4 and counted(o, 0) == "5 of 8", (see(o)["page"], counted(o, 0))))
WITH = lambda t: [["hitit", "[aria-label='Replace with']"], ["key", "a", ["Mod"]], ["write", t]]
case("replace one", FIND("Plain") + WITH("Simple") + [["hitit", "#side >> Replace"], ["see"]], lambda o, p: must("Simple words" in raw(p, 0) and "Plain" not in raw(p, 0) and all("Plain words" in raw(p, i) for i in range(1, 8)) and counted(o, 0) == "1 of 7", (raw(p, 0), counted(o, 0))))
case("replace all", FIND("Plain words") + WITH("New text") + [["hitit", "#side >> Replace all"], ["see"]], lambda o, p: must(all("New text on this sheet stay as they are." in raw(p, i) and f"Sheet {i+1}" in raw(p, i) and "Plain" not in raw(p, i) for i in range(8)), [raw(p, i) for i in range(8)]), toast="8 matches replaced")
case("replace all with nothing", FIND(" as they are") + [["hitit", "[aria-label='Replace with']"], ["key", "a", ["Mod"]], ["key", "Backspace"], ["hitit", "#side >> Replace all"]], lambda o, p: must(all("sheet stay." in raw(p, i) for i in range(8)), raw(p, 0)), toast="8 matches replaced")
case("replace all with something longer that holds the word", FIND("Plain") + WITH("Plain and Plain") + [["hitit", "#side >> Replace all"]], lambda o, p: must(all(raw(p, i).count("Plain") == 2 for i in range(8)), raw(p, 0)), toast="8 matches replaced")

# ---- Taking content out for good
def everything(path):
    r = pypdf.PdfReader(path); out = b""
    for k in range(1, len(r.xref_objStm) + max(r.xref.get(0, {0: 0}), default=0) + 2):
        try: x = pypdf.generic.IndirectObject(k, 0, r).get_object()
        except Exception: continue
        if hasattr(x, "get_data"):
            try: out += x.get_data()
            except Exception: pass
    return out
RED = [["press", "redact"]]; GO = [["panelclick", "Apply redaction…"], ["dialog", "Remove what is under"], ["click", "Remove Permanently"], ["rest"]]
def redacted(gone, kept, box, page=0):
    def f(o, p):
        t = words(p, page); assert gone not in t and all(k in t for k in kept), t
        m = Mark(shots(S0, 72)[page], shots(p, 72)[page], 72); assert all(near(a, b, 1.6) for a, b in zip(m.box, box)), m.box
        x, y = (box[0] + box[2]) / 2, (box[1] + box[3]) / 2; assert shots(p, 72)[page].getpixel((int(x), int(y))) == (0, 0, 0)
        same_but(o, p, page)
    return f
def same_but(o, p, *pages):
    for i, (a, b) in enumerate(zip(shots(S0), shots(p))):
        if i not in pages: assert ImageChops.difference(a, b).getbbox() is None, f"page {i+1} changed too"
case("redact a word", RED + [["drag", 0, [98, 252], [130, 265.5]]] + GO, redacted("words", ["Sheet 1", "Plain", "on this sheet stay as they are."], (98, 252, 130, 265.5)), toast="Redacted")
case("redact a whole line", RED + [["drag", 0, [70, 251], [290, 266]]] + GO, redacted("Plain", ["Sheet 1"], (70, 251, 290, 266)), toast="Redacted")
case("redact on a turned page", RED + [["drag", 3, [300, 60], [430, 260]]] + GO, lambda o, p: (same_but(o, p, 3), must(size(p, 3) == size(S0, 3))), toast="Redacted")
case("redact two places at once", RED + [["drag", 0, [70, 251], [290, 266]], ["drag", 1, [70, 220], [200, 244]], ["see"]] + GO, lambda o, p: must("Plain" not in raw(p, 0) and "Sheet 1" in raw(p, 0) and "Sheet" not in raw(p, 1) and "Plain" in raw(p, 1) and "2 areas marked" in see(o)["status_hint"], (raw(p, 0), raw(p, 1))), toast="Redacted")
def half_picture(o, p):
    a = shots(p, 72)[0]; assert a.getpixel((250, 400)) == (0, 0, 0) and a.getpixel((350, 400)) == (217, 217, 217)
case("redact half of a shape", RED + [["drag", 0, [190, 330], [300, 470]]] + GO, half_picture, toast="Redacted")
case("redact cancelled", RED + [["drag", 0, [98, 252], [130, 265.5]], ["panelclick", "Apply redaction…"], ["dialog", "Remove what is under"], ["click", "Cancel"], ["rest"]], lambda o, p: must(not o["changed"]))
case("redact marks cleared", RED + [["drag", 0, [98, 252], [130, 265.5]], ["see"], ["panelclick", "Clear marks"], ["see"]], lambda o, p: must("1 area marked" in see(o, 0)["status_hint"] and "marked." not in see(o)["status_hint"] and not o["changed"], see(o)["status_hint"]))
case("redact mark deleted by key", RED + [["drag", 0, [98, 252], [130, 265.5]], ["tap", 0, [114, 258]], ["key", "Delete"], ["see"]], lambda o, p: must("marked." not in see(o)["status_hint"], see(o)["status_hint"]))
case("redact mark moved", RED + [["drag", 0, [98, 292], [130, 305.5]], ["drag", 0, [114, 298], [114, 258]]] + GO, redacted("words", ["Sheet 1", "Plain", "on this sheet"], (98, 252, 130, 265.5)), toast="Redacted")
case("redact selected text", [["drag", 0, [99, 259], [164, 259]], ["hitit", ".selection-bar >> Redact"], ["see"]] + GO, lambda o, p: must(words(p, 0).replace("Sheet 1", "").split()[0] == "Plain" and "words" not in raw(p, 0) and "sheet stay as they are." in words(p, 0), words(p, 0)), toast="Redacted")
case("redacted text is nowhere in the file", RED + [["drag", 0, [70, 251], [290, 266]]] + GO + [["press", "save-as"], ["type", made("r1", "r.pdf")], ["rest"]], lambda o, p: must(everything(made("r1", "r.pdf")).count(b"Plain words") == 7 == everything(S0).count(b"Plain words") - 1, (everything(made("r1", "r.pdf")).count(b"Plain words"), everything(S0).count(b"Plain words"))), toast="Redacted|Saved")

# ---- Copying text
case("copy text by button", [["drag", 0, [73, 259], [164, 259]], ["see"], ["hitit", ".selection-bar >> Copy"], ["clip"]], lambda o, p: must(o["clip"].strip() == "Plain words on this" and "Highlight" in see(o)["bar"], o["clip"]))
case("copy text by key", [["drag", 0, [73, 259], [164, 259]], ["key", "c", ["Mod"]], ["clip"]], lambda o, p: must(o["clip"].strip() == "Plain words on this", o["clip"]))
case("copy two lines", [["drag", 0, [73, 233], [277, 260]], ["key", "c", ["Mod"]], ["clip"]], lambda o, p: must(o["clip"].split("\n")[0].strip() == "Sheet 1" and o["clip"].strip().endswith("they are."), repr(o["clip"])))

# ---- Filling in forms
FORM = "form.pdf"; H = 791.968
def spot(x0, y0, x1, y1): return [(x0 + x1) / 2, H - (y0 + y1) / 2]
def value(p, name):
    for a in annots(p):
        if a.get("/T") == name: return a.get("/V"), a.get("/AS")
def shown(p, box, dpi=72):
    # Poppler for Windows has no font for the tick.
    if os.name == "nt": return True
    a, b = shots(str(SAMPLES / FORM), dpi)[0], shots(p, dpi)[0]; x0, y0, x1, y1 = box; return ImageChops.difference(a, b).crop((int(x0), int(H - y1), int(x1) + 1, int(H - y0) + 1)).getbbox() is not None
case("form text", [["tap", 0, spot(59, 660, 576, 674)], ["write", "Ada Example"], ["key", "Enter"]], lambda o, p: (must(value(p, "f1_01[0]")[0] == "Ada Example", value(p, "f1_01[0]")), must("Ada Example" in run("pdftotext", p, "-"), "not drawn")), file=FORM)
case("form tab to the next field", [["tap", 0, spot(59, 660, 576, 674)], ["write", "One"], ["key", "Tab"], ["write", "Two"], ["key", "Tab"]], lambda o, p: must((value(p, "f1_01[0]")[0], value(p, "f1_02[0]")[0]) == ("One", "Two"), (value(p, "f1_01[0]"), value(p, "f1_02[0]"))), file=FORM, changes=2)
case("form tick and untick", [["tap", 0, spot(73, 604, 81, 612)], ["see"]], lambda o, p: must(annots(p)[2].get("/AS") == "/1" and shown(p, (73, 604, 81, 612)), annots(p)[2].get("/AS")), file=FORM)
case("form tick another", [["tap", 0, spot(73, 604, 81, 612)], ["tap", 0, spot(180, 604, 188, 612)]], lambda o, p: must([a.get("/AS") for a in annots(p) if str(a.get("/T")).startswith("c1_1")][1] == "/2" and shown(p, (180, 604, 188, 612)), [a.get("/AS") for a in annots(p)]), file=FORM, changes=2)
case("form unticked", [["tap", 0, spot(73, 604, 81, 612)], ["tap", 0, spot(73, 604, 81, 612)]], lambda o, p: must(annots(p)[2].get("/AS") in ("/Off", None) and (os.name == "nt" or not shown(p, (73, 604, 81, 612))), annots(p)[2].get("/AS")), file=FORM, changes=2)
case("form longest text", [["tap", 0, spot(418, 396, 461, 420)], ["write", "12345"], ["key", "Enter"]], lambda o, p: must(value(p, "f1_11[0]")[0] == "123", value(p, "f1_11[0]")), file=FORM)
case("form escape keeps the old value", [["tap", 0, spot(59, 660, 576, 674)], ["write", "Gone"], ["key", "Escape"]], lambda o, p: must(not o["changed"], "changed"), file=FORM)
case("form other letters", [["tap", 0, spot(59, 660, 576, 674)], ["write", "Zoë Łukasz Пётр"], ["key", "Enter"]], lambda o, p: must(value(p, "f1_01[0]")[0] == "Zoë Łukasz Пётр" and "Пётр" in run("pdftotext", p, "-"), (value(p, "f1_01[0]"), run("pdftotext", p, "-")[:0])), file=FORM)

# ---- Comments
RGB = lambda a: tuple(round(float(v) * 255) for v in a["/C"])
def one(o, p, kind, color=None, width=None, box=None, i=0, by=2):
    l = annots(p, i); assert len(l) == 1, [a["/Subtype"] for a in l]
    a = l[0]; assert a["/Subtype"] == kind, a["/Subtype"]
    if color: assert all(abs(x - y) <= 1 for x, y in zip(RGB(a), color)), RGB(a)
    if width is not None: assert near(float(a["/BS"]["/W"] if "/BS" in a else a["/Border"][2]), width, .01), a.get("/BS")
    m = Mark(shots(S0, 72)[i], shots(p, 72)[i], 72); assert m.box, "not drawn"
    if box: assert all(near(x, y, by) for x, y in zip(m.box, box)), m.box
    same_but(o, p, i); return a
for k, sub in {"highlight": "/Highlight", "underline": "/Underline", "strikeout": "/StrikeOut"}.items():
    case(f"note {k} from the selection", [["drag", 0, [73, 259], [164, 259]], ["hitit", ".selection-bar >> " + {"strikeout": "Strike out"}.get(k, k.capitalize())]], lambda o, p, sub=sub: one(o, p, sub, box=None if sub != "/Highlight" else (72, 252, 164.5, 265), by=2.6))
    case(f"note {k} with the tool and a colour", [["press", f"mark-{k}"], ["panel", "Colour", "#00aa55"], ["drag", 0, [73, 259], [164, 259]]], lambda o, p, sub=sub: one(o, p, sub, (0, 170, 85)))
    case(f"note {k} on a turned page", [["press", f"mark-{k}"], ["dragtext", 3, "Plain", "this"]], lambda o, p, sub=sub: one(o, p, sub, i=3))
def quad(a): q = [float(v) for v in a["/QuadPoints"]]; return len(q) // 8
case("note highlight over two lines", [["press", "mark-highlight"], ["drag", 0, [73, 233], [277, 260]]], lambda o, p: must(quad(one(o, p, "/Highlight")) == 2))
W = [["panel", "Line width", "4"], ["panel", "Colour", "#0044cc"]]
case("note rectangle", [["press", "mark-square"], *W, ["drag", 0, [100, 500], [220, 560]]], lambda o, p: one(o, p, "/Square", (0, 68, 204), 4, (98, 498, 222, 562), by=2.5))
case("note ellipse", [["press", "mark-circle"], *W, ["drag", 0, [100, 500], [220, 560]]], lambda o, p: one(o, p, "/Circle", (0, 68, 204), 4, (98, 498, 222, 562), by=2.5))
case("note rectangle drawn backwards", [["press", "mark-square"], *W, ["drag", 0, [220, 560], [100, 500]]], lambda o, p: one(o, p, "/Square", (0, 68, 204), 4, (98, 498, 222, 562), by=2.5))
case("note square with shift", [["press", "mark-square"], *W, ["drag", 0, [100, 500], [220, 540], ["Shift"]]], lambda o, p: one(o, p, "/Square", box=(98, 498, 222, 622), by=2.5))
case("note line", [["press", "mark-line"], *W, ["drag", 0, [100, 500], [220, 560]]], lambda o, p: must([str(x) for x in one(o, p, "/Line", (0, 68, 204), 4, (98, 498, 222, 562), by=2.5)["/LE"]] == ["/None", "/None"]))
case("note straight line with shift", [["press", "mark-line"], *W, ["drag", 0, [100, 500], [220, 512], ["Shift"]]], lambda o, p: one(o, p, "/Line", box=(98, 498, 222, 502), by=2.5))
def arrow(o, p):
    a = one(o, p, "/Line", (0, 68, 204), 4); assert str(a["/LE"][1]) == "/OpenArrow"; m = Mark(shots(S0, 72)[0], shots(p, 72)[0], 72); assert m.box[2] < 226 and m.box[3] - m.box[1] > 12, m.box
case("note arrow", [["press", "mark-arrow"], *W, ["drag", 0, [100, 520], [220, 520]]], arrow)
case("note pen", [["press", "mark-pen"], *W, ["drag", 0, [100, 500], [220, 560]]], lambda o, p: one(o, p, "/Ink", (0, 68, 204), 4, (98, 498, 222, 562), by=2.5))
for w in ("0.5", "30"): case(f"note line width {w}", [["press", "mark-line"], ["panel", "Line width", w], ["drag", 0, [100, 520], [220, 520]]], lambda o, p, w=w: one(o, p, "/Line", width=float(w)))
NOTE = [["press", "mark-note"], ["panel", "Colour", "#ff8800"], ["tap", 0, [400, 150]], ["write", "Look here"], ["hitit", ".card .primary"]]
case("note text", NOTE, lambda o, p: must(one(o, p, "/Text", (255, 136, 0))["/Contents"] == "Look here"))
case("note by its key", NOTE[:-1] + [["key", "Enter", ["Mod"]]], lambda o, p: must(one(o, p, "/Text")["/Contents"] == "Look here"))
case("note thrown away", NOTE[:-1] + [["hitit", ".card >> Cancel"]], lambda o, p: must(not o["changed"]))
case("note at the very edge", [["press", "mark-note"], ["tap", 0, [609, 789]], ["write", "Edge"], ["hitit", ".card .primary"]], lambda o, p: must(float(one(o, p, "/Text")["/Rect"][2]) <= 612.5, annots(p)[0]["/Rect"]))
PICK = [["press", "select"], ["tap", 0, [410, 160]]]
case("note changed", PICK + [["key", "a", ["Mod"]], ["write", "Better words"], ["hitit", ".card .primary"]], lambda o, p: must(annots(p)[0]["/Contents"] == "Better words", annots(p)[0]["/Contents"]), before=NOTE)
case("note deleted by button", PICK + [["hitit", ".card >> Delete"]], lambda o, p: must(not annots(p)), before=NOTE)
SQ = [["press", "mark-square"], *W, ["drag", 0, [100, 500], [220, 560]], ["press", "select"]]
case("note moved with the mouse", [["tap", 0, [160, 530]], ["drag", 0, [160, 530], [210, 600]]], lambda o, p: one(o, p, "/Square", (0, 68, 204), 4, (148, 568, 272, 632), by=2.5), before=SQ)
case("note moved by arrow keys", [["tap", 0, [160, 530]], ["key", "ArrowRight", ["Shift"], 2], ["pause", 700]], lambda o, p: one(o, p, "/Square", box=(118, 498, 242, 562), by=2.5), before=SQ)
case("note deleted by key", [["tap", 0, [160, 530]], ["key", "Delete"]], lambda o, p: must(not annots(p)), before=SQ)
case("note text on a rectangle", [["tap", 0, [160, 530]], ["hitit", "[aria-label='Comment text']"], ["write", "In a box"], ["hitit", ".card .primary"]], lambda o, p: must(one(o, p, "/Square")["/Contents"] == "In a box"), before=SQ)
case("note listed at the side", [["hitit", "Comments"], ["see"], ["hitit", "#side .item", 0], ["see"]], lambda o, p: must("Page 1" in see(o, 0)["side"] and "Rectangle" in see(o, 0)["side"], see(o, 0)["side"]), before=SQ)

# ---- Signatures
SIGN = [["press", "sign"], ["dialog", "New signature"]]
PUT = [["rest"], ["hitit", ".selection-bar >> Place here"]]
case("sign typed", SIGN + [["set", {"Type your name": "Ada Example"}], ["click", "Use Signature"], *PUT], lambda o, p: must(Mark(shots(S0, 72)[0], shots(p, 72)[0], 72).box and len(reader(p).pages[0].images) == 1, "no picture of it"))
case("sign drawn", SIGN + [["scribble"], ["click", "Use Signature"], *PUT], lambda o, p: one(o, p, "/Ink", (20, 30, 90)))
case("sign cleared and drawn again", SIGN + [["scribble"], ["click", "Clear"], ["scribble"], ["click", "Use Signature"], *PUT], lambda o, p: must(len(one(o, p, "/Ink")["/InkList"]) == 1, "the old strokes are still there"))
case("sign drawn with a device that names no button", SIGN + [["scribblebare"], ["click", "Use Signature"], *PUT], lambda o, p: must(len(one(o, p, "/Ink")["/InkList"][0]) > 8, "only a dot"))
def dotted(o, p):
    l = one(o, p, "/Ink")["/InkList"]; must(len(l) == 2, len(l)); im = shots(p, 144)[0].convert("RGB"); high = im.height / 2
    x, y = float(l[1][0]), high - float(l[1][1]); near_ = im.crop([round(v * 2) for v in (x - 2, y - 2, x + 2, y + 2)])
    must(any(r < 90 and b > r + 30 for r, g, b in near_.getdata()), "the dot is not to be seen")
case("sign with a dot", SIGN + [["scribble"], ["paddot", .3, .25], ["click", "Use Signature"], *PUT], dotted)
case("sign with no more than a click", SIGN + [["paddot", .3, .25], ["click", "Use Signature"], ["rest"], ["see"]], lambda o, p: must(not o["changed"] and not o["see"][0]["bar"] if "bar" in o["see"][0] else not o["changed"]))
case("sign with nothing", SIGN + [["click", "Use Signature"], ["rest"], ["see"]], lambda o, p: must(not o["changed"]))
def moved(o, p): m = Mark(shots(S0, 72)[0], shots(p, 72)[0], 72); return m.box
case("sign cancelled on the page", SIGN + [["scribble"], ["click", "Use Signature"], ["rest"], ["hitit", ".selection-bar >> Cancel"]], lambda o, p: must(not o["changed"]))
case("sign dragged and made larger", SIGN + [["scribble"], ["click", "Use Signature"], ["rest"], ["boxdrag", "signature", None, [40, 90]], ["see"], ["boxdrag", "signature", "se", [60, 60]], ["see"], ["hitit", ".selection-bar >> Place here"]], lambda o, p: (one(o, p, "/Ink"), must(o["boxes"][1][2] > o["boxes"][0][2] + 20 and near(o["boxes"][0][0] - o["boxes"][-1][0], 0, 3), o["boxes"]), [must(near(a, b, 6), (moved(o, p), o["boxes"])) for a, b in zip(moved(o, p), (o["boxes"][-1][0], o["boxes"][-1][1], o["boxes"][-1][0] + o["boxes"][-1][2], o["boxes"][-1][1] + o["boxes"][-1][3]))]))
case("sign again with the same", [["press", "sign"], *PUT], lambda o, p: must(len(annots(p)) == 2, len(annots(p))), before=SIGN + [["scribble"], ["click", "Use Signature"], *PUT])
case("sign pressed twice", [["press", "sign"], ["rest"], ["press", "sign"], *PUT], lambda o, p: must(len(annots(p)) == 2, len(annots(p))), before=SIGN + [["scribble"], ["click", "Use Signature"], *PUT])
case("sign with a new one", [["press", "sign"], ["rest"], ["panelclick", "New signature…"], ["dialog", "New signature"], ["set", {"Type your name": "Second"}], ["click", "Use Signature"], *PUT], lambda o, p: must(len(annots(p)) == 1 and len(reader(p).pages[0].images) == 1), before=SIGN + [["scribble"], ["click", "Use Signature"], *PUT])
case("sign forgotten", [["press", "sign"], ["rest"], ["hitit", ".selection-bar >> Cancel"], ["press", "sign"], ["rest"], ["panelclick", "Forget signature"], ["press", "sign"], ["dialog", "New signature"], ["click", "Cancel"]], lambda o, p: must(not o["changed"]), before=SIGN + [["scribble"], ["click", "Use Signature"], *PUT])
main()
