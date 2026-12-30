import copy
import csv
import itertools
import math
import subprocess
import sys

import pytest

import gekkzero
from gekkzero import IntegrityState, Solutions, integrity_changes, simulate


@pytest.fixture(scope="module")
def drive():
    return simulate("tunnel")


@pytest.fixture(scope="module")
def result(drive):
    return gekkzero.replay(drive.events)


def same(a, b):
    return a == b or (a != a and b != b)


def test_sequence(result):
    solutions = result.solutions
    assert isinstance(solutions, Solutions)
    assert solutions[-1].mono_ns == solutions[len(solutions) - 1].mono_ns
    assert [s.mono_ns for s in solutions[10:0:-4]] == [solutions[i].mono_ns for i in (10, 6, 2)]
    assert sum(1 for _ in solutions) == len(solutions)
    with pytest.raises(IndexError):
        solutions[len(solutions)]


def test_records(result, tmp_path):
    records = result.to_records()
    assert len(records) == len(result.solutions)
    assert list(records[0]) == [name for name, _ in Solutions._columns()]
    assert math.isnan(records[0]["lat_deg"]) and records[0]["utc_ns"] is None
    assert records[-1]["lat_deg"] == result.solutions[-1].lat_deg
    assert {type(v) for v in records[-1].values()} <= {int, float, bool, str}
    with open(tmp_path / "drive.csv", "w", newline="") as f:
        writer = csv.DictWriter(f, records[0])
        writer.writeheader()
        writer.writerows(result.iter_records())


def test_columns_hold_the_same_values(result):
    part = result.solutions[::50]
    records = [s.to_dict() for s in part]
    for name, code in Solutions._columns():
        column = memoryview(part._column_bytes(name)).cast(code).tolist()
        expected = [r[name] for r in records]
        if name in ("integrity", "nav_mode"):
            expected = [int(getattr(s, name)) for s in part]
        elif name == "utc_ns":
            expected = [v or 0 for v in expected]
        assert len(column) == len(expected)
        assert all(map(same, column, expected)), name
    with pytest.raises(KeyError):
        part._column_bytes("nothing")
    assert part[:0]._column_bytes("lat_deg") == b""


def test_numpy(result):
    numpy = pytest.importorskip("numpy")
    arrays = result.to_numpy()
    assert {len(a) for a in arrays.values()} == {len(result.solutions)}
    assert arrays["mono_ns"].dtype == numpy.uint64 and arrays["has_position"].dtype == bool
    assert arrays["hpl_m"].dtype == numpy.float32
    last = result.solutions[-1]
    assert arrays["lat_deg"][-1] == last.lat_deg
    assert arrays["integrity"][-1] == last.integrity
    with pytest.raises(ValueError):
        arrays["lat_deg"][0] = 1.0


def test_dataframe(result):
    pytest.importorskip("pandas")
    frame = result.to_dataframe()
    assert len(frame) == len(result.solutions)
    assert frame["integrity"].iloc[-1] == result.solutions[-1].integrity.name
    outage = frame[frame["integrity"] == "JAMMED_DENIED"]
    assert outage["hpl_m"].max() > frame["hpl_m"].iloc[1000]


def test_numpy_input():
    numpy = pytest.importorskip("numpy")
    sample = gekkzero.ImuSample(numpy.uint64(5), numpy.array([0, 0, 9.8]), numpy.zeros(3, "f4"))
    assert sample.accel_mps2 == (0.0, 0.0, 9.8) and sample.mono_ns == 5


def test_outage(drive):
    """GNSS, an outage, dead reckoning, and GNSS again."""
    assert (drive.fault_start_s, drive.fault_end_s) == (20.0, 80.0)
    at = {round(drive.seconds(s.mono_ns)): s for s in drive.solutions}
    assert at[15].integrity is IntegrityState.NOMINAL
    assert at[70].integrity is IntegrityState.JAMMED_DENIED
    assert at[70].hpl_m > at[30].hpl_m > at[15].hpl_m
    assert at[109].nav_mode is gekkzero.NavMode.GNSS_AIDED
    assert "synthetic" in repr(drive)


def test_simulation_can_be_repeated(drive):
    again, other = simulate("tunnel"), simulate("tunnel", seed=43)
    assert again.score == drive.score
    assert again.to_records() == drive.to_records()
    assert other.score.digest_hex != drive.score.digest_hex
    assert simulate("shindagha_tunnel_60s").score == drive.score


def test_ground_truth(drive):
    assert len(drive.ground_truth) == 111
    # The first point is one step of 10 ms into the drive, at 20 m/s.
    assert drive.ground_truth[0].lat_deg == pytest.approx(25.2, abs=2e-6)
    assert drive.seconds(drive.ground_truth[7].mono_ns) == 7.0


@pytest.mark.parametrize("arguments", [{"scenario": "moon"}, {"capability_tier": "best"}])
def test_unknown_scenario_or_tier(arguments):
    with pytest.raises(ValueError, match="unknown"):
        simulate(**arguments)


@pytest.mark.parametrize("seed", [-1, 2**64])
def test_seed_out_of_range(seed):
    with pytest.raises(OverflowError):
        simulate(seed=seed)


def test_integrity_changes(result):
    changes = integrity_changes(result.solutions)
    assert changes[0].previous is None and changes[0].seconds == 0
    for before, after in itertools.pairwise(changes):
        assert after.previous == before.solution.integrity != after.solution.integrity
    states = [c.solution.integrity for c in changes]
    outage = states.index(IntegrityState.JAMMED_DENIED)
    assert changes[outage].seconds == pytest.approx(21, abs=1.5)
    assert integrity_changes([]) == []


def test_attack_is_noticed():
    result = simulate("teleport_spoof")
    attacked = [s for s in result.solutions if 30 < result.seconds(s.mono_ns) < 50]
    assert all(s.fault_reasons for s in attacked)
    assert not any(s.hpl_is_overbound for s in attacked)
    assert result.score.spoof_ttd_s is not None


def test_results_cannot_be_changed(drive):
    with pytest.raises(AttributeError):
        drive.seed = 1
    assert copy.copy(drive).score == drive.score


def test_basic_use_imports_no_other_package():
    code = (
        "import sys, gekkzero; r = gekkzero.simulate(); r.to_records(); "
        "print([m for m in ('numpy', 'pandas', 'matplotlib') if m in sys.modules])"
    )
    assert subprocess.check_output([sys.executable, "-c", code], text=True).strip() == "[]"


@pytest.mark.parametrize(("method", "module"), [("to_numpy", "numpy"), ("to_dataframe", "pandas")])
def test_missing_extra_is_named(result, monkeypatch, method, module):
    monkeypatch.setitem(sys.modules, module, None)
    with pytest.raises(ImportError, match=rf"gekkzero\[{module}\]"):
        getattr(result, method)()


def test_versions():
    assert gekkzero.__version__
    assert gekkzero.ENGINE_VERSION.count(".") == 2
    assert gekkzero.ENGINE_COMMIT is None or len(gekkzero.ENGINE_COMMIT) == 40


def test_all_names_exist():
    for name in gekkzero.__all__:
        assert getattr(gekkzero, name) is not None or name == "ENGINE_COMMIT"
