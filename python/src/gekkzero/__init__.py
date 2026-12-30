"""Positioning from GNSS and motion sensors, with checks of how far GNSS can be trusted.

Python bindings of the GekkZero engine, which is written in Rust. Start with :func:`simulate` for a
built-in drive, :func:`replay` for a recording and :class:`Engine` for live measurements.
"""

from importlib.metadata import version as _version

from ._engine import Engine
from ._enums import CapabilityTier, ContextFlag, FaultReason, IntegrityState, NavMode
from ._events import Event
from ._native import (
    ENGINE_COMMIT,
    ENGINE_VERSION,
    BaroSample,
    CoarseAnchor,
    Events,
    GnssFix,
    ImuSample,
    MagSample,
    RawGnssSummary,
    Solution,
    Solutions,
    SpeedSample,
)
from ._replay import (
    IntegrityChange,
    ReplayResult,
    TraceError,
    integrity_changes,
    read_events,
    replay,
    write_mcap,
)
from ._simulate import SCENARIOS, GroundTruthPoint, ScenarioScore, SimulationResult, simulate

__version__ = _version("gekkzero")

__all__ = [
    "ENGINE_COMMIT",
    "ENGINE_VERSION",
    "SCENARIOS",
    "BaroSample",
    "CapabilityTier",
    "CoarseAnchor",
    "ContextFlag",
    "Engine",
    "Event",
    "Events",
    "FaultReason",
    "GnssFix",
    "GroundTruthPoint",
    "ImuSample",
    "IntegrityChange",
    "IntegrityState",
    "MagSample",
    "NavMode",
    "RawGnssSummary",
    "ReplayResult",
    "ScenarioScore",
    "SimulationResult",
    "Solution",
    "Solutions",
    "SpeedSample",
    "TraceError",
    "__version__",
    "integrity_changes",
    "read_events",
    "replay",
    "simulate",
    "write_mcap",
]
