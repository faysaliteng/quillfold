"""Makes the files that speed.mjs opens: long, full, heavy and with many parts, in ways that real files are. They are made
once and stay in `out/speed`. `python3 speed.py small` makes shorter ones for the check that runs with every change."""
import io, random, sys, zlib
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent / "out" / "speed"
WORDS = "the of and to in is that for it as was with be by on not he his but at are this have from or had an they which one you were all her she there would their we him been has when who will no more if out so up said what its about than into them can only other time new some could these two may first then do any like my now over such our man me even most made after also did many off before must well back through years much where your way down should because long each just state people too mr good world make very year still see own work men day get here old between both life being under three never know same last another while us might great go".split()
HELVETICA = b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>"


class File:
    """Writes the objects of a PDF one after the other. Libraries take minutes for these sizes."""
    def __init__(self):
        self.parts, self.at, self.size = [b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n"], {}, 15
        self.next = 3
        self.pages = []

    def new(self):
        self.next += 1
        return self.next - 1

    def put(self, body, n=None):
        n = n or self.new()
        data = b"%d 0 obj\n%s\nendobj\n" % (n, body)
        self.at[n] = self.size
        self.parts.append(data)
        self.size += len(data)
        return n

    def stream(self, data, more=b"", pack=True, n=None):
        if pack: data, more = zlib.compress(data, 6), more + b"/Filter/FlateDecode"
        return self.put(b"<<%s/Length %d>>stream\n%s\nendstream" % (more, len(data), data), n)

    def page(self, content, resources, size=(612, 792), more=b""):
        s = self.stream(content.encode("latin-1"))
        self.pages.append(self.put(b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 %g %g]/Contents %d 0 R/Resources<<%s>>%s>>" % (*size, s, resources, more)))
        return self.pages[-1]

    def save(self, name, more=b""):
        self.put(b"<</Type/Catalog/Pages 2 0 R%s>>" % more, 1)
        self.put(b"<</Type/Pages/Count %d/Kids[%s]>>" % (len(self.pages), b" ".join(b"%d 0 R" % p for p in self.pages)), 2)
        table = b"".join(b"%010d 00000 n \n" % self.at[n] for n in range(1, self.next))
        end = b"xref\n0 %d\n0000000000 65535 f \n%strailer\n<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % (self.next, table, self.next, self.size)
        part = OUT / f"{name}.part"
        part.write_bytes(b"".join(self.parts) + end)
        part.replace(OUT / f"{name}.pdf")


def lines_of(r, n=44, words=13):
    return [" ".join(r.choice(WORDS) for _ in range(words)) for _ in range(n)]


def text(pages):
    """A long report. The word “needle” is on every fiftieth page."""
    f, r = File(), random.Random(1)
    font = f.put(HELVETICA)
    for k in range(pages):
        rows = lines_of(r)
        if k % 50 == 49: rows[20] = "Here is the needle that somebody looks for in all of these pages."
        f.page(f"BT /F1 18 Tf 60 730 Td (Part {k + 1}) Tj /F1 10.5 Tf 0 -26 Td 14.5 TL " + " ".join(f"({x}) Tj T*" for x in rows) + " ET", b"/Font<</F1 %d 0 R>>" % font)
    return f


def lines(count):
    """One sheet of a drawing."""
    f, r = File(), random.Random(2)
    font = f.put(HELVETICA)
    out = ["0.4 w"]
    x, y = 300, 400
    for k in range(count):
        if k % 40 == 0: out.append(f"{r.random():.2f} {r.random():.2f} {r.random():.2f} RG"); x, y = r.uniform(30, 1160), r.uniform(30, 810)
        u, v = min(1170, max(20, x + r.uniform(-25, 25))), min(820, max(20, y + r.uniform(-25, 25)))
        out.append(f"{x:.2f} {y:.2f} m {u:.2f} {v:.2f} l S")
        x, y = u, v
    f.page("\n".join(out) + " BT /F1 12 Tf 40 20 Td (Drawing 1) Tj ET", b"/Font<</F1 %d 0 R>>" % font, (1190, 842))
    return f


def scan(pages):
    """Pages that a scanner made: one grey picture of 200 dots per inch each, all different."""
    f, r = File(), random.Random(3)
    grain = Image.frombytes("L", (1700, 2200), random.Random(4).randbytes(1700 * 2200)).point(lambda v: 236 + v // 14)
    face = ImageFont.load_default(26)
    for k in range(pages):
        im = grain.copy()
        d = ImageDraw.Draw(im)
        for i, row in enumerate(lines_of(r, 40, 15)): d.text((170, 190 + i * 45), row, font=face, fill=r.randrange(20, 70))
        b = io.BytesIO(); im.save(b, "JPEG", quality=60)
        n = f.stream(b.getvalue(), b"/Type/XObject/Subtype/Image/Width 1700/Height 2200/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode", pack=False)
        f.page("q 612 0 0 792 0 0 cm /Im Do Q", b"/XObject<</Im %d 0 R>>" % n)
    return f


def fonts(pages):
    """Every page uses twenty fonts, which are all in the file. They are the fonts of this computer, so the file stays here."""
    f, r = File(), random.Random(5)
    folders = ["/System/Library/Fonts/Supplemental", "C:/Windows/Fonts", "/usr/share/fonts"]
    faces = [p for d in folders if Path(d).exists() for p in sorted(Path(d).rglob("*.ttf")) if p.stat().st_size < 900_000][:60]
    ids = []
    for p in faces:
        data = p.read_bytes()
        file = f.stream(data, b"/Length1 %d" % len(data))
        name = b"F" + str(len(ids)).encode()
        about = f.put(b"<</Type/FontDescriptor/FontName/%s/Flags 32/FontBBox[-200 -250 1200 950]/ItalicAngle 0/Ascent 900/Descent -220/CapHeight 700/StemV 80/FontFile2 %d 0 R>>" % (name, file))
        face = ImageFont.truetype(str(p), 1000)
        wide = b" ".join(b"%d" % face.getlength(chr(c)) for c in range(32, 127))
        ids.append(f.put(b"<</Type/Font/Subtype/TrueType/BaseFont/%s/Encoding/WinAnsiEncoding/FirstChar 32/LastChar 126/Widths[%s]/FontDescriptor %d 0 R>>" % (name, wide, about)))
    for k in range(pages):
        mine = [(k * 7 + i) % len(ids) for i in range(min(20, len(ids)))]
        rows = lines_of(r, 40, 9)
        f.page("BT 50 740 Td 17 TL " + " ".join(f"/F{mine[i % len(mine)]} 11 Tf ({x}) Tj T*" for i, x in enumerate(rows)) + " ET", b"/Font<<%s>>" % b" ".join(b"/F%d %d 0 R" % (i, ids[i]) for i in set(mine)))
    return f


def form(pages):
    """Sixty fields on every page."""
    f = File()
    font = f.put(HELVETICA)
    on = f.stream(b"0 0 0 RG 1 w 2 2 m 10 10 l 2 10 m 10 2 l S", b"/Type/XObject/Subtype/Form/BBox[0 0 12 12]")
    off = f.stream(b"", b"/Type/XObject/Subtype/Form/BBox[0 0 12 12]")
    every = []
    for k in range(pages):
        mine, page, body = [], f.next + 61, ["BT /F1 9 Tf"]
        for i in range(60):
            x, y = 50 + (i % 3) * 180, 720 - (i // 3) * 34
            body.append(f"1 0 0 1 {x} {y + 16} Tm (Field {k + 1}.{i + 1}) Tj")
            head = b"/Type/Annot/Subtype/Widget/F 4/P %d 0 R/T(f%d.%d)" % (page, k, i)
            if i % 6 == 5:
                mine.append(f.put(b"<<%s/FT/Btn/Rect[%d %d %d %d]/V/Off/AS/Off/AP<</N<</Yes %d 0 R/Off %d 0 R>>>>>>" % (head, x, y, x + 12, y + 12, on, off)))
            else:
                mine.append(f.put(b"<<%s/FT/Tx/Rect[%d %d %d %d]/DA(/F1 9 Tf 0 g)/V(Entry %d)/MK<</BC[0.6 0.6 0.6]>>/BS<</W 1/S/S>>>>" % (head, x, y, x + 160, y + 14, i)))
        s = f.next
        f.page(" ".join(body) + " ET", b"/Font<</F1 %d 0 R>>" % font, more=b"/Annots[%s]" % b" ".join(b"%d 0 R" % n for n in mine))
        assert f.pages[-1] == s + 1 == page, (f.pages[-1], page)
        every += mine
    f.fields = b"/AcroForm<</Fields[%s]/DR<</Font<</F1 %d 0 R>>>>/DA(/F1 9 Tf 0 g)/NeedAppearances true>>" % (b" ".join(b"%d 0 R" % n for n in every), font)
    return f


FULL = {"text": (text, 1000), "lines": (lines, 50000), "scan": (scan, 200), "fonts": (fonts, 60), "form": (form, 50)}
SMALL = {"text": (text, 300), "lines": (lines, 10000), "scan": (scan, 12), "form": (form, 10)}

if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    small = sys.argv[1:] == ["small"]
    for name, (make, n) in (SMALL if small else FULL).items():
        name = f"small-{name}" if small else name
        if not (OUT / f"{name}.pdf").exists():
            f = make(n)
            f.save(name, getattr(f, "fields", b""))
