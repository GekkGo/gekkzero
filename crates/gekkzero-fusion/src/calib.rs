//! Die-temperature bias spline `b(T_imu)`, quietness cues for standstill detection,
//! and smartphone mount-mode classifier (zero heap allocation).

use gekkzero_core::math::{Vec3, clamp};
use gekkzero_core::types::MountMode;

pub const TEMP_BINS: usize = 8; // 0°C .. 70°C (10°C spacing — covers Dubai 18°C AC to 65°C windshield!)

/// Out-of-state MEMS die-temperature bias spline updated ONLY in `Nominal` ZUPT/cruise.
#[derive(Clone, Copy, Debug)]
pub struct ThermalBiasSpline {
    accel_bins: [Vec3; TEMP_BINS],
    gyro_bins: [Vec3; TEMP_BINS],
    counts: [u32; TEMP_BINS],
}

impl Default for ThermalBiasSpline {
    fn default() -> Self {
        Self::new()
    }
}

impl ThermalBiasSpline {
    pub const fn new() -> Self {
        Self {
            accel_bins: [Vec3::ZERO; TEMP_BINS],
            gyro_bins: [Vec3::ZERO; TEMP_BINS],
            counts: [0; TEMP_BINS],
        }
    }

    #[inline]
    fn temp_to_pos(temp_c: f32) -> f64 {
        clamp((temp_c as f64) / 10.0, 0.0, (TEMP_BINS - 1) as f64)
    }

    pub fn observe(&mut self, temp_c: f32, ba_resid: Vec3, bg_resid: Vec3) {
        if !temp_c.is_finite()
            || !ba_resid.x.is_finite()
            || !ba_resid.y.is_finite()
            || !ba_resid.z.is_finite()
            || !bg_resid.x.is_finite()
            || !bg_resid.y.is_finite()
            || !bg_resid.z.is_finite()
        {
            return;
        }
        let idx = (Self::temp_to_pos(temp_c) + 0.5) as usize;
        let idx = idx.min(TEMP_BINS - 1);
        let c = self.counts[idx];
        let alpha = if c == 0 {
            1.0
        } else if c < 10 {
            0.2
        } else {
            0.02
        };
        self.accel_bins[idx] = self.accel_bins[idx] * (1.0 - alpha) + ba_resid * alpha;
        self.gyro_bins[idx] = self.gyro_bins[idx] * (1.0 - alpha) + bg_resid * alpha;
        self.counts[idx] = c.saturating_add(1);
    }

    /// Linearly interpolate `(tco_ba, tco_bg)` for current die temperature `T_imu`.
    pub fn lookup(&self, temp_c: f32) -> (Vec3, Vec3) {
        if !temp_c.is_finite() {
            return (Vec3::ZERO, Vec3::ZERO);
        }
        let pos = Self::temp_to_pos(temp_c);
        let i0 = pos as usize;
        let i1 = (i0 + 1).min(TEMP_BINS - 1);
        let f = pos - (i0 as f64);
        if self.counts[i0] == 0 && self.counts[i1] == 0 {
            // Extrapolate from nearest populated bin (never cliff-drop to ZERO on empty bins!).
            let mut best_dist = usize::MAX;
            let mut best_idx: Option<usize> = None;
            let target = (pos + 0.5) as usize;
            for (k, &c) in self.counts.iter().enumerate() {
                if c > 0 {
                    let d = k.abs_diff(target);
                    if d < best_dist {
                        best_dist = d;
                        best_idx = Some(k);
                    }
                }
            }
            return match best_idx {
                Some(k) => (self.accel_bins[k], self.gyro_bins[k]),
                None => (Vec3::ZERO, Vec3::ZERO),
            };
        }
        if self.counts[i1] == 0 {
            return (self.accel_bins[i0], self.gyro_bins[i0]);
        }
        if self.counts[i0] == 0 {
            return (self.accel_bins[i1], self.gyro_bins[i1]);
        }
        let ba = self.accel_bins[i0] * (1.0 - f) + self.accel_bins[i1] * f;
        let bg = self.gyro_bins[i0] * (1.0 - f) + self.gyro_bins[i1] * f;
        (ba, bg)
    }
}

/// What to subtract from raw IMU samples, and how sure that is.
#[derive(Clone, Copy, Debug)]
pub struct ImuBias {
    pub accel: Vec3,
    pub gyro: Vec3,
    pub gyro_std: f64,
}

/// Multi-cue quietness & mount-mode detector (rejects AC/engine idle hum).
#[derive(Clone, Copy, Debug)]
pub struct MotionCueDetector {
    lp_accel: Vec3,
    lp_gyro: Vec3,
    lp_accel_norm_mean: f64,
    lp_accel_norm_var: f64,
    hp_accel_energy: f64,
    gyro_norm_ema: f64,
    quiet: bool,
    pub mount_mode: MountMode,
    initialized: bool,
}

impl Default for MotionCueDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl MotionCueDetector {
    pub const fn new() -> Self {
        Self {
            lp_accel: Vec3::ZERO,
            lp_gyro: Vec3::ZERO,
            lp_accel_norm_mean: 9.8,
            lp_accel_norm_var: 0.0,
            hp_accel_energy: 0.0,
            gyro_norm_ema: 0.0,
            quiet: false,
            mount_mode: MountMode::RigidMount,
            initialized: false,
        }
    }

    /// Feed raw accelerometer and gyro samples and the local gravity `g_local`. Returns the
    /// roughness (variance, m²/s⁴).
    pub fn update(&mut self, a: Vec3, g: Vec3, bias: &ImuBias, g_local: f64, dt_s: f64) -> f64 {
        if !self.initialized {
            self.lp_accel = a;
            self.lp_gyro = g;
            self.lp_accel_norm_mean = (a - bias.accel).norm();
            self.initialized = true;
            return 0.0;
        }
        let alpha_lp = clamp(dt_s / 0.25, 0.01, 0.5); // ~0.6–3 Hz low-pass
        let alpha_fast = clamp(dt_s / 0.10, 0.01, 0.5); // rate-independent EMA!
        let prev_lp_a = self.lp_accel;
        self.lp_accel = prev_lp_a * (1.0 - alpha_lp) + a * alpha_lp;
        self.lp_gyro = self.lp_gyro * (1.0 - alpha_lp) + g * alpha_lp;

        let lp_norm = (self.lp_accel - bias.accel).norm();
        let diff_lp = lp_norm - self.lp_accel_norm_mean;
        self.lp_accel_norm_mean += alpha_lp * diff_lp;
        self.lp_accel_norm_var =
            (1.0 - alpha_lp) * self.lp_accel_norm_var + alpha_lp * diff_lp * diff_lp;

        // High-pass energy isolates engine/road vibration without corrupting standstill test
        let hp_a = a - self.lp_accel;
        self.hp_accel_energy =
            (1.0 - alpha_fast) * self.hp_accel_energy + alpha_fast * hp_a.norm_sq();
        let g_norm = (g - bias.gyro).norm();
        self.gyro_norm_ema = (1.0 - alpha_fast) * self.gyro_norm_ema + alpha_fast * g_norm;

        // Band-limited accel variance, norm close to gravity, & bias-corr gyro ≈ 0
        let grav_ok = (lp_norm - g_local).abs() < 0.35;
        self.quiet = grav_ok
            && self.lp_accel_norm_var < 0.012
            && (self.lp_gyro - bias.gyro).norm() < 0.015 + 3.0 * bias.gyro_std;

        // Simple mount-mode classifier (protects NHC during handheld pickup!)
        self.mount_mode = if g_norm > 0.65 || self.gyro_norm_ema > 0.55 {
            MountMode::HandheldDetached
        } else if self.hp_accel_energy > 4.0 {
            MountMode::VibratingMount
        } else {
            MountMode::RigidMount
        };

        self.hp_accel_energy
    }

    /// Whether the phone could be in a standing car. A smoothly rolling car is as quiet.
    pub fn is_quiet(&self) -> bool {
        self.quiet
    }

    pub fn smooth_accel(&self) -> Vec3 {
        self.lp_accel
    }

    pub fn smooth_gyro(&self) -> Vec3 {
        self.lp_gyro
    }
}
