"""Saving copies for archiving (PDF/A), and the check for a standard, for print and for screen readers.

What this set can see without another program is looked at here. Whether a copy really keeps every rule of PDF/A is judged by veraPDF, see verapdf.py."""
from common import *
import zipfile
from xml.etree import ElementTree
sample(OUT / "sample.pdf"); other(OUT / "other3.pdf", 3)
A = OUT / "archive"; A.mkdir(parents=True, exist_ok=True)
D, Ar, S_ = DictionaryObject, ArrayObject, TextStringObject
def nums(*v): return Ar([FloatObject(x) for x in v])

def build(name, pages, root=None):
    """Pages as (content, resources, more keys)."""
    w = pypdf.PdfWriter()
    f = w._add_object(D({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica"), N("/Encoding"): N("/WinAnsiEncoding")}))
    for body, res, more in pages:
        p = w.add_blank_page(612, 792); s = DecodedStreamObject(); s.set_data(body.encode()); p[N("/Contents")] = w._add_object(s)
        p[N("/Resources")] = D({N("/Font"): D({N("/F1"): f}), **{N(k): v(w) for k, v in res.items()}})
        for k, v in more.items(): p[N(k)] = v(w)
    if root: root(w)
    w.write(A / name)
def words(s, y=700): return f"BT /F1 14 Tf 72 {y} Td ({s}) Tj ET\n"
half = {"/ExtGState": lambda w: D({N("/Half"): D({N("/ca"): FloatObject(.4)})})}
build("glass.pdf", [(words("First page of words"), {}, {}), (words("Behind the glass") + "/Half gs 1 0 0 rg 72 690 200 40 re f", half, {})])
build("many.pdf", [(words(f"Page {k + 1} of many"), {}, {}) for k in range(150)])
def js(s): return D({N("/S"): N("/JavaScript"), N("/JS"): S_(s)})
def scripts(w): w._root_object[N("/OpenAction")] = js("app.alert(1)")
build("script.pdf", [(words("It greets you"), {}, {})], scripts)
def unknown(w):
    return D({N("/F1"): w._add_object(D({N("/Type"): N("/Font"), N("/Subtype"): N("/TrueType"), N("/BaseFont"): N("/NoSuchFace"), N("/Encoding"): N("/WinAnsiEncoding"), N("/FirstChar"): NumberObject(32), N("/LastChar"): NumberObject(126), N("/Widths"): Ar([NumberObject(777)] * 95)}))})
build("face.pdf", [(words("Unknown face"), {"/Font": unknown}, {})])
def dots(w):
    s = DecodedStreamObject(); s.set_data(bytes([90]) * 2500)
    s.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Image"), N("/Width"): NumberObject(50), N("/Height"): NumberObject(50), N("/ColorSpace"): N("/DeviceGray"), N("/BitsPerComponent"): NumberObject(8)})
    return D({N("/Im"): w._add_object(s)})
build("press.pdf", [(words("Plain page"), {}, {}), ("0.1 w 72 500 m 400 500 l S 1 0 0 rg 72 300 100 50 re f q 144 0 0 144 300 200 cm /Im Do Q", {"/XObject": dots}, {})])

# ---- Looking at what was written

def copies(name): return sorted(folder(name).glob("*.pdf"))
def kept(name, part, letter="B", same_text=True, src=None):
    """The one copy in a folder says what it follows, has everything inside and looks like the document."""
    def f(o, p):
        must(not o["changed"], "the document itself was changed")
        got = copies(name); must(len(got) == 1, [g.name for g in got]); c = str(got[0]); s = src or CASES_BY[o["name"]]["file"]
        x = reader(c).trailer["/Root"]["/Metadata"].get_object().get_data().decode()
        must(f"<pdfaid:part>{part}</pdfaid:part>" in x and f"<pdfaid:conformance>{letter}</pdfaid:conformance>" in x, x)
        must([i.get_object()["/S"] for i in reader(c).trailer["/Root"]["/OutputIntents"]] == ["/GTS_PDFA1"], "no colours are named")
        must(all(l.split()[-5] == "yes" for l in run("pdffonts", c).splitlines()[2:] if "Type 3" not in l), run("pdffonts", c))
        must("JavaScript:      no" in run("pdfinfo", c) and "Error" not in run("pdfinfo", c), run("pdfinfo", c))
        a, b = shots(s), shots(c); must([i.size for i in a] == [i.size for i in b], "other pages")
        for i, (q, r) in enumerate(zip(a, b)):
            off = sum(ImageChops.difference(q, r).convert("L").point(lambda v: 255 if v > 90 else 0).histogram()[255:])
            must(off * 400 <= q.size[0] * q.size[1], f"page {i+1} looks different in {off} dots")
        if same_text: must([t.split() for t in texts(s)] == [t.split() for t in texts(c)], "other text")
    return f
SA = [["press", "save-archive"], ["dialog", "Save for archiving"]]
def save(name, level=None, *between): return SA + ([["set", {"level": level}]] if level else []) + [["ok"], ["work"], *between, ["dialog", "The copy is ready"], ["read"], ["ok"], ["type", str(folder(name) / "out.pdf")], ["done"]]
for level, part, letter in [("a1b", 1, "B"), ("a2b", 2, "B"), ("a2u", 2, "U"), ("a3b", 3, "B")]:
    case(f"archive as {level}", save(level, level), kept(level, part, letter), toast=f"Saved as PDF/A-{part}{letter.lower()}")
case("archive takes 2b by itself", save("usual"), kept("usual", 2), toast="PDF/A-2b")
case("archive a long file", save("quartz"), kept("quartz", 2), file="quartz.pdf")
case("archive tells what is different", save("told"), lambda o, p: (kept("told", 2)(o, p), must("Scripts are left out" in o["read"][0] and "Helvetica" in o["read"][0], o["read"])), file="archive/script.pdf")
MAKE = [["dialog", "1 page cannot be kept as it is"], ["read"], ["ok"], ["work"]]
case("archive one page as a picture", save("glass", "a1b", *MAKE), lambda o, p: (kept("glass", 1)(o, p), must("Page 2" in o["read"][0] and "Page 1" not in o["read"][0], o["read"]), must(run("pdfimages", "-list", copies("glass")[0]).count("\n") == 3, "not one picture")), file="archive/glass.pdf")
case("archive see-through stays in 2b", save("glass2"), lambda o, p: (kept("glass2", 2)(o, p), must(run("pdfimages", "-list", copies("glass2")[0]).count("\n") == 2, "it has pictures")), file="archive/glass.pdf")
case("archive a missing font", save("face", "a2b", *MAKE), lambda o, p: (kept("face", 2)(o, p), must("NoSuchFace" in o["read"][0], o["read"])), file="archive/face.pdf")
case("archive no pictures wanted", SA + [["ok"], ["work"], ["dialog", "1 page cannot"], ["click", "Cancel"], ["done"]], lambda o, p: must(not o["changed"] and not copies("never")), file="archive/face.pdf")
case("archive cancelled at the end", SA + [["ok"], ["work"], ["dialog", "The copy is ready"], ["click", "Cancel"], ["done"]], lambda o, p: must(not o["changed"]))
case("archive stopped", SA + [["ok"], ["halt", "page"], ["done"]], lambda o, p: must(not o["changed"] and not o["toast"]), file="archive/many.pdf")
case("archive a protected file", SA + [["ok"], ["work"], ["done"]], lambda o, p: must(not o["changed"]), file="restricted.pdf", toast="owner's passw")
case("archive over the document itself", SA + [["ok"], ["work"], ["dialog", "The copy is ready"], ["ok"], ["type", str(OUT / "sample.pdf")], ["done"]], lambda o, p: must(not o["changed"]), toast="Choose another name")
case("archive remembers the level", save("again", "a3b") + SA + [["fields"], ["click", "Cancel"]], lambda o, p: must(o["fields"]["level"] == "a3b", o["fields"]))

# ---- Copies as OFD. Whether they look right in other programs is judged in ofd-judge/tests/ofd.rs.
def ofd(name, *words, pages, gone=()):
    """The file is a sound OFD package with so many pages and these words, and the document is as it was."""
    def f(o, p):
        must(not o["changed"], "the document itself was changed")
        z = zipfile.ZipFile(folder(name) / "out.ofd"); must(z.testzip() is None, "a damaged package")
        for n in z.namelist():
            if n.endswith(".xml"): ElementTree.fromstring(z.read(n))
        n = {"o": "http://www.ofdspec.org/2016"}
        d = ElementTree.fromstring(z.read("Doc_0/Document.xml")); at = [x.get("BaseLoc") for x in d.findall("o:Pages/o:Page", n)]
        must(len(at) == pages, at)
        t = "\n".join(x.text for i in at for x in ElementTree.fromstring(z.read("Doc_0/" + i)).iter("{%s}TextCode" % n["o"]))
        for w in words: must(w in t, f"{w!r} is not in {t[:600]!r}")
        for w in gone: must(w not in t, f"{w!r} is in {t[:600]!r}")
        files = set(z.namelist())
        for r in ("PublicRes", "DocumentRes"):
            if f"Doc_0/{r}.xml" not in files: continue
            for x in ElementTree.fromstring(z.read(f"Doc_0/{r}.xml")).iter():
                if x.tag.endswith(("FontFile", "MediaFile")): must("Doc_0/Res/" + x.text in files, f"{x.text} is missing")
    return f
OF = [["press", "to-ofd"], ["dialog", "Save as OFD"], ["ok"], ["work"]]
def put(name): return [["type", str(folder(name) / "out.ofd")], ["done"]]
case("ofd a file", OF + put("ofd1"), ofd("ofd1", "First page of words", "Behind the glass", pages=2), file="archive/glass.pdf", toast="Saved as OFD")
case("ofd tells what is different", OF + [["dialog", "The copy is ready"], ["read"], ["ok"]] + put("ofd2"), lambda o, p: (ofd("ofd2", pages=len(reader(SAMPLES / "form.pdf").pages))(o, p), must("Form fields are part of the pages now" in o["read"][0] and "Page" in o["read"][0], o["read"])), file="form.pdf", toast="Saved as OFD")
case("ofd cancelled before", [["press", "to-ofd"], ["dialog", "Save as OFD"], ["click", "Cancel"], ["done"]], lambda o, p: must(not o["changed"]))
case("ofd cancelled after", OF + [["dialog", "The copy is ready"], ["click", "Cancel"], ["done"]], lambda o, p: must(not o["changed"]), file="form.pdf")
case("ofd stopped", [["press", "to-ofd"], ["dialog", "Save as OFD"], ["ok"], ["halt", "Page"], ["done"]], lambda o, p: must(not o["changed"]), file="form.pdf")
case("ofd of a protected file", OF + [["done"]], lambda o, p: must(not o["changed"]), file="restricted.pdf", toast="owner's passw")
case("ofd over the document itself", OF + [["type", str(OUT / "archive/glass.pdf")], ["done"]], lambda o, p: must(not o["changed"]), file="archive/glass.pdf", toast="Choose another name")

# ---- The check
def look(goal, **f): return [["press", "check-standard"], ["dialog", "Check for a standard"], ["set", {"goal": goal, **f}], ["ok"], ["work"], ["aside"]]
def says(*want, none=()):
    def f(o, p):
        t = " ".join(o["aside"][-1].split())
        for w in want: must(w in t, f"{w!r} is not in {t[:900]!r}")
        for w in none: must(w not in t, f"{w!r} is in {t[:900]!r}")
    return f
IN = ".inspector >> "
case("check for an archive", look("a2b"), says("Check for PDF/A-2b", "does not follow PDF/A-2b", "“Helvetica” is not inside", "not a certificate"))
case("check a see-through page", look("a1b"), says("PDF/A-1b", "transparent", "Page 2"), file="archive/glass.pdf")
case("check see-through is fine in 2b", look("a2b"), says(none=["transparent"]), file="archive/glass.pdf")
case("check goes to the page", look("a1b") + [["hitit", ".inspector [aria-label='Go to page 2']"], ["see"]], lambda o, p: must(o["see"][-1]["page"] == 1, o["see"][-1]["page"]), file="archive/glass.pdf")
case("check then save", look("a2b") + [["hitit", IN + "Save a copy that does…"], ["dialog", "Save for archiving"], ["fields"], ["ok"], ["work"], ["dialog", "The copy is ready"], ["ok"], ["type", str(folder("then") / "out.pdf")], ["done"]], lambda o, p: (kept("then", 2)(o, p), must(o["fields"]["level"] == "a2b")))
case("check a good copy", save("good") + [["open", str(folder("good") / "out.pdf")], ["rest"]] + look("a2b"), says("No broken rule of PDF/A-2b was found"), last=True)
case("check for print", look("print", least=150), says("The font “Helvetica” is not inside", "25 dots per inch", "thinner than 0.25", "made for screens", "where the paper is cut", "Nothing is see-through"), file="archive/press.pdf")
case("check for print, coarse pictures wanted", look("print", least=30), says("25 dots per inch"), file="archive/press.pdf")
case("check for print without a number", [["press", "check-standard"], ["dialog", "Check for"], ["set", {"goal": "print", "least": ""}], ["ok"]], refused="Type the dots")
case("check for print goes to the picture", look("print", least=150) + [["hitit", ".inspector [aria-label='Go to page 2, 25 dots per inch']"], ["see"]], lambda o, p: must(o["see"][-1]["page"] == 1, o["see"][-1]), file="archive/press.pdf")
def inside(o, p): must(all(l.split()[-5] == "yes" for l in run("pdffonts", p).splitlines()[2:]), run("pdffonts", p))
def close_to(a, b):
    for i, (q, r) in enumerate(zip(shots(a), shots(b))): must(sum(ImageChops.difference(q, r).convert("L").point(lambda v: 255 if v > 90 else 0).histogram()[255:]) * 400 <= q.size[0] * q.size[1], f"page {i+1} looks different")
case("check puts fonts inside", look("print", least=150) + [["hitit", IN + "Put them inside"], ["rest"], ["work"], ["aside"]], lambda o, p: (inside(o, p), close_to(str(OUT / "sample.pdf"), p), says("All fonts are inside")(o, p)), undo="Put fonts into the file", toast="All fonts are inside")
case("check says which font is missing here", look("print", least=150) + [["hitit", IN + "Put them inside"], ["rest"]], lambda o, p: must(not o["changed"]), file="archive/face.pdf", toast="NoSuchFace")
def bold(o, p):
    m = [x for x in marks(str(A / "press.pdf"), p, 72) if x.box]; must(len(m) == 1 and near(m[0].box[1], 292, 3) and near(m[0].box[3], 292, 3) and m[0].box[2] - m[0].box[0] > 300, [x.box for x in m])
case("check thickens lines", look("print", least=150) + [["hitit", IN + "Thicken…"], ["dialog", "Thicken"], ["set", {"least": 2}], ["ok"], ["rest"], ["work"], ["aside"]], lambda o, p: (bold(o, p), says("No lines that are too thin")(o, p)), file="archive/press.pdf", undo="Thicken thin lines", toast="1 line made wider")
for v in ["", 0, 6]: case(f"check thickens lines wrong {v}", look("print", least=150) + [["hitit", IN + "Thicken…"], ["dialog", "Thicken"], ["set", {"least": v}], ["ok"]], file="archive/press.pdf", refused="[Ww]idth")
def cut(by):
    def f(o, p):
        for q in reader(p).pages:
            c, t, b = q.cropbox, q["/TrimBox"], q["/BleedBox"]; must(all(near(float(x), float(y), .02) for x, y in zip(b, c)), (b, c))
            must(all(near(float(x), float(y) + s * by, .02) for x, y, s in zip(t, c, (1, 1, -1, -1))), (t, c))
    return f
case("check sets where the paper is cut", look("print", least=150) + [["hitit", IN + "Set it…"], ["dialog", "Where the paper"], ["set", {"bleed": 3}], ["ok"], ["rest"], ["work"], ["aside"]], lambda o, p: (cut(3 * MM)(o, p), says("It says where the paper is cut", none=["less than 3 mm"])(o, p)), undo="Set where the paper is cut")
case("check sets the cut at the edge", look("print", least=150) + [["hitit", IN + "Set it…"], ["dialog", "Where the paper"], ["ok"], ["rest"], ["work"], ["aside"]], lambda o, p: (cut(0)(o, p), says("less than 3 mm")(o, p)))
case("check cut too far inside", look("print", least=150) + [["hitit", IN + "Set it…"], ["dialog", "Where the paper"], ["set", {"bleed": 105}], ["ok"], ["rest"]], lambda o, p: must(not o["changed"]), toast="Nothing would be left")
case("check for screen readers", look("access"), says("Accessibility check", "is not inside the file", "No tags", "No title"))
case("check for something else", look("a2b") + [["hitit", IN + "Check for something else…"], ["dialog", "Check for a standard"], ["fields"], ["click", "Cancel"]], lambda o, p: must(o["fields"]["goal"] == "a2b"))
case("check is old after a change", look("a2b") + [["run", "rotate_pages", {"pages": [0], "turns": 1}], ["aside"], ["hitit", IN + "Check again"], ["work"], ["aside"]], lambda o, p: must("has changed since" in o["aside"][1] and "has changed since" not in o["aside"][2], o["aside"][1:]))

# ---- Many files
def go(name, files, **f): return [["press", "batch"], ["dialog", "Batch"], ["emptyplan"], ["click", "Add files…"], ["type", ", ".join(str(x) for x in files)], ["set", {"Add a step": "archive"}], ["stepform", f], ["click", "Choose Folder and Start…"], ["type", str(folder(name))], ["until", "done"], ["rest"], ["read"], ["shut"], ["done"]]
case("batch for archiving", go("many", [OUT / "sample.pdf", OUT / "other3.pdf"], level="a2b"), lambda o, p: must([c.name for c in copies("many")] == ["other3 PDFA-2b.pdf", "sample PDFA-2b.pdf"], (copies("many"), o["read"])))
case("batch for archiving, one as a picture", go("face2", [A / "face.pdf"], level="a2b"), lambda o, p: kept("face2", 2, src=str(A / "face.pdf"))(o, p))
case("batch for archiving, one refused", go("face3", [A / "face.pdf", OUT / "other3.pdf"], level="a2b", pictures=False), lambda o, p: must([c.name for c in copies("face3")] == ["other3 PDFA-2b.pdf"] and "no copy for archiving" in o["read"][0], o["read"]))
main()
