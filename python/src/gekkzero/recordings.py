"""Recordings of the GekkGo test app for Android.

Provisional: the app is still changing, so this module may change with any version of the package.

An export is a zip file, or the folder in it, with ``about.json`` and one or more ``trace-N.jsonl.gz``. The
traces already have the form that :func:`gekkzero.read_events` reads. This module only finds and joins them.

Not read are ``positions.jsonl``, what the app showed while driving, and ``satellites-N.jsonl.gz``. The latter
holds raw GNSS summaries, but in a file of its own, so that their order among the other events is lost.

A recording contains exact places and times. Do not share it without thinking of that.
"""

import json
import os
import re
import zipfile
import zlib
from collections.abc import Generator
from contextlib import closing
from dataclasses import dataclass
from pathlib import Path
from typing import IO, Any

from ._engine import as_tier
from ._enums import CapabilityTier
from ._native import Events
from ._replay import ReplayResult, StrPath, TraceError, read_gzip, replay

__all__ = ["AppRecording", "read_app_recording"]

MAX_ABOUT_BYTES = 1 << 20
# The limit of the Rust reader for one file, here for all parts together.
MAX_EVENTS = 5_000_000


@dataclass(frozen=True, repr=False)
class AppRecording:
    """Sensor events of one drive."""

    events: Events
    """In the order in which they reached the app."""
    capability_tier: CapabilityTier
    """The tier that the app used."""
    engine_commit: str | None
    """The engine in the app. Another version gives other positions for the same events."""
    parts: int

    def replay(self) -> ReplayResult:
        """Run the engine of this package over the drive, with the tier of the app."""
        return replay(self.events, capability_tier=self.capability_tier)

    def __repr__(self) -> str:
        return f"<AppRecording: {self.events!r}, {self.capability_tier.name}, {self.parts} parts>"


def read_app_recording(path: StrPath) -> AppRecording:
    """Read an export of the app: the zip file or the unpacked folder."""
    path = Path(path)
    files = _folder(path) if path.is_dir() else _archive(path)
    about: dict[str, Any] | None = None
    parts: dict[int, Events] = {}
    left = MAX_EVENTS
    with closing(files):
        for name, file in files:
            if name == "about.json":
                about = _about(file, path)
            elif match := re.fullmatch(r"trace-(\d{1,6})\.jsonl\.gz", name):
                number = int(match[1])
                if number in parts:
                    raise TraceError(f"{path}: holds more than one {name}")
                parts[number] = read_gzip(file, f"{path}: {name}")
                left -= len(parts[number])
                if left < 0:
                    raise TraceError(f"{path}: exceeds {MAX_EVENTS} events")
    if about is None:
        raise TraceError(f"{path}: has no about.json, so it is not a recording of the app")
    if sorted(parts) != list(range(1, len(parts) + 1)) or not parts:
        raise TraceError(f"{path}: parts of the trace are missing, found {sorted(parts)}")
    try:
        tier = as_tier(str(about["device_class"]))
    except (KeyError, ValueError) as e:
        raise TraceError(f"{path}: about.json names no known device_class") from e
    commit = about.get("engine_commit")
    events = parts[1] if len(parts) == 1 else Events(e for n in sorted(parts) for e in parts[n])
    return AppRecording(events, tier, commit if isinstance(commit, str) else None, len(parts))


def _about(file: IO[bytes], path: Path) -> dict[str, Any]:
    text = file.read(MAX_ABOUT_BYTES + 1)
    try:
        about = json.loads(text) if len(text) <= MAX_ABOUT_BYTES else None
    except (ValueError, RecursionError):
        about = None
    if not isinstance(about, dict):
        raise TraceError(f"{path}: about.json cannot be read")
    return about


def _folder(path: Path) -> Generator[tuple[str, IO[bytes]], None, None]:
    for entry in sorted(path.iterdir()):
        if entry.is_file():
            with open(entry, "rb") as file:
                yield entry.name, file


def _archive(path: Path) -> Generator[tuple[str, IO[bytes]], None, None]:
    try:
        with zipfile.ZipFile(path) as archive:
            for info in archive.infolist():
                if not info.is_dir():
                    # Nothing is unpacked under a name from the archive.
                    with archive.open(info) as file:
                        yield os.path.basename(info.filename), file
    except (zipfile.BadZipFile, zlib.error, NotImplementedError) as e:
        raise TraceError(f"{path}: {e}") from e
