//! Canonical FFI-safe types, enums, bitmasks, and sensor event structs.

/// Anti-spoofing / trust FSM state (orthogonal to [`NavMode`] and `context_flags`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IntegrityState {
    #[default]
    Uninit = 0,
    Nominal = 1,
    DegradedMultipath = 2,
    JammedDenied = 3,
    SuspectSpoof = 4,
    ConfirmedSpoof = 5,
    RecoveryAcquisition = 6,
}

/// Positioning / fusion operating mode (orthogonal to [`IntegrityState`]).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NavMode {
    #[default]
    Initializing = 0,
    GnssAided = 1,
    DeadReckoningTunnel = 2,
    DeadReckoningFree = 3,
    MultiHypothesisFork = 4,
    StationaryZupt = 5,
}

/// Platform GNSS observability tier.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CapabilityTier {
    /// iOS CoreLocation / W3C Geolocation: PVT fixes only (no raw pseudoranges or AGC).
    #[default]
    PvtOnly = 0,
    /// Android API 31–37 (chip-dependent): raw pseudoranges, Doppler, clock, optional AGC.
    RawGnss = 1,
    /// Embedded / robotics / dual-antenna / Galileo OSNMA-enabled receiver.
    MultiAntOrOsnma = 2,
}

/// Thermal throttling state reported by the host OS (critical in 45–55°C windshields).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThermalState {
    #[default]
    Nominal = 0,
    Fair = 1,
    Serious = 2,
    Critical = 3,
}

/// Estimated phone mounting posture inside the vehicle.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MountMode {
    #[default]
    RigidMount = 0,
    DashFlat = 1,
    Cupholder = 2,
    VibratingMount = 3,
    PocketOrBag = 4,
    HandheldDetached = 5,
}

/// Orthogonal context bitflags (`context_flags: u16`).
pub mod context_flags {
    pub const TRANSIT_AMBIGUITY: u16 = 1 << 0; // ferry, car-train, tow flatbed
    pub const AIRBORNE_CABIN: u16 = 1 << 1; // pressurized aircraft cabin
    pub const ELEVATOR_VERTICAL: u16 = 1 << 2;
    pub const GARAGE_MULTI_DECK: u16 = 1 << 3;
    pub const HANDHELD_DETACHED: u16 = 1 << 4;
    pub const ACCESSORY_GNSS: u16 = 1 << 5; // iOS isProducedByAccessory (CarPlay or dongle)
    pub const VALET_UNMOUNTED: u16 = 1 << 6;
    pub const THERMAL_SHEDDING: u16 = 1 << 7;
}

/// Active sensor observability bitmask (`observability_mask: u32`).
pub mod observability {
    pub const HAS_RAW_PR: u32 = 1 << 0;
    pub const HAS_ADR: u32 = 1 << 1;
    pub const HAS_AGC: u32 = 1 << 2;
    pub const HAS_BASEBAND_CN0: u32 = 1 << 3;
    pub const HAS_OSNMA: u32 = 1 << 4;
    pub const HAS_RAW_BARO: u32 = 1 << 5;
    pub const HAS_CELL_ANCHOR: u32 = 1 << 6;
    pub const HAS_WIFI_SCAN: u32 = 1 << 7;
    pub const HAS_WHEEL_ODO: u32 = 1 << 8;
    pub const HAS_MOCK_FLAG: u32 = 1 << 9;
    pub const HAS_ATTESTATION: u32 = 1 << 10;
    pub const HAS_DIE_TEMP: u32 = 1 << 11;
    pub const HAS_MAP_GRAPH: u32 = 1 << 12;
}

/// Zero-alloc fault reason bitmask (`active_fault_reasons: u64`).
pub mod fault_reasons {
    pub const MOCK_LOCATION: u64 = 1 << 0;
    pub const OSNMA_FAIL: u64 = 1 << 1;
    pub const UTC_TIME_JUMP: u64 = 1 << 2;
    pub const CLOCK_JUMP_UNEXPLAINED: u64 = 1 << 3;
    pub const RF_BROADBAND_JAMMING: u64 = 1 << 4;
    pub const RF_CW_OR_NOTCHED_JAM: u64 = 1 << 5;
    pub const RF_OVERPOWER_SPOOF: u64 = 1 << 6;
    pub const RF_CROSS_SV_CORR: u64 = 1 << 7;
    pub const RAIM_CHI2_EXCEEDED: u64 = 1 << 8;
    pub const SOL_SEP_DIVERGENCE: u64 = 1 << 9;
    pub const RAIM_SYNTHETIC_LOW: u64 = 1 << 10;
    pub const NIS_POS_GATE: u64 = 1 << 11;
    pub const NIS_VEL_GATE: u64 = 1 << 12;
    pub const SHADOW_CUSUM_RAMP: u64 = 1 << 13;
    pub const IMU_BIAS_POISON: u64 = 1 << 14;
    pub const SPECIFIC_FORCE_MISMATCH: u64 = 1 << 15;
    pub const GYRO_COURSE_MISMATCH: u64 = 1 << 16;
    pub const ZUPT_GNSS_CONFLICT: u64 = 1 << 17;
    pub const BARO_VERT_MISMATCH: u64 = 1 << 18;
    pub const TELEPORT_VELOCITY: u64 = 1 << 19;
    pub const CELL_WIFI_CONFLICT: u64 = 1 << 20;
    pub const GRAPH_IMPLAUSIBLE: u64 = 1 << 21;
}

/// Canonical `#[repr(C)]` FFI-safe output solution emitted by GekkZero (RFC-0001 §7.1).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PositionSolution {
    pub mono_ns: u64,
    pub utc_ns: u64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_ellipsoid_m: f64,
    pub alt_msl_m: f64,
    /// 3×3 row-major ENU position covariance (m²). Never clamped during DR!
    pub cov_enu_m2: [f64; 9],
    pub vel_enu_mps: [f32; 3],
    /// Canonical yaw CCW+ from East (rad).
    pub yaw_enu_rad: f32,
    /// Compass bearing CW+ from True North in `[0, 360)`.
    pub bearing_true_deg: f32,
    pub yaw_std_rad: f32,
    pub hpl_m: f32,
    pub vpl_m: f32,
    /// `false` on heuristic `PvtOnly` (e.g., iOS without raw GNSS).
    pub hpl_is_overbound: bool,
    pub integrity_confidence: f32,
    pub spoof_score: f32,
    pub matched_tile_id: u32,
    pub matched_edge_id: u32,
    pub edge_progress_m: f32,
    pub deck_layer: i8,
    pub integrity: IntegrityState,
    pub nav_mode: NavMode,
    pub capability_tier: CapabilityTier,
    pub continuity_break: bool,
    pub context_flags: u16,
    pub observability_mask: u32,
    pub active_fault_reasons: u64,
}

impl Default for PositionSolution {
    fn default() -> Self {
        Self {
            mono_ns: 0,
            utc_ns: 0,
            lat_deg: 0.0,
            lon_deg: 0.0,
            alt_ellipsoid_m: 0.0,
            alt_msl_m: 0.0,
            cov_enu_m2: [0.0; 9],
            vel_enu_mps: [0.0; 3],
            yaw_enu_rad: 0.0,
            bearing_true_deg: 0.0,
            yaw_std_rad: core::f32::consts::PI,
            hpl_m: 1_000.0,
            vpl_m: 1_000.0,
            hpl_is_overbound: false,
            integrity_confidence: 0.0,
            spoof_score: 0.0,
            matched_tile_id: 0,
            matched_edge_id: 0,
            edge_progress_m: 0.0,
            deck_layer: 0,
            integrity: IntegrityState::Uninit,
            nav_mode: NavMode::Initializing,
            capability_tier: CapabilityTier::PvtOnly,
            continuity_break: false,
            context_flags: 0,
            observability_mask: 0,
            active_fault_reasons: 0,
        }
    }
}

/// Phone-frame (`P`) IMU sample (specific force incl. gravity + angular velocity).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ImuSample {
    pub mono_ns: u64,
    pub accel_mps2: [f64; 3],
    pub gyro_rad_s: [f64; 3],
    /// MEMS die temperature in °C (NaN if sensor doesn't expose it; never pass CPU temp!).
    pub die_temp_c: f32,
}

/// Raw barometer sample (Android `TYPE_PRESSURE` / iOS `CMAltitudeData.pressure` ONLY).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BaroSample {
    pub mono_ns: u64,
    pub pressure_pa: f64,
    /// External ambient weather temperature (°C) for virtual-temp lapse rate.
    pub ambient_temp_c: f32,
    /// Ambient relative humidity `[0, 100]` (%).
    pub relative_humidity_pct: f32,
}

/// Magnetometer sample in phone frame `P` (µT). Never used for raw in-car heading blindly.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MagSample {
    pub mono_ns: u64,
    pub field_ut: [f32; 3],
}

/// Optional vehicle speed observation (BLE OBD-II PID `0x0D` or Android Auto `addSpeedListener`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpeedSample {
    pub mono_ns: u64,
    pub speed_mps: f64,
    pub std_mps: f64,
}

/// GNSS PVT fix (available on all platforms).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GnssFix {
    pub mono_ns: u64,
    pub utc_ns: u64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_ellipsoid_m: f64,
    pub h_acc_m: f32,
    pub v_acc_m: f32,
    pub vel_enu_mps: [f32; 3],
    pub speed_acc_mps: f32,
    pub has_velocity: bool,
    pub is_mock_or_simulated: bool,
    pub is_accessory_gnss: bool,
    /// Optional external TLS/Roughtime reference delta (`gnss_utc - ext_utc`), `NaN` if unchecked.
    pub ext_time_delta_s: f32,
}

/// Summary of Android `GnssClock` + per-band RF observations (API 33+ `RawGnss` tier).
///
/// Android convention: `t_GNSS = time_nanos - (full_bias_nanos + bias_nanos)`.
/// Higher RF input power yields **more negative** `agc_level_db` under AOSP sign convention.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RawGnssSummary {
    pub mono_ns: u64,
    pub time_nanos: i64,
    pub full_bias_nanos: i64,
    pub bias_nanos: f64,
    pub bias_unc_nanos: f64,
    pub drift_ns_per_s: f64,
    pub hw_clock_discontinuity_count: u32,
    pub band_id: u8,
    pub has_agc: bool,
    pub agc_level_db: f32,
    /// Elevation-normalized median `C/N0` residual (dB-Hz).
    pub median_cn0_resid_dbhz: f32,
    /// MAD dispersion of `C/N0` residuals across satellites (dB-Hz).
    pub cn0_mad_dbhz: f32,
    /// Mean pairwise cross-SV fading correlation `ρ̄ ∈ [-1, 1]` (`NaN` if stationary).
    pub cross_sv_fading_corr: f32,
    /// Post-fit WLS RAIM statistic `T_RAIM = vᵀ R⁻¹ v` (`NaN` if `dof < 2`).
    pub raim_t_stat: f32,
    pub raim_dof: u16,
    /// Nested or disjoint solution separation statistic `d_AB` (`NaN` if unavailable).
    pub sol_sep_d2: f32,
    pub sol_sep_dof: u16,
    /// Galileo OSNMA verdict: `0 = unavailable`, `1 = pass`, `2 = fail`.
    pub osnma_status: u8,
    pub sv_count: u16,
}

impl Default for RawGnssSummary {
    fn default() -> Self {
        Self {
            mono_ns: 0,
            time_nanos: 0,
            full_bias_nanos: 0,
            bias_nanos: 0.0,
            bias_unc_nanos: 0.0,
            drift_ns_per_s: 0.0,
            hw_clock_discontinuity_count: 0,
            band_id: 0,
            has_agc: false,
            agc_level_db: f32::NAN,
            median_cn0_resid_dbhz: 0.0,
            cn0_mad_dbhz: 4.0,
            cross_sv_fading_corr: f32::NAN,
            raim_t_stat: f32::NAN,
            raim_dof: 0,
            sol_sep_d2: f32::NAN,
            sol_sep_dof: 0,
            osnma_status: 0,
            sv_count: 0,
        }
    }
}

/// Optional coarse Cell/Wi-Fi anchor check (Android only; unavailable on iOS).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CoarseAnchor {
    pub mono_ns: u64,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub radius_m: f32,
}

/// Unified tagged sensor event pushed into the reorder buffer / engine.
#[derive(Clone, Copy, Debug)]
pub enum SensorEvent {
    Imu(ImuSample),
    Gnss(GnssFix),
    RawGnss(RawGnssSummary),
    Baro(BaroSample),
    Mag(MagSample),
    Speed(SpeedSample),
    CoarseAnchor(CoarseAnchor),
}

impl SensorEvent {
    #[inline]
    pub fn mono_ns(&self) -> u64 {
        match self {
            Self::Imu(s) => s.mono_ns,
            Self::Gnss(s) => s.mono_ns,
            Self::RawGnss(s) => s.mono_ns,
            Self::Baro(s) => s.mono_ns,
            Self::Mag(s) => s.mono_ns,
            Self::Speed(s) => s.mono_ns,
            Self::CoarseAnchor(s) => s.mono_ns,
        }
    }

    /// `false` if a value the filter integrates is non-finite or physically impossible.
    ///
    /// Only values without which the sample is useless count. Fields that may legitimately be
    /// missing (die temperature, weather, RF statistics, accuracies, velocity) are handled where
    /// they are used. A negative `h_acc_m` is how iOS marks an invalid latitude/longitude.
    /// A pressure outside 300-1200 hPa usually means that the host sends hPa instead of Pa.
    pub fn is_plausible(&self) -> bool {
        // NaN and infinities fail every comparison.
        let within = |v: f64, limit: f64| v.abs() <= limit;
        match self {
            Self::Imu(s) => {
                s.accel_mps2.iter().all(|&a| within(a, 2_000.0))
                    && s.gyro_rad_s.iter().all(|&w| within(w, 200.0))
            }
            Self::Gnss(g) => {
                within(g.lat_deg, 90.0)
                    && within(g.lon_deg, 360.0)
                    && within(g.alt_ellipsoid_m, 100_000.0)
                    && (g.h_acc_m >= 0.0 || g.h_acc_m.is_nan())
            }
            Self::Baro(b) => (30_000.0..=120_000.0).contains(&b.pressure_pa),
            Self::Speed(s) => within(s.speed_mps, 1_000.0),
            Self::CoarseAnchor(a) => within(a.lat_deg, 90.0) && within(a.lon_deg, 360.0),
            Self::RawGnss(_) | Self::Mag(_) => true,
        }
    }
}
