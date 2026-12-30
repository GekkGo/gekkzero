"""With invented recordings: real ones contain private places."""

import gzip
import json
import zipfile

import pytest
from conftest import IMU

import gekkzero
from gekkzero import CapabilityTier, TraceError
from gekkzero.recordings import read_app_recording

ABOUT = {"device_class": "PVT_ONLY", "engine_commit": "0" * 40, "sensors": []}


def lines(start, n=100):
    return "".join(IMU % (10**9 + i * 10**7) for i in range(start, start + n)).encode()


def files(**changes):
    found = {
        "about.json": json.dumps(ABOUT).encode(),
        "trace-1.jsonl.gz": gzip.compress(lines(0)),
        "trace-2.jsonl.gz": gzip.compress(lines(100)),
        "positions.jsonl": b"{}\n",
        "satellites-1.jsonl.gz": b"not read",
    }
    found.update({name.replace("__", ".").replace("_", "-"): data for name, data in changes.items()})
    return {name: data for name, data in found.items() if data is not None}


def pack(path, content):
    with zipfile.ZipFile(path, "w") as archive:
        for name, data in content.items():
            archive.writestr(f"drive-1/{name}", data)
    return path


def test_zip_and_folder(tmp_path):
    packed = read_app_recording(pack(tmp_path / "drive.zip", files()))
    for name, data in files().items():
        (tmp_path / name).write_bytes(data)
    (tmp_path / "drive.zip").unlink()
    unpacked = read_app_recording(tmp_path)
    for recording in (packed, unpacked):
        assert len(recording.events) == 200 and recording.parts == 2
        assert [e.mono_ns for e in recording.events] == [10**9 + i * 10**7 for i in range(200)]
        assert recording.capability_tier is CapabilityTier.PVT_ONLY
        assert recording.engine_commit == "0" * 40
        assert len(recording.replay().solutions) == 201
        assert "200" in repr(recording)


def test_optional_sensor_values_are_missing_not_zero(tmp_path):
    packed = pack(tmp_path / "drive.zip", files(trace_2__jsonl__gz=None))
    assert read_app_recording(packed).events[0].die_temp_c is None


def test_parts_are_ordered_by_number(tmp_path):
    more = {f"trace-{n}.jsonl.gz": gzip.compress(lines(n * 10, 1)) for n in range(12, 0, -1)}
    recording = read_app_recording(pack(tmp_path / "drive.zip", files() | more))
    times = [e.mono_ns for e in recording.events]
    assert times == sorted(times) and len(times) == 12


@pytest.mark.parametrize(
    "content",
    [
        files(about__json=None),
        files(about__json=b"[]"),
        files(about__json=b"\xff"),
        files(about__json=b"[" * 200_000),
        files(about__json=b'{"device_class": "BEST"}'),
        files(about__json=b" " * (1 << 20) + b"{}"),
        files(trace_1__jsonl__gz=None),
        files(trace_1__jsonl__gz=b"broken"),
        files(trace_1__jsonl__gz=gzip.compress(b"broken\n")),
        {},
    ],
)
def test_damaged_exports(tmp_path, content):
    with pytest.raises(TraceError, match=r"drive\.zip"):
        read_app_recording(pack(tmp_path / "drive.zip", content))


def test_other_files(tmp_path):
    (tmp_path / "drive.zip").write_bytes(b"no zip")
    with pytest.raises(TraceError):
        read_app_recording(tmp_path / "drive.zip")
    with pytest.raises(FileNotFoundError):
        read_app_recording(tmp_path / "none.zip")


def test_events_of_all_parts_are_limited(tmp_path, monkeypatch):
    monkeypatch.setattr(gekkzero.recordings, "MAX_EVENTS", 150)
    with pytest.raises(TraceError, match="150 events"):
        read_app_recording(pack(tmp_path / "drive.zip", files()))
