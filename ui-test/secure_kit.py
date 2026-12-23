"""Invented identities and documents for secure.py, and the ways it looks at signatures and protection. Nothing of our own engine is used."""
from common import *
import base64, datetime as dt, hashlib, tempfile, unicodedata, warnings, zlib
# OpenSSL does not sort the certificates in its time stamps. They have to stay as the server made them.
warnings.filterwarnings("ignore", "PKCS#7 certificates could not be parsed as DER")
from cryptography import x509
from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID
from cryptography.hazmat.primitives import hashes, serialization as ser
from cryptography.hazmat.primitives.asymmetric import rsa, ec
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.serialization import pkcs7, pkcs12
import pypdf.annotations
from pypdf.generic import ByteStringObject, IndirectObject

FRESH = sys.argv[1:] == []
D = OUT / "secure"; D.mkdir(parents=True, exist_ok=True)
SECRET = "test-only-2"
# The run names a port beside its own ones. Without one, each copy of the project has a port of its own,
# because the server answers from the folder that it was started for.
PORT = int(os.environ.get("STAMP_PORT") or 20000 + zlib.crc32(str(Path(__file__).resolve()).encode()) % 12000)
# Apple's own openssl is an old one that knows neither newer names nor passwords with accents.
OPENSSL = next((str(p) for p in map(Path, ("/opt/homebrew/opt/openssl@3/bin/openssl", "/usr/local/opt/openssl@3/bin/openssl")) if p.exists()), "openssl")
STAMPS = f"http://127.0.0.1:{PORT}/"

# ---- Identities. All of them are made up, and lie in files only.
def identity(file, name, key, days=(-1, 90), issuer=None, uses=None, stamps=False):
    subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)]); now = dt.datetime.now(dt.timezone.utc)
    by, sign = issuer or (subject, key)
    c = x509.CertificateBuilder().subject_name(subject).issuer_name(by).public_key(key.public_key()).serial_number(x509.random_serial_number()).not_valid_before(now + dt.timedelta(days[0])).not_valid_after(now + dt.timedelta(days[1]))
    if uses: c = c.add_extension(x509.KeyUsage(**{k: k in uses for k in ("digital_signature", "content_commitment", "key_encipherment", "data_encipherment", "key_agreement", "key_cert_sign", "crl_sign", "encipher_only", "decipher_only")}), True)
    if stamps: c = c.add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.TIME_STAMPING]), True)
    elif not issuer: c = c.add_extension(x509.BasicConstraints(True, None), True)
    c = c.sign(sign, hashes.SHA256())
    pem = c.public_bytes(ser.Encoding.PEM); raw_key = key.private_bytes(ser.Encoding.PEM, ser.PrivateFormat.PKCS8, ser.NoEncryption())
    (D / f"{file}.pem").write_bytes(pem); (D / f"{file}.key").write_bytes(raw_key); (D / f"{file}.cer").write_bytes(c.public_bytes(ser.Encoding.DER))
    (D / f"{file}.p12").write_bytes(pkcs12.serialize_key_and_certificates(name.encode(), key, c, None, ser.BestAvailableEncryption(SECRET.encode())))
    return c, key
KEYS = {}
def R(bits=2048):
    """An RSA key. Finding one takes long, so those of the last run are used again, each for the same thing."""
    n = KEYS[bits] = KEYS.get(bits, 0) + 1; f = D / "keys" / f"{bits}-{n}.pem"; f.parent.mkdir(exist_ok=True)
    try: return ser.load_pem_private_key(f.read_bytes(), None)
    except (OSError, ValueError): k = rsa.generate_private_key(65537, bits)
    f.write_bytes(k.private_bytes(ser.Encoding.PEM, ser.PrivateFormat.PKCS8, ser.NoEncryption())); return k

def identities():
    identity("omar", "Omar Sample", R()); identity("rita", "Rita Sample", R()); identity("sasha", "Sasha Sample", R())
    identity("big", "Big Key", R(4096)); identity("short", "Short Key", R(1024))
    identity("p256", "Curve Two", ec.generate_private_key(ec.SECP256R1())); identity("p384", "Curve Three", ec.generate_private_key(ec.SECP384R1())); identity("p521", "Curve Five", ec.generate_private_key(ec.SECP521R1()))
    identity("old", "Old Sample", R(), (-400, -30)); identity("future", "Future Sample", R(), (30, 400)); identity("signonly", "Sign Only", R(), uses=["digital_signature"])
    identity("letters", "পরীক্ষা Śample", R())
    ca, k = identity("house", "Test House", R()); identity("staff", "Staff Sample", R(), issuer=(ca.subject, k)); identity("stamper", "Test Time Server", R(), issuer=(ca.subject, k), stamps=True, uses=["digital_signature"])
    (D / "chain.p12").write_bytes(pkcs12.serialize_key_and_certificates(b"Staff", ser.load_pem_private_key((D / "staff.key").read_bytes(), None), x509.load_pem_x509_certificate((D / "staff.pem").read_bytes()), [ca], ser.BestAvailableEncryption(SECRET.encode()))); shutil.copy(D / "staff.pem", D / "chain.pem")
    # The older way of locking such a file, as many programs still write it.
    run(OPENSSL, "pkcs12", "-export", "-in", D / "omar.pem", "-inkey", D / "omar.key", "-out", D / "omar.pfx", "-passout", f"pass:{SECRET}")
    shutil.copy(D / "omar.pem", D / "omar.crt"); (D / "both.pem").write_bytes((D / "omar.key").read_bytes() + (D / "omar.pem").read_bytes())
    for f in ("junk.p12", "junk.cer"): (D / f).write_text("not a file for this")
    (D / "stamps.cnf").write_text("[tsa]\ndefault_tsa=t\n[t]\nserial=./serial\ncrypto_device=builtin\nsigner_cert=./stamper.pem\ncerts=./house.pem\nsigner_key=./stamper.key\nsigner_digest=sha256\ndefault_policy=1.2.3.4.1\ndigests=sha256,sha384,sha512\naccuracy=secs:1\nordering=no\ntsa_name=no\ness_cert_id_chain=no\n")
    office(); (D / "trusted.pem").write_bytes((D / "house.pem").read_bytes() + (D / "top.pem").read_bytes())
    (D / "serial").write_text("01\n"); (D / "other").write_text("something else")
    subprocess.run([OPENSSL, "ts", "-query", "-data", "other", "-sha256", "-cert", "-out", "other.tsq"], cwd=D, capture_output=True)
    subprocess.run([OPENSSL, "ts", "-reply", "-config", "stamps.cnf", "-queryfile", "other.tsq", "-out", "other.tsr"], cwd=D, capture_output=True)

HERE_ONLY = f"http://127.0.0.1:{PORT}"
OFFICE = {"fine": "Fiona Sample", "revoked": "Gregor Sample", "quiet": "Quentin Sample", "off": "Olaf Sample", "auto": "Aurora Sample", "strange": "Stella Sample", "lasts": "Laura Sample", "partly": "Paula Sample", "chain2": "Clara Sample"}
def office():
    """A root, an office below it, people with certificates of that office, and a clock. All say where to ask whether they were withdrawn."""
    now = dt.datetime.now(dt.timezone.utc); P = lambda n: x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, n)]); keys, certs = {}, {}
    def cert(file, name, by, *more):
        k = keys[file] = ec.generate_private_key(ec.SECP256R1()); up = by or file
        b = x509.CertificateBuilder().subject_name(P(name)).issuer_name(certs[by].subject if by else P(name)).public_key(k.public_key()).serial_number(x509.random_serial_number()).not_valid_before(now - dt.timedelta(1)).not_valid_after(now + dt.timedelta(90))
        for e, critical in more: b = b.add_extension(e, critical)
        c = certs[file] = b.sign(keys[up], hashes.SHA256())
        (D / f"{file}.pem").write_bytes(c.public_bytes(ser.Encoding.PEM)); (D / f"{file}.cer").write_bytes(c.public_bytes(ser.Encoding.DER)); (D / f"{file}.key").write_bytes(k.private_bytes(ser.Encoding.PEM, ser.PrivateFormat.PKCS8, ser.NoEncryption()))
        chain = [certs[x] for x in ("office", "top") if x in certs and x != file and by == "office"]
        (D / f"{file}.p12").write_bytes(pkcs12.serialize_key_and_certificates(name.encode(), k, c, chain or None, ser.BestAvailableEncryption(SECRET.encode())))
    lists = lambda url: (x509.CRLDistributionPoints([x509.DistributionPoint([x509.UniformResourceIdentifier(HERE_ONLY + url)], None, None, None)]), False)
    ask = lambda url: (x509.AuthorityInformationAccess([x509.AccessDescription(x509.oid.AuthorityInformationAccessOID.OCSP, x509.UniformResourceIdentifier(HERE_ONLY + url))]), False)
    issuer = [(x509.BasicConstraints(True, None), True), (x509.KeyUsage(True, False, False, False, False, True, True, False, False), True)]
    cert("top", "Test Root", None, *issuer); cert("office", "Test Office", "top", *issuer, lists("/top.crl"))
    cert("clock", "Test Clock", "top", (x509.ExtendedKeyUsage([ExtendedKeyUsageOID.TIME_STAMPING]), True), lists("/top.crl"))
    for f, name in OFFICE.items(): cert(f, name, "office", ask(f"/ocsp/{f}" if f not in ("quiet", "partly") else f"/silent/{f}"))
    (D / "top.crl").write_bytes(x509.CertificateRevocationListBuilder().issuer_name(P("Test Root")).last_update(now - dt.timedelta(hours=1)).next_update(now + dt.timedelta(9)).sign(keys["top"], hashes.SHA256()).public_bytes(ser.Encoding.DER))
    (D / "clock.cnf").write_text((D / "stamps.cnf").read_text().replace("stamper", "clock").replace("house.pem", "top.pem")); (D / "asked.txt").write_text("")
def asked(): return (D / "asked.txt").read_text().split()

def card(file):
    """How the window remembers a digital ID."""
    c = x509.load_pem_x509_certificate((D / f"{file}.pem").read_bytes()); name = lambda n: n.get_attributes_for_oid(NameOID.COMMON_NAME)[0].value
    return {"path": str(D / f"{file}.p12"), "data": base64.b64encode(c.public_bytes(ser.Encoding.DER)).decode(), "name": name(c.subject), "issuer": "" if c.subject == c.issuer else name(c.issuer), "to": int(c.not_valid_after_utc.timestamp())}
def known(file, issues=False): return {k: v for k, v in card(file).items() if k != "path"} | {"print": ""} | ({"issues": True} if issues else {})

# ---- Documents
FONT = b"/Font<</F1<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>"
def stream(extra, data): return b"<<" + extra + b"/Length %d>>\nstream\n" % len(data) + data + b"\nendstream"
def lines(ls):
    return b"BT /F1 12 Tf 72 720 Td 18 TL " + b" ".join(b"(" + l.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)").encode("latin1") + b") Tj T*" for l in ls) + b" ET"
def write(name, objects):
    b, at = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n", []
    for i, o in enumerate(objects): at.append(len(b)); b += b"%d 0 obj\n" % (i + 1) + o + b"\nendobj\n"
    x = len(b); b += b"xref\n0 %d\n0000000000 65535 f \n" % (len(at) + 1) + b"".join(b"%010d 00000 n \n" % a for a in at)
    (D / name).write_bytes(b + b"trailer\n<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % (len(at) + 1, x))
def page(extra=b"", content=4): return b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents %d 0 R/Resources<<" % content + FONT + b">>" + extra + b">>"
PRIVATE = ["Emails: a.b+c@example.org and x_y@mail.example.co.uk", "Phones: +44 20 7946 0958 or (202) 555-0143", "Cards: 4111 1111 1111 1111 and 5555-5555-5555-4444 but not 4111 1111 1111 1112", "IBAN: DE89 3704 0044 0532 0130 00 not DE88 3704 0044 0532 0130 00", "IDs: SSN 078-05-1120", "Dates: 24 December 2026, 2026-12-24 and 12/24/2026", "Web: https://example.org/a?b=1 and www.example.com", "Own: Case AB-1234 for Mister Sample"]
def documents():
    three = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R 5 0 R 6 0 R]/Count 3>>", page(), stream(b"", lines(["Plain contract", "Price 100 euros"])), page(b"/Rotate 90"), page(b"/CropBox[50 100 500 740]")]
    write("three.pdf", three)
    w = b"<</Type/Annot/Subtype/Widget/P 3 0 R/F 4"
    write("form.pdf", [b"<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[5 0 R 6 0 R 7 0 R]/DR<<" + FONT + b">>/DA(/F1 0 Tf 0 g)>>>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>", page(b"/Annots[5 0 R 6 0 R 7 0 R]"), stream(b"", lines(["Form contract"])),
        w + b"/FT/Tx/T(City)/Rect[72 600 300 625]/DA(/F1 12 Tf 0 g)>>", w + b"/FT/Sig/T(Buyer)/Rect[72 400 300 460]>>", w + b"/FT/Sig/T(Seller)/Rect[0 0 0 0]>>"])
    write("private.pdf", [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R 5 0 R]/Count 2>>", page(), stream(b"", lines(PRIVATE)), page(content=6), stream(b"", lines(["Nothing of that kind here."]))])
    js = lambda s: b"<</S/JavaScript/JS(" + s + b")>>"; link = b"<</Type/Annot/Subtype/Link/Border[0 0 0]/Rect[70 %d 200 %d]/A"
    write("risky.pdf", [b"<</Type/Catalog/Pages 2 0 R/OpenAction " + js(b"SCRIPTONE") + b"/Names<</EmbeddedFiles<</Names[(a) 12 0 R]>>/JavaScript<</Names[(b) " + js(b"SCRIPTTWO") + b"]>>>>/AcroForm<</Fields[8 0 R]/DA(/F1 0 Tf 0 g)>>/AA<</WC " + js(b"SCRIPTTHREE") + b">>>>",
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>", page(b"/Annots[5 0 R 6 0 R 7 0 R 8 0 R 9 0 R 10 0 R 11 0 R]/AA<</O " + js(b"SCRIPTFOUR") + b">>"), stream(b"", lines(["Risky page", "launch", "outside", "link", "form", "movie"])),
        link % (690, 710) + b"<</S/Launch/F(calc.exe)>>>>", link % (670, 690) + b"<</S/GoToR/F(other.pdf)/D[0/Fit]>>>>", link % (650, 670) + b"<</S/URI/URI(https://example.org/link)>>>>",
        b"<</Type/Annot/Subtype/Widget/FT/Btn/Ff 65536/T(Go)/Rect[72 500 160 525]/MK<</CA(Go)>>/DA(/F1 12 Tf 0 g)/AP<</N 14 0 R>>/F 4/P 3 0 R/A<</S/SubmitForm/F<</FS/URL/F(https://example.org/collect)>>>>>>",
        b"<</Type/Annot/Subtype/Movie/Rect[72 400 160 460]/T(Film)/Movie<</F(film.mov)>>/A true>>", link % (630, 650) + b"<</S/ImportData/F(data.fdf)>>>>",
        b"<</Type/Annot/Subtype/FileAttachment/Rect[300 600 320 620]/FS 12 0 R/Contents(pinned)>>", b"<</Type/Filespec/F(tool.exe)/UF(tool.exe)/EF<</F 13 0 R>>>>", stream(b"/Type/EmbeddedFile/Params<</Size 9>>", b"PAYLOAD99"), stream(b"/Type/XObject/Subtype/Form/BBox[0 0 88 25]/Resources<<" + FONT + b">>", b"/Tx BMC BT /F1 12 Tf 36 8 Td (Go) Tj ET EMC")])
    Image.new("RGB", (120, 60), (200, 30, 30)).save(D / "red.png"); Image.new("RGB", (100, 80), (20, 120, 40)).save(D / "green.jpg", quality=95)
    # The same active file in several places, whose names or ways could be mixed up.
    for p in ("in", "in/deep", "in2", "out"):
        (D / "places" / p).mkdir(parents=True, exist_ok=True); shutil.copy(D / "risky.pdf", D / "places" / p / "risky.pdf")
    if os.name != "nt" and not (D / "places/in/link.pdf").exists(): (D / "places/in/link.pdf").symlink_to(D / "places/out/risky.pdf")
    write("usual.pdf", [b"<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[5 0 R 6 0 R]/DR<<" + FONT + b">>/DA(/F1 0 Tf 0 g)>>>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>", page(b"/Annots[5 0 R 6 0 R]"), stream(b"", lines(["Usual form"])),
        w + b"/FT/Tx/T(Sum)/Rect[72 600 300 625]/DA(/F1 12 Tf 0 g)/AA<</F " + js(b"AFNumber_Format(2, 0, 0, 0, \"\", true);") + b">>>>", w + b"/FT/Btn/Ff 65536/T(Site)/Rect[72 500 160 525]/MK<</CA(Site)>>/DA(/F1 12 Tf 0 g)/A<</S/URI/URI(https://example.org/site)>>>>"])
    # Signed with pypdf and the cryptography package.
    outside("three.pdf", "signed.pdf", "omar"); outside("three.pdf", "signed-house.pdf", "staff"); outside("form.pdf", "signed-form.pdf", "omar")
    for p in (1, 2, 3): outside("form.pdf", f"certified{p}.pdf", "omar", p)
    for f in OFFICE: outside("three.pdf", f"by-{f}.pdf", f, chain=("office", "top"))
    b = (D / "signed.pdf").read_bytes(); i = b.index(b"100 euros"); (D / "x-byte.pdf").write_bytes(b[:i] + b"900" + b[i+3:])
    def more(a, b, f):
        w = pypdf.PdfWriter(str(D / a), incremental=True); f(w); w.write(str(D / b)); assert (D / b).read_bytes().startswith((D / a).read_bytes())
    def text(w):
        s = DecodedStreamObject(); s.set_data(b"BT /F1 30 Tf 72 300 Td (Price 900 euros) Tj ET"); p = w.pages[0]; p[N("/Contents")] = ArrayObject([p.raw_get("/Contents"), w._add_object(s)])
    def note(w): w.add_annotation(0, pypdf.annotations.Text(rect=(50, 550, 200, 650), text="Later note"))
    def turn(w): w.pages[1][N("/Rotate")] = NumberObject(180)
    def fill(w):
        for a in w.pages[0]["/Annots"]:
            if a.get_object().get("/T") == "City": a.get_object()[N("/V")] = TextStringObject("Paris")
    more("signed.pdf", "x-text.pdf", text); more("signed.pdf", "x-note.pdf", note); more("signed.pdf", "x-turn.pdf", turn)
    for p in (1, 2, 3): more(f"certified{p}.pdf", f"x-note{p}.pdf", note); more(f"certified{p}.pdf", f"x-fill{p}.pdf", fill)

def outside(src, dst, who, mdp=None, chain=()):
    """A signature by another program: a new field on page 1, appended to the file."""
    w = pypdf.PdfWriter(str(D / src), incremental=True); name = "Outside"
    v = DictionaryObject({N("/Type"): N("/Sig"), N("/Filter"): N("/Adobe.PPKLite"), N("/SubFilter"): N("/adbe.pkcs7.detached"), N("/ByteRange"): ArrayObject([NumberObject(0)] + [NumberObject(1111111111)] * 3), N("/Contents"): ByteStringObject(b"\xab" * 6000), N("/M"): TextStringObject(dt.datetime.now().strftime("D:%Y%m%d%H%M%S+01'00'"))})
    if mdp: v[N("/Reference")] = ArrayObject([DictionaryObject({N("/Type"): N("/SigRef"), N("/TransformMethod"): N("/DocMDP"), N("/TransformParams"): DictionaryObject({N("/Type"): N("/TransformParams"), N("/P"): NumberObject(mdp), N("/V"): N("/1.2")})})])
    v = w._add_object(v); p = w.pages[0]
    f = w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Widget"), N("/FT"): N("/Sig"), N("/T"): TextStringObject(name), N("/V"): v, N("/Rect"): ArrayObject([NumberObject(n) for n in (72, 200, 272, 250)]), N("/F"): NumberObject(132), N("/P"): p.indirect_reference}))
    p[N("/Annots")] = ArrayObject([*(p.get("/Annots") or []), f])
    form = w.root_object.get("/AcroForm") or DictionaryObject({N("/Fields"): ArrayObject()})
    form = form.get_object(); form[N("/Fields")] = ArrayObject([*form["/Fields"], f]); form[N("/SigFlags")] = NumberObject(3); w.root_object[N("/AcroForm")] = form
    if mdp: w.root_object[N("/Perms")] = DictionaryObject({N("/DocMDP"): v})
    w.write(str(D / dst)); b = (D / dst).read_bytes()
    i = b.lower().index(b"<" + b"ab" * 6000); j = i + 12002; old = re.search(rb"\[\s*0 1111111111 1111111111 1111111111\s*\]", b)
    new = b"[0 %d %d %d]" % (i, j, len(b) - j); b = b[:old.start()] + new.ljust(len(old[0])) + b[old.end():]
    c = x509.load_pem_x509_certificate((D / f"{who}.pem").read_bytes()); k = ser.load_pem_private_key((D / f"{who}.key").read_bytes(), None)
    s = pkcs7.PKCS7SignatureBuilder().set_data(b[:i] + b[j:]).add_signer(c, k, hashes.SHA256())
    for x in chain: s = s.add_certificate(x509.load_pem_x509_certificate((D / f"{x}.pem").read_bytes()))
    s = s.sign(ser.Encoding.DER, [pkcs7.PKCS7Options.DetachedSignature, pkcs7.PKCS7Options.Binary])
    (D / dst).write_bytes(b[:i+1] + s.hex().encode().ljust(12000, b"0") + b[j-1:])
    good = signatures(str(D / dst)); assert good[-1]["ok"], (dst, good)

# ---- Looking at signatures
def openssl(*a):
    p = subprocess.run([OPENSSL, *map(str, a)], capture_output=True, text=True, errors="replace"); return p.returncode == 0, p.stdout + p.stderr
# While files are judged they stay as they are, so each is looked at once.
@functools.lru_cache(256)
def signatures(path):
    """Every signature in the file, checked by openssl over the bytes it says it covers."""
    b, r, out = open(path, "rb").read(), pypdf.PdfReader(path), []
    for f in (r.get_fields() or {}).values():
        if f.get("/FT") != "/Sig" or f.get("/V") is None: continue
        v = f["/V"].get_object(); br = [int(x) for x in v["/ByteRange"]]
        data = b[br[0]:br[0]+br[1]] + b[br[2]:br[2]+br[3]]; der = bytes.fromhex(b[br[1]:br[2]].strip(b"<>").decode()); der = der[:int.from_bytes(der[2:4], "big") + 4]
        with tempfile.TemporaryDirectory() as t:
            open(t + "/s", "wb").write(der); open(t + "/d", "wb").write(data)
            if v["/SubFilter"] == "/ETSI.RFC3161": ok, why = openssl("ts", "-verify", "-token_in", "-in", t + "/s", "-data", t + "/d", "-CAfile", D / "trusted.pem")
            else: ok, why = openssl("cms", "-verify", "-inform", "DER", "-in", t + "/s", "-content", t + "/d", "-binary", "-noverify", "-out", os.devnull)
            _, tree = openssl("asn1parse", "-inform", "DER", "-in", t + "/s")
        places = [(i, [round(float(x)) for x in a["/Rect"]], a) for i, p in enumerate(r.pages) for a in (x.get_object() for x in p.get("/Annots") or []) if a.get("/T") == f.get("/T") and a.get("/FT") == "/Sig"]
        out.append({"field": f["/T"], "ok": ok, "why": why[:200], "to": br[2] + br[3], "all": br[2] + br[3] == len(b), "kind": v["/SubFilter"], "tree": tree, "who": [c.subject.rfc4514_string() for c in pkcs7.load_der_pkcs7_certificates(der)], "at": places, "level": next((x["/TransformParams"]["/P"] for x in v.get("/Reference", []) if x["/TransformMethod"] == "/DocMDP"), None),
            "time": bool(v.get("/M")), **{k: v.get("/" + k) for k in ("Name", "Reason", "Location", "ContactInfo")}})
    out.sort(key=lambda s: s["to"]); return out
def store(path):
    """The proof in a file: certificates, lists and answers, each accepted by the cryptography package, and for how many signatures."""
    from cryptography.x509 import ocsp
    r = pypdf.PdfReader(path); x = r.trailer["/Root"].get("/DSS")
    if x is None: return None
    x = x.get_object(); get = lambda k: [o.get_object().get_data() for o in x.get(k) or []]
    certs = [x509.load_der_x509_certificate(c) for c in get("/Certs")]; by = {c.subject.rfc4514_string()[3:]: c for c in certs}
    lists = [x509.load_der_x509_crl(c) for c in get("/CRLs")]
    for l in lists: assert l.is_signature_valid(by[l.issuer.rfc4514_string()[3:]].public_key()), "a list with a wrong signature"
    good = []
    for a in map(ocsp.load_der_ocsp_response, get("/OCSPs")):
        by["Test Office"].public_key().verify(a.signature, a.tbs_response_bytes, ec.ECDSA(a.signature_hash_algorithm)); assert a.certificate_status == ocsp.OCSPCertStatus.GOOD
        good += [n for n, c in by.items() if c.serial_number == a.serial_number]
    names = {hashlib.sha1(f["/V"]["/Contents"].original_bytes).hexdigest().upper() for f in r.get_fields().values() if f.get("/FT") == "/Sig" and "/V" in f}
    assert {k[1:] for k in x["/VRI"]} <= names, (list(x["/VRI"]), names)
    return {"certs": sorted(by), "lists": sorted(l.issuer.rfc4514_string()[3:] for l in lists), "good": sorted(good), "for": len(x["/VRI"])}
@functools.lru_cache(256)
def poppler(path):
    """What pdfsig says of each: (valid, covers the whole file)."""
    # Poppler for Windows comes without pdfsig. There only openssl judges.
    if os.name == "nt" and not shutil.which("pdfsig"): 
        try: return [(s["ok"], s["all"]) for s in signatures(path)]
        except ValueError: return []  # The place of the signature does not fit the file any more.
    t = subprocess.run(["pdfsig", path], capture_output=True, timeout=60).stdout.decode("utf-8", "replace")
    return list(zip(["is Valid" in x for x in re.findall(r"Signature Validation: (.*)", t)], [x == "Total" for x in re.findall(r"(Not total|Total) document signed", t)]))

# ---- Looking at protection
BITS = dict(print=2, change=3, copy=4, comment=5, fill=8, access=9, assemble=10, print_well=11)
def rights(path): p = int(pypdf.PdfReader(path).trailer["/Encrypt"].get_object()["/P"]) & 0xffffffff; return {k for k, b in BITS.items() if p >> b & 1}
def opens(path, word):
    """0 not at all, 1 as a reader, 2 as the owner. What it gives has to be readable."""
    r = pypdf.PdfReader(path); n = int(r.decrypt(word)); assert not n or r.pages[0].extract_text().strip(); return n
def aes256(path): e = pypdf.PdfReader(path).trailer["/Encrypt"].get_object(); return e["/V"] == 5 and e["/R"] == 6 and e["/CF"]["/StdCF"]["/CFM"] == "/AESV3"
def for_people(path, who):
    """Opens a file that is encrypted for people with openssl alone. Returns the text of its streams, or None."""
    b = open(path, "rb").read(); assert b"/Adobe.PubSec" in b, "is not encrypted for people"
    envelopes = [bytes.fromhex(x.decode()) for x in re.findall(rb"<([0-9A-Fa-f]+)>", re.search(rb"/Recipients\s*\[([^\]]*)\]", b)[1])]; seed = None
    with tempfile.TemporaryDirectory() as t:
        for e in envelopes:
            open(t + "/e", "wb").write(e)
            p = subprocess.run([OPENSSL, "cms", "-decrypt", "-inform", "DER", "-in", t + "/e", "-inkey", D / f"{who}.key", "-recip", D / f"{who}.pem", "-binary"], capture_output=True)
            if p.returncode == 0 and len(p.stdout) >= 20: seed = p.stdout[:20]
    if not seed: return None
    key, text = hashlib.sha256(seed + b"".join(envelopes)).digest(), b""
    for s in re.finditer(rb"/Length (\d+)[^>]*>>\s*stream\r?\n", b):
        d = b[s.end():s.end() + int(s[1])]
        if len(d) < 32 or len(d) % 16: continue
        c = Cipher(algorithms.AES(key), modes.CBC(d[:16])).decryptor(); x = c.update(d[16:]) + c.finalize(); x = x[:-x[-1]]
        try: x = zlib.decompress(x)
        except zlib.error: pass
        text += x
    return text.decode("latin1")
def everything(path):
    """All names, texts and streams in a file, also of objects that nothing points to."""
    r = pypdf.PdfReader(path); out = []
    def show(o, depth=0):
        if isinstance(o, IndirectObject) or depth > 40: return
        if isinstance(o, dict):
            for k in o: out.append(k); show(o.raw_get(k), depth + 1)
            if hasattr(o, "get_data"): out.append(o.get_data().decode("latin1"))
        elif isinstance(o, list): [show(x, depth + 1) for x in o]
        else: out.append(str(o))
    for i in range(1, int(r.trailer["/Size"])):
        try: show(r.get_object(i))
        except Exception: pass
    show(r.trailer); return "\n".join(out)
