#!/usr/bin/env python3
"""Check that the Python package is ready to be published. Needs only Python 3.11.

check_python_release.py                     license copies, versions and changelog
check_python_release.py --version VERSION   also that this version is final and described
check_python_release.py --dist FOLDER       also the wheels and the source distribution in it
check_python_release.py --engine-version    only print the version of the engine in the package

With --dist, the engine sources in the source distribution are compared with the release of the engine.
"""

import argparse
import hashlib
import re
import subprocess
import sys
import tarfile
import tomllib
import zipfile
from email.parser import BytesParser
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "python"
COPIES = ("LICENSE-APACHE", "LICENSE-MIT", "NOTICE")
LICENSES = (*COPIES, "THIRD-PARTY-LICENSES.txt")
WHEELS = {
    "manylinux2014_x86_64.manylinux_2_17_x86_64",
    "manylinux2014_aarch64.manylinux_2_17_aarch64",
    "macosx_11_0_arm64",
    "macosx_10_12_x86_64",
    "win_amd64",
}
# Distributions hold source and text. Anything else is there by mistake.
SOURCE_SUFFIXES = {".rs", ".toml", ".md", ".py", ".pyi", ".ipynb", ".in", ".txt", ".jsonl", ".h"}
SOURCE_NAMES = {*LICENSES, "Cargo.lock", "PKG-INFO", "py.typed", ".gitignore"}
CRATES = {"gekkzero-core", "gekkzero-graph", "gekkzero-anti-spoof", "gekkzero-fusion", "gekkzero-replay"}
MAX_BYTES = 5 * 1024 * 1024


def versions():
    manifest = tomllib.loads((PACKAGE / "Cargo.toml").read_text("utf-8"))
    lock = tomllib.loads((PACKAGE / "Cargo.lock").read_text("utf-8"))
    engines = {p["version"] for p in lock["package"] if p["name"] in CRATES}
    engine = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    if engines != {engine}:
        sys.exit(
            f"python/Cargo.lock has engine {engines}, not {engine}: run cargo update --workspace in python/"
        )
    return manifest["package"]["version"], engine


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def released_engine(engine):
    """The commit of the release of this engine version, which python/Cargo.toml pins. None if it pins another."""
    manifest = tomllib.loads((PACKAGE / "Cargo.toml").read_text("utf-8"))
    pin = manifest["package"].get("metadata", {}).get("engine-release", {})
    if pin.get("version") != engine:
        return None
    tag = f"refs/tags/v{engine}"
    if subprocess.run(
        ["git", "rev-parse", "--quiet", "--verify", tag], cwd=ROOT, capture_output=True
    ).returncode:
        git("fetch", "--quiet", "--depth", "1", "origin", f"{tag}:{tag}")
    commit = git("rev-parse", f"{tag}^{{commit}}").decode().strip()
    if commit != pin.get("commit"):
        sys.exit(f"the tag v{engine} is at {commit}, but python/Cargo.toml pins {pin.get('commit')}")
    return commit


def blobs(commit, *paths):
    """The files of a commit: path to Git blob."""
    files = {}
    for entry in git("ls-tree", "-r", "-z", "--full-tree", commit, "--", *paths).split(b"\0"):
        if entry:
            info, name = entry.split(b"\t", 1)
            mode, _, blob = info.split()
            if mode not in (b"100644", b"100755"):
                sys.exit(f"{name.decode()} in {commit} is not a regular file")
            files[name.decode()] = blob.decode()
    return files


def blob_id(data):
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def same_manifest(archived, released):
    """maturin writes `readme` into the manifests of a source distribution. Nothing else may differ."""
    parsed = [tomllib.loads(text.decode("utf-8")) for text in (archived, released)]
    for manifest in parsed:
        manifest["package"].pop("readme", None)
    return parsed[0] == parsed[1]


def check_engine_file(archived, blob, name):
    if blob is None:
        return False
    if blob_id(archived) == blob:
        return True
    return name.endswith("/Cargo.toml") and same_manifest(archived, git("cat-file", "blob", blob))


def check_sources(version, engine):
    for name in COPIES:
        if (PACKAGE / name).read_bytes() != (ROOT / name).read_bytes():
            yield f"python/{name} differs from {name}"
    section = re.search(rf"^## \[{re.escape(version)}\] - [^\n]*\n(.*?)(?=^## |\Z)", changelog(), re.M | re.S)
    if not section:
        yield f"python/CHANGELOG.md has no section for {version}"
    elif f"engine {engine}" not in section[1]:
        yield f"python/CHANGELOG.md does not say that {version} contains the engine {engine}"


def check_final(version, wanted):
    if version != wanted:
        yield f"python/Cargo.toml has version {version}, not {wanted}"
    if not re.search(rf"^## \[{re.escape(version)}\] - \d{{4}}-\d\d-\d\d$", changelog(), re.M):
        yield f"python/CHANGELOG.md has no date for {version}"
    if "not on PyPI yet" in (PACKAGE / "README.md").read_text("utf-8"):
        yield "python/README.md still says that the package is not on PyPI, and would be its page there"


def changelog():
    return (PACKAGE / "CHANGELOG.md").read_text("utf-8")


def check_distributions(folder, version, engine_commit=None):
    files = {path.name: path for path in folder.iterdir()}
    source = f"gekkzero-{version}.tar.gz"
    wheels = {f"gekkzero-{version}-cp311-abi3-{platform}.whl" for platform in WHEELS}
    for name in sorted({source, *wheels} - files.keys()):
        yield f"{name} is missing"
    for name in sorted(files.keys() - {source, *wheels}):
        yield f"{name} does not belong here"
    for name, path in sorted(files.items()):
        if path.stat().st_size > MAX_BYTES:
            yield f"{name} is larger than {MAX_BYTES} bytes"
        if name == source:
            yield from check_source(path, version, engine_commit)
        elif name in wheels:
            yield from check_wheel(path, version)


def check_metadata(name, text, version):
    metadata = BytesParser().parsebytes(text)
    if metadata["Name"] != "gekkzero" or metadata["Version"] != version:
        yield f"{name}: metadata of {metadata['Name']} {metadata['Version']}"
    if metadata["License-Expression"] != "Apache-2.0 OR MIT":
        yield f"{name}: no license expression"
    if set(metadata.get_all("License-File", [])) != set(LICENSES):
        yield f"{name}: does not list the license files"
    if any("extra ==" not in d for d in metadata.get_all("Requires-Dist", [])):
        yield f"{name}: requires other packages"


def check_wheel(path, version):
    info = f"gekkzero-{version}.dist-info"
    modules = [p.name for p in (PACKAGE / "src/gekkzero").iterdir() if p.suffix in (".py", ".pyi")]
    native = "gekkzero/_native.pyd" if "-win" in path.name else "gekkzero/_native.abi3.so"
    expected = {*(f"gekkzero/{name}" for name in modules), "gekkzero/py.typed", native}
    expected |= {f"{info}/{name}" for name in ("METADATA", "WHEEL", "RECORD")}
    expected |= {f"{info}/licenses/{name}" for name in LICENSES}
    with zipfile.ZipFile(path) as wheel:
        names = set(wheel.namelist())
        # maturin lists the Rust dependencies here (PEP 770), those of the repository with their folders.
        names -= {name for name in names if name.startswith(f"{info}/sboms/")}
        for name in sorted(expected - names):
            yield f"{path.name}: {name} is missing"
        for name in sorted(names - expected):
            yield f"{path.name}: {name} does not belong here"
        if f"{info}/METADATA" in names:
            yield from check_metadata(path.name, wheel.read(f"{info}/METADATA"), version)
        for name in names:
            if re.search(rb"/Users/|/home/|[A-Z]:\\Users\\", wheel.read(name)):
                yield f"{path.name}: {name} contains a path of the computer that built it"


def check_source(path, version, engine_commit=None):
    top = f"gekkzero-{version}"
    released = blobs(engine_commit, "crates") if engine_commit else None
    with tarfile.open(path) as archive:
        names = set()
        for member in archive:
            name = PurePosixPath(member.name)
            names.add(str(name.relative_to(top)))
            if not (member.isfile() or member.isdir()):
                yield f"{path.name}: {name} is not a regular file"
            elif member.isfile() and name.suffix not in SOURCE_SUFFIXES and name.name not in SOURCE_NAMES:
                yield f"{path.name}: {name} does not belong here"
            elif member.isfile() and released is not None and name.parts[1] == "crates":
                file = str(name.relative_to(top))
                if not check_engine_file(archive.extractfile(member).read(), released.get(file), file):
                    yield f"{path.name}: {name.relative_to(top)} is not the file of the engine release"
        needed = {"PKG-INFO", "pyproject.toml", "python/Cargo.toml", "python/Cargo.lock", *LICENSES}
        needed |= {f"crates/{crate}/Cargo.toml" for crate in CRATES}
        for name in sorted(needed - names):
            yield f"{path.name}: {name} is missing"
        if "PKG-INFO" in names:
            yield from check_metadata(path.name, archive.extractfile(f"{top}/PKG-INFO").read(), version)


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--version")
    parser.add_argument("--dist", type=Path)
    parser.add_argument("--engine-version", action="store_true")
    options = parser.parse_args()
    version, engine = versions()
    if options.engine_version:
        print(engine)
        return
    problems = list(check_sources(version, engine))
    if options.version:
        problems += check_final(version, options.version)
    if options.dist:
        problems += check_distributions(options.dist, version, released_engine(engine))
    if problems:
        sys.exit("\n".join(problems))
    print(f"gekkzero {version} for Python, with the engine {engine}: no problems found")


if __name__ == "__main__":
    main()
