"""Ways of looking at a document, the page grid, the keyboard, the search field and the help."""
from common import *
S0 = str(OUT / "sample.pdf")
def see(o, k=-1): return o["see"][k]
def V(name, steps, check, **more):
    """A case that must leave the document alone."""
    case(name, steps, lambda o, p: (must(not o["changed"], "changed the document"), check(o)), **more)
z = lambda o, k=-1: see(o, k)["zoom"]

# ---- Zoom
V("zoom in and out", [["press", "zoom-100"], ["see"], ["hitit", "Zoom in"], ["see"], ["hitit", "Zoom out"], ["hitit", "Zoom out"], ["see"]], lambda o: must(near(z(o, 0), 100, .1) and near(z(o, 1), 125, .1) and near(z(o), 80, .1), [z(o, k) for k in range(3)]))
V("zoom actual size", [["press", "zoom-100"], ["see"]], lambda o: must(near(see(o)["box"][2], 612 * 96 / 72, 1) and see(o)["status"][-1] == "100%", see(o)["box"]))
V("zoom fit width", [["hitit", "Zoom in"], ["press", "fit-width"], ["see"]], lambda o: must(see(o)["room"][0] * .85 < 792 * z(o) / 75 <= see(o)["room"][0], (see(o)["room"], z(o))))
V("zoom fit page", [["press", "fit-page"], ["see"]], lambda o: must(see(o)["room"][1] * .85 < see(o)["box"][3] <= see(o)["room"][1], (see(o)["box"], see(o)["room"])))
for p in (50, 75, 100, 125, 150, 200, 400, 800): V(f"zoom menu {p}", [["menu", "zoom", f"{p}%"], ["see"]], lambda o, p=p: must(near(z(o), p, .1) and see(o)["status"][-1] == f"{p}%", z(o)))
for t, i in (("Fit width", "w"), ("Fit page", "p")): V(f"zoom menu {t}", [["press", "zoom-100"], ["menu", "zoom", t], ["see"]], lambda o: must(not near(z(o), 100, .5), z(o)))
V("zoom slider", [["slide", 100], ["see"], ["slide", 0], ["see"], ["slide", 50], ["see"]], lambda o: must(near(z(o, 0), 1000, 1) and near(z(o, 1), 10, .1) and near(z(o), 100, .1), [z(o, k) for k in range(3)]))
V("zoom with the wheel", [["press", "zoom-100"], ["wheel", -100, True], ["see"], ["wheel", 100, True], ["see"]], lambda o: must(z(o, 0) > 105 and near(z(o), 100, .5), [z(o, 0), z(o)]))
V("zoom to an area", [["press", "marquee"], ["drag", 0, [200, 330], [400, 460]], ["see"]], lambda o: must(z(o) > 200 and see(o)["box"][0] + 200 * z(o) / 75 > 0 and see(o)["page"] == 0, (z(o), see(o)["box"])))
V("zoom limits", [["slide", 100], ["hitit", "Zoom in"], ["see"]], lambda o: must(z(o) <= 6401, z(o)))

# ---- Getting around
V("turn by the status buttons", [["hitit", "Last page"], ["see"], ["hitit", "Previous page"], ["see"], ["hitit", "First page"], ["see"], ["hitit", "Next page"], ["see"]], lambda o: must([see(o, k)["page"] for k in range(4)] == [7, 6, 0, 1], [see(o, k)["page"] for k in range(4)]))
V("turn by page number", [["hitit", ".page-number"], ["write", "5"], ["key", "Enter"], ["key", "Tab"], ["see"]], lambda o: must(see(o)["page"] == 4 and see(o)["status"][0] == "5", (see(o)["page"], see(o)["status"])))
V("turn by a page number too high", [["hitit", ".page-number"], ["write", "99"], ["key", "Tab"], ["see"]], lambda o: must(see(o)["page"] == 7 and see(o)["status"][0] == "8", see(o)["status"]))
V("turn by no number", [["hitit", ".page-number"], ["write", "abc"], ["key", "Tab"], ["see"]], lambda o: must(see(o)["page"] == 0 and see(o)["status"][0] == "1", see(o)["status"]))
V("turn by a thumbnail", [["hitit", "#side .thumb", 3], ["see"]], lambda o: must(see(o)["page"] == 3, see(o)["page"]))
V("hand", [["press", "zoom-100"], ["press", "hand"], ["see"], ["drag", 0, [300, 500], [300, 300]], ["see"]], lambda o: must(see(o)["scroll"][1] > see(o, 0)["scroll"][1] + 100, (see(o, 0)["scroll"], see(o)["scroll"])))
V("hand by the space bar", [["press", "zoom-100"], ["press", "mark-pen"], ["see"], ["spacedrag", 0, [300, 500], [300, 300]], ["see"]], lambda o: must(see(o)["scroll"][1] > see(o, 0)["scroll"][1] + 100 and see(o)["tool"] == "comment", (see(o, 0)["scroll"], see(o)["scroll"])))

# ---- Layout
def beside(o): return [i for i in see(o)["shown"]]
V("layout one at a time", [["press", "one-page"], ["see"], ["hitit", "Next page"], ["see"]], lambda o: must(see(o, 0)["shown"] == [0] and see(o)["shown"] == [1], (see(o, 0)["shown"], see(o)["shown"])))
V("layout one at a time by wheel", [["press", "one-page"], ["press", "fit-page"], ["wheel", 100], ["see"], ["pause", 300], ["wheel", -100], ["see"]], lambda o: must([see(o, 0)["page"], see(o)["page"]] == [1, 0], [see(o, 0)["page"], see(o)["page"]]))
V("layout one at a time by arrow keys", [["press", "one-page"], ["press", "fit-page"], ["focusview"], ["key", "ArrowRight", [], 2], ["see"], ["key", "PageUp"], ["see"]], lambda o: must([see(o, 0)["page"], see(o)["page"]] == [2, 1], [see(o, 0)["page"], see(o)["page"]]))
V("layout scrolling again", [["press", "one-page"], ["press", "scrolled"], ["see"]], lambda o: must(len(see(o)["shown"]) > 1, see(o)["shown"]))
V("layout two pages", [["press", "two-pages"], ["rows"], ["press", "two-pages"], ["rows"]], lambda o: must(o["rows"][0] == [[0, 1], [2, 3], [4, 5], [6, 7]] and o["rows"][1] == [[i] for i in range(8)], o["rows"]))
V("layout book", [["press", "cover"], ["rows"]], lambda o: must(o["rows"][0] == [[0], [1, 2], [3, 4], [5, 6], [7]], o["rows"]))
V("layout by the status bar", [["hitit", "#status [aria-label='Two pages']"], ["rows"]], lambda o: must(len(o["rows"][0]) == 4, o["rows"]))
V("layout two pages one at a time", [["press", "two-pages"], ["press", "one-page"], ["hitit", "Next page"], ["see"]], lambda o: must(see(o)["shown"] == [2, 3], see(o)["shown"]))

# ---- A view that is turned, while the file is not
for n in (1, 2, 3):
    T = [["press", "view-right"]] * n + [["rest"]]
    V(f"turned {n}", T + [["see"]], lambda o, n=n: must(near(see(o)["box"][2] / see(o)["box"][3], 792 / 612 if n % 2 else 612 / 792, .01), see(o)["box"]))
    def square(o, p):
        a = [x.get_object() for x in reader(p).pages[0]["/Annots"]]; m = Mark(shots(S0, 72)[0], shots(p, 72)[0], 72)
        assert len(a) == 1 and all(near(x, y, 3) for x, y in zip(m.box, (98, 498, 222, 562))), m.box
    case(f"turned {n} draw", T + [["press", "mark-square"], ["panel", "Line width", "4"], ["drag", 0, [100, 500], [220, 560]]], square)
    case(f"turned {n} draw and move", T + [["press", "mark-square"], ["panel", "Line width", "4"], ["drag", 0, [140, 400], [260, 460]], ["press", "select"], ["tap", 0, [200, 430]], ["drag", 0, [200, 430], [160, 530]]], square, changes=2)
    V(f"turned {n} copy text", T + [["drag", 0, [73, 259], [164, 259]], ["key", "c", ["Mod"]], ["clip"]], lambda o: must(o["clip"].strip() == "Plain words on this", o["clip"]))
    V(f"turned {n} zoom to an area", T + [["press", "marquee"], ["drag", 0, [200, 330], [400, 460]], ["see"]], lambda o: must(z(o) > 150 and see(o)["page"] == 0, z(o)))
    V(f"turned {n} snapshot", T + [["press", "snapshot"], ["drag", 0, [210, 340], [390, 450]], ["rest"], ["clip"]], lambda o: must(near(o["clip"][0] / o["clip"][1], 180 / 110, .03) and o["clip"][2] == [217, 217, 217, 255], o["clip"]))
V("turned back", [["press", "view-right"], ["press", "view-left"], ["rest"], ["see"]], lambda o: must(see(o)["box"][2] < see(o)["box"][3], see(o)["box"]))

# ---- Two panes
def P(o, k=-1): return o["pane"][k]
V("split side by side", [["menu", "split-view", "Side by side"], ["pane"], ["see"]], lambda o: must(P(o)["ink"] and P(o)["text"] == 0 and P(o)["name"] == "sample.pdf" and near(P(o)["main"][2], P(o)["box"][2], 3) and P(o)["main"][0] + P(o)["main"][2] <= P(o)["box"][0], P(o)))
V("split one above the other", [["menu", "split-view", "One above the other"], ["pane"]], lambda o: must(P(o)["ink"] and near(P(o)["main"][3], P(o)["box"][3], 3) and P(o)["main"][1] + P(o)["main"][3] <= P(o)["box"][1], P(o)))
V("split off", [["menu", "split-view", "Side by side"], ["menu", "split-view", "Not split"], ["pane"]], lambda o: must(P(o) is None))
V("split closed by its button", [["menu", "split-view", "Side by side"], ["hitit", "Close the second view"], ["pane"]], lambda o: must(P(o) is None))
V("split divider", [["menu", "split-view", "Side by side"], ["pane"], ["panepull", ".divider", [-120, 0]], ["pane"], ["panepull", ".divider", [120, 0]]], lambda o: must(P(o)["box"][2] > P(o, 0)["box"][2] + 80, [q["box"] for q in o["pane"]]))
V("split scrolls on its own", [["menu", "split-view", "Side by side"], ["see"], ["pane"], ["panepull", ".pane .page", [0, -120]], ["pane"], ["see"]], lambda o: must(P(o)["scroll"] > P(o, 0)["scroll"] + 60 and see(o)["scroll"] == see(o, 0)["scroll"], (P(o, 0)["scroll"], P(o)["scroll"])))
V("split with another document", [["open", str(SAMPLES / "report.pdf")], ["menu", "split-view", "Beside sample.pdf"], ["pane"], ["see"]], lambda o: must(P(o)["name"] == "sample.pdf" and see(o)["name"] == "report.pdf", P(o)))
V("split ends when its document closes", [["open", str(SAMPLES / "report.pdf")], ["menu", "split-view", "Beside sample.pdf"], ["hitit", "Close sample.pdf"], ["pane"]], lambda o: must(P(o) is None))
case("split shows changes", [["menu", "split-view", "Side by side"], ["press", "mark-square"], ["drag", 0, [100, 300], [220, 360]], ["pane"]], lambda o, p: must(P(o)["ink"]))

# ---- Look
for t, v in (("Cream", "cream"), ("Soft green", "green"), ("Grey", "grey"), ("Night", "night"), ("As it is", "")): V(f"paper {t}", [["menu", "shade", t], ["see"], ["paperpixel"]], lambda o, v=v: must(see(o)["paper"] == v and (o["filter"] != "none") == bool(v), (see(o)["paper"], o["filter"])))
for t, v in (("Light", "light"), ("Dark", "dark"), ("Like the computer", "")): V(f"theme {t}", [["menu", "theme", t], ["see"]], lambda o, v=v: must(see(o)["scheme"] == v and (v != "dark" or sum(map(int, re.findall(r"\d+", see(o)["back"])[:3])) < 200) and (v != "light" or sum(map(int, re.findall(r"\d+", see(o)["back"])[:3])) > 600), (see(o)["scheme"], see(o)["back"])))
V("ruler", [["press", "ruler"], ["see"], ["press", "ruler"], ["see"]], lambda o: must(see(o, 0)["rulers"] == 2 and see(o)["rulers"] == 0))
V("grid", [["press", "gridlines"], ["see"], ["press", "gridlines"], ["see"]], lambda o: must("gridded" in see(o, 0)["body"] and "gridded" not in see(o)["body"]))
V("magnifier", [["press", "loupe"], ["hover", 0, [100, 258]], ["see"], ["press", "loupe"], ["see"]], lambda o: must(see(o, 0)["glass"] and not see(o)["glass"]))
V("snapshot", [["press", "snapshot"], ["drag", 0, [210, 340], [390, 450]], ["rest"], ["clip"], ["see"]], lambda o: must(near(o["clip"][0] / o["clip"][1], 180 / 110, .03) and o["clip"][2] == [217, 217, 217, 255] and "Copied as a picture" in see(o)["toast"], (o["clip"], see(o)["toast"])))
V("slow scrolling", [["press", "autoscroll"], ["see"], ["pause", 900], ["press", "autoscroll"], ["see"], ["pause", 300], ["see"]], lambda o: must(see(o, 1)["scroll"][1] > see(o, 0)["scroll"][1] + 15 and near(see(o, 1)["scroll"][1], see(o)["scroll"][1], 3), [s["scroll"] for s in o["see"]]))
V("full screen", [["present"], ["see"], ["key", "ArrowRight"], ["see"], ["key", " "], ["key", "ArrowUp"], ["see"], ["key", "Escape"], ["pause", 200], ["see"]], lambda o: must([s["page"] for s in o["see"]][:3] == [0, 1, 1] and "present" in see(o, 0)["body"] and "present" not in see(o)["body"], [(s["page"], s["body"]) for s in o["see"]]))
V("full screen turned by the mouse", [["present"], ["hitit", ".view"], ["see"], ["hitit", ".view", 0, {"button": "right"}], ["see"], ["key", "Escape"], ["pause", 200]], lambda o: must([s["page"] for s in o["see"]] == [1, 0], [s["page"] for s in o["see"]]))
V("sidebar", [["press", "sidebar"], ["see"], ["press", "sidebar"], ["see"]], lambda o: must((see(o, 0)["side"] is None) != (see(o)["side"] is None)))
V("format panel", [["press", "mark-pen"], ["see"], ["press", "format"], ["see"], ["press", "format"], ["see"]], lambda o: must(["Line width" in s["labels"] for s in o["see"]] == [True, False, True], [s["labels"] for s in o["see"]]))

# ---- The page grid
G = [["press", "pages"], ["rest"]]
def chosen(o, k=-1): return see(o, k)["chosen"]
V("pages chosen by clicks", G + [["hitit", "#grid .thumb", 1], ["see"], ["hitit", "#grid .thumb", 4, {"held": ["Shift"]}], ["see"], ["hitit", "#grid .thumb", 2, {"held": ["Mod"]}], ["see"], ["key", "a", ["Mod"]], ["see"]], lambda o: must([chosen(o, k) for k in range(4)] == [[2], [2, 3, 4, 5], [2, 4, 5], list(range(1, 9))], [chosen(o, k) for k in range(4)]))
V("pages opened by a double click", G + [["hitit", "#grid .thumb", 5, {"clicks": 2}], ["see"]], lambda o: must(see(o)["tool"] == "select" and see(o)["page"] == 5, (see(o)["tool"], see(o)["page"])))
case("pages dragged", G + [["pullit", "#grid .thumb", 0, 2, 1]], lambda o, p: must(sheets(p) == [2, 3, 1, 4, 5, 6, 7, 8], sheets(p)))
case("pages dragged forward", G + [["pullit", "#grid .thumb", 3, 0, 0]], lambda o, p: must(sheets(p) == [4, 1, 2, 3, 5, 6, 7, 8], sheets(p)))
case("pages dragged together", G + [["hitit", "#grid .thumb", 0], ["hitit", "#grid .thumb", 2, {"held": ["Mod"]}], ["pullit", "#grid .thumb", 0, 4, 1]], lambda o, p: must(sheets(p) == [2, 4, 5, 1, 3, 6, 7, 8], sheets(p)))
case("pages moved by key", G + [["hitit", "#grid .thumb", 2], ["key", "ArrowLeft", ["Alt"]]], lambda o, p: must(sheets(p) == [1, 3, 2, 4, 5, 6, 7, 8], sheets(p)))
case("pages deleted by key", G + [["hitit", "#grid .thumb", 2], ["key", "Delete"]], lambda o, p: must(sheets(p) == [1, 2, 4, 5, 6, 7, 8], sheets(p)), toast="1 page deleted")
V("pages all deleted is refused", G + [["key", "a", ["Mod"]], ["hitit", "#grid .thumb", 0], ["key", "a", ["Mod"]], ["key", "Delete"], ["see"]], lambda o: must(see(o)["toast"], "says nothing"))

for t, a in (("Fade", "fade"), ("Slide", "slide"), ("Rise", "rise"), ("Grow", "grow"), ("None", "none")): V(f"page change {t}", [["menu", "effect", t], ["present"], ["key", "ArrowRight"], ["effect"], ["see"], ["key", "Escape"], ["pause", 200]], lambda o, a=a: must(o["effect"] == [a] and see(o)["page"] == 1, o["effect"]))

# ---- Keys
def K(name, key, held, check, before=(), **more): V(f"key {name}", [*before, ["focusview"], ["key", key, held], ["see"]], check, **more)
K("find", "f", ["Mod"], lambda o: must("Find and replace" in (see(o)["side"] or "")))
K("zoom in", "=", ["Mod"], lambda o: must(near(z(o), 125, .2), z(o)), [["press", "zoom-100"]])
K("zoom out", "-", ["Mod"], lambda o: must(near(z(o), 80, .2), z(o)), [["press", "zoom-100"]])
K("actual size", "0", ["Mod"], lambda o: must(near(z(o), 100, .2), z(o)))
K("fit width", "1", ["Mod"], lambda o: must(not near(z(o), 100, .2), z(o)), [["press", "zoom-100"]])
K("fit page", "2", ["Mod"], lambda o: must(see(o)["box"][3] <= see(o)["room"][1], see(o)["box"]), [["press", "zoom-100"]])
K("sidebar", "b", ["Mod"], lambda o: must((see(o, 0)["side"] is None) != (see(o)["side"] is None)), [["see"]])
K("all tools", "a", ["Mod", "Shift"], lambda o: must("All tools" in see(o)["dialog"], see(o)["dialog"][:60]), keepsOpen=True)
K("open", "o", ["Mod"], lambda o: must("Choose files" in see(o)["dialog"], see(o)["dialog"][:60]), keepsOpen=True)
K("save as", "s", ["Mod", "Shift"], lambda o: must("Save as" in see(o)["dialog"], see(o)["dialog"][:60]), keepsOpen=True)
K("escape ends a tool", "Escape", [], lambda o: must(see(o)["tool"] == "select", see(o)["tool"]), [["press", "mark-pen"]])
V("key next tab", [["open", str(SAMPLES / "report.pdf")], ["key", "Tab", ["Mod"]], ["see"], ["key", "Tab", ["Mod", "Shift"]], ["see"]], lambda o: must([see(o, 0)["name"], see(o)["name"]] == ["sample.pdf", "report.pdf"], [see(o, 0)["name"], see(o)["name"]]))
V("key close", [["key", "w", ["Mod"]], ["see"]], lambda o: must(see(o)["tabs"] == ["Start*"], see(o)["tabs"]))
V("tabs by mouse", [["open", str(SAMPLES / "report.pdf")], ["hitit", "#tabs .tab", 1], ["see"], ["hitit", "#tabs .tab", 0], ["see"], ["hitit", "#tabs .tab", 2], ["hitit", "Close report.pdf"], ["see"]], lambda o: must([see(o, 0)["name"], see(o, 1).get("name"), see(o)["tabs"]] == ["sample.pdf", None, ["Start", "sample.pdf*"]], [s["tabs"] for s in o["see"]]))

# ---- Search field and help
SEEK = lambda t: [["hitit", "#seek input"], ["write", t]]
V("search puts the tool with that very name first", [["seekall"]], lambda o: must(o["seekall"][0] > 150 and not o["seekall"][1], o["seekall"]))
V("search: pen is the pen", SEEK("pen") + [["key", "Enter"], ["see"]], lambda o: must(see(o)["status_hint"] == "Draw on the page.", see(o)["status_hint"]))
V("search finds a tool that has a menu", SEEK("edit objects") + [["key", "Enter"], ["hitit", ".menu:popover-open:not(.seek-list) button", 1], ["see"]], lambda o: must(see(o)["tool"] == "edit", see(o)["tool"]))
V("search a tool", SEEK("watermark") + [["key", "Enter"], ["see"]], lambda o: must("Watermark" in see(o)["dialog"], see(o)["dialog"][:80]), keepsOpen=True)
V("search with arrow keys", SEEK("rotate") + [["key", "ArrowDown"], ["key", "Escape"], ["see"]], lambda o: must(see(o)["dialog"] == ""))
V("search begins anew after Esc", SEEK("rotate") + [["key", "Escape"], ["pause", 250]] + SEEK("Sheet 4") + [["hitit", "Find “Sheet 4” in the document"], ["pause", 300], ["see"]], lambda o: must("1 of 1" in see(o)["side"], see(o)["side"]))
V("search words of the document", SEEK("Sheet 4") + [["hitit", "Find “Sheet 4” in the document"], ["pause", 300], ["see"]], lambda o: must("1 of 1" in see(o)["side"] and see(o)["page"] == 3, (see(o)["side"], see(o)["page"])))
V("all tools", [["press", "tools"], ["dialog", "All tools"], ["write", "crop"], ["key", "Enter"], ["rest"], ["see"]], lambda o: must(see(o)["tool"] == "crop", see(o)["tool"]))
V("shortcuts", [["press", "shortcuts"], ["dialog", "Keyboard shortcuts"], ["read"], ["shut"]], lambda o: must("Fit width" in o["read"][0]))
V("about", [["press", "about"], ["dialog", "About Quillfold"], ["read"], ["shut"]], lambda o: must("open-source" in o["read"][0]))
for n, to in ((1, "#ribbon"), (5, "#ribbon"), (5, "#tabs")): V(f"page {n + 1} dragged out to {to}", G + [["pullout", "#grid .thumb", n, to], ["hitit", "#grid .thumb", 4], ["see"]], lambda o: must(see(o)["chosen"] == [5], see(o)["chosen"]))

# ---- Reading aloud, with voices of our own
A = lambda o, k=-1: o["spoken"][k]
WORDS = "Plain words on this sheet stay as they are."
ALOUD = [["voices"], ["press", "speak"], ["spoken"]]
def said(o, k=-1): return [t for t, *_ in A(o, k)["said"]]
def marked(o, k, x, y, w): m = A(o, k)["marks"]; must(len(m) == 1 and near(m[0][0], x, 3) and m[0][1] < y < m[0][1] + m[0][3] and near(m[0][2], w, 6), m)
V("aloud from this page", [["goto", 2], *ALOUD, ["finish"], ["spoken"]], lambda o: (must(said(o, 0) == ["Sheet 3"] and said(o) == ["Sheet 3", WORDS], said(o)), must(A(o)["page"] == 2 and A(o)["talking"]), marked(o, -1, 72, 204, 206)))
V("aloud on to the next page", ALOUD + [["finish", 2], ["spoken"]], lambda o: must(said(o) == ["Sheet 1", WORDS, "Sheet 2"] and A(o)["page"] == 1, (said(o), A(o)["page"])))
V("aloud to the end", [["goto", 7], *ALOUD, ["finish", 2], ["spoken"]], lambda o: must(said(o) == ["Sheet 8", WORDS] and A(o)["bar"] is None and not A(o)["marks"], A(o)))
V("aloud a selection", [["voices"], ["drag", 0, [73, 259], [164, 259]], ["press", "speak"], ["spoken"], ["finish"], ["spoken"]], lambda o: (must(said(o) == ["Plain words on this"] and A(o)["bar"] is None, A(o)), marked(o, 0, 72, 259, 92)))
V("aloud pause and go on", ALOUD + [["finish"], ["hitit", ".speaker >> Pause"], ["spoken"], ["hitit", ".speaker >> Go on"], ["spoken"]],
  lambda o: must(not A(o, 1)["talking"] and A(o, 1)["marks"] and A(o)["talking"] and said(o) == ["Sheet 1", WORDS, WORDS], o["spoken"]))
V("aloud back and forward", ALOUD + [["hitit", ".speaker >> Next sentence"], ["spoken"], ["hitit", ".speaker >> Sentence before"], ["spoken"], ["hitit", ".speaker >> Sentence before"], ["spoken"]],
  lambda o: must(said(o) == ["Sheet 1", WORDS, "Sheet 1", "Sheet 1"], said(o)))
V("aloud stopped", ALOUD + [["hitit", ".speaker >> Stop reading"], ["spoken"]], lambda o: must(not A(o)["talking"] and A(o)["bar"] is None and not A(o)["marks"], A(o)))
V("aloud stopped by its button", ALOUD + [["press", "speak"], ["spoken"]], lambda o: must(not A(o)["talking"] and A(o)["bar"] is None, A(o)))
for how in ("mute", "broken"): V(f"aloud with a {how} voice", [["voices", how], ["press", "speak"], ["spoken"], ["see"]], lambda o: must(len(said(o)) == 1 and A(o)["bar"] is None and "could not read" in see(o)["toast"], (A(o), see(o)["toast"])))
case("aloud stops when the page is changed", ALOUD + [["press", "mark-square"], ["drag", 0, [100, 500], [220, 560]], ["spoken"]], lambda o, p: must(not A(o)["talking"] and A(o)["bar"] is None, A(o)))
V("aloud faster", ALOUD + [["setit", ".speaker input", "2"], ["spoken"]], lambda o: must(A(o)["said"][-1] == ["Sheet 1", "Ada", 2], A(o)["said"]))
V("aloud with another voice", ALOUD + [["setit", ".speaker select", "Bruno"], ["spoken"]], lambda o: must(A(o)["said"][-1][:2] == ["Sheet 1", "Bruno"] and A(o)["said"][0][1] == "Ada" and A(o)["voices"] == ["Bruno", "Ada"], A(o)))
main()
