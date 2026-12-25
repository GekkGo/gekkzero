//! Layers 0–6 multi-modal GNSS integrity detectors (RFC-0001 §5.2).
//!
//! Every detector emits a bounded log-odds vote plus explicit fault bitflags so a single
//! noisy sensor can never silently force `ConfirmedSpoof` (except hard provenance/crypto vetoes).

use gekkzero_core::integrity::{Chi2Alpha, TwoSidedCusum, chi2_threshold, clipped_log_odds_add, sigmoid};
use gekkzero_core::math::Vec3;
use gekkzero_core::types::{GnssFix, RawGnssSummary, context_flags, fault_reasons};

/// 2D `(ΔAGC, ΔC/N0)` RF physical-layer classification (replaces brittle `+1` slope).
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
    // Overpowering spoofer: input power rises (AGC drops) while CN0 stays steady or climbs!
    if delta_agc_db <= -1.5 && delta_cn0_dbhz >= 0.0 {
        return RfRegion::OverpowerSpoof;
    }
    // Broadband jammer: sharp AGC drop + sharp uniform CN0 drop
    if delta_agc_db <= -3.0 && delta_cn0_dbhz <= -5.0 && cn0_mad_dbhz < 4.5 {
        return RfRegion::BroadbandJamming;
    }
    // Narrowband CW or notched jammer: either strong AGC drop with mild CN0 hit or steep CN0 collapse
    if delta_agc_db <= -3.0 && delta_cn0_dbhz > -5.0 && delta_cn0_dbhz < 0.0 {
        return RfRegion::CwOrNotchedJam;
    }
    if delta_agc_db <= -0.8 && (0.5..=3.0).contains(&delta_cn0_dbhz) {
        return RfRegion::AmbiguousCarryOff;
    }
    RfRegion::Nominal
}

#[derive(Clone, Copy, Debug)]
pub struct AntiSpoofConfig {
    /// CUSUM threshold tuned higher than naive `h=4.5–6.0` (avoids 1.4–6.4 false alarms/hr).
    pub cusum_k: f64,
    pub cusum_h: f64,
    pub cusum_ar1_rho: f64,
    /// Hard teleport speed limit (m/s).
    pub max_physical_speed_mps: f64,
    /// External TLS/Roughtime tolerance (s).
    pub max_utc_delta_s: f64,
    /// Expected TCXO oscillator max drift rate (ns/s) for un-discontinued Android clocks.
    pub max_tcxo_drift_ns_per_s: f64,
}

impl Default for AntiSpoofConfig {
    fn default() -> Self {
        Self {
            cusum_k: 0.5,
            cusum_h: 9.0,
            cusum_ar1_rho: 0.75,
            max_physical_speed_mps: 300.0,
            max_utc_delta_s: 2.0,
            max_tcxo_drift_ns_per_s: 2_500.0, // ~2.5 ppm margin
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DetectorEvidence {
    /// Number of independent detector layers flagging spoof this epoch.
    pub independent_layers_tripped: u8,
    pub hard_veto: bool,
    pub jamming_detected: bool,
    pub multipath_detected: bool,
    pub rf_clean: bool,
    pub clock_clean: bool,
    pub fault_reasons: u64,
    /// Calibrated fused anomaly posterior in `[0, 1]`.
    pub spoof_score: f32,
    pub log_odds: f64,
}

/// Persistent baseline & CUSUM state for Layers 0–6 (adapted ONLY inside `Nominal`!).
#[derive(Clone, Copy, Debug)]
pub struct LayerState {
    pub cfg: AntiSpoofConfig,
    // Layer 0: Android GnssClock baseline
    has_clock_baseline: bool,
    last_hw_disc_count: u32,
    last_clock_mono_ns: u64,
    last_gnss_rx_offset_ns: f64,
    // Layer 1: Per-band AGC baseline (up to 4 carrier bands)
    agc_baseline_db: [f32; 4],
    agc_init: [bool; 4],
    // Layer 2: Urban synthetic-low RAIM counter
    low_raim_streak: u16,
    // Layer 4: AR(1)-whitened velocity CUSUM (shadow vs GNSS)
    pub vel_cusum_x: TwoSidedCusum,
    pub vel_cusum_y: TwoSidedCusum,
    // Layer 0: previous fix for kinematic teleport check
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
            last_gnss_rx_offset_ns: 0.0,
            agc_baseline_db: [0.0; 4],
            agc_init: [false; 4],
            low_raim_streak: 0,
            vel_cusum_x: TwoSidedCusum::new(cfg.cusum_k, cfg.cusum_h, cfg.cusum_ar1_rho),
            vel_cusum_y: TwoSidedCusum::new(cfg.cusum_k, cfg.cusum_h, cfg.cusum_ar1_rho),
            has_prev_fix: false,
            prev_fix_mono_ns: 0,
            prev_fix_enu: Vec3::ZERO,
            log_odds_ema: -4.0,
        }
    }

    pub fn reset_cusum(&mut self) {
        self.vel_cusum_x.reset();
        self.vel_cusum_y.reset();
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

        // Layer 0: OSNMA hard veto (only when receiver explicitly reports FAIL = 2)
        if raw.osnma_status == 2 {
            ev.hard_veto = true;
            ev.fault_reasons |= fault_reasons::OSNMA_FAIL;
            l0_trip = true;
        }

        // Layer 0: Android GnssClock check with explicit sign convention:
        // t_GNSS = time_nanos - (full_bias_nanos + bias_nanos)
        let rx_offset_ns = (raw.time_nanos as f64)
            - ((raw.full_bias_nanos as f64) + raw.bias_nanos)
            - (raw.mono_ns as f64);
        if !self.has_clock_baseline || raw.hw_clock_discontinuity_count != self.last_hw_disc_count {
            self.has_clock_baseline = true;
            self.last_hw_disc_count = raw.hw_clock_discontinuity_count;
            self.last_clock_mono_ns = raw.mono_ns;
            self.last_gnss_rx_offset_ns = rx_offset_ns;
            ev.clock_clean = true;
        } else {
            let dt_s = (raw.mono_ns.saturating_sub(self.last_clock_mono_ns)) as f64 * 1e-9;
            if dt_s > 0.05 && dt_s < 30.0 {
                let d_offset = (rx_offset_ns - self.last_gnss_rx_offset_ns).abs();
                let allowed = self.cfg.max_tcxo_drift_ns_per_s * dt_s
                    + raw.bias_unc_nanos.max(500.0) * 3.0
                    + 1_000.0;
                if d_offset > allowed {
                    ev.fault_reasons |= fault_reasons::CLOCK_JUMP_UNEXPLAINED;
                    l0_trip = true;
                    ev.clock_clean = false;
                } else {
                    ev.clock_clean = true;
                }
            }
            if adapt_baselines {
                self.last_clock_mono_ns = raw.mono_ns;
                self.last_gnss_rx_offset_ns = rx_offset_ns;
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
                    if adapt_baselines {
                        // Slow EMA ONLY inside Nominal state!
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
                    // Do not hard-trip alone; raise mild log-odds for Layer 4 corroboration.
                    ev.log_odds = clipped_log_odds_add(ev.log_odds, 1.0, 0.8, 2.0);
                }
            }
        } else if raw.sv_count == 0 {
            ev.jamming_detected = true;
            ev.fault_reasons |= fault_reasons::RF_BROADBAND_JAMMING;
        }

        // Cross-SV fading correlation (fixes M5: ONLY counts if NOT attenuated by gantries/overpasses!)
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
                // Distinguish mild multipath vs severe residual fault via MAD dispersion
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

        if l0_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 3.0, 1.2, 4.0);
        }
        if l1_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.5, 1.2, 4.0);
        }
        if l2_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.5, 1.1, 4.0);
        }
    }

    /// Evaluate PVT fix across Layers 0, 3, 4, and 5 (runs on ALL platforms incl. iOS!).
    #[allow(clippy::too_many_arguments)]
    pub fn eval_gnss_fix(
        &mut self,
        fix: &GnssFix,
        fix_enu: Vec3,
        pos_nis: f64,
        vel_nis: Option<f64>,
        shadow_vel: Option<(Vec3, f64)>,
        is_stationary_zupt: bool,
        ctx_flags: u16,
        baro_vert_z_score: Option<f64>,
        specific_force_mismatch_z: Option<f64>,
        coarse_anchor_conflict: bool,
        suppress_raw_pos_gate: bool,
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

        // Layer 0: Physical teleport check between consecutive fixes (skip right after long outage)
        if !suppress_raw_pos_gate && self.has_prev_fix {
            let dt_s = (fix.mono_ns.saturating_sub(self.prev_fix_mono_ns)) as f64 * 1e-9;
            if dt_s > 0.1 && dt_s < 5.0 {
                let d_m = (fix_enu - self.prev_fix_enu).norm();
                if d_m / dt_s > self.cfg.max_physical_speed_mps {
                    ev.hard_veto = true;
                    ev.fault_reasons |= fault_reasons::TELEPORT_VELOCITY;
                    l0_trip = true;
                }
            }
        }
        self.has_prev_fix = true;
        self.prev_fix_mono_ns = fix.mono_ns;
        self.prev_fix_enu = fix_enu;

        // Layer 3: Filter-domain Mahalanobis NIS (suppressed for raw p right after tunnel exit — C3 fix!)
        if !suppress_raw_pos_gate {
            let soft = chi2_threshold(3, Chi2Alpha::P1e3);
            let hard = chi2_threshold(3, Chi2Alpha::P1e5);
            if pos_nis > hard {
                ev.fault_reasons |= fault_reasons::NIS_POS_GATE;
                l3_trip = true;
            } else if pos_nis > soft {
                ev.multipath_detected = true;
            }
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
            if let Some((sv, s_std)) = shadow_vel {
                let sigma = s_std.max(fix.speed_acc_mps.max(0.5) as f64);
                let ex = ((fix.vel_enu_mps[0] as f64) - sv.x) / sigma;
                let ey = ((fix.vel_enu_mps[1] as f64) - sv.y) / sigma;
                let (_, tx) = self.vel_cusum_x.update(ex);
                let (_, ty) = self.vel_cusum_y.update(ey);
                if tx || ty {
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

        if l0_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 4.0, 1.5, 5.0);
        }
        if l3_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.5, 1.0, 3.5);
        }
        if l4_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.8, 1.2, 4.0);
        }
        if l5_trip {
            ev.independent_layers_tripped = ev.independent_layers_tripped.saturating_add(1);
            ev.log_odds = clipped_log_odds_add(ev.log_odds, 2.2, 1.0, 3.5);
        }

        if ev.independent_layers_tripped == 0 && !ev.jamming_detected && !ev.multipath_detected {
            ev.log_odds = clipped_log_odds_add(ev.log_odds, -1.5, 0.8, 2.0);
        }

        // Smooth posterior
        self.log_odds_ema = (0.75 * self.log_odds_ema + 0.25 * ev.log_odds).clamp(-6.0, 8.0);
        ev.spoof_score = sigmoid(self.log_odds_ema) as f32;
    }
}
