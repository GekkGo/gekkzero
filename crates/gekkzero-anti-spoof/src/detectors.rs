//! Layers 0–6 multi-modal GNSS integrity detectors (RFC-0001 §5.2).
//!
//! Audit fixes applied:
//! - Exact `i128` delta for Android `full_bias_nanos` (eliminates 256 ns `f64` ULP loss!).
//! - Closed all `classify_rf_2d` dead zones so AGC never adapts toward an attacker.
//! - Layer bitmask (`layers_mask`) prevents L1+L5 dual-band events from double-counting
//!   a single layer as 2 independent layers!
//! - Never overwrites `prev_fix_enu` with rejected `hard_veto` / teleport fixes (fixes
//!   the `t=56s` clean-exit false re-entry bug!).

use gekkzero_core::integrity::{
    Chi2Alpha, TwoSidedCusum, chi2_threshold, clipped_log_odds_add, sigmoid,
};
use gekkzero_core::math::Vec3;
use gekkzero_core::types::{GnssFix, RawGnssSummary, context_flags, fault_reasons};

/// Independent detector layer bits inside `DetectorEvidence::layers_mask`.
pub const LAYER_0_BIT: u8 = 1 << 0;
pub const LAYER_1_BIT: u8 = 1 << 1;
pub const LAYER_2_BIT: u8 = 1 << 2;
pub const LAYER_3_BIT: u8 = 1 << 3;
pub const LAYER_4_BIT: u8 = 1 << 4;
pub const LAYER_5_BIT: u8 = 1 << 5;

/// The errors of fixes in quick succession repeat, so ten fixes in one second are no more evidence
/// than one. Whatever counts fixes counts at most one per interval of this length.
pub const COUNT_INTERVAL_NS: u64 = 800_000_000;

/// 2D `(ΔAGC, ΔC/N0)` RF physical-layer classification (zero dead zones!).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RfRegion {
    Nominal = 0,
    UrbanBlockage = 1,
    BroadbandJamming = 2,
    CwOrNotchedJam = 3,
    OverpowerSpoof = 4,
    AmbiguousCarryOff = 5,
}

/// Classify a single carrier band using calibrated relative deltas (`ΔAGC` in AOSP sign:
/// more negative = higher RF power; `ΔCN0` = elevation-normalized median residual in dB-Hz).
pub fn classify_rf_2d(delta_agc_db: f32, delta_cn0_dbhz: f32, cn0_mad_dbhz: f32) -> RfRegion {
    // Urban canyon / foliage / overpass: AGC stays normal or slightly higher, CN0 drops w/ high dispersion
    if delta_agc_db >= -0.8 && delta_cn0_dbhz <= -3.0 && cn0_mad_dbhz >= 2.5 {
        return RfRegion::UrbanBlockage;
    }
    // Overpowering spoofer: input power rises (AGC drops) and C/N0 climbs with it.
    if delta_agc_db <= -1.5 && delta_cn0_dbhz >= 1.0 {
        return RfRegion::OverpowerSpoof;
    }
    // Input power changed and nothing else did. Phones also change their gain with temperature, band
    // and antenna: worth a hint, no more.
    if delta_agc_db <= -1.5 && delta_cn0_dbhz > -1.0 {
        return RfRegion::AmbiguousCarryOff;
    }
    // Broadband jammer: sharp AGC drop + sharp uniform CN0 drop
    if delta_agc_db <= -3.0 && delta_cn0_dbhz <= -5.0 && cn0_mad_dbhz < 4.5 {
        return RfRegion::BroadbandJamming;
    }
    // Narrowband CW or notched jammer: strong AGC drop with lower CN0, or moderate drop with clear CN0 loss
    // (avoids tripping JammedDenied on ~3σ ambient Gaussian noise like ΔAGC=-1.0 dB, ΔCN0=-0.18 dB-Hz!).
    if delta_agc_db <= -3.0
        || (delta_agc_db <= -1.5 && delta_cn0_dbhz <= -1.5 && cn0_mad_dbhz < 4.5)
    {
        return RfRegion::CwOrNotchedJam;
    }
    // Subtle carry-off (upper-unbounded so (+4.0 dB-Hz, -0.9 dB) never falls into Nominal!)
    if delta_agc_db <= -0.8 && delta_cn0_dbhz >= 0.5 {
        return RfRegion::AmbiguousCarryOff;
    }
    RfRegion::Nominal
}

#[derive(Clone, Copy, Debug)]
pub struct AntiSpoofConfig {
    pub cusum_k: f64,
    pub cusum_h: f64,
    /// Lower limit while the radio signal hints at an attack as well (`soft_anomaly`).
    pub cusum_h_with_hint: f64,
    pub cusum_ar1_rho: f64,
    pub max_physical_speed_mps: f64,
    pub max_utc_delta_s: f64,
    /// Conservative TCXO drift budget for consumer phones swinging 45°C -> 18°C (~15 ppm).
    pub max_tcxo_drift_ns_per_s: f64,
}

impl Default for AntiSpoofConfig {
    fn default() -> Self {
        Self {
            cusum_k: 0.5,
            cusum_h: 9.0,
            cusum_h_with_hint: 5.0,
            // Velocity residuals have much weaker lag-1 correlation than pseudorange multipath;
            // ρ=0.75 attenuates sustained 2 m/s carry-offs by 0.378x and causes CUSUM to stall!
            cusum_ar1_rho: 0.25,
            max_physical_speed_mps: 300.0,
            max_utc_delta_s: 2.0,
            max_tcxo_drift_ns_per_s: 15_000.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DetectorEvidence {
    /// Bitmask of independent detector layers (`LAYER_0_BIT..LAYER_5_BIT`) — prevents double-counting!
    pub layers_mask: u8,
    pub hard_veto: bool,
    pub jamming_detected: bool,
    pub multipath_detected: bool,
    pub soft_anomaly: bool,
    pub gnss_outage_no_agc: bool,
    pub rf_clean: bool,
    pub clock_clean: bool,
    pub osnma_verified: bool,
    /// Nothing contradicts this fix, but it goes on with an accused track or has just jumped.
    pub unresolved: bool,
    pub fault_reasons: u64,
    pub spoof_score: f32,
    pub log_odds: f64,
}

impl DetectorEvidence {
    #[inline]
    pub fn independent_layers_tripped(&self) -> u8 {
        self.layers_mask.count_ones() as u8
    }
}

/// Averages the residuals of fixes that come faster than [`COUNT_INTERVAL_NS`].
#[derive(Clone, Copy, Debug)]
struct ResidualMean {
    sum: [f64; 2],
    count: u32,
    last_ns: u64,
}

impl ResidualMean {
    const fn new() -> Self {
        Self {
            sum: [0.0; 2],
            count: 0,
            last_ns: 0,
        }
    }

    /// Returns the mean once per interval.
    fn push(&mut self, mono_ns: u64, residual: [f64; 2]) -> Option<[f64; 2]> {
        self.sum = [self.sum[0] + residual[0], self.sum[1] + residual[1]];
        self.count += 1;
        if mono_ns.saturating_sub(self.last_ns) < COUNT_INTERVAL_NS {
            return None;
        }
        let count = self.count as f64;
        let mean = self.sum.map(|sum| sum / count);
        *self = Self {
            last_ns: mono_ns,
            ..Self::new()
        };
        Some(mean)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LayerState {
    pub cfg: AntiSpoofConfig,
    // Layer 0: exact i128 Android GnssClock baseline (no f64 ULP loss!)
    has_clock_baseline: bool,
    last_hw_disc_count: u32,
    last_clock_mono_ns: u64,
    last_rx_offset_i128: i128,
    last_bias_nanos: f64,
    // Layer 1: Per-band AGC baseline (up to 4 carrier bands)
    agc_baseline_db: [f32; 4],
    agc_init: [bool; 4],
    // Layer 2: Urban synthetic-low RAIM counter
    low_raim_streak: u16,
    // Layer 4: AR(1)-whitened velocity CUSUM (shadow vs GNSS)
    pub vel_cusum_x: TwoSidedCusum,
    pub vel_cusum_y: TwoSidedCusum,
    vel_residual: ResidualMean,
    // Layer 0: last *non-vetoed* trusted/candidate fix for teleport check
    has_prev_fix: bool,
    prev_fix_mono_ns: u64,
    prev_fix_enu: Vec3,
    pub log_odds_ema: f64,
}

impl LayerState {
    pub const fn new(cfg: AntiSpoofConfig) -> Self {
        Self {
            cfg,
            has_clock_baseline: false,
            last_hw_disc_count: 0,
            last_clock_mono_ns: 0,
            last_rx_offset_i128: 0,
            last_bias_nanos: 0.0,
            agc_baseline_db: [0.0; 4],
            agc_init: [false; 4],
            low_raim_streak: 0,
            vel_cusum_x: TwoSidedCusum::new(cfg.cusum_k, cfg.cusum_h, cfg.cusum_ar1_rho),
            vel_cusum_y: TwoSidedCusum::new(cfg.cusum_k, cfg.cusum_h, cfg.cusum_ar1_rho),
            vel_residual: ResidualMean::new(),
            has_prev_fix: false,
            prev_fix_mono_ns: 0,
            prev_fix_enu: Vec3::ZERO,
            log_odds_ema: -4.0,
        }
    }

    pub fn reset_cusum(&mut self) {
        self.vel_cusum_x.reset();
        self.vel_cusum_y.reset();
        self.vel_residual = ResidualMean::new();
    }

    /// Convert the remembered fix when the local ENU frame moves.
    pub fn change_frame(&mut self, to_new_frame: impl Fn(Vec3) -> Vec3) {
        self.prev_fix_enu = to_new_frame(self.prev_fix_enu);
    }

    /// Decay spoof posterior slightly during clean denied/tunnel outages.
    pub fn decay_outage(&mut self, dt_s: f64) {
        let alpha = (dt_s * 0.1).clamp(0.0, 0.2);
        self.log_odds_ema = self.log_odds_ema * (1.0 - alpha) + (-2.0) * alpha;
    }

    /// Evaluate Layer 0–2 raw GNSS summary (Android `RawGnss` / embedded).
    pub fn eval_raw_gnss(
        &mut self,
        raw: &RawGnssSummary,
        adapt_baselines: bool,
        ev: &mut DetectorEvidence,
    ) {
        let mut l0_trip = false;
        let mut l1_trip = false;
        let mut l2_trip = false;

        // Layer 0: Galileo OSNMA verdict (`1 = pass`, `2 = fail`)
        if raw.osnma_status == 2 {
            ev.hard_veto = true;
            ev.fault_reasons |= fault_reasons::OSNMA_FAIL;
            l0_trip = true;
        } else if raw.osnma_status == 1 {
            ev.osnma_verified = true;
        }

        // Layer 0: Exact i128 Android GnssClock check (`t_GNSS = time_nanos - (full_bias_nanos + bias_nanos)`)
        let rx_offset_i128 = (raw.time_nanos as i128)
            .saturating_sub(raw.full_bias_nanos as i128)
            .saturating_sub(raw.mono_ns as i128);
        if !self.has_clock_baseline || raw.hw_clock_discontinuity_count != self.last_hw_disc_count {
            self.has_clock_baseline = true;
            self.last_hw_disc_count = raw.hw_clock_discontinuity_count;
            self.last_clock_mono_ns = raw.mono_ns;
            self.last_rx_offset_i128 = rx_offset_i128;
            self.last_bias_nanos = raw.bias_nanos;
            ev.clock_clean = true;
        } else {
            let dt_s = (raw.mono_ns.saturating_sub(self.last_clock_mono_ns)) as f64 * 1e-9;
            if dt_s > 0.05 {
                let d_int = (rx_offset_i128 - self.last_rx_offset_i128) as f64;
                let d_bias = if raw.bias_nanos.is_finite() && self.last_bias_nanos.is_finite() {
                    raw.bias_nanos - self.last_bias_nanos
                } else {
                    0.0
                };
                let d_offset = (d_int - d_bias).abs();
                let bias_unc = if raw.bias_unc_nanos.is_finite() {
                    raw.bias_unc_nanos.clamp(500.0, 1e6)
                } else {
                    500.0
                };
                let allowed = self.cfg.max_tcxo_drift_ns_per_s * dt_s + bias_unc * 3.0 + 1_500.0;
                if d_offset > allowed {
                    ev.fault_reasons |= fault_reasons::CLOCK_JUMP_UNEXPLAINED;
                    l0_trip = true;
                    ev.clock_clean = false;
                } else {
                    ev.clock_clean = true;
                    // Keep rolling anchor fresh ONLY after a validated dt_s > 0.05 clean check.
                    if adapt_baselines {
                        self.last_clock_mono_ns = raw.mono_ns;
                        self.last_rx_offset_i128 = rx_offset_i128;
                        if raw.bias_nanos.is_finite() {
                            self.last_bias_nanos = raw.bias_nanos;
                        }
                    }
                }
            }
        }

        // Layer 1: 2D (ΔAGC, ΔCN0) RF region classifier
        let band = (raw.band_id as usize).min(3);
        if raw.has_agc && raw.agc_level_db.is_finite() {
            if !self.agc_init[band] {
                self.agc_baseline_db[band] = raw.agc_level_db;
                self.agc_init[band] = true;
            }
            let d_agc = raw.agc_level_db - self.agc_baseline_db[band];
            let region = classify_rf_2d(d_agc, raw.median_cn0_resid_dbhz, raw.cn0_mad_dbhz);
            match region {
                RfRegion::Nominal => {
                    ev.rf_clean = true;
                    // Strictly freeze AGC baseline outside tight clean band so mild sub-threshold
                    // interference can never slowly drag the baseline toward an attacker.
                    if adapt_baselines && d_agc.abs() < 1.0 && raw.median_cn0_resid_dbhz.abs() < 1.5
                    {
                        self.agc_baseline_db[band] =
                            0.98 * self.agc_baseline_db[band] + 0.02 * raw.agc_level_db;
                    }
                }
                RfRegion::UrbanBlockage => {
                    ev.multipath_detected = true;
                }
                RfRegion::BroadbandJamming => {
                    ev.jamming_detected = true;
                    ev.fault_reasons |= fault_reasons::RF_BROADBAND_JAMMING;
                }
                RfRegion::CwOrNotchedJam => {
                    ev.jamming_detected = true;
                    ev.fault_reasons |= fault_reasons::RF_CW_OR_NOTCHED_JAM;
                }
                RfRegion::OverpowerSpoof => {
                    ev.fault_reasons |= fault_reasons::RF_OVERPOWER_SPOOF;
                    l1_trip = true;
                }
                RfRegion::AmbiguousCarryOff => {
                    ev.soft_anomaly = true;
                    ev.log_odds = clipped_log_odds_add(ev.log_odds, 1.0, 0.8, 2.0);
                }
            }
        } else if raw.sv_count == 0 {
            // Without AGC, zero satellites indicates an outage/tunnel rather than confirmed RF jamming.
            ev.gnss_outage_no_agc = true;
        }

        // Cross-SV fading correlation (ONLY counts if NOT attenuated by gantries/overpasses!)
        if raw.cross_sv_fading_corr.is_finite()
            && raw.cross_sv_fading_corr > 0.80
            && raw.median_cn0_resid_dbhz >= -2.0
        {
            ev.fault_reasons |= fault_reasons::RF_CROSS_SV_CORR;
            l1_trip = true;
        }

        // Layer 2: Post-fit RAIM (dof >= 2 mandatory!) + Corrected Solution Separation
        if raw.raim_dof >= 2 && raw.raim_t_stat.is_finite() {
            let t_hi = chi2_threshold(raw.raim_dof as usize, Chi2Alpha::P1e4);
            let t_val = raw.raim_t_stat as f64;
            if t_val > t_hi {
                if raw.cn0_mad_dbhz >= 3.5 {
                    ev.multipath_detected = true;
                } else {
                    ev.fault_reasons |= fault_reasons::RAIM_CHI2_EXCEEDED;
                    l2_trip = true;
                }
            }
            if t_val < 0.05 * (raw.raim_dof as f64) {
                self.low_raim_streak = self.low_raim_streak.saturating_add(1);
                if self.low_raim_streak >= 30 {
                    ev.fault_reasons |= fault_reasons::RAIM_SYNTHETIC_LOW;
                    ev.soft_anomaly = true;
                    ev.log_odds = clipped_log_odds_add(ev.log_odds, 1.2, 0.6, 2.0);
                }
            } else {
                self.low_raim_streak = 0;
            }
        }
        if raw.sol_sep_dof >= 2 && raw.sol_sep_d2.is_finite() {
            let d_th = chi2_threshold(raw.sol_sep_dof as usize, Chi2Alpha::P1e5);
            if (raw.sol_sep_d2 as f64) > d_th {
                ev.fault_reasons |= fault_reasons::SOL_SEP_DIVERGENCE;
                l2_trip = true;
            }
        }

        if l0_trip && (ev.layers_mask & LAYER_0_BIT) == 0 {
            ev.layers_mask |= LAYER_0_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 3.0, 1.2, 4.0);
        }
        if l1_trip && (ev.layers_mask & LAYER_1_BIT) == 0 {
            ev.layers_mask |= LAYER_1_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.5, 1.2, 4.0);
        }
        if l2_trip && (ev.layers_mask & LAYER_2_BIT) == 0 {
            ev.layers_mask |= LAYER_2_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.5, 1.1, 4.0);
        }
    }

    /// Evaluate PVT fix across Layers 0, 3, 4, and 5 (runs on ALL platforms incl. iOS!).
    ///
    /// `fix_enu` is the position at `fix.mono_ns`; `vel_enu` with its 1σ (east, north) and the
    /// statistics are those at the filter's epoch, which is later if the fix was delivered late.
    #[allow(clippy::too_many_arguments)]
    pub fn eval_gnss_fix(
        &mut self,
        fix: &GnssFix,
        fix_enu: Vec3,
        vel_enu: Vec3,
        vel_std: [f64; 2],
        pos_nis: f64,
        vel_nis: Option<f64>,
        shadow_vel: Option<(Vec3, [f64; 2])>,
        is_stationary_zupt: bool,
        ctx_flags: u16,
        baro_vert_z_score: Option<f64>,
        specific_force_mismatch_z: Option<f64>,
        coarse_anchor_conflict: bool,
        suppress_teleport_gate: bool,
        suppress_raw_pos_nis: bool,
        recovery_disp_mismatch: bool,
        ev: &mut DetectorEvidence,
    ) {
        let mut l0_trip = false;
        let mut l3_trip = false;
        let mut l4_trip = false;
        let mut l5_trip = false;

        // Layer 0: mock flag & external TLS/Roughtime check
        if fix.is_mock_or_simulated {
            ev.hard_veto = true;
            ev.fault_reasons |= fault_reasons::MOCK_LOCATION;
            l0_trip = true;
        }
        if fix.ext_time_delta_s.is_finite()
            && (fix.ext_time_delta_s as f64).abs() > self.cfg.max_utc_delta_s
        {
            ev.hard_veto = true;
            ev.fault_reasons |= fault_reasons::UTC_TIME_JUMP;
            l0_trip = true;
        }

        // Layer 0: Physical teleport check vs last NON-VETOED fix (fixes t=56s clean-exit re-entry!)
        // Suppressed ONLY on fix #1 exiting an outage so subsequent recovery fixes stay protected.
        let mut teleport_tripped = false;
        if !suppress_teleport_gate && self.has_prev_fix {
            let dt_s = (fix.mono_ns.saturating_sub(self.prev_fix_mono_ns)) as f64 * 1e-9;
            if dt_s > 0.1 {
                let d_m = (fix_enu - self.prev_fix_enu).norm();
                let max_spd = if dt_s < 5.0 {
                    self.cfg.max_physical_speed_mps
                } else {
                    self.cfg.max_physical_speed_mps.max(350.0)
                };
                if d_m / dt_s > max_spd {
                    ev.hard_veto = true;
                    ev.fault_reasons |= fault_reasons::TELEPORT_VELOCITY;
                    l0_trip = true;
                    teleport_tripped = true;
                }
            }
        }
        // Only update `prev_fix_enu` when no detector layer rejected or flagged this fix!
        if !teleport_tripped
            && !fix.is_mock_or_simulated
            && !ev.hard_veto
            && ev.independent_layers_tripped() == 0
        {
            self.has_prev_fix = true;
            self.prev_fix_mono_ns = fix.mono_ns;
            self.prev_fix_enu = fix_enu;
        }

        // Layer 3: Filter-domain Mahalanobis NIS (suppressed vs drifted pre-tunnel `p` during
        // non-spoof outage re-acquisition, where incremental `Δp_GNSS vs Δp_INS` guards instead!).
        if !suppress_raw_pos_nis {
            let soft = chi2_threshold(3, Chi2Alpha::P1e3);
            let hard = chi2_threshold(3, Chi2Alpha::P1e5);
            if pos_nis > hard {
                ev.fault_reasons |= fault_reasons::NIS_POS_GATE;
                l3_trip = true;
            } else if pos_nis > soft {
                ev.multipath_detected = true;
            }
        } else if recovery_disp_mismatch {
            ev.fault_reasons |= fault_reasons::NIS_POS_GATE;
            l3_trip = true;
        }
        if let Some(vn) = vel_nis {
            let hard_v = chi2_threshold(3, Chi2Alpha::P1e5);
            if vn > hard_v {
                ev.fault_reasons |= fault_reasons::NIS_VEL_GATE;
                l3_trip = true;
            }
        }

        // Layer 4: Bounded shadow velocity CUSUM (detects slow frog-boil carry-off ramps!)
        if fix.has_velocity {
            if let Some((sv, [std_x, std_y])) = shadow_vel {
                let residual = [
                    (vel_enu.x - sv.x) / std_x.max(vel_std[0]),
                    (vel_enu.y - sv.y) / std_y.max(vel_std[1]),
                ];
                if let Some([ex, ey]) = self.vel_residual.push(fix.mono_ns, residual) {
                    self.vel_cusum_x.update(ex);
                    self.vel_cusum_y.update(ey);
                }
                let limit = if ev.soft_anomaly {
                    self.cfg.cusum_h_with_hint
                } else {
                    self.cfg.cusum_h
                };
                if self.vel_cusum_x.stat().max(self.vel_cusum_y.stat()) > limit {
                    ev.fault_reasons |= fault_reasons::SHADOW_CUSUM_RAMP;
                    l4_trip = true;
                }
            }
        }

        // Layer 5: Physical cross-checks
        if is_stationary_zupt
            && fix.has_velocity
            && (ctx_flags & context_flags::TRANSIT_AMBIGUITY) == 0
        {
            let vx = fix.vel_enu_mps[0] as f64;
            let vy = fix.vel_enu_mps[1] as f64;
            let spd = libm::sqrt(vx * vx + vy * vy);
            if spd > 1.5 {
                ev.fault_reasons |= fault_reasons::ZUPT_GNSS_CONFLICT;
                l5_trip = true;
            }
        }
        if (ctx_flags & context_flags::AIRBORNE_CABIN) == 0 {
            if let Some(bz) = baro_vert_z_score {
                if bz.abs() > 4.2 {
                    ev.fault_reasons |= fault_reasons::BARO_VERT_MISMATCH;
                    l5_trip = true;
                }
            }
        }
        if let Some(fz) = specific_force_mismatch_z {
            if fz > 4.2 {
                ev.fault_reasons |= fault_reasons::SPECIFIC_FORCE_MISMATCH;
                l5_trip = true;
            }
        }
        if coarse_anchor_conflict {
            ev.fault_reasons |= fault_reasons::CELL_WIFI_CONFLICT;
            l5_trip = true;
        }

        if l0_trip && (ev.layers_mask & LAYER_0_BIT) == 0 {
            ev.layers_mask |= LAYER_0_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 4.0, 1.5, 5.0);
        }
        if l3_trip && (ev.layers_mask & LAYER_3_BIT) == 0 {
            ev.layers_mask |= LAYER_3_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.5, 1.0, 3.5);
        }
        if l4_trip && (ev.layers_mask & LAYER_4_BIT) == 0 {
            ev.layers_mask |= LAYER_4_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.8, 1.2, 4.0);
        }
        if l5_trip && (ev.layers_mask & LAYER_5_BIT) == 0 {
            ev.layers_mask |= LAYER_5_BIT;
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.2, 1.0, 3.5);
        }

        if ev.osnma_verified && ev.independent_layers_tripped() == 0 {
            ev.log_odds = clipped_log_odds_add(ev.log_odds, -2.5, 1.0, 3.0);
        } else if ev.independent_layers_tripped() == 0
            && !ev.jamming_detected
            && !ev.multipath_detected
            && !ev.soft_anomaly
        {
            ev.log_odds = clipped_log_odds_add(ev.log_odds, -1.5, 0.8, 2.0);
        }

        self.log_odds_ema = (0.75 * self.log_odds_ema + 0.25 * ev.log_odds).clamp(-6.0, 8.0);
        ev.spoof_score = sigmoid(self.log_odds_ema) as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_gain_alone_is_only_a_hint() {
        for agc in [-1.6, -3.0, -6.0] {
            for cn0 in [-0.9, 0.0, 0.9] {
                let region = classify_rf_2d(agc, cn0, 2.0);
                assert_eq!(region, RfRegion::AmbiguousCarryOff, "{agc} {cn0}");
            }
            let region = classify_rf_2d(agc, 2.0, 2.0);
            assert_eq!(region, RfRegion::OverpowerSpoof, "{agc}");
            let region = classify_rf_2d(agc, -2.0, 2.0);
            assert_eq!(region, RfRegion::CwOrNotchedJam, "{agc}");
        }
        let region = classify_rf_2d(-6.0, -8.0, 2.0);
        assert_eq!(region, RfRegion::BroadbandJamming);
        assert_eq!(classify_rf_2d(-0.5, 0.0, 2.0), RfRegion::Nominal);
        assert_eq!(classify_rf_2d(0.0, -6.0, 4.0), RfRegion::UrbanBlockage);
    }
}
