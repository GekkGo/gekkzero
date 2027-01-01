"""Simulated drives with a known true position."""

from dataclasses import dataclass, field

from . import _native
from ._engine import as_tier
from ._enums import CapabilityTier
from ._native import Events, Solutions
from ._replay import Exports

SCENARIOS: dict[str, str] = {
    "highway": "clean_highway",
    "multipath": "dubai_marina_multipath",
    "tunnel": "shindagha_tunnel_60s",
    "teleport_spoof": "spoof_teleport_5km",
    "slow_spoof": "spoof_frog_boil_2mps",
    "jammer": "broadband_jammer",
    "city": "urban_stop_and_go",
    "city_portrait_phone": "urban_portrait_mount",
    "city_app_suspended": "urban_app_suspended",
}
"""Short names of the simulated drives, and their names in the Rust engine and its benchmark."""


@dataclass(frozen=True)
class GroundTruthPoint:
    """Where the simulated car really was."""

    mono_ns: int
    lat_deg: float
    lon_deg: float
    alt_ellipsoid_m: float
    vel_enu_mps: tuple[float, float, float]
    yaw_enu_rad: float


@dataclass(frozen=True)
class ScenarioScore:
    """Figures of the engine's own benchmark. They describe a simulation, not the road."""

    samples: int
    """Solutions compared with the true position, one per second."""
    ate_2d_rmse_m: float
    """Root mean square of the horizontal error."""
    ate_2d_max_m: float
    tunnel_exit_err_m: float | None
    """Horizontal error about a second after the tunnel. None for the other drives."""
    spoof_ttd_s: float | None
    """From the start of the attack to the first alarm. None if there was none."""
    false_confirmed_spoofs: int
    """Samples in ``CONFIRMED_SPOOF`` while nobody was spoofing."""
    saw_jammed_denied: bool
    saw_multipath_degraded: bool
    overbound_samples: int
    """Samples for which the engine claimed ``hpl_is_overbound``."""
    hpl_violations: int
    """How many of those had a larger horizontal error than ``hpl_m``."""
    vpl_violations: int
    digest_hex: str
    """Fingerprint of positions and integrity states, as printed by ``gekkzero bench``."""


@dataclass(frozen=True, repr=False)
class SimulationResult(Exports):
    """A simulated drive and what the engine made of it. Nothing in here was measured on a road."""

    scenario: str
    seed: int
    capability_tier: CapabilityTier
    duration_s: float
    fault_start_s: float | None
    """Start of the outage, attack or gap, in seconds after the first event."""
    fault_end_s: float | None
    score: ScenarioScore
    solutions: Solutions
    """One solution per second, beginning with the first fix.

    ``replay(result.events)`` does not give the same numbers: a replay does not know how the device is
    mounted, and it holds back the last 60 ms. To compute these solutions again from ``events``, use an
    :class:`Engine` with the same tier, push one event at a time and call ``flush`` after each
    :class:`ImuSample`, with ``mount=(1, 0, 0, 0)`` for every drive whose name does not start with
    ``urban``."""
    horizontal_errors_m: tuple[float, ...] = field(repr=False)
    """Distance of each solution from the true position."""
    ground_truth: tuple[GroundTruthPoint, ...]
    """The true position once per second."""
    events: Events
    """The simulated measurements: IMU at 100 Hz, barometer at 10 Hz and GNSS at 1 Hz."""

    def seconds(self, mono_ns: int) -> float:
        """A time of the solutions or events as seconds after the first event."""
        return (mono_ns - self.ground_truth[0].mono_ns) / 1e9

    def __repr__(self) -> str:
        return (
            f"<SimulationResult: synthetic drive {self.scenario!r}, seed {self.seed}, "
            f"{len(self.solutions)} solutions, horizontal RMSE {self.score.ate_2d_rmse_m:.2f} m>"
        )


def simulate(
    scenario: str = "tunnel",
    *,
    seed: int = 42,
    capability_tier: CapabilityTier | str = CapabilityTier.RAW_GNSS,
) -> SimulationResult:
    """Generate a simulated drive and run the engine on it, as the Rust benchmark does.

    The same scenario, seed and engine version give the same result. ``SCENARIOS`` lists the drives.
    """
    name = SCENARIOS.get(scenario, scenario)
    if name not in SCENARIOS.values():
        raise ValueError(f"unknown scenario {scenario!r}, known are {', '.join(SCENARIOS)}")
    tier = as_tier(capability_tier)
    values = _native.simulate(name, seed, tier)
    truth = tuple(
        GroundTruthPoint(t, lat, lon, alt, vel, yaw)
        for t, (lat, lon, alt), vel, yaw in values["ground_truth"]
    )
    return SimulationResult(
        scenario=name,
        seed=seed,
        capability_tier=tier,
        duration_s=values["duration_s"],
        fault_start_s=values["fault_start_s"],
        fault_end_s=values["fault_end_s"],
        score=ScenarioScore(**values["score"]),
        solutions=values["solutions"],
        horizontal_errors_m=tuple(values["horizontal_errors_m"]),
        ground_truth=truth,
        events=values["events"],
    )
