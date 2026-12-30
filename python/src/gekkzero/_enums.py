"""Names for the states and flags of the engine. The values are those of the Rust types."""

from enum import IntEnum, IntFlag


class _State(IntEnum):
    def __str__(self) -> str:
        return self.name

    def __format__(self, spec: str) -> str:
        return format(str(self), spec)


class _Flags(IntFlag):
    def __str__(self) -> str:
        return self.name or "0"

    def __format__(self, spec: str) -> str:
        return format(str(self), spec)


class IntegrityState(_State):
    """How far GNSS is trusted.

    The states say what the checks found, not what is true: ``NOMINAL`` does not prove that the signal is
    genuine, and ``CONFIRMED_SPOOF`` can be a false alarm.
    """

    UNINIT = 0
    """No fix has been judged yet."""
    NOMINAL = 1
    """No check objects, and GNSS is used."""
    DEGRADED_MULTIPATH = 2
    """Reflections are likely. GNSS counts less, and the protection levels are wider."""
    JAMMED_DENIED = 3
    """No usable GNSS, because of jamming or a tunnel. The position comes from dead reckoning."""
    SUSPECT_SPOOF = 4
    """At least one check speaks for a false signal. GNSS is not used."""
    CONFIRMED_SPOOF = 5
    """Several checks, or one decisive check for longer, speak for a false signal. GNSS is not used."""
    RECOVERY_ACQUISITION = 6
    """The signal is back and has to stay consistent, or the position rests on an unproven signal."""


class NavMode(_State):
    """How the position is produced."""

    INITIALIZING = 0
    """There is no position yet."""
    GNSS_AIDED = 1
    """GNSS corrects the motion sensors."""
    DEAD_RECKONING_TUNNEL = 2
    """Dead reckoning without GNSS, in a tunnel or anywhere else."""
    DEAD_RECKONING_FREE = 3
    """Dead reckoning while GNSS arrives but is not trusted."""
    MULTI_HYPOTHESIS_FORK = 4
    """Reserved: the engine does not report it yet."""
    STATIONARY_ZUPT = 5
    """The vehicle stands still."""


class CapabilityTier(_State):
    """What the GNSS receiver can tell. The engine takes your word for it.

    It sets how wide the protection levels are. A tier above what you really push makes them too small.
    """

    PVT_ONLY = 0
    """Positions and velocities only, as on iOS."""
    RAW_GNSS = 1
    """Also ``RawGnssSummary`` events."""
    MULTI_ANT_OR_OSNMA = 2
    """Several antennas, or authenticated Galileo signals (OSNMA)."""


class FaultReason(_Flags):
    """The checks that object to GNSS. Bits without a name are kept."""

    MOCK_LOCATION = 1 << 0
    OSNMA_FAIL = 1 << 1
    UTC_TIME_JUMP = 1 << 2
    CLOCK_JUMP_UNEXPLAINED = 1 << 3
    RF_BROADBAND_JAMMING = 1 << 4
    RF_CW_OR_NOTCHED_JAM = 1 << 5
    RF_OVERPOWER_SPOOF = 1 << 6
    RF_CROSS_SV_CORR = 1 << 7
    RAIM_CHI2_EXCEEDED = 1 << 8
    SOL_SEP_DIVERGENCE = 1 << 9
    RAIM_SYNTHETIC_LOW = 1 << 10
    NIS_POS_GATE = 1 << 11
    NIS_VEL_GATE = 1 << 12
    SHADOW_CUSUM_RAMP = 1 << 13
    IMU_BIAS_POISON = 1 << 14
    SPECIFIC_FORCE_MISMATCH = 1 << 15
    GYRO_COURSE_MISMATCH = 1 << 16
    ZUPT_GNSS_CONFLICT = 1 << 17
    BARO_VERT_MISMATCH = 1 << 18
    TELEPORT_VELOCITY = 1 << 19
    CELL_WIFI_CONFLICT = 1 << 20
    GRAPH_IMPLAUSIBLE = 1 << 21


class ContextFlag(_Flags):
    """Circumstances that the host reported or the engine noticed. Bits without a name are kept."""

    TRANSIT_AMBIGUITY = 1 << 0
    AIRBORNE_CABIN = 1 << 1
    ELEVATOR_VERTICAL = 1 << 2
    GARAGE_MULTI_DECK = 1 << 3
    HANDHELD_DETACHED = 1 << 4
    ACCESSORY_GNSS = 1 << 5
    VALET_UNMOUNTED = 1 << 6
    THERMAL_SHEDDING = 1 << 7
