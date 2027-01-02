"""The code in the README and the examples has to run."""

import csv
import json
import re
import runpy
import subprocess
import sys
from pathlib import Path

import pytest

import gekkzero

ROOT = Path(__file__).parents[1]
EXAMPLES = sorted((ROOT / "examples").glob("*.py"))


def test_readme(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    gekkzero.write_mcap("drive.mcap", gekkzero.simulate("teleport_spoof").events)
    blocks = re.findall(r"^```python\n(.*?)^```", (ROOT / "README.md").read_text("utf-8"), re.S | re.M)
    assert len(blocks) == 5
    names = {}
    for block in blocks:
        exec(compile(block, "README.md", "exec"), names)
    out = capsys.readouterr().out
    # What the text says about the tunnel.
    states = [str(c.solution.integrity) for c in gekkzero.integrity_changes(names["drive"].solutions)]
    assert states == ["NOMINAL", "JAMMED_DENIED", "RECOVERY_ACQUISITION", "NOMINAL"]
    assert names["solution"].has_position and "CONFIRMED_SPOOF" in out


@pytest.mark.parametrize("path", EXAMPLES, ids=lambda p: p.stem)
def test_example(path, tmp_path, monkeypatch, capsys):
    arguments = []
    if path.stem.startswith("plot"):
        pytest.importorskip("matplotlib")
        arguments = ["plot.png"]  # a file instead of a window
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(sys, "argv", [str(path), *arguments])
    runpy.run_path(str(path), run_name="__main__")
    assert capsys.readouterr().out or (tmp_path / "plot.png").stat().st_size > 0


def test_integrity_csv_matches_console(tmp_path, monkeypatch, capsys):
    script = str(ROOT / "examples/evaluate_integrity.py")
    monkeypatch.setattr(sys, "argv", [script, str(tmp_path)])
    runpy.run_path(script, run_name="__main__")
    totals = {}
    for line in capsys.readouterr().out.splitlines():
        fields = line.split()
        if len(fields) == 8 and fields[-1] == "m":
            totals[fields[0]] = [int(value) for value in fields[2:6]]
    with open(tmp_path / "integrity.csv", newline="", encoding="utf-8") as file:
        rows = list(csv.DictReader(file))
    assert len(totals) == 6 and len(rows) == 30
    assert {row["provenance"] for row in rows} == {"synthetic"}
    assert {row["engine_version"] for row in rows} == {gekkzero.ENGINE_VERSION}
    for drive, printed in totals.items():
        group = [row for row in rows if row["drive"] == drive]
        keys = ("samples", "alarms", "outside_radius", "nominal_outside_radius")
        assert [sum(int(row[key]) for row in group) for key in keys] == printed
    # A second run must refuse to overwrite the file.
    with pytest.raises(SystemExit, match="already exists"):
        runpy.run_path(script, run_name="__main__")


@pytest.mark.skipif(sys.version_info[:2] != (3, 13), reason="signatures print differently elsewhere")
def test_api_reference():
    subprocess.run([sys.executable, ROOT / "docs/generate_api.py", "--check"], check=True)


def test_notebook(monkeypatch, capsys):
    pytest.importorskip("matplotlib").use("agg")
    monkeypatch.setattr("matplotlib.pyplot.show", lambda: None)
    notebook = json.loads((ROOT / "examples/tunnel.ipynb").read_text("utf-8"))
    code = [cell for cell in notebook["cells"] if cell["cell_type"] == "code"]
    assert not any(cell["outputs"] for cell in code), "clear the output before committing"
    names = {}
    for cell in code:
        exec(compile("".join(cell["source"]), "tunnel.ipynb", "exec"), names)
    assert "RECOVERY_ACQUISITION" in capsys.readouterr().out
