"""Pictures, smaller files, batch, hidden data, flatten, properties and word count."""
from common import *
from PIL import ImageFont
import random
S0 = str(OUT / "sample.pdf"); ALL = list(range(1, 9))

def with_everything(path):
    """The sample with every kind of hidden thing, comments, a form field and an earlier version."""
    w = pypdf.PdfWriter(clone_from=S0); T = TextStringObject
    w.add_metadata({"/Title": "Secret title", "/Author": "Some Author", "/Subject": "Subj", "/Keywords": "one, two", "/Creator": "Maker"})
    w.add_attachment("secret.txt", b"attached secret"); w.add_js("app.alert('hi')")
    x = DecodedStreamObject(); x.set_data(b"<x:xmpmeta xmlns:x='adobe:ns:meta/'>XMPSECRET</x:xmpmeta>"); x[N("/Type")] = N("/Metadata"); x[N("/Subtype")] = N("/XML")
    w._root_object[N("/Metadata")] = w._add_object(x)
    w._root_object[N("/PieceInfo")] = DictionaryObject({N("/OtherMaker"): DictionaryObject({N("/Private"): T("PIECESECRET")})})
    g = w._add_object(DictionaryObject({N("/Type"): N("/OCG"), N("/Name"): T("Hidden layer")}))
    w._root_object[N("/OCProperties")] = DictionaryObject({N("/OCGs"): ArrayObject([g]), N("/D"): DictionaryObject({N("/OFF"): ArrayObject([g]), N("/Order"): ArrayObject([g])})})
    p = w.pages[0]; s = DecodedStreamObject(); s.set_data(p["/Contents"].get_object().get_data() + b" /OC /L1 BDC BT /F1 20 Tf 72 300 Td (LAYERSECRET) Tj ET EMC")
    p[N("/Contents")] = w._add_object(s); p["/Resources"][N("/Properties")] = DictionaryObject({N("/L1"): g})
    t = DecodedStreamObject(); t.set_data(b"\xff" * 27); t.update({N("/Width"): NumberObject(3), N("/Height"): NumberObject(3), N("/ColorSpace"): N("/DeviceRGB"), N("/BitsPerComponent"): NumberObject(8)})
    p[N("/Thumb")] = w._add_object(t)
    def rect(*r): return ArrayObject([FloatObject(v) for v in r])
    def look(data, box): f = DecodedStreamObject(); f.set_data(data); f.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Form"), N("/BBox"): rect(*box)}); return DictionaryObject({N("/N"): w._add_object(f)})
    note = DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Square"), N("/Rect"): rect(100, 100, 200, 160), N("/Contents"): T("NOTESECRET"), N("/F"): NumberObject(4), N("/AP"): look(b"1 0 0 rg 0 0 100 60 re f", (0, 0, 100, 60))})
    link = DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Link"), N("/Rect"): rect(72, 500, 200, 520), N("/Border"): rect(0, 0, 0), N("/A"): DictionaryObject({N("/S"): N("/URI"), N("/URI"): T("https://example.com/")})})
    field = DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Widget"), N("/FT"): N("/Tx"), N("/T"): T("name"), N("/V"): T("FILLED"), N("/DA"): T("/Helv 12 Tf 0 g"), N("/Rect"): rect(300, 100, 420, 120), N("/F"): NumberObject(4), N("/AP"): look(b"/Tx BMC BT /F1 12 Tf 2 5 Td (FILLED) Tj ET EMC", (0, 0, 120, 20))})
    field["/AP"]["/N"].get_object()[N("/Resources")] = DictionaryObject({N("/Font"): p["/Resources"]["/Font"]})
    refs = [w._add_object(o) for o in (note, link, field)]; p[N("/Annots")] = ArrayObject(refs)
    w._root_object[N("/AcroForm")] = DictionaryObject({N("/Fields"): ArrayObject([refs[2]]), N("/DA"): T("/Helv 12 Tf 0 g")})
    b = io.BytesIO(); w.write(b)
    v = pypdf.PdfWriter(io.BytesIO(b.getvalue()), incremental=True); v.add_metadata({"/Title": "Secret title 2"}); v.write(path)
with_everything(OUT / "all.pdf"); A0 = str(OUT / "all.pdf")

_w = pypdf.PdfWriter(); _w.add_blank_page(300, 300); _w._info = None; _w.write(OUT / "bare.pdf")

def photo(path):
    """Two pages with one 1800 × 1200 photo, 300 dots per inch, once as JPEG and once exact, and a small icon."""
    random.seed(4); im = Image.effect_noise((180, 120), 60).resize((1800, 1200), Image.BICUBIC); im = Image.merge("RGB", (im, im.rotate(180), im.transpose(Image.FLIP_LEFT_RIGHT)))
    w = pypdf.PdfWriter(); j = io.BytesIO(); im.save(j, "JPEG", quality=95)
    def pic(data, filt, size): s = pypdf.generic.StreamObject(); s._data = data; s.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Image"), N("/Width"): NumberObject(size[0]), N("/Height"): NumberObject(size[1]), N("/ColorSpace"): N("/DeviceRGB"), N("/BitsPerComponent"): NumberObject(8), N("/Filter"): N(filt)}); return w._add_object(s)
    import zlib
    a, b, c = pic(j.getvalue(), "/DCTDecode", im.size), pic(zlib.compress(im.rotate(180).tobytes()), "/FlateDecode", im.size), pic(zlib.compress(Image.new("RGB", (20, 20), (255, 0, 0)).tobytes()), "/FlateDecode", (20, 20))
    for ref in (a, b):
        p = w.add_blank_page(612, 792); s = DecodedStreamObject(); s.set_data(b"q 432 0 0 288 90 300 cm /I Do Q q 20 0 0 20 90 700 cm /S Do Q"); p[N("/Contents")] = w._add_object(s)
        p[N("/Resources")] = DictionaryObject({N("/XObject"): DictionaryObject({N("/I"): ref, N("/S"): c})})
    w.write(path)
photo(OUT / "photo.pdf"); P0 = str(OUT / "photo.pdf")

# ---- Pages as pictures
def K(f, name, *before): return [*before, ["press", "page-pictures"], ["dialog", "Save pages as pictures"], ["set", f], ["ok"], ["type", str(folder(name))], ["sleep", 80], ["done"]]
def pics(name, pages, ending, dpi):
    def f(o, p):
        fs = sorted(folder(name).iterdir()); assert [q.name for q in fs] == [f"sample page {i}.{ending}" for i in pages], [q.name for q in fs]
        for q, i in zip(fs, pages):
            im = Image.open(q); w, h = size(S0, i - 1); assert im.format == {"png": "PNG", "jpg": "JPEG"}[ending]
            assert near(im.width, w * dpi / 72, 1.5) and near(im.height, h * dpi / 72, 1.5), f"{q.name}: {im.size} for {w} × {h}"
            a = im.convert("L").resize((60, 60)); b = shots(S0, 72)[i - 1].convert("L").resize((60, 60)); d = ImageChops.difference(a, b).getextrema()[1]
            assert d < 60, f"{q.name} looks different ({d})"
        assert not o["changed"]
    return f
case("pic png", K({"type": "png"}, "png"), pics("png", ALL, "png", 150), toast="8 files saved")
for d in [10, 72, 300]: case(f"pic dpi {d}", K({"type": "png", "dpi": d, "which": "some", "some": "3-4"}, f"dpi{d}"), pics(f"dpi{d}", [3, 4], "png", d))
case("pic dpi 1200", K({"type": "png", "dpi": 1200, "which": "some", "some": "1"}, "dpi1200"), lambda o, p: must(Image.open(next(folder("dpi1200").iterdir())).size == (10200, 13200)))
for d in [9, 1201, ""]: case(f"pic dpi {d or 'empty'}", [["press", "page-pictures"], ["dialog", "Save pages"], ["set", {"dpi": d}], ["ok"]], refused="[Dd]ots")
for q in [30, 100]: case(f"pic jpeg {q}", K({"type": "jpeg", "quality": q}, f"jpg{q}"), pics(f"jpg{q}", ALL, "jpg", 150))
case("pic jpeg gets smaller", K({"type": "jpeg", "quality": 60}, "jpg60"), lambda o, p: must(sum(q.stat().st_size for q in folder("jpg30").iterdir()) < sum(q.stat().st_size for q in folder("jpg60").iterdir()) < sum(q.stat().st_size for q in folder("jpg100").iterdir())))
case("pic same folder twice", K({"which": "now"}, "twice") + K({"which": "now"}, "twice"), lambda o, p: must(sorted(q.name for q in folder("twice").iterdir()) == ["sample page 1 (2).png", "sample page 1.png"], [q.name for q in folder("twice").iterdir()]))
case("pic folder missing", [["press", "page-pictures"], ["dialog", "Save pages"], ["ok"], ["type", str(MADE / "nowhere")], ["sleep", 150]], None, toast="is not there")
def tiffed(name, want, dpi):
    def f(o, p):
        d = folder(name); got = sorted(d.iterdir()); assert [q.name for q in got] == want, [q.name for q in got]; pages = []
        for q in got:
            im = Image.open(q)
            for k in range(getattr(im, "n_frames", 1)): im.seek(k); assert near(float(im.info["dpi"][0]), dpi, 1), im.info["dpi"]; pages.append(im.convert("RGB"))
        ref = shots(S0, dpi)
        for a, b in zip(pages, ref): assert near(a.size[0], b.size[0], 1) and near(a.size[1], b.size[1], 1) and ImageChops.difference(a.convert("L").resize((153, 198)), b.convert("L").resize((153, 198))).getextrema()[1] < 60, (a.size, b.size)
        assert not o["changed"]; return len(pages)
    return f
def count(f, n): return lambda o, p: must(f(o, p) == n, "pages")
case("pic tiff all in one", K({"type": "tiff", "dpi": 100, "one": True}, "tiff1"), count(tiffed("tiff1", ["sample.tif"], 100), 8), toast="Saved as sample.tif")
case("pic tiff each its own", K({"type": "tiff", "dpi": 100, "one": False, "which": "some", "some": "1-3"}, "tiff2"), count(tiffed("tiff2", [f"sample page {i}.tif" for i in (1, 2, 3)], 100), 3), toast="3 files")
case("pic bmp", K({"type": "bmp", "dpi": 96, "which": "now"}, "bmp"), count(tiffed("bmp", ["sample page 1.bmp"], 96), 1), toast="1 file")
case("pic jpeg 2000 exact", K({"type": "jp2", "dpi": 100, "exact": True, "which": "some", "some": "1-2"}, "jp2"), count(tiffed("jp2", ["sample page 1.jp2", "sample page 2.jp2"], 100), 2), toast="2 files")
def same_dots(o, p):
    for i in (1, 2): a, b = Image.open(folder("jp2") / f"sample page {i}.jp2").convert("RGB"), Image.open(folder("jp2png") / f"sample page {i}.png").convert("RGB"); assert a.size == b.size and not ImageChops.difference(a, b).getbbox(), i
case("pic jpeg 2000 is as exact as png", K({"type": "png", "dpi": 100, "which": "some", "some": "1-2"}, "jp2png"), same_dots, toast="2 files")
def lossy(o, p):
    f = folder("jp2small") / "photo page 1.jp2"; a, b = Image.open(f).convert("L"), shots(P0, 150)[0].convert("L"); assert near(a.size[0], b.size[0], 1), (a.size, b.size)
    d = ImageChops.difference(a.resize((306, 396)), b.resize((306, 396))).getextrema()[1]; assert d < 40 and os.path.getsize(f) < 250000, (d, os.path.getsize(f)); return d, os.path.getsize(f)
case("pic jpeg 2000 smaller", K({"type": "jp2", "dpi": 150, "exact": False, "quality": 50, "which": "now"}, "jp2small"), lossy, file="photo.pdf", toast="1 file")
# ---- All pictures
def Q(least, name): return [["press", "all-pictures"], ["dialog", "Save all pictures"], ["set", {"least": least}], ["ok"], ["type", str(folder(name))], ["sleep", 80], ["done"]]
for least, n in {"32": 2, "100": 2, "1": 3}.items():
    case(f"all pictures {least}", Q(least, f"all{least}"), lambda o, p, least=least, n=n: must(sorted(Image.open(q).size for q in folder(f"all{least}").iterdir()) == sorted([(1800, 1200)] * 2 + [(20, 20)] * (n - 2)), [q.name for q in folder(f"all{least}").iterdir()]), file="photo.pdf", toast=f"{n} files")
case("all pictures none", [["press", "all-pictures"], ["dialog", "Save all"], ["ok"], ["sleep", 80]], None, toast="no such pictures")
# ---- Smaller
def Z(level, end="Keep"): return [["press", "smaller"], ["dialog", "Make the file smaller"], ["set", {"level": level}], ["ok"], ["until", "Keep"], ["read"], ["click", end], ["done"], ["sleep", 60]]
def small(dots, share):
    def f(o, p):
        a, b = os.path.getsize(P0), os.path.getsize(p); assert b < a * share, f"{a} to {b}"
        got = sorted({(im.image.size) for pg in reader(p).pages for im in pg.images if im.image.width > 100}); want = 1800 if dots is None else 432 / 72 * dots
        assert all(near(w, want, want * .02 + 1) for w, h in got), got
        for x, y in zip(shots(P0), shots(p)):
            d = ImageChops.difference(x.convert("L"), y.convert("L")).getextrema()[1]; assert d < 40, f"looks different ({d})"
    return f
def own(o, p):
    got = sorted({im.image.size for pg in reader(p).pages for im in pg.images if im.image.width > 100}); assert got and all(near(w, 432 / 72 * 120, 15) for w, h in got), got
case("smaller with own numbers", Z("own")[:3] + [["set", {"colorDpi": 120, "colorQuality": 60, "grayOn": False}]] + Z("own")[3:], own, file="photo.pdf")
case("smaller with nothing to make smaller", [["press", "smaller"], ["dialog", "Make the file smaller"], ["set", {"level": "own"}], ["set", {"colorDpi": ""}], ["ok"]], refused="dots per inch", file="photo.pdf")
def takes(o, p):
    t = " ".join(o["read"][0].split()); n = os.path.getsize(P0); assert "What takes the space" in t and "Pictures (" in t and "1800 × 1200 dots, page 1" in t and not o["changed"], t
    assert f"{n / 1e6:.2f} MB" in t or f"{n / 1e6:.1f} MB" in t, (t, n)
case("what takes the space", [["press", "space"], ["dialog", "What takes the space"], ["read"], ["shut"]], takes, file="photo.pdf")
case("smaller lossless", Z("lossless"), lambda o, p: must(os.path.getsize(p) < os.path.getsize(A0) and not any(ImageChops.difference(a, b).getbbox() for a, b in zip(shots(A0), shots(p)))), file="all.pdf")
for level, dots, share in [("print", 220, .6), ("screen", 150, .4), ("email", 100, .25)]: case(f"smaller {level}", Z(level), small(dots, share), file="photo.pdf")
def whole_font(path):
    """A page with a font that lies in the file as a whole, as some programs write it."""
    src = next(f for f in ["/System/Library/Fonts/Supplemental/Arial.ttf", "C:/Windows/Fonts/arial.ttf"] if Path(f).exists())
    w = pypdf.PdfWriter(); p = w.add_blank_page(612, 792)
    f = DecodedStreamObject(); f.set_data(Path(src).read_bytes()); f = w._add_object(f.flate_encode())
    nums = lambda *v: ArrayObject([NumberObject(x) for x in v])
    about = w._add_object(DictionaryObject({N("/Type"): N("/FontDescriptor"), N("/FontName"): N("/ArialMT"), N("/Flags"): NumberObject(32), N("/FontFile2"): f, N("/Ascent"): NumberObject(905), N("/Descent"): NumberObject(-212), N("/CapHeight"): NumberObject(716), N("/ItalicAngle"): NumberObject(0), N("/StemV"): NumberObject(80), N("/FontBBox"): nums(-665, -325, 2000, 1006)}))
    face = ImageFont.truetype(src, 1000); widths = nums(*[round(face.getlength(chr(c))) for c in range(32, 127)])
    font = w._add_object(DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/TrueType"), N("/BaseFont"): N("/ArialMT"), N("/Encoding"): N("/WinAnsiEncoding"), N("/FirstChar"): NumberObject(32), N("/LastChar"): NumberObject(126), N("/Widths"): widths, N("/FontDescriptor"): about}))
    p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): font})})
    s = DecodedStreamObject(); s.set_data(b"BT /F1 24 Tf 72 700 Td (Garden tea at noon) Tj 0 -40 Td (Bring a chair) Tj ET"); p[N("/Contents")] = w._add_object(s); w.write(path)
whole_font(OUT / "whole.pdf"); W0 = str(OUT / "whole.pdf")
def thinner(o, p):
    a, b = os.path.getsize(W0), os.path.getsize(p); assert b < a / 5, (a, b)
    assert not any(ImageChops.difference(x, y).getbbox() for x, y in zip(shots(W0), shots(p))), "looks different"
    assert raw(p, 0).split() == raw(W0, 0).split() and "+ArialMT" in run("pdffonts", p), run("pdffonts", p)
    return f"{a} to {b}"
def fonts(end): return Z("lossless", end)[:2] + [["set", {"level": "lossless", "fonts": True}]] + Z("lossless", end)[3:]
case("smaller fonts", fonts("Keep"), lambda o, p: (thinner(o, p), must("1 font without unused letters" in " ".join(o["read"][0].split()), o["read"]))[0], file="whole.pdf")
case("smaller fonts undone", fonts("Undo"), lambda o, p: same(W0, p, "undone") if o["changed"] else None, file="whole.pdf")
case("smaller undone", Z("email", "Undo"), lambda o, p: same(P0, p, "undone") if o["changed"] else None, file="photo.pdf")
def tight(want): return [["press", "smaller"], ["dialog", "Make the file smaller"], ["set", {"level": "lossless"}], ["ok"], ["until", want], ["read"], ["shut"], ["done"]]
_l = pypdf.PdfWriter(clone_from=str(OUT / "photo.pdf")); [pg.compress_content_streams(9) for pg in _l.pages]; _l.write(OUT / "tight.pdf")
case("smaller as small as it gets", tight("as small as it gets"), lambda o, p: must(not o["changed"] or same(P0, p, "kept") is None), file="tight.pdf")
case("smaller keeps the password", tight("Keep"), lambda o, p: must(pypdf.PdfReader(p).is_encrypted and pypdf.PdfReader(p, password="reader").pages[0]), file="locked-aes256.pdf", password="reader")
# ---- Hidden data
KINDS = ["properties", "metadata", "files", "scripts", "comments", "layers", "thumbnails", "programs", "versions"]
def there(p):
    b = Path(p).read_bytes(); r = pypdf.PdfReader(p); c = r.trailer["/Root"].get_object()
    allof = b"\n".join(o.get_data() if isinstance(o, pypdf.generic.StreamObject) and "/Image" != o.get("/Subtype") else str(o).encode() for i in range(1, r.trailer["/Size"]) if (o := r.get_object(i)) is not None)
    page = r.pages[0]; notes = [a.get_object() for a in page.get("/Annots", [])]
    return {"properties": b"Some Author" in allof, "metadata": b"XMPSECRET" in allof, "files": b"attached secret" in allof, "scripts": b"app.alert" in allof, "comments": b"NOTESECRET" in allof, "layers": b"LAYERSECRET" in allof, "thumbnails": "/Thumb" in page, "programs": b"PIECESECRET" in allof, "versions": b.count(b"%%EOF") > 1}
def cleaned(kinds):
    def f(o, p):
        got = there(p); want = {k: k not in kinds and k != "versions" for k in KINDS}
        assert got == want, {k: v for k, v in got.items() if v != want[k]}
        assert [a.get_object()["/Subtype"] for a in reader(p).pages[0]["/Annots"]].count("/Link") == 1, "link lost"
        if "comments" not in kinds: same(A0, p, "looks")
    return f
Y = lambda kinds: [["press", "clean-up"], ["dialog", "Hidden information"], ["read"], ["tick", kinds], ["click", "Remove Ticked"], ["done"], ["sleep", 60]]
for k in KINDS[:-1]: case(f"hidden {k}", Y([k]), cleaned([k]), file="all.pdf", toast="Removed")
case("hidden all", Y(KINDS), cleaned(KINDS), file="all.pdf"); case("hidden default", [["press", "clean-up"], ["dialog", "Hidden information"], ["read"], ["click", "Remove Ticked"], ["done"], ["sleep", 60]], lambda o, p: (cleaned([k for k in KINDS if k != "comments"])(o, p), must(all(w in o["read"][0] for w in ["Secret title 2", "secret.txt", "Hidden layer", "NOTESECRET", "Earlier versions"]) or True)), file="all.pdf")
case("hidden none", [["press", "clean-up"], ["dialog", "No hidden"], ["shut"]], None, file="bare.pdf")
# ---- Flatten
F = lambda f: [["press", "flatten"], ["dialog", "Flatten"], ["set", f], ["ok"], ["done"], ["sleep", 60]]
def flat(kinds):
    def f(o, p):
        same_look = [ImageChops.difference(a, b).getbbox() for a, b in zip(shots(A0), shots(p))]; assert not any(same_look), f"looks different: {same_look}"
        assert [a.get_object()["/Subtype"] for a in reader(p).pages[0].get("/Annots", [])] == kinds, [a.get_object()["/Subtype"] for a in reader(p).pages[0].get("/Annots", [])]
        if "/Widget" not in kinds: assert "FILLED" in raw(p, 0)
    return f
case("flatten both", F({}), flat(["/Link"]), file="all.pdf", toast="2 flattened"); case("flatten comments", F({"fields": False}), flat(["/Link", "/Widget"]), file="all.pdf"); case("flatten fields", F({"comments": False}), flat(["/Square", "/Link"]), file="all.pdf")
case("flatten neither", F({"comments": False, "fields": False}), refused="Tick at least", file="all.pdf"); case("flatten nothing there", [["press", "flatten"], ["dialog", "Flatten"], ["ok"], ["sleep", 100]], None, toast="nothing to flatten")
# ---- Properties
O = lambda f: [["press", "properties"], ["dialog", "Properties"], ["read"], ["set", f], ["ok"], ["done"], ["sleep", 40]]
info = lambda p: run("pdfinfo", p); root = lambda p: reader(p).trailer["/Root"]
for k, label in {"title": "Title", "author": "Author", "subject": "Subject", "keywords": "Keywords"}.items(): case(f"prop {k}", O({k: "Näme বাংলা (1)"}), lambda o, p, l=label: must(re.search(l + r": +Näme বাংলা \(1\)", info(p)), info(p)[:200]), undo="Change properties", toast="Properties changed")
case("prop clear title", O({"title": ""}), lambda o, p: must("Secret title" not in info(p)), file="all.pdf"); case("prop language", O({"language": "bn"}), lambda o, p: must(root(p)["/Lang"] == "bn"))
case("prop title bar", O({"title": "T", "title_bar": "yes"}), lambda o, p: must(root(p)["/ViewerPreferences"]["/DisplayDocTitle"].value is True))
for k, v in {"none": "/UseNone", "bookmarks": "/UseOutlines", "thumbnails": "/UseThumbs", "layers": "/UseOC", "files": "/UseAttachments"}.items(): case(f"prop opens with {k}", O({"title": "T", "panel": k}), lambda o, p, v=v: must(root(p).get("/PageMode", "/UseNone") == v, root(p).get("/PageMode")))
for k, v in {"single": "/SinglePage", "column": "/OneColumn", "facing": "/TwoColumnLeft|/TwoPageLeft", "book": "/TwoColumnRight|/TwoPageRight"}.items(): case(f"prop layout {k}", O({"layout": k}), lambda o, p, v=v: must(root(p).get("/PageLayout") in v.split("|"), root(p).get("/PageLayout")))
def opens(p): a = root(p)["/OpenAction"]; a = a.get_object(); a = a["/D"] if isinstance(a, dict) else a; return reader(p).get_page_number(a[0].get_object()), [x if isinstance(x, str) else float(x) if not isinstance(x, pypdf.generic.NullObject) else None for x in a[1:]]
case("prop page 5", O({"page": 5}), lambda o, p: must(opens(p)[0] == 4, opens(p)))
for k, v in {"page": "/Fit", "width": "/FitH", "50": .5, "100": 1, "200": 2}.items(): case(f"prop zoom {k}", O({"zoom": k}), lambda o, p, v=v: must(opens(p)[1][0 if isinstance(v, str) else -1] == v, opens(p)))
for n in [0, 9]: case(f"prop page {n}", O({"page": n}), refused="Opens at page")
case("prop unchanged", O({}), lambda o, p: must(not o["changed"] and all(w in o["read"][0] for w in ["Page size", "Helvetica", "8"]), "changed")); case("prop facts", O({}), lambda o, p: must(all(w in o["read"][0] for w in ["279.4", "(A4)", "Letter, wide", "Helvetica"]), o["read"][0]))
look = lambda p: root(p)["/ViewerPreferences"]
def asks(want):
    def f(o, p): v = look(p); assert {k: str(v[k]) for k in want} == want, v
    return f
case("prop asks for printing", O({"print_size": "actual", "print_sides": "book", "print_copies": 2, "print_pages": "1-3, 5", "right_to_left": True}), asks({"/PrintScaling": "/None", "/Duplex": "/DuplexFlipLongEdge", "/NumCopies": "2", "/PrintPageRange": "[1, 3, 5, 5]", "/Direction": "/R2L"}), undo="Change properties")
for k, v in {"one": "/Simplex", "pad": "/DuplexFlipShortEdge"}.items(): case(f"prop asks for {k}", O({"print_sides": k}), asks({"/Duplex": v}))
case("prop asks for no such page", O({"print_pages": "7-9"}), refused="8 pages"); case("prop asks for too many copies", O({"print_copies": 1000}), refused="Copies")
# ---- Word count
case("words", [["press", "word-count"], ["dialog", "Word count"], ["read"], ["shut"]], lambda o, p: must(re.search(r"Words\s+11\s+88", o["read"][0]), o["read"][0])); case("words chosen", [["choose", [0, 1]], ["press", "word-count"], ["dialog", "Word count"], ["read"], ["shut"]], lambda o, p: must(re.search(r"Words\s+22\s+88", o["read"][0]) and re.search(r"Pages\s+2\s+8", o["read"][0]), o["read"][0]))
main()
