"""The engine for live measurements."""

from collections.abc import Sequence
from typing import Self

from . import _native
from ._enums import CapabilityTier


class Engine(_native.EngineBase):
    """Turns a stream of sensor measurements into positions.

    Push measurements as they arrive, then call :meth:`step` at the rate at which you want positions::

        engine = Engine()
        engine.push_imu(t, accel_mps2=(0.0, 0.0, 9.8), gyro_rad_s=(0.0, 0.0, 0.0))
        engine.push_gnss(t, 25.2, 55.27, -17.2, h_acc_m=3.0, vel_enu_mps=(0, 0, 0), speed_acc_mps=0.3)
        solution = engine.step(t)

    Every ``mono_ns`` is in nanoseconds of one monotonic clock that keeps running while the device sleeps,
    and says when the sample was measured, not when it arrived. ``step`` holds back the last 60 ms, so that
    samples may arrive out of order by that much. The ``push`` methods return False if the engine refuses a
    sample because of impossible values, such as NaN or a latitude of 91 degrees.

    At most 256 events wait for the next ``step``. After that the oldest is lost and counted in
    ``dropped``. To run the engine over a whole recording use :func:`gekkzero.replay`.

    An engine belongs to one thread at a time. Different engines are independent.
    """

    def __new__(
        cls,
        capability_tier: CapabilityTier | str = CapabilityTier.PVT_ONLY,
        *,
        mount: Sequence[float] | None = None,
        reorder_window_ns: int | None = None,
    ) -> Self:
        """
        :param capability_tier: what the receiver can tell. Choose ``RAW_GNSS`` only if you push
            :class:`RawGnssSummary` events: the protection levels would otherwise be too small.
        :param mount: rotation from the axes of the device to those of the car (forward, left, up) as a unit
            quaternion ``(w, x, y, z)``, if the device is fixed in the car. The engine finds it if left out.
        :param reorder_window_ns: how long ``step`` waits for late samples, 60 ms if left out.
        """
        tier = as_tier(capability_tier)
        return super().__new__(cls, tier, None if mount is None else tuple(mount), reorder_window_ns)

    def __repr__(self) -> str:
        return f"<Engine {self.capability_tier.name} last_solution={self.last_solution}>"


def as_tier(tier: CapabilityTier | str) -> CapabilityTier:
    """Accepts a member, its value, and names such as ``"raw-gnss"``."""
    if isinstance(tier, str):
        # The command line calls the last one multi-ant.
        name = tier.upper().replace("-", "_").replace("MULTI_ANT_OR_OSNMA", "MULTI_ANT")
        for member in CapabilityTier:
            if member.name.removesuffix("_OR_OSNMA") == name:
                return member
        raise ValueError(f"unknown capability tier {tier!r}, known are pvt-only, raw-gnss and multi-ant")
    return CapabilityTier(tier)
