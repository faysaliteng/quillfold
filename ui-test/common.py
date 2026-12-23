"""What all checks share: a sample document, and ways to look at a PDF that do not use Quillfold's own engine."""
import collections, functools, hashlib, io, json, multiprocessing, os, random, re, shutil, subprocess, sys, time, zlib, threading
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFont
import logging, pypdf
logging.getLogger("pypdf").setLevel(logging.CRITICAL)
Image.MAX_IMAGE_PIXELS = None
from pypdf.generic import ArrayObject, DecodedStreamObject, DictionaryObject, FloatObject, NameObject, NumberObject, TextStringObject

HERE = Path(__file__).resolve().parent
SUITE = Path(sys.argv[0]).stem
# Each set has a folder of its own, so that one can be prepared or judged while another runs.
OUT = HERE / "out" / SUITE; OUT.mkdir(parents=True, exist_ok=True)
FILES = OUT / f"files-{SUITE}"
MADE = OUT / f"made-{SUITE}"          # folders the window writes into
SAMPLES = HERE.parent / "tests-pdf"
MM = 72 / 25.4
N = NameObject

def run(*a):
    return subprocess.run([str(x) for x in a], capture_output=True, text=True, timeout=60).stdout

# ---- The sample: eight sheets, each different in some way that has gone wrong in one program or another

def sample(path):
    w = pypdf.PdfWriter()
    font = w._add_object(DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica")}))
    shapes = [((0, 0, 612, 792), 0), ((0, 0, 612, 792), 0), ((0, 0, 792, 612), 0), ((0, 0, 612, 792), 90), ((100, 100, 712, 892), 0), ((0, 0, 595.28, 841.89), 0), ((0, 0, 612, 792), 180), ((0, 0, 612, 792), 0)]
    for k, (box, turn) in enumerate(shapes):
        p = w.add_blank_page(box[2] - box[0], box[3] - box[1])
        p[N("/MediaBox")] = ArrayObject([FloatObject(v) for v in box])
        if turn:
            p[N("/Rotate")] = NumberObject(turn)
        x, y, h = box[0], box[1], box[3] - box[1]
        body = f"q 0.85 g {x+200} {y+h/2-60:.2f} 200 120 re f Q BT /F1 20 Tf {x+72} {y+h*0.7:.2f} Td (Sheet {k+1}) Tj ET BT /F1 11 Tf {x+72} {y+h*0.7-24:.2f} Td (Plain words on this sheet stay as they are.) Tj ET"
        if k == 7:
            body = "2 0 0 2 0 0 cm 0.5 0 0 0.5 0 0 cm " + body + " 3 0 0 3 50 50 cm 1 0 0 rg"      # Leaves its settings behind.
        s = DecodedStreamObject(); s.set_data(body.encode())
        p[N("/Contents")] = w._add_object(s)
        p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): font})})
    a = w.add_outline_item("First part", 0); w.add_outline_item("Inside", 1, parent=a)
    w.add_outline_item("Second part", 3); w.add_outline_item("Third: part/three", 6)
    w.write(path)

def pictures():
    a = Image.new("RGBA", (200, 100), (0, 0, 0, 0)); ImageDraw.Draw(a).ellipse((0, 0, 199, 99), fill=(0, 0, 255, 255)); a.save(OUT / "oval.png")
    Image.new("RGB", (100, 200), (0, 160, 0)).save(OUT / "green.jpg", quality=95)

def with_everything(path):
    """The sample with every kind of hidden thing, comments, a form field and an earlier version."""
    w = pypdf.PdfWriter(clone_from=OUT / "sample.pdf"); T = TextStringObject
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
def photo(path):
    """Two pages with one 1800 × 1200 photo, 300 dots per inch, once as JPEG and once exact, and a small icon."""
    random.seed(4); im = Image.effect_noise((180, 120), 60).resize((1800, 1200), Image.BICUBIC); im = Image.merge("RGB", (im, im.rotate(180), im.transpose(Image.FLIP_LEFT_RIGHT)))
    w = pypdf.PdfWriter(); j = io.BytesIO(); im.save(j, "JPEG", quality=95)
    def pic(data, filt, size): s = pypdf.generic.StreamObject(); s._data = data; s.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Image"), N("/Width"): NumberObject(size[0]), N("/Height"): NumberObject(size[1]), N("/ColorSpace"): N("/DeviceRGB"), N("/BitsPerComponent"): NumberObject(8), N("/Filter"): N(filt)}); return w._add_object(s)
    a, b, c = pic(j.getvalue(), "/DCTDecode", im.size), pic(zlib.compress(im.rotate(180).tobytes()), "/FlateDecode", im.size), pic(zlib.compress(Image.new("RGB", (20, 20), (255, 0, 0)).tobytes()), "/FlateDecode", (20, 20))
    for ref in (a, b):
        p = w.add_blank_page(612, 792); s = DecodedStreamObject(); s.set_data(b"q 432 0 0 288 90 300 cm /I Do Q q 20 0 0 20 90 700 cm /S Do Q"); p[N("/Contents")] = w._add_object(s)
        p[N("/Resources")] = DictionaryObject({N("/XObject"): DictionaryObject({N("/I"): ref, N("/S"): c})})
    w.write(path)

# Every set has these. What only some of them need, they make themselves.
if sys.argv[1:] == []: sample(OUT / "sample.pdf"); pictures()

# ---- Looking at a file

ID = re.compile(rb"/ID ?\[ ?<[0-9A-Fa-f]*> ?<[0-9A-Fa-f]*> ?\]")
@functools.lru_cache(8192)
def print_of(path, _when):
    data = Path(path).read_bytes()
    # Every file gets a number of its own when it is saved. Only encrypted files depend on it.
    return hashlib.sha256(data if b"/Encrypt" in data else ID.sub(b"", data)).digest()
def once_for_each(look):
    """Files with the same content look the same, so other programs look at them only once. After undo most files are the same."""
    kept = {}
    @functools.wraps(look)
    def ask(path, *more):
        key = (print_of(str(path), os.stat(path).st_mtime_ns), *more)
        if key not in kept: kept[key] = look(str(path), *more)
        return kept[key]
    return ask

@once_for_each
def shots(path, dpi=36, _t=0):
    raw = subprocess.run(["pdftoppm", "-cropbox", "-r", str(dpi), path], capture_output=True, timeout=60).stdout
    out, at = [], 0
    while at < len(raw):
        m = re.match(rb"P6\s(\d+) (\d+)\s255\s", raw[at:at + 40]); w, h = int(m[1]), int(m[2]); at += m.end()
        out.append(Image.frombytes("RGB", (w, h), raw[at:at + w * h * 3])); at += w * h * 3
    return out

@functools.lru_cache(1024)
def day(path, window=False):
    """The day on which a file was saved. Not today: a run can go on over midnight. The clock of the window stands in Berlin
    (see run.mjs), whatever that of the computer says. Python on Windows does not know the zones, so the rule is here."""
    import datetime as dt
    at = os.path.getmtime(path)
    if not window: return dt.date.fromtimestamp(at)
    utc = dt.datetime.fromtimestamp(at, dt.timezone.utc)
    turn = lambda month: (d := dt.datetime(utc.year, month, 31, 1, tzinfo=dt.timezone.utc)) - dt.timedelta(days=(d.weekday() + 1) % 7)
    return (utc + dt.timedelta(hours=2 if turn(3) <= utc < turn(10) else 1)).date()

@once_for_each
def texts(path):
    t = run("pdftotext", "-cropbox", "-layout", path, "-").split("\f")
    return t[:-1]

@once_for_each
def facts(path): return run("pdfinfo", path)

def sheets(path):
    """Which sheets of the sample are in the file, in order. 0 for a page without one."""
    return [int(m[1]) if (m := re.search(r"Sheet (\d+)", raw(path, i))) else 0 for i in range(len(reader(path).pages))]

def reader(path):
    """One for each thread: pypdf empties its list of pages before it fills it, so another thread could find a page missing."""
    return _reader(path, threading.get_ident())
@functools.lru_cache(1024)
def _reader(path, _thread):
    return pypdf.PdfReader(path)
@functools.lru_cache(8192)
def raw(path, i):
    return reader(path).pages[i].extract_text()

def size(path, i):
    p = reader(path).pages[i]; b = p.cropbox; s = (float(b.width), float(b.height))
    return s[::-1] if (p.rotation // 90) % 2 else s

class Mark:
    """What differs between two pictures of a page: where, in points from the top left, and in which colour."""
    def __init__(self, a, b, dpi=36):
        self.same_size = a.size == b.size
        k = 72 / dpi
        self.w, self.h = b.size[0] * k, b.size[1] * k
        d = ImageChops.difference(a, b).convert("L").point(lambda v: 255 if v > 6 else 0) if self.same_size else None
        box = d.getbbox() if d else (0, 0, *b.size)
        self.box = box and tuple(v * k for v in box)
        self.count = d.histogram()[255] if d else -1
        self.seen = (a, b, d) if box and d else None
    # Most checks only ask where, so the colours are counted when somebody wants to know them.
    @functools.cached_property
    def pixels(self): return [p for p, m in zip(self.seen[1].getdata(), self.seen[2].getdata()) if m]
    @functools.cached_property
    def color(self):
        if not self.seen: return None
        n = collections.Counter(self.pixels)
        return max(set(self.pixels), key=n.__getitem__)
    @functools.cached_property
    def strong(self):
        a, b, _ = self.seen
        return max(sum(c) for _, c in ImageChops.difference(a, b).getcolors(a.width * a.height))
    @property
    def third(self):
        x, y = (self.box[0] + self.box[2]) / 2 / self.w, (self.box[1] + self.box[3]) / 2 / self.h
        return "tmb"[min(2, int(y * 3))] + "lcr"[min(2, int(x * 3))]

def marks(a, b, dpi=36):
    x, y = shots(a, dpi), shots(b, dpi)
    assert len(x) == len(y), f"{len(y)} pages, not {len(x)}"
    return [Mark(p, q, dpi) for p, q in zip(x, y)]

# ---- Cases

CASES, CHECKS = [], {}
# Pages called "Other 1" and so on, the second one wide.
def other(path, n):
    w = pypdf.PdfWriter()
    font = DictionaryObject({NameObject("/Type"): NameObject("/Font"), NameObject("/Subtype"): NameObject("/Type1"), NameObject("/BaseFont"): NameObject("/Times-Roman")})
    for k in range(n):
        p = w.add_blank_page(*((400, 300) if k == 1 else (300, 400)))
        s = DecodedStreamObject(); s.set_data(f"BT /F1 24 Tf 40 150 Td (Other {k+1}) Tj ET".encode())
        p[NameObject("/Contents")] = w._add_object(s); p[NameObject("/Resources")] = DictionaryObject({NameObject("/Font"): DictionaryObject({NameObject("/F1"): font})})
    w.write(path)

def case(name, steps, check=None, *, file="sample.pdf", refused=None, toast=None, undo=None, **more):
    """`check(o, path)` looks at the file; it raises what is wrong."""
    assert name not in CHECKS, name
    assert "/" not in name
    f = str(OUT / file) if (OUT / file).exists() else str(SAMPLES / file)
    CASES.append({"name": name, "file": f, "steps": steps, **more})
    CHECKS[name] = dict(check=check, refused=refused, toast=toast, undo=undo, file=f)

def prepare():
    for d in (FILES, MADE):
        for f in d.glob("**/*"):
            if f.is_file(): f.unlink()
        d.mkdir(parents=True, exist_ok=True)
    for f in OUT.glob(f"results-{SUITE}-*.json"): f.unlink()
    (OUT / f"cases-{SUITE}.json").write_text(json.dumps({"id": time.time_ns() // 1000000, "out": str(FILES), "cases": CASES}))
    print(len(CASES), "cases")

def folder(name):
    """An empty folder for a case that writes files. It is emptied before every run."""
    d = MADE / name; d.mkdir(parents=True, exist_ok=True); return d

def must(ok, say=""):
    assert ok, say
def near(a, b, by): return abs(a - b) <= by

def same(a, b, what):
    if print_of(str(a), os.stat(a).st_mtime_ns) == print_of(str(b), os.stat(b).st_mtime_ns): return
    assert [i.size for i in shots(a)] == [i.size for i in shots(b)], f"{what}: other pages than before"
    for i, (p, q) in enumerate(zip(shots(a), shots(b))):
        assert ImageChops.difference(p, q).getbbox() is None, f"{what}: page {i+1} looks different"
    assert texts(a) == texts(b), f"{what}: other text"

def judge(o):
    """Says what is wrong with a case, or None."""
    c, how = CHECKS[o["name"]], CASES_BY[o["name"]]
    path = str(FILES / f"{o['name']}.pdf")
    try:
        assert not o.get("error"), o["error"]
        assert "bad argument" not in (o.get("toast") or ""), o["toast"]
        assert "still open" not in (o.get("toast") or "") or c["toast"], f"not applied: {o['toast']}"
        assert not o.get("fresh"), "the text is still open at the end"
        if c["refused"] is not None:
            assert o.get("refused"), "was not refused"
            assert re.search(c["refused"], o["refused"]), f"refused with: {o['refused']}"
            assert not o["changed"], "changed the document all the same"
        else:
            assert not o.get("refused"), f"refused: {o.get('refused')}"
            assert not o.get("preview"), f"preview says: {o.get('preview')}"
            if o["changed"]:
                if not (how.get("password") or how.get("free") or how.get("last")): assert "Error" not in facts(path) and len(reader(path).pages), "broken file"
                if not how.get("before") and not (how.get("password") or how.get("free") or how.get("last")): same(c["file"], path[:-4] + ".undo.pdf", "undo")
                if not (how.get("password") or how.get("free") or how.get("last")): same(path, path[:-4] + ".redo.pdf", "redo")
            if c["check"]: c["check"](o, path)
        if c["toast"]: assert re.search(c["toast"], o.get("toast") or ""), f"says: {o.get('toast')}"
        if c["undo"]: assert o["undo"] == c["undo"], f"undo is called {o['undo']}"
    except AssertionError as e: return str(e) or "check failed"
    except Exception as e: return f"{type(e).__name__}: {e}"

def verify():
    want = json.loads((OUT / f"cases-{SUITE}.json").read_text())["id"]
    parts = [json.loads(f.read_text()) for f in sorted(OUT.glob(f"results-{SUITE}-*.json"))]
    assert parts and all(p["id"] == want for p in parts), "these results are of another run"
    assert len(parts) == parts[0]["parts"], f"{len(parts)} of {parts[0]['parts']} parts have ended"
    results = [o for p in parts for o in p["results"]]
    # Windows cannot copy a running process, and the checks are functions that cannot be sent to another one.
    n = max(2, min(8, os.cpu_count() or 4))
    with ThreadPoolExecutor(n) if sys.platform == "win32" else ProcessPoolExecutor(n, multiprocessing.get_context("fork")) as pool: said = list(pool.map(judge, results, chunksize=4))
    bad = [(o["name"], w) for o, w in zip(results, said) if w]
    print(f"{SUITE}: {len(results) - len(bad)} passed, {len(bad)} failed, {len(CASES) - len(results)} not run")
    how = {o["name"]: o.get("hits") or [] for o in results}
    for n, w in bad: print(f"  {n}: {w[:240]}" + "".join(f"\n      {h[:150]}" for h in how[n][-12:]))
    (OUT / f"passed-{SUITE}.txt").write_text("".join(o["name"] + "\n" for o, w in zip(results, said) if not w))
    return bad

CASES_BY = {}
def main():
    if __name__ == "__mp_main__" or sys.argv[1:] == ["none"]: return
    CASES_BY.update({c["name"]: c for c in CASES})
    if sys.argv[1:] == ["check"]:
        try: sys.exit(1 if verify() else 0)
        except AssertionError as e: sys.exit(f"{SUITE}: {e}")
    prepare()
