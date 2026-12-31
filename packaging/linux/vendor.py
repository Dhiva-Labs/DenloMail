#!/usr/bin/env python3
"""Puts the crates that the Linux programs need into <folder>/vendor. Of all
others only the description stays, because cargo wants to see that: this leaves
out several hundred megabytes for Windows, Android and macOS."""
import json, pathlib, shutil, subprocess, sys, tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
folder = pathlib.Path(sys.argv[1]).resolve()

needed = set()
for system in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"):
    tree = subprocess.run(
        ["cargo", "tree", "--locked", "-p", "denlomail-app", "-p", "denlomail", "-p", "denlomail-bridge", "--target", system,
         "-e", "normal,build", "--prefix", "none", "-f", "{p}"], cwd=folder, capture_output=True, text=True, check=True).stdout
    needed |= {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}

subprocess.run(["cargo", "vendor", "--quiet", "--locked", "--versioned-dirs", "vendor"],
               cwd=folder, stdout=subprocess.DEVNULL, check=True)
(folder / ".cargo").mkdir(exist_ok=True)
(folder / ".cargo/config.toml").write_text('''[source.crates-io]
replace-with = "packed"

[source.packed]
directory = "vendor"
''')


def toml(value):
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{json.dumps(k)} = {toml(v)}" for k, v in value.items()) + " }"
    if isinstance(value, list):
        return "[" + ", ".join(map(toml, value)) + "]"
    return json.dumps(value, ensure_ascii=False)


left_out = 0
for crate in sorted((folder / "vendor").iterdir()):
    manifest = tomllib.loads((crate / "Cargo.toml").read_text())
    about = manifest["package"]
    if (about["name"], "v" + about["version"]) in needed:
        continue
    left_out += 1
    # What cargo compares with Cargo.lock, and nothing that names a file.
    kept = {"package": {k: v for k, v in about.items() if k in ("name", "version", "edition", "license", "repository")}}
    kept |= {k: v for k, v in manifest.items() if k in ("features", "dependencies", "dev-dependencies", "build-dependencies", "target")}
    text = "".join(f"{k} = {toml(v)}\n" for k, v in kept.items())
    package = json.loads((crate / ".cargo-checksum.json").read_text())["package"]
    shutil.rmtree(crate)
    (crate / "src").mkdir(parents=True)
    (crate / "src/lib.rs").write_text("")
    (crate / "Cargo.toml").write_text(text)
    (crate / ".cargo-checksum.json").write_text(json.dumps({"files": {}, "package": package}))
print(f"{len(needed)} crates are needed, {left_out} are left out")
