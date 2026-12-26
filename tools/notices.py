#!/usr/bin/env python3
"""Writes THIRD-PARTY.md: the licence of every library and data set built into Kalka Engine.

usage: python3 tools/notices.py EXTRA_DIR
EXTRA_DIR holds the texts that crates do not ship: skia.txt, chromium.txt, icu.txt, budoux.txt,
<crate>.txt for crates without a licence file, and hypher/patterns/ (sources of the hyphenation data).
"""
import json, pathlib, re, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
extra = pathlib.Path(sys.argv[1])


def run(*a):
    return subprocess.run(a, cwd=root, check=True, capture_output=True, text=True).stdout


meta = {(p["name"], p["version"]): p for p in json.loads(run("cargo", "metadata", "--format-version", "1"))["packages"]}
used = set()
for l in run("cargo", "tree", "-e", "normal", "--target", "all", "--prefix", "none", "-f", "{p}").splitlines():
    n, v = l.split()[:2]
    if n != "kalka-engine":
        used.add((n, v.lstrip("v")))


def pick(names):
    """One text is enough when a crate lets us choose; MIT first, since that is our own licence."""
    for w in ("mit", "bsd", "zlib", "0bsd", "unicode"):
        m = [n for n in names if w in n.name.lower()]
        if m:
            return m
    return names


texts, rows = {}, []
for n, v in sorted(used):
    p = meta[(n, v)]
    d = pathlib.Path(p["manifest_path"]).parent
    f = [x for x in sorted(d.iterdir()) if x.is_file() and re.search("licen|copying|notice|copyright", x.name, re.I)]
    keep = f if " AND " in p["license"] else pick(f) + [x for x in f if "notice" in x.name.lower() or x.name == "COPYRIGHT"]
    keep = list(dict.fromkeys(keep)) or [extra / f"{n}.txt"]
    rows.append(f"| [{n}]({p['repository']}) | {v} | {p['license']} |")
    for x in keep:
        texts.setdefault(x.read_text("utf-8", "replace").strip(), []).append(f"{n} {v}")

hyph = []
for f in sorted((extra / "hypher/patterns").glob("*.tex")):
    t = f.read_text("utf-8", "replace")[:9000]
    c = re.search(r"copyright \(c\)[^\n]*", t, re.I)
    names = re.findall(r"name:\s*(LPPL|MIT(?:/X11)?|MPL|LGPL|GPL|Unlicence|BSD[^\n]*)\s*\n", t)
    if f.name in ("hyph-ca.tex",):
        names = ["LPPL"]
    if f.name == "hyph-cs-sojka.tex":
        names = ["MIT"]
    lic = " or ".join(dict.fromkeys(names)) or "permissive, text in the file"
    who = c.group(0) if c else ""
    hyph.append(f"| {f.name} | {who.replace('|', '')} | {lic} |")

o = ["# Third-party notices", "",
     "Kalka Engine is under the MIT licence (see `LICENSE`). It is built with the libraries and data below, each under its own licence. Written by `tools/notices.py`.", "",
     "## Libraries", "", "| Library | Version | Licence |", "| --- | --- | --- |", *rows, "",
     "## Data", "",
     "- `src/quotes.rs`: quotation marks per language, from Unicode CLDR (Unicode licence).",
     "- `src/phrase.txt`: Japanese phrase model by the BudouX project (Apache 2.0), as distributed with ICU (Unicode licence), converted to a compact text file.",
     "- `src/hyph/en-us.txt` and `src/hyph/en-gb.txt`: English hyphenation patterns, from the [hyph-utf8](https://www.hyphenation.org/tex) package. American: Copyright (C) 1990, 2004, 2005 Gerard D.C. Kuiken (permissive). British: Copyright (C) 1992, 1996, 2005, 2016 Dominik Wujastyk, Graham Toal (MIT). The copyright and licence texts are kept at the top of each file.",
     "- Hyphenation patterns, from the [hyph-utf8](https://www.hyphenation.org/tex) package, built into the `hypher` library:", "",
     "| File | Copyright | Licence |", "| --- | --- | --- |", *hyph, "",
     "## Behaviour modelled on other projects", "",
     "Kalka Engine aims to draw the same pixels as Chromium. Its drawing, layout and default styles are our own Rust code, written from the web standards, from measurements of Chromium's output, and from reading parts of the Skia, Blink and ICU sources. Their licences are reproduced below.", "",
     "## Licence texts", ""]
for name, f in (("Skia", "skia"), ("Chromium (Blink)", "chromium"), ("ICU and Unicode CLDR data", "icu"), ("BudouX", "budoux")):
    texts.setdefault((extra / f"{f}.txt").read_text("utf-8").strip(), []).insert(0, name)
for t, who in sorted(texts.items(), key=lambda x: x[1][0].lower()):
    o += ["### " + ", ".join(dict.fromkeys(who)), "", "````text", t, "````", ""]
(root / "THIRD-PARTY.md").write_text("\n".join(o), "utf-8")
print(len(rows), "libraries,", len(texts), "texts")
