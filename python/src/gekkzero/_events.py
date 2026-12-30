"""The type of a sensor event."""

from ._native import BaroSample, CoarseAnchor, GnssFix, ImuSample, MagSample, RawGnssSummary, SpeedSample

Event = ImuSample | GnssFix | RawGnssSummary | BaroSample | MagSample | SpeedSample | CoarseAnchor
