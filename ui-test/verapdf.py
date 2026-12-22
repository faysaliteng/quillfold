"""Lets veraPDF, the independent judge for PDF/A, look at files that Quillfold has written.

    python3 ui-test/verapdf.py FOLDER [PATH OF verapdf]

FOLDER has one folder for each level (a1b, a2b, a2u, a3b) with files that have to pass, and may have `not-a2b` with files
that must not: a judge who lets everything pass proves nothing. An engine test writes such a folder:

    ARCHIVE_SAMPLES=tmp/judge cargo test --profile checks --workspace --test archive samples

The answer is 0 if veraPDF agrees with every folder, 1 if not, and 3 if veraPDF is not on this computer."""
import collections, os, shutil, subprocess, sys, xml.etree.ElementTree as ET
from pathlib import Path

LEVELS = {"a1b": "1b", "a2b": "2b", "a2u": "2u", "a3b": "3b"}

def program(given):
    names = [given] if given else [os.environ.get("VERAPDF"), shutil.which("verapdf"), str(Path.home() / "verapdf" / "verapdf"), str(Path.home() / "verapdf" / "verapdf.bat")]
    return next((n for n in names if n and Path(n).is_file()), None)

def judge(exe, folder, flavour):
    """The verdict on each file: None if it keeps the rules, or a list of what it breaks."""
    files = sorted(p.name for p in folder.glob("*.pdf"))
    if not files: sys.exit(f"There are no files in {folder}.")
    o = subprocess.run([exe, "--flavour", flavour, "--format", "xml", "--maxfailuresdisplayed", "3", *(str(folder / f) for f in files)], capture_output=True)
    try: report = ET.fromstring(o.stdout)
    except ET.ParseError: sys.exit(f"veraPDF gave no report for {folder}: {o.stderr.decode(errors='replace')[-2000:]}")
    out = {}
    for job in report.iter("job"):
        name = Path(job.findtext("item/name", "").replace("\\", "/")).name
        said = job.find("validationReport")
        if said is None:
            out[name] = ["it could not be judged: " + " ".join("".join(job.itertext()).split())[-300:]]
        elif said.get("isCompliant") == "true":
            out[name] = None
        else:
            broken = [r for r in said.iter("rule") if r.get("status") == "failed"]
            out[name] = [f"{r.get('clause')} test {r.get('testNumber')} ({r.get('failedChecks')} times): {r.findtext('description', '')[:300]}\n        at {r.findtext('check/context', '')[-220:]}" + (f"\n        {m}" if (m := r.findtext("check/errorMessage")) else "") for r in broken] or ["it does not comply, but no rule is named"]
    # A file that is missing in the report was not judged.
    for f in files: out.setdefault(f, ["veraPDF says nothing about it"])
    return out

def main():
    if len(sys.argv) < 2: sys.exit(__doc__)
    root = Path(sys.argv[1]); exe = program(sys.argv[2] if len(sys.argv) > 2 else None)
    if not exe:
        print("veraPDF is not on this computer, so these files are not judged.")
        sys.exit(3)
    print(subprocess.run([exe, "--version"], capture_output=True, text=True).stdout.strip())
    bad, rules, judged = 0, collections.Counter(), 0
    for level, flavour in LEVELS.items():
        if not (root / level).is_dir(): continue
        verdicts = judge(exe, root / level, flavour)
        judged += len(verdicts)
        wrong = {n: v for n, v in verdicts.items() if v}
        bad += len(wrong)
        print(f"PDF/A-{flavour}: {len(verdicts) - len(wrong)} of {len(verdicts)} files pass")
        for n, v in sorted(wrong.items()):
            print(f"  {n}")
            for line in v: print(f"    {line}"); rules[(flavour, line.split(" (")[0])] += 1
    if not judged: sys.exit(f"There is nothing to judge in {root}.")
    if (root / "not-a2b").is_dir():
        for n, v in sorted(judge(exe, root / "not-a2b", "2b").items()):
            if not v: bad += 1; print(f"{n} passes, but it was never made for PDF/A")
    if rules: print("Rules by the number of files: " + ", ".join(f"{f} {r}: {k}" for (f, r), k in rules.most_common()))
    print("veraPDF agrees." if not bad else f"veraPDF does not agree about {bad} files.")
    sys.exit(1 if bad else 0)

if __name__ == "__main__": main()
