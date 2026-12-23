"""The page that the real app is tried on, and what can be seen of it in pictures and in saved files."""
import subprocess
from pathlib import Path
from PIL import Image, ImageChops
from pypdf import PdfWriter
from pypdf.generic import ArrayObject, DecodedStreamObject, DictionaryObject, FloatObject, NameObject as N, TextStringObject

# Half a sheet, so that all of it is in the window. The square and the words have colours that the app itself does not use.
W, H = 612, 396
SQUARE = (60, 60, 80, 80)
WORDS = "Marigold keeps the garden"
# Where the first word has its middle, as a part of the whole line.
FIRST = 0.162
PINK, BLUE = 212, 170
GREEN = 85

def make(path, words=WORDS, models=()):
    """`models`: 3D models on the page, [(name, U3D file, (left, top, width, height))]."""
    w = PdfWriter()
    page = w.add_blank_page(W, H)
    s = DecodedStreamObject()
    x, y, a, b = SQUARE
    s.set_data(f"q 1 0 1 rg {x} {H - y - b} {a} {b} re f Q\nBT 0 0 1 rg /F1 32 Tf 60 150 Td ({words}) Tj ET".encode())
    page[N("/Contents")] = w._add_object(s)
    font = DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica"), N("/Encoding"): N("/WinAnsiEncoding")})
    page[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): w._add_object(font)})})
    notes = ArrayObject()
    for name, u3d, (x, y, a, b) in models:
        s = DecodedStreamObject()
        s.set_data(Path(u3d).read_bytes())
        s.update({N("/Type"): N("/3D"), N("/Subtype"): N("/U3D")})
        at = ArrayObject([FloatObject(v) for v in (x, H - y - b, x + a, H - y)])
        notes.append(w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/3D"), N("/Rect"): at, N("/Contents"): TextStringObject(name), N("/3DD"): w._add_object(s)})))
    if notes: page[N("/Annots")] = notes
    w.write(path)
    return Path(path)

def patch(im, hue, box=None):
    """What has this hue in a picture: left, top, right, bottom and how many dots. None if there is nothing."""
    dx, dy = (box or (0, 0))[:2]
    h, s, v = (im.crop(tuple(map(int, box))) if box else im).convert("HSV").split()
    mask = ImageChops.multiply(ImageChops.multiply(h.point(lambda a: 255 * (abs(a - hue) <= 12)), s.point(lambda a: 255 * (a > 110))), v.point(lambda a: 255 * (a > 90)))
    b = mask.getbbox()
    return b and (b[0] + int(dx), b[1] + int(dy), b[2] + int(dx), b[3] + int(dy), mask.histogram()[255])

def share(im, want):
    """How much of what is not white has this hue, or is about this red, green and blue. From 0 to 1."""
    if isinstance(want, int):
        p = patch(im, want)
        n = p[4] if p else 0
    else:
        r, g, b = (c.point(lambda v, w=w: 255 * (abs(v - w) <= 14)) for c, w in zip(im.split(), want))
        n = ImageChops.multiply(ImageChops.multiply(r, g), b).histogram()[255]
    all_ = im.convert("L").point(lambda v: 255 * (v < 250)).histogram()[255]
    return round(n / max(all_, 1), 3)
def changed(a, b):
    """How much of two pictures of the same place is not the same, from 0 to 1."""
    return ImageChops.difference(a, b).convert("L").point(lambda v: 255 * (v > 24)).histogram()[255] / a.width / a.height
def inked(im):
    """How much of the width and of the height is taken by what is not white."""
    b = im.convert("L").point(lambda v: 255 * (v < 235)).getbbox()
    return b and ((b[2] - b[0]) / im.width, (b[3] - b[1]) / im.height)

def text(path, how="-layout"):
    """All words. With "-raw" one text after the other, even if they lie on each other."""
    return " ".join(subprocess.run(["pdftotext", how, str(path), "-"], capture_output=True, check=True).stdout.decode("utf-8", "replace").split())
def page(path):
    """The first page as poppler draws it, one dot for each point."""
    out = Path(path).with_suffix("")
    subprocess.run(["pdftoppm", "-r", "72", "-singlefile", "-png", str(path), str(out)], check=True, capture_output=True)
    return Image.open(f"{out}.png").convert("RGB")
def square(path):
    """Where the pink is on the page of a saved file, and how many points of it."""
    return patch(page(path), PINK)
