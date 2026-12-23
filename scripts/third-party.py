#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.txt: the licences of everything that is shipped inside the app.

Run it after changing dependencies or the PDFium version (node scripts/get-pdfium.mjs first).
"""
import json, pathlib, subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGETS = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc"]
NAMES = ("license", "licence", "copying", "notice", "unlicense")

crates = {}
for target in TARGETS:
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target], cwd=ROOT))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo, seen = list(meta["workspace_members"]), set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        # What is only needed for building or testing is not shipped.
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
        if packages[i]["source"]:
            crates[(packages[i]["name"], packages[i]["version"])] = packages[i]

texts = {}
def add(text, who):
    texts.setdefault("\n".join(line.rstrip() for line in text.strip().splitlines()), []).append(who)

missing = []
for (name, version), p in sorted(crates.items()):
    folder = pathlib.Path(p["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(NAMES)]
    who = f"{name} {version} ({p['license'] or 'see text'}) {p['repository'] or ''}".strip()
    for f in files:
        add(f.read_text(errors="replace"), who)
    if not files:
        missing.append(f"{who}, by {', '.join(a.split(' <')[0] for a in p['authors']) or 'its authors'}")

out = ["Quillfold contains the software listed here. Thank you to everyone who wrote it.", ""]
def section(title, body):
    out.extend(["=" * 80, title, "=" * 80, "", body, ""])

vendor = ROOT / "vendor"
section("PDFium (https://pdfium.googlesource.com/pdfium/), built by https://github.com/bblanchon/pdfium-binaries", (vendor / "pdfium-binaries-LICENSE").read_text().strip())
for f in sorted((vendor / "pdfium-licenses").rglob("*")):
    if f.is_file():
        section(f"Part of PDFium: {f.name}", f.read_text(errors="replace").strip())
section("The table of PDF417 code words, from the Rust package pdf417 0.2.1 (https://crates.io/crates/pdf417)", (ROOT / "engine/src/pdf417.LICENSE").read_text().strip())
section("Universal 3D Sample Software (https://github.com/ningfei/u3d), used for the reader of 3D models", (ROOT / "engine/src/u3d.LICENSE").read_text().strip())
for text, who in sorted(texts.items(), key=lambda x: x[1]):
    section("\n".join(sorted(set(who))), text)
if missing:
    section("Rust packages published without a licence file, under the licence named here", "\n".join(missing))
(ROOT / "THIRD-PARTY-LICENSES.txt").write_text("\n".join(out), encoding="utf-8")
print(f"{len(crates)} packages, {len(missing)} without a licence file")
for name, p in sorted((k[0], p["license"]) for k, p in crates.items()):
    if not p or not any(x in p for x in ("MIT", "Apache", "BSD", "ISC", "Zlib", "Unlicense", "0BSD", "Unicode", "CC0")):
        print("  check:", name, p)
