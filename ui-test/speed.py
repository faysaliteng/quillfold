"""How smooth editing is: what the window does for each picture while someone types or drags, and how soon a caret follows a click."""
from common import *

FRESH = sys.argv[1:] == []
OUT.mkdir(parents=True, exist_ok=True)
WORDS = "Every line of this page is filled with words so that the program has much to do when one of them changes and all others follow".split()

def dense(path, columns, size, lead, para):
    """A page full of small text, in paragraphs of so many lines."""
    w = pypdf.PdfWriter(); p = w.add_blank_page(612, 792); ops = [b"0.5 w"]; n = 0; wide = (612 - 60 - 14 * (columns - 1)) / columns
    font = w._add_object(DictionaryObject({N("/Type"): N("/Font"), N("/Subtype"): N("/Type1"), N("/BaseFont"): N("/Times-Roman")}))
    for c in range(columns):
        x, y, row = 30 + c * (wide + 14), 760, 0
        while y > 34:
            line = ""
            while len(line) * size * 0.43 < wide - 5 * size: line += WORDS[(n * 7 + n // 5) % len(WORDS)] + " "; n += 1
            ops.append(f"BT /F1 {size} Tf {x:.1f} {y:.1f} Td ({line.strip()}) Tj ET".encode()); row += 1
            y -= lead + (lead * 0.7 if row % para == 0 else 0)
    # Some drawings too, as in a real paper.
    for k in range(60): ops.append(f"{30 + k * 9} 22 6 6 re S".encode())
    ops.append(b"0.8 0.3 0.2 rg 400 6 90 14 re f")
    s = DecodedStreamObject(); s.set_data(b"\n".join(ops)); p[N("/Contents")] = w._add_object(s); p[N("/Resources")] = DictionaryObject({N("/Font"): DictionaryObject({N("/F1"): font})}); w.write(path)
if FRESH:
    dense(OUT / "dense.pdf", 2, 7, 8, 6)
    dense(OUT / "long.pdf", 1, 11, 13, 40)
E_ = [["press", "edit-all"], ["rest"]]
TYPED = "a few more words in the middle of all this, "

# A picture every 16 ms is smooth. Slow machines and a busy computer get more room, but nobody should have to wait.
def summary(s): return sorted(f["ms"] for f in s["frames"])
def smooth(most, usual):
    def f(o, p):
        for s in o["speed"]:
            ms = summary(s); worst = max(s["frames"], key=lambda f: f["ms"])
            print(f"    {o['name']}: {len(ms)} pictures, half within {ms[len(ms) // 2]:.1f} ms, nine of ten within {ms[len(ms) * 9 // 10]:.1f}, at most {ms[-1]:.1f}")
            if os.environ.get("SPEED"): print("       ", worst)
            must(len(ms) >= 20, f"only {len(ms)} pictures"); must(ms[len(ms) // 2] <= usual, f"usually {ms[len(ms) // 2]:.1f} ms"); must(ms[len(ms) * 9 // 10] <= most, f"often {ms[len(ms) * 9 // 10]:.1f} ms")
    return f
# The quickest of the clicks tells what the program itself needs. The others also wait for whatever else the computer is doing.
def soon(most):
    def f(o, p):
        for all_ in o["opened"]: print(f"    {o['name']}: the caret came after {', '.join(f'{v:.0f}' for v in all_)} ms"); must(min(all_) <= most, all_)
    return f
GIVE_UP = [["key", "Escape"]]
FILES_ = {"report.pdf": [200, 112], "quartz.pdf": [150, 45], "form.pdf": [200, 104], "garden.pdf": [200, 336], "long.pdf": [200, 300], "dense.pdf": [140, 300]}
if (HERE.parent.parent.parent / "latex.pdf").exists():
    if FRESH: shutil.copy(HERE.parent.parent.parent / "latex.pdf", OUT / "latex.pdf")
    FILES_["latex.pdf"] = [300, 80]
for f_, at_ in FILES_.items():
    n_ = f_[:-4]
    case(f"typing [{n_}]", E_ + [["edtap", 0, at_], ["speedtype", TYPED]] + GIVE_UP, smooth(16, 10), file=f_)
    case(f"the caret after a click [{n_}]", E_ + [["speedopen", 0, at_]] + GIVE_UP, soon(100), file=f_)
    case(f"dragging an open text [{n_}]", E_ + [["edtap", 0, at_], ["speeddrag", ".ed-frame .grip.n", [90, 60]]] + GIVE_UP, smooth(16, 10), file=f_)
    case(f"sizing an open text [{n_}]", E_ + [["edtap", 0, at_], ["speeddrag", ".ed-frame .wknob.east", [-120, 0]]] + GIVE_UP, smooth(16, 10), file=f_)
for f_, at_ in {"dense.pdf": [440, 779], "pictures.pdf": [150, 150]}.items():
    n_ = f_[:-4]
    case(f"dragging an object [{n_}]", E_ + [["tap", 0, at_], ["speeddrag", ".pick", [120, 90]]], smooth(16, 10), file=f_)
    case(f"sizing an object [{n_}]", E_ + [["tap", 0, at_], ["speeddrag", ".pick [data-grab=se]", [70, 60]]], smooth(16, 10), file=f_)

if __name__ == "__main__": main()
