"""The Python package gives the same numbers as the Rust engine, bit for bit.

No tolerance is needed: both run the same machine code on the same input, and doubles cross into Python
unchanged. A Python float holds every 32-bit float of the engine exactly.
"""

import math
import struct

import pytest
from conftest import TRACE

import gekkzero
from gekkzero import SCENARIOS, CapabilityTier, Engine, IntegrityState, NavMode


def f64(value):
    return format(struct.unpack("<Q", struct.pack("<d", value))[0], "x")


def f32(value):
    packed = struct.pack("<f", value)
    assert struct.unpack("<f", packed)[0] == value
    return format(struct.unpack("<I", packed)[0], "x")


def bits(s):
    """The fields of a solution in the order of tests/reference.rs."""
    place = [s.lat_deg, s.lon_deg, s.alt_ellipsoid_m, s.alt_msl_m]
    if not s.has_position:
        # The one deliberate difference: the engine says 0, 0 where it has no position.
        assert all(math.isnan(v) for v in place)
        place = [0.0] * 4
    covariance = [v for row in s.cov_enu_m2 for v in row]
    floats = [*s.vel_enu_mps, s.yaw_enu_rad, s.bearing_true_deg, s.yaw_std_rad, s.hpl_m, s.vpl_m]
    floats += [s.integrity_confidence, s.spoof_score]
    integers = [s.mono_ns, s.utc_ns or 0, s.integrity, s.nav_mode, s.capability_tier, s.hpl_is_overbound]
    integers += [s.continuity_break, s.fault_reasons, s.context_flags, s.observability_mask]
    return [*map(f64, place + covariance), *map(f32, floats), *(format(int(v), "x") for v in integers)]


def assert_same(solutions, expected):
    assert len(solutions) == len(expected)
    for i, (solution, line) in enumerate(zip(solutions, expected, strict=True)):
        assert bits(solution) == line, f"solution {i}"


def live(events, tier):
    engine = Engine(tier)
    solutions = []
    for event in events:
        engine.push(event)
        solutions.append(engine.step(event.mono_ns))
    solutions.append(engine.flush(solutions[-1].mono_ns))
    return engine, solutions


@pytest.mark.parametrize("name", SCENARIOS.values())
@pytest.mark.parametrize(("seed", "tier"), [(42, CapabilityTier.RAW_GNSS), (7, CapabilityTier.PVT_ONLY)])
def test_scenario(reference, name, seed, tier):
    score, solutions, folder = reference("scenario", name, seed, int(tier))
    result = gekkzero.simulate(name, seed=seed, capability_tier=tier)
    s = result.score
    optional = ["-" if v is None else f64(v) for v in (s.tunnel_exit_err_m, s.spoof_ttd_s)]
    assert score == [
        str(s.samples),
        f64(s.ate_2d_rmse_m),
        f64(s.ate_2d_max_m),
        *optional,
        str(s.false_confirmed_spoofs),
        str(int(s.saw_jammed_denied)),
        str(int(s.saw_multipath_degraded)),
        str(s.overbound_samples),
        str(s.hpl_violations),
        str(s.vpl_violations),
        s.digest_hex,
    ]
    assert_same(result.solutions, solutions)
    # The file was written by Rust.
    events = gekkzero.read_events(folder / f"{name}-{seed}.mcap")
    assert list(map(repr, events)) == list(map(repr, result.events))


@pytest.mark.parametrize("name", ["tunnel", "teleport_spoof", "slow_spoof", "city_app_suspended"])
def test_replay_and_live_engine(reference, name, tmp_path):
    path = tmp_path / "drive.mcap"
    events = gekkzero.simulate(name).events
    assert gekkzero.write_mcap(path, events) == len(events)
    for tier in (CapabilityTier.PVT_ONLY, CapabilityTier.RAW_GNSS):
        (refused, dropped), solutions, _ = reference("replay", path, int(tier))
        result = gekkzero.replay(path, capability_tier=tier)
        assert (str(result.refused), str(result.dropped)) == (refused, dropped)
        assert_same(result.solutions, solutions)

    # The last tier again, one event at a time.
    (refused, dropped), solutions, _ = reference("live", path, int(tier))
    engine, stepped = live(events, tier)
    assert (str(engine.refused), str(engine.dropped)) == (refused, dropped)
    assert_same(stepped, solutions)
    assert bits(engine.last_solution) == solutions[-1]


def test_recorded_fixture(reference):
    if not TRACE.exists():
        pytest.skip("needs a checkout of the repository")
    events = gekkzero.read_events(TRACE)
    assert len(events) == 7
    for tier in CapabilityTier:
        counts, solutions, _ = reference("replay", TRACE, int(tier))
        result = gekkzero.replay(TRACE, capability_tier=tier)
        assert [str(result.refused), str(result.dropped)] == counts
        assert_same(result.solutions, solutions)


def test_refused_and_dropped_events_are_counted_alike(reference, jsonl):
    imu = '{"Imu":{"mono_ns":%d,"accel_mps2":[0.0,0.0,%s],"gyro_rad_s":[0,0,0]}}\n'
    baro = '{"Baro":{"mono_ns":%d,"pressure_pa":%s}}\n'
    lines = [imu % (10**9 + i * 10**7, "null" if i % 50 == 7 else "9.8") for i in range(300)]
    lines.insert(100, baro % (2 * 10**9, "1013.25"))  # hPa instead of Pa
    lines.insert(150, baro % (10**12, "101325"))  # another clock
    path = jsonl(*lines)
    (refused, dropped), solutions, _ = reference("replay", path, 0)
    assert (refused, dropped) == ("7", "1")
    result = gekkzero.replay(path)
    assert (result.refused, result.dropped) == (7, 1)
    assert_same(result.solutions, solutions)


def test_benchmark_of_the_command_line(cli):
    """The same scorecard as the released program, which is built with another panic strategy."""
    rows = {}
    for line in cli("bench").splitlines()[3:]:
        name, *cells = line.split()
        rows[name] = cells
    assert set(rows) == set(SCENARIOS.values())
    for name, (rmse, maximum, exit_m, ttd_s, false_alarms, _, _, digest, hpl, vpl) in rows.items():
        s = gekkzero.simulate(name).score
        assert digest == s.digest_hex
        assert (rmse, maximum) == (f"{s.ate_2d_rmse_m:.2f}", f"{s.ate_2d_max_m:.2f}")
        assert exit_m == ("-" if s.tunnel_exit_err_m is None else f"{s.tunnel_exit_err_m:.1f}")
        assert ttd_s == ("-" if s.spoof_ttd_s is None else f"{s.spoof_ttd_s:.1f}")
        assert false_alarms == str(s.false_confirmed_spoofs)
        assert hpl == f"{s.hpl_violations}/{s.overbound_samples}"
        assert vpl == f"{s.vpl_violations}/{s.overbound_samples}"


def test_tier_inference_of_the_command_line(cli, tmp_path):
    names = {"PvtOnly": CapabilityTier.PVT_ONLY, "RawGnss": CapabilityTier.RAW_GNSS}
    events = gekkzero.simulate("highway").events
    without_raw = [e for e in events if not isinstance(e, gekkzero.RawGnssSummary)]
    for kept, expected in ((events, "RawGnss"), (without_raw, "PvtOnly")):
        path = tmp_path / f"{expected}.mcap"
        gekkzero.write_mcap(path, kept)
        assert f"CapabilityTier::{expected}" in cli("replay", path)
        assert gekkzero.replay(path).capability_tier == names[expected]


def test_errors_are_those_of_the_scorer():
    for name in SCENARIOS:
        result = gekkzero.simulate(name)
        errors = result.horizontal_errors_m
        assert len(errors) == len(result.solutions) == result.score.samples
        # hypot and sqrt(x*x + y*y) may differ in the last bit.
        assert max(errors) == pytest.approx(result.score.ate_2d_max_m, rel=1e-14)
        rmse = math.sqrt(math.fsum(e * e for e in errors) / len(errors))
        assert rmse == pytest.approx(result.score.ate_2d_rmse_m, rel=1e-14)


def test_enums_match_the_solutions_of_an_outage():
    solutions = gekkzero.simulate("tunnel").solutions
    states = {s.integrity for s in solutions}
    assert {IntegrityState.NOMINAL, IntegrityState.JAMMED_DENIED} <= states
    assert {NavMode.GNSS_AIDED, NavMode.DEAD_RECKONING_TUNNEL} <= {s.nav_mode for s in solutions}
