import gzip
import os
import struct
import sys

import pytest
from conftest import IMU

import gekkzero
from gekkzero import CapabilityTier, Events, ImuSample, TraceError, _replay, read_events, replay, write_mcap


def test_jsonl(jsonl):
    result = replay(jsonl())
    assert len(result.solutions) == 201
    assert result.capability_tier is CapabilityTier.PVT_ONLY
    assert "201 solutions" in repr(result)


def test_gzip(jsonl, tmp_path):
    plain = jsonl()
    packed = tmp_path / "Drive.JSONL.GZ"
    packed.write_bytes(gzip.compress(plain.read_bytes()))
    assert list(map(repr, read_events(packed))) == list(map(repr, read_events(plain)))


def test_mcap_round_trip_keeps_order_and_missing_values(tmp_path):
    events = [
        ImuSample(5, (1, 2, 3), (0.1, 0.2, 0.3)),
        gekkzero.GnssFix(3, 25.2, 55.27, 0.0, h_acc_m=None),
        gekkzero.MagSample(4, (1, 2, 3)),
        gekkzero.SpeedSample(4, 3.0, std_mps=None),
        gekkzero.CoarseAnchor(4, 25.0, 55.0, 500.0),
    ]
    path = tmp_path / "drive.mcap"
    assert write_mcap(path, iter(events)) == 5
    assert list(map(repr, read_events(path))) == list(map(repr, events))


def test_unicode_path(jsonl, tmp_path):
    path = jsonl(name="Fahrt nach Süden 🚗 دبي.jsonl")
    events = read_events(path)
    assert write_mcap(tmp_path / "قيادة.mcap", events) == len(read_events(tmp_path / "قيادة.mcap")) == 200


@pytest.mark.parametrize("read", [read_events, replay])
def test_missing_file(tmp_path, read):
    with pytest.raises(FileNotFoundError) as e:
        read(tmp_path / "none.mcap")
    assert "none.mcap" in str(e.value)


def test_folder(tmp_path):
    with pytest.raises(TraceError, match="not a regular file"):
        read_events(tmp_path)


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="needs named pipes")
def test_named_pipe_does_not_block(tmp_path):
    os.mkfifo(tmp_path / "pipe.jsonl")
    with pytest.raises(TraceError, match="not a regular file"):
        read_events(tmp_path / "pipe.jsonl")


@pytest.mark.skipif(
    sys.platform == "win32" or getattr(os, "getuid", lambda: 0)() == 0, reason="needs file modes"
)
def test_unreadable_file(jsonl):
    path = jsonl()
    path.chmod(0)
    with pytest.raises(PermissionError):
        read_events(path)


def test_empty_recordings(jsonl):
    empty = jsonl("\n")
    assert len(read_events(empty)) == 0
    with pytest.raises(TraceError, match="no GekkZero sensor events"):
        replay(empty)
    assert len(replay([]).solutions) == 0


@pytest.mark.parametrize(
    ("line", "message"),
    [
        ("not json\n", "line 2"),
        ('{"Imu":{"mono_ns":1}}\n', "line 2.*accel_mps2"),
        ('{"Imu":{"mono_ns":-1,"accel_mps2":[0,0,0],"gyro_rad_s":[0,0,0]}}\n', "line 2"),
        ('{"Imu":{"mono_ns":1,"accel_mps2":[0,0],"gyro_rad_s":[0,0,0]}}\n', "line 2"),
        ('{"Unknown":{}}\n', "line 2"),
        ("x" * 70_000 + "\n", "line 2.*safety cap"),
    ],
)
def test_malformed_jsonl(jsonl, line, message):
    path = jsonl(IMU % 1, line)
    with pytest.raises(TraceError, match=message) as e:
        read_events(path)
    assert str(path) in str(e.value)


def test_parser_errors_are_not_refused_events(jsonl):
    # An impossible value in a well-formed line is for the engine to refuse.
    result = replay(jsonl(IMU % 1, '{"Baro":{"mono_ns":2,"pressure_pa":1013.25}}\n'))
    assert result.refused == 1


def test_damaged_mcap(tmp_path):
    path = tmp_path / "drive.mcap"
    write_mcap(path, gekkzero.simulate("highway").events[:500])
    whole = path.read_bytes()
    damaged = [b"", b"MCAP", whole[: len(whole) // 2], whole[:200] + b"\xff" * 64 + whole[264:]]
    # The length of the first record, which a reader must not simply allocate.
    damaged.append(whole[:9] + struct.pack("<Q", 2**62) + whole[17:])
    for data in damaged:
        path.write_bytes(data)
        with pytest.raises(TraceError):
            replay(path)


@pytest.mark.parametrize("data", [b"plain text", gzip.compress(b"x" * 1000)[:20], gzip.compress(b"a")[:-4]])
def test_damaged_gzip(tmp_path, data):
    path = tmp_path / "drive.jsonl.gz"
    path.write_bytes(data)
    with pytest.raises(TraceError):
        read_events(path)


def test_gzip_bomb(tmp_path, monkeypatch):
    monkeypatch.setattr(_replay, "MAX_JSONL_BYTES", 10_000)
    path = tmp_path / "drive.jsonl.gz"
    path.write_bytes(gzip.compress(b"\n" * 10_000_000))
    with pytest.raises(TraceError, match="unpacks to more than"):
        read_events(path)


def test_unpacked_recording_is_deleted(jsonl, tmp_path, monkeypatch):
    folder = tmp_path / "temporary"
    folder.mkdir()
    monkeypatch.setattr("tempfile.tempdir", str(folder))
    for data in (jsonl().read_bytes(), b"broken\n"):
        path = tmp_path / "a.jsonl.gz"
        path.write_bytes(gzip.compress(data))
        try:
            read_events(path)
        except TraceError as e:
            assert "a.jsonl.gz" in str(e)
        assert not list(folder.iterdir())


def test_too_large_file(tmp_path):
    path = tmp_path / "large.jsonl"
    with open(path, "wb") as f:
        f.truncate(256 * 1024 * 1024 + 1)  # sparse, takes no space
    with pytest.raises(TraceError, match="safety cap"):
        read_events(path)


def test_format(jsonl):
    path = jsonl(name="drive.log")
    with pytest.raises(ValueError, match="format"):
        read_events(path)
    assert len(read_events(path, format="jsonl")) == 200
    with pytest.raises(TraceError):
        read_events(path, format="mcap")
    with pytest.raises(ValueError, match="format"):
        read_events(path, format="csv")
    with pytest.raises(TypeError):
        replay([], format="jsonl")


def test_write_errors(tmp_path):
    with pytest.raises(FileNotFoundError):
        write_mcap(tmp_path / "none" / "drive.mcap", [])
    with pytest.raises(TypeError, match="sensor event"):
        write_mcap(tmp_path / "drive.mcap", [1])
    assert not (tmp_path / "drive.mcap").exists()


def test_events_behave_like_a_tuple():
    events = Events(ImuSample(i, (0, 0, 9.8), (0, 0, 0)) for i in range(10))
    assert len(events) == 10 and events.counts() == {"ImuSample": 10}
    assert events[-1].mono_ns == 9
    assert [e.mono_ns for e in events[8:2:-3]] == [8, 5]
    assert [e.mono_ns for e in events] == list(range(10))
    assert len(events[20:]) == 0
    for index in (10, -11, 2**70):
        with pytest.raises(IndexError):
            events[index]
    with pytest.raises(TypeError):
        events["0"]
    assert len(Events(events)) == 10 and not Events()
    with pytest.raises(TypeError):
        Events([None])


def test_an_event_far_ahead_is_dropped_not_waited_for():
    events = [ImuSample(10**9 + i * 10**7, (0, 0, 9.8), (0, 0, 0)) for i in range(200)]
    events.insert(50, gekkzero.BaroSample(10**15, 101325.0))
    result = replay(events)
    assert (result.dropped, len(result.solutions)) == (1, 201)
