"""The window around the documents: work that survives a crash, documents that open again where they were left, settings, layers, panels and guides."""
from common import *
S0 = str(OUT / "sample.pdf")
NEW_RUN = sys.argv[1:] == []
if NEW_RUN: OUT.mkdir(exist_ok=True); sample(S0)
def see(o, k=-1): return o["see"][k]
def V(name, steps, check, **more):
    """A case that must leave the document alone."""
    case(name, steps, lambda o, p: (must(not o["changed"], "changed the document"), check(o)), **more)

# ---- After a crash. The server is really killed, and started again.
FOUND = "Unsaved work was found"
SQUARE = [["press", "mark-square"], ["drag", 0, [100, 500], [220, 560]], ["press", "select"]]
KEPT = [["pause", 11000]]                    # The copy is made ten seconds after the last change.
CRASH = [["restart", "crash"], ["rest"]]
def square(path, page=0): return [a for a in (reader(path).pages[page].get("/Annots") or []) if a.get_object().get("/Subtype") == "/Square"]
def back(o, p): must(o["changed"] and len(square(p)) == 1, f"{len(square(p))} squares, changed: {o['changed']}")

case("crash and open", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["read"], ["click", "Open"], ["rest"], ["see"]],
     lambda o, p: (back(o, p), must("sample.pdf" in o["read"][0] and see(o)["path"] == S0 and see(o)["tabs"] == ["Start", "sample.pdf*!"], (o["read"], see(o)["tabs"], see(o)["path"]))), last=True)
case("crash in the middle of work", [["press", "mark-square"]] + [["drag", k, [100, 500], [220, 560]] for k in (0, 1, 2)] + [["sleep"], ["pause", 2500], ["drag", 5, [100, 500], [220, 560]]] + CRASH + [["dialog", FOUND], ["click", "Open"], ["rest"]],
     lambda o, p: must(o["changed"] and [len(square(p, k)) for k in (0, 1, 2)] == [1, 1, 1], [len(square(p, k)) for k in range(6)]), prefs={"keep-every": 0.03}, last=True)
case("crash twice", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["click", "Open"], ["rest"]] + CRASH + [["dialog", FOUND], ["click", "Open"], ["rest"]], back, last=True)
case("crash and later", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["click", "Later"], ["rest"], ["see"]] + CRASH + [["dialog", FOUND], ["click", "Open"], ["rest"]], lambda o, p: (back(o, p), must(see(o)["tabs"] == ["Start", "sample.pdf*"], see(o)["tabs"])), last=True)
V("crash and delete", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["click", "Delete…"], ["dialog", "Delete 1 unsaved document"], ["click", "Delete"], ["rest"]] + CRASH + [["see"]], lambda o: must(see(o)["dialog"] == "" and see(o)["tabs"] == ["Start", "sample.pdf*"], (see(o)["dialog"], see(o)["tabs"])), last=True)
V("crash and delete after all not", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["click", "Delete…"], ["dialog", "Delete 1"], ["click", "Cancel"], ["dialog", FOUND], ["read"], ["click", "Later"]], lambda o: must("sample.pdf" in o["read"][0]), last=True)
NOTHING = [["restart", "crash"], ["rest"], ["see"]]
def nothing(o, p=None): must(see(o)["dialog"] == "" and not see(o).get("dirty"), (see(o)["dialog"], see(o)["tabs"]))
case("crash after saving", SQUARE + KEPT + [["press", "save-as"], ["type", str(folder("saved") / "a.pdf")], ["rest"]] + NOTHING, lambda o, p: (nothing(o), must(see(o)["name"] == "a.pdf" and len(square(p)) == 1, see(o)["name"])), last=True)
V("crash after not saving", SQUARE + KEPT + [["close"], ["dialog", "Save the changes"], ["click", "Don’t Save"], ["rest"]] + NOTHING, lambda o: (nothing(o), must(see(o)["tabs"] == ["Start*"], see(o)["tabs"])), last=True)
V("crash after undoing", SQUARE + KEPT + [["key", "z", ["Mod"]]] + NOTHING, nothing, last=True)
V("crash with keeping switched off", SQUARE + KEPT + NOTHING, nothing, prefs={"keep-every": 0}, last=True)
case("crash with a password", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["click", "Open"], ["passw", "wrong"], ["passw", "reader"], ["rest"], ["see"]], lambda o, p: must(o["changed"] and see(o)["tabs"][1] == "locked-aes256.pdf*!#", see(o)["tabs"]), file="locked-aes256.pdf", password="reader", last=True)
case("crash with a password not known", SQUARE + KEPT + CRASH + [["dialog", FOUND], ["click", "Open"], ["dialog", "Password needed"], ["click", "Cancel"], ["rest"]] + CRASH + [["dialog", FOUND], ["click", "Open"], ["passw", "reader"], ["rest"], ["see"]], lambda o, p: must(o["changed"] and see(o)["dirty"], see(o)["tabs"]), file="locked-aes256.pdf", password="reader", last=True)

# ---- Documents open again where they were left
REPORT = str(SAMPLES / "report.pdf")
AGAIN = [["restart", "window"], ["rest"], ["see"]]
def left(o, a=0, b=-1):
    x, y = see(o, a), see(o, b)
    must(y["marked"] == x["marked"] == [str(y["page"] + 1)], ("marked at the side", x["marked"], y["marked"], y["page"]))
    must(x["tabs"] == y["tabs"] and x["page"] == y["page"] and near(x["zoom"], y["zoom"], .1) and all(near(p, q, 3) for p, q in zip(x["box"], y["box"])), [(s["tabs"], s["page"], s["zoom"], s["box"]) for s in (x, y)])
V("open again at a page", [["goto", 5], ["pause", 400], ["see"]] + AGAIN, lambda o: (left(o), must(see(o)["page"] == 5, see(o)["page"])), last=True)
V("open again zoomed", [["press", "zoom-100"], ["view", 3], ["goto", 3], ["wheel", 150], ["pause", 400], ["see"]] + AGAIN, lambda o: (left(o), must(see(o)["zoom"] > 200)), last=True)
V("open again turned", [["press", "view-right"], ["goto", 2], ["pause", 400], ["see"]] + AGAIN, left, last=True)
V("open again as a book", [["press", "cover"], ["press", "one-page"], ["press", "fit-page"], ["goto", 3], ["pause", 400], ["see"]] + AGAIN, lambda o: (left(o), must(see(o)["shown"] == [3, 4], see(o)["shown"])), last=True)
V("open again several", [["goto", 4], ["pause", 400], ["open", REPORT], ["pause", 400], ["hitit", "sample.pdf"], ["see"]] + AGAIN, left, last=True)
V("open again after the app was ended", [["goto", 4], ["pause", 400], ["open", REPORT], ["pause", 400], ["see"], ["key", "q", ["Mod"]], ["pause", 400]] + AGAIN, lambda o: must(see(o)["tabs"] == see(o, 0)["tabs"], (see(o, 0)["tabs"], see(o)["tabs"])), last=True)
V("open again not when switched off", [["goto", 4], ["pause", 400]] + AGAIN, lambda o: must(see(o)["tabs"] == ["Start*"], see(o)["tabs"]), prefs={"reopen": False}, last=True)
V("open again what is protected", [["pause", 400]] + AGAIN, lambda o: must(see(o)["tabs"] == ["Start*"] and "locked-rc4.pdf" in see(o)["toast"], (see(o)["tabs"], see(o)["toast"])), file="locked-rc4.pdf", password="reader", last=True)
V("a document opens where it was left", [["goto", 5], ["pause", 400], ["close"], ["rest"], ["open", S0], ["see"]], lambda o: must(see(o)["page"] == 5, see(o)["page"]), last=True)
V("a document opens at the start when switched off", [["goto", 5], ["pause", 400], ["close"], ["rest"], ["open", S0], ["see"]], lambda o: must(see(o)["page"] == 0, see(o)["page"]), prefs={"remember-places": False}, last=True)


# ---- What a browser does by itself has no place in an app: its menu, and loading the page anew, which would lose the work
V("no menu of the browser", [["byitself", s_] for s_ in ("#stage .page", "#ribbon", "#side", "#tabs", "#status")], lambda o: must(o["byitself"] == [False] * 5, o["byitself"]))
V("the menu for writing stays", [["byitself", "#seek input"]], lambda o: must(o["byitself"] == [True], o["byitself"]))
V("the window is never loaded anew", [["byitself", "", *k_] for k_ in (("r", ["Control"]), ("R", ["Control", "Shift"]), ("r", ["Meta"]), ("F5", ["Control"]))], lambda o: must(o["byitself"] == [False] * 4, o["byitself"]))
# WebKit closes a menu that is opened by pressing the right button as soon as the button is let go.
V("a menu opens when the right button is let go", [["press", "edit-all"], ["rest"], ["rightheld", "#stage .page"]], lambda o: must(o["rightheld"] == [[False, True]], o["rightheld"]))
# WebKit, which only a Mac has, empties the clipboard when nothing is chosen and nobody says that there is nothing to copy.
V("copying nothing keeps the clipboard", [["copykept"], ["hitit", "#seek input"], ["copykept", "#seek input"], ["write", "abc"], ["key", "a", ["Mod"]], ["copykept", "#seek input"]], lambda o: must(o["copykept"] == [sys.platform == "darwin"] * 2 + [False], o["copykept"]))

# ---- Settings, and keys of one's own
def text(o, k=-1): return o["texts"][k]
def page(name): return [["press", "settings"], ["dialog", "Settings"], ["hitit", f".settings-nav >> {name}"]]
CLOSE = [["click", "Close"]]
PAGES = ["General", "Look", "Editing", "Comments", "Forms", "Reading", "Privacy", "Keyboard"]
V("settings pages", [["press", "settings"], ["dialog", "Settings"], ["texts", ".settings-nav button"]] + [s for n in PAGES for s in (["hitit", f".settings-nav >> {n}"], ["read"])] + CLOSE, lambda o: must(text(o) == PAGES and all(len(set(r.split("\n"))) > 10 for r in o["read"]) and len(set(o["read"])) == 8, (text(o), [len(r) for r in o["read"]])))
V("settings by the button", [["hitit", "#ends >> Settings"], ["dialog", "Settings"]] + CLOSE, lambda o: None)
V("settings by the key", [["key", ",", ["Mod"]], ["dialog", "Settings"]] + CLOSE, lambda o: None)
V("settings look", page("Look") + [["field", "Light or dark", "Dark"], ["field", "Pages side by side", "Two pages"], ["field", "Paper colour", "Cream"], ["field", "Ruler", True]] + CLOSE + [["see"]], lambda o: must(see(o)["scheme"] == "dark" and see(o)["paper"] == "cream" and see(o)["rulers"] == 2 and see(o)["shown"][:2] == [0, 1] and near(see(o)["zoom"], see(o)["zoom"], 1), (see(o)["scheme"], see(o)["paper"], see(o)["rulers"], see(o)["shown"])))
V("settings back to normal", page("Look") + [["field", "Light or dark", "Dark"], ["field", "Paper colour", "Cream"], ["click", "Back to Normal"], ["see"]] + CLOSE + [["see"]], lambda o: must(see(o)["paper"] in ("", None) and see(o)["scheme"] in ("", "light dark"), (see(o)["scheme"], see(o)["paper"])))
V("settings zoom of new documents", page("Look") + [["field", "Zoom of a document that is new here", "Actual size"]] + CLOSE + [["open", REPORT], ["see"]], lambda o: must(near(see(o)["zoom"], 100, .1), see(o)["zoom"]), last=True)
case("settings text style", page("Editing") + [["field", "Size", 30]] + CLOSE + [["press", "text"], ["tap", 0, [100, 500]], ["write", "Large"], ["key", "Enter", ["Mod"]]], lambda o, p: must(any("30" in l and "Large" in l for l in [f"{m[1]} {m[2]}" for m in re.finditer(r'size="(\d+)"[\s\S]*?(Large)', run("pdftohtml", "-xml", "-stdout", p))]) or "Large" in texts(p)[0], texts(p)[0]))
case("settings name", page("Comments") + [["field", "Your name", "Ada Test"]] + CLOSE + SQUARE, lambda o, p: must(str(square(p)[0].get_object()["/T"]) == "Ada Test", square(p)[0].get_object().get("/T")))
case("settings line width", page("Comments") + [["field", "Width of lines", 7]] + CLOSE + SQUARE, lambda o, p: must(float(square(p)[0].get_object()["/Border"][2]) == 7, square(p)[0].get_object()))
case("settings tool after use", page("Comments") + [["field", "Keep a comment tool in the hand after it was used", False]] + CLOSE + [["press", "mark-square"], ["drag", 0, [100, 500], [220, 560]], ["see"]], lambda o, p: must(see(o)["tool"] == "select" and len(square(p)) == 1, see(o)["tool"]))
V("settings recent files", page("General") + [["field", "Files on the start page", "None"]] + CLOSE + [["hitit", "Start"], ["see"], ["texts", "#welcome button, .welcome button"], ["hitit", "sample.pdf"]], lambda o: must(not any("sample.pdf" in t for t in text(o)), text(o)))
V("settings form message", page("Forms") + [["field", "Say when a PDF has a form", False]] + CLOSE + [["open", str(SAMPLES / "form.pdf")], ["see"]], lambda o: must("has a form" not in see(o)["toast"], see(o)["toast"]), last=True)
V("settings effect", page("Reading") + [["field", "How pages change", "Wipe"]] + CLOSE + [["present"], ["key", "ArrowRight"], ["effect"], ["key", "Escape"]], lambda o: must(o["effect"] == ["wipe"], o["effect"]))
V("settings forget files", page("Privacy") + [["click", "Forget"], ["see"]] + CLOSE + [["stored"]], lambda o: must("Forgotten" in see(o)["toast"] and json.loads(json.loads(o["stored"]).get("recent") or "[]" if json.loads(o["stored"]).get("recent") not in (None, "undefined") else "[]") == [], see(o)["toast"]))

case("settings colour of marks", page("Comments") + [["field", "Highlight", "#00c8ff"]] + CLOSE + [["press", "mark-highlight"], ["dragtext", 0, "Plain", "words"], ["press", "select"]], lambda o, p: must([round(float(v) * 255) for v in next(a for a in reader(p).pages[0]["/Annots"] if a.get_object()["/Subtype"] == "/Highlight").get_object()["/C"]] == [0, 200, 255], [a.get_object() for a in reader(p).pages[0]["/Annots"]]))
case("settings colour and font of text", page("Editing") + [["field", "Font", "Courier New"], ["field", "Colour", "#c81e1e"]] + CLOSE + [["press", "text"], ["tap", 0, [100, 500]], ["write", "Red words"], ["key", "Enter", ["Mod"]]], lambda o, p: must("Courier" in run("pdffonts", p) and any(q[0] > 150 and q[1] < 90 for q in shots(p, 72)[0].crop((95, 480, 200, 520)).getdata()), run("pdffonts", p)))
case("settings stamps", page("Comments") + [["field", "Your name", "Kim Reader"], ["field", "Put today’s date on stamps", False], ["field", "Put your name on stamps", True]] + CLOSE + [["press", "stamps"], ["hitit", ".stamp-pick[title='APPROVED']"], ["tap", 1, [250, 300]]], lambda o, p: must("Kim Reader" in (t := str(next(a for a in reader(p).pages[1]["/Annots"] if a.get_object()["/Subtype"] == "/Stamp").get_object()["/Contents"])) and not re.search(r"\d{4}", t), t))
V("settings grid and guides", page("Look") + [["field", "Grid", True], ["field", "Ruler", True], ["hitit", ".settings-nav >> Editing"], ["field", "Snap to the grid", True], ["field", "Show guides and snap to them", True]] + CLOSE + [["lead", "across", 0, [300, 200]], ["leads"]] + page("Editing") + [["field", "Show guides and snap to them", False]] + CLOSE + [["leads"], ["see"]], lambda o: must(len(o["leads"][0]) == 1 and near(o["leads"][0][0][2] / 36, round(o["leads"][0][0][2] / 36), .02) and o["leads"][1] == [] and "gridded" in see(o)["body"], (o["leads"], see(o)["body"])), prefs={"grid-step": 36})
V("settings tint of fields", page("Forms") + [["field", "Tint the fields that can be filled in", True]] + CLOSE + [["see"]], lambda o: must("form-tint" in see(o)["body"], see(o)["body"]), file=str(SAMPLES / "form.pdf"))
V("settings speeds", page("Reading") + [["field", "Speed of the voice", 1.5], ["field", "Speed of scrolling", 400]] + CLOSE + [["press", "autoscroll"], ["pause", 900], ["press", "autoscroll"], ["see"], ["stored"]], lambda o: must(see(o)["scroll"][1] > 200 and json.loads(o["stored"])["speech-rate"] == "1.5", (see(o)["scroll"], o["stored"][:300])))
V("settings time stamp server", page("Privacy") + [["field", "Address of the time stamp server", "stamps.example"], ["read"], ["field", "Address of the time stamp server", "https://stamps.example"], ["stored"]] + CLOSE, lambda o: must("has to start with https" in o["read"][0] and "https://stamps.example" in o["stored"], o["read"][0][-120:]))
V("settings lead to the digital IDs", page("Privacy") + [["click", "Show…"], ["dialog", "Digital IDs"], ["click", "Done"]], lambda o: None)
V("settings forget everything", page("Look") + [["field", "Paper colour", "Cream"], ["hitit", ".settings-nav >> Privacy"], ["click", "Forget everything…"], ["dialog", "Forget all"], ["click", "Cancel"], ["rest"], ["click", "Forget everything…"], ["dialog", "Forget all"], ["click", "Forget Everything"], ["rest"], ["stored"]] + CLOSE + [["see"]], lambda o: must("cream" not in o["stored"] and see(o)["paper"] in ("", None), (o["stored"], see(o)["paper"])))
V("keys to change the tab", [["open", str(SAMPLES / "report.pdf")], ["key", "Tab", ["Control"]], ["see"], ["key", "Tab", ["Control", "Shift"]], ["see"]], lambda o: must([see(o, 0)["name"], see(o)["name"]] == ["sample.pdf", "report.pdf"], [s["name"] for s in o["see"]]), last=True)
V("keys changed", page("Keyboard") + [["field", "Search commands or keys", "Highlight"], ["keysfor", "Highlight", "j", ["Mod", "Shift"]], ["read"]] + CLOSE + [["key", "j", ["Mod", "Shift"]], ["see"]], lambda o: must(see(o)["tool"] == "comment" or "highlight" in see(o)["tool"], see(o)["tool"]))
V("keys used twice", page("Keyboard") + [["field", "Search commands or keys", "Highlight"], ["keysfor", "Highlight", "f", ["Mod"]], ["read"], ["click", "Use it for “Highlight” instead"], ["field", "Search commands or keys", "Find"], ["texts", ".key-row"]] + CLOSE + [["key", "f", ["Mod"]], ["see"]], lambda o: must("is used by “Find”" in o["read"][0] and any(t.startswith("Find ") and "None" in t for t in text(o)) and see(o)["tool"] != "select", (o["read"][0][-120:], text(o)[:6], see(o)["tool"])))
V("keys that cannot be used", page("Keyboard") + [["field", "Search commands or keys", "Highlight"], ["keysfor", "Highlight", "c", ["Mod"]], ["read"], ["key", "h"], ["read"], ["key", "Escape"], ["texts", ".key-row"]] + CLOSE, lambda o: must("is always “Copy”" in o["read"][0] and "as well" in o["read"][1] and "None" in text(o)[0], (o["read"][0][-90:], o["read"][1][-90:], text(o)[:2])))
V("keys taken away and back", page("Keyboard") + [["field", "Search commands or keys", "Next match"], ["hitit", "No keys for Next match"], ["texts", ".key-row"], ["hitit", "Usual keys for Next match"], ["texts", ".key-row"], ["field", "Search commands or keys", "Highlight"], ["keysfor", "Highlight", "j", ["Mod", "Shift"]], ["click", "Back to Normal"], ["texts", ".key-row"], ["stored"]] + CLOSE, lambda o: must("None" in text(o, 0)[0] and "None" not in text(o, 1)[0] and "J" not in text(o)[0].replace("Highlight", ""), o["texts"]))
V("keys are listed", [["press", "shortcuts"], ["read"], ["click", "Change…"], ["dialog", "Settings"], ["read"]] + CLOSE, lambda o: must("Find" in o["read"][0] and "Search commands" not in o["read"][0] and "Keyboard" in o["read"][1]))

# ---- Layers
def layered(path):
    """Three squares: red shows, blue is hidden, green is locked. Red and blue stand under a heading."""
    w = pypdf.PdfWriter(); D_ = DictionaryObject; A = ArrayObject
    og = [w._add_object(D_({N("/Type"): N("/OCG"), N("/Name"): TextStringObject(n)})) for n in ("Red", "Blue", "Green")]
    p = w.add_blank_page(300, 300)
    s = DecodedStreamObject(); s.set_data(b"/OC /L0 BDC 1 0 0 rg 20 220 60 60 re f EMC /OC /L1 BDC 0 0 1 rg 120 220 60 60 re f EMC /OC /L2 BDC 0 1 0 rg 220 220 60 60 re f EMC 0 g 20 20 30 30 re f")
    p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = D_({N("/Properties"): D_({N(f"/L{k}"): g for k, g in enumerate(og)})})
    w._root_object[N("/OCProperties")] = D_({N("/OCGs"): A(og), N("/D"): D_({N("/Order"): A([A([TextStringObject("Colours"), og[0], og[1]]), og[2]]), N("/OFF"): A([og[1]]), N("/Locked"): A([og[2]])})})
    w.write(path)
if NEW_RUN: layered(OUT / "layers.pdf")
RED, BLUE, GREEN, WHITE = [255, 0, 0], [0, 0, 255], [0, 255, 0], [255, 255, 255]
LOOK = [["pixel", 0, [50, 50]], ["pixel", 0, [150, 50]], ["pixel", 0, [250, 50]]]
def drawn(o, k=0): return o["pixel"][3 * k:3 * k + 3]
def inks(p):
    im = shots(p, 72)[0]; return [list(im.getpixel((x, 50))) for x in (50, 150, 250)]
LAYERS = [["press", "layers"], ["rest"]]
def L(name, steps, check, **more): case(name, LAYERS + steps, check, file="layers.pdf", **more)
def looks(name, steps, check): V(name, LAYERS + steps, check, file="layers.pdf")
looks("layers are listed", [["texts", ".leaf.layer .name"], ["see"]] + LOOK, lambda o: must(text(o) == ["Colours", "Red", "Blue", "Green"] and drawn(o) == [RED, WHITE, GREEN], (text(o), drawn(o))))
looks("layers shown and hidden", [["hitit", "Show Blue"], ["hitit", "Hide Red"]] + LOOK + [["hitit", "More for all layers"], ["menuitem", "Show them as when"]] + LOOK, lambda o: must(drawn(o) == [WHITE, BLUE, GREEN] and drawn(o, 1) == [RED, WHITE, GREEN], (drawn(o), drawn(o, 1))))
looks("layers of a heading", [["hitit", "Hide Colours"]] + LOOK + [["hitit", "Show Colours"]] + LOOK + [["texts", ".leaf.layer button[disabled]"]], lambda o: must(drawn(o) == [WHITE, WHITE, GREEN] and drawn(o, 1) == [RED, BLUE, GREEN] and len(text(o)) == 1, (drawn(o), drawn(o, 1), text(o))))
L("layers kept as shown", [["hitit", "Show Blue"], ["hitit", "Hide Red"], ["hitit", "More for all layers"], ["menuitem", "Open the file as it is shown now"]], lambda o, p: must(inks(p) == [WHITE, BLUE, GREEN], inks(p)), changes=2)
L("layer added and renamed", [["hitit", "Add a layer"], ["dialog", "Add a layer"], ["setone", "Fresh ö"], ["ok"], ["rest"], ["dots", "Fresh ö"], ["menuitem", "Rename"], ["dialog", "Rename"], ["setone", "Newer"], ["ok"], ["rest"], ["texts", ".leaf.layer .name"]], lambda o, p: must("Newer" in text(o) and "Newer" in [str(g.get_object()["/Name"]) for g in reader(p).trailer["/Root"]["/OCProperties"]["/OCGs"]], text(o)), changes=2)
L("layer states", [["dots", "Blue"], ["menuitem", "Printing"], ["dialog", "Layer"], ["field", "Shows when the file is opened", True], ["field", "Is printed", "no"], ["click", "Save"], ["rest"], ["dots", "Green"], ["menuitem", "Unlock"], ["see"]], lambda o, p: must(inks(p)[1] == BLUE and "not printed" in see(o)["side"] and not reader(p).trailer["/Root"]["/OCProperties"]["/D"].get("/Locked"), (inks(p), see(o)["side"])), changes=2)
L("layer deleted with its things", [["dots", "Red"], ["menuitem", "Delete"], ["dialog", "Delete the layer"], ["click", "Delete with What Is on It"], ["rest"], ["texts", ".leaf.layer .name"]], lambda o, p: must(inks(p) == [WHITE, WHITE, GREEN] and text(o) == ["Colours", "Blue", "Green"], (inks(p), text(o))))
L("layer deleted and its things kept", [["dots", "Blue"], ["menuitem", "Delete"], ["dialog", "Delete the layer"], ["click", "Keep What Is on It"], ["rest"]], lambda o, p: must(inks(p) == [RED, BLUE, GREEN], inks(p)))
L("layers merged", [["hitit", "More for all layers"], ["menuitem", "Merge"], ["dialog", "Merge"], ["field", "Red", True], ["field", "Blue", True], ["click", "Merge"], ["rest"], ["texts", ".leaf.layer .name"]], lambda o, p: must(text(o) == ["Colours", "Red", "Green"] and inks(p) == [RED, BLUE, GREEN], (text(o), inks(p))))
L("layers flattened", [["hitit", "More for all layers"], ["menuitem", "Flatten"], ["dialog", "Flatten"], ["click", "Flatten"], ["rest"], ["see"]], lambda o, p: must(inks(p) == [RED, WHITE, GREEN] and "/OCProperties" not in reader(p).trailer["/Root"] and "no layers" in see(o)["side"], (inks(p), see(o)["side"])))
L("objects put on a layer", [["menu", "edit-objects", "All"], ["rest"], ["tap", 0, [35, 265]], ["dots", "Blue"], ["menuitem", "Put the chosen objects on it"], ["rest"]] + [["pixel", 0, [35, 265]]], lambda o, p: must(o["pixel"][-1] == WHITE and list(shots(p, 72)[0].getpixel((35, 265))) == WHITE, o["pixel"]))

# ---- Back and forward
BACK, FORTH = (["[", ["Mod"]], ["]", ["Mod"]]) if sys.platform == "darwin" else (["ArrowLeft", ["Alt"]], ["ArrowRight", ["Alt"]])
at = lambda o: [s["page"] for s in o["see"]]
V("back and forward by the buttons", [["hitit", "Last page"], ["see"], ["hitit", "#status >> Back to the place before"], ["see"], ["hitit", "#status >> Forward again"], ["see"]], lambda o: must(at(o) == [7, 0, 7], at(o)))
V("back to the very place", [["press", "zoom-100"], ["wheel", 300], ["see"], ["hitit", ".page-number"], ["write", "6"], ["key", "Enter"], ["see"], ["press", "view-back"], ["see"], ["press", "view-forward"], ["see"]], lambda o: must(at(o)[1] == 5 and at(o)[3] == 5 and all(near(a, b, 2) for a, b in zip(see(o, 0)["scroll"], see(o, 2)["scroll"])), [s["scroll"] for s in o["see"]]))
V("back after a bookmark and a search", [["hitit", "#strip >> Bookmarks"], ["hitit", "#side .leaf .name", 3], ["see"], ["press", "find"], ["field", "Find in document", "Sheet 3"], ["key", "Enter"], ["pause", 400], ["see"], ["press", "view-back"], ["see"], ["press", "view-back"], ["see"]], lambda o: must(at(o)[0] == 6 and at(o)[1] == 2 and at(o)[-1] == 0, at(o)))
V("back by the keys", [["hitit", "Last page"], ["key", *BACK], ["see"], ["key", *FORTH], ["see"]], lambda o: must(at(o) == [0, 7], at(o)))
V("back with the zoom", [["press", "zoom-100"], ["press", "marquee"], ["drag", 0, [200, 330], [400, 460]], ["see"], ["press", "view-back"], ["see"]], lambda o: must(see(o, 0)["zoom"] > 200 and near(see(o)["zoom"], 100, .5), [s["zoom"] for s in o["see"]]))
V("nothing to go back to", [["texts", "#status button[disabled]"], ["spot", "#status [aria-label='Back to the place before'][disabled]"]], lambda o: must(o["spot"][0], "the button can be pressed"))

# ---- Guides and the grid
def box(p, i=0): x0, y0, x1, y1 = [float(v) for v in square(p, i)[0].get_object()["/Rect"]]; h = float(reader(p).pages[i].mediabox.top); return [x0, h - y1, x1, h - y0]
RULED = [["press", "ruler"], ["rest"]]
V("guides out of the rulers", RULED + [["lead", "across", 0, [300, 200]], ["lead", "down", 0, [150, 300]], ["leads"]], lambda o: must(sorted(l[1] for l in o["leads"][0]) == ["x", "y"] and all(near(l[2], {"x": 150, "y": 200}[l[1]], 1.5) for l in o["leads"][0]), o["leads"]))
case("drawing snaps to guides", RULED + [["lead", "across", 0, [300, 200]], ["lead", "down", 0, [150, 300]], ["leads"], ["press", "mark-square"], ["drag", 0, [153, 203], [260, 300]], ["press", "select"]], lambda o, p: must(near(box(p)[0], {l[1]: l[2] for l in o["leads"][0]}["x"], 1.6) and near(box(p)[1], {l[1]: l[2] for l in o["leads"][0]}["y"], 1.6), (box(p), o["leads"])))
case("drawing without snapping while Alt is held", RULED + [["lead", "across", 0, [300, 200]], ["leads"], ["press", "mark-square"], ["drag", 0, [153, 204], [260, 300], ["Alt"]], ["press", "select"]], lambda o, p: must(box(p)[1] > 202.2, (box(p), o["leads"])))
V("a guide moved and thrown away", RULED + [["lead", "across", 0, [300, 200]], ["shift", ".lead.y", [0, 60]], ["leads"], ["hitit", ".lead.y"], ["key", "Delete"], ["leads"]], lambda o: must(near(o["leads"][0][0][2], 260, 2) and o["leads"][1] == [], o["leads"]))
V("guides hidden and shown again", RULED + [["lead", "across", 0, [300, 200]], ["leads"], ["press", "guides"], ["leads"], ["press", "guides"], ["leads"]], lambda o: must(len(o["leads"][0]) == 1 and o["leads"][1] == [] and o["leads"][2] == o["leads"][0], o["leads"]))
V("guides stay with the file", RULED + [["lead", "across", 0, [300, 200]], ["pause", 300], ["close"], ["rest"], ["open", S0], ["leads"], ["press", "guides-clear"], ["leads"]], lambda o: must(len(o["leads"][0]) == 1 and o["leads"][1] == [], o["leads"]), last=True)
case("moving snaps to a guide", RULED + [["press", "mark-square"], ["drag", 0, [100, 500], [220, 560]], ["press", "select"], ["lead", "down", 0, [300, 300]], ["leads"], ["tap", 0, [100, 515]], ["drag", 0, [100, 515], [297, 515]]], lambda o, p: must(near(box(p)[0], o["leads"][0][0][2], 2), (box(p), o["leads"])), changes=2)
case("drawing snaps to the grid", [["press", "snap-grid"], ["press", "mark-square"], ["drag", 0, [101, 301], [219, 399]], ["press", "select"]], lambda o, p: must(all(near(v / 36, round(v / 36), .06) for v in [box(p)[0] + 1, box(p)[1] + 1, box(p)[2] - 1, box(p)[3] - 1]), box(p)), prefs={"grid-step": 36})
case("objects snap to a guide", RULED + [["menu", "edit-objects", "All"], ["rest"], ["lead", "down", 0, [150, 300]], ["leads"], ["drag", 0, [230, 400], [183, 400]]], lambda o, p: must(near(next(i for i in range(612) if shots(p, 72)[0].getpixel((i, 440))[0] < 230), o["leads"][0][0][2], 1.6), (o["leads"], next(i for i in range(612) if shots(p, 72)[0].getpixel((i, 440))[0] < 230))))

# ---- Panels
def names(p): return sorted(run("pdfinfo", "-dests", p).split('"')[1::2])
PLACES = [["press", "panel-places"], ["rest"]]
NEW = [["goto", 3], ["hitit", "Give this place a name"], ["dialog", "Name this place"], ["setone", "Fourth"], ["ok"], ["rest"]]
case("a named place added", PLACES + NEW + [["texts", "#side .leaf .name"]], lambda o, p: must(text(o) == ["Fourth"] and names(p) == ["Fourth"], (text(o), names(p))))
case("a named place renamed and visited", PLACES + NEW + [["dots", "Fourth"], ["menuitem", "Rename"], ["dialog", "Rename"], ["setone", "Other"], ["ok"], ["rest"], ["goto", 0], ["hitit", "[role=option][title=Other]"], ["see"]], lambda o, p: must(see(o)["page"] == 3 and names(p) == ["Other"], (see(o)["page"], names(p))), changes=2)
case("a named place aimed anew and deleted", PLACES + NEW + [["goto", 5], ["dots", "Fourth"], ["menuitem", "Point to"], ["rest"], ["goto", 0], ["hitit", "[role=option][title=Fourth]"], ["see"], ["dots", "Fourth"], ["menuitem", "Delete"], ["texts", "#side .leaf .name"]], lambda o, p: must(see(o)["page"] == 5 and text(o) == [] and names(p) == [], (see(o)["page"], text(o), names(p))), changes=3)
V("signatures panel without a signature", [["press", "panel-signatures"], ["see"]], lambda o: must("no signatures" in see(o)["side"], see(o)["side"]))
V("security panel", [["press", "panel-security"], ["see"]], lambda o: must("Not protected" in see(o)["side"] and "Not signed" in see(o)["side"], see(o)["side"]))
V("security panel of a protected file", [["press", "panel-security"], ["see"]], lambda o: must("Protected" in see(o)["side"] and "A password is needed" in see(o)["side"] and "AES" in see(o)["side"], see(o)["side"]), file="locked-aes256.pdf", password="reader")
V("security panel of a restricted file", [["press", "panel-security"], ["see"]], lambda o: must("You are a reader" in see(o)["side"] and "You may not" in see(o)["side"], see(o)["side"]), file="restricted.pdf")

def tagged(path):
    w = pypdf.PdfWriter(); D_ = DictionaryObject; A = ArrayObject
    font = D_({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica")})
    p = w.add_blank_page(612, 792); s = DecodedStreamObject()
    s.set_data("".join(f"/{t} <</MCID {k}>> BDC BT /F1 16 Tf 72 {y} Td ({x}) Tj ET EMC " for k, (t, y, x) in enumerate([("H1", 700, "A heading"), ("P", 640, "First words"), ("P", 580, "Second words")])).encode())
    p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = D_({N("/Font"): D_({N("/F1"): font})}); p[N("/StructParents")] = NumberObject(0)
    root = D_({N("/Type"): N("/StructTreeRoot")}); r = w._add_object(root)
    doc = D_({N("/Type"): N("/StructElem"), N("/S"): N("/Document"), N("/P"): r}); d = w._add_object(doc)
    kids = [w._add_object(D_({N("/Type"): N("/StructElem"), N("/S"): N(f"/{t}"), N("/P"): d, N("/Pg"): p.indirect_reference, N("/K"): NumberObject(k)})) for k, t in enumerate(["H1", "P", "P"])]
    doc[N("/K")] = A(kids); root[N("/K")] = d; root[N("/ParentTree")] = w._add_object(D_({N("/Nums"): A([NumberObject(0), A(kids)])}))
    w._root_object[N("/StructTreeRoot")] = r; w._root_object[N("/MarkInfo")] = D_({N("/Marked"): pypdf.generic.BooleanObject(True)})
    w.write(path)
if NEW_RUN: tagged(OUT / "tagged.pdf")
TAGS = [["press", "panel-tags"], ["pause", 300]]
def spoken(p): return " ".join(run("pdfinfo", "-struct-text", p).split())
V("tags are listed and shown on the page", TAGS + [["texts", ".leaf.tag"], ["hitit", ".leaf.tag", 2], ["spot", ".tag-spot"]], lambda o: must([t.replace(" ", "") for t in text(o)] == ["Document", "Heading1Aheading", "ParagraphFirstwords", "ParagraphSecondwords"] and o["spot"][0] and near(o["spot"][0]["box"][0], 70, 3) and 135 < o["spot"][0]["box"][1] < 150, (text(o), o["spot"])), file="tagged.pdf")
case("a tag changed", TAGS + [["dots", "Paragraph"], ["menuitem", "Kind"], ["dialog", "Tag"], ["set", {"kind": "H2", "alt": "Read this"}], ["ok"], ["rest"], ["texts", ".leaf.tag .sort"]], lambda o, p: must(text(o) == ["Document", "Heading 1", "Heading 2", "Paragraph"] and "H2" in spoken(p), (text(o), spoken(p))), file="tagged.pdf")
def order(o, p): t = spoken(p); must(t.index("Second words") < t.index("First words"), t)
case("a tag moved by the menu", TAGS + [["dots", "Paragraph"], ["menuitem", "Read it later"], ["rest"]], order, file="tagged.pdf")
case("a tag pulled with the mouse", TAGS + [["onto", ".leaf.tag:nth-child(4)", ".leaf.tag:nth-child(3)", 0.1]], order, file="tagged.pdf")
V("no tags", TAGS + [["see"]], lambda o: must("has no tags" in see(o)["side"], see(o)["side"]))

# ---- The frame in the page column, and fitting to what is on the page
def framed(o, k=-1): return o["frame"][k]
V("the frame shows the visible part", [["sidepages"], ["press", "zoom-100"], ["view", 3], ["goto", 2], ["see"], ["frame"]], lambda o: must(framed(o)[0][0] == 2 and all(near(a, b, 6) for a, b in zip(framed(o)[0][3:4], [see(o)["room"][0] / (see(o)["zoom"] / 75)])) and near(framed(o)[0][1], -(see(o)["box"][0] - 0) / (see(o)["zoom"] / 75), 120), (framed(o), see(o)["room"], see(o)["zoom"], see(o)["box"])))
V("the frame can be pulled", [["sidepages"], ["view", 3], ["goto", 2], ["see"], ["frame"], ["panepull", ".seen-part", [10, 15]], ["frame"], ["see"]], lambda o: must(framed(o)[0][2] > framed(o, 0)[0][2] + 20 and see(o)["scroll"][1] > see(o, 0)["scroll"][1] + 60, o["frame"]))
V("fit to what is on the page", [["goto", 1], ["press", "fit-visible"], ["see"]], lambda o: must(see(o)["page"] == 1 and near((72 * see(o)["zoom"] / 75 + see(o)["box"][0]), 270, 260) and see(o)["zoom"] > 100 and 328 * see(o)["zoom"] / 75 > see(o)["room"][0] * .8, (see(o)["zoom"], see(o)["box"], see(o)["room"])))

# ---- Full screen by itself, and what the file says about it
V("full screen goes on by itself", page("Reading") + [["field", "Go on by itself after seconds", 1]] + CLOSE + [["present"], ["arrive", 2], ["key", "Escape"], ["pause", 1500], ["see"], ["pause", 1500], ["see"]], lambda o: must(at(o)[0] == at(o)[1] >= 2, at(o)))
V("full screen begins again", [["goto", 7], ["present"], ["arrive", 0], ["key", "Escape"]], lambda o: None, prefs={"advance": 1, "advance-loop": True})
V("full screen stops at the end", [["goto", 6], ["present"], ["arrive", 7], ["pause", 1800], ["see"], ["key", "Escape"]], lambda o: must(at(o) == [7], at(o)), prefs={"advance": 1})
V("full screen has the chosen colour around the page", page("Reading") + [["field", "Colour around the page", "#1e5a96"]] + CLOSE + [["present"], ["stage"], ["key", "Escape"], ["pause", 200], ["stage"]] + page("Reading") + [["click", "Back to Normal"]] + CLOSE + [["present"], ["stage"], ["key", "Escape"]], lambda o: must(o["stage"][0] == "rgb(30, 90, 150)" and o["stage"][1] not in (o["stage"][0], "rgb(0, 0, 0)") and o["stage"][2] == "rgb(0, 0, 0)", o["stage"]))

# ---- Split into four
FOUR = [["menu", "split-view", "Into four"], ["press", "zoom-100"], ["four"]]
def places(o, k=-1): return [q["scroll"] for q in o["four"][k]]
def tied(o, k=-1):
    a, b, c, d = places(o, k); s = {round(q["s"], 4) for q in o["four"][k]}
    must(near(a[1], b[1], 1) and near(c[1], d[1], 1) and near(a[0], c[0], 1) and near(b[0], d[0], 1) and len(s) == 1, (places(o, k), s))
def grid_of(o, k=-1):
    a, b, c, d = [q["box"] for q in o["four"][k]]; must(a[0] + a[2] <= b[0] and a[1] + a[3] <= c[1] and near(b[0], d[0], 1) and near(c[1], d[1], 1) and all(q["ink"] for q in o["four"][k]), o["four"][k])
V("split into four", FOUR + [["scrollto", ".at-11 .view", 150, 900], ["four"], ["scrollto", "#views > .view", 60, 300], ["four"]], lambda o: ([(tied(o, k), grid_of(o, k)) for k in range(3)], must([q["name"] for q in o["four"][0]][1:] == ["Top right", "Bottom left", "Bottom right"]), must(places(o, 1) == [(m := places(o, 0)[0]), [150, m[1]], [m[0], 900], [150, 900]] and m != [150, 900], places(o, 1)), must(places(o)[0] == [60, 300] and places(o)[3] == [150, 900], places(o))))
V("split into four zooms together", FOUR + [["key", "=", ["Mod"]], ["four"], ["press", "view-right"], ["four"], ["press", "fit-width"], ["four"]], lambda o: ([tied(o, k) for k in range(4)], must(o["four"][1][3]["s"] > o["four"][0][3]["s"] * 1.2, o["four"][1])))
V("split into four reaches the end", FOUR + [["scrollto", "#views > .view", 0, 1e6], ["scrollto", ".at-10 .view", 0, 1e6], ["four"]], lambda o: (tied(o), must(all(near(q["scroll"][1], q["most"], 1) for q in o["four"][-1]), o["four"][-1])))
V("split into four and its dividers", FOUR + [["panepull", ".divider", [-120, 0]], ["four"], ["panepull", ".divider.lower", [0, 90]], ["four"], ["panepull", ".divider.lower", [0, -90]], ["scrollto", "#views > .view", 0, 0], ["panepull", ".divider", [120, 60]], ["four"], ["panepull", ".divider", [0, -60]]], lambda o: ([grid_of(o, k) for k in range(4)], must(o["four"][3][0]["box"][2:] != o["four"][0][0]["box"][2:] and o["four"][1][1]["box"][2] > o["four"][0][1]["box"][2] + 100 and o["four"][2][2]["box"][3] < o["four"][0][2]["box"][3] - 70, o["four"])))
V("split into four ends", FOUR + [["press", "one-page"], ["four"], ["press", "scrolled"]] + FOUR + [["hitit", "Close the other views"], ["four"]], lambda o: must([len(f) for f in o["four"]] == [4, 1, 4, 1], [len(f) for f in o["four"]]))
V("split into four from one page at a time", [["press", "one-page"]] + FOUR, lambda o: (tied(o), grid_of(o)))
V("split into four follows the document", FOUR + [["open", str(SAMPLES / "report.pdf")], ["four"]], lambda o: (tied(o), grid_of(o)), last=True)
case("split into four shows changes", FOUR + [["press", "mark-square"], ["drag", 0, [100, 300], [220, 360]], ["four"]], lambda o, p: grid_of(o))

# ---- Thin lines
def lines():
    w = pypdf.PdfWriter(); p = w.add_blank_page(400, 300); s = DecodedStreamObject(); s.set_data(b"30 w 0 0 1 RG 50 200 m 350 200 l S 1 0 0 rg 50 50 100 50 re f"); p[N("/Contents")] = w._add_object(s); w.write(OUT / "lines.pdf")
if NEW_RUN: lines()
DRAWN = [["rest"], ["pause", 300], ["pixel", 0, [200, 110]], ["pixel", 0, [100, 225]]]
case("thin lines on and off", DRAWN + [["press", "thin-lines"]] + DRAWN + [["press", "rotate-right"], ["key", "z", ["Mod"]], ["press", "thin-lines"]] + DRAWN + [["press", "thin-lines"], ["press", "text"], ["tap", 0, [60, 30]], ["write", "Hello"], ["key", "Enter", ["Mod"]]], lambda o, p: must([tuple(x[:3]) for x in o["pixel"]] == [(0, 0, 255), (255, 0, 0), (255, 255, 255), (255, 0, 0), (0, 0, 255), (255, 0, 0)] and shots(p, 72)[0].getpixel((200, 110))[2] == 255 and shots(p, 72)[0].getpixel((200, 110))[0] == 0 and "Hello" in texts(p)[0], (o["pixel"], shots(p, 72)[0].getpixel((200, 110)))), file="lines.pdf")
case("thin lines are not in pictures of pages", [["press", "thin-lines"], ["press", "export-png"], ["type", str(MADE / "saved" / "lines.png")], ["rest"], ["press", "rotate-right"]], lambda o, p: must(Image.open(MADE / "saved" / "lines.png").convert("RGB").resize((400, 300)).getpixel((200, 110)) == (0, 0, 255)), file="lines.pdf")
V("thin lines in the settings", page("Look") + [["field", "Thin lines", True]] + CLOSE + DRAWN + page("Look") + [["click", "Back to Normal"]] + CLOSE + DRAWN, lambda o: must([tuple(x[:3]) for x in o["pixel"]][::2] == [(255, 255, 255), (0, 0, 255)], o["pixel"]), file="lines.pdf")

# ---- The quick bar
USUAL = ["Open", "Save off", "Print", "Undo off", "Redo off"]
def bars(o): return o["bar"]
QUICK = [["press", "quick-bar"], ["dialog", "Quick bar"]]
PUT = [["hitit", "#tab-home"], ["hitit", "#ribbon [data-id=hand]", 0, {"button": "right"}], ["menuitem", "Put into the quick bar"]]
case("quick bar at first", [["bar"], ["press", "rotate-right"], ["bar"], ["hitit", "#quick [data-id=undo]"], ["bar"], ["hitit", "#quick [data-id=redo]"]], lambda o, p: must(bars(o) == [USUAL, ["Open", "Save", "Print", "Undo", "Redo off"], ["Open", "Save off", "Print", "Undo off", "Redo"]] and int(reader(p).pages[0].get("/Rotate", 0)) % 360 == 90, (bars(o), reader(p).pages[0].get("/Rotate"))))
V("quick bar by a right click", PUT + [["bar"], ["hitit", "#quick [data-id=hand]"], ["see"], ["hitit", "#quick [data-id=hand]", 0, {"button": "right"}], ["menuitem", "Take out"], ["bar"]], lambda o: must(bars(o) == [[*USUAL, "Hand"], USUAL] and see(o)["tool"] == "hand", (bars(o), see(o)["tool"])))
V("quick bar button with a menu", [["hitit", "#tab-home"], ["hitit", "#ribbon [data-id=zoom]", 0, {"button": "right"}], ["menuitem", "Put into the quick bar"], ["hitit", "#quick [data-id=zoom]"], ["menuitem", "200%"], ["see"]], lambda o: must(near(see(o)["zoom"], 200, .1), see(o)["zoom"]))
V("quick bar changed in its window", QUICK + [["field", "Search tools to add", "magnifier"], ["hitit", "dialog >> Add: Magnifier"], ["bar"], ["hitit", "dialog >> Further to the front: Magnifier"], ["bar"], ["hitit", "dialog >> Take out: Print"], ["bar"]] + CLOSE + [["restart", "window"], ["rest"], ["bar"]] + QUICK + [["hitit", "dialog >> Back to Normal"]] + CLOSE + [["bar"]], lambda o: must(bars(o) == [[*USUAL, "Magnifier"], [*USUAL[:4], "Magnifier", USUAL[4]], ["Open", "Save off", "Undo off", "Magnifier", "Redo off"], ["Open", "Save off", "Undo off", "Magnifier", "Redo off"], USUAL], bars(o)), last=True)
V("quick bar from the settings", page("Look") + [["click", "Change…"], ["dialog", "Quick bar"]] + CLOSE, lambda o: None)
V("quick bar when it is full", QUICK + [["hitit", ".quick-all button", 0]] * 7 + [["read"], ["bar"]] + CLOSE + [["places", "#quick button, #name, #seek"]], lambda o: must(len(bars(o)[0]) == 12 and "The bar is full" in o["read"][0] and apart(o["places"][0]), (bars(o), o["places"])))
def apart(rs): rs = sorted(r for r in rs if r[2] > 0); return len(rs) >= 13 and all(a[0] + a[2] <= b[0] + .5 for a, b in zip(rs, rs[1:]))
V("quick bar after forgetting everything", PUT + page("Privacy") + [["click", "Forget everything…"], ["dialog", "Forget all"], ["click", "Forget Everything"], ["rest"]] + CLOSE + [["bar"]], lambda o: must(bars(o) == [USUAL], bars(o)))

# ---- The start page
def starts(name): return [["hitit", "#tabs .tab", 0], ["hitit", f".welcome >> {name}"], ["type", str(SAMPLES / "report.pdf")], ["rest"], ["pause", 200], ["see"], ["texts", "#ribbon-tabs [aria-selected=true]"]]
for t, tool, tab in (("Edit a PDF…", "edit", "Edit"), ("Organise pages…", "pages", "Organise"), ("Convert a PDF…", "select", "Convert")):
    V(f"start page {t}", starts(t), lambda o, tool=tool, tab=tab: must(see(o)["name"] == "report.pdf" and see(o)["tool"] == tool and text(o) == [tab], (see(o)["name"], see(o)["tool"], text(o))), last=True)
V("start page Sign a PDF…", [*starts("Sign a PDF…")[:4], ["dialog", "New signature"], ["see"], ["click", "Cancel"]], lambda o: must(see(o)["name"] == "report.pdf", see(o)["name"]), last=True)
V("start page Combine PDFs…", [["hitit", "#tabs .tab", 0], ["hitit", ".welcome >> Combine PDFs…"], ["see"], ["shut"]], lambda o: must(see(o)["dialog"], see(o)["dialog"]), last=True)
V("start page and no file chosen", [["hitit", "#tabs .tab", 0], ["hitit", ".welcome >> Edit a PDF…"], ["see"], ["click", "Cancel"], ["rest"], ["see"]], lambda o: must(see(o)["tabs"] == ["Start*", "sample.pdf"] and not see(o)["toast"], (see(o)["tabs"], see(o)["toast"])), last=True)

TURN = [["press", "page-turns"], ["dialog", "Page changes"], ["set", {"effect": "wipe", "time": 0.4, "goes": True, "stay": 1}], ["ok"], ["rest"]]
def trans(p): return [(str(x["/Trans"]["/S"]), float(x["/Dur"])) if "/Trans" in x else None for x in reader(p).pages]
case("page changes in the file", TURN + [["present"], ["effect"], ["arrive", 1], ["key", "Escape"]], lambda o, p: must(trans(p) == [("/Wipe", 1.0)] * 8 and o["effect"] == ["wipe"], (trans(p), o["effect"])))
case("page changes for one page", [["goto", 2], ["press", "page-turns"], ["dialog", "Page changes"], ["set", {"effect": "fade", "where": "this"}], ["ok"], ["rest"]], lambda o, p: must([x is not None for x in ["/Trans" in q for q in reader(p).pages] if x] == [True] and "/Trans" in reader(p).pages[2], trans))
case("page changes in the file not wanted", TURN + [["present"], ["effect"], ["pause", 1500], ["see"], ["key", "Escape"]], lambda o, p: must(o["effect"] == ["none"] and at(o) == [0], (o["effect"], at(o))), prefs={"heed-turns": False})
FACTS = [["press", "properties"], ["rest"]]
def root(p): return reader(p).trailer["/Root"]
case("opening and facts in the file", FACTS + [["set", {"full_screen": True, "hide_tools": True, "center_window": True, "zoom": "page"}], ["click", "Add a fact"], ["field", "Name of the fact", "Order number"], ["field", "What the fact says", "A-17 ö"], ["ok"], ["rest"]], lambda o, p: must(root(p).get("/PageMode") == "/FullScreen" and root(p)["/ViewerPreferences"].get("/HideToolbar") and root(p)["/ViewerPreferences"].get("/CenterWindow") and str(reader(p).trailer["/Info"].get("/Order number")) == "A-17 ö", (root(p).get("/PageMode"), root(p).get("/ViewerPreferences"), dict(reader(p).trailer["/Info"]))))
def asks(path):
    w = pypdf.PdfWriter(clone_from=S0); r = w._root_object
    r[N("/PageLayout")] = N("/TwoColumnLeft"); r[N("/PageMode")] = N("/UseThumbs"); r[N("/OpenAction")] = ArrayObject([w.pages[4].indirect_reference, N("/Fit")]); w.write(path)
if NEW_RUN: asks(OUT / "asks.pdf")
V("a file opens as it asks for", [["see"], ["rows"]], lambda o: must(see(o)["page"] == 4 and [4, 5] in o["rows"][0], (see(o)["page"], o["rows"])), file="asks.pdf")
V("a file opens as usual when that is switched off", [["see"], ["rows"]], lambda o: must(see(o)["page"] == 0 and [4] in o["rows"][0], (see(o)["page"], o["rows"])), file="asks.pdf", prefs={"heed-opening": False})
V("the layout of a file stays with it", [["open", REPORT], ["rows"]], lambda o: must(all(len(r) == 1 for r in o["rows"][0]), o["rows"]), file="asks.pdf", last=True)

# ---- Finding
def accents(words):
    w = pypdf.PdfWriter(); font = DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Helvetica"), N("/Encoding"): N("/WinAnsiEncoding")})
    for t in words:
        p = w.add_blank_page(400, 300); s = DecodedStreamObject(); s.set_data(b"BT /F1 20 Tf 40 200 Td (" + t.encode("cp1252") + b") Tj ET"); p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): font})})
    return w
def noted():
    w = accents(["Café crème", "cafe noir", "Tea"]); w.pages[2][N("/Annots")] = ArrayObject([w._add_object(DictionaryObject({N("/Type"): N("/Annot"), N("/Subtype"): N("/Text"), N("/Rect"): ArrayObject([FloatObject(v) for v in (300, 100, 320, 120)]), N("/Contents"): TextStringObject("Ask the café owner")}))])
    w.write(OUT / "accents.pdf")
if NEW_RUN: noted()
SEEK = [["press", "find"], ["field", "Find in document", "cafe"], ["key", "Enter"], ["pause", 400], ["texts", ".find .count"]]
V("find with and without accents", SEEK + [["hitit", "é = e"], ["pause", 400], ["texts", ".find .count"], ["hitit", "é = e"]], lambda o: must(o["texts"][0] == ["1 of 1"] and o["texts"][1] == ["2 of 2"], o["texts"]), file="accents.pdf")

V("find without accents in comments", [["press", "find"], ["hitit", "é = e"], ["hitit", "#side >> Comments"], ["field", "Find in document", "cafe"], ["key", "Enter"], ["pause", 400], ["texts", ".find + .list .item"], ["hitit", "é = e"], ["hitit", "#side >> Comments"]], lambda o: must(len(text(o)) == 3 and "café owner" in text(o)[2], text(o)), file="accents.pdf")

many = folder("many"); (many / "below").mkdir(exist_ok=True)
def fill_folder():
    accents(["One résumé here", "Nothing"]).write(many / "a.pdf"); accents(["A resume and a RESUME"]).write(many / "below" / "b.pdf"); accents(["Tea"]).write(many / "c.PDF")
    accents(["Nothing"]).write(grown / "first.pdf")
    (many / "broken.pdf").write_bytes(b"%PDF-1.4 nothing"); (many / "notes.txt").write_text("resume")
    shutil.copy(SAMPLES / "locked-aes256.pdf", many / "locked.pdf")
FILES_ = [["press", "find-files"], ["field", "Where to look", "folder"], ["hitit", "#side >> Choose…"], ["type", str(many)], ["rest"], ["field", "Find in several files", "resume"]]
GO = [["hitit", "#side >> Search"], ["pause", 500], ["see"], ["texts", "#side details .name"]]
V("find in a folder", FILES_ + GO + [["hitit", "#side details .item", 1], ["pause", 300], ["see"], ["spot", ".hit.now"]], lambda o: must(sorted(text(o)) == ["a.pdf", "b.pdf"] and "3 places in 2 files" in see(o, 0)["side"] and "locked.pdf: It is protected." in see(o, 0)["side"] and "broken.pdf" in see(o, 0)["side"] and see(o)["name"] in ("a.pdf", "b.pdf") and o["spot"][0], (see(o, 0)["side"], see(o)["name"], o["spot"])), last=True)
V("find in a folder without those inside", FILES_ + [["field", "Folders inside it, too", False], ["field", "Ignore accents", False]] + GO, lambda o: must(text(o) == [] and "Nothing found" in see(o)["side"], see(o)["side"]))
ROWS = [["texts", "#side details .item"], ["texts", "#side .find > [role=status]"], ["texts", "#side .find + .list section"]]
MAKE_ = [["hitit", "#side >> Make an index"], ["side", "The index is ready."], ["rest"]]
SHOWN = [["hitit", "#side details .item", 1], ["pause", 300], ["see"], ["spot", ".hit.now"]]
def same(o): must(o["texts"][:3] == o["texts"][3:6] and len(o["texts"][0]) == 3, o["texts"])
V("index finds the same", FILES_ + GO[:2] + ROWS + MAKE_ + [["see"], ["asked"]] + GO[:2] + ROWS + [["asked"]], lambda o: (same(o), must("Index of 3 files" in see(o)["side"] and "Not in the index (2)" in see(o)["side"] and "locked.pdf: It is protected." in see(o)["side"], see(o)["side"]), must("find" not in o["asked"][1] and "open" not in o["asked"][1] and "index_find" in o["asked"][1], o["asked"][1])))
V("index leads to the place", FILES_ + GO[:2] + SHOWN + [["press", "find-files"]] + MAKE_ + GO[:2] + SHOWN, lambda o: must(o["spot"][0] and o["spot"][0] == o["spot"][1] and see(o, 0)["name"] == see(o)["name"], (o["spot"], see(o, 0)["name"], see(o)["name"])), last=True)
V("index after a new start", FILES_ + GO[:2] + ROWS + MAKE_ + [["restart", "window"], ["rest"], ["press", "find-files"], ["field", "Find in several files", "resume"], ["asked"]] + GO[:2] + ROWS + [["asked"]], lambda o: (same(o), must("find" not in o["asked"][-1], o["asked"][-1])), last=True)
grown = folder("grown")
case("index follows a changed and a new file", [["press", "find-files"], ["field", "Where to look", "folder"], ["hitit", "#side >> Choose…"], ["type", str(grown)], ["rest"], ["field", "Find in several files", "zebra"]] + MAKE_ + GO + [["press", "text"], ["tap", 0, [60, 60]], ["write", "Zebra"], ["key", "Enter", ["Mod"]], ["press", "select"], ["press", "save-as"], ["type", str(grown / "second.pdf")], ["rest"], ["close"], ["rest"], ["open", str(SAMPLES / "report.pdf")], ["press", "find-files"], ["field", "Find in several files", "zebra"]] + GO, lambda o, p: must(o["texts"][0] == [] and o["texts"][1] == ["second.pdf"] and "Index of 2 files" in see(o)["side"], (o["texts"], see(o)["side"])), last=True)
def ticked(o): return [[t[1] for t in ts] for ts in o["options"]]
V("find is as at first after forgetting everything", FILES_ + [["field", "Folders inside it, too", False], ["field", "Ignore accents", False], ["options"], ["press", "find"], ["hitit", ".find [data-option=words]"], ["options"]] + page("Privacy") + [["click", "Forget everything…"], ["dialog", "Forget all"], ["click", "Forget Everything"], ["rest"]] + CLOSE + [["options"], ["press", "find-files"], ["options"], ["see"]], lambda o: must(ticked(o) == [[False, False, False, False], [False, True, False, False, False, False, False], [False] * 7, [True, False, False, True]] and "No folder chosen" in see(o)["side"] and "many" not in see(o)["side"], (ticked(o), see(o)["side"])))
V("index leaves the panel as wide as it is", FILES_ + [["cut"]] + MAKE_ + [["cut"]] + GO[:2] + [["cut"]], lambda o: must(o["cut"] == [[], [], []], o["cut"]))
V("index removed in the panel", FILES_ + MAKE_ + [["hitit", "#side .index button"], ["rest"], ["see"]] + GO, lambda o: must("Make an index" in see(o, 0)["side"] and "3 places in 2 files" in see(o)["side"], (see(o, 0)["side"], see(o)["side"])))
V("index removed in the settings", FILES_ + MAKE_ + page("Privacy") + [["read"], ["click", "Remove"], ["pause", 300], ["read"]] + CLOSE + [["see"]], lambda o: must(str(many) in o["read"][0] and "3 files are kept" in o["read"][0] and str(many) not in o["read"][1] and "Make an index" in see(o)["side"], (o["read"], see(o)["side"])))

def marked(path):
    w = pypdf.PdfWriter(clone_from=S0); up = w.add_outline_item("Tea house", 0)
    w.add_outline_item("The Café corner", 4, parent=up, fit=pypdf.generic.Fit.xyz(top=300)); w.add_outline_item("Cafe at the end", 7)
    w.root_object["/Outlines"].get_object()["/Last"].get_object()[N("/Next")] = w._add_object(DictionaryObject({N("/Title"): TextStringObject("Cafe on the web"), N("/Parent"): w.root_object["/Outlines"].indirect_reference, N("/Prev"): w.root_object["/Outlines"].get_object().raw_get("/Last"), N("/A"): DictionaryObject({N("/S"): N("/URI"), N("/URI"): TextStringObject("https://cafe.example")})}))
    w.root_object["/Outlines"].get_object()[N("/Last")] = w.root_object["/Outlines"].get_object()["/Last"].raw_get("/Next"); w.write(path)
if NEW_RUN: marked(OUT / "marked.pdf")
MARKS = [["press", "find"], ["field", "Find in document", "cafe"], ["key", "Enter"], ["pause", 400], ["texts", ".find .count"], ["hitit", "#side >> Bookmarks"], ["pause", 400], ["texts", ".find + .list .item"], ["see"]]
OFF = [["hitit", ".find [data-option=bookmarks]"]]
def in_marks(o): return [t.replace("\n", " ") for t in o["texts"][1]]
V("find in bookmarks", MARKS + [["hitit", "é = e"], ["pause", 400], ["texts", ".find + .list .item"], ["see"], ["hitit", "é = e"]] + OFF, lambda o: must(o["texts"][0] == ["Nothing found"] and len(in_marks(o)) == 1 and "In a bookmark" in in_marks(o)[0] and see(o, 0)["page"] == 7 and len(o["texts"][2]) == 2, (o["texts"], see(o, 0)["page"], see(o)["page"])), file="marked.pdf")
V("find goes to the place of a bookmark", [["hitit", "#strip >> Bookmarks"], ["hitit", "#side .leaf .name", 5], ["pause", 300], ["see"], ["goto", 0], ["press", "find"], ["field", "Find in document", "corner"], ["key", "Enter"], ["pause", 300], ["hitit", ".find [data-option=bookmarks]"], ["pause", 500], ["see"]] + OFF, lambda o: must(see(o, 0)["page"] == 4 and see(o, 0)["scroll"] == see(o)["scroll"] and see(o)["scroll"][1] > 0, (see(o, 0)["page"], see(o, 0)["scroll"], see(o)["scroll"])), file="marked.pdf")
V("find does not replace in a bookmark", MARKS + [["hitit", "#side >> Replace"], ["pause", 200], ["see"]] + OFF, lambda o: must("Words in a bookmark" in see(o)["toast"], see(o)["toast"]), file="marked.pdf")
def holder(path):
    w = pypdf.PdfWriter(clone_from=S0); b = io.BytesIO(); accents(["Tea", "The résumé inside"]).write(b); w.add_attachment("inside.pdf", b.getvalue()); w.add_attachment("words.txt", b"resume"); w.write(path)
if NEW_RUN: holder(OUT / "holder.pdf")
V("find in attached documents", [["press", "find-files"], ["field", "Where to look", "attached"], ["field", "Ignore accents", True], ["field", "Find in several files", "resume"]] + GO + [["hitit", "#side details .item"], ["pause", 300], ["see"], ["spot", ".hit.now"]], lambda o: must(text(o) == ["inside.pdf"] and see(o)["name"] == "inside.pdf" and see(o)["page"] == 1 and o["spot"][0], (see(o, 0)["side"], see(o)["name"], see(o)["page"], o["spot"])), file="holder.pdf", last=True)
V("find in attached documents when there are none", [["press", "find-files"], ["field", "Where to look", "attached"], ["field", "Find in several files", "resume"], ["hitit", "#side >> Search"], ["pause", 200], ["see"]], lambda o: must("No PDF is attached" in see(o)["toast"], see(o)["toast"]))

# ---- What is on the page
def heap():
    """A picture under a drawing, two texts, a line, something beside the page, and an empty page."""
    w = accents(["Alpha words", "x"]); p = w.pages[0]; i = DecodedStreamObject(); i.set_data(bytes([200, 60, 0]) * 400)
    i.update({N("/Type"): N("/XObject"), N("/Subtype"): N("/Image"), N("/Width"): NumberObject(20), N("/Height"): NumberObject(20), N("/BitsPerComponent"): NumberObject(8), N("/ColorSpace"): N("/DeviceRGB")})
    p["/Resources"][N("/XObject")] = DictionaryObject({N("/I"): w._add_object(i)}); s = DecodedStreamObject()
    s.set_data(p["/Contents"].get_object().get_data() + b"\nBT /F1 14 Tf 40 30 Td (Beta) Tj ET q 80 0 0 60 100 60 cm /I Do Q 0 0 1 rg 90 50 100 80 re f 2 w 250 100 m 350 100 l S 1 0 0 rg 900 50 20 20 re f"); p[N("/Contents")] = w._add_object(s)
    w.add_blank_page(400, 300); w.write(OUT / "heap.pdf")
if NEW_RUN: heap()
HEAP = [["press", "panel-contents"], ["rest"]]
THINGS = [["texts", "#side .leaf .name"]]
def ON(kind, n=0): return ["hitit", f'#side .thing[data-thing^="{kind} "]', n]
def H(name, steps, check): V("on this page " + name, HEAP + steps, check, file="heap.pdf")
H("lists what is there", THINGS + [["see"]], lambda o: must(text(o) == ["Text", "Alpha words", "Beta", "Pictures", "Picture 1", "Drawings", "Drawing 1", "Drawing 2", "Drawing 3"] and "beside the page" in see(o)["side"] and "Page 1" in see(o)["side"], (text(o), see(o)["side"])))
H("chooses a covered picture", [ON("image"), ["chosen"], ["see"], ["texts", "#side [aria-selected=true] .name"], ["key", "Escape"]], lambda o: must([c[0] for c in o["chosen"][0]] == ["image"] and all(near(a, b, 1) for a, b in zip(o["chosen"][0][0][1:5], (100, 180, 80, 60))) and see(o)["tool"] == "edit" and text(o) == ["Picture 1"], (o["chosen"], text(o))))
H("chooses several", [ON("image"), ["hitit", '#side .thing[data-thing^="text "]', 1, {"held": ["Shift"]}], ["chosen"], ["hitit", '#side .thing[data-thing^="image "]', 0, {"held": ["Shift"]}], ["chosen"], ON("path", 1), ["chosen"], ["key", "Escape"]], lambda o: must([sorted(c[0] for c in k) for k in o["chosen"]] == [["image", "text"], ["text"], ["path"]], o["chosen"]))
H("marks what is chosen on the page", [["press", "edit-all"], ["tap", 0, [300, 200]], ["texts", "#side [aria-selected=true] .name"], ["tap", 0, [380, 20]], ["texts", "#side [aria-selected=true] .name"], ["press", "select"]], lambda o: must(o["texts"] == [["Drawing 2"], []], o["texts"]))
H("follows the page", THINGS + [["goto", 1]] + THINGS + [["goto", 2], ["see"]], lambda o: must(o["texts"][1] == ["Text", "x"] and "nothing on this page" in see(o)["side"], (o["texts"], see(o)["side"])))
H("folds and goes by the keyboard", [["hitit", "#side .leaf.group", 0], *THINGS, ["key", "ArrowDown"], ["key", "ArrowDown"], ["key", "Enter"], ["chosen"], ["hitit", "#side .leaf.group", 0], *THINGS], lambda o: must(text(o, 0)[:3] == ["Text", "Pictures", "Picture 1"] and [c[0] for c in o["chosen"][0]] == ["image"] and len(o["texts"][1]) == 9, (o["texts"], o["chosen"])))
case("on this page and take away what is covered", HEAP + [ON("image"), ["key", "Delete"], ["rest"]] + THINGS, lambda o, p: must("Pictures" not in text(o) and "Drawing 3" in text(o) and "Do" not in reader(p).pages[0].get_contents().get_data().decode("latin1").split(), text(o)), file="heap.pdf")

main()
if NEW_RUN: fill_folder()
