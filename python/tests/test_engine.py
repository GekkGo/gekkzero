import math
import threading

import pytest

import gekkzero
from gekkzero import BaroSample, CapabilityTier, Engine, GnssFix, ImuSample, IntegrityState, NavMode

S = 10**9
AT_REST = {"accel_mps2": (0.0, 0.0, 9.8), "gyro_rad_s": (0.0, 0.0, 0.0)}


def standing(engine, start=S, seconds=3):
    """A phone that lies still, with one fix per second. Returns the last solution."""
    for i in range(seconds * 100):
        t = start + i * S // 100
        assert engine.push_imu(t, **AT_REST)
        if i % 100 == 0:
            fix = {"h_acc_m": 3.0, "v_acc_m": 5.0, "vel_enu_mps": (0, 0, 0), "speed_acc_mps": 0.3}
            assert engine.push_gnss(t, 25.2, 55.27, -17.2, utc_ns=t + 1766650000 * S, **fix)
        solution = engine.step(t)
    return solution


def test_a_new_engine_has_no_position():
    engine = Engine()
    assert engine.last_solution is None
    s = engine.step(S)
    assert not s.has_position
    assert (s.integrity, s.nav_mode) == (IntegrityState.UNINIT, NavMode.INITIALIZING)
    assert all(math.isnan(v) for v in (s.lat_deg, s.lon_deg, s.alt_ellipsoid_m, s.alt_msl_m))
    assert s.utc_ns is None
    assert "no position" in repr(s)


def test_position_of_a_standing_phone():
    engine = Engine()
    s = standing(engine)
    assert s.has_position and s.mono_ns == engine.last_solution.mono_ns == 3990 * 10**6
    assert s.lat_deg == pytest.approx(25.2, abs=1e-6)
    assert s.lon_deg == pytest.approx(55.27, abs=1e-6)
    assert s.utc_ns == s.mono_ns + 1766650000 * S
    assert s.integrity is IntegrityState.NOMINAL
    assert s.capability_tier is CapabilityTier.PVT_ONLY
    assert not s.hpl_is_overbound
    assert 0 < s.hpl_m < 50
    assert engine.refused == engine.dropped == 0
    # The last 60 ms still wait.
    assert engine.waiting == 6
    engine.flush(s.mono_ns)
    assert engine.waiting == 0


def test_without_gnss_the_radius_grows():
    engine = Engine()
    before = standing(engine)
    for i in range(1000):
        t = 4 * S + i * S // 100
        engine.push_imu(t, **AT_REST)
        after = engine.step(t)
    assert after.integrity is IntegrityState.JAMMED_DENIED
    assert after.hpl_m > before.hpl_m


def test_solutions_are_immutable():
    s = Engine().step(S)
    with pytest.raises(AttributeError):
        s.lat_deg = 1.0
    with pytest.raises(AttributeError):
        Engine().capability_tier = CapabilityTier.RAW_GNSS


def test_reset_keeps_the_configuration():
    engine = Engine("raw-gnss")
    first = standing(engine)
    engine.push_baro(4 * S, 1013.25)
    engine.reset()
    assert engine.last_solution is None
    assert engine.refused == engine.waiting == 0
    again = standing(engine)
    assert again.to_dict() == first.to_dict()
    assert again.capability_tier is engine.capability_tier is CapabilityTier.RAW_GNSS


def test_clock_that_goes_back_starts_afresh():
    engine = Engine()
    standing(engine, start=1000 * S)
    s = engine.step(S)
    assert not s.has_position


@pytest.mark.parametrize(
    "push",
    [
        lambda e: e.push_gnss(S, 91.0, 55.0, 0.0, h_acc_m=3.0),
        lambda e: e.push_gnss(S, 25.0, 361.0, 0.0, h_acc_m=3.0),
        lambda e: e.push_gnss(S, math.nan, 55.0, 0.0, h_acc_m=3.0),
        lambda e: e.push_gnss(S, 25.0, 55.0, math.inf, h_acc_m=3.0),
        lambda e: e.push_gnss(S, 25.0, 55.0, 0.0, h_acc_m=-1.0),
        lambda e: e.push_imu(S, (0.0, 0.0, math.nan), (0.0, 0.0, 0.0)),
        lambda e: e.push_imu(S, (0.0, 0.0, 9.8), (0.0, math.inf, 0.0)),
        lambda e: e.push_baro(S, 1013.25),
        lambda e: e.push_speed(S, math.nan, std_mps=1.0),
        lambda e: e.push(gekkzero.CoarseAnchor(S, -100.0, 0.0, 500.0)),
    ],
)
def test_impossible_values_are_refused_and_counted(push):
    engine = Engine()
    assert push(engine) is False
    assert engine.refused == 1
    assert engine.waiting == 0
    assert standing(engine).has_position


@pytest.mark.parametrize(
    ("error", "call"),
    [
        (TypeError, lambda e: e.push_imu(1.5, (0, 0, 0), (0, 0, 0))),
        (TypeError, lambda e: e.push_imu("1", (0, 0, 0), (0, 0, 0))),
        (TypeError, lambda e: e.push_imu(S, None, (0, 0, 0))),
        (TypeError, lambda e: e.push_imu(S, "abc", (0, 0, 0))),
        (TypeError, lambda e: e.push_gnss(S, None, 55.0, 0.0, h_acc_m=3.0)),
        (TypeError, lambda e: e.push_gnss(S, 25.0, 55.0, 0.0)),  # the accuracy must be given or None
        (TypeError, lambda e: e.push({"mono_ns": S})),
        (TypeError, lambda e: e.step(None)),
        (OverflowError, lambda e: e.push_imu(-1, (0, 0, 0), (0, 0, 0))),
        (OverflowError, lambda e: e.push_imu(2**64, (0, 0, 0), (0, 0, 0))),
        (OverflowError, lambda e: e.step(-1)),
        (ValueError, lambda e: e.push_imu(S, (0, 0), (0, 0, 0))),
        (ValueError, lambda e: e.push_imu(S, (0, 0, 0), (0, 0, 0, 0))),
        (ValueError, lambda e: e.push_gnss(S, 25.0, 55.0, 0.0, h_acc_m=3.0, speed_acc_mps=1.0)),
    ],
)
def test_wrong_arguments_raise_and_change_nothing(error, call):
    engine = Engine()
    with pytest.raises(error):
        call(engine)
    assert engine.refused == engine.waiting == 0


def test_endless_vector_is_an_error():
    def zeros():
        while True:
            yield 0.0

    with pytest.raises(ValueError, match="three numbers"):
        Engine().push_imu(S, zeros(), (0, 0, 0))


def test_errors_inside_an_iterable_arrive_unchanged():
    def broken():
        yield 0.0
        raise KeyError("sensor")

    with pytest.raises(KeyError):
        Engine().push_imu(S, broken(), (0, 0, 0))


@pytest.mark.parametrize("tier", ["raw", "", 3, -1, "RAW GNSS"])
def test_unknown_tier(tier):
    with pytest.raises(ValueError, match=r"[Tt]ier"):
        Engine(tier)


def test_names_of_tiers():
    for name in ("pvt-only", "raw-gnss", "multi-ant"):
        assert Engine(name).capability_tier is Engine(name.upper().replace("-", "_")).capability_tier
    assert Engine("MULTI_ANT_OR_OSNMA").capability_tier is CapabilityTier.MULTI_ANT_OR_OSNMA


@pytest.mark.parametrize("mount", [(0, 0, 0, 0), (1, 1, 0, 0), (math.nan, 0, 0, 0), (1, 0, 0), "wxyz"])
def test_invalid_mount(mount):
    with pytest.raises((ValueError, TypeError)):
        Engine(mount=mount)


def test_reorder_window():
    engine = Engine(reorder_window_ns=0, mount=[1.0, 0.0, 0.0, 0.0])
    engine.push_imu(S, **AT_REST)
    engine.step(S)
    assert engine.waiting == 0


def test_late_samples_give_the_same_result():
    events = [ImuSample(S + i * S // 100, **AT_REST) for i in range(300)]
    fixes = [GnssFix(S + i * S, 25.2, 55.27, 0.0, h_acc_m=3.0) for i in range(3)]

    def run(order):
        engine = Engine()
        for e in fixes[:1] + order[:4] + fixes[1:2] + order[4:] + fixes[2:]:
            engine.push(e)
            if engine.waiting > 200:
                engine.step(max(S, e.mono_ns))
        return engine.flush(4 * S).to_dict()

    swapped = events.copy()
    swapped[10], swapped[13] = swapped[13], swapped[10]
    assert run(events) == run(swapped)


def test_at_most_256_events_wait():
    engine = Engine()
    for i in range(300):
        assert engine.push_imu(S + i, **AT_REST)
    assert (engine.waiting, engine.dropped) == (256, 44)


def test_extreme_times_do_not_crash():
    engine = Engine()
    for t in (0, 2**64 - 1, 1, 2**63, 2**64 - 1, 0):
        engine.push_imu(t, **AT_REST)
        engine.push_gnss(t, 25.2, 55.27, 0.0, h_acc_m=3.0, utc_ns=2**64 - 1)
        engine.step(t)
        engine.flush(t)


def test_unknown_values_stay_unknown():
    fix = GnssFix(S, 25.2, 55.27, 0.0, h_acc_m=None)
    assert fix.h_acc_m is fix.v_acc_m is fix.vel_enu_mps is fix.speed_acc_mps is fix.utc_ns is None
    assert ImuSample(S, **AT_REST).die_temp_c is None
    baro = BaroSample(S, 101325.0)
    assert baro.ambient_temp_c is baro.relative_humidity_pct is None


def test_repr_of_events_can_be_evaluated():
    for event in gekkzero.simulate("jammer").events[:3000:7]:
        assert repr(eval(repr(event), vars(gekkzero))) == repr(event)


@pytest.mark.parametrize("field", [{"band_id": 4}, {"osnma_status": 3}])
def test_raw_gnss_limits(field):
    with pytest.raises(ValueError):
        gekkzero.RawGnssSummary(S, median_cn0_resid_dbhz=0, cn0_mad_dbhz=4, sv_count=9, **field)


def test_engines_in_threads_are_independent():
    expected = standing(Engine()).to_dict()
    found = []
    threads = [threading.Thread(target=lambda: found.append(standing(Engine()).to_dict())) for _ in range(8)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert found == [expected] * 8


def test_replays_in_threads_run_together():
    drive = gekkzero.simulate("tunnel").events
    expected = gekkzero.replay(drive).solutions[-1].to_dict()
    found = []
    work = [threading.Thread(target=lambda: found.append(gekkzero.replay(drive))) for _ in range(4)]
    for t in work:
        t.start()
    for t in work:
        t.join()
    assert [r.solutions[-1].to_dict() for r in found] == [expected] * 4


def test_transit_ambiguity_is_reported():
    engine = Engine()
    engine.set_transit_ambiguity(True)
    assert gekkzero.ContextFlag.TRANSIT_AMBIGUITY in engine.step(S).context_flags
    engine.set_transit_ambiguity(False)
    assert engine.step(S).context_flags == 0


def test_subclass():
    class Mine(Engine):
        pass

    assert isinstance(Mine("raw-gnss").step(S), gekkzero.Solution)
