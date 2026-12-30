import io
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

import check_python_release as check

VERSION = "9.9.9"
METADATA = "\n".join(
    [
        "Metadata-Version: 2.4",
        "Name: gekkzero",
        f"Version: {VERSION}",
        "License-Expression: Apache-2.0 OR MIT",
        *(f"License-File: {name}" for name in check.LICENSES),
        "Requires-Dist: numpy>=1.26 ; extra == 'numpy'",
        "",
    ]
)


class Distributions(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def wheel(self, metadata=METADATA, **extra):
        path = self.folder / f"gekkzero-{VERSION}-cp311-abi3-macosx_11_0_arm64.whl"
        info = f"gekkzero-{VERSION}.dist-info"
        files = {
            f"gekkzero/{p.name}": "" for p in (check.PACKAGE / "src/gekkzero").glob("*.py*") if p.is_file()
        }
        files |= {
            "gekkzero/py.typed": "",
            "gekkzero/_native.abi3.so": "",
            f"{info}/WHEEL": "",
            f"{info}/RECORD": "",
        }
        files |= {f"{info}/licenses/{name}": "" for name in check.LICENSES}
        with zipfile.ZipFile(path, "w") as wheel:
            for name, text in {**files, f"{info}/METADATA": metadata, **extra}.items():
                wheel.writestr(name, text)
        return list(check.check_wheel(path, VERSION))

    def source(self, *extra):
        path = self.folder / f"gekkzero-{VERSION}.tar.gz"
        names = ["pyproject.toml", "python/Cargo.toml", "python/Cargo.lock", *check.LICENSES, *extra]
        names += [f"crates/{crate}/Cargo.toml" for crate in check.CRATES]
        with tarfile.open(path, "w:gz") as archive:
            for name, text in {**dict.fromkeys(names, ""), "PKG-INFO": METADATA}.items():
                member = tarfile.TarInfo(f"gekkzero-{VERSION}/{name}")
                member.size = len(text)
                archive.addfile(member, io.BytesIO(text.encode()))
        return list(check.check_source(path, VERSION))

    def test_good_files_pass(self):
        self.assertEqual(self.wheel(), [])
        self.assertEqual(self.source(), [])

    def test_stray_files_are_found(self):
        self.assertIn("drive.mcap does not belong here", self.wheel(**{"drive.mcap": ""})[0])
        self.assertIn("trace-1.jsonl.gz does not belong here", self.source("python/trace-1.jsonl.gz")[0])

    def test_paths_of_the_builder_are_found(self):
        native = {"gekkzero/_native.abi3.so": "x/Users/someone/.cargo/registry"}
        self.assertIn("contains a path", self.wheel(**native)[0])

    def test_wrong_metadata_is_found(self):
        self.assertIn("requires other packages", self.wheel(METADATA.replace(" ; extra == 'numpy'", ""))[0])
        self.assertIn("license files", self.wheel(METADATA.replace("License-File: NOTICE\n", ""))[0])

    def test_an_incomplete_set_is_found(self):
        self.source()
        problems = list(check.check_distributions(self.folder, VERSION))
        self.assertEqual(len(problems), len(check.WHEELS))


class Release(unittest.TestCase):
    def test_the_repository_is_consistent(self):
        self.assertEqual(list(check.check_sources(*check.versions())), [])

    def test_another_version_is_refused(self):
        version, _ = check.versions()
        self.assertIn(
            f"python/Cargo.toml has version {version}, not 0.0.1", check.check_final(version, "0.0.1")
        )


if __name__ == "__main__":
    unittest.main()
