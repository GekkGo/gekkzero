#!/usr/bin/env python3
"""Put together the sources that the Python package is built from. Needs Python 3.11 and Git.

prepare_python_release.py FOLDER                     the engine release, with python/ of this commit
prepare_python_release.py FOLDER --allow-unreleased  the same, or this commit as it is while the
                                                     engine that python/ uses is not released (CI only)

The engine comes from the commit of its release tag, which python/Cargo.toml pins. Everything else of the
engine's repository comes from there too. Only python/ comes from the commit that is checked out. Every
file in FOLDER is compared with Git, and the commit of the engine is printed.
"""

import argparse
import io
import os
import sys
import tarfile
from pathlib import Path

import check_python_release as check

FOLDER = "python"


def export(commit, folder, *paths):
    # Without these options, Git on Windows would write other line endings than those of the commit.
    archive = check.git("-c", "core.autocrlf=false", "-c", "core.eol=lf", "archive", commit, "--", *paths)
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(folder, filter="data")


def compare(folder, expected):
    """Fail unless `folder` holds exactly the files of `expected`, a dict of path to Git blob."""
    found = {}
    for top, _, names in os.walk(folder):
        for name in names:
            path = Path(top, name)
            found[path.relative_to(folder).as_posix()] = check.blob_id(path.read_bytes())
    wrong = sorted(name for name in found.keys() | expected.keys() if found.get(name) != expected.get(name))
    if wrong:
        sys.exit("the prepared sources differ from Git:\n" + "\n".join(wrong))


def prepare(folder, allow_unreleased=False):
    _, engine = check.versions()
    head = check.git("rev-parse", "HEAD").decode().strip()
    released = check.released_engine(engine)
    if released is None and not allow_unreleased:
        sys.exit(
            f"python/Cargo.toml pins no commit of the engine {engine}: release the engine first, "
            "then set package.metadata.engine-release"
        )
    # Refuses a folder that exists: nothing of an earlier run may remain.
    folder.mkdir(parents=True)
    if released is None:
        export(head, folder)
        expected = check.blobs(head)
    else:
        export(released, folder, ".", f":(exclude){FOLDER}")
        export(head, folder, FOLDER)
        expected = {k: v for k, v in check.blobs(released).items() if not k.startswith(f"{FOLDER}/")}
        expected |= check.blobs(head, FOLDER)
    compare(folder, expected)
    engine_commit = released or head
    print(
        f"engine {engine} from {engine_commit}{'' if released else ' (NOT RELEASED)'}, {FOLDER}/ from {head}",
        file=sys.stderr,
    )
    return engine_commit


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("folder", type=Path)
    parser.add_argument("--allow-unreleased", action="store_true")
    options = parser.parse_args()
    print(prepare(options.folder, options.allow_unreleased))


if __name__ == "__main__":
    main()
