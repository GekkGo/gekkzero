import os
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
TRACE = ROOT / "crates/gekkzero-replay/tests/data/events.jsonl"

IMU = '{"Imu":{"mono_ns":%d,"accel_mps2":[0.0,0.0,9.8],"gyro_rad_s":[0.0,0.0,0.0]}}\n'


@pytest.fixture
def jsonl(tmp_path):
    """Writes a recording of the given lines, by default two seconds of a standing phone."""

    def write(*lines, name="drive.jsonl"):
        path = tmp_path / name
        path.write_text("".join(lines or [IMU % (10**9 + i * 10**7) for i in range(200)]), "utf-8")
        return path

    return write


def cargo(*args):
    if shutil.which("cargo") is None or not (ROOT / "crates").is_dir():
        pytest.skip("needs cargo and a checkout of the repository")
    # The programs themselves need no Python, so do not link one.
    command = ["cargo", args[0], "--quiet", "--locked", "--release", *args[1:]]
    environment = {**os.environ, "PYO3_BUILD_EXTENSION_MODULE": "1"}
    subprocess.run(command, cwd=ROOT / "python", env=environment, check=True)


@pytest.fixture(scope="session")
def reference(tmp_path_factory):
    """Runs tests/reference.rs, which calls the Rust engine without Python, and splits its output."""
    cargo("build", "--example", "reference")
    program = ROOT / "python/target/release/examples/reference"
    folder = tmp_path_factory.mktemp("reference")

    def run(*args):
        command = [str(program), *map(str, args)]
        output = subprocess.run(command, cwd=folder, check=True, capture_output=True, text=True).stdout
        first, *solutions = output.splitlines()
        return first.split(), [line.split() for line in solutions], folder

    return run


@pytest.fixture(scope="session")
def cli():
    """The command line tool, built with the engine's own release profile."""
    cargo("build", "--manifest-path", "../Cargo.toml", "-p", "gekkzero-cli")
    program = ROOT / "target/release/gekkzero"

    def run(*args):
        command = [str(program), *map(str, args)]
        return subprocess.run(command, check=True, capture_output=True, encoding="utf-8").stdout

    return run
