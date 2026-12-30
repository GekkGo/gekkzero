#!/usr/bin/env python3
"""Collect the licenses of the code that is compiled into the Python wheels.

  python_third_party.py           write python/THIRD-PARTY-LICENSES.txt
  python_third_party.py --check   fail if that file is out of date

Needs only Python 3.11 and Cargo. Versions are left out, so that most updates change nothing.
"""

import json
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent / "python"
OUTPUT = PACKAGE / "THIRD-PARTY-LICENSES.txt"
HEADER = """\
The wheels of gekkzero contain compiled code of the projects below, besides GekkZero itself.
Where a project offers several licenses, the text of the one used here is given.
Written by scripts/python_third_party.py.
"""
# C libraries inside of Rust crates.
BUNDLED = {"lz4-sys": ("LZ4", "liblz4/lib/LICENSE"), "zstd-sys": ("Zstandard", "zstd/LICENSE")}
MIT = """\
Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""


def cargo(*args):
    return subprocess.check_output(["cargo", *args, "--locked"], cwd=PACKAGE, text=True)


def linked():
    """The packages whose code ends up in a wheel: neither build scripts nor macros."""
    tree = cargo("tree", "-e", "normal,no-proc-macro", "--target", "all", "--prefix", "none", "-f", "{p}")
    names = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    for p in json.loads(cargo("metadata", "--format-version", "1"))["packages"]:
        if p["source"] and (p["name"], "v" + p["version"]) in names:
            yield p


def texts(p):
    folder = Path(p["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.name.upper().startswith(("LICENSE", "COPYING"))]
    if "MIT" in p["license"].replace("/", " ").split() and " AND " not in p["license"]:
        files = [f for f in files if f.stem.upper().endswith("MIT")] or files
    if not files:
        if p["license"] != "MIT":
            sys.exit(f"{p['name']} has no license file and is not under MIT")
        return [f"Copyright (c) {', '.join(p['authors']) or 'the authors of ' + p['name']}\n\n{MIT}"]
    return [f.read_text("utf-8") for f in files]


def collect():
    # The standard library is in every Rust program.
    found = {f"Copyright (c) The Rust Project Contributors\n\n{MIT}": ["the Rust standard library"]}
    for p in linked():
        entries = [(p["name"], text) for text in texts(p)]
        if p["name"] in BUNDLED:
            name, file = BUNDLED[p["name"]]
            entries.append((name, (Path(p["manifest_path"]).parent / file).read_text("utf-8")))
        for name, text in entries:
            text = "\n".join(line.rstrip() for line in text.strip().splitlines()) + "\n"
            users = found.setdefault(text, [])
            if name not in users:
                users.append(name)
    line = "=" * 80
    parts = [f"{line}\n{', '.join(sorted(names))}\n{line}\n\n{text}" for text, names in found.items()]
    return "\n".join([HEADER, *sorted(parts)])


def main():
    text = collect()
    if sys.argv[1:] == ["--check"]:
        if not OUTPUT.exists() or OUTPUT.read_text("utf-8") != text:
            sys.exit(f"{OUTPUT.name} is out of date: run scripts/python_third_party.py")
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        OUTPUT.write_text(text, "utf-8")


if __name__ == "__main__":
    main()
