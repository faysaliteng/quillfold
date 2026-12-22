"""The assistant: setting it up, what is sent and when, answers, and new words for chosen text. The models are played by `models.py` on this computer."""
from common import *
import zlib
FRESH = sys.argv[1:] == []
D = OUT / "ai"; D.mkdir(parents=True, exist_ok=True)
ASKED = D / "asked.jsonl"
# A port of its own for each copy of the project, because the server writes into the folder that it was started for.
PORT = 32000 + zlib.crc32(str(HERE).encode()) % 12000
BASE = f"http://127.0.0.1:{PORT}"
KEY = "sk-window-1357924680"

if FRESH:
    ASKED.unlink(missing_ok=True)
    # A file whose author does not want its text to be copied.
    w = pypdf.PdfWriter(clone_from=str(SAMPLES / "report.pdf"))
    w.encrypt("", "owner-of-this-test", permissions_flag=pypdf.constants.UserAccessPermissions(0xFFFFFFFC & ~(1 << 4) & ~(1 << 9)), algorithm="RC4-128")
    w.write(str(D / "nocopy.pdf"))
    w = pypdf.PdfWriter(); w.add_blank_page(300, 300); w.write(str(D / "empty.pdf"))
    subprocess.Popen([sys.executable, str(HERE / "models.py"), str(D), str(PORT)], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)

def asked(name):
    """What has arrived at the model of a case."""
    if not ASKED.exists(): return []
    return [r for r in map(json.loads, ASKED.read_text().splitlines()) if r["body"] and r["body"]["model"].split("_", 1)[1] == name]
def text(r): return r["body"]["messages"][-1]["content"]
def on(name, how="good", kind="other", agreed=True, **more):
    url = f"{BASE}/{kind}"
    return {"ai": {"on": kind, "by": {kind: {"url": url, "model": f"{how}_{name}", "context": 8192, **more}}, "agreed": [url] if agreed else []}, "ai-language": "German"}
def ai(name, steps, check=None, *, how="good", agreed=True, kind="other", file="sample.pdf", prefs={}, **more):
    case(name, steps, check, file=file, prefs={**on(name, how, kind, agreed), **prefs}, **more)
def quiet(o, *_): must(not o["changed"], "the document was changed")
def side(o, n=-1): return o["see"][n]["side"]

OPEN = ["press", "assistant-open"]
def ask(words, *then): return [OPEN, ["field", "Question", words], ["hitit", "Send"], *then, ["answered"]]

# ---- Setting it up
SETTINGS = [["press", "ai-settings"], ["dialog", "Settings"]]
OTHER = [["set", {"Provider": "other"}], ["rest"], ["set", {"Address": f"{BASE}/other"}], ["rest"]]
def setup(o, _):
    quiet(o)
    got = asked("setup")
    must(len(got) == 1 and "test of the connection" in text(got[0]) and "Sheet" not in json.dumps(got), got)
    must(got[0]["key"] == f"Bearer {KEY}", "the key did not arrive")
    must("A key is kept" not in o["read"][0] and "Turn Off" not in o["read"][0] and "2 models found" in o["read"][1], o["read"])
    must(KEY not in o["stored"] and "good_setup" in o["stored"] and KEY not in json.dumps(o["see"]), "the key is where it must not be")
    must("Next: page 1" in side(o) and "Stays on this computer" in side(o), side(o))
case("setup", [*SETTINGS, ["read"], *OTHER, ["set", {"Key": KEY, "Model": "good_setup"}], ["click", "Test"], ["tells", "It works"], ["click", "Get the list"], ["tells", "2 models found"], ["read"], ["ok"], ["done"], OPEN, ["see"], ["stored"]], setup, prefs={"ai": {}})
case("setup-remove-key", [*SETTINGS, *OTHER, ["set", {"Key": KEY}], ["set", {"Model": "good_x"}], ["click", "Test"], ["tells", "It works"], ["read"], ["click", "Remove the key"], ["rest"], ["read"], ["click", "Cancel"], ["stored"]],
     lambda o, p: (quiet(o), must("Remove the key" in o["read"][0] and "Remove the key" not in o["read"][1], o["read"]), must("good_x" not in o["stored"], "Cancel has kept the settings")), prefs={"ai": {}})
case("setup-wrong-key", [*SETTINGS, *OTHER, ["set", {"Key": KEY, "Model": "locked_setup"}], ["click", "Test"], ["tells", "did not accept the key"], ["read"], ["see"], ["click", "Cancel"]],
     lambda o, p: (quiet(o), must(KEY not in json.dumps([o["read"], o["see"]]), "the window shows the key")), prefs={"ai": {}})
case("setup-no-money", [*SETTINGS, *OTHER, ["set", {"Model": "poor_setup"}], ["click", "Test"], ["tells", "no money left"], ["click", "Cancel"]], quiet, prefs={"ai": {}})
case("setup-unsafe-address", [*SETTINGS, ["set", {"Provider": "other"}], ["rest"], ["set", {"Address": "http://example.com/v1"}], ["tells", "https://"], ["set", {"Model": "x"}], ["click", "Test"], ["tells", "https://"], ["click", "Cancel"]], quiet, prefs={"ai": {}})
case("setup-needs-key", [*SETTINGS, ["set", {"Provider": "gemini"}], ["rest"], ["set", {"Model": "x"}], ["click", "Save"], ["tells", "Enter a key first"], ["click", "Cancel"], OPEN, ["see"]], lambda o, p: (quiet(o), must("It is off" in side(o), side(o))), prefs={"ai": {}})
def away(o, _):
    quiet(o); must("does not run on this computer" in o["read"][0] and "ollama.example" in o["read"][0], o["read"])
    must("Goes to ollama.example:443" in side(o), side(o)); must(not asked("away"), "something was sent")
case("setup-model-elsewhere", [*SETTINGS, ["set", {"Provider": "ollama"}], ["rest"], ["set", {"Address": f"{BASE}/ollama"}], ["rest"], ["click", "Get the list"], ["tells", "2 models found"], ["set", {"Model": "good_away"}], ["read"], ["ok"], ["done"], OPEN, ["pause", 300], ["see"]], away, prefs={"ai": {}})
ai("turned-off", [OPEN, ["press", "ai-settings"], ["dialog", "Settings"], ["click", "Turn Off"], ["done"], ["see"]], lambda o, p: (quiet(o), must("It is off" in side(o), side(o)), must(not asked("turned-off"))))
case("off-at-first", [OPEN, ["see"], ["press", "ai-summary"], ["rest"], ["see"]], lambda o, p: (quiet(o), must("It is off" in side(o, 0) and "Set up…" in side(o, 1) and "Question" not in side(o, 1), side(o))), prefs={"ai": {}})

# ---- What is sent, and when
def nothing(name): return lambda o, p: (quiet(o), must(not asked(name), "something was sent"))
ai("nothing-by-itself", [OPEN, ["pause", 300], ["see"], ["field", "What goes along", "all"], ["pause", 300], ["see"], ["dragtext", 0, "Plain", "sheet"], ["pause", 300], ["see"], ["field", "Question", "Do not send this"], ["pause", 200]],
   lambda o, p: (nothing("nothing-by-itself")(o, p), must("Next: page 1," in side(o, 0) and "Next: the whole document," in side(o, 1) and "Next: the chosen text, 5 words" in side(o, 2), [side(o, i) for i in range(3)])))
ai("not-agreed", [OPEN, ["field", "Question", "What is this?"], ["hitit", "Send"], ["dialog", "Give this text"], ["read"], ["click", "Cancel"], ["pause", 200]],
   lambda o, p: (nothing("not-agreed")(o, p), must(all(w in o["read"][0] for w in ("page 1", "words", "127.0.0.1", "good_not-agreed", "Nothing of it leaves")), o["read"])), agreed=False)
def agreed(o, p):
    quiet(o); got = asked("agreed"); must(len(got) == 2, len(got))
ai("agreed", [*ask("What is this?", ["dialog", "Give this text"], ["ok"]), ["field", "Question", "And this?"], ["hitit", "Send"], ["hears", "And this?"], ["answered"]], agreed, agreed=False)
def question(o, p):
    quiet(o); got = asked("question"); must(len(got) == 1, len(got)); t = text(got[0])
    must("Sheet 1" in t and "Sheet 2" not in t and t.endswith("How many sheets?"), t)
    s = side(o); must("Es sind acht Blätter 😀 p. 1." in s and "p. 2? [" not in s and "120 tokens sent, 30 received" in s and "**" not in s and "##" not in s, s)
ai("question", [*ask("How many sheets?"), ["see"]], question)
def some(o, p):
    quiet(o); t = text(asked("some-pages")[0]); must([f"Sheet {k}" in t for k in range(1, 9)] == [k in (2, 3, 6) for k in range(1, 9)], t); must("Next: pages 2–3, 6," in side(o, 0), side(o, 0))
ai("some-pages", [OPEN, ["field", "What goes along", "some"], ["field", "Which pages", "2-3, 6"], ["pause", 400], ["see"], ["hitit", "Summarise"], ["answered"]], some)
ai("wrong-pages", [OPEN, ["field", "What goes along", "some"], ["field", "Which pages", "2-30"], ["pause", 400], ["see"], ["hitit", "Summarise"], ["pause", 200]], lambda o, p: (nothing("wrong-pages")(o, p), must("There is no page “2-30”" in side(o, 0), side(o, 0))), toast="There is no page")
def whole(o, p): quiet(o); t = text(asked("whole")[0]); must(all(f"Sheet {k}" in t for k in range(1, 9)) and t.index("Sheet 2") < t.index("Sheet 8"), t)
ai("whole", [OPEN, ["field", "What goes along", "all"], ["hitit", "Key points"], ["answered"]], whole)
def chosen(o, p): quiet(o); t = text(asked("chosen")[0]); must("Plain words on this sheet" in t and "Sheet 1" not in t, t)
ai("chosen", [["dragtext", 0, "Plain", "sheet"], OPEN, ["hitit", "Explain"], ["answered"]], chosen)
ai("earlier-questions", [*ask("First one"), ["field", "Question", "Second one"], ["hitit", "Send"], ["hears", "Second one"], ["answered"], ["hitit", "New talk"], ["see"], ["field", "Question", "Third one"], ["hitit", "Send"], ["hears", "Third one"], ["answered"]],
   lambda o, p: (quiet(o), must([[m["role"] for m in r["body"]["messages"]] for r in asked("earlier-questions")] == [["system", "user"], ["system", "user", "assistant", "user"], ["system", "user"]], "the talk"), must("First one" not in side(o), side(o))))
ai("no-copying", [OPEN, ["pause", 300], ["see"], ["hitit", "Summarise"], ["pause", 200]], lambda o, p: (nothing("no-copying")(o, p), must("does not allow its text to be copied" in side(o, 0), side(o, 0))), file="ai/nocopy.pdf", toast="does not allow")
ai("no-text", [OPEN, ["pause", 300], ["see"], ["hitit", "Summarise"], ["pause", 200]], lambda o, p: (nothing("no-text")(o, p), must("There is no text in page 1" in side(o, 0), side(o, 0))), file="ai/empty.pdf", toast="no text")
ai("translate-as-text", [OPEN, ["hitit", "Translate…"], ["dialog", "Translate"], ["ok"], ["answered"], ["see"]], lambda o, p: (quiet(o), must("Translate this text into German" in text(asked("translate-as-text")[0]), "the order"), must("Translate into German: page 1" in side(o), side(o))))

# ---- Answers
def harmless(o, p):
    quiet(o); names = {n for n, _ in o["parts"]}; must(not names & {"img", "script", "a", "iframe", "i"}, names)
    must(o["see"][0]["title"].find("owned") < 0, "a script ran"); s = side(o, 0)
    must("<img src=x" in s and "<script>" in s and "![a picture]" in s and "[p. 7?]" in s and "[p. 99?]" in s, s)
    must([t for n, t in o["parts"] if n == "button" and t.startswith("p.")] == ["p. 1"], "pages that were not sent can be clicked")
    must("evil.example/login?next=%2Fbank" in o["read"][0], o["read"])
    must(not any("picture" in json.loads(l)["path"] for l in ASKED.read_text().splitlines()), "a picture was fetched")
ai("harmless", [*ask("What?"), ["see"], ["parts"], ["hitit", "https://evil.example/login?next=%2Fbank"], ["dialog", "Open this web page?"], ["read"], ["click", "Cancel"]], harmless, how="evil")
ai("page-in-answer", [OPEN, ["field", "What goes along", "all"], *ask("Where?")[1:], ["hitit", "p. 3"], ["rest"], ["see"]], lambda o, p: (quiet(o), must(o["see"][0]["page"] == 2, o["see"][0]["page"])))
ai("copy-answer", [*ask("What?"), ["hitit", "Copy the answer"], ["clip"]], lambda o, p: (quiet(o), must(o["clip"].startswith("Es sind **acht** Blätter 😀"), o["clip"])))
def note(o, p):
    a = [x.get_object() for x in reader(p).pages[0].get("/Annots", [])]; a = [x for x in a if x["/Subtype"] == "/Text"]
    must(len(a) == 1 and "What?\n\nEs sind acht Blätter 😀 [p. 1]" in a[0]["/Contents"].replace("\r", "\n"), a)
ai("save-as-note", [*ask("What?"), ["hitit", "Save the answer as a note"], ["rest"]], note, toast="Saved as a note on page 1")
ai("stop", [OPEN, ["field", "Question", "What?"], ["hitit", "Send"], ["hears", "acht"], ["hitit", "Stop"], ["answered"], ["see"]], lambda o, p: (quiet(o), must("Stopped." in side(o) and "acht" in side(o), side(o))), how="endless")
ai("broken-off", [*ask("What?"), ["see"]], lambda o, p: (quiet(o), must("broke off" in side(o) and "not complete" in side(o) and "Es sind" in side(o), side(o))), how="half")
ai("refused-key", [*ask("What?"), ["see"]], lambda o, p: (quiet(o), must("did not accept the key" in side(o) or "asks for a key" in side(o), side(o))), how="locked")
def usable(o, p): must(o["changed"], "nothing could be done while waiting"); must(o["see"][0]["page"] == 4 and "Es sind" in side(o, 1), o["see"][0]["page"]); must("What?" in side(o, 0) and "zwei" not in side(o, 0), "it was not under way any more")
ai("usable-while-waiting", [OPEN, ["field", "Question", "What?"], ["hitit", "Send"], ["hears", "Es"], ["goto", 4], ["run", "rotate_pages", {"pages": [4], "turns": 1}], ["see"], ["answered"], ["see"]], usable, how="slow")
def parts(o, p): quiet(o); got = asked("long-text"); must(len(got) == 4 and "1024" not in side(o) and "read in 3 parts" in side(o), (len(got), side(o)))
ai("long-text", [OPEN, ["field", "What goes along", "all"], ["hitit", "Summarise"], ["answered"], ["see"]], parts, prefs=on("long-text", context=1024))

# ---- Other words for chosen text
def changed(old, new):
    def check(o, p):
        was, now = raw(CHECKS[o["name"]]["file"], 0), raw(p, 0)
        must(old in was and old not in now and new in now, now); must("Sheet 1" in now, now)
        for i in range(1, 8): must(raw(CHECKS[o["name"]]["file"], i) == raw(p, i), f"page {i + 1} has changed")
        must("Now in the document" in o["read"][0] and old in o["read"][0] and new in o["read"][0], o["read"])
    return check
PICK = [["dragtext", 0, "Plain", "sheet"], OPEN]
def suggest(item): return [["hitit", "Change this text"], ["menuitem", item], ["answered"], ["hitit", "Compare old and new…"], ["dialog", "Old and new"], ["read"]]
ai("rewrite", [*PICK, *suggest("Write anew"), ["click", "Put In"], ["done"]], changed("Plain words on this sheet", "Simple words on this sheet"), toast="new words are in the document")
ai("correct", [*PICK, *suggest("Correct"), ["click", "Put In"], ["done"]], changed("Plain words on this sheet", "Clear words on this sheet"))
ai("shorten", [*PICK, *suggest("Shorter"), ["click", "Put In"], ["done"]], changed("Plain words on this sheet stay", "Plain words on stay"))
ai("translate-chosen", [*PICK, ["hitit", "Translate…"], ["dialog", "Translate"], ["ok"], ["answered"], ["hitit", "Compare old and new…"], ["dialog", "Old and new"], ["read"], ["click", "Put In"], ["done"]], changed("Plain words on this sheet", "PLAIN WORDS ON THIS SHEET"))
ai("rewrite-from-the-tab", [["dragtext", 0, "Plain", "sheet"], ["press", "ai-change"], ["dialog", "Change the chosen text"], ["set", {"how": "tone formal"}], ["ok"], ["answered"], ["hitit", "Compare old and new…"], ["dialog", "Old and new"], ["read"], ["click", "Put In"], ["done"]], lambda o, p: (changed("Plain words on this sheet", "Simple words on this sheet")(o, p), must("formal and polite" in asked("rewrite-from-the-tab")[0]["body"]["messages"][0]["content"])))
ai("rewrite-not-wanted", [*PICK, *suggest("Write anew"), ["click", "Cancel"], ["see"]], lambda o, p: (quiet(o), must("Nothing is changed yet" in side(o), side(o))))
ai("rewrite-copy", [*PICK, *suggest("Write anew"), ["click", "Copy the new text"], ["clip"]], lambda o, p: (quiet(o), must(o["clip"] == "Simple words on this sheet", o["clip"])))
ai("rewrite-too-late", [*PICK, ["hitit", "Change this text"], ["menuitem", "Write anew"], ["answered"], ["run", "delete_block", {"page": 0, "id": 1}], ["hitit", "Compare old and new…"], ["dialog", "Old and new"], ["click", "Put In"], ["rest"]], None, toast="changed in the meantime")
main()
