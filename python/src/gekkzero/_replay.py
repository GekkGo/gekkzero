"""Recordings: reading, writing and replaying them."""

import gzip
import os
import stat
import tempfile
import zlib
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import IO, TYPE_CHECKING, Any, Literal

from . import _export, _native
from ._engine import as_tier
from ._enums import CapabilityTier, IntegrityState
from ._events import Event
from ._native import Events, RawGnssSummary, Solution, Solutions

if TYPE_CHECKING:
    import numpy
    import pandas

StrPath = str | os.PathLike[str]
Format = Literal["mcap", "jsonl"]

# The limit of the Rust reader for a JSONL file, here also for what a compressed one unpacks to.
MAX_JSONL_BYTES = 256 * 1024 * 1024
_SUFFIXES: dict[str, Format] = {".mcap": "mcap", ".jsonl": "jsonl", ".ndjson": "jsonl"}


class TraceError(ValueError):
    """A recording is damaged, too large, or holds no events that GekkZero understands."""


class Exports:
    """Ways to take solutions elsewhere, shared by the classes with a ``solutions`` attribute."""

    solutions: Solutions

    def to_records(self) -> list[dict[str, Any]]:
        """One dict per solution. For long drives prefer :meth:`iter_records` or :meth:`to_numpy`."""
        return list(self.iter_records())

    def iter_records(self) -> Iterator[dict[str, Any]]:
        """The same one at a time, for example for :class:`csv.DictWriter`."""
        return (solution.to_dict() for solution in self.solutions)

    def to_numpy(self) -> "dict[str, numpy.ndarray[Any, Any]]":
        """One read-only array per field. Needs NumPy."""
        return _export.to_numpy(self.solutions)

    def to_dataframe(self) -> "pandas.DataFrame":
        """One row per solution. ``integrity`` and ``nav_mode`` become categories. Needs pandas."""
        return _export.to_dataframe(self.solutions)


@dataclass(frozen=True)
class IntegrityChange:
    """The first solution in a new integrity state."""

    seconds: float
    """Since the first solution."""
    previous: IntegrityState | None
    """None for the state at the start."""
    solution: Solution


def integrity_changes(solutions: Iterable[Solution]) -> list[IntegrityChange]:
    """When and to what the integrity state changed, beginning with the first solution."""
    changes: list[IntegrityChange] = []
    start = 0
    for solution in solutions:
        previous = changes[-1].solution.integrity if changes else None
        if previous is None:
            start = solution.mono_ns
        if solution.integrity != previous:
            changes.append(IntegrityChange((solution.mono_ns - start) / 1e9, previous, solution))
    return changes


@dataclass(frozen=True, repr=False)
class ReplayResult(Exports):
    """What the engine made of a recording."""

    solutions: Solutions
    """The solution after every step: one per IMU sample, or per event where there is no IMU."""
    refused: int
    """Events with impossible values, such as a pressure in hPa."""
    dropped: int
    """Events never processed, because they were stamped more than 1 s ahead of the others or because too
    many were waiting."""
    capability_tier: CapabilityTier

    def __repr__(self) -> str:
        return (
            f"<ReplayResult: {len(self.solutions)} solutions, {self.refused} refused, "
            f"{self.dropped} dropped, {self.capability_tier.name}>"
        )


def replay(
    recording: StrPath | Iterable[Event],
    *,
    capability_tier: CapabilityTier | str | None = None,
    format: Format | None = None,
) -> ReplayResult:
    """Run a new engine over a recording.

    The events are fed in the order of the recording, with one step per IMU sample, or per event while there
    is no IMU. Nothing carries over between two calls.

    :param recording: a file for :func:`read_events`, or the events themselves in the order they arrived.
    :param capability_tier: ``RAW_GNSS`` if the recording has raw GNSS events and ``PVT_ONLY`` otherwise,
        unless you choose one.
    :param format: ``"mcap"`` or ``"jsonl"`` for a file whose name does not tell.
    """
    if isinstance(recording, str | os.PathLike):
        events = read_events(recording, format=format)
        if not events:
            raise TraceError(f"{os.fspath(recording)}: contains no GekkZero sensor events")
    elif format is not None:
        raise TypeError("format only applies to files")
    else:
        events = Events(recording)
    if capability_tier is None:
        has_raw = RawGnssSummary.__name__ in events.counts()
        tier = CapabilityTier.RAW_GNSS if has_raw else CapabilityTier.PVT_ONLY
    else:
        tier = as_tier(capability_tier)
    return ReplayResult(*_native.replay(events, tier), tier)


def read_events(path: StrPath, *, format: Format | None = None) -> Events:
    """Read the sensor events of a recording.

    Reads MCAP files with the topic ``/gekkzero/raw_events`` and text files with one JSON object per line
    (``.jsonl`` or ``.ndjson``), also compressed with gzip (``.jsonl.gz``).

    :raises OSError: if the file cannot be opened.
    :raises TraceError: if its content cannot be read, or exceeds the limits of the Rust reader.
    """
    path = os.fspath(path)
    # Python's own errors name the file. This also keeps the reader from waiting for a named pipe.
    if not stat.S_ISREG(os.stat(path).st_mode):
        raise TraceError(f"{path}: not a regular file")
    with open(path, "rb") as file:
        name = Path(path.lower())
        compressed = name.suffix == ".gz"
        suffix = Path(name.stem).suffix if compressed else name.suffix
        format = format or _SUFFIXES.get(suffix)
        if format not in ("mcap", "jsonl"):
            raise ValueError(f"{path}: cannot tell the format from the name, set format='mcap' or 'jsonl'")
        if not compressed:
            return _read(path, path, format)
        if format == "mcap":
            raise ValueError(f"{path}: MCAP files are compressed inside, unpack this one first")
        return read_gzip(file, path)


def read_gzip(file: IO[bytes], name: str) -> Events:
    """Read compressed JSON Lines. The Rust reader takes only paths, so this unpacks to a private file."""
    handle, unpacked = tempfile.mkstemp(prefix="gekkzero-", suffix=".jsonl")
    try:
        with open(handle, "wb") as out, gzip.open(file) as packed:
            size = 0
            try:
                while chunk := packed.read(1 << 20):
                    size += len(chunk)
                    if size > MAX_JSONL_BYTES:
                        raise TraceError(f"{name}: unpacks to more than {MAX_JSONL_BYTES} bytes")
                    out.write(chunk)
            except (gzip.BadGzipFile, EOFError, zlib.error) as e:
                raise TraceError(f"{name}: {e}") from e
        return _read(unpacked, name, "jsonl")
    finally:
        os.unlink(unpacked)


def _read(path: str, name: str, format: Format) -> Events:
    read = _native.read_mcap if format == "mcap" else _native.read_jsonl
    try:
        return read(path)
    except ValueError as e:
        raise TraceError(f"{name}: {e}") from None


def write_mcap(path: StrPath, events: Iterable[Event], *, name: str = "recording") -> int:
    """Write events to an MCAP file, which replaces one that exists. Returns their number.

    Keep the order in which the events arrived: the engine reacts to late samples, and a sorted recording
    would hide that. ``name`` says what the recording shows and is stored in the file.
    """
    events = Events(events)
    path = os.fspath(path)
    open(path, "ab").close()  # raises the usual OSError if the file cannot be written
    try:
        return _native.write_mcap(path, events, name)
    except ValueError as e:
        raise OSError(f"cannot write {path}: {e}") from None
