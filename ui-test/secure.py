"""Digital IDs, certificate signatures, time stamps, permissions, encryption for people, private data, whole pages and the safety check."""
from secure_kit import *
if FRESH:
    identities(); documents()
    subprocess.Popen([sys.executable, str(HERE / "stamps.py"), str(D), str(PORT), OPENSSL], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
def made(case_name, f): return str(folder(case_name) / f)
def last(o): return o["see"][-1]
FEW = [card(f) for f in ("omar", "rita", "p256")]
NONE = {"trusted": [], "sign-last": {}, "stamp-server": "", "private-kinds": ["email", "phone", "card", "iban", "id"], "signature": None, "trusted-places": []}
STROKES = {"w": 200, "h": 60, "strokes": [[[5, 50], [40, 5], [70, 55], [110, 10], [190, 40]]]}
def secure(name, steps, check=None, *, file="three.pdf", ids=FEW, prefs={}, **more):
    case(name, steps, check, file=f"secure/{file}", prefs={**NONE, "ids": ids, **prefs}, **more)
def says(*words, k=-1):
    def check(o, p):
        for w in words: must(w in o["read"][k], f"no “{w}” in: {o['read'][k]}")
    return check
def untouched(o, p): must(not o["changed"], "changed the document")

# ---- Digital IDs
LIST = [["press", "digital-ids"], ["dialog", "Digital IDs"]]
DONE = [["rest"], ["read"], ["click", "Done"]]
NEW = LIST + [["click", "Make a new one…"], ["dialog", "Make a digital ID"]]
WHO = {"name": "Ada Example", "one": "secret", "two": "secret"}
def make(name, fields, check, to="new.p12", want="new.p12"):
    f = made(name.replace(" ", "-"), to)
    def look(o, p):
        k, c, _ = pkcs12.load_key_and_certificates(Path(f).with_name(want).read_bytes(), fields.get("one", WHO["one"]).encode()); c.verify_directly_issued_by(c)
        a = lambda n: ",".join(x.value for x in c.subject.get_attributes_for_oid(n)); check(k, c, a)
        # Not as an argument: Windows would write it in other letters.
        word = Path(f).with_name("password.txt"); word.write_bytes(fields.get("one", WHO["one"]).encode())
        ok, t = openssl("pkcs12", "-in", Path(f).with_name(want), "-passin", f"file:{word}", "-nokeys"); assert ok, t[:100]
        assert not openssl("pkcs12", "-in", Path(f).with_name(want), "-passin", "pass:wrong!", "-nokeys")[0], "opens with a wrong password"
        assert os.name == "nt" or Path(f).with_name(want).stat().st_mode & 0o77 == 0, "others can read the file"
        for w in (fields.get("one", WHO["one"]), "PRIVATE"): assert w not in o["stored"], "a secret is remembered"
        assert fields.get("name", WHO["name"]).strip() in o["read"][0], "not in the list"
    secure(name, NEW + [["set", {**WHO, **fields}], ["ok"], ["type", f], ["dialog", "Digital IDs"], ["stored"], *DONE], look, ids=[], toast="Digital ID saved as")
def years(c): return round((c.not_valid_after_utc - c.not_valid_before_utc).days / 365.25, 1)
make("id made", {}, lambda k, c, a: must(k.key_size == 3072 and years(c) == 5 and a(NameOID.COMMON_NAME) == "Ada Example" and not a(NameOID.ORGANIZATION_NAME)))
make("id with everything, one year", {"name": "Rita Example", "organisation": "Test Office", "email": "rita@example.org", "years": 1, "curve": "rsa", "one": "123456", "two": "123456"}, lambda k, c, a: must(years(c) == 1 and a(NameOID.ORGANIZATION_NAME) == "Test Office" and a(NameOID.EMAIL_ADDRESS) == "rita@example.org"))
make("id with a curve, thirty years", {"years": 30, "curve": "ec"}, lambda k, c, a: must(k.curve.name == "secp256r1" and years(c) == 30, years(c)))
make("id with the longest name and no ending", {"name": "N" * 64, "organisation": "O" * 64}, lambda k, c, a: must(a(NameOID.COMMON_NAME) == "N" * 64 and a(NameOID.ORGANIZATION_NAME) == "O" * 64), to="noend", want="noend.p12")
make("id in other scripts", {"name": "পরীক্ষা Śample", "one": "Pässwörd-১", "two": "Pässwörd-১"}, lambda k, c, a: must(unicodedata.normalize("NFC", a(NameOID.COMMON_NAME)) == unicodedata.normalize("NFC", "পরীক্ষা Śample")))
for n, v, why in [("no name", {"name": "  "}, "Type the name"), ("a name of 65 letters", {"name": "N" * 65}, "at most 64"), ("an organisation of 65 letters", {"organisation": "O" * 65}, "at most 64"), ("an odd email", {"email": "nobody"}, "email"), ("0 years", {"years": 0}, "years"), ("31 years", {"years": 31}, "years"), ("half a year", {"years": 2.5}, "years"), ("no years", {"years": ""}, "years"),
                  ("5 letters", {"one": "12345", "two": "12345"}, "at least 6"), ("two passwords", {"two": "other!"}, "not the same"), ("no password", {"one": "", "two": ""}, "at least 6")]:
    secure(f"id refused with {n}", NEW + [["set", {**WHO, **v}], ["ok"], ["dialog", "Digital IDs"], ["click", "Done"]], untouched, refused=why, ids=[])
secure("id into a missing folder", NEW + [["set", {**WHO, "curve": "ec"}], ["ok"], ["type", str(D / "gone" / "x.p12")], ["dialog", "Digital IDs"], *DONE], says("None yet"), ids=[], toast="Could not write")
secure("id not made after all", NEW + [["set", WHO], ["click", "Cancel"], ["dialog", "Digital IDs"], *DONE], says("None yet"), ids=[])
ADD = lambda f, *words: LIST + [["click", "Add from a file…"], ["type", str(D / f)], *[["passw", w] for w in words]]
for f, name in [("omar.p12", "Omar Sample"), ("omar.pfx", "Omar Sample"), ("p256.p12", "Curve Two"), ("p384.p12", "Curve Three"), ("big.p12", "Big Key"), ("staff.p12", "Issued by Test House"), ("old.p12", "expired on"), ("letters.p12", "Śample")]:
    secure(f"id added {f}", ADD(f, SECRET) + DONE, says(name, f), ids=[])
secure("id added after wrong passwords", LIST + [["click", "Add from a file…"], ["type", str(D / "omar.p12")], ["passw", ""], ["read"], ["passw", "wrong"], ["read"], ["passw", SECRET], ["stored"], *DONE], lambda o, p: must("not right" in o["read"][0] and "not right" in o["read"][1] and "Omar" in o["read"][2] and SECRET not in o["stored"], o["read"]), ids=[])
for f, why in [("junk.p12", "not a digital ID"), ("gone.p12", "Could not read"), ("short.p12", "too short to be safe"), ("p521.p12", "")]:
    secure(f"id refused {f}", ADD(f, SECRET) + DONE, says("None yet"), ids=[], toast=why or ".")
secure("id twice is once", ADD("omar.p12", SECRET) + DONE, lambda o, p: must(o["read"][0].count("omar.p12") == 1))
secure("id taken off the list", LIST + [["within", "omar.p12", "Take off the list"], *DONE], lambda o, p: must("Omar" not in o["read"][0] and "Rita" in o["read"][0] and (D / "omar.p12").exists(), o["read"]))
f = made("handed", "omar")
secure("id certificate for others", LIST + [["within", "Omar Sample", "Save certificate for others…"], ["type", f], ["rest"], *DONE], lambda o, p: must((MADE / "handed/omar.cer").read_bytes() == (D / "omar.cer").read_bytes(), "is another certificate"), toast="Saved as omar.cer")
TRUST = lambda f, yes="Trust It": LIST + [["click", "Add a certificate…"], ["type", str(D / f)], ["dialog", "Trust the"], ["read"], ["click", yes], ["dialog", "Digital IDs"], *DONE]
for f in ("omar.pem", "omar.crt", "omar.cer", "p384.pem", "old.cer", "staff.cer"):
    def look(o, p, f=f):
        c = (D / f.replace(".crt", ".pem")).read_bytes(); c = x509.load_pem_x509_certificate(c) if b"BEGIN" in c else x509.load_der_x509_certificate(c)
        must(c.fingerprint(hashes.SHA256()).hex(" ").upper() in " ".join(o["read"][0].split()), "another fingerprint"); must("None yet" not in o["read"][1].split("Certificates of others")[1])
    secure(f"certificate trusted {f}", TRUST(f), look)
secure("certificate not trusted after all", TRUST("sasha.cer", "Cancel"), says("None yet"))
for f, why in [("junk.cer", "not a certificate"), ("both.pem", "private key"), ("gone.cer", "Could not read")]:
    secure(f"certificate refused {f}", LIST + [["click", "Add a certificate…"], ["type", str(D / f)], ["rest"], *DONE], says("None yet"), toast=why)
secure("certificate taken off the list", LIST + [["within", "Sasha", "Take off the list"], *DONE], lambda o, p: must("Sasha" not in o["read"][0]), prefs={"trusted": [known("sasha")]})

# ---- Signing
def sign(to, form={}, who="Omar Sample", secrets=(SECRET,), certify=False, picture=None, place=(), put=(["hitit", ".selection-bar >> Sign here"],), shown=None):
    shown = form.get("where", "page") == "page" if shown is None else shown
    return [["press", "certify" if certify else "sign-certificate"], ["pick", who], ["dialog", "Certify this" if certify else "Sign with a"], ["set", form], ["ok"], *([["type", str(D / picture)]] if picture else []),
            *([["rest"], *place, *put] if shown else []), ["type", to], *[["passw", s] for s in secrets], ["rest"], ["see"]]
def signed(f, n=1, look=None):
    def check(o, p):
        s = signatures(f); assert len(s) == n and all(x["ok"] for x in s), [(x["ok"], x["why"]) for x in s]
        assert s[-1]["all"] and [x["all"] for x in s].count(True) == 1, "does not cover the whole file"
        assert [w for _, w in poppler(f)] == [False] * (n - 1) + [True], poppler(f)
        assert last(o)["name"] == Path(f).name and not last(o)["dirty"], (last(o)["name"], last(o)["toast"])
        if look: look(s, o, f)
    return check
def case_sign(name, form={}, look=None, n=1, file="three.pdf", to=None, ids=FEW, prefs={}, before=(), after=(), **more):
    f = to or made(name.replace(" ", "-").replace(",", ""), "signed.pdf")
    def all_valid(s, o, f):
        assert all(v for v, _ in poppler(f)), poppler(f)
        if look: look(s, o, f)
    secure(name, [*before, *sign(f, form, **more), *after], signed(f, n, all_valid), file=file, ids=ids, prefs=prefs, toast="Signed and saved as")
    return f
def field(s, **want):
    for k, v in want.items(): assert s[k] == v, f"{k} is {s[k]}, not {v}"
def ink(f, i, box, near_=2):
    """Something is drawn inside the box of the signature (in points from the top left), and nothing outside."""
    a, b = shots(str(D / "three.pdf"), 144)[i], shots(f, 144)[i]; m = Mark(a, b, 144); assert m.box, "nothing to see"
    assert box[0] - near_ <= m.box[0] and box[1] - near_ <= m.box[1] and m.box[2] <= box[2] + near_ and m.box[3] <= box[3] + near_, (m.box, box); return m
def visible(s, o, f, page=0, *words):
    i, (x0, y0, x1, y1), a = s[-1]["at"][0]; assert i == page and x1 - x0 > 15 and y1 - y0 > 15, s[-1]["at"]
    p = reader(f).pages[i]; b = p.mediabox; assert x0 >= float(b.left) and y0 >= float(b.bottom) and x1 <= float(b.right) and y1 <= float(b.top), "off the page"
    t = " ".join(texts(f)[i].split())
    for w in (w(f) if callable(w) else w for w in words): assert w in t, (w, t)
    if not p.rotation and i == 0: return ink(f, i, (x0, 792 - y1, x1, 792 - y0))
def hidden(s, o, f): assert s[-1]["at"][0][1] == [0, 0, 0, 0], s[-1]["at"]; same(str(D / "three.pdf"), f, "the look")
TODAY = lambda f: day(f).isoformat()
case_sign("sign on the page", {"where": "page"}, lambda s, o, f: (visible(s, o, f, 0, "Omar Sample", TODAY), field(s[0], kind="/ETSI.CAdES.detached", Name="Omar Sample", Reason=None, Location=None, ContactInfo=None, level=None), must("smime-aa-signingCertificateV2" in s[0]["tree"] and "sha256" in s[0]["tree"], s[0]["tree"][-300:])))
case_sign("sign with reason, place and contact", {"where": "page", "reason": "I agree", "place": "Dhaka", "contact": "desk 5"}, lambda s, o, f: (visible(s, o, f, 0, "Reason: I agree", "Place: Dhaka"), field(s[0], Reason="I agree", Location="Dhaka", ContactInfo="desk 5"), must("desk 5" not in texts(f)[0])))
case_sign("sign in other scripts", {"where": "page", "reason": "আমি রাজি", "place": "Łódź"}, lambda s, o, f: (visible(s, o, f, 0), field(s[0], Reason="আমি রাজি", Location="Łódź")), who="Śample", ids=[card("letters")])
case_sign("sign with a very long reason", {"where": "page", "reason": "Because " * 60}, lambda s, o, f: visible(s, o, f, 0, "Reason: Because"))
case_sign("sign with nothing to see", {"where": "none", "reason": "R"}, hidden)
case_sign("sign in the old format", {"where": "none", "older": True}, lambda s, o, f: field(s[0], kind="/adbe.pkcs7.detached"))
def red(m, c, on): must((sum(max(abs(a - b) for a, b in zip(p, c)) < 12 for p in m.pixels) > 100) == on, "the picture")
case_sign("sign with a png and words", {"where": "page", "picture": "file", "text": True}, lambda s, o, f: red(visible(s, o, f, 0, "Omar Sample"), (200, 30, 30), True), picture="red.png")
case_sign("sign with a jpeg only", {"where": "page", "picture": "file", "text": False}, lambda s, o, f: (red(visible(s, o, f, 0), (20, 120, 40), True), must("Omar" not in texts(f)[0])), picture="green.jpg")
case_sign("sign with my drawn one and words", {"where": "page", "picture": "drawn", "text": True}, lambda s, o, f: red(visible(s, o, f, 0, "Omar Sample"), (20, 30, 90), True), prefs={"signature": STROKES})
case_sign("sign with my drawn one only", {"where": "page", "picture": "drawn", "text": False}, lambda s, o, f: (red(visible(s, o, f, 0), (20, 30, 90), True), must("Omar" not in texts(f)[0])), prefs={"signature": STROKES})
secure("sign with something that is no picture", [["press", "sign-certificate"], ["pick", "Omar"], ["set", {"picture": "file"}], ["ok"], ["type", str(D / "junk.p12")], ["rest"], ["see"]], lambda o, p: must(not last(o)["bar"] and not last(o)["dialog"], last(o)["bar"]), toast="could not be read. Use a PNG, JPEG, WebP, GIF, BMP or TIFF file.$")
for f, name, alg in [("p256", "Curve Two", "ecdsa-with-SHA256"), ("p384", "Curve Three", "ecdsa-with-SHA384"), ("big", "Big Key", "sha256"), ("staff", "Staff Sample", "sha256"), ("signonly", "Sign Only", "sha256"), ("chain", "Staff Sample", "sha256")]:
    case_sign(f"sign as {f}", {"where": "none"}, lambda s, o, f, alg=alg, name=name: must(alg in s[0]["tree"] and any(name in w for w in s[0]["who"]) and len(s[0]["who"]) == (2 if "chain" in f else 1), s[0]["who"]), who=name, ids=[card(f)])
for f, name in [("old", "Old Sample"), ("future", "Future Sample")]:
    secure(f"sign as {f} refused", sign(made(f"no-{f}", "x.pdf"), {"where": "none"}, who=name), lambda o, p, f=f: must(not (MADE / f"no-{f}/x.pdf").exists() and last(o)["name"] == "three.pdf"), ids=[card(f)], toast="not valid today")
case_sign("sign after wrong passwords", {"where": "none"}, secrets=("wrong", "", SECRET))
f = made("fromfile", "s.pdf")
secure("sign with an ID from a file", [["press", "sign-certificate"], ["dialog", "Sign with which"], ["click", "Use a File…"], ["type", str(D / "rita.p12")], ["passw", SECRET], ["dialog", "Sign with a"], ["set", {"where": "none"}], ["ok"], ["type", f], ["passw", SECRET], ["rest"], ["see"]], signed(f, 1, lambda s, o, f: must("Rita" in s[0]["who"][0])), ids=[])
f2 = made("fromnew", "s.pdf")
secure("sign with an ID made on the way", [["press", "sign-certificate"], ["dialog", "Sign with which"], ["click", "Make a New One…"], ["set", WHO], ["ok"], ["type", made("fromnew", "n.p12")], ["dialog", "Sign with a"], ["set", {"where": "none"}], ["ok"], ["type", f2], ["passw", "secret"], ["rest"], ["see"]], signed(f2, 1, lambda s, o, f: must("Ada" in s[0]["who"][0])), ids=[])
# The box starts in the middle of what is seen, and that is narrower where the scroll bars always show.
def at(s): return s[-1]["at"][0][1]
case_sign("sign dragged", {"where": "page"}, lambda s, o, f: must(all(near(a, b, 7) for a, b in zip(at(s), [281, 431, 491, 495])), at(s)), place=[["boxdrag", "signature", None, [80, 120]]])
case_sign("sign by keys and Enter at once", {"where": "page"}, lambda s, o, f: must(all(near(a, b, 7) for a, b in zip(at(s), [205, 521, 415, 585])), at(s)), place=[["key", "ArrowDown", ["Shift"], 3], ["key", "ArrowRight", [], 4]], put=[["key", "Enter"]])
case_sign("sign made larger", {"where": "page"}, lambda s, o, f: must(near((at(s)[2] - at(s)[0]) / (at(s)[3] - at(s)[1]), 210 / 64, .1) and at(s)[2] - at(s)[0] > 280, at(s)), place=[["boxdrag", "signature", "se", [90, 20]]])
case_sign("sign in another shape", {"where": "page"}, lambda s, o, f: must(near(at(s)[2] - at(s)[0], 180, 3) and near(at(s)[3] - at(s)[1], 124, 3), at(s)), place=[["boxshift", "signature", "nw", [30, -60]]])
case_sign("sign as small as it gets", {"where": "page"}, lambda s, o, f: must(near(at(s)[2] - at(s)[0], 20, 1) and near(at(s)[3] - at(s)[1], 20, 1), at(s)), place=[["boxshift", "signature", "se", [-400, -200]]])
for n, by, want in [("top left", [-500, -600], (0, 792)), ("bottom right", [500, 700], (612, 0))]:
    case_sign(f"sign pushed off the {n}", {"where": "page"}, lambda s, o, f, want=want: must(visible(s, o, f) and (at(s)[0], at(s)[3]) == want or (at(s)[2], at(s)[1]) == want, at(s)), place=[["boxdrag", "signature", None, by]], put=[["key", "Enter"]])
secure("sign cancelled on the page", [["press", "sign-certificate"], ["pick", "Omar"], ["ok"], ["rest"], ["key", "ArrowDown"], ["hitit", ".selection-bar >> Cancel"], ["pause", 800], ["see"]], lambda o, p: (untouched(o, p), must(not last(o)["bar"], "the bar is still there")))
secure("sign dropped by another tool", [["press", "sign-certificate"], ["pick", "Omar"], ["ok"], ["rest"], ["press", "hand"], ["see"]], lambda o, p: must(not last(o)["bar"] and last(o)["tool"] == "hand"))
for i, n in [(1, "turned"), (2, "cropped")]:
    case_sign(f"sign on a {n} page", {"where": "page"}, lambda s, o, f, i=i: visible(s, o, f, i, "Omar Sample"), before=[["goto", i], ["rest"]])
for k, by in [("view-right", [-60, 40]), ("view-left", [60, -40])]:
    case_sign(f"sign in a view turned by {k}", {"where": "page"}, lambda s, o, f: must(visible(s, o, f) and at(s)[2] - at(s)[0] > at(s)[3] - at(s)[1], at(s)), before=[["press", k], ["rest"]], place=[["boxdrag", "signature", None, by]])
case_sign("sign in a field", {"where": "field:0"}, lambda s, o, f: field(s[0], field="Buyer") or must(at(s) == [72, 400, 300, 460] and "Omar Sample" in texts(f)[0] and [x for x in (reader(f).get_fields())] == ["City", "Buyer", "Seller"], at(s)), file="form.pdf", shown=False)
case_sign("sign in a field with no size", {"where": "field:1"}, lambda s, o, f: field(s[0], field="Seller") or must("Omar" not in texts(f)[0]), file="form.pdf", shown=False)
case_sign("sign a form on the page", {"where": "page"}, lambda s, o, f: must("Omar Sample" in texts(f)[0]), file="form.pdf")
case_sign("sign a form with nothing to see", {"where": "none"}, file="form.pdf")
h1, h2 = made("fields", "a.pdf"), made("fields", "b.pdf")
secure("sign both fields after each other", sign(h1, {"where": "field:0"}, shown=False) + sign(h2, {"where": "field:0"}, who="Curve Two", shown=False), signed(h2, 2, lambda s, o, p: must([x["field"] for x in s] == ["Buyer", "Seller"] and Path(h2).read_bytes().startswith(Path(h1).read_bytes()), "the first file is not in front")), file="form.pdf")
f3 = [made("three", f"{k}.pdf") for k in "abc"]
secure("sign three times", sign(f3[0], {"where": "page"}) + sign(f3[1], {"where": "page"}, who="Rita", place=[["boxdrag", "signature", None, [0, 100]]]) + sign(f3[2], {"where": "none"}, who="Curve"), signed(f3[2], 3, lambda s, o, p: must(len(poppler(p)) == 3 and all(v for v, _ in poppler(p)))))
case_sign("sign after another program", {"where": "none"}, lambda s, o, f: must(Path(f).read_bytes().startswith((D / "signed.pdf").read_bytes())), n=2, file="signed.pdf")
case_sign("sign with a change that is not saved yet", {"where": "none"}, lambda s, o, f: must(reader(f).pages[0].rotation == 90), before=[["press", "rotate-right"], ["rest"]])
if FRESH: shutil.copy(D / "three.pdf", D / "itself.pdf")
case_sign("sign a file into itself", {"where": "none"}, file="itself.pdf", to=str(D / "itself.pdf"))
secure("sign into a missing folder", sign(str(D / "gone/x.pdf"), {"where": "none"}), lambda o, p: must(last(o)["name"] == "three.pdf"), toast="Could not write")
secure("sign not saved after all", [["press", "sign-certificate"], ["pick", "Omar"], ["set", {"where": "none"}], ["ok"], ["dialog", "Save as"], ["click", "Cancel"]], untouched)
SERVER = lambda s: {"stamp": True, "server": s}
case_sign("sign with a time stamp", {"where": "page", **SERVER(STAMPS)}, lambda s, o, f: must("smime-aa-timeStampToken" in s[0]["tree"] and "sha256" in s[0]["tree"].split("smime-aa-timeStampToken")[1], "no time stamp"))
def nothing(name): return lambda o, p: must(not list((MADE / name).glob("*.pdf")) and last(o)["name"] == "three.pdf", "a file was written")
for n, url, why in [("dead", "http://127.0.0.1:9/", "did not answer"), ("broken", STAMPS + "broken", "."), ("failing", STAMPS + "fails", "."), ("lying", STAMPS + "other", ".")]:
    secure(f"sign with a {n} time stamp server", sign(made(f"s-{n}", "x.pdf"), {"where": "none", **SERVER(url)}), nothing(f"s-{n}"), toast=why)
    secure(f"time stamp from a {n} server", [["press", "time-stamp"], ["set", {"server": url}], ["ok"], ["type", made(f"t-{n}", "x.pdf")], ["rest"], ["see"]], nothing(f"t-{n}"), toast=why)
for n, url in [("no", ""), ("half an", "example.org"), ("another", "ftp://127.0.0.1/"), ("an empty", "https://")]:
    secure(f"sign with {n} address", [["press", "sign-certificate"], ["pick", "Omar"], ["set", SERVER(url)], ["ok"]], untouched, refused="address of the server")
    secure(f"time stamp with {n} address", [["press", "time-stamp"], ["set", {"server": url}], ["ok"]], untouched, refused="address of the server")

k2 = made("remembered", "s.pdf")
secure("sign remembers only the place", sign(k2, {"where": "none", "place": "Dhaka", "reason": "I agree", "older": True}) + [["press", "sign-certificate"], ["pick", "Rita"], ["fields"], ["stored"], ["click", "Cancel"]], lambda o, p: must(o["fields"]["place"] == "Dhaka" and o["fields"]["reason"] == "" and o["fields"]["older"] is False and SECRET not in o["stored"], o["fields"]))
secure("time stamp server is remembered", [["press", "time-stamp"], ["set", {"server": STAMPS}], ["ok"], ["type", made("remstamp", "t.pdf")], ["rest"], ["press", "time-stamp"], ["fields"], ["click", "Cancel"]], lambda o, p: must(o["fields"]["server"] == STAMPS, o["fields"]))

# ---- Certifying
for level in "123":
    for where in ("page", "none"):
        case_sign(f"certify {level} {where}", {"certify": level, "where": where}, lambda s, o, f, level=level, where=where: (field(s[0], level=int(level)), must("/DocMDP" in reader(f).trailer["/Root"]["/Perms"]), hidden(s, o, f) if where == "none" else visible(s, o, f, 0, "Omar Sample")), certify=True)
case_sign("certify in a field with a time stamp", {"certify": "2", "where": "field:0", **SERVER(STAMPS)}, lambda s, o, f: field(s[0], level=2, field="Buyer"), file="form.pdf", certify=True, shown=False)
secure("signatures panel", [["press", "panel-signatures"], ["rest"], ["see"], ["hitit", "#side >> Details…"], ["rest"], ["see"], ["click", "Done"]], lambda o, p: must("Omar" in o["see"][0]["side"] and "Page" in o["see"][0]["side"] and "Omar" in o["see"][1]["dialog"], (o["see"][0]["side"], o["see"][1]["dialog"][:80])), file="signed.pdf")
secure("signatures panel with empty fields", [["press", "panel-signatures"], ["rest"], ["see"]], lambda o, p: must("Waits for a signature. Page 1" in o["see"][0]["side"] and "Buyer" in o["see"][0]["side"], o["see"][0]["side"]), file="form.pdf")
secure("certify what is signed", [["press", "certify"], ["rest"], ["see"]], lambda o, p: must(not last(o)["dialog"]), file="signed.pdf", toast="Only the first signature can certify")
c1 = made("again1", "c.pdf")
secure("sign after certify 1", sign(c1, {"certify": "1", "where": "none"}, certify=True) + [["press", "sign-certificate"], ["rest"], ["see"]], lambda o, p: must(not last(o)["dialog"]), toast="allows no more changes")
c2 = made("again2", "c.pdf")
secure("sign after certify 2 without fields", sign(c2, {"certify": "2", "where": "none"}, certify=True) + [["press", "sign-certificate"], ["rest"], ["see"]], lambda o, p: must(not last(o)["dialog"]), toast="only in the fields")
c3, c4 = made("again3", "c.pdf"), made("again3", "d.pdf")
secure("sign after certify 2 with a field", sign(c3, {"certify": "2", "where": "field:0"}, certify=True, shown=False) + [["press", "sign-certificate"], ["pick", "Rita"], ["choices", "where"], ["ok"], ["type", c4], ["passw", SECRET], ["rest"], ["see"]], lambda o, p: (signed(c4, 2)(o, p), must(o["choices"][0] == ["In the field “Seller”"], o["choices"])), file="form.pdf")
c5, c6 = made("again4", "c.pdf"), made("again4", "d.pdf")
secure("sign after certify 3", sign(c5, {"certify": "3", "where": "none"}, certify=True) + sign(c6, {"where": "page"}, who="Rita"), signed(c6, 2))

# ---- Time stamps on their own
def stamped(f, n=1): return lambda o, p: (signed(f, n)(o, p), must(signatures(f)[-1]["kind"] == "/ETSI.RFC3161" and "smime-ct-TSTInfo" in signatures(f)[-1]["tree"]))
for n, file, k in [("plain", "three.pdf", 1), ("signed", "signed.pdf", 2), ("certified 1", "certified1.pdf", 2)]:
    f = made(f"stamp-{n.replace(' ', '')}", "t.pdf")
    secure(f"time stamp on a {n} file", [["press", "time-stamp"], ["set", {"server": STAMPS}], ["ok"], ["type", f], ["rest"], ["see"]], stamped(f, k), file=file, toast="Time stamp added")
f, g = made("stampsign", "t.pdf"), made("stampsign", "u.pdf")
secure("sign after a time stamp", [["press", "time-stamp"], ["set", {"server": STAMPS}], ["ok"], ["type", f], ["rest"]] + sign(g, {"where": "none"}), signed(g, 2))

# ---- Checking
CHECK = [["press", "check-signatures"], ["dialog", "Signatures"], ["rest"], ["read"]]
def report(name, file, words, not_=(), trusted=(), steps=(), k=-1, **more):
    def check(o, p):
        t = " ".join(o["read"][k].split())
        for w in words: must(w in t, f"no “{w}” in: {t[:600]}")
        for w in not_: must(w not in t, f"“{w}” in: {t[:600]}")
    secure(f"check {name}", CHECK + [*steps, ["click", "Done"]], check, file=file, prefs={"trusted": [known(f) for f in trusted]}, **more)
report("a file without signatures", "three.pdf", ["has no certificate signatures", "picture of a signature is not one"])
report("a signature by another program", "signed.pdf", ["1 signature", "the name of the signer is not confirmed", "Omar Sample", "Unchanged, name not confirmed", "self-signed", "Show on page 1", "Trust this certificate"], ["No problem was found"])
report("a trusted signer", "signed.pdf", ["No problem was found", "Unchanged.", "Stop trusting it"], ["not confirmed"], trusted=["omar"])
report("a signer by somebody unknown", "signed-house.pdf", ["Staff Sample", "name not confirmed", "Test House"], ["No problem was found"])
report("another trusted person", "signed.pdf", ["name not confirmed"], ["No problem"], trusted=["sasha"])
report("one changed byte", "x-byte.pdf", ["It has a problem", "Not valid", "not what was signed"], ["Unchanged"], trusted=["omar"])
report("text added later", "x-text.pdf", ["It has a problem", "Changed", "no longer shows what it showed", "Page 1 was changed later", "Save the signed version"], trusted=["omar"])
report("a page turned later", "x-turn.pdf", ["It has a problem", "Page 2 was changed later"], trusted=["omar"])
report("a note added later", "x-note.pdf", ["Added to later", "Comments or drawings added", "They can cover parts of the page"], ["Not valid", "It has a problem"], trusted=["omar"])
for p, note, fill in [(1, "It has a problem", "It has a problem"), (2, "It has a problem", "No problem was found"), (3, "No problem was found", "No problem was found")]:
    report(f"a certified {p} file", f"certified{p}.pdf", ["No problem was found", {1: "allows no later changes", 2: "allows only filling in forms", 3: "allows filling in forms, signing and comments"}[p]], trusted=["omar"])
    report(f"a note after certify {p}", f"x-note{p}.pdf", [note, "Comments or drawings"], trusted=["omar"])
    report(f"an entry after certify {p}", f"x-fill{p}.pdf", [fill, "City"], trusted=["omar"])
report("and trust the signer", "signed.pdf", ["No problem was found", "Stop trusting"], steps=[["click", "Trust this certificate…"], ["dialog", "Trust the"], ["click", "Trust It"], ["dialog", "Signatures"], ["rest"], ["read"]])
report("and do not trust the signer", "signed.pdf", ["name not confirmed"], steps=[["click", "Trust this certificate…"], ["dialog", "Trust the"], ["click", "Cancel"], ["dialog", "Signatures"], ["rest"], ["read"]])
report("and stop trusting", "signed.pdf", ["name not confirmed"], trusted=["omar"], steps=[["click", "Stop trusting it"], ["rest"], ["read"]])
secure("check and show the place", CHECK + [["click", "Show on page 1"], ["rest"], ["see"]], lambda o, p: must(last(o)["page"] == 0 and not last(o)["dialog"]), file="signed.pdf", before=[["goto", 2]])
for n, file in [("later text", "x-text.pdf"), ("a later note", "x-note.pdf")]:
    f = made("ver" + file[2:6], "v.pdf")
    secure(f"check and save the version before {n}", CHECK + [["click", "Save the signed version…"], ["type", f], ["rest"], ["click", "Done"]], lambda o, p, f=f: must(Path(f).read_bytes() == (D / "signed.pdf").read_bytes(), "other bytes than signed"), file=file, toast="Saved as v.pdf")
f = made("stampcheck", "s.pdf")
secure("check a signature with a time stamp", sign(f, {"where": "none", **SERVER(STAMPS)}) + CHECK + [["click", "Done"]], says("A time stamp from Test Time Server", "does not vouch for that time stamp server"))
f4 = made("stampalone", "s.pdf")
secure("check a time stamp", [["press", "time-stamp"], ["set", {"server": STAMPS}], ["ok"], ["type", f4], ["rest"]] + CHECK + [["click", "Done"]], says("Time stamp from Test Time Server", "existed on"))
f5 = made("mine", "s.pdf")
secure("check my own signature", sign(f5, {"where": "page", "reason": "I agree", "place": "Dhaka"}) + CHECK + [["click", "Done"]], says("Omar Sample", "Unchanged, name not confirmed", "I agree", "Dhaka"))

# ---- Changes after signing
def same_bytes(f, g, what): must(Path(f).read_bytes() == Path(g).read_bytes(), what)
k1 = made("keep", "s.pdf")
secure("signed file saved without a change", [["press", "save-as"], ["type", k1], ["rest"]], lambda o, p: same_bytes(k1, D / "signed.pdf", "other bytes"), file="signed.pdf")
g1, g2, g3 = (made("undone", f"{k}.pdf") for k in "abc")
def undone(o, p):
    same_bytes(g2, D / "signed.pdf", "undo gives other bytes"); must(not any(v for v, _ in poppler(g1)) and not any(v for v, _ in poppler(g3)), "still valid after turning a page")
    must("problem" in o["read"][0] and "problem" not in o["read"][1] and "problem" in o["read"][2], o["read"])
SAVE = lambda f: [["press", "save-as"], ["type", f], ["rest"]]
secure("signed file turned, undone and redone", [["press", "rotate-right"], ["yes"], *CHECK, ["click", "Done"], *SAVE(g1), ["hitit", "Undo"], *CHECK, ["click", "Done"], *SAVE(g2), ["hitit", "Redo"], *CHECK, ["click", "Done"], *SAVE(g3)], undone, file="signed.pdf", last=True)
secure("signed file not changed after the question", [["press", "rotate-right"], ["dialog", "This PDF is digitally signed"], ["click", "Cancel"], ["rest"]], untouched, file="signed.pdf")
def noted(o, p): must(Path(p).read_bytes().startswith((D / "signed.pdf").read_bytes()) and signatures(p)[0]["ok"] and any(a.get_object()["/Subtype"] == "/Square" for a in reader(p).pages[0]["/Annots"]), "the signed part is not in front")
secure("signed file with a drawing", [["press", "mark-square"], ["drag", 0, [100, 300], [200, 360]], ["yes"]] + CHECK + [["click", "Done"]], lambda o, p: (noted(o, p), must("Added to later" in o["read"][0], o["read"])), file="signed.pdf", last=True)

# ---- Certificates of issuers, and whether some were withdrawn. Each case has a certificate of its own, so that what was asked can be told apart.
TOP = [known("top", True)]
ASK = [["click", "Ask whether it was withdrawn…"], ["dialog", "Ask whether"], ["read"], ["click", "Ask"], ["work"], ["read"]]
CLOCK = HERE_ONLY + "/clock"
def question(who, on=True): return lambda o, p: must((f"/ocsp/{who}" in asked()) == on, f"{who} {'was not' if on else 'was'} asked about")
def office_case(name, who, words, not_=(), trusted=TOP, steps=(), then=None, prefs={}, **more):
    def check(o, p):
        t = " ".join(o["read"][-1].split())
        for w in words: must(w in t, f"no “{w}” in: {t[:900]}")
        for w in not_: must(w not in t, f"“{w}” in: {t[:900]}")
        if then: then(o, p)
    secure(name, CHECK + [*steps, ["click", "Done"]], check, file=f"by-{who}.pdf", prefs={"trusted": trusted, "ask-withdrawn": False, **prefs}, **more)
office_case("issuer trusted for those below it", "off", ["No problem was found, but it is not known whether a certificate was withdrawn.", "Above that stands Test Root, which is on your own list of trusted issuers", "Whether the certificate was withdrawn is not known", "As trusted counts"], ["not confirmed"], then=question("off", False))
office_case("issuer trusted only for itself", "off", ["name not confirmed"], ["No problem was found"], trusted=[known("top")])
office_case("withdrawn asked and not", "fine", ["No problem was found.", "Test Office said that the certificate was not withdrawn"], ["is not known", "Ask whether it was"], steps=ASK, then=lambda o, p: (question("fine")(o, p), must(f"127.0.0.1:{PORT} about the certificate of “Fiona Sample”" in o["read"][1] and "They get nothing of the document" in o["read"][1], o["read"][1])))
office_case("withdrawn asked and yes", "revoked", ["It has a problem", "Unchanged, certificate withdrawn", "Test Office withdrew the certificate on", "Nothing proves that the signature is older"], ["No problem"], steps=ASK)
office_case("withdrawn asked and no answer", "quiet", ["did not answer the question (status 500)", "Whether the certificate was withdrawn is not known", "Ask whether it was withdrawn"], steps=ASK)
office_case("withdrawn not asked after all", "off", ["is not known"], steps=[ASK[0], ASK[1], ["click", "Cancel"], ["rest"], ["read"]], then=question("off", False))
office_case("withdrawn always asked", "auto", ["said that the certificate was not withdrawn"], prefs={"ask-withdrawn": True}, then=question("auto"))
office_case("withdrawn not asked about strangers", "strange", ["is not known", "name not confirmed"], trusted=[], prefs={"ask-withdrawn": True}, then=question("strange", False))
office_case("withdrawn setting is remembered", "off", ["Signatures"], steps=[["set", {"always": True}], ["stored"]], then=lambda o, p: must('"ask-withdrawn":"true"' in o["stored"].replace("\\", ""), o["stored"][:300]))
CHAIN = [["click", "Certificate…"], ["dialog", "Certificate"], ["rest"], ["read"], ["within", "Test Root", "Trust this certificate…"], ["dialog", "Trust the"], ["read"]]
def chain(o, p): must(all(w in o["read"][1] for w in ("Fiona Sample", "Test Office (the issuer)", "Test Root (the issuer above)", f"{HERE_ONLY}/ocsp/fine", "Fingerprint")), o["read"][1])
office_case("chain shown and its top trusted", "fine", ["No problem was found", "your own list of trusted issuers"], trusted=[], steps=CHAIN + [["set", {"issues": True}], ["click", "Trust It"], ["dialog", "Certificate"], ["rest"], ["click", "Done"], ["rest"], ["read"]], then=chain)
office_case("chain shown and its top trusted alone", "fine", ["name not confirmed"], trusted=[], steps=CHAIN + [["click", "Trust It"], ["dialog", "Certificate"], ["rest"], ["click", "Done"], ["rest"], ["read"]], then=chain)
q1 = made("certfile", "office.cer")
secure("certificate saved from a signature", CHECK + [["click", "Certificate…"], ["dialog", "Certificate"], ["rest"], ["within", "Test Office (the issuer)", "Save as a file…"], ["type", q1], ["rest"], ["click", "Done"], ["click", "Done"]], lambda o, p: same_bytes(q1, D / "office.cer", "another certificate"), file="by-fine.pdf", toast="Saved as office.cer")
secure("list of trusted ones shows details", LIST + [["read"], ["within", "Test Root", "Details…"], ["dialog", "Certificate"], ["rest"], ["read"], ["click", "Done"], ["click", "Done"]], lambda o, p: must("Certificates that it issued are trusted too" in o["read"][0] and "Only this certificate" in o["read"][0] and "Issuing certificates" in o["read"][1] and f"{x509.load_pem_x509_certificate((D / 'top.pem').read_bytes()).serial_number:X}" in o["read"][1].replace(" ", ""), o["read"]), prefs={"trusted": TOP + [known("sasha")]})

# ---- Proof for checking later
ALLOW = [["dialog", "Ask whether"], ["click", "Ask"], ["work"]]
def held(f, who, n=1, stamps=0):
    s = store(f); must(s and {who, "Test Office", "Test Root"} <= set(s["certs"]) and s["lists"] == ["Test Root"] and s["good"] == [who] and s["for"] == n, s)
    x = signatures(f); must(all(y["ok"] for y in x) and sum(y["kind"] == "/ETSI.RFC3161" for y in x) == stamps, x); must(all(v for v, _ in poppler(f)[:n]), poppler(f))
l1 = made("lasting", "s.pdf")
secure("sign so that it lasts", sign(l1, {"where": "page", **SERVER(CLOCK), "proof": True}, who="Laura")[:-2] + ALLOW + [["rest"], ["see"]] + CHECK + [["click", "Done"]], lambda o, p: (held(l1, "Laura Sample"), must("Test Clock" in store(l1)["certs"]), says("No problem was found", "The file holds the proof that is needed to check this signature later", "Unchanged.")(o, p), must(last(o)["name"] == "s.pdf")), ids=[card("lasts")], prefs={"trusted": TOP}, toast="Signed and saved as s.pdf")
l2 = made("lasting2", "s.pdf")
secure("signature that lasts, proof refused", sign(l2, {"where": "none", **SERVER(CLOCK), "proof": True}, who="Laura")[:-2] + [["dialog", "Ask whether"], ["click", "Cancel"], ["rest"], ["see"]], lambda o, p: must(store(l2) is None and signatures(l2)[0]["ok"] and last(o)["name"] == "s.pdf"), ids=[card("lasts")], toast="without proof for checking it later")
l3 = made("lasting3", "p.pdf")
LAST = lambda f, **v: [["press", "lasting"], ["dialog", "Keep signatures"], ["set", v], ["ok"], ["type", f]]
secure("keep a signature checkable", LAST(l3, stamp=True, server=CLOCK) + ALLOW + [["done"]] + CHECK + [["click", "Done"]] + [["press", "lasting"], ["set", {"stamp": False}], ["ok"], ["type", str(Path(l3).with_name("q.pdf"))], ["rest"]], lambda o, p: (held(l3, "Clara Sample", stamps=1), must(Path(l3).read_bytes().startswith((D / "by-chain2.pdf").read_bytes())), says("2 signatures", "A later time stamp in this document shows that the signature existed on", "No problem was found")(o, p)), file="by-chain2.pdf", prefs={"trusted": TOP})
l4 = made("lasting4", "p.pdf")
secure("keep checkable without all proof", LAST(l4, stamp=False) + ALLOW + [["dialog", "Not all proof"], ["read"], ["click", "Add What There Is"], ["done"]], lambda o, p: (says("“Paula Sample”", "status 500")(o, p), must(store(l4)["good"] == [] and "Paula Sample" in store(l4)["certs"] and signatures(l4)[0]["ok"])), file="by-partly.pdf", prefs={"trusted": TOP}, toast="Saved as p.pdf")
l5 = made("lasting5", "p.pdf")
secure("keep checkable given up", LAST(l5, stamp=False) + ALLOW + [["dialog", "Not all proof"], ["click", "Cancel"], ["rest"]], lambda o, p: must(not Path(l5).exists()), file="by-partly.pdf")
secure("keep checkable without a signature", [["press", "lasting"], ["rest"], ["see"]], lambda o, p: must(not last(o)["dialog"]), toast="no certificate signatures")
secure("keep checkable with half an address", [["press", "lasting"], ["set", {"stamp": True, "server": "example.org"}], ["ok"]], untouched, file="by-off.pdf", refused="address of the server")

# ---- Locking fields
def rule(f, action, names=None):
    r = reader(f); v = r.get_fields()["Buyer"]["/V"]; t = [x.get_object() for x in v["/Reference"]]; t = [x["/TransformParams"].get_object() for x in t if x["/TransformMethod"] == "/FieldMDP"]
    must(len(t) == 1 and t[0]["/Action"] == action and (names is None or list(t[0]["/Fields"]) == names), t); must(int(r.get_fields()["City"].get("/Ff", 0)) & 1, "the field is not marked as read-only")
CITY = [["rest"], ["cityoff"]]
case_sign("lock all fields", {"where": "field:0", "lock": "all"}, lambda s, o, f: (rule(f, "/All"), must(o["off"] == [True], o)), file="form.pdf", shown=False, after=CITY)
y1 = made("locksome", "s.pdf")
secure("lock chosen fields", [["press", "certify"], ["pick", "Omar"], ["set", {"where": "field:0", "lock": "some"}], ["ok"], ["dialog", "Which fields"], ["tick", ["City"]], ["click", "Lock Ticked"], ["type", y1], ["passw", SECRET], ["rest"], ["see"]] + CITY + CHECK + [["click", "Done"]], lambda o, p: (rule(y1, "/Include", ["City"]), signed(y1, 1)(o, p), must(o["off"] == [True], o["off"])), file="form.pdf")
secure("lock no field after all", [["press", "sign-certificate"], ["pick", "Omar"], ["set", {"where": "field:0", "lock": "some"}], ["ok"], ["dialog", "Which fields"], ["click", "Lock Ticked"], ["rest"], ["see"]], lambda o, p: (untouched(o, p), must(not last(o)["dialog"])), file="form.pdf", toast="No field was ticked")
secure("lock is not offered without fields", [["press", "sign-certificate"], ["pick", "Omar"], ["fields"], ["click", "Cancel"]], lambda o, p: must("lock" not in o["fields"], o["fields"]))

# ---- Looks
WORDS = {"name": True, "date": True, "reason": True, "place": True}
LOOKS = [["press", "signature-looks"], ["dialog", "Signature looks"]]
def new_look(fields, *more): return [["click", "Make a new one…"], ["dialog", "New signature look"], ["set", fields], *more]
def use_look(name, title, make_it, check, **v):
    f = made("look-" + name.replace(" ", "-"), "s.pdf")
    secure(f"look {name}", LOOKS + make_it + [["rest"], ["click", "Done"], ["press", "sign-certificate"], ["pick", "Omar"], ["chooselook", title], ["set", {"where": "page", "reason": "I agree", "place": "Dhaka", **v}], ["ok"], ["rest"], ["hitit", ".selection-bar >> Sign here"], ["type", f], ["passw", SECRET], ["rest"], ["see"], ["stored"]], signed(f, 1, lambda s, o, p: check(s, o, f)), prefs={"signature-looks": []}, toast="Signed and saved as")
has = lambda f, *w: [(x(f) if callable(x) else x) in " ".join(texts(f)[0].split()) for x in w]
use_look("with words only", "Plain", new_look({"title": "Plain", "date": False, "place": False}, ["ok"]), lambda s, o, f: (visible(s, o, f), must(has(f, "Omar Sample", "I agree", "Dhaka", TODAY) == [True, True, False, False], texts(f)[0]), field(s[0], Location="Dhaka")))
use_look("with a picture and a logo", "Firm", new_look({"title": "Firm", "kind": "picture", "logo": "file", "reason": False}, ["ok"], ["type", str(D / "red.png")], ["type", str(D / "green.jpg")]), lambda s, o, f: (red(m := visible(s, o, f, 0, "Omar Sample", "Place: Dhaka"), (200, 30, 30), True), red(m, (203, 225, 208), True), must(has(f, "I agree") == [False])))
use_look("typed", "Pen", new_look({"title": "Pen", "kind": "typed"}, ["set", {"typed": "O. Sample", **{k: False for k in WORDS}}], ["ok"]), lambda s, o, f: (red(visible(s, o, f), (20, 30, 90), True), must(has(f, "Omar", TODAY) == [False, False])))
use_look("drawn", "Hand", new_look({"title": "Hand", "kind": "drawn"}, ["scribble"], ["ok"]), lambda s, o, f: red(visible(s, o, f, 0, "Omar Sample"), (20, 30, 90), True))
def kept(title, kind="none", **more): return {"id": abs(hash(title)) % 10**6 + 1, "title": title, "kind": kind, "typed": "", "show": WORDS, "picture": None, **more}
secure("look is remembered for the next time", LOOKS + [["rest"], ["click", "Done"], ["press", "sign-certificate"], ["pick", "Omar"], ["fields"], ["click", "Cancel"]], lambda o, p: must(o["fields"]["look"] == "2" and "picture" in o["fields"], o["fields"]), prefs={"signature-looks": [{**kept("A"), "id": 1}, {**kept("B"), "id": 2}], "sign-last": {"look": 2}})
secure("look changed", LOOKS + [["within", "Firm", "Change…"], ["dialog", "Change this look"], ["fields"], ["set", {"title": "Firm 2", "date": False}], ["ok"], ["rest"], ["read"], ["stored"], ["click", "Done"]], lambda o, p: must(o["fields"]["title"] == "Firm" and "Firm 2" in o["read"][0] and json.loads(json.loads(o["stored"])["signature-looks"])[0]["show"] == {**WORDS, "date": False}, o["read"]), prefs={"signature-looks": [kept("Firm")]})
secure("look deleted", LOOKS + [["within", "Firm", "Delete this look"], ["rest"], ["read"], ["click", "Done"]], lambda o, p: must("Firm" not in o["read"][0] and "Other" in o["read"][0], o["read"]), prefs={"signature-looks": [kept("Firm"), kept("Other")]})
for n, v, why in [("without a name", {"title": ""}, "Type a name"), ("with a name that is there", {"title": "Firm"}, "that name already"), ("that shows nothing", {"title": "x", **{k: False for k in WORDS}}, "something to show"), ("without a drawing", {"title": "x", "kind": "drawn"}, "Draw your signature")]:
    secure(f"look refused {n}", LOOKS + new_look(v, ["ok"]) + [["rest"], ["click", "Done"]], untouched, refused=why, prefs={"signature-looks": [kept("Firm")]})

# ---- Permissions
RIGHTS = list(BITS)
PAIRS = {"print_well": "print", "copy": "access", "comment": "fill", "change": "assemble"}
OWN = {"owner": "own-1", "again": "own-1"}
ORDER = ["print", "print_well", "access", "copy", "fill", "comment", "assemble", "change"]
def boxes(on): return [["set", {k: False for k in ORDER}], *[["set", {k: True}] for k in ORDER if k in on]]
SET = [["press", "permissions"], ["dialog", "Set permissions"]]
def allowed(want, word="own-1"): return lambda o, p: (must(rights(p) == set(want), rights(p)), must(aes256(p) and opens(p, "") == 1 and opens(p, word) == 2 and opens(p, "no") == 0), must("AES-256" in run("pdfinfo", p)))
def permit(name, on): secure(f"permissions {name}", SET + boxes(on) + [["set", OWN], ["ok"], ["rest"]], allowed(set(on) | {PAIRS[k] for k in on if k in PAIRS}), free=True, toast="Permissions set")
permit("none", []); permit("all", RIGHTS)
for k in RIGHTS: permit(f"only {k}", [k])
for k in RIGHTS: permit(f"all but {k}", [r for r in RIGHTS if r != k and PAIRS.get(r) != k])
def pairs(o, p):
    t = [{a for a, on, _ in x if on} & set(RIGHTS) for x in o["ticks"]]; want = [{"print", "print_well", "access"}]
    for more, less in PAIRS.items(): want += [want[-1] - {more, less}]; want += [want[-1] | {more, less}]; want += [want[-1] - {more, less}]
    must(t == want, t)
secure("permissions ticked in pairs", SET + [["ticks"]] + [s for more, less in PAIRS.items() for s in ([["set", {more: False, less: False}], ["ticks"], ["set", {more: True}], ["ticks"], ["set", {less: False}], ["ticks"]])] + [["click", "Cancel"]], pairs)
LOCK = {"locked": True, "open": "read-1", "open2": "read-1"}
def locked(o, p): must(aes256(p) and opens(p, "") == 0 and opens(p, "read-1") == 1 and opens(p, "own-1") == 2 and "print:yes" in run("pdfinfo", "-upw", "read-1", p))
secure("permissions with a password to open", SET + [["set", {**OWN, "locked": True}], ["set", LOCK], ["ok"], ["rest"]], locked, free=True)
for n, v, why in [("no owner password", {"owner": "", "again": ""}, "owner"), ("two owner passwords", {"again": "x"}, "not the same"), ("no password to open", {"locked": True}, "Type a password for opening"), ("two passwords to open", {"locked": True, "open": "a", "open2": "b"}, "not the same"), ("one password for both", {"locked": True, "open": "own-1", "open2": "own-1"}, "differ")]:
    secure(f"permissions refused with {n}", SET + [["set", {**OWN, **v}], ["ok"]], untouched, refused=why)
WORD, LONG = "Pässwörd-পাস ﬁ", "x" * 127
secure("permissions with other letters and the longest password", SET + [["set", {"owner": WORD, "again": WORD, "locked": True}], ["set", {"open": LONG, "open2": LONG}], ["ok"], ["rest"]], lambda o, p: must(opens(p, LONG) == 1 and opens(p, WORD) == 2 and opens(p, "x" * 126) == 0), free=True)
for n, w in [("128 letters", "y" * 128), ("64 letters of two bytes", "ü" * 64), ("nothing one can see", "\u00ad")]:
    secure(f"permissions refused with a password of {n}", SET + [["set", {"owner": w, "again": w}], ["ok"], ["rest"]], untouched, toast="password")
f = made("reader", "p.pdf")
PROTECT = SET + [["set", {**OWN, "locked": True}], ["set", LOCK], ["ok"], ["rest"], *SAVE(f)]
def reads(o, p): must("print" in o["read"][0] and "cannot change this" in o["read"][0] and "Remove" not in o["read"][0] and last(o)["toast"] and not o["see"][-1]["dirty"], (o["read"], last(o)["toast"]))
TRY = [t for t in ("redact-pages", "find-private", "encrypt-people", "time-stamp", "sign-certificate", "certify", "rotate-right")]
secure("permissions as a reader", PROTECT + [["close"], ["rest"], ["open", f], ["passw", "no"], ["passw", "read-1"], ["rest"], ["press", "permissions"], ["read"], ["click", "Done"], *[s for t in TRY for s in (["press", t], ["rest"], ["see"])]], lambda o, p: (reads(o, p), must(all(not s["dialog"] and re.search("protected this file|owner’s password", s["toast"]) for s in o["see"]), [s["toast"] for s in o["see"]])))
f6 = made("owner", "p.pdf")
OWNER = [*PROTECT[:-3], *SAVE(f6), ["close"], ["rest"], ["open", f6], ["passw", "own-1"], ["rest"], ["press", "permissions"], ["read"]]
secure("permissions removed by the owner", OWNER + [["click", "Remove Protection"], ["rest"]], lambda o, p: must(not pypdf.PdfReader(p).is_encrypted and "Plain contract" in raw(p, 0)), last=True, toast="Protection removed")
secure("permissions changed by the owner", OWNER + [["click", "Change…"], *boxes(["copy"]), ["set", {"owner": "own-2", "again": "own-2", "locked": False}], ["ok"], ["rest"]], lambda o, p: (allowed({"copy", "access"}, "own-2")(o, p), must(opens(p, "own-1") == 0)), last=True)
secure("permissions left as they are", OWNER + [["click", "Cancel"], ["rest"]], lambda o, p: must(opens(f6, "read-1") == 1))
secure("permissions kept after a change by the owner", OWNER + [["click", "Cancel"], ["press", "rotate-right"], ["rest"]], lambda o, p: (locked(o, p), must("rot:" in (t := run("pdfinfo", "-upw", "read-1", p)) and re.search(r"rot:\s+90", t))), last=True)
u1, u2 = made("permundo", "a.pdf"), made("permundo", "b.pdf")
SETS = [["press", "saved-protection"], ["dialog", "Saved protection"]]
OFFERS = {"name": "Offers", "rights": {k: k in ("print", "copy", "access") for k in BITS}, "locked": True}
def no_word(o, *words): must(not any(w in o["stored"] for w in words), "a password was kept")
secure("permissions kept under a name", SET + boxes(["copy"]) + [["set", {**OWN, "locked": True}], ["set", {**LOCK, "keep": "Offers"}], ["ok"], ["rest"], ["stored"], *SETS, ["read"], ["click", "Done"]], lambda o, p: (must(opens(p, "read-1") == 1 and rights(p) == {"copy", "access"}), no_word(o, "own-1", "read-1"), says("Offers", "A password is needed to open the file")(o, p), must(json.loads(json.loads(o["stored"])["protection-sets"])[0]["rights"] == {k: k in ("copy", "access") for k in BITS}, o["stored"])), free=True, prefs={"protection-sets": []})
secure("saved protection used", SETS + [["within", "Offers", "Use…"], ["dialog", "Protect like"], ["fields"], ["set", {**OWN, "open": "read-1", "open2": "read-1"}], ["ok"], ["rest"]], lambda o, p: must(opens(p, "") == 0 and opens(p, "read-1") == 1 and opens(p, "own-1") == 2 and rights(p) == {"print", "copy", "access"} and set(o["fields"].values()) == {""}, o["fields"]), free=True, prefs={"protection-sets": [OFFERS]}, toast="Permissions set")
secure("saved protection without a password to open", SETS + [["within", "Offers", "Use…"], ["dialog", "Protect like"], ["set", OWN], ["ok"], ["rest"]], lambda o, p: allowed({"print", "copy", "access"})(o, p), free=True, prefs={"protection-sets": [{**OFFERS, "locked": False}]})
secure("saved protection refused without the owner’s password", SETS + [["within", "Offers", "Use…"], ["dialog", "Protect like"], ["ok"]], untouched, refused="Type an owner’s password", prefs={"protection-sets": [OFFERS]})
secure("saved protection made and deleted", SETS + [["within", "Offers", "Delete this set"], ["click", "Make a new one…"], ["dialog", "New set"], ["set", {"name": "Drafts", "comment": True}], ["ok"], ["rest"], ["read"], ["stored"], ["click", "Done"]], lambda o, p: must("Drafts" in o["read"][0] and "Offers" not in o["read"][0] and json.loads(json.loads(o["stored"])["protection-sets"])[0]["rights"] == {k: k in ("print", "print_well", "access", "comment", "fill") for k in BITS}, o["stored"]), prefs={"protection-sets": [OFFERS]})
secure("permissions undone and redone", SET + [["set", OWN], ["ok"], ["rest"], ["hitit", "Undo"], *SAVE(u1), ["hitit", "Redo"], *SAVE(u2)], lambda o, p: must(not pypdf.PdfReader(u1).is_encrypted and rights(u2) == {"print", "print_well", "access"}), last=True)
secure("permissions on a signed file", SET + [["set", OWN], ["ok"], ["yes"], ["rest"]], lambda o, p: must(aes256(p)), file="signed.pdf", last=True)

# ---- Encrypting for people
PEOPLE = [["press", "encrypt-people"], ["dialog", "Encrypt for"]]
def people(name, words, who, not_, steps=(), after=(), ids=FEW, trusted=(), **more):
    def check(o, p):
        for w in who: must("100 euros" in (for_people(p, w) or ""), f"{w} cannot open it")
        for w in not_: must(for_people(p, w) is None, f"{w} can open it")
        assert b"Plain contract" not in Path(p).read_bytes()
    secure(f"encrypt for {name}", PEOPLE + [*steps, ["onlyrows", words], ["click", "Encrypt"], *after, ["rest"]], check, ids=ids, prefs={"trusted": [known(f) for f in trusted]}, free=True, **more)
people("me", ["Omar"], ["omar"], ["rita", "sasha"], toast="Encrypted for one person")
people("two of mine", ["Omar", "Rita"], ["omar", "rita"], ["sasha"], toast="Encrypted for 2 people")
people("me and somebody else", ["Omar", "Sasha"], ["omar", "sasha"], ["rita"], trusted=["sasha"])
ANYWAY = [["dialog", "You are not on"], ["click", "Encrypt Anyway"]]
people("somebody else only", ["Sasha"], ["sasha"], ["omar"], trusted=["sasha"], after=ANYWAY)
people("somebody from a certificate file", ["Omar", "Sasha"], ["omar", "sasha"], ["rita"], steps=[["click", "Add a Certificate…"], ["type", str(D / "sasha.pem")], ["dialog", "Trust the"], ["click", "Trust It"], ["dialog", "Encrypt for"]])
people("a large key", ["Big"], ["big"], ["omar"], ids=[card("big"), card("omar")])
people("an expired certificate", ["Old"], ["old"], ["omar"], ids=[card("old"), card("omar")])
secure("encrypt but not without me", PEOPLE + [["onlyrows", ["Sasha"]], ["click", "Encrypt"], ["dialog", "You are not on"], ["click", "Back"], ["dialog", "Encrypt for"], ["click", "Cancel"]], untouched, prefs={"trusted": [known("sasha")]})
secure("encrypt for nobody", PEOPLE + [["onlyrows", []], ["click", "Encrypt"], ["dialog", "Encrypt for"], ["rest"], ["see"], ["click", "Cancel"]], lambda o, p: (untouched(o, p), must("Tick at least one" in last(o)["toast"])))
secure("encrypt list says who cannot", PEOPLE + [["ticks"], ["click", "Cancel"]], lambda o, p: must([(on, off) for _, on, off in o["ticks"][0]] == [(True, False), (False, True), (False, False), (False, True)] and "elliptic curve" in o["ticks"][0][1][0] and "signing only" in o["ticks"][0][3][0], o["ticks"]), ids=[card("omar"), card("p256"), card("old")], prefs={"trusted": [known("signonly")]})
secure("encrypt with nobody known", PEOPLE + [["read"], ["click", "Cancel"]], says("You have no certificates yet"), ids=[])
secure("encrypt refuses a wrong certificate file", PEOPLE + [["click", "Add a Certificate…"], ["type", str(D / "junk.cer")], ["dialog", "Encrypt for"], ["click", "Cancel"]], untouched, toast="not a certificate")
def closed(name, steps, check, **more):
    """Encrypts for Omar, saves, closes, and then opens the file again with `steps`."""
    f = made("people-" + name.replace(" ", "-"), "p.pdf"); steps = [[f if x == "FILE" else x for x in s] for s in steps]
    secure(f"for people {name}", PEOPLE + [["onlyrows", ["Omar"]], ["click", "Encrypt"], ["rest"], *SAVE(f), ["close"], ["rest"], *steps], lambda o, p: check(o, p), last=True, **more)
AS = lambda who, *words: [["open", "FILE"], ["pick", who], *[["passw", w] for w in words], ["rest"], ["see"]]
def is_open(o, p): must(last(o)["name"] == "p.pdf" and last(o)["count"] == 3 and "100 euros" in for_people(p, "omar"), last(o)["toast"])
closed("opened by the right one", AS("Omar", "wrong", SECRET), is_open)
closed("not opened by another", AS("Rita", SECRET), lambda o, p: must(last(o).get("name") is None and "not meant for" in last(o)["toast"], last(o)["toast"]))
closed("opened with a file", [["open", "FILE"], ["dialog", "Open with which"], ["click", "Use a File…"], ["type", str(D / "omar.pfx")], ["passw", SECRET], ["rest"], ["see"]], is_open)
closed("not opened after all", [["open", "FILE"], ["dialog", "Open with which"], ["click", "Cancel"], ["rest"], ["see"]], lambda o, p: must(last(o).get("name") is None))
closed("changed and saved", AS("Omar", SECRET) + [["press", "rotate-right"], ["rest"]], is_open)
closed("not signed", AS("Omar", SECRET) + [s for t in ("sign-certificate", "certify", "time-stamp") for s in (["press", t], ["rest"], ["see"])], lambda o, p: must(all("encrypted for chosen people" in s["toast"] for s in o["see"][1:]), [s["toast"] for s in o["see"]]))
closed("protection shown and removed", AS("Omar", SECRET) + [["press", "permissions"], ["read"], ["click", "Remove Protection"], ["rest"]], lambda o, p: must("Only chosen people can open" in o["read"][0] and not pypdf.PdfReader(p).is_encrypted, o["read"]))
closed("changed to passwords", AS("Omar", SECRET) + [["press", "permissions"], ["click", "Change…"], *boxes(["print"]), ["set", OWN], ["ok"], ["rest"]], allowed({"print"}))
x1 = made("extract", "x.pdf")
closed("one page taken out", AS("Omar", SECRET) + [["choose", [0]], ["press", "extract-pages"], ["type", x1], ["rest"]], lambda o, p: must("100 euros" in (for_people(x1, "omar") or ""), "the page is not encrypted"))
v1, v2 = made("peopleundo", "a.pdf"), made("peopleundo", "b.pdf")
secure("encrypt undone and redone", PEOPLE + [["onlyrows", ["Omar"]], ["click", "Encrypt"], ["rest"], ["hitit", "Undo"], *SAVE(v1), ["hitit", "Redo"], *SAVE(v2)], lambda o, p: must(not pypdf.PdfReader(v1).is_encrypted and for_people(v2, "omar")), last=True)
secure("encrypt a signed file", PEOPLE + [["onlyrows", ["Omar"]], ["click", "Encrypt"], ["yes"], ["rest"]], lambda o, p: must(for_people(p, "omar")), file="signed.pdf", last=True)

# ---- Private data
KINDS = {"email": ["a.b+c@example.org", "x_y@mail.example.co.uk"], "phone": ["+44 20 7946 0958", "(202) 555-0143"], "card": ["4111 1111 1111 1111", "5555-5555-5555-4444"], "iban": ["DE89 3704 0044 0532 0130 00"], "id": ["078-05-1120"], "date": ["24 December 2026", "2026-12-24", "12/24/2026"], "web": ["https://example.org/a?b=1", "www.example.com"]}
def look_for(kinds, **more): return [["press", "find-private"], ["dialog", "Find private data"], ["set", {**{k: k in kinds for k in KINDS}, **more}], ["ok"]]
MARK = [["click", "Mark for Redaction"], ["rest"]]
APPLY = [["hitit", "Apply redaction…"], ["dialog", "Remove what"], ["click", "Remove Permanently"], ["rest"]]
def clean(o, p, gone, kept):
    t = " ".join(run("pdftotext", "-layout", p, "-").split()) + " ".join(x.extract_text() for x in reader(p).pages)
    for w in gone: must(w not in t and w not in everything(p), f"{w} is still there")
    for w in kept: must(w in t, f"{w} is gone")
ALL = [w for v in KINDS.values() for w in v]
def private(name, kinds, gone, n, steps=(), **more):
    secure(f"private {name}", look_for(kinds, **more) + [["dialog", f"{n} place{'s' * (n != 1)} found"], ["read"], *steps, *MARK, *APPLY], lambda o, p: clean(o, p, gone, [w for w in ALL + ["4111 1111 1111 1112", "DE88 3704", "Nothing of that kind"] if w not in gone]), file="private.pdf", toast="Redacted")
for k, v in KINDS.items(): private(f"kind {k}", [k], v, len(v))
private("all kinds", list(KINDS), ALL, len(ALL))
secure("private own words", look_for([], words="mister sample\n\nNOTHING") + [["dialog", "2 places found"], *MARK, *APPLY], lambda o, p: clean(o, p, ["Mister Sample", "Nothing"], ALL + ["of that kind here"]), file="private.pdf")
secure("private own pattern", look_for([], pattern=r"\b[A-Z]{2}-\d{4}\b") + [["dialog", "1 place found"], *MARK, *APPLY], lambda o, p: clean(o, p, ["AB-1234"], ALL + ["Mister Sample"]), file="private.pdf")
for n, w in [("wrong", "(["), ("far too large", "(a{1000}){1000}")]:
    secure(f"private {n} pattern", look_for([], pattern=w) + [["rest"]], untouched, file="private.pdf", toast="not a regular expression")
secure("private pattern that also fits nothing", look_for([], pattern="q*") + [["dialog", "Nothing found"], ["read"], ["shut"]], says("no search finds everything"), file="private.pdf")
secure("private nothing chosen", look_for([]), untouched, file="private.pdf", refused="Choose what to look for")
secure("private word that is not there", look_for([], words="zebra") + [["dialog", "Nothing found"], ["shut"]], untouched, file="private.pdf")
private("one left out", ["email"], ["x_y@mail.example.co.uk"], 2, steps=[["row", "a.b+c", False]])
private("a group left out", ["email", "card"], KINDS["card"], 4, steps=[["group", "Email", False]])
private("a group taken in again", ["email", "card"], KINDS["card"] + KINDS["email"], 4, steps=[["group", "Email", False], ["group", "Email", True]])
secure("private nothing ticked", look_for(["email"]) + [["group", "*", False], *MARK], untouched, file="private.pdf", toast="Nothing was ticked")
secure("private cancelled", look_for(["email"]) + [["dialog", "2 places"], ["click", "Cancel"]], untouched, file="private.pdf")
secure("private kinds are remembered", look_for(["web"]) + [["dialog", "2 places"], ["click", "Cancel"], ["press", "find-private"], ["ticks"], ["click", "Cancel"]], lambda o, p: must([k for k, on, _ in o["ticks"][0] if on] == ["web"], o["ticks"]), file="private.pdf")

# ---- Whole pages
PAGES = lambda v: [["press", "redact-pages"], ["dialog", "Redact whole"], ["set", {"pages": v}], ["ok"], ["rest"]]
for v in ("", "0", "4", "2-1", "a", "1,,x", "1-", "-1", "1.5"): secure(f"pages “{v}” refused", PAGES(v), untouched, refused="from 1 to 3")
def black(want):
    def check(o, p):
        for i, (s, page) in enumerate(zip(shots(p), reader(p).pages)):
            dark = sum(v < 40 for v in s.convert("L").tobytes()) / (s.width * s.height)
            must(dark > .98 and not page.extract_text().strip() if i in want else dark < .02 and "100 euros" in page.extract_text(), f"page {i+1}: {dark}")
        if len(want) == 3: must("100 euros" not in everything(p))
    return check
for v, want in [("1", {0}), ("2", {1}), ("2-3", {1, 2}), (" 3 , 1 ", {0, 2}), ("1-3", {0, 1, 2}), ("1,1,1", {0}), ("2 – 3", {1, 2})]: secure(f"pages “{v}”", PAGES(v) + APPLY, black(want), toast="Redacted")
secure("pages offer the one in view", [["press", "redact-pages"], ["ok"], ["rest"], *APPLY], black({1}), before=[["goto", 1]])
secure("pages marked and cleared", PAGES("1") + [["hitit", "Clear marks"], ["see"]], untouched)

# ---- Safety check
SAFE = [["press", "safety-check"], ["dialog", "What this"]]
RISKS = {"Programs": ["calc.exe"], "Scripts": ["SCRIPTONE", "SCRIPTTWO", "SCRIPTTHREE", "SCRIPTFOUR"], "Forms that": ["example.org/collect"], "Attached": ["tool.exe", "PAYLOAD99"], "Content from": ["other.pdf", "data.fdf"], "Sound": ["film.mov"], "Web links": ["example.org/link"]}
def safe(gone):
    def check(o, p):
        t = everything(p); every = [w for v in RISKS.values() for w in v]
        for w in every: must((w not in t) == (w in gone), f"{w} is {'still there' if w in gone else 'gone'}")
        must(texts(p)[0].split()[:2] == ["Risky", "page"])
    return check
secure("safety list", SAFE + [["read"], ["ticks"], ["click", "Close"]], lambda o, p: (says(*[w for v in RISKS.values() for w in v if w not in ("PAYLOAD99", "film.mov")], "Sound, video or a 3D model")(o, p), must(all(on == ("Web links" not in n and "example.org/link" not in n) for n, on, _ in o["ticks"][0]), o["ticks"]), untouched(o, p)), file="risky.pdf")
for k, v in RISKS.items(): secure(f"safety without {k}", SAFE + [["group", "*", False], ["group", k, True], ["click", "Remove Ticked"], ["rest"]], safe(v), file="risky.pdf", toast="removed")
secure("safety without anything", SAFE + [["group", "*", True], ["click", "Remove Ticked"], ["rest"], ["press", "safety-check"], ["dialog", "Nothing active"], ["shut"]], safe([w for v in RISKS.values() for w in v]), file="risky.pdf")
secure("safety without one script", SAFE + [["group", "*", False], ["row", "SCRIPTTWO", True], ["click", "Remove Ticked"], ["rest"]], safe(["SCRIPTTWO"]), file="risky.pdf")
secure("safety nothing ticked", SAFE + [["group", "*", False], ["click", "Remove Ticked"], ["rest"]], untouched, file="risky.pdf", toast="Nothing was ticked")

# ---- Trusted files and folders
AT = lambda p: os.path.realpath(D / "places" / p)
trust = lambda *ps: {"trusted-places": [{"path": AT(p), "folder": not p.endswith(".pdf"), "shown": AT(p)} for p in ps]}
def bar(*words, k=-1): return lambda o, p: must(all(w in o["see"][k]["active"] for w in words) if words else not o["see"][k]["active"], f"the bar says “{o['see'][k]['active']}”")
def both(*checks): return lambda o, p: [c(o, p) for c in checks]
def web(*urls): return lambda o, p: must([u for l in o["opened"] for u in l] == list(urls), o["opened"])
LINK = [["tap", 0, [135, 132]]]
ASKED = LINK + [["dialog", "Open this web page"], ["click", "Cancel"], ["opened"], ["see"]]
FREE = LINK + [["rest"], ["opened"], ["see"]]
RISKY = "places/out/risky.pdf"
WARNS = bar("an attached program, a link or button that starts a program or opens a file and 4 scripts", "None of it runs here", "Trust this file")
secure("places, a bar over an active file", [["see"]], both(WARNS, untouched), file=RISKY)
secure("places, no bar over a plain file", [["see"]], bar())
secure("places, no bar for common scripts of forms", [["see"]], bar(), file="usual.pdf")
secure("places, the bar leads to the safety check", [["hitit", "#active >> Look at it…"], ["dialog", "What this"], ["click", "Close"], ["see"]], WARNS, file=RISKY)
secure("places, the bar goes with what it tells of", SAFE + [["group", "*", True], ["click", "Remove Ticked"], ["rest"], ["see"]], bar(), file=RISKY)
secure("places, the bar stays if something is left", SAFE + [["group", "*", False], ["row", "SCRIPTTWO", True], ["click", "Remove Ticked"], ["rest"], ["see"]], bar("3 scripts"), file=RISKY)
secure("places, the bar put away stays away", [["hitit", "#active >> Put this away"], ["see"], ["open", str(D / "three.pdf")], ["rest"], ["hitit", "#tabs >> risky.pdf"], ["see"]], both(bar(k=0), bar()), file=RISKY)
secure("places, the bar is for one document only", [["see"], ["open", str(D / "three.pdf")], ["see"]], both(lambda o, p: must(o["see"][0]["active"]), bar()), file=RISKY)
# What is trusted, and what is not.
secure("places, an unknown file asks", ASKED, both(web(), WARNS), file=RISKY)
for n, f, t in [("the file itself", "in/risky.pdf", "in/risky.pdf"), ("a file in the folder", "in/risky.pdf", "in"), ("a file deeper in the folder", "in/deep/risky.pdf", "in"), ("one of several", "in2/risky.pdf", ("out", "in2"))]:
    secure(f"places, trusts {n}", FREE, both(web("https://example.org/link"), bar(), untouched), file=f"places/{f}", prefs=trust(*([t] if isinstance(t, str) else t)))
for n, f, t in [("a folder whose name starts the same", "in2/risky.pdf", "in"), ("another file of that name", "out/risky.pdf", "in/risky.pdf"), ("a file next to it by a way through it", "in/../out/risky.pdf", "in"), *([] if os.name == "nt" else [("what a link in it leads to", "in/link.pdf", "in")])]:
    secure(f"places, does not trust {n}", ASKED, both(web(), WARNS), file=f"places/{f}", prefs=trust(t))
if sys.platform in ("darwin", "win32"): secure("places, trusts in other letter case", FREE, both(web("https://example.org/link"), bar()), file="places/IN/Risky.PDF", prefs=trust("in"))
SITE = [["tap", 0, [115, 280]]]
secure("places, a button of a form asks", SITE + [["dialog", "Open this web page"], ["click", "Cancel"], ["opened"]], web(), file="usual.pdf")
secure("places, a button of a form that is trusted", SITE + [["opened"]], web("https://example.org/site"), file="usual.pdf", prefs={"trusted-places": [{"path": os.path.realpath(D / "usual.pdf"), "folder": False, "shown": "usual.pdf"}]})
SEND = [["tap", 0, [116, 280]], ["dialog", "Send this form"], ["read"], ["click", "Cancel"], ["rest"]]
secure("places, a trusted form still asks before it sends", SEND, both(says("example.org/collect"), untouched), file=RISKY, prefs=trust("out"))
def program(name, asked): return [["hitit", "#strip [aria-label='Attached files']"], ["hitit", ".item.file [aria-label^='Save']"], *([["until", "is a program"], ["click", "Save It Anyway"]] if asked else []), ["type", made(name, "t.exe")], ["rest"]]
got = lambda name: lambda o, p: must(open(made(name, "t.exe"), "rb").read() == b"PAYLOAD99")
secure("places, an attached program is warned of", program("place1", True), got("place1"), file=RISKY)
secure("places, an attached program from a trusted file", program("place2", False), got("place2"), file=RISKY, prefs=trust("out"))
# Making and changing the list.
remembered = lambda o: json.loads(json.loads(o["stored"]).get("trusted-places", "[]"))
secure("places, found in the settings", [["press", "settings"], ["hitit", ".settings-nav >> Privacy"], ["hitit", ".setting >> Show…", 1], ["dialog", "Trusted files"], ["read"], ["click", "Done"]], says("None yet"))
def on_list(*ps): return lambda o, p: must([(x["path"], x["folder"]) for x in remembered(o)] == [(AT(q), not q.endswith(".pdf")) for q in ps], remembered(o))
THIS = [["hitit", "#active >> Trust this file…"], ["dialog", "Trust “risky.pdf”"], ["read"]]
secure("places, this file from the bar", THIS + [["click", "Trust This File"], ["rest"], ["stored"]] + FREE, both(on_list("out/risky.pdf"), bar(), web("https://example.org/link"), says("Scripts never run", "never sent without a question"), untouched), file=RISKY)
secure("places, its folder from the bar", THIS + [["click", "Trust Its Folder…"], ["dialog", "Trust everything in"], ["read"], ["click", "Trust the Folder"], ["rest"], ["stored"], ["open", AT("out/risky.pdf")], ["see"]], both(on_list("out"), bar(), says(AT("out"))), file=RISKY)
secure("places, not after all", THIS + [["click", "Cancel"], ["rest"], ["stored"], ["see"]], both(on_list(), WARNS), file=RISKY)
PLACES = [["press", "trusted-places"], ["dialog", "Trusted files"]]
secure("places, a folder added to the list", PLACES + [["click", "Add a folder…"], ["type", str(D / "places/out/../in")], ["rest"], ["read"], ["stored"], ["click", "Done"], ["see"]], both(on_list("in"), says("Everything in " + AT("in"), "downloads"), bar()), file="places/in/risky.pdf")
secure("places, a file added to the list", PLACES + [["click", "Add a file…"], ["type", str(D / "places/out/risky.pdf")], ["rest"], ["read"], ["stored"], ["click", "Done"]], both(on_list("out/risky.pdf"), says("Only " + AT("out/risky.pdf"))))
secure("places, taken off the list", PLACES + [["within", "in2", "Take off the list"], ["rest"], ["stored"], ["click", "Done"], ["see"]], both(on_list("out"), WARNS), file="places/in2/risky.pdf", prefs=trust("out", "in2"))
secure("places, a whole disk is refused", PLACES + [["click", "Add a folder…"], ["type", os.path.abspath(os.sep)], ["rest"], ["stored"], ["click", "Done"]], on_list(), toast="whole disk")
secure("places, a copy elsewhere is not trusted", [["see"], ["press", "save-as"], ["type", made("place3", "copy.pdf")], ["rest"], ["see"]], both(bar(k=0), WARNS), file=RISKY, prefs=trust("out"))
secure("safety of a plain file", [["press", "safety-check"], ["dialog", "Nothing active"], ["read"], ["shut"]], says("not a virus scan"))
main()
