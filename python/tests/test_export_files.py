"""Check the files a user gets from the synthetic export example."""

import csv
import hashlib
import json
import subprocess
import sys
from pathlib import Path

import pytest

import gekkzero

EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "export_results.py"


@pytest.fixture(scope="module")
def export(tmp_path_factory):
    folder = tmp_path_factory.mktemp("positions")
    subprocess.run([sys.executable, str(EXAMPLE), str(folder)], check=True, cwd=folder)
    replay = gekkzero.replay(folder / "recording.mcap")
    return folder, replay.solutions[::100]


def test_export_files(export):
    folder, sampled = export
    with (folder / "positions.csv").open(encoding="utf-8", newline="") as stream:
        reader = csv.DictReader(stream, strict=True)
        assert reader.fieldnames == list(sampled[0].to_dict())
        rows = list(reader)
    assert len(rows) == len(sampled)
    assert all(None not in row and None not in row.values() for row in rows)
    assert [row["mono_ns"] for row in rows] == [str(s.mono_ns) for s in sampled]

    origin = json.loads((folder / "positions.json").read_text(encoding="utf-8"))
    assert origin["data"] == "simulated"
    assert origin["seed"] == 7
    assert origin["recording_sha256"] == hashlib.sha256((folder / "recording.mcap").read_bytes()).hexdigest()
    assert origin["gekkzero"] == gekkzero.__version__
    assert origin["engine"] == gekkzero.ENGINE_VERSION
    assert origin["engine_commit"] == gekkzero.ENGINE_COMMIT


def test_position_cells_match_replay(export, tmp_path):
    """Optional full-cell check. Install rowfox==0.7.8 to enable it."""
    pytest.importorskip("rowfox", minversion="0.7.8")
    from rowfox import core

    folder, sampled = export
    # Match csv.writer's text representation, including None, bool and NaN.
    expected = [
        {key: "" if value is None else str(value) for key, value in s.to_dict().items()} for s in sampled
    ]
    source = tmp_path / "replayed.json"
    source.write_text(json.dumps(expected), encoding="utf-8")
    report = core.compare_files(source, folder / "positions.csv", "mono_ns", [])
    assert report["status"] == "PASS", report["findings"]
