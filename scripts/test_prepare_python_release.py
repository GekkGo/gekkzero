import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

import check_python_release as check
import prepare_python_release as prepare

CARGO = '[package]\nversion = "0.1.0"\n[package.metadata.engine-release]\nversion = "1.0.0"\ncommit = "{}"\n'


class Prepare(unittest.TestCase):
    """A repository of its own: the engine is released, then changes, and python/ changes too."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name, "repository")
        self.out = Path(temporary.name, "out")
        self.write("Cargo.toml", '[workspace.package]\nversion = "1.0.0"\n')
        self.write("crates/engine.rs", "released\n")
        self.write("python/binding.py", "old\n")
        self.git("init", "-q")
        self.commit()
        self.release = self.git("rev-parse", "HEAD")
        self.git("tag", "v1.0.0")
        self.write("crates/engine.rs", "changed\n")
        self.write("crates/added.rs", "added\n")
        self.write("python/binding.py", "new\n")
        self.pin(self.release)
        for name, value in (("ROOT", self.root), ("PACKAGE", self.root / "python")):
            patcher = mock.patch.object(check, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        patcher = mock.patch.object(check, "versions", lambda: ("0.1.0", "1.0.0"))
        patcher.start()
        self.addCleanup(patcher.stop)

    def git(self, *args):
        command = ["git", "-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"]
        command += ["-c", "tag.gpgsign=false", "-c", "core.autocrlf=false", *args]
        return subprocess.check_output(command, cwd=self.root, text=True).strip()

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode())

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "c")

    def pin(self, commit):
        self.write("python/Cargo.toml", CARGO.format(commit))
        self.commit()

    def test_engine_of_the_release_with_python_of_head(self):
        self.assertEqual(prepare.prepare(self.out), self.release)
        self.assertEqual((self.out / "crates/engine.rs").read_text(), "released\n")
        self.assertFalse((self.out / "crates/added.rs").exists())
        self.assertEqual((self.out / "python/binding.py").read_text(), "new\n")

    def test_a_pin_that_is_not_the_tag(self):
        self.pin("0" * 40)
        for allow in (False, True):
            with self.assertRaisesRegex(SystemExit, "pins"):
                prepare.prepare(self.out, allow)

    def test_an_unreleased_engine(self):
        with mock.patch.object(check, "versions", lambda: ("0.1.0", "1.1.0")):
            with self.assertRaisesRegex(SystemExit, "release the engine first"):
                prepare.prepare(self.out)
            self.assertNotEqual(prepare.prepare(self.out, allow_unreleased=True), self.release)
        self.assertEqual((self.out / "crates/engine.rs").read_text(), "changed\n")

    def test_any_other_file_is_refused(self):
        prepare.prepare(self.out)
        expected = check.blobs("HEAD", "python")
        with self.assertRaisesRegex(SystemExit, "differ from Git"):
            prepare.compare(self.out, expected)
        with self.assertRaises(FileExistsError):
            prepare.prepare(self.out)


class EngineFiles(unittest.TestCase):
    """What the source distribution may hold in place of a file of the release."""

    manifest = b'[package]\nname = "a"\n[dependencies]\nlibm = "1"\n'

    def accepts(self, archived, name="crates/a/Cargo.toml"):
        with mock.patch.object(check, "git", lambda *args: self.manifest):
            return check.check_engine_file(archived, check.blob_id(self.manifest), name)

    def test_only_the_readme_line_of_maturin_may_differ(self):
        self.assertTrue(self.accepts(self.manifest))
        self.assertTrue(self.accepts(self.manifest.replace(b'"a"\n', b'"a"\nreadme = "README.md"\n')))
        self.assertFalse(self.accepts(self.manifest.replace(b'libm = "1"', b'libm = "2"')))
        self.assertFalse(self.accepts(self.manifest + b"x", "crates/a/src/lib.rs"))
        self.assertFalse(check.check_engine_file(b"", None, "crates/a/src/added.rs"))


class Pin(unittest.TestCase):
    def test_the_pin_is_a_full_commit(self):
        manifest = tomllib.loads((check.PACKAGE / "Cargo.toml").read_text("utf-8"))
        pin = manifest["package"]["metadata"]["engine-release"]
        self.assertRegex(pin["commit"], r"^[0-9a-f]{40}$")


if __name__ == "__main__":
    unittest.main()
