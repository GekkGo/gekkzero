"""The benchmark comparison writes a JSON report, also when a digest differs or the engine fails.

The engine is replaced by a stub, so the test needs neither the native package nor a matching engine version.
"""

import importlib.util
import json
import sys
import types
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / "examples/reproduce_benchmark.py"
OBSERVED = "1111111111111111"


def make_stub(simulate):
    stub = types.ModuleType("gekkzero")
    stub.__version__ = "0.0.0-test"
    stub.ENGINE_VERSION = "0.3.1"
    stub.ENGINE_COMMIT = None
    stub.simulate = simulate
    return stub


def load_script(monkeypatch, simulate):
    monkeypatch.setitem(sys.modules, "gekkzero", make_stub(simulate))
    spec = importlib.util.spec_from_file_location("reproduce_benchmark", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def fake_result(digest):
    return types.SimpleNamespace(score=types.SimpleNamespace(digest_hex=digest))


def test_report_survives_forced_mismatch(tmp_path, monkeypatch):
    calls = []

    def simulate(name, *, seed, capability_tier):
        calls.append((name, seed, capability_tier))
        return fake_result(OBSERVED)

    script = load_script(monkeypatch, simulate)
    wrong = "0000000000000000"
    monkeypatch.setattr(script, "RUST", {"clean_highway": wrong})
    report_path = tmp_path / "report.json"

    with pytest.raises(SystemExit, match="1 of 1 drives differ from the Rust program"):
        script.main(["--report", str(report_path)])

    assert calls == [("clean_highway", 42, "raw-gnss")]
    report = json.loads(report_path.read_text("utf-8"))
    assert report["ok"] is False
    assert report["seed"] == 42
    assert report["tier"] == "raw-gnss"
    assert report["reference_engine_version"] == script.ENGINE
    assert report["platform"]["python"]
    [drive] = report["drives"]
    assert drive["scenario"] == "clean_highway"
    assert drive["expected_digest"] == wrong
    assert drive["observed_digest"] == OBSERVED
    assert drive["match"] is False


def test_report_survives_engine_error(tmp_path, monkeypatch):
    def simulate(name, *, seed, capability_tier):
        raise RuntimeError("engine boom")

    script = load_script(monkeypatch, simulate)
    monkeypatch.setattr(script, "RUST", {"clean_highway": "0000000000000000"})
    report_path = tmp_path / "report.json"

    with pytest.raises(SystemExit, match="simulate failed for clean_highway: engine boom"):
        script.main(["--report", str(report_path)])

    report = json.loads(report_path.read_text("utf-8"))
    assert report["ok"] is False
    assert "engine boom" in report["problem"]
    assert report["drives"] == []
