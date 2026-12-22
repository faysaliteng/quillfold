"""Text recognition, pages into other kinds of files, files of other kinds into PDFs, new documents, the clipboard, and the file check.

The scans and the office files are drawn by Pillow and LibreOffice. Without LibreOffice the cases that need it are left out."""
from common import *
import base64, difflib, html, random, tempfile, unicodedata, xml.etree.ElementTree as ET, zipfile
from PIL import ImageFilter, ImageFont
Image.init()
NEW = OUT / "convert"; NEW.mkdir(parents=True, exist_ok=True)
if sys.argv[1:] == []: sample(OUT / "sample.pdf"); pictures()
OFFICE = shutil.which("soffice")
MAC = sys.platform == "darwin"
# The reader of macOS 15 knows fewer languages, reads blurred pages worse and doubts more words.
import platform
OLD = MAC and int(platform.mac_ver()[0].split(".")[0]) < 26
NEW_ONES = "nl-NL sv-SE da-DK nb-NO nn-NO no-NO fi-FI pl-PL cs-CZ ro-RO tr-TR id-ID ms-MY hi-IN mr-IN".split()
A4 = (595.28, 841.89)

def once(name):
    """Makes a sample file only if it is not there yet."""
    def wrap(f):
        p = NEW / name
        if not p.exists():
            f(p)
            assert p.exists(), name
        return f
    return wrap
def soffice(path, kind, folder=NEW):
    """What LibreOffice makes of a file."""
    ending = kind.split(":")[0]
    with tempfile.TemporaryDirectory() as t:
        subprocess.run([OFFICE, f"-env:UserInstallation=file://{t}/profile", "--headless", "--convert-to", kind, "--outdir", t, str(path)], capture_output=True, timeout=120)
        made = Path(t) / f"{Path(path).stem}.{ending}"
        assert made.exists(), f"LibreOffice does not read {Path(path).name}"
        shutil.move(made, Path(folder) / made.name)
    return Path(folder) / made.name

# ---- Samples: scans

EN = ["The invoice was sent on 14 March 2026 to the office in Leeds.", "Please pay 1,284.50 pounds before the end of the month,", "or call us between nine and five if anything is unclear.", "Quarterly results improved in every region but the north,", "where the new warehouse opened later than we had planned.", "Item 4471-B is out of stock until further notice."]
FACE = next((f for f in ["/System/Library/Fonts/Supplemental/Georgia.ttf", "C:/Windows/Fonts/georgia.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"] if Path(f).exists()))
def scan(lines=EN, lean=0, turn=0, size=34, soft=0, noise=False):
    im = Image.new("RGB", (1700, 2200), (250, 248, 240)); d = ImageDraw.Draw(im)
    for k, l in enumerate(lines): d.text((200, 220 + k * int(size * 1.7)), l, font=ImageFont.truetype(FACE, size), fill=(30, 30, 35))
    d.rectangle((200, 1200, 700, 1400), outline=(20, 20, 20), width=4)
    if lean: im = im.rotate(-lean, fillcolor=(250, 248, 240), resample=Image.BICUBIC)
    if turn: im = im.rotate(-90 * turn, expand=True)
    if soft: im = im.filter(ImageFilter.GaussianBlur(soft))
    if noise:
        r = random.Random(3); px = im.load()
        for _ in range(90000): px[r.randrange(im.width), r.randrange(im.height)] = (r.randrange(120, 220),) * 3
    return im
def scans(path, *ims): ims[0].save(path, resolution=200, save_all=True, append_images=ims[1:])
def join(path, *files):
    w = pypdf.PdfWriter()
    for f in files: w.append(f)
    w.write(path)

@once("mix.pdf")
def _(p):
    """A scan, one that leans, one on its side, and a page of real text."""
    scans(NEW / "three.pdf", scan(), scan(lean=2.5, noise=True), scan(turn=1)); sample(NEW / "s.pdf")
    w = pypdf.PdfWriter(); w.append(NEW / "three.pdf"); w.append(NEW / "s.pdf", pages=(0, 1)); w.write(p)
SAMPLE = {"clean": {}, "leaning 2.5°": dict(lean=2.5, noise=True), "leaning -4°": dict(lean=-4), "on its side": dict(turn=1), "upside down": dict(turn=2), "on its other side": dict(turn=3), "small letters": dict(size=17), "blurred a little": dict(soft=2), "blurred": dict(soft=4), "blurred a lot": dict(soft=6)}
@once("samples.pdf")
def _(p): scans(p, *[scan(**k) for k in SAMPLE.values()])
@once("half.pdf")
def _(p):
    """Real text, and a picture with other words on the same page."""
    scans(NEW / "word.pdf", scan(["Words inside of the picture"]).crop((150, 180, 1250, 320)))
    w = pypdf.PdfWriter(clone_from=NEW / "s.pdf"); page = w.pages[0]
    page.merge_transformed_page(pypdf.PdfReader(NEW / "word.pdf").pages[0], pypdf.Transformation().translate(72, 150))
    while len(w.pages) > 1: w.remove_page(w.pages[1])
    w.write(p)
TRUTH = {
    "de-DE": "Die Straße über den Fluss ist seit gestern für alle Fahrzeuge gesperrt. Fußgänger können die alte Brücke am Mühlenweg benutzen.",
    "fr-FR": "L'été dernier, nous avons visité un château près de Tours. Le guide parlait très lentement, et même les élèves ont tout compris.",
    "es-ES": "El niño comió piñas y años después volvió a España. ¿Dónde está la estación más cercana? Mañana saldrá un autobús a las siete.",
    "it-IT": "La città è più tranquilla durante l'estate. Perché non andiamo al mercato domani mattina? Così potremo comprare frutta fresca.",
    "pt-BR": "A reunião começará às nove horas da manhã. Não se esqueça de trazer o relatório e as informações sobre a produção de maçãs.",
    "nl-NL": "De fiets staat al een week achter het huis. Morgen brengen wij hem naar de werkplaats, want de rem werkt niet goed meer.",
    "sv-SE": "Vi åker till skärgården på lördag om vädret är bra. Båten går från bryggan klockan tio, och färden tar ungefär två timmar.",
    "da-DK": "Børnene løber gennem skoven og finder små røde bær. Om aftenen spiser vi suppe og læser en god bog ved vinduet.",
    "nb-NO": "Været blir bedre i løpet av uken, og på fjellet er det fortsatt snø. Husk å ta med varme klær og nok mat.",
    "nn-NO": "Eg veit ikkje kvar dei bur no, men vi kjem til å sjå dei att når vegen over fjellet er open om våren.",
    "no-NO": "Toget går fra stasjonen klokken ni. Vi må kjøpe billetter før vi reiser, og ta med noe å spise på veien.",
    "fi-FI": "Järven ranta on kaunis syksyllä. Metsässä kasvaa sieniä ja marjoja, ja illalla sytytämme tulen mökin viereen.",
    "pl-PL": "Zażółć gęślą jaźń to zdanie ze wszystkimi polskimi znakami. Jutro pójdziemy do sklepu i kupimy świeży chleb oraz mleko.",
    "cs-CZ": "Příliš žluťoučký kůň úpěl ďábelské ódy. Zítra ráno pojedeme vlakem do města a navštívíme staré muzeum.",
    "ro-RO": "Mâine dimineață mergem în oraș să cumpărăm pâine și brânză. Trenul pleacă din gară la ora opt și jumătate.",
    "tr-TR": "Yarın sabah erkenden pazara gideceğiz ve taze sebze alacağız. Çocuklar bahçede oynuyor, güneş çok güzel parlıyor.",
    "vi-VT": "Ngày mai chúng tôi sẽ đi chợ mua rau tươi và trái cây. Thời tiết hôm nay rất đẹp, trời xanh và có gió nhẹ.",
    "id-ID": "Besok pagi kami pergi ke pasar untuk membeli sayur dan buah segar. Cuaca hari ini sangat cerah dan angin bertiup pelan.",
    "ms-MY": "Kami akan pergi ke perpustakaan pada hari Sabtu. Buku yang dipinjam mesti dipulangkan sebelum akhir bulan ini.",
    "ru-RU": "Сегодня хорошая погода, и мы идём гулять в парк. Завтра утром поезд отправляется в девять часов, поэтому нужно встать раньше.",
    "uk-UA": "Сьогодні гарна погода, і ми йдемо гуляти до парку. Завтра вранці потяг вирушає з нового вокзалу.",
    "ar-SA": "الطقس جميل اليوم وسوف نذهب إلى الحديقة. يغادر القطار صباح الغد في الساعة التاسعة من المحطة الجديدة.",
    "ars-SA": "الطقس جميل اليوم وسوف نذهب إلى الحديقة مع الأصدقاء في المساء بعد العمل.",
    "hi-IN": "आज मौसम बहुत अच्छा है और हम पार्क में घूमने जा रहे हैं। कल सुबह ट्रेन नौ बजे नए स्टेशन से चलेगी।",
    "mr-IN": "आज हवामान खूप छान आहे आणि आम्ही बागेत फिरायला जात आहोत. उद्या सकाळी गाडी नऊ वाजता सुटेल.",
    "th-TH": "วันนี้อากาศดีมาก เราจะไปเดินเล่นที่สวนสาธารณะ พรุ่งนี้เช้ารถไฟออกเวลาเก้าโมง",
    "ja-JP": "今日は天気がとても良いので、公園を散歩します。明日の朝、電車は九時に新しい駅から出発します。",
    "ko-KR": "오늘은 날씨가 아주 좋아서 공원으로 산책을 갑니다. 내일 아침 기차는 아홉 시에 새 역에서 출발합니다.",
    "zh-Hans": "今天天气很好，我们去公园散步。明天早上火车九点从新的车站出发，请大家不要迟到。",
    "zh-Hant": "今天天氣很好，我們去公園散步。明天早上火車九點從新的車站出發，請大家不要遲到。",
    "yue-Hans": "今日天气好好，我哋去公园散步。听朝九点火车喺新嘅车站开出，大家唔好迟到。",
    "yue-Hant": "今日天氣好好，我哋去公園散步。聽朝九點火車喺新嘅車站開出，大家唔好遲到。",
    "en-US": " ".join(EN[:3]),
    "bn-BD": "আজ আবহাওয়া খুব সুন্দর এবং আমরা পার্কে হাঁটতে যাচ্ছি। আগামীকাল সকালে ট্রেন নয়টায় নতুন স্টেশন থেকে ছাড়বে।",
}
ORDER = ["en-US"] + [k for k in TRUTH if k != "en-US"]
CHROME = next((c for c in [os.environ.get("CHROME", ""), "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "C:/Program Files/Google/Chrome/Application/chrome.exe"] if Path(c).is_file()), None)
@once("langs.pdf")
def _(p):
    """A page for every language: set by Chrome, which finds a font for each, and photographed by poppler."""
    page = lambda k: f'<p lang="{k}" dir="auto" style="font:16pt/1.6 Arial, sans-serif;break-before:page">{html.escape(TRUTH[k])}</p>'
    (NEW / "langs-text.html").write_text('<html><head><meta charset="utf-8"></head><body>' + "".join(map(page, ORDER)) + "</body></html>", encoding="utf-8")
    with tempfile.TemporaryDirectory() as t: subprocess.run([CHROME, "--headless=new", f"--user-data-dir={t}", "--no-first-run", "--disable-sync", "--disable-background-networking", "--no-pdf-header-footer", f"--print-to-pdf={NEW / 'langs-text.pdf'}", (NEW / "langs-text.html").as_uri()], capture_output=True, timeout=120)
    ims = shots(str(NEW / "langs-text.pdf"), 200); assert len(ims) == len(ORDER), len(ims)
    scans(p, *ims)

for _l in ["ar-SA", "ja-JP", "ru-RU"]:
    @once(f"two-{_l}.pdf")
    def _(p):
        """A page with this language above German."""
        a, b = (shots(str(NEW / "langs-text.pdf"), 200)[ORDER.index(k)] for k in (_l, "de-DE")); im = a.copy()
        im.paste(b.crop((0, 0, b.width, 500)), (0, 700)); scans(p, im)

# ---- Samples: a document with a bit of everything, and office files

PRICES = [["Tool", "Price", "In stock"], ["Fork", "18.50", "12"], ["Watering can", "9.99", "4"], ["Rake", "1204", "0"]]
if OFFICE:
    @once("rich.pdf")
    def _(p):
        Image.effect_noise((240, 160), 80).convert("RGB").resize((720, 480)).save(NEW / "photo.png")
        rows = "".join("<tr>" + "".join(f'<td{" align=right" if k else ""}><p>{c}</p></td>' for k, c in enumerate(r)) + "</tr>" for r in PRICES)
        long = "Water moves through soil in small channels between the grains, and the size of these channels decides how fast a bed dries after rain. Sandy ground drains quickly and needs water more often, while clay holds on to it for days."
        (NEW / "rich.html").write_text(f"""<html><head><meta charset="utf-8"><title>Garden handbook</title></head><body style="font-family:Arial;font-size:11pt">
<h1>Garden handbook</h1><p>This text is <b>rather bold</b> and <i>quite slanted</i>, with a <a href="https://example.com/a">link to more</a>. {long}</p>
<ul><li>Lantern for the evening</li><li>Second thing</li></ul><ol><li>Dig a hole</li><li>Plant a tree</li></ol>
<h2 style="page-break-before:always">Prices of tools</h2><table border=1 cellspacing=0 cellpadding=6 width=420>{rows}</table><p>After the table.</p><p><img src="data:image/png;base64,{base64.b64encode((NEW / "photo.png").read_bytes()).decode()}" width=300 height=200></p>
<h2 style="page-break-before:always">Watering</h2><p>{long}</p><p>The last words &lt;stand&gt; here &amp; end.</p></body></html>""", encoding="utf-8")
        soffice(NEW / "rich.html", "pdf:writer_web_pdf_Export"); assert len(pypdf.PdfReader(p).pages) == 3
    @once("rich-scan.pdf")
    def _(p): scans(NEW / "one.pdf", scan()); join(p, NEW / "rich.pdf", NEW / "one.pdf")
    FODP = '<?xml version="1.0"?><office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.2" office:mimetype="application/vnd.oasis.opendocument.%s"><office:body><office:%s><draw:page draw:name="a"><draw:frame svg:x="3cm" svg:y="3cm" svg:width="15cm" svg:height="3cm"><draw:text-box><text:p>Lantern for the evening</text:p></draw:text-box></draw:frame></draw:page></office:%s></office:body></office:document>'
    KINDS = {"doc": "doc:MS Word 97", "docx": "docx:MS Word 2007 XML", "docm": "docm:MS Word 2007 XML VBA", "dot": "dot:MS Word 97 Vorlage", "dotx": "dotx:MS Word 2007 XML Template", "rtf": "rtf:Rich Text Format", "odt": "odt:writer8",
             "xls": "xls:MS Excel 97", "xlsx": "xlsx:Calc MS Excel 2007 XML", "xlsm": "xlsm:Calc MS Excel 2007 VBA XML", "ods": "ods:calc8",
             "ppt": "ppt:MS PowerPoint 97", "pptx": "pptx:Impress MS PowerPoint 2007 XML", "pptm": "pptm:Impress MS PowerPoint 2007 XML VBA", "ppsx": "ppsx:Impress MS PowerPoint 2007 XML AutoPlay", "odp": "odp:impress8", "odg": "odg:draw8"}
    @once("office/file.odg")
    def _(p):
        p.parent.mkdir(exist_ok=True)
        (p.parent / "file.fodt").write_text(FODP.split("<office:body>")[0].replace("%s", "text") + '<office:body><office:text><text:h text:outline-level="1">Heading</text:h><text:p>Lantern for the evening</text:p></office:text></office:body></office:document>')
        (p.parent / "file.csv").write_text("Name,Amount\nLantern,12\n")
        for k, w in (("fodp", "presentation"), ("fodg", "drawing")): (p.parent / f"file.{k}").write_text(FODP % ("graphics" if k == "fodg" else w, w, w))
        for k, f in KINDS.items(): soffice(p.parent / ("file.fodt" if k in ("doc", "docx", "docm", "dot", "dotx", "rtf", "odt") else "file.csv" if k[:2] in ("xl", "od") and k in ("xls", "xlsx", "xlsm", "ods") else "file.fodg" if k == "odg" else "file.fodp"), f, p.parent)
IN = NEW / "in"
@once("in/locked.pdf")
def _(p):
    IN.mkdir(exist_ok=True)
    def put(n, t): (IN / n).write_text(t, encoding="utf-8")
    for n in ("a.txt", "a.text", "a.log"): put(n, "Lantern line one\n    set in by four\n\nLast line – with “signs” 5 €\n")
    for n in ("a.md", "a.markdown"): put(n, "# Lantern title\n\n## Inside\n\nSome **bold** words and a [link](https://example.com/b).\n\n| A | B |\n|---|---|\n| x | 7 |\n")
    for n in ("a.html", "a.htm", "a.xhtml"): put(n, "<!doctype html><html><head><title>T</title></head><body><h1>Lantern page</h1><p>One &amp; two</p><script>document.write('NOT THIS')</script></body></html>")
    put("a.csv", 'Name,Amount\n"Lantern, small",12.50\nTable,3\n'); put("a.tsv", "Name\tAmount\nLantern\t12.50\n")
    put("long.txt", "\n".join(f"Line {i} of a longer text with a few more words" for i in range(150)))
    im = Image.new("RGB", (300, 200), (200, 60, 60)); ImageDraw.Draw(im).rectangle((0, 0, 150, 200), fill=(40, 90, 200))
    for e, f in {"png": "PNG", "jpg": "JPEG", "jpeg": "JPEG", "gif": "GIF", "bmp": "BMP", "webp": "WEBP"}.items(): im.save(IN / f"a.{e}", f, **({"lossless": True} if e == "webp" else {}))
    for e in ("tif", "tiff"): im.save(IN / f"a.{e}", "TIFF", save_all=True, append_images=[im.transpose(Image.ROTATE_90), im], compression="tiff_lzw")
    if MAC:
        for e in ("heic", "heif"): subprocess.run(["sips", "-s", "format", "heic", str(IN / "a.png"), "--out", str(IN / f"a.{e}")], capture_output=True)
    (IN / "bad.png").write_text("not a picture"); (IN / "bad.docx").write_bytes(b"PK\3\4broken"); (IN / "empty.txt").write_text(""); (IN / "empty.csv").write_text(""); (IN / "a.xyz").write_text("x"); (IN / "bad.pdf").write_text("no pdf")
    w = pypdf.PdfWriter(); w.append(NEW / "s.pdf", pages=(0, 2)); w.write(IN / "two.pdf")
    w = pypdf.PdfWriter(); w.append(NEW / "s.pdf", pages=(0, 1)); w.encrypt("open-me"); w.write(p)

# ---- Looking at what came out

def tidy(s): return unicodedata.normalize("NFC", re.sub("[\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff\f]", "", s)).replace("’", "'").replace("ʼ", "'")
def page_text(path, i): return tidy(run("pdftotext", "-f", i + 1, "-l", i + 1, path, "-"))
def share(want, got, letters=False):
    """How much of the text is there in the right order: whole words, or letters where a language has no blanks."""
    cut = (lambda s: [c for c in tidy(s) if not c.isspace()]) if letters else (lambda s: tidy(s).split())
    a, b = cut(want), cut(got)
    return sum(m.size for m in difflib.SequenceMatcher(None, a, b, autojunk=False).get_matching_blocks()) / len(a)
LETTERS = {"th-TH", "ja-JP", "zh-Hans", "zh-Hant", "yue-Hans", "yue-Hant"}
def note(name, value): (NEW / f"share {name}.txt").write_text(f"{value:.3f}")
def read_right(name, want, got, least, letters=False):
    v = share(want, got, letters); note(name, v)
    must(v >= least, f"only {v:.0%} right: {got[:150]!r}")
    a, b = len(tidy(got).split()), len(tidy(want).split())
    must(letters or a <= b * 1.25 + 2, f"{a} words instead of {b}")

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"; A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
def office_parts(path):
    """All parts of an Office file. Every one has to be sound, and every relation has to lead somewhere."""
    z = zipfile.ZipFile(path); assert z.testzip() is None
    names = set(z.namelist()); parts = {n: ET.fromstring(z.read(n)) for n in names if n.endswith((".xml", ".rels"))}
    types = parts["[Content_Types].xml"]; known = {e.get("PartName") for e in types} | {"." + e.get("Extension", "?") for e in types}
    for n in names - {"[Content_Types].xml"}: must("/" + n in known or "." + n.rsplit(".", 1)[-1] in known, f"{n} has no type")
    for n, x in parts.items():
        if not n.endswith(".rels"): continue
        for r in x:
            if r.get("TargetMode") == "External": continue
            t = r.get("Target"); at = t[1:] if t.startswith("/") else os.path.normpath(os.path.join(os.path.dirname(os.path.dirname(n)), t))
            must(at in names, f"{n} leads to {at}, which is missing")
    return parts, names
def opens(path):
    """LibreOffice opens it, and gives its text."""
    if not OFFICE: return None
    with tempfile.TemporaryDirectory() as t:
        return tidy(run("pdftotext", "-layout", soffice(path, "pdf", t), "-"))
HEADS = {0: "Garden handbook", 1: "Prices of tools", 2: "Watering"}
def word(path, pages):
    parts, names = office_parts(path); x = parts["word/document.xml"]
    para = lambda p: "".join(t.text or "" for t in p.iter(W + "t"))
    style = lambda p: s.get(W + "val") if (s := p.find(f"{W}pPr/{W}pStyle")) is not None else ""
    ps = list(x.iter(W + "p")); heads = [para(p) for p in ps if style(p).startswith("Heading")]
    must(heads == [HEADS[i] for i in pages], heads)
    if 0 in pages:
        runs = [("".join(t.text or "" for t in r.iter(W + "t")), r.find(f"{W}rPr/{W}b") is not None, r.find(f"{W}rPr/{W}i") is not None) for r in x.iter(W + "r")]
        must(any("rather bold" in t and b and not i for t, b, i in runs) and any("quite slanted" in t and i and not b for t, b, i in runs), "bold or italic is gone")
        must(any(p.find(f"{W}pPr/{W}numPr") is not None and para(p) == t for p in ps for t in ["Lantern for the evening"]) and "Dig a hole" in [para(p) for p in ps], "the lists are gone")
        must(any("link to more" in para(l) for l in x.iter(W + "hyperlink")), "the link is gone")
    tables = [[[" ".join(para(p) for p in c.iter(W + "p")).strip() for c in r.iter(W + "tc")] for r in t.iter(W + "tr")] for t in x.iter(W + "tbl")]
    must(tables == ([PRICES] if 1 in pages else []), tables)
    if 1 in pages: must([s.get(W + "val") for t in x.iter(W + "tbl") for s in t.iter(W + "jc")] == ["right"] * 8, "the numbers do not stand at the right")
    must((len([n for n in names if "/media/" in n]) == 1) == (1 in pages), "pictures")
    if 2 in pages: must("The last words <stand> here & end." in [para(p) for p in ps], "the last words are gone")
def excel(path, pages):
    import openpyxl
    office_parts(path); b = openpyxl.load_workbook(path); must(len(b.worksheets) == 1, b.sheetnames)
    got = [[c for c in r] for r in b.worksheets[0].iter_rows(values_only=True)]
    must(got == [PRICES[0]] + [[a, float(p), int(n)] for a, p, n in PRICES[1:]], got)
def slides(path, pages):
    parts, names = office_parts(path); s = sorted((n for n in names if re.fullmatch(r"ppt/slides/slide\d+\.xml", n)), key=lambda n: int(re.search(r"\d+", n)[0]))
    must(len(s) == len(pages), s)
    for n, i in zip(s, pages): must(HEADS[i] in "".join(t.text or "" for t in parts[n].iter(A + "t")), f"{n} has not {HEADS[i]}")
def page(path, pages):
    s = open(path, encoding="utf-8").read(); heads = re.findall(r"<h[1-6][^>]*>(.*?)</h[1-6]>", s, re.S)
    must([re.sub("<.*?>", "", h).strip() for h in heads] == [HEADS[i] for i in pages], heads); must("http" not in re.sub(r'https://example\.com/a|http://www\.w3\.org\S*', "", s), "it points to something outside")
    if 0 in pages: must(re.search(r"<(b|strong)>rather bold", s) and 'href="https://example.com/a"' in s and s.count("<li") == 4, "bold, link or lists are gone")
    if 1 in pages: must(s.count("<tr") == 4 and s.count("text-align:right") == 8 and "data:image/" in s, "table or picture is gone")
    if 2 in pages: must("&lt;stand&gt; here &amp; end." in s, "signs are not written well")
def markdown(path, pages):
    s = open(path, encoding="utf-8").read(); must(re.findall(r"^#+ (.*)$", s, re.M) == [HEADS[i] for i in pages], s[:200])
    if 0 in pages: must("**rather bold**" in s and "](https://example.com/a)" in s and re.search(r"^- Lantern", s, re.M) and re.search(r"^1\. Dig", s, re.M) and re.search(r"^2\. Plant", s, re.M), s)
    pics = re.findall(r"!\[[^]]*\]\(([^)]*)\)", s)
    must(len(pics) == (1 in pages), pics)
    if 1 in pages: must("| --- | ---: | ---: |" in s and re.search(r"^\| Watering can +\| +9\.99 +\| +4 +\|", s, re.M) and Image.open(Path(path).parent / pics[0].replace("%20", " ").strip("<>")).width > 200, s)
def rich(path, pages):
    s = open(path, encoding="latin1").read(); must(s.startswith("{\\rtf1") and s.count("{") - s.count("\\{") == s.count("}") - s.count("\\}"), "its brackets do not match")
    t = run("textutil", "-convert", "txt", "-stdout", path) if MAC else opens(path)
    for i in range(3): must(bool(re.search(rf"^\s*{HEADS[i]}\s*$", t, re.M)) == (i in pages), t[:200])
    if 1 in pages: must("Watering can" in t and "1204" in t, t)
def plain(path, pages):
    t = open(path, encoding="utf-8").read()
    for i in range(3): must(bool(re.search(rf"^\s*{HEADS[i]}\s*$", t, re.M)) == (i in pages), t[:200])
    if 1 in pages:
        rows = [l for l in t.splitlines() if re.search(r"\b(18\.50|9\.99|1204)\b", l)]; must(len(rows) == 3, t)
        ends = {re.search(r"18\.50|9\.99|1204", l).end() for l in rows}; must(max(ends) - min(ends) <= 1, f"the numbers do not stand under each other: {rows}")

# ---- Recognise text
C = "convert/"
def OCR(f=None, end="Later"): return [["press", "ocr"], ["dialog", "Recognise text"], *([["set", {k: v}] for k, v in f.items()] if f else []), ["ok"], ["work"], *([["later"]] if end == "Later" else [["click", end]]), ["rest"]]
def pages_read(which, up=True):
    """These of the four pages of the mixed file can be searched now, and the others are as they were."""
    def f(o, p):
        for i in range(3):
            t = page_text(p, i); must((len(t) > 20) == (i in which), f"page {i+1}: {t[:60]!r}")
            if i in which: must(share(" ".join(EN), t) >= (.97 if up or i == 0 else .5), f"page {i+1} only {share(' '.join(EN), t):.0%}: {t[:200]!r}")
        must(page_text(p, 3) == page_text(C0, 3), "the page with real text has changed")
        turned = reader(p).pages[2].rotation; must(turned == (270 if up and 2 in which else 0), f"turned by {turned}")
        if up and 1 in which: must(lean_of(shots(p, 72)[1]) < .4 < lean_of(shots(C0, 72)[1]), "the leaning page is not level")
        elif 1 in which: must(ImageChops.difference(shots(p)[1], shots(C0)[1]).getbbox() is None, "the page looks different")
    return f
C0 = str(NEW / "mix.pdf")
def lean_of(im):
    """How far the lines lean, in degrees: the turn at which the rows of the picture differ most."""
    g = im.convert("L").crop((40, 60, im.width - 40, int(im.height * .4))).point(lambda v: 255 if v < 140 else 0)
    def rows(a): r = g.rotate(a, resample=Image.BILINEAR).resize((1, g.height), Image.BOX); v = list(r.get_flattened_data()); return sum((x - y) ** 2 for x, y in zip(v, v[1:]))
    return abs(max((a / 4 for a in range(-20, 21)), key=rows))
if MAC:
    M = C + "mix.pdf"
    case("ocr all pages", OCR(), pages_read([0, 1, 2]), file=M, undo="Recognise text")
    for which, want in {"now": [0], "all": [0, 1, 2]}.items(): case(f"ocr pages {which}", OCR({"which": which}), pages_read(want), file=M)
    case("ocr third page shown", [["goto", 2]] + OCR({"which": "now"}), pages_read([2]), file=M)
    for parity, want in {"odd": [0, 2], "even": [1]}.items(): case(f"ocr {parity}", OCR({"which": "all", "parity": parity}), pages_read(want), file=M)
    case("ocr some", OCR({"which": "some", "some": "2-3"}), pages_read([1, 2]), file=M)
    case("ocr chosen pages", [["choose", [0, 2]]] + OCR({"which": "chosen"}), pages_read([0, 2]), file=M)
    for bad in ["9", "", "two", "0"]: case(f"ocr pages wrong {bad or 'empty'}", [["press", "ocr"], ["dialog", "Recognise text"], ["set", {"which": "some"}], ["set", {"some": bad}], ["ok"]], refused=".", file=M)
    case("ocr not straightened", OCR({"straighten": False}), pages_read([0, 1, 2], up=False), file=M)
    case("ocr skips pages with text", OCR({"which": "some", "some": "4"}), lambda o, p: must(not o["changed"]), file=M, toast="have text already")
    case("ocr picture on a page with text skipped", OCR({"skip": True}), lambda o, p: must(not o["changed"]), file=C + "half.pdf", toast="have text already")
    case("ocr picture on a page with text", OCR({"skip": False}), lambda o, p: must(" ".join(page_text(p, 0).split()).count("Words inside of the picture") == 1 and page_text(p, 0).count("Sheet 1") == 1 and page_text(p, 0).count("Plain words") == 1, page_text(p, 0)), file=C + "half.pdf")
    case("ocr twice does not double", OCR({"which": "now", "skip": False}), lambda o, p: must(share(" ".join(EN), page_text(p, 0)) == 1 and len(page_text(p, 0).split()) <= 63, page_text(p, 0)), before=OCR({"which": "now"}), file=M)
    # Lines of dots look like text, but nobody can read them.
    dots = Image.new("RGB", (1000, 1400), "white")
    for y in range(300, 940):
        if (y - 300) % 300 < 40:
            for x in range(100, 800):
                if (x // 5 + y // 9) % 2 == 0: dots.putpixel((x, y), (0, 0, 0))
    dots.save(OUT / "dots.pdf", resolution=120)
    case("ocr says where nothing could be read", OCR({"which": "now"}), lambda o, p: must(not o["changed"]), file=str(OUT / "dots.pdf"), toast="Something on page 1 looks like text")
    case("ocr says nothing of that kind on a good scan", OCR(), lambda o, p: must("looks like text" not in (o.get("toast") or "") + "".join(o.get("read") or [])), file=M)
    case("ocr stopped", [["press", "ocr"], ["dialog", "Recognise text"], ["ok"], ["halt", "Page 3"], ["work"], ["later"]],
         lambda o, p: (must(len(page_text(p, 0)) > 100 and len(page_text(p, 9)) < 20, "it did not stop")), file=C + "samples.pdf")
    case("ocr remembers its choices", OCR({"main": "de-DE", "second": "fr-FR", "skip": False, "straighten": False, "which": "now"}) + [["press", "ocr"], ["dialog", "Recognise"], ["buttons"], ["click", "Cancel"]], file=M, last=True)
    case("ocr second language only with a first", [["press", "ocr"], ["dialog", "Recognise"], ["set", {"main": ""}], ["buttons"], ["set", {"main": "en-US"}], ["buttons"], ["click", "Cancel"]], lambda o, p: must("second" not in o["buttons"][0]["fields"] and "second" in o["buttons"][1]["fields"], o["buttons"]), file=M)
    for k, name in enumerate(SAMPLE):
        least = {"blurred": .4 if OLD else .9, "blurred a lot": 0}.get(name, .95 if OLD else .97)
        case(f"ocr sample {name}", [["goto", k]] + OCR({"which": "now"}), lambda o, p, k=k, name=name, least=least: read_right(name, " ".join(EN), page_text(p, k), least), file=C + "samples.pdf")
    for k, l in enumerate(ORDER):
        if l == "bn-BD" or OLD and l in NEW_ONES: continue
        for how, f in {"": {"main": l}, " found by itself": {"main": ""}, " as second": {"main": "de-DE" if l == "en-US" else "en-US", "second": l}}.items():
            least = .8
            case(f"ocr language {l}{how}", [["goto", k]] + OCR({"which": "now", **f}), lambda o, p, k=k, l=l, how=how, least=least: read_right(l + how, TRUTH[l], page_text(p, k), least, l in LETTERS), file=C + "langs.pdf")
    for l in ["ar-SA", "ja-JP", "ru-RU"]:
        both = lambda o, p, l=l: (read_right(f"{l} beside German", TRUTH[l] + " " + TRUTH["de-DE"], page_text(p, 0), .8, True), must("Straße" in page_text(p, 0), page_text(p, 0)))
        case(f"ocr two languages on one page {l}", OCR({"which": "now", "main": "de-DE", "second": l}), both, file=C + f"two-{l}.pdf")
        case(f"ocr two languages on one page {l} first", OCR({"which": "now", "main": l, "second": "de-DE"}), both, file=C + f"two-{l}.pdf")
    BN = ORDER.index("bn-BD")
    case("ocr Bengali is not offered", [["goto", BN], ["press", "ocr"], ["dialog", "Recognise"], ["read"], ["click", "Cancel"]], lambda o, p: must("Beng" not in o["read"][0] and ("Hindi" in o["read"][0] or OLD)), file=C + "langs.pdf")
    case("ocr Bengali page is doubted", [["goto", BN]] + OCR({"which": "now", "main": ""}), lambda o, p: must("hard to read" in o["read"][0], o["read"]), file=C + "langs.pdf")
    # ---- Quick recognise
    case("quick", [["press", "ocr-quick"], ["work"], ["later"]], pages_read([0, 1, 2]), file=M)
    case("quick nothing to do", [["press", "ocr-quick"], ["work"]], lambda o, p: must(not o["changed"]), file="sample.pdf", toast="have text already")
    # ---- Check words
    B = [["goto", BN]] + OCR({"which": "now", "main": ""}); W0 = [["press", "ocr-check"], ["work"], ["dialog", "Check words"], ["canvas"], ["buttons"]]
    F = "This word says"; BF = C + "langs.pdf"
    case("words show their picture", W0 + [["click", "Next"], ["canvas"], ["click", "Cancel"]], lambda o, p: must(all(c["dark"] > .01 and c["mark"] > 300 for c in o["canvas"]) and o["canvas"][0] != o["canvas"][1], o["canvas"]), before=B, file=BF)
    case("words next and back", W0 + [["click", "Next"], ["buttons"], ["read"], ["click", "Back"], ["buttons"], ["click", "Cancel"]], lambda o, p: must(not o["changed"] and "Back" in o["buttons"][0]["off"] and "Back" in o["buttons"][1]["on"] and "Word 2 of" in o["read"][-1] and o["buttons"][0]["value"] == o["buttons"][2]["value"], o["buttons"]), before=B, file=BF)
    case("words corrected", W0 + [["set", {F: "Lantern"}], ["key", "Enter"], ["buttons"], ["set", {F: "Second"}], ["click", "Done"], ["rest"]], lambda o, p: must("Lantern" in page_text(p, BN) and "Second" in page_text(p, BN) and o["buttons"][0]["value"] not in page_text(p, BN).split(), page_text(p, BN)), before=B, file=BF, toast="2 words checked, 2 changed")
    case("words removed", W0 + [["click", "No word here"], ["click", "Done"], ["rest"]], lambda o, p: must(o["buttons"][0]["value"] not in page_text(p, BN).split(), o["buttons"][0]["value"]), before=B, file=BF, toast="2 words checked, 1 changed")
    case("words cancelled", W0 + [["set", {F: "Lantern"}], ["click", "Cancel"], ["rest"]], lambda o, p: must(not o["changed"]), before=B, file=BF)
    case("words seen are not asked again", W0 + [["click", "Done"], ["rest"], *W0, ["read"], ["click", "Cancel"]], lambda o, p: must(o["buttons"][0]["value"] != o["buttons"][1]["value"], o["buttons"]), before=B, file=BF)
    case("words up to the last", W0 + [["click", "Next"]] * 40 + [["buttons"], ["click", "Done"], ["rest"]], lambda o, p: must("Next" in o["buttons"][-1]["off"]), before=B, file=BF)
    if not OLD: case("words without doubt", [["press", "ocr-check"], ["work"]], lambda o, p: must(not o["changed"]), before=OCR({"which": "now"}), file=M, toast="No word is marked")
    case("words without recognised text", [["press", "ocr-check"], ["work"]], lambda o, p: must(not o["changed"]), toast="no recognised text")

# ---- Saving in other forms
if OFFICE:
    R = C + "rich.pdf"
    TO = {"word": ("To Word", "docx", word), "excel": ("To Excel", "xlsx", excel), "slides": ("To PowerPoint", "pptx", slides), "html": ("To web page", "html", page), "markdown": ("To Markdown", "md", markdown), "rtf": ("To rich text", "rtf", rich), "text": ("To plain text", "txt", plain)}
    def T(kind, name, f=None): return [["press", f"to-{kind}"], ["dialog", TO[kind][0]], *([["set", {k: v}] for k, v in f.items()] if f else []), ["ok"], ["work"], ["type", str(folder(name) / f"out.{TO[kind][1]}")], ["work"], ["done"]]
    for kind, (title, ending, look) in TO.items():
        def go(name, f, want, before=[]):
            case(name, before + T(kind, name.replace(" ", "-"), f), lambda o, p, look=look, want=want, name=name, ending=ending: (must(not o["changed"], "the document has changed"), look(str(folder(name.replace(" ", "-")) / f"out.{ending}"), want)), file=R, toast="Saved as out")
        go(f"{kind} all pages", {}, [0, 1, 2]); go(f"{kind} this page", {"which": "now"}, [1], [["goto", 1]])
        go(f"{kind} odd" if kind != "excel" else "excel even", {"parity": "odd" if kind != "excel" else "even"}, [0, 2] if kind != "excel" else [1])
        if kind != "excel": go(f"{kind} even", {"parity": "even"}, [1])
        go(f"{kind} some", {"which": "some", "some": "2-3"}, [1, 2]); go(f"{kind} chosen pages", {"which": "chosen"}, [0, 1], [["choose", [0, 1]]])
        for bad in ["9", "", "two"]: case(f"{kind} pages wrong {bad or 'empty'}", [["press", f"to-{kind}"], ["dialog", title], ["set", {"which": "some"}], ["set", {"some": bad}], ["ok"]], refused=".", file=R)
        case(f"{kind} opens in LibreOffice", T(kind, f"{kind}-opens"), lambda o, p, kind=kind, ending=ending: must(all(w in opens(str(folder(f"{kind}-opens") / f"out.{ending}")) for w in (["Watering can", "1204"] if kind == "excel" else ["Garden handbook", "Watering can", "The last words"]))), file=R) if ending not in ("md", "txt") else None
    case("excel without a table", [["press", "to-excel"], ["dialog", "To Excel"], ["set", {"which": "now"}], ["ok"], ["work"], ["type", str(folder("excel-none") / "out.xlsx")], ["work"]], lambda o, p: must(not list(folder("excel-none").iterdir()), "it wrote a file all the same"), file=R, toast="No table was found")
    RS = C + "rich-scan.pdf"; GO = [["press", "to-word"], ["dialog", "To Word"], ["ok"], ["work"], ["read"]]
    case("scan cancelled", GO + [["click", "Cancel"], ["rest"]], lambda o, p: must("1 page without text" in o["read"][0] and not o["changed"], o["read"]), file=RS)
    def scan_word(name, there): return lambda o, p: must(("in Leeds" in " ".join(opens(str(folder(name) / "out.docx")).split())) == there)
    case("scan gone on without", GO + [["click", "Go On Without"], ["type", str(folder("scan-no") / "out.docx")], ["work"]], lambda o, p: (scan_word("scan-no", False)(o, p), must(not o["changed"]), must(len([n for n in office_parts(folder("scan-no") / "out.docx")[1] if "/media/" in n]) == 2, "the scan is not there as a picture")), file=RS)
    if MAC: case("scan recognised first", GO + [["click", "Recognise First"], ["work"], ["later"], ["type", str(folder("scan-yes") / "out.docx")], ["work"]], scan_word("scan-yes", True), file=RS)
    case("convert into a missing folder", [["press", "to-word"], ["dialog", "To Word"], ["ok"], ["work"], ["type", str(MADE / "nowhere" / "out.docx")], ["work"]], toast=".", file=R)
    case("convert over a file", T("word", "twice") + T("word", "twice"), lambda o, p: word(str(folder("twice") / "out.docx"), [0, 1, 2]), file=R)
case("convert what may not be copied", [["press", "to-word"], ["dialog", "To Word"], ["ok"], ["work"], ["type", str(folder("locked") / "out.docx")], ["work"]], lambda o, p: must(not list(folder("locked").iterdir())), file="restricted.pdf", toast="owner's password")

# ---- Files to PDF
def files(*n): return ", ".join(str(n if isinstance(n, Path) else IN / n) for n in n)
def F2P(paths, f=None, *more): return [["press", "from-files"], ["type", files(*paths)], ["dialog", "Files to PDF"], *([["set", {k: v}] for k, v in f.items()] if f else []), *more, ["ok"], ["work"], ["see"]]
def new(check, name=None):
    """The new document is shown, not saved yet, and holds what it should."""
    def f(o, p):
        s = o["see"][-1]; must(len(s["tabs"]) == 3 and s["dirty"] and not s["path"], (s["tabs"], s["toast"], s["dialog"])); must(name is None or s["name"] == name, s["name"]); must("Error" not in run("pdfinfo", p)); check(o, p)
    return f
def has(*want, pages=1, box=A4):
    def f(o, p):
        n = len(reader(p).pages); must(pages is None or n == pages, f"{n} pages"); t = " ".join(tidy(run("pdftotext", "-layout", p, "-")).split())
        for w in want: must(w in t, f"{w!r} is missing in {t[:200]!r}")
        for i in range(n if box else 0): s = size(p, i); must(near(s[0], box[0], .6) and near(s[1], box[1], .6), f"page {i+1} is {s}")
        must("NOT THIS" not in t)
        must(all(l.split()[-5] == "yes" for l in run("pdffonts", p).splitlines()[2:]), "a font is not inside")
    return f
SIDE = A4[::-1]
def drawn(n, box=SIDE, colors=((200, 60, 60), (40, 90, 200))):
    def f(o, p):
        must(len(reader(p).pages) == n, len(reader(p).pages)); s = size(p, 0); must(near(s[0], box[0], .6) and near(s[1], box[1], .6), s)
        im = shots(p, 36)[0]; a, b = im.getpixel((im.width // 4, im.height // 2)), im.getpixel((im.width * 3 // 4, im.height // 2))
        for c, d in zip((b, a), colors): must(all(near(x, y, 12) for x, y in zip(c, d)), (a, b))
    return f
for e, w in {"txt": "Lantern line one set in by four Last line – with “signs” 5 €", "text": "Lantern line one", "log": "Last line", "md": "Lantern title Inside Some bold words and a link. A B x 7", "markdown": "Lantern title", "html": "Lantern page One & two", "htm": "Lantern page", "xhtml": "Lantern page", "csv": "Name Amount Lantern, small 12.50 Table 3", "tsv": "Name Amount Lantern 12.50"}.items():
    case(f"file {e}", F2P([f"a.{e}"], {"size": "a4", "turned": ""}), new(has(w), "a.pdf"), last=True, toast="has 1 page")
for e in ["png", "jpg", "jpeg", "gif", "bmp", "webp"] + (["heic", "heif"] if MAC else []): case(f"file {e}", F2P([f"a.{e}"], {"size": "a4"}), new(drawn(1)), last=True)
for e in ["tif", "tiff"]: case(f"file {e}", F2P([f"a.{e}"], {"size": "a4"}), new(lambda o, p: (drawn(3)(o, p), must(size(p, 1)[0] < size(p, 1)[1], "the second picture is upright"))), last=True, toast="has 3 pages")
if OFFICE:
    for e in KINDS: case(f"file {e}", F2P([NEW / "office" / f"file.{e}"]), new(has("Lantern", box=None)), last=True)
case("file pdf", F2P(["a.txt", "two.pdf"]), new(lambda o, p: must(sheets(p) == [0, 1, 2], sheets(p)), "a.pdf"), last=True)
case("file pdf with a password", [["press", "from-files"], ["type", files("a.txt", "locked.pdf")], ["dialog", "Files to PDF"], ["ok"], ["until", "password"], ["pass", "wrong"], ["until", "password"], ["pass", "open-me"], ["work"], ["see"]], new(lambda o, p: must(sheets(p) == [0, 1], sheets(p))), last=True)
case("file pdf without its password", [["press", "from-files"], ["type", files("a.txt", "locked.pdf")], ["dialog", "Files to PDF"], ["ok"], ["until", "password"], ["click", "Cancel"], ["work"], ["see"]], lambda o, p: must(len(o["see"][-1]["tabs"]) == 2 and not o["changed"], o["see"][-1]["tabs"]))
MIX = ["a.md", "a.png", "two.pdf", "a.csv"] + ([NEW / "office" / "file.docx"] if OFFICE else [])
def order(*want):
    def f(o, p):
        t = [" ".join(raw(p, i).split()) for i in range(len(reader(p).pages))]; must(len(t) == len(want), t)
        for a, b in zip(t, want): must(b in a if b else not a, (b, a[:60]))
    return f
E_ = ["Lantern for the evening"] if OFFICE else []
case("files mixed", F2P(MIX), new(order("Lantern title", "", "Sheet 1", "Sheet 2", "Lantern, small", *E_)), last=True)
case("files moved up", F2P(MIX, None, ["hitit", "[aria-label='Move up']", 1]), new(order("", "Lantern title", "Sheet 1", "Sheet 2", "Lantern, small", *E_)), last=True)
case("files moved down", F2P(MIX, None, ["hitit", "[aria-label='Move down']", 0]), new(order("", "Lantern title", "Sheet 1", "Sheet 2", "Lantern, small", *E_)), last=True)
case("files left out", F2P(MIX, None, ["hitit", "[aria-label='Leave out']", 0], ["hitit", "[aria-label='Leave out']", 1]), new(order("", "Lantern, small", *E_)), last=True)
case("files added", F2P(["a.txt"], None, ["click", "Add more…"], ["type", files("a.md")]), new(order("Lantern line one", "Lantern title")), last=True)
case("files cancelled", [["press", "from-files"], ["type", files("a.txt")], ["dialog", "Files to PDF"], ["click", "Cancel"], ["see"]], lambda o, p: must(len(o["see"][0]["tabs"]) == 2 and not o["changed"]))
case("files dropped on the window", [["open", files("a.txt")], ["dialog", "Files to PDF"], ["ok"], ["work"], ["see"]], new(has("Lantern line one")), last=True)
SIZE = {"a4": A4, "a3": (841.89, 1190.55), "a5": (419.53, 595.28), "letter": (612, 792), "legal": (612, 1008)}
for k, (w, h) in SIZE.items():
    case(f"files size {k}", F2P(["a.txt"], {"size": k}), new(has("Lantern", box=(w, h))), last=True)
    case(f"files size {k} sideways", F2P(["a.txt"], {"size": k, "turned": "yes"}), new(has("Lantern", box=(h, w))), last=True)
def OWN(w, h): return {"size": "own", "w": w, "h": h}
for w, h in [(12.7, 12.7), (100, 150), (5080, 5080)]: case(f"files own size {w} × {h}", F2P(["a.png"], OWN(w, h)), new(lambda o, p, w=w, h=h: must(near(size(p, 0)[0], w * MM, .6) and near(size(p, 0)[1], h * MM, .6) or near(size(p, 0)[0], h * MM, .6) and near(size(p, 0)[1], w * MM, .6), size(p, 0))), last=True)
for w, h in [(100, 150)]: case(f"files own size {w} × {h} with text", F2P(["long.txt"], OWN(w, h)), new(has("Line 149", pages=None, box=(w * MM, h * MM))), last=True)
case("files own size smallest with text", F2P(["a.txt"], OWN(50.8, 50.8)), new(has(pages=None, box=(144, 144))), last=True)
case("files own size largest with text", F2P(["a.txt"], OWN(5080, 5080)), new(has(box=(14400, 14400))), last=True)
def REF(name, f, why, tool="from-files", title="Files to PDF"): case(name, [["press", tool], *([["type", files("a.txt", "a.png")]] if tool == "from-files" else []), ["dialog", title], *[["set", {k: v}] for k, v in f.items()], ["ok"]], refused=why)
for v in [12, 5081, ""]:
    for k in "wh": REF(f"files own size {k} wrong {v or 'empty'}", {**OWN(100, 150), k: v}, "Width|Height|width")
def letters(o, p, want): got = max(float(m[1]) for m in re.finditer(r"<fontspec[^>]* size=\"([\d.-]+)\"", run("pdftohtml", "-xml", "-i", "-stdout", p))); must(near(got / 1.5, want, .7), got)
for v in [6, 11, 36]: case(f"files text size {v}", F2P(["a.txt"], {"points": v}), new(lambda o, p, v=v: (has("Lantern", pages=None)(o, p), letters(o, p, v))), last=True)
REF("files own size too small for text", OWN(50, 200), "at least 50.8 mm")
case("template own size too small for a letter", [["press", "new-template"], ["dialog", "From template"], ["click", "Letter"], ["set", {"size": "own"}], ["set", {"w": 40, "h": 200}], ["ok"]], refused="at least 50.8 mm")
for v in [5, 37, ""]: REF(f"files text size wrong {v or 'empty'}", {"points": v}, "Text size|size of the text")
def margin(o, p, v):
    im = shots(p, 72)[0]; b = ImageChops.difference(im, Image.new("RGB", im.size, "white")).getbbox(); want = v * MM
    must(near(min(b[0], b[1]), want, 1.5) and b[0] >= want - 1.5 and b[1] >= want - 1.5, (b, want))
for v in [0, 10, 50.8]: case(f"files margin {v}", F2P(["a.png"], {"size": "a4", "edge": v}), new(lambda o, p, v=v: margin(o, p, v)), last=True)
for v in [-1, 51]: REF(f"files margin wrong {v}", {"edge": v}, "Margin")
case("files margin empty", F2P(["a.png"], {"edge": ""}), new(lambda o, p: margin(o, p, 0)), last=True)
for on in [True, False]: case(f"files page numbers {'on' if on else 'off'}", F2P(["long.txt"], {"numbers": on}), new(lambda o, p, on=on: must(all((t.split()[-1] == str(i + 1)) == on for i, t in enumerate(texts(p))) and len(texts(p)) > 2 and "Line 149" in texts(p)[-1], [t.split()[-1] for t in texts(p)])), last=True)
case("files page numbers not on a single page", F2P(["a.csv"], {"numbers": True}), new(lambda o, p: must(raw(p, 0).split()[-1] == "3")), last=True)
def FIELDS(paths): return [["press", "from-files"], ["type", files(*paths)], ["dialog", "Files to PDF"], ["buttons"], ["click", "Cancel"]]
case("files only ask what matters: pdf", FIELDS(["two.pdf"]), lambda o, p: must(o["buttons"][0]["fields"] == [], o["buttons"]))
case("files only ask what matters: picture", FIELDS(["a.png"]), lambda o, p: must(o["buttons"][0]["fields"] == ["size", "turned", "edge"], o["buttons"]))
case("files only ask what matters: text", FIELDS(["a.txt"]), lambda o, p: must(o["buttons"][0]["fields"] == ["size", "turned", "points", "numbers"], o["buttons"]))
for n, why in {"bad.png": "read|damaged", "bad.docx": "could not be read" if OFFICE else "needs LibreOffice", "empty.csv": "no values", "a.xyz": "cannot be turned into a PDF", "bad.pdf": "."}.items(): case(f"file broken {n}", [*F2P([n])], lambda o, p: must(len(o["see"][-1]["tabs"]) == 2 and not o["changed"], o["see"][-1]["tabs"]), toast=why)
case("file broken among others", F2P(["a.txt", "bad.png"]), lambda o, p: must(len(o["see"][-1]["tabs"]) == 2 and not o["changed"]), toast="^bad.png: ")
case("file missing", F2P(["gone.txt"]), lambda o, p: must(len(o["see"][-1]["tabs"]) == 2), toast=".")
case("file empty", F2P(["empty.txt"]), new(has()), last=True)
if OFFICE: case("files stopped", [["press", "from-files"], ["type", files(NEW / "office" / "file.docx", NEW / "office" / "file.xlsx")], ["dialog", "Files to PDF"], ["ok"], ["halt", "Reading"], ["work"], ["see"]], lambda o, p: must(len(o["see"][-1]["tabs"]) == 2 and not o["changed"], o["see"][-1]["tabs"]))
case("files saved and opened again", F2P(["a.md", "a.png"]) + [["press", "save"], ["type", str(folder("again") / "made.pdf")], ["rest"], ["see"], ["close"], ["rest"], ["open", str(folder("again") / "made.pdf")], ["rest"], ["see"]], lambda o, p: must(o["see"][1]["name"] == "made.pdf" and not o["see"][1]["dirty"] and o["see"][-1]["count"] == 2 and "Lantern title" in raw(str(folder("again") / "made.pdf"), 0), o["see"][-1]["tabs"]), last=True)
def headed(o, p): r = reader(p); must([i.title if not isinstance(i, list) else [j.title for j in i] for i in r.outline] == ["Lantern title", ["Inside"]], r.outline); must([a.get_object()["/A"]["/URI"] for a in r.pages[0]["/Annots"]] == ["https://example.com/b"])
case("files keep headings and links", F2P(["a.md"]), new(headed), last=True)
# The tools that were there before, with the new kinds of pictures.
case("pictures to pdf from tiff", [["press", "pictures"], ["type", files("a.tif", "a.png")], ["dialog", "Pictures"], ["click", "Make PDF"], ["rest"]], lambda o, p: must(len(reader(p).pages) == 4, len(reader(p).pages)), last=True)
if MAC: case("pictures to pdf from heic", [["press", "pictures"], ["type", files("a.heic")], ["dialog", "Pictures"], ["click", "Make PDF"], ["rest"]], lambda o, p: must(len(reader(p).pages) == 1), last=True)

# ---- Blank documents and templates
def B_(f, tool="new-blank", title="Blank document", pick=None): return [["press", tool], ["dialog", title], *([["click", pick]] if pick else []), *[["set", {k: v}] for k, v in f.items()], ["ok"], ["rest"], ["see"]]
def fresh(box, n, name="New document.pdf", empty=True):
    def f(o, p):
        s = o["see"][-1]; must(s["name"] == name and s["count"] == n and len(s["tabs"]) == 3, (s["name"], s["count"], s["toast"]))
        for i in {0, n - 1}: must(near(size(p, i)[0], box[0], .6) and near(size(p, i)[1], box[1], .6), size(p, i))
        if n < 20:
            for im in shots(p): must((im.getextrema() == ((255, 255),) * 3) == empty, "marks on the page")
    return f
for k, (w, h) in SIZE.items():
    case(f"blank {k}", B_({"size": k, "turned": ""}), fresh((w, h), 1), last=True); case(f"blank {k} sideways", B_({"size": k, "turned": "yes"}), fresh((h, w), 1), last=True)
for w, h in [(12.7, 12.7), (90, 50), (5080, 5080)]: case(f"blank own size {w} × {h}", B_(OWN(w, h)), fresh((w * MM, h * MM), 1), last=True)
for n in [1, 3, 1000]: case(f"blank pages {n}", B_({"size": "a4", "pages": n}), fresh(A4, n), last=True)
for v in [0, 1001, 1.5, ""]: REF(f"blank pages wrong {v if v != '' else 'empty'}", {"pages": v}, "[Pp]ages", "new-blank", "Blank document")
for v in [12, 5081, ""]: REF(f"blank own size wrong {v or 'empty'}", {**OWN(100, 150), "w": v}, "[Ww]idth", "new-blank", "Blank document")
case("blank has nothing to save yet", B_({}), lambda o, p: must(not o["see"][-1]["dirty"]), last=True)
case("blank can be written on", B_({"size": "a4", "pages": 2}) + [["run", "add_text", {"page": 1, "x": 80, "y": 80, "width": None, "text": "First words", "style": {"family": "Helvetica", "size": 14, "color": [0, 0, 0]}}], ["press", "save"], ["type", str(folder("blank") / "b.pdf")], ["rest"]], lambda o, p: must("First words" in raw(str(folder("blank") / "b.pdf"), 1)), last=True)
CARDS = {"Lined paper": None, "Squared paper": None, "Dotted paper": None, "Letter": "Dear reader", "Invoice": "Total"}
def T_(f, pick): return B_(f, "new-template", "From template", pick)
for card, w in CARDS.items():
    for k in ("a4", "letter"): case(f"template {card} {k}", T_({"size": k, "turned": ""}, card), lambda o, p, card=card, w=w, k=k: (fresh(SIZE[k], 1, f"{card}.pdf", False)(o, p), must(w is None or w in raw(p, 0), raw(p, 0)[:100])), last=True)
    case(f"template {card} sideways", T_({"size": "a5", "turned": "yes"}, card), lambda o, p, card=card, w=w: (fresh(SIZE["a5"][::-1], len(reader(p).pages), f"{card}.pdf", False)(o, p), must(w is None or w in "".join(raw(p, i) for i in range(len(reader(p).pages))))), last=True)
for k in ("a3", "a5", "legal"): case(f"template size {k}", T_({"size": k, "turned": ""}, "Lined paper"), fresh(SIZE[k], 1, "Lined paper.pdf", False), last=True)
case("template own size", T_(OWN(100, 60), "Squared paper"), fresh((100 * MM, 60 * MM), 1, "Squared paper.pdf", False), last=True)
case("template own size smallest", T_(OWN(12.7, 12.7), "Dotted paper"), lambda o, p: must(near(size(p, 0)[0], 36, .6)), last=True)
for n in [1, 5, 1000]: case(f"template pages {n}", T_({"size": "a4", "pages": n}, "Dotted paper"), fresh(A4, n, "Dotted paper.pdf", False), last=True)
for v in [0, 1001, ""]: REF(f"template pages wrong {v if v != '' else 'empty'}", {"pages": v}, "[Pp]ages", "new-template", "From template")
case("template letter has no number of pages", [["press", "new-template"], ["dialog", "From template"], ["buttons"], ["click", "Letter"], ["buttons"], ["click", "Lined paper"], ["buttons"], ["click", "Cancel"]], lambda o, p: must(["pages" in b["fields"] for b in o["buttons"]] == [True, False, True], o["buttons"]))
case("template letter can be edited", T_({"size": "a4"}, "Letter") + [["press", "edit-all"], ["rest"], ["see"]], lambda o, p: must(o["see"][-1]["tool"] == "edit"), last=True)

# ---- The clipboard
CB = [["press", "from-clipboard"], ["dialog", "From clipboard"]]; PIC = {"file": "green.jpeg"}; TXT = {"text": "Copied words\n\tset in\nand a last line"}
HTML = {"text": "Big title\nrow", "html": "<h1>Big title</h1><h1>More</h1><p>Some <b>strong</b> words</p><table><tr><td>x</td><td>7</td></tr></table><script>1</script>"}
shutil.copy(OUT / "green.jpg", OUT / "green.jpeg") if (OUT / "green.jpg").exists() else Image.new("RGB", (100, 200), (0, 160, 0)).save(OUT / "green.jpeg")
for f in ("png", "gif", "bmp", "webp", "tiff"): Image.new("RGB", (100, 200), (0, 160, 0)).save(OUT / f"copied.{f}")
def green(p, i=0): im = shots(p)[i]; n = sum(1 for c in im.get_flattened_data() if near(c[0], 0, 8) and near(c[1], 160, 8) and near(c[2], 0, 8)); return n
def made_of(check, name): return lambda o, p: (must(o["see"][-1]["name"] == name and o["see"][-1]["dirty"] and len(o["see"][-1]["tabs"]) == 3, o["see"][-1]["tabs"]), check(p))
case("clipboard picture as a document", CB + [["paste", PIC], ["buttons"], ["click", "New Document"], ["rest"], ["see"]], made_of(lambda p: must(green(p) > 1000 and len(reader(p).pages) == 1), "Pasted picture.pdf"), last=True)
case("clipboard text pasted in the Edit tab", [["press", "edit-all"], ["rest"]] + [["pasteclip", "Words from elsewhere"], ["dialog", "From clipboard"], ["read"], ["click", "Cancel"]], lambda o, p: must("Words from elsewhere" in o["read"][0] and not o["changed"], o["read"]))
for f in ("png", "gif", "bmp", "webp"): case(f"clipboard picture {f}", CB + [["paste", {"file": f"copied.{f}"}], ["click", "New Document"], ["rest"], ["see"]], made_of(lambda p: must(green(p) > 1000), "Pasted picture.pdf"), last=True)
case("clipboard text as a document", CB + [["paste", TXT], ["buttons"], ["click", "New Document"], ["rest"], ["see"]], lambda o, p: (made_of(lambda p: has("Copied words set in and a last line")(o, p), "Pasted text.pdf")(o, p), must("rich" not in str(o["buttons"][0]["fields"]))), last=True)
case("clipboard formatted text as a document", CB + [["paste", HTML], ["click", "New Document"], ["rest"], ["see"]], made_of(lambda p: must("strong" in raw(p, 0) and "7" in raw(p, 0) and [i.title for i in reader(p).outline] == ["Big title", "More"], raw(p, 0)), "Pasted text.pdf"), last=True)
case("clipboard formatted text as plain text", CB + [["paste", HTML], ["hitit", ".field.tick input"], ["click", "New Document"], ["rest"], ["see"]], made_of(lambda p: must("strong" not in raw(p, 0) and "Big title" in raw(p, 0) and not reader(p).outline, raw(p, 0)), "Pasted text.pdf"), last=True)
case("clipboard picture on the page", CB + [["paste", PIC], ["click", "Put on This Page"], ["rest"]], lambda o, p: must(green(p) > 100 and green(p, 1) == 0 and "Sheet 1" in raw(p, 0)), undo="Add picture", toast="Drag the picture")
case("clipboard picture on a turned page", [["goto", 3]] + CB + [["paste", PIC], ["click", "Put on This Page"], ["rest"]], lambda o, p: must(green(p, 3) > 100 and [b[3] - b[1] > b[2] - b[0] for b in [marks(str(OUT / "sample.pdf"), p)[3].box]] == [True], marks(str(OUT / "sample.pdf"), p)[3].box))
case("clipboard text on the page", [["goto", 1]] + CB + [["paste", TXT], ["click", "Put on This Page"], ["rest"]], lambda o, p: must("Copied words" in texts(p)[1] and "set in" in texts(p)[1] and "last line" in texts(p)[1] and "Copied" not in texts(p)[0] and marks(str(OUT / "sample.pdf"), p)[1].third[1] in "cl", texts(p)[1]), toast="Drag it")
case("clipboard nothing pasted", CB + [["buttons"], ["click", "Cancel"]], lambda o, p: must({"New Document", "Put on This Page"} <= set(o["buttons"][0]["off"]) and not o["changed"], o["buttons"]))
case("clipboard empty paste", CB + [["paste", {}], ["buttons"], ["click", "Cancel"]], lambda o, p: must("New Document" in o["buttons"][0]["off"]), toast="no picture or text")
case("clipboard pasted twice", CB + [["paste", TXT], ["paste", PIC], ["click", "New Document"], ["rest"], ["see"]], made_of(lambda p: must(green(p) > 1000), "Pasted picture.pdf"), last=True)
case("clipboard pasted without a window", [["paste", TXT], ["dialog", "From clipboard"], ["read"], ["click", "New Document"], ["rest"], ["see"]], made_of(lambda p: must("Copied words" in raw(p, 0)), "Pasted text.pdf"), last=True)

# ---- Check file
def CF(*more): return [["press", "check-file"], ["work"], ["dialog", "Check file"], ["read"], *more]
def says(*want, no=()):
    def f(o, p):
        t = " ".join(o["read"][0].split()); must(not o["changed"])
        for w in want: must(re.search(w, t), f"does not say {w!r}: {t}")
        for w in no: must(not re.search(w, t), f"says {w!r}: {t}")
    return f
case("check plain sample", CF(["shut"]), says("Helvetica.* is not inside the file", "no scripts", "Not all pages have the same size", "no title", "marks for screen readers", "does not prove"))
if (OUT / "all.pdf").exists(): case("check file with hidden things", CF(["shut"]), says("contains scripts", "Other files are attached", "comments or drawings", "form that can still"), file="all.pdf")
@once("coarse.pdf")
def _(p):
    im = scan().resize((425, 550)); w = pypdf.PdfWriter(); im.save(NEW / "c.pdf", resolution=50); w.append(NEW / "c.pdf"); w.add_blank_page(612, 792); w.append(NEW / "s.pdf", pages=(0, 1)); w.add_metadata({"/Title": "Coarse"}); w.write(p)
case("check coarse scan", CF(["shut"]), says("fewer than 150 dots per inch.*Page 1", "only pictures.*Page 1", "Pages are empty.*Page 2", no=["no title"]), file=C + "coarse.pdf")
case("check good scan", CF(["shut"]), says("at least 150 dots", no=["fewer than 150"]), file=M if MAC else C + "mix.pdf")
case("check goes to a page", CF(["click", "2"], ["rest"], ["see"]), lambda o, p: must(o["see"][0]["page"] == 1 and not o["see"][0]["dialog"], o["see"][0]["page"]), file=C + "coarse.pdf")
case("check leads to recognising", CF(["click", "Recognise Text"], ["dialog", "Recognise text"], ["click", "Cancel"]), file=C + "coarse.pdf")
for f, w in {"locked-aes256.pdf": "password is needed"}.items(): case(f"check {f}", CF(["shut"]), says(w), file=f, password="reader")
case("check restricted.pdf", CF(["shut"]), says("limited what others may do"), file="restricted.pdf")
if OFFICE: case("check file with its fonts", CF(["shut"]), says("All fonts are inside", "Garden handbook|at least 150|no scripts"), file=C + "rich.pdf")
case("check own document", F2P(["a.md"]) + CF(["shut"]), lambda o, p: must("All fonts are inside" in o["read"][0] and "no title" not in o["read"][0], o["read"]), last=True)
@once("many.pdf")
def _(p):
    w = pypdf.PdfWriter()
    for i in range(400): w.append(NEW / "s.pdf", pages=(i % 8, i % 8 + 1))
    w.write(p)
case("check stopped", [["press", "check-file"], ["halt", "Page"], ["work"], ["dialog", "Check file"], ["read"], ["shut"]], says("Only the first .* looked at closely, because you stopped"), file=C + "many.pdf")
case("convert stopped", [["press", "to-word"], ["dialog", "To Word"], ["ok"], ["work"], ["type", str(folder("stopped") / "out.docx")], ["halt", "Page"], ["work"]], lambda o, p: must(not list(folder("stopped").iterdir()) and not o["changed"], "it wrote a file all the same"), file=C + "many.pdf")

main()
