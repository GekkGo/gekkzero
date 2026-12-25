//! Single-owner zero-allocation `GekkZeroEngine` integrating FEJ-ESKF, baro tracker,
//! thermal spline, mount classifier, jitter buffer, and Layers 0–6 anti-spoof Trust FSM.

use gekkzero_anti_spoof::{
    AntiSpoofConfig, DetectorEvidence, LayerState, RecoveryConfig, TrustFsm,
};
use gekkzero_core::eskf::{EskfConfig, FejEskf, ShadowPropagator};
use gekkzero_core::integrity::chi2_threshold;
use gekkzero_core::integrity::Chi2Alpha;
use gekkzero_core::math::{
    EnuOrigin, Mat3, Quat, Vec3, approx_geoid_undulation_m, yaw_enu_to_bearing_true_deg,
};
use gekkzero_core::types::{
    BaroSample, CapabilityTier, CoarseAnchor, GnssFix, ImuSample, IntegrityState, MagSample,
    MountMode, NavMode, PositionSolution, RawGnssSummary, SensorEvent, SpeedSample, ThermalState,
    context_flags, observability,
};

use crate::baro::BaroTracker;
use crate::calib::{MotionCueDetector, ThermalBiasSpline};
use crate::reorder::ReorderQueue;

#[derive(Clone, Copy, Debug)]
pub struct EngineConfig {
    pub capability_tier: CapabilityTier,
    pub reorder_window_ns: u64,
    pub eskf: EskfConfig,
    pub anti_spoof: AntiSpoofConfig,
    pub recovery: RecoveryConfig,
    pub shadow_max_window_s: f64,
    pub has_raw_baro: bool,
    pub has_die_temp: bool,
    pub has_wheel_odo: bool,
    pub has_map_graph: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            capability_tier: CapabilityTier::RawGnss,
            reorder_window_ns: 60_000_000, // 60 ms
            eskf: EskfConfig::default(),
            anti_spoof: AntiSpoofConfig::default(),
            recovery: RecoveryConfig::default(),
            shadow_max_window_s: 12.0, // Capped <= 15 s (RFC §5.2 M3!)
            has_raw_baro: true,
            has_die_temp: true,
            has_wheel_odo: false,
            has_map_graph: false,
        }
    }
}

/// Complete single-owner positioning engine (`#![no_std]`, zero heap allocation).
pub struct GekkZeroEngine {
    pub cfg: EngineConfig,
    pub eskf: FejEskf,
    pub shadow: ShadowPropagator,
    pub anti_spoof: LayerState,
    pub fsm: TrustFsm,
    pub reorder: ReorderQueue,
    pub baro: BaroTracker,
    pub thermal_spline: ThermalBiasSpline,
    pub motion_cue: MotionCueDetector,
    origin: Option<EnuOrigin>,
    last_imu_ns: u64,
    last_gyro: Vec3,
    last_accel: Vec3,
    last_baro_rel_h: Option<(f64, f64, f64)>,
    last_gnss_z_for_baro: Option<(u64, f64)>,
    pending_raw_ev: Option<DetectorEvidence>,
    last_anchor: Option<CoarseAnchor>,
    last_solution: PositionSolution,
    thermal_state: ThermalState,
    context_flags: u16,
    last_spoof_score: f32,
}

impl GekkZeroEngine {
    pub fn new(cfg: EngineConfig) -> Self {
        Self {
            cfg,
            eskf: FejEskf::new(cfg.eskf),
            shadow: ShadowPropagator::new(cfg.shadow_max_window_s),
            anti_spoof: LayerState::new(cfg.anti_spoof),
            fsm: TrustFsm::new(cfg.recovery),
            reorder: ReorderQueue::new(),
            baro: BaroTracker::new(cfg.eskf.lat_deg),
            thermal_spline: ThermalBiasSpline::new(),
            motion_cue: MotionCueDetector::new(),
            origin: None,
            last_imu_ns: 0,
            last_gyro: Vec3::ZERO,
            last_accel: Vec3::new(0.0, 0.0, 9.7897),
            last_baro_rel_h: None,
            last_gnss_z_for_baro: None,
            pending_raw_ev: None,
            last_anchor: None,
            last_solution: PositionSolution::default(),
            thermal_state: ThermalState::Nominal,
            context_flags: 0,
            last_spoof_score: 0.0,
        }
    }

    pub fn set_thermal_state(&mut self, state: ThermalState) {
        self.thermal_state = state;
        if matches!(state, ThermalState::Serious | ThermalState::Critical) {
            self.context_flags |= context_flags::THERMAL_SHEDDING;
        } else {
            self.context_flags &= !context_flags::THERMAL_SHEDDING;
        }
    }

    pub fn set_transit_ambiguity(&mut self, active: bool) {
        if active {
            self.context_flags |= context_flags::TRANSIT_AMBIGUITY;
        } else {
            self.context_flags &= !context_flags::TRANSIT_AMBIGUITY;
        }
    }

    /// Push any sensor event into the bounded monotonic reorder buffer.
    #[inline]
    pub fn push_event(&mut self, ev: SensorEvent) {
        self.reorder.push(ev);
    }

    /// Drain all events up to `now_mono_ns - reorder_window_ns` and emit updated solution.
    pub fn step(&mut self, now_mono_ns: u64) -> PositionSolution {
        let cutoff = now_mono_ns.saturating_sub(self.cfg.reorder_window_ns);
        while let Some(ev) = self.reorder.pop_ready(cutoff) {
            self.process_event(ev);
        }
        self.fsm.on_tick(now_mono_ns);
        self.build_solution(now_mono_ns, false)
    }

    /// Immediately flush every buffered event (used by deterministic batch replays).
    pub fn flush(&mut self, now_mono_ns: u64) -> PositionSolution {
        while let Some(ev) = self.reorder.pop_ready(u64::MAX) {
            self.process_event(ev);
        }
        self.fsm.on_tick(now_mono_ns);
        self.build_solution(now_mono_ns, false)
    }

    fn process_event(&mut self, ev: SensorEvent) {
        match ev {
            SensorEvent::Imu(s) => self.handle_imu(&s),
            SensorEvent::Baro(s) => self.handle_baro(&s),
            SensorEvent::Mag(s) => self.handle_mag(&s),
            SensorEvent::Speed(s) => self.handle_speed(&s),
            SensorEvent::CoarseAnchor(a) => self.last_anchor = Some(a),
            SensorEvent::RawGnss(r) => self.handle_raw_gnss(&r),
            SensorEvent::Gnss(g) => self.handle_gnss(&g),
        }
    }

    fn handle_imu(&mut self, s: &ImuSample) {
        let accel = Vec3::from_array(s.accel_mps2);
        let gyro = Vec3::from_array(s.gyro_rad_s);
        let dt = if self.last_imu_ns == 0 {
            0.01
        } else {
            (s.mono_ns.saturating_sub(self.last_imu_ns)) as f64 * 1e-9
        };
        self.last_imu_ns = s.mono_ns;
        self.last_accel = accel;
        self.last_gyro = gyro;

        // Live die-temp compensation lookup
        let (tco_ba, tco_bg) = self.thermal_spline.lookup(s.die_temp_c);
        self.eskf.tco_ba = tco_ba;
        self.eskf.tco_bg = tco_bg;

        let est_speed_mps = if self.eskf.initialized {
            self.eskf.v.norm()
        } else {
            0.0
        };
        let (stationary_raw, rough_var) = self.motion_cue.update(s, dt.clamp(0.001, 0.2));
        // Highway-cruise ZUPT safety gate (RFC §4.4): smooth cruise at 72+ km/h has tiny accel/gyro
        // variance! Never fire ZUPT/ZARU unless estimated speed is genuinely near standstill.
        let stationary = stationary_raw && (!self.eskf.initialized || est_speed_mps < 2.5);
        if self.motion_cue.mount_mode == MountMode::HandheldDetached {
            self.context_flags |= context_flags::HANDHELD_DETACHED;
        } else {
            self.context_flags &= !context_flags::HANDHELD_DETACHED;
        }

        if !self.eskf.initialized {
            return;
        }

        let mount_rw_scale = match self.motion_cue.mount_mode {
            MountMode::RigidMount => 1.0,
            MountMode::DashFlat | MountMode::Cupholder => 3.0,
            MountMode::VibratingMount => 5.0,
            MountMode::PocketOrBag => 8.0,
            MountMode::HandheldDetached => 20.0,
        };
        self.eskf.propagate_imu(accel, gyro, dt, mount_rw_scale);
        self.shadow.propagate(accel, gyro, dt);

        if stationary && (self.context_flags & context_flags::TRANSIT_AMBIGUITY) == 0 {
            self.eskf.update_zupt(0.04);
            self.eskf.update_zaru(gyro, 0.0015);
            if self.fsm.state == IntegrityState::Nominal && s.die_temp_c.is_finite() {
                self.thermal_spline
                    .observe(s.die_temp_c, self.eskf.b_a, self.eskf.b_g);
            }
        } else if self.motion_cue.mount_mode != MountMode::HandheldDetached {
            let scale_r = match self.motion_cue.mount_mode {
                MountMode::RigidMount => 1.0,
                MountMode::VibratingMount => 4.0,
                MountMode::PocketOrBag => 8.0,
                _ => 2.5,
            };
            let a_lat = (accel.y - self.eskf.b_a.y).abs();
            self.eskf.update_nhc(gyro, a_lat, rough_var, scale_r, 13.82);
        }

        if self.fsm.state == IntegrityState::Nominal && self.shadow.needs_refresh() {
            self.shadow.sync_from(&self.eskf);
        }
    }

    fn handle_baro(&mut self, s: &BaroSample) {
        if let Some((rel_h, z_ref, v_rate)) = self.baro.update(s) {
            self.last_baro_rel_h = Some((rel_h, z_ref, v_rate));
            if self.eskf.initialized && (self.context_flags & context_flags::AIRBORNE_CABIN) == 0 {
                let std_m = if self.fsm.state == IntegrityState::JammedDenied {
                    1.5
                } else {
                    2.5
                };
                self.eskf.update_baro_height(rel_h, z_ref, std_m, 15.14);
            }
        } else {
            self.last_baro_rel_h = None;
        }
    }

    fn handle_mag(&mut self, _s: &MagSample) {
        // Intentionally NOT fused for raw in-car heading (chassis soft-iron + MagSafe 100-500 uT!).
        // Reserved for v0.5 opt-in .ggmag 1D scalar anomaly sequence matching inside tunnels.
    }

    fn handle_speed(&mut self, s: &SpeedSample) {
        if self.eskf.initialized {
            self.eskf
                .update_vehicle_speed(s.speed_mps, self.last_gyro, s.std_mps.max(0.2));
        }
    }

    fn handle_raw_gnss(&mut self, r: &RawGnssSummary) {
        let mut ev = self.pending_raw_ev.unwrap_or_default();
        let adapt = self.fsm.state == IntegrityState::Nominal;
        self.anti_spoof.eval_raw_gnss(r, adapt, &mut ev);
        // Android API 33+ contract: empty-measurement AGC jamming reports arrive with no GnssFix.
        if r.sv_count == 0 && ev.jamming_detected {
            self.fsm.on_gnss_evidence(r.mono_ns, &ev);
            self.pending_raw_ev = None;
        } else {
            self.pending_raw_ev = Some(ev);
        }
    }

    fn handle_gnss(&mut self, g: &GnssFix) {
        if g.is_accessory_gnss {
            self.context_flags |= context_flags::ACCESSORY_GNSS;
        } else {
            self.context_flags &= !context_flags::ACCESSORY_GNSS;
        }
        // Detect pressurized aircraft cabin
        if g.has_velocity {
            let vx = g.vel_enu_mps[0] as f64;
            let vy = g.vel_enu_mps[1] as f64;
            let spd = libm::sqrt(vx * vx + vy * vy);
            if spd > 60.0 {
                self.context_flags |= context_flags::AIRBORNE_CABIN;
            } else if spd < 45.0 {
                self.context_flags &= !context_flags::AIRBORNE_CABIN;
            }
        }

        // First clean fix initializes the local ENU tangent origin & ESKF attitude
        if !self.eskf.initialized {
            let origin = EnuOrigin::new(g.lat_deg, g.lon_deg, g.alt_ellipsoid_m);
            self.origin = Some(origin);
            let vel = if g.has_velocity {
                Vec3::new(
                    g.vel_enu_mps[0] as f64,
                    g.vel_enu_mps[1] as f64,
                    g.vel_enu_mps[2] as f64,
                )
            } else {
                Vec3::ZERO
            };
            let yaw = if g.has_velocity && (vel.x * vel.x + vel.y * vel.y) > 4.0 {
                libm::atan2(vel.y, vel.x)
            } else {
                0.0
            };
            let q_np = Quat::from_accel_and_yaw(self.last_accel, yaw);
            self.eskf.initialize(Vec3::ZERO, vel, q_np, Quat::IDENTITY);
            self.baro.anchor(self.baro.last_pressure_pa(), 0.0);
            self.shadow.sync_from(&self.eskf);
            self.fsm.notify_initialized(g.mono_ns);
            self.last_gnss_z_for_baro = Some((g.mono_ns, 0.0));
            let mut ev = self.pending_raw_ev.take().unwrap_or_default();
            if g.is_mock_or_simulated {
                ev.hard_veto = true;
                self.fsm.on_gnss_evidence(g.mono_ns, &ev);
            }
            self.last_solution = self.build_solution(g.mono_ns, false);
            return;
        }

        let origin = self.origin.unwrap();
        let meas_enu = origin.lla_to_enu(g.lat_deg, g.lon_deg, g.alt_ellipsoid_m);
        let h_sig = (g.h_acc_m.max(2.0)) as f64;
        let v_sig = (g.v_acc_m.max(4.0)) as f64;
        let mut r_pos = Mat3([
            [h_sig * h_sig, 0.0, 0.0],
            [0.0, h_sig * h_sig, 0.0],
            [0.0, 0.0, v_sig * v_sig],
        ]);
        let vel_enu = Vec3::new(
            g.vel_enu_mps[0] as f64,
            g.vel_enu_mps[1] as f64,
            g.vel_enu_mps[2] as f64,
        );
        let v_sig_g = (g.speed_acc_mps.max(0.5)) as f64;
        let vz_sig = v_sig_g * 1.5;
        let r_vel = Mat3([
            [v_sig_g * v_sig_g, 0.0, 0.0],
            [0.0, v_sig_g * v_sig_g, 0.0],
            [0.0, 0.0, vz_sig * vz_sig],
        ]);

        let mut ev = self.pending_raw_ev.take().unwrap_or_default();
        if ev.multipath_detected {
            // Inflate R_k conservatively in urban multipath canyons
            r_pos = r_pos.scale(9.0);
        }

        let pos_nis = self.eskf.gnss_pos_nis(meas_enu, r_pos);
        let vel_nis = if g.has_velocity {
            Some(self.eskf.gnss_vel_nis(vel_enu, r_vel))
        } else {
            None
        };

        // Barometer vertical-rate cross-check
        let baro_z_score = match (self.last_baro_rel_h, self.last_gnss_z_for_baro) {
            (Some((_, _, baro_vrate)), Some((prev_t, prev_z))) => {
                let dt_s = (g.mono_ns.saturating_sub(prev_t)) as f64 * 1e-9;
                if dt_s > 1.0 && dt_s < 10.0 {
                    let gnss_vrate = (meas_enu.z - prev_z) / dt_s;
                    Some((gnss_vrate - baro_vrate) / 1.5)
                } else {
                    None
                }
            }
            _ => None,
        };

        // Coarse Cell/Wi-Fi anchor conflict (Android only)
        let anchor_conflict = if let Some(a) = self.last_anchor {
            if g.mono_ns.saturating_sub(a.mono_ns) < 60_000_000_000 {
                let a_enu = origin.lla_to_enu(a.lat_deg, a.lon_deg, g.alt_ellipsoid_m);
                let dx = meas_enu.x - a_enu.x;
                let dy = meas_enu.y - a_enu.y;
                let d_xy = libm::sqrt(dx * dx + dy * dy);
                d_xy > (a.radius_m as f64 + h_sig) * 3.0 + 500.0
            } else {
                false
            }
        } else {
            false
        };

        let suppress_raw_p = matches!(
            self.fsm.state,
            IntegrityState::JammedDenied | IntegrityState::RecoveryAcquisition
        );
        // RFC §5.2 M3: strictly enforce shadow age cap (<= 12–15 s).
        // Beyond max_window_s (e.g. prolonged canyon multipath), a frozen-bias shadow detects
        // its own bias/thermal drift rather than spoofing — expire it cleanly instead of alarming!
        if self.shadow.active && self.shadow.age_s > self.shadow.max_window_s {
            if self.fsm.state == IntegrityState::DegradedMultipath {
                self.shadow.sync_from(&self.eskf);
                self.anti_spoof.reset_cusum();
            } else {
                self.shadow.active = false;
            }
        }
        let shadow_vel = if self.shadow.active
            && self.shadow.age_s >= 0.5
            && self.shadow.age_s <= self.shadow.max_window_s
        {
            Some((self.shadow.v, self.shadow.velocity_std_mps()))
        } else {
            None
        };

        let is_stationary_safe =
            self.motion_cue.is_stationary() && self.eskf.v.norm() < 2.5;
        self.anti_spoof.eval_gnss_fix(
            g,
            meas_enu,
            pos_nis,
            vel_nis,
            shadow_vel,
            is_stationary_safe,
            self.context_flags,
            baro_z_score,
            None,
            anchor_conflict,
            suppress_raw_p,
            &mut ev,
        );
        self.last_spoof_score = ev.spoof_score;

        let action = self.fsm.on_gnss_evidence(g.mono_ns, &ev);
        let mut continuity_break = false;

        if action.promote_reanchor {
            let drift_m = (meas_enu - self.eskf.p).norm();
            if drift_m > 50.0 {
                self.eskf.reset_position(meas_enu, r_pos);
                continuity_break = drift_m > 200.0;
            }
            self.shadow.sync_from(&self.eskf);
            self.anti_spoof.reset_cusum();
        } else if action.accept_gnss_pos {
            let gate = if ev.multipath_detected {
                chi2_threshold(3, Chi2Alpha::P1e2)
            } else {
                chi2_threshold(3, Chi2Alpha::P1e5)
            };
            self.eskf.update_gnss_pos(meas_enu, r_pos, gate);
        }

        if action.accept_gnss_vel && g.has_velocity {
            self.eskf
                .update_gnss_vel(vel_enu, r_vel, chi2_threshold(3, Chi2Alpha::P1e5));
        }

        if action.adapt_baselines {
            self.last_gnss_z_for_baro = Some((g.mono_ns, meas_enu.z));
            if self.shadow.needs_refresh() {
                self.shadow.sync_from(&self.eskf);
            }
        }

        self.last_solution = self.build_solution(g.mono_ns, continuity_break);
    }

    fn build_solution(&self, mono_ns: u64, continuity_break: bool) -> PositionSolution {
        let mut sol = PositionSolution {
            mono_ns,
            capability_tier: self.cfg.capability_tier,
            integrity: self.fsm.state,
            context_flags: self.context_flags,
            active_fault_reasons: self.fsm.last_fault_reasons,
            continuity_break,
            spoof_score: self.last_spoof_score,
            observability_mask: self.observability_mask(),
            ..PositionSolution::default()
        };

        let Some(origin) = self.origin else {
            return sol;
        };
        let (lat, lon, alt_ell) = origin.enu_to_lla(self.eskf.p);
        let geoid_n = approx_geoid_undulation_m(lat, lon);
        sol.lat_deg = lat;
        sol.lon_deg = lon;
        sol.alt_ellipsoid_m = alt_ell;
        sol.alt_msl_m = alt_ell - geoid_n;
        sol.cov_enu_m2 = self.eskf.pos_cov_enu().to_row_major_flat();
        sol.vel_enu_mps = [
            self.eskf.v.x as f32,
            self.eskf.v.y as f32,
            self.eskf.v.z as f32,
        ];
        let yaw = self.eskf.q_np.mul(self.eskf.q_vp.conj()).yaw_enu();
        sol.yaw_enu_rad = yaw as f32;
        sol.bearing_true_deg = yaw_enu_to_bearing_true_deg(yaw) as f32;
        sol.yaw_std_rad = self.eskf.yaw_std_rad() as f32;

        // Honest protection levels (wider on PvtOnly / degraded states; NEVER clamped!)
        let k_sigma = match self.cfg.capability_tier {
            CapabilityTier::PvtOnly => 4.5,
            CapabilityTier::RawGnss => 3.5,
            CapabilityTier::MultiAntOrOsnma => 3.0,
        };
        sol.hpl_m = self.eskf.hpl_m(k_sigma) as f32;
        sol.vpl_m = self.eskf.vpl_m(k_sigma) as f32;
        sol.hpl_is_overbound = self.cfg.capability_tier != CapabilityTier::PvtOnly;

        sol.nav_mode = if !self.eskf.initialized {
            NavMode::Initializing
        } else if self.motion_cue.is_stationary() && self.eskf.v.norm() < 2.5 {
            NavMode::StationaryZupt
        } else {
            match self.fsm.state {
                IntegrityState::JammedDenied => NavMode::DeadReckoningTunnel,
                IntegrityState::SuspectSpoof
                | IntegrityState::ConfirmedSpoof
                | IntegrityState::RecoveryAcquisition => NavMode::DeadReckoningFree,
                _ => NavMode::GnssAided,
            }
        };

        sol.integrity_confidence = match self.fsm.state {
            IntegrityState::Uninit => 0.0,
            IntegrityState::Nominal => (1.0 - self.last_spoof_score).clamp(0.7, 1.0),
            IntegrityState::DegradedMultipath => 0.55,
            IntegrityState::RecoveryAcquisition => 0.35,
            IntegrityState::JammedDenied => 0.40,
            IntegrityState::SuspectSpoof => 0.20,
            IntegrityState::ConfirmedSpoof => 0.05,
        };
        sol
    }

    fn observability_mask(&self) -> u32 {
        let mut m = observability::HAS_MOCK_FLAG;
        if self.cfg.capability_tier != CapabilityTier::PvtOnly {
            m |= observability::HAS_RAW_PR | observability::HAS_AGC | observability::HAS_BASEBAND_CN0;
        }
        if self.cfg.capability_tier == CapabilityTier::MultiAntOrOsnma {
            m |= observability::HAS_OSNMA;
        }
        if self.cfg.has_raw_baro {
            m |= observability::HAS_RAW_BARO;
        }
        if self.cfg.has_die_temp {
            m |= observability::HAS_DIE_TEMP;
        }
        if self.cfg.has_wheel_odo {
            m |= observability::HAS_WHEEL_ODO;
        }
        if self.cfg.has_map_graph {
            m |= observability::HAS_MAP_GRAPH;
        }
        m
    }

    pub fn last_solution(&self) -> &PositionSolution {
        &self.last_solution
    }
}
