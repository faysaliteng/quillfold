"""Files in the cloud: signing in, looking around, opening, saving back, keeping both, and what can go wrong. All services are played by clouds.py."""
from common import *
import base64, urllib.request, zlib
D = OUT / "cloud"; D.mkdir(parents=True, exist_ok=True)
# A port beside those of the run, see run.mjs. The page never learns it.
PORT = int(os.environ.get("CLOUD_PORT") or 4888)
if sys.argv[1:] == []:
    sample(OUT / "sample.pdf")
    try: urllib.request.urlopen(f"http://127.0.0.1:{PORT}/quit", timeout=5).read(); time.sleep(0.5)
    except OSError: pass
    (D / "asked.txt").write_text(""); (D / "run.txt").write_text(str(time.time_ns() // 1000000))
    subprocess.Popen([sys.executable, str(HERE / "clouds.py"), str(D), str(PORT), str(OUT / "sample.pdf")], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
RUN = (D / "run.txt").read_text() if (D / "run.txt").exists() else "0"

def world(name, mode="fine"): return f"{mode}-{name.replace(' ', '-')}-{RUN}"
def saved(name, mode="fine"):
    """The files that have arrived, by name."""
    d = D / "saved" / world(name, mode); return {urllib.request.unquote(f.stem.rsplit(".", 1)[0] + ".pdf" if f.stem.endswith(".pdf") else f.stem): f for f in d.glob("*") if f.is_file()}
def cloud(name, steps, check=None, *, mode="fine", service="OneDrive", start=None, **more):
    before = [["clouds", world(name, mode)], ["press", "cloud"], ["dialog", "Cloud"]]
    enter = start if start is not None else [["click", service], ["click", SIGN if service in ("OneDrive", "SharePoint") else f"Connect {service}…"], ["cloudlist"]]
    case(name, [*before, *enter, *steps], check, last=True, **more)
SIGN = "Sign in with Microsoft"
OPEN = lambda f: [["cloudrow", f], ["arrived", f]]
CHANGE = [["run", "rotate_pages", {"pages": [0], "turns": 1}]]
SAVE = [["press", "save"], ["rest"]]
def turned(f): must(reader(str(f)).pages[0].rotation == 90, "is not the changed document"); must(len(reader(str(f)).pages) == 8)
def tab(o, *want): t = o["see"][-1]["tabs"]; must(t == ["Start", *want], t)
def heard(*words):
    def check(o, p):
        for w in words: must(any(w in r for r in o["read"]), f"no “{w}” in: {o['read']}")
    return check

# ---- Setting up and signing in
cloud("needs setting up", [["click", "OneDriveNeeds setting up"], ["read"], ["click", "Save"], ["see"], ["set", {"Client ID": "two words"}], ["click", "Save"], ["see"], ["set", {"Client ID": world("needs setting up")}], ["click", "Save"], ["rest"], ["read"], ["click", SIGN], ["cloudlist"], ["read"], ["click", "Close"]],
      lambda o, p: (heard("http://localhost", "Files.ReadWrite", "Your browser opens", "Contract.pdf")(o, p), must("Enter the client ID first" in o["see"][0]["toast"], o["see"][0]["toast"]), must("not a client ID" in o["see"][1]["toast"], o["see"][1]["toast"])), start=[["clouds", ""], ["shut"], ["press", "cloud"]])
cloud("nothing is asked before a button", [["click", "OneDrive"], ["read"], ["click", "Close"]], lambda o, p: must(not (D / "saved" / world("nothing is asked before a button")).exists(), "went online"), start=[])
for mode, says in [("refused", "permission was not given"), ("forged", "does not belong to this sign-in")]:
    cloud(f"sign-in {mode}", [["click", "OneDrive"], ["click", SIGN], ["rest"], ["see"], ["read"], ["click", "Close"]], lambda o, p, says=says: (must(says in o["see"][0]["toast"], o["see"][0]["toast"]), must("Connected" not in o["read"][0], o["read"])), mode=mode, start=[])
cloud("sign-in stopped", [["click", "OneDrive"], ["click", SIGN], ["until", "Quillfold waits for you"], ["click", "Stop"], ["rest"], ["see"], ["read"], ["click", "Close"]], lambda o, p: (must(not o["see"][0]["toast"], o["see"][0]["toast"]), heard("Your browser opens")(o, p)), mode="nobody", start=[])
cloud("closing the window ends the sign-in", [["click", "OneDrive"], ["click", SIGN], ["until", "Quillfold waits for you"], ["click", "Close"], ["rest"], ["press", "cloud"], ["read"], ["click", "Close"]], lambda o, p: must("Connected" not in o["read"][0]), mode="nobody", start=[])
cloud("disconnect", [*OPEN("Contract.pdf"), ["press", "cloud"], ["cloudlist"], ["click", "OneDrive: more"], ["menuitem", "Disconnect"], ["dialog", "Disconnect"], ["read"], ["click", "Disconnect"], ["dialog", "Cloud"], ["rest"], ["read"], ["click", "Close"], *CHANGE, ["press", "save"], ["rest"], ["see"]],
      lambda o, p: (heard("Your files in OneDrive stay as they are", "1 open document can then only be saved on this computer")(o, p), must("Connected" not in o["read"][-1]), must("no longer there" in o["see"][0]["toast"], o["see"][0]["toast"]), tab(o, "sample.pdf", "Contract.pdf*!")))

# ---- Looking around
def look(o, p):
    names = o["texts"][0]
    must([n for n in names if n.startswith("Twice.pdf")] and sum(n.startswith("Twice.pdf") for n in names) == 2, names)
    for n in ("Reports", "চুক্তি ২০২৬.pdf", "CON.pdf", "a:b?.pdf"): must(any(x.startswith(n) for x in names), f"{n} is missing")
    must(not any("Photo" in n for n in names), names); must("2 other files are not shown" in o["read"][0], o["read"][0])
cloud("folder", [["texts", ".cloud-row"], ["read"], ["click", "Close"]], look)
cloud("folders inside", [["cloudrow", "Reports"], ["cloudlist"], ["texts", ".cloud-row"], ["texts", ".crumbs"], *OPEN("Deep.pdf"), ["press", "cloud"], ["cloudlist"], ["texts", ".crumbs"], ["hitit", ".crumbs button", 0], ["cloudlist"], ["texts", ".cloud-row"], ["click", "Close"], ["see"]],
      lambda o, p: (must(len(o["texts"][0]) == 1 and "Reports" in o["texts"][1][0]), must(o["texts"][2] == o["texts"][1], "the folder is forgotten"), must(len(o["texts"][3]) > 10), tab(o, "sample.pdf", "Deep.pdf*")))
cloud("empty folder", [["cloudrow", "Empty"], ["cloudlist"], ["read"], ["click", "Close"]], heard("There is no PDF and no folder here."))
cloud("many files", [["cloudrow", "Many files"], ["cloudlist"], ["texts", ".cloud-row"], ["click", "Show More"], ["cloudlist"], ["texts", ".cloud-row"], ["read"], ["click", "Close"]],
      lambda o, p: (must([len(t) for t in o["texts"]] == [200, 250], [len(t) for t in o["texts"]]), must("Show More" not in o["read"][0])))
cloud("search", [["set", {"Search OneDrive": "deep"}], ["click", "Search"], ["rest"], ["cloudlist"], ["texts", ".cloud-row"], ["set", {"Search OneDrive": "o'clock"}], ["click", "Search"], ["rest"], ["cloudlist"], ["read"], ["click", "Close"]],
      lambda o, p: (must(len(o["texts"][0]) == 1 and o["texts"][0][0].startswith("Deep.pdf"), o["texts"]), heard("Nothing was found.")(o, p)))

# ---- Opening and saving back
def back(name, file="Contract.pdf", service="OneDrive"):
    def check(o, p):
        must(f"Saved in {service}" in o["see"][-1]["toast"], o["see"][-1]["toast"]); tab(o, "sample.pdf", f"{file}*"); turned(saved(name)[file])
    return check
for name, f in [("save back", "Contract.pdf"), ("save back after breaks", "Breaks off.pdf"), ("save back after a pause", "Asks for a pause.pdf"), ("save back in another script", "চুক্তি ২০২৬.pdf")]:
    cloud(name, [*OPEN(f), *CHANGE, *SAVE, ["see"]], back(name, f))
cloud("save twice", [*OPEN("Contract.pdf"), *CHANGE, *SAVE, ["run", "rotate_pages", {"pages": [0], "turns": 1}], *SAVE, ["see"]], lambda o, p: (tab(o, "sample.pdf", "Contract.pdf*"), must(reader(str(saved("save twice")["Contract.pdf"])).pages[0].rotation == 180)))
cloud("save back from the ribbon", [*OPEN("Contract.pdf"), *CHANGE, ["press", "cloud-save"], ["rest"], ["see"]], back("save back from the ribbon"))
cloud("nothing to save", [*OPEN("Contract.pdf"), ["see"], ["ribbon", "save"]], lambda o, p: (must(o["ribbon"] == [False], "Save can be pressed"), tab(o, "sample.pdf", "Contract.pdf*")))
cloud("open twice", [*OPEN("Contract.pdf"), ["press", "cloud"], ["cloudlist"], ["cloudrow", "Contract.pdf"], ["rest"], ["see"]], lambda o, p: tab(o, "sample.pdf", "Contract.pdf*"))
for name, f, says in [("no room", "No room.pdf", "not enough room"), ("no right", "Not allowed.pdf", "not allow"), ("locked", "Locked.pdf", "locked|in use|checked out")]:
    cloud(name, [*OPEN(f), *CHANGE, *SAVE, ["see"]], lambda o, p, f=f, says=says: (must(re.search(says, o["see"][0]["toast"]), o["see"][0]["toast"]), tab(o, "sample.pdf", f"{f}*!")))
cloud("no network", [*OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"]], lambda o, p: (must("could not be reached" in o["see"][0]["toast"] or "connection" in o["see"][0]["toast"], o["see"][0]["toast"]), tab(o, "sample.pdf", "Contract.pdf*!")), mode="offline")
cloud("permission ran out", [*OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"]], lambda o, p: (tab(o, "sample.pdf", "Contract.pdf*"), turned(saved("permission ran out", "ended")["Contract.pdf"])), mode="ended")
cloud("permission withdrawn", [*OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"], ["press", "cloud"], ["rest"], ["read"], ["click", SIGN], ["cloudlist"], ["click", "Close"], ["press", "save"], ["rest"], ["see"]],
      lambda o, p: (must("sign in again" in o["see"][0]["toast"].lower(), o["see"][0]["toast"]), must(o["see"][0]["tabs"][2] == "Contract.pdf*!"), heard("asks you to sign in again")(o, p), tab(o, "sample.pdf", "Contract.pdf*"), turned(saved("permission withdrawn", "withdrawn")["Contract.pdf"])), mode="withdrawn")
cloud("saving stopped", [*OPEN("Slow.pdf"), *CHANGE, ["press", "save"], ["transfer", "Saving"], ["rest"], ["see"]], lambda o, p: (tab(o, "sample.pdf", "Slow.pdf*!"), must("Saved" not in o["see"][0]["toast"]), must(not saved("saving stopped"), "it arrived")))
cloud("opening stopped", [["cloudrow", "Slow.pdf"], ["transfer", "Opening"], ["rest"], ["see"]], lambda o, p: tab(o, "sample.pdf*"))
cloud("window can be used meanwhile", [*OPEN("Slow.pdf"), *CHANGE, ["press", "save"], ["transfer", "Saving", False], ["quick", "rotate_pages", {"pages": [1], "turns": 1}], ["rest"], ["see"]],
      lambda o, p: (must(o["quick"][0] < 2500, f"waited {o['quick'][0]} ms"), tab(o, "sample.pdf", "Slow.pdf*!"), turned(saved("window can be used meanwhile")["Slow.pdf"])))

# ---- Changed by somebody else
ASKED = [*OPEN("Changed.pdf"), *CHANGE, *SAVE, ["dialog", "“Changed.pdf” was changed"], ["read"]]
def rita(o): must("Rita Sample saved it" in o["read"][0] and "Nothing in OneDrive has been replaced" in o["read"][0], o["read"][0])
cloud("changed, cancel", [*ASKED, ["click", "Cancel"], ["rest"], ["see"]], lambda o, p: (rita(o), tab(o, "sample.pdf", "Changed.pdf*!"), must(not saved("changed, cancel"))))
cloud("changed, keep both", [*ASKED, ["click", "Keep Both"], ["rest"], ["see"]], lambda o, p: (rita(o), tab(o, "sample.pdf", "Changed (my changes).pdf*"), must(list(saved("changed, keep both")) == ["Changed (my changes).pdf"], saved("changed, keep both")), turned(saved("changed, keep both")["Changed (my changes).pdf"])))
cloud("changed, replace", [*ASKED, ["click", "Replace Theirs"], ["rest"], ["see"]], lambda o, p: (rita(o), tab(o, "sample.pdf", "Changed.pdf*"), turned(saved("changed, replace")["Changed.pdf"])))
cloud("changed, open theirs", [*ASKED, ["click", "Open Theirs"], ["rest"], ["see"]], lambda o, p: (rita(o), tab(o, "sample.pdf", "Changed.pdf!", "Changed.pdf*")))

# ---- Copies
COPY = lambda name: [["set", {"Name of the copy": name}], ["click", "Save a Copy Here"], ["rest"]]
cloud("copy", [["cloudrow", "Reports"], ["cloudlist"], *COPY("Mine"), ["see"]], lambda o, p: (must("Saved in OneDrive as “Mine.pdf”" in o["see"][0]["toast"], o["see"][0]["toast"]), tab(o, "sample.pdf*"), must(sheets(str(saved("copy")["Mine.pdf"])) == list(range(1, 9)))))
cloud("copy with a taken name", [*COPY("Contract.pdf"), ["dialog", "“Contract.pdf” is there already"], ["click", "Keep Both"], ["rest"], ["see"]], lambda o, p: must(list(saved("copy with a taken name")) == ["Contract 2.pdf"], saved("copy with a taken name")))
cloud("copy with an odd name", [*COPY("CON: a/b?"), ["see"]], lambda o, p: must(list(saved("copy with an odd name")) == ["CON_ a_b_.pdf"], saved("copy with an odd name")))
cloud("copy without a name", [["set", {"Name of the copy": " "}], ["click", "Save a Copy Here"], ["see"], ["click", "Close"]], lambda o, p: must("Type a name first" in o["see"][0]["toast"]))

# ---- SharePoint
IN = [["cloudrow", "Office"], ["cloudlist"], ["cloudrow", "Documents"], ["cloudlist"]]
cloud("site", [["read"], *IN, *OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"]], back("site", service="SharePoint"), service="SharePoint")
cloud("site found by name", [["set", {"Search SharePoint": "sales"}], ["click", "Search"], ["rest"], ["cloudlist"], ["texts", ".cloud-row"], ["click", "Close"]], lambda o, p: must(o["texts"][0] == ["Site about sales"], o["texts"]), service="SharePoint")
MORE = [["click", "More for Contract.pdf"]]
cloud("check out and in", [*IN, *MORE, ["menuitem", "Check out"], ["rest"], ["cloudlist"], ["rowmark", "Contract.pdf"], *MORE, ["menuitem", "Check in"], ["dialog", "Check in"], ["setone", "New prices"], ["click", "Check In"], ["rest"], ["cloudlist"], ["rowmark", "Contract.pdf"], ["click", "Close"]],
      lambda o, p: must(o["rowmarks"] == ["Checked out by Omar Sample", None], o["rowmarks"]), service="SharePoint")
cloud("undo a check-out", [*IN, *MORE, ["menuitem", "Check out"], ["rest"], ["cloudlist"], *MORE, ["menuitem", "Undo check-out"], ["rest"], ["cloudlist"], ["rowmark", "Contract.pdf"], ["click", "Close"]], lambda o, p: must(o["rowmarks"] == [None], o["rowmarks"]), service="SharePoint")

# ---- Google Drive
CHOSEN = [["read"], ["click", "Choose in Google Drive…"], ["rest"], ["cloudlist"], ["see"], ["texts", ".cloud-row"]]
def google(name, steps, check): cloud(name, steps, check, service="Google Drive")
google("google, choose", [*CHOSEN, ["click", "Close"]], lambda o, p: (heard("only files that you have chosen")(o, p), must("has opened 2 entries" in o["see"][0]["toast"], o["see"][0]["toast"]), must([t.split(".pdf")[0] for t in o["texts"][0]] == ["Contract", "Same moment"], o["texts"])))
google("google, save back", [*CHOSEN, *OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"]], back("google, save back", service="Google Drive"))
google("google, same moment", [*CHOSEN, *OPEN("Same moment.pdf"), *CHANGE, *SAVE, ["dialog", "Somebody else saved at the same moment"], ["read"], ["click", "Keep Both"], ["rest"], ["see"]],
       lambda o, p: (must("Rita Sample saved it" in o["read"][-1], o["read"][-1]), tab(o, "sample.pdf", "Same moment.pdf*"), must(sorted(saved("google, same moment")) == ["Same moment (Rita Sample).pdf", "Same moment.pdf"], saved("google, same moment")), turned(saved("google, same moment")["Same moment.pdf"]), must(saved("google, same moment")["Same moment (Rita Sample).pdf"].read_bytes().endswith(b"by Rita"))))
google("google, copy and taken name", [*COPY("Mine.pdf"), ["press", "cloud"], ["cloudlist"], *COPY("Mine.pdf"), ["dialog", "“Mine.pdf” is there already"], ["click", "Cancel"], ["rest"]], lambda o, p: must(list(saved("google, copy and taken name")) == ["Mine.pdf"], saved("google, copy and taken name")))

# ---- Dropbox
def dropbox(name, steps, check): cloud(name, steps, check, service="Dropbox")
dropbox("dropbox, look around", [["texts", ".cloud-row"], ["read"], ["cloudrow", "Reports"], ["cloudlist"], ["texts", ".cloud-row"], ["set", {"Search Dropbox": "contr"}], ["click", "Search"], ["rest"], ["cloudlist"], ["texts", ".cloud-row"], ["click", "Close"]],
        lambda o, p: (must([t[:7] for t in o["texts"][0][:3]] == ["Empty", "Many fi", "Reports"], o["texts"][0][:4]), must(any(t.startswith("চুক্তি") for t in o["texts"][0])), heard("2 other files are not shown")(o, p), must([t[:8] for t in o["texts"][1]] == ["Deep.pdf"]), must([t[:12] for t in o["texts"][2]] == ["Contract.pdf"])))
dropbox("dropbox, save back", [*OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"]], back("dropbox, save back", service="Dropbox"))
dropbox("dropbox, no room", [*OPEN("No room.pdf"), *CHANGE, *SAVE, ["see"]], lambda o, p: (must("not enough room" in o["see"][0]["toast"], o["see"][0]["toast"]), tab(o, "sample.pdf", "No room.pdf*!")))
dropbox("dropbox, changed, keep both", [*OPEN("Changed.pdf"), *CHANGE, *SAVE, ["dialog", "“Changed.pdf” was changed"], ["read"], ["click", "Keep Both"], ["rest"], ["see"]], lambda o, p: (must("Somebody saved it" in o["read"][0]), tab(o, "sample.pdf", "Changed (my changes).pdf*"), turned(saved("dropbox, changed, keep both")["Changed (my changes).pdf"])))
dropbox("dropbox, copy", [["cloudrow", "Reports"], ["cloudlist"], *COPY("Mine"), ["see"]], lambda o, p: must("Saved in Dropbox as “Mine.pdf”" in o["see"][0]["toast"], o["see"][0]["toast"]))

# ---- Box
def box(name, steps, check, **more): cloud(name, steps, check, service="Box", **more)
box("box, secret needed", [["click", "BoxNeeds setting up"], ["read"], ["set", {"Client ID": world("box, secret needed")}], ["click", "Save"], ["rest"], ["read"], ["click", "Connect Box…"], ["rest"], ["see"], ["click", "Set up…"], ["set", {"Client secret": "made-up"}], ["click", "Save"], ["rest"], ["click", "Connect Box…"], ["cloudlist"], ["read"], ["click", "Close"]],
    lambda o, p: (heard("http://127.0.0.1/box", "Contract.pdf")(o, p), must("the secret as well" in o["see"][0]["toast"], o["see"][0]["toast"]), must(not any("made-up" in r for r in o["read"]))), start=[["clouds", ""], ["shut"], ["press", "cloud"]])
box("box, many files", [["cloudrow", "Many files"], ["cloudlist"], ["texts", ".cloud-row"], ["click", "Show More"], ["cloudlist"], ["texts", ".cloud-row"], ["click", "Close"]], lambda o, p: must([len(t) for t in o["texts"]] == [200, 250], [len(t) for t in o["texts"]]))
box("box, save back", [*OPEN("Contract.pdf"), *CHANGE, *SAVE, ["see"]], back("box, save back", service="Box"))
box("box, no room", [*OPEN("No room.pdf"), *CHANGE, *SAVE, ["see"]], lambda o, p: (must("not enough room" in o["see"][0]["toast"], o["see"][0]["toast"]), tab(o, "sample.pdf", "No room.pdf*!")))
box("box, changed, replace theirs", [*OPEN("Changed.pdf"), *CHANGE, *SAVE, ["dialog", "“Changed.pdf” was changed"], ["read"], ["click", "Replace Theirs"], ["rest"], ["see"]], lambda o, p: (must("Rita Sample saved it" in o["read"][0]), tab(o, "sample.pdf", "Changed.pdf*"), turned(saved("box, changed, replace theirs")["Changed.pdf"])))
box("box, copy", [*COPY("Mine"), ["see"]], lambda o, p: must("Saved in Box as “Mine.pdf”" in o["see"][0]["toast"], o["see"][0]["toast"]))

# ---- Sending documents to people who sign them
def sign(name, steps, check=None, *, service="DocuSign", **more):
    cloud(name, [["until", "Connected as"], ["click", "Close"], *steps], check, start=[["click", service], ["click", f"Connect {service}…"]], service=service, **more)
def who(subject, second="Anis Rahman"):
    return [["press", "sign-send"], ["dialog", "Send for signature: who"], ["click", "Add a Person"], ["click", "Add a Person"], ["set", {"Name of person 1": "Rita Sample", "Email of person 1": "rita@example.org", "Name of person 2": second, "Email of person 2": "anis@example.org", "Name of person 3": "Omar Sample", "Email of person 3": "omar@example.org", "What person 3 does": "copy", "Subject": subject}], ["click", "Place the Fields"], ["dialog", "Send for signature: where"]]
def where(second="Anis Rahman"):
    return [["click", "Put It in the Middle"], ["click", "Date"], ["click", "Page after"], ["click", "Put It in the Middle"], ["click", second], ["click", "Signature"], ["click", "Put It in the Middle"], ["click", "Look It Over"], ["dialog", "Send this for signature?"]]
LETTER = lambda name: json.loads((D / "saved" / world(name) / "sent.json").read_text())
SENT = [["press", "sign-sent"], ["dialog", "Sent for signature"], ["until", "rita@example.org"]]
def asked(o, p):
    v = LETTER("sign, send"); r = v["recipients"]
    must([(s["name"], s["routingOrder"]) for s in r["signers"]] == [("Rita Sample", "1"), ("আনিস রহমান", "2")], r); must(r["carbonCopies"][0]["email"] == "omar@example.org", r)
    must([q.extract_text() for q in pypdf.PdfReader(io.BytesIO(base64.b64decode(v["documents"][0]["documentBase64"]))).pages] == [q.extract_text() for q in reader(str(OUT / "sample.pdf")).pages], "another document was sent"); must(v["emailBlurb"] == "Thank you", v["emailBlurb"])
    tabs = r["signers"][0]["tabs"]; must((len(tabs["signHereTabs"]), tabs["signHereTabs"][0]["pageNumber"], tabs["dateSignedTabs"][0]["pageNumber"]) == (1, "1", "2"), tabs); must(r["signers"][1]["tabs"]["signHereTabs"][0]["pageNumber"] == "2", r)
    heard("goes to DocuSign", "rita@example.org", "Signature on page 1. Date on page 2", "Gets a copy", "Each one is asked when the one before has finished", "আনিস রহমান (anis@example.org): not asked yet")(o, p); must("Sent with DocuSign" in o["see"][0]["toast"], o["see"][0]["toast"])
sign("sign, send", [["press", "sign-send"], ["dialog", "Send for signature: who"], ["set", {"Message": "Thank you"}], ["click", "Cancel"], *who("The contract", "আনিস রহমান"), *where("আনিস রহমান"), ["read"], ["click", "Send"], ["rest"], ["see"], *SENT, ["read"], ["click", "Close"]], asked)
sign("sign, look and go back", [*who("The contract"), ["click", "Put It in the Middle"], ["click", "Look It Over"], ["see"], ["dialog", "Send for signature: where"], ["click", "Back"], ["dialog", "Send for signature: who"], ["set", {"Email of person 2": "anis"}], ["click", "Place the Fields"], ["see"], ["dialog", "Send for signature: who"], ["click", "Cancel"], ["rest"]],
     lambda o, p: (must("Anis Rahman has no place to sign" in o["see"][0]["toast"], o["see"][0]["toast"]), must("complete email address" in o["see"][1]["toast"], o["see"][1]["toast"]), must(not (D / "saved" / world("sign, look and go back") / "sent.json").exists(), "it was sent")))
sign("sign, refused by the service", [*who("The full contract"), *where(), ["click", "Send"], ["rest"], ["see"], ["press", "sign-send"], ["dialog", "Send for signature: who"], ["click", "Place the Fields"], ["dialog", "Send for signature: where"], ["read"], ["click", "Cancel"]],
     lambda o, p: (must("no more documents left" in o["see"][0]["toast"], o["see"][0]["toast"]), heard("3 fields on 2 pages")(o, p)))
sign("sign, open the signed file", [*who("The finished contract"), *where(), ["click", "Send"], ["rest"], *SENT, ["read"], ["click", "Open Signed File"], ["rest"], ["see"]], lambda o, p: (heard("Finished", "Rita Sample (rita@example.org): has signed")(o, p), tab(o, "sample.pdf", "The finished contract (signed).pdf*")))
sign("sign, declined", [*who("The declined contract"), *where(), ["click", "Send"], ["rest"], *SENT, ["read"], ["click", "Close"]], heard("Declined", "Reason: Wrong date", "has declined"))
sign("sign, take back", [*who("The contract"), *where(), ["click", "Send"], ["rest"], *SENT, ["click", "Take Back…"], ["dialog", "Take back"], ["answer", "A mistake"], ["until", "Taken back"], ["read"], ["click", "Close"]],
     lambda o, p: must(json.loads((D / "saved" / world("sign, take back") / "back.json").read_text()) == {"status": "voided", "voidedReason": "A mistake"}))
def counted(o, p):
    v = LETTER("foxit esign, send"); f = v["fields"][0]; q = reader(str(OUT / "sample.pdf")).pages[0].cropbox
    middle = ((f["x"] + f["width"] / 2) * 3 / 4, (f["y"] + f["height"] / 2) * 3 / 4); must(abs(middle[0] - float(q.width) / 2) < 3 and abs(middle[1] - float(q.height) / 2) < 3, middle)
    heard("goes to Foxit eSign", "Waiting")(o, p); must("Sent with Foxit eSign" in o["see"][0]["toast"], o["see"][0]["toast"])
sign("foxit esign, send", [*who("The contract"), *where(), ["read"], ["click", "Send"], ["rest"], ["see"], *SENT, ["read"], ["click", "Close"]], counted, service="Foxit eSign")
cloud("signing needs setting up", [["press", "sign-send"], ["dialog", "Connect a signing service first"], ["click", "Open Cloud"], ["dialog", "Cloud"], ["click", "DocuSignNeeds setting up"], ["read"], ["click", "Foxit eSignNeeds setting up"], ["read"], ["set", {"API key": world("signing needs setting up"), "Region of your account": "eu1.foxitesign.foxit.com"}], ["click", "Save"], ["rest"], ["click", "Connect Foxit eSign…"], ["see"], ["click", "Set up…"], ["set", {"API secret": "wrong"}], ["click", "Save"], ["rest"], ["click", "Connect Foxit eSign…"], ["rest"], ["see"], ["read"], ["click", "Close"]],
      lambda o, p: (heard("http://localhost:47814/", "http://localhost:47815/", "PKCE", "no sign-in for programs")(o, p), must("secret" in o["see"][0]["toast"], o["see"][0]["toast"]), must("secret is wrong" in o["see"][1]["toast"], o["see"][1]["toast"]), must("Connected" not in o["read"][-1])), start=[["clouds", ""], ["shut"]])

# ---- What Microsoft's labels and rights service leave in a file. Made here after their description, not with their programs.
def labelled(path):
    w = pypdf.PdfWriter(clone_from=str(OUT / "sample.pdf")); L = "/MSIP_Label_2096f6a2-d2f7-48be-b329-b73aaa526e5d_"
    w.add_metadata({L + "Enabled": "true", L + "Name": "Confidential", L + "SetDate": "2026-12-01T10:00:00Z", L + "Method": "Privileged", L + "ContentBits": "2", "/Room": "12"}); w.write(path)
def covered(path):
    w = pypdf.PdfWriter(clone_from=str(OUT / "sample.pdf")); w.add_attachment("real.pdf", b"locked"); N = pypdf.generic.NameObject; X = pypdf.generic.DictionaryObject
    spec = w._root_object["/Names"]["/EmbeddedFiles"]["/Names"][1].get_object(); spec[N("/AFRelationship")] = N("/EncryptedPayload"); spec[N("/EP")] = X({N("/Type"): N("/EncryptedPayload"), N("/Subtype"): N("/MicrosoftIRMServices")}); w.write(path)
if sys.argv[1:] == []: labelled(D / "label.pdf"); covered(D / "cover.pdf"); (D / "locked.pdf").write_bytes(b".pfile\0\0 locked")
def kept(o, p):
    heard("Sensitivity label", "Confidential: set on", "by a person, with a footer")(o, p); must("MSIP" not in o["read"][0], "the raw entries show")
    i = reader(str(D / "label-out.pdf")).metadata; must(i.title == "New title" and i["/Room"] == "12" and i["/MSIP_Label_2096f6a2-d2f7-48be-b329-b73aaa526e5d_Name"] == "Confidential", dict(i))
case("label shown and kept", [["open", str(D / "label.pdf")], ["press", "properties"], ["dialog", "Properties"], ["read"], ["set", {"Title": "New title"}], ["click", "Save Changes"], ["rest"], ["press", "save-as"], ["type", str(D / "label-out.pdf")], ["rest"]], kept, last=True)
case("only a cover", [["open", str(D / "cover.pdf")], ["rest"], ["texts", "#notice"], ["press", "close"], ["rest"], ["texts", "#notice:not([hidden])"], ["open", str(D / "locked.pdf")], ["rest"], ["see"]], lambda o, p: (must("This is only a cover" in o["texts"][0][0], o["texts"]), must(not o["texts"][1], o["texts"]), must("Microsoft's rights service" in o["see"][0]["toast"], o["see"][0]["toast"])), last=True)

# ---- Nothing secret is written down anywhere
def quiet(o, p):
    said = json.dumps(o) + "".join(f.read_text(errors="replace") for f in [D / "asked.txt", *OUT.glob("results-cloud-*.json")])
    must("ACCESS-" not in said and "REFRESH-" not in said and "SECRET IN THE ADDRESS" not in said and "SIGNED" not in said, "a secret shows itself")
cloud("nothing secret in the window", [*OPEN("Contract.pdf"), ["stored"], ["press", "cloud"], ["cloudlist"], ["read"], ["told", "cloud_state"], ["click", "Close"]], quiet)

if __name__ == "__main__": main()
