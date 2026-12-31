#!/usr/bin/env python3
"""Collects the licences of everything that is built into the programs in
dist/LICENCES.txt, which goes along with each of them. Refuses licences that
would ask for more than that."""
import json, pathlib, re, subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
FINE = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "MPL-2.0", "Unicode-3.0", "0BSD", "Unlicense",
        "CC0-1.0", "BSL-1.0", "MIT-0", "OFL-1.1", "CDLA-Permissive-2.0", "OpenSSL", "Apache-2.0 WITH LLVM-exception", "NCSA", "bzip2-1.0.6"}
SYSTEMS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu", "aarch64-linux-android"]

used = set()
for system in SYSTEMS:
    package = "denlomail-android" if "android" in system else None
    names = [package] if package else ["denlomail-app", "denlomail", "denlomail-bridge"]
    for name in names:
        tree = subprocess.run(["cargo", "tree", "-p", name, "--target", system, "-e", "normal", "--prefix", "none", "-f", "{p}"],
                              cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True).stdout
        used |= {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}

meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True).stdout)
texts, bad = {}, []
for p in sorted(meta["packages"], key=lambda p: p["name"].lower()):
    if (p["name"], "v" + p["version"]) not in used or p["name"].startswith("denlomail"):
        continue
    said = (p["license"] or "").replace("/", " OR ")
    fine = any(all(part.strip(" ()") in FINE for part in re.split(r"\bAND\b", choice)) for choice in re.split(r"\bOR\b", said))
    if not fine:
        bad.append(f"{p['name']} {p['version']}: {said or 'no licence'}")
    folder = pathlib.Path(p["manifest_path"]).parent
    found = sorted(f for f in folder.iterdir() if f.is_file() and re.match(r"(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)", f.name, re.I))
    for text in {f.read_text(encoding="utf-8", errors="replace").strip() for f in found} or {f"Licence: {said}"}:
        texts.setdefault(text, []).append(f"{p['name']} {p['version']}")
if bad:
    raise SystemExit("These licences have to be looked at first:\n" + "\n".join(bad))

own = [("Instrument Sans (the font)", ROOT / "kit/fonts/OFL-instrument-sans.txt"), ("Lucide (the line drawings)", ROOT / "kit/icons-licence.txt")]
out = [
    "Denlo Mail, Copyright (C) 2026 Dhiva Labs. It is free software under the GNU General Public License,\n"
    "version 3 or later, which is right below. Its code: https://github.com/Dhiva-Labs/DenloMail\n\n"
    "It is built with the work of many people. Their licences follow after that.\n",
    f"{'=' * 72}\nDenlo Mail\n{'=' * 72}\n\n{(ROOT / 'LICENSE').read_text(encoding='utf-8').strip()}\n",
]
for name, path in own:
    out.append(f"{'=' * 72}\n{name}\n{'=' * 72}\n\n{path.read_text(encoding="utf-8").strip()}\n")
for text, names in sorted(texts.items(), key=lambda t: t[1][0].lower()):
    out.append(f"{'=' * 72}\n{', '.join(sorted(set(names)))}\n{'=' * 72}\n\n{text}\n")
(ROOT / "dist").mkdir(exist_ok=True)
(ROOT / "dist/LICENCES.txt").write_text("\n".join(out), encoding="utf-8")
print(f"{len(used)} parts, {len(texts)} texts, {(ROOT / 'dist/LICENCES.txt').stat().st_size // 1000} KB")
