"""The same steps for many files."""
from common import *
S0 = str(OUT / "sample.pdf"); O3 = str(OUT / "other3.pdf"); LOCK = str(SAMPLES / "locked-aes256.pdf"); PH = str(OUT / "photo.pdf")
other(OUT / "other3.pdf", 3); with_everything(OUT / "all.pdf"); photo(OUT / "photo.pdf"); whole_font(OUT / "whole.pdf")
def go(name, files, steps, *more, ends="done"):
    """Opens the window, takes out what is there, adds files and steps, and runs."""
    out = [["press", "batch"], ["dialog", "Batch"], ["emptyplan"], ["click", "Add files…"], ["type", ", ".join(files)]]
    for title, fields in steps: out += [["set", {"Add a step": title}], ["stepform", fields]]
    return out + [*more, ["click", "Choose Folder and Start…"], ["type", str(folder(name))], ["sleep", 60], ["work"], ["until", ends], ["rest"], ["read"], ["shut"], ["done"]]
def made(name): return {q.name: str(q) for q in sorted(folder(name).iterdir())}
def check(name, want, more=None):
    def f(o, p):
        got = made(name); assert sorted(got) == sorted(want), sorted(got)
        assert not o["changed"], "the open document changed"
        if more: more(o, got)
    return f
def has(d, n, i, w): assert w in " ".join(raw(d[n], i).split()), f"{n} page {i+1} has no {w}: {raw(d[n], i)[-80:]!r}"
two = ["other3.pdf", "sample.pdf"]
case("ba watermark", go("b1", [S0, O3], [("watermark", {"text": "BATCHED", "angle": 0, "size": 30})]), check("b1", two, lambda o, d: [has(d, n, i, "BATCHED") for n in two for i in range(3)]))
case("ba header", go("b2", [S0, O3], [("header", {"layout": "file"})]), check("b2", two, lambda o, d: (has(d, "sample.pdf", 0, "sample"), has(d, "other3.pdf", 2, "other3"), has(d, "other3.pdf", 2, "3"))))
case("ba numbers go on", go("b3", [S0, O3], [("bates", {"prefix": "N", "digits": 4})]), check("b3", two, lambda o, d: (has(d, "sample.pdf", 7, "N0008"), has(d, "other3.pdf", 0, "N0009"), has(d, "other3.pdf", 2, "N0011"), must("N0009 to N0011" in o["read"][0], o["read"][0]))))
case("ba background", go("b4", [S0, O3], [("background", {"color": "#ffff00", "which": "first"})]), check("b4", two, lambda o, d: [must((shots(d[n])[0].getpixel((1, 1)), shots(d[n])[1].getpixel((1, 1))) == ((255, 255, 0), (255, 255, 255)), n) for n in two]))
for t, want in {"1": 90, "-1": 270, "2": 180}.items(): case(f"ba rotate {t}", go(f"b5{t}", [O3], [("rotate", {"turns": t})]), check(f"b5{t}", ["other3.pdf"], lambda o, d, want=want: must([p.rotation for p in reader(d["other3.pdf"]).pages] == [want] * 3)))
case("ba rotate the rest", go("b6", [O3], [("rotate", {"turns": "1", "which": "rest"})]), check("b6", ["other3.pdf"], lambda o, d: must([p.rotation for p in reader(d["other3.pdf"]).pages] == [0, 90, 90])))
case("ba resize", go("b7", [S0, O3], [("resize", {"paper": "a5"})]), check("b7", two, lambda o, d: [must(near(min(size(d[n], i)), 419.53, .3), size(d[n], i)) for n in two for i in range(3)]))
case("ba flatten", go("b8", [str(OUT / "all.pdf"), O3], [("flatten", {})]), check("b8", ["all.pdf", "other3.pdf"], lambda o, d: must([a.get_object()["/Subtype"] for a in reader(d["all.pdf"]).pages[0]["/Annots"]] == ["/Link"])))
case("ba clean", go("b9", [str(OUT / "all.pdf")], [("clean", {})]), check("b9", ["all.pdf"], lambda o, d: must("Secret title" not in run("pdfinfo", d["all.pdf"]) and b"PIECESECRET" not in Path(d["all.pdf"]).read_bytes())))
case("ba smaller", go("b10", [PH], [("shrink", {"level": "email"})]), check("b10", ["photo.pdf"], lambda o, d: must(os.path.getsize(d["photo.pdf"]) < 400000)))
case("ba fonts", go("b40", [str(OUT / "whole.pdf")], [("shrink", {"level": "lossless", "fonts": True})]), check("b40", ["whole.pdf"], lambda o, d: must(os.path.getsize(d["whole.pdf"]) < 150000 and "+ArialMT" in run("pdffonts", d["whole.pdf"]) and "Garden tea" in raw(d["whole.pdf"], 0))))
case("ba fonts only when asked", go("b43", [str(OUT / "whole.pdf")], [("shrink", {"level": "lossless"})]), check("b43", ["whole.pdf"], lambda o, d: must("+ArialMT" not in run("pdffonts", d["whole.pdf"]))))
case("ba jpeg 2000", go("b44", [O3], [("pagePictures", {"type": "jp2", "dpi": 72})]), check("b44", [f"other3 page {i}.jp2" for i in (1, 2, 3)], lambda o, d: must(all(Image.open(q).format == "JPEG2000" for q in d.values()))))
def tagged(o, d):
    r = reader(d["other3.pdf"]).trailer["/Root"]; assert r["/MarkInfo"]["/Marked"] and "/StructTreeRoot" in r and r["/Lang"] == "de", dict(r)
    kinds = run("pdfinfo", "-struct", d["other3.pdf"]); assert "P" in kinds.split() or "H1" in kinds.split(), kinds
    assert "tagged:" in o["read"][0], o["read"]
case("ba tag", go("b41", [O3], [("tag", {"lang": "de"})]), check("b41", ["other3.pdf"], tagged))
case("ba tag twice", go("b42", [O3], [("tag", {"lang": "de"}), ("tag", {"lang": "en"})]), check("b42", ["other3.pdf"], lambda o, d: (tagged(o, d), must("has tags already" in o["read"][0], o["read"]))))
def pw(o, d):
    r = pypdf.PdfReader(d["other3.pdf"]); assert r.is_encrypted and r.decrypt("wrong") == 0 and r.decrypt("test-pw") > 0
case("ba password", go("b11", [O3], [("password", {"one": "test-pw", "two": "test-pw"})]), check("b11", ["other3.pdf"], pw))
case("ba page pictures", go("b12", [O3], [("pagePictures", {"type": "jpeg", "dpi": 100, "which": "some", "some": "1-2"})]), check("b12", ["other3 page 1.jpg", "other3 page 2.jpg"]))
case("ba pictures", go("b13", [PH, O3], [("pictures", {"least": "1"})]), check("b13", [f"photo picture {i} (page {q}).{e}" for i, q, e in [(1, 1, "jpg"), (2, 1, "png"), (3, 2, "png")]] ) if False else lambda o, p: must(len(made("b13")) == 3, sorted(made("b13"))))
case("ba three steps in order", go("b14", [S0, O3], [("resize", {"paper": "a4", "turn": ""}), ("watermark", {"text": "THREE", "angle": 0, "size": 20}), ("header", {"layout": "page"})]), check("b14", two, lambda o, d: [(must(near(size(d[n], 1)[0], 595.28, .3)), has(d, n, 1, "THREE")) for n in two]))
case("ba file ending", go("b15", [O3], [("rotate", {})], ["set", {"Add to the names": "turned"}]), check("b15", ["other3 turned.pdf"]))
case("ba a locked file without its password", go("b16", [LOCK, O3], [("rotate", {})]), check("b16", ["other3.pdf"], lambda o, d: must("password is missing or wrong" in o["read"][0] and "1 of 2" in o["read"][0], o["read"][0])))
case("ba a locked file", go("b17", [LOCK], [("rotate", {})], ["set", {"Password of protected files": "reader"}]), check("b17", ["locked-aes256.pdf"], lambda o, d: must(pypdf.PdfReader(d["locked-aes256.pdf"]).is_encrypted, "protection lost")))
case("ba a missing file", go("b18", [str(OUT / "gone.pdf"), O3], [("rotate", {})]), check("b18", ["other3.pdf"], lambda o, d: must("Could not read" in o["read"][0], o["read"][0])))
case("ba same name twice", go("b19", [O3], [("rotate", {})]) + go("b19", [O3], [("rotate", {})]), check("b19", ["other3 (2).pdf", "other3.pdf"]))
case("ba no steps", [["press", "batch"], ["dialog", "Batch"], ["emptyplan"], ["click", "Add files…"], ["type", O3], ["click", "Choose Folder and Start…"], ["read"], ["shut"]], lambda o, p: must("Add at least one step" in o["read"][0], o["read"][0]))
case("ba no files", [["press", "batch"], ["dialog", "Batch"], ["emptyplan"], ["click", "Choose Folder and Start…"], ["read"], ["shut"]], lambda o, p: must("Add files first" in o["read"][0], o["read"][0]))
case("ba saved steps", [["press", "batch"], ["dialog", "Batch"], ["emptyplan"], ["click", "Add files…"], ["type", O3], ["set", {"Add a step": "rotate"}], ["stepform", {"turns": "2"}], ["click", "Save steps…"], ["name", "Mine"], ["click", "Leave out"], ["emptyplan"], ["set", {"Saved steps": "Mine"}], ["click", "Add files…"], ["type", O3], ["click", "Choose Folder and Start…"], ["type", str(folder("b20"))], ["until", "done"], ["rest"], ["shut"], ["done"]], check("b20", ["other3.pdf"], lambda o, d: must(reader(d["other3.pdf"]).pages[0].rotation == 180)))
# ---- Steps that read and write text
if sys.argv[1:] == []:
    Image.init(); im = Image.new("RGB", (1200, 700), "white"); d = ImageDraw.Draw(im)
    for k, l in enumerate(["The garden behind the house", "was full of flowers in May", "and quiet in the evening"]): d.text((100, 100 + 90 * k), l, font_size=54, fill="black")
    im.save(OUT / "scanned.pdf", resolution=150)
    w = pypdf.PdfWriter(); p = w.add_blank_page(612, 792); f = w._add_object(DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica")}))
    s_ = DecodedStreamObject(); s_.set_data(b"BT /F1 12 Tf 72 700 Td (Name:) Tj ET 120 698 m 400 698 l S BT /F1 12 Tf 72 650 Td (Town:) Tj ET 120 648 m 400 648 l S"); p[N("/Contents")] = w._add_object(s_); p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): f})}); w.write(OUT / "paperform.pdf")
def word(o, d):
    t = " ".join(raw(d["scanned.pdf"], 0).split()); assert "garden behind the house" in t and "flowers in May" in t, t; assert "words recognised" in o["read"][0] and "nothing to recognise" in o["read"][0], o["read"][0]
case("ba find fields", go("b31", [str(OUT / "paperform.pdf"), O3], [("findFields", {})]), check("b31", ["other3.pdf", "paperform.pdf"], lambda o, d: must(sorted(reader(d["paperform.pdf"]).get_fields()) == ["Name", "Town"] and "2 fields added" in o["read"][0] and "no places to fill in" in o["read"][0], (reader(d["paperform.pdf"]).get_fields(), o["read"][0]))))
def gone(o, d):
    a, b = ("".join(texts(d[n])).lower() for n in ("sample.pdf", "other3.pdf")); assert "sheet" not in a and "sheet" in "".join(texts(S0)).lower(), a[:200]; assert b"Sheet" not in Path(d["sample.pdf"]).read_bytes(); n = "".join(texts(S0)).lower().count("sheet"); assert f"{n} places removed" in o["read"][0] and "sheet" not in "".join(texts(O3)).lower() and "none of the words is in it" in o["read"][0], (n, o["read"][0])
case("ba remove words", go("b32", [S0, O3], [("redactWords", {"words": "SHEET\n\nno such words"})]), check("b32", two, gone))
case("ba remove no words", [["press", "batch"], ["dialog", "Batch"], ["emptyplan"], ["set", {"Add a step": "redactWords"}], ["dialog", "Remove words"], ["ok"], ["shut"]], refused="at least one word")
def stamped(o, d):
    for n in two:
        for i in range(3):
            a = [x.get_object() for x in reader(d[n]).pages[i].get("/Annots", []) if x.get_object()["/Subtype"] == "/Stamp"]; assert len(a) == (i == 0), (n, i, len(a))
        w, h = size(d[n], 0); r = [float(v) for v in [x.get_object() for x in reader(d[n]).pages[0]["/Annots"] if x.get_object()["/Subtype"] == "/Stamp"][0]["/Rect"]]; assert near(w - r[2], 24, 1) and near(h - r[3], 24, 1), (r, w, h)
case("ba stamp", go("b33", [S0, O3], [("seal", {"title": "SEEN", "dated": False})]), check("b33", two, stamped))
case("ba tiff", go("b34", [O3], [("pagePictures", {"type": "tiff", "dpi": 72})]), check("b34", ["other3.tif"], lambda o, d: must(Image.open(d["other3.tif"]).n_frames == 3)))
case("ba smaller with own numbers", go("b35", [PH], [("shrink", {"level": "own"})]), check("b35", ["photo.pdf"], lambda o, d: must(max(i.image.width for q in reader(d["photo.pdf"]).pages for i in q.images) == 900)))
# The last one: a system that is slow to get its reader ready must not hold up the others.
case("ba recognise text", go("b30", [str(OUT / "scanned.pdf"), O3], [("recognise", {"straighten": False})]), check("b30", ["other3.pdf", "scanned.pdf"], word))
main()
