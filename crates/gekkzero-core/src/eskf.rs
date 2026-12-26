//! **26-Nominal / 24-Error-DoF FEJ-ESKF** (First-Estimates Jacobian Error-State Kalman Filter).
//!
//! Error state indices (`ERR_DIM = 24`):
//! - `0..3`   : `δp` (`p_P^N` ENU meters relative to local origin)
//! - `3..6`   : `δv` (`v_P^N` ENU m/s)
//! - `6..9`   : `δθ` (right-multiplicative attitude error `P → N`, `R = R̂ exp([δθ]_×)`)
//! - `9..12`  : `δb_a` (phone-frame accel bias, m/s²)
//! - `12..15` : `δb_g` (phone-frame gyro bias, rad/s)
//! - `15`     : `δb_p` (barometer pressure bias, Pa)
//! - `16`     : `δb_p_dot` (barometer drift rate, Pa/s; strong OU mean-reverting prior)
//! - `17`     : `δs_odo` (optional vehicle speed scale factor, nominal `1.0`)
//! - `18..21` : `δφ_VP` (right-multiplicative phone→vehicle mount error `R_VP = R̂_VP exp([δφ_VP]_×)`)
//! - `21`     : `δb_clk` (GNSS clock bias, meters)
//! - `22`     : `δb_clk_dot` (GNSS clock drift, m/s)
//! - `23`     : `δdt_odo` (optional OBD-II latency offset, seconds)
//!
//! Static lever arm `r_VP^V` is kept configurable (not in state) because flat yaw turns
//! only observe `r_x` via NHC (RFC-0001 §4.2 / M4).

use crate::integrity::nis;
use crate::math::{
    G_STD, Mat3, Quat, Vec3, clamp, invert_spd_small, omega_ie_enu, somigliana_gravity, wrap_pi,
};

pub const ERR_DIM: usize = 24;

pub const IDX_P: usize = 0;
pub const IDX_V: usize = 3;
pub const IDX_THETA: usize = 6;
pub const IDX_BA: usize = 9;
pub const IDX_BG: usize = 12;
pub const IDX_BP: usize = 15;
pub const IDX_BP_DOT: usize = 16;
pub const IDX_S_ODO: usize = 17;
pub const IDX_PHI_VP: usize = 18;
pub const IDX_CLK_B: usize = 21;
pub const IDX_CLK_D: usize = 22;
pub const IDX_DT_ODO: usize = 23;

#[derive(Clone, Copy, Debug)]
pub struct EskfConfig {
    pub lat_deg: f64,
    /// Static rear-axle → phone lever arm in vehicle FLU frame (m).
    pub lever_arm_vp_v: Vec3,
    /// IMU white noise density (m/s²/√Hz, rad/s/√Hz).
    pub accel_noise_std: f64,
    pub gyro_noise_std: f64,
    /// Gauss-Markov bias random-walk drivers and correlation times (s).
    pub ba_rw_std: f64,
    pub bg_rw_std: f64,
    pub tau_ba_s: f64,
    pub tau_bg_s: f64,
    pub bp_dot_rw_std: f64,
    pub tau_bp_dot_s: f64,
    pub s_odo_rw_std: f64,
    pub mount_rw_std: f64,
    pub clk_drift_rw_std: f64,
    /// Suspension body-roll compliance factor (rad per m/s² lateral accel),
    /// kept distinct from road banking slope (opposite sign in FLU!).
    pub body_roll_rad_per_mps2: f64,
}

impl Default for EskfConfig {
    fn default() -> Self {
        // Mid-range smartphone MEMS defaults (BMI263 / LSM6DSO class).
        Self {
            lat_deg: 25.2,
            lever_arm_vp_v: Vec3::new(1.8, 0.0, 0.9),
            accel_noise_std: 0.08,
            gyro_noise_std: 0.008,
            ba_rw_std: 0.003,
            bg_rw_std: 0.000_15,
            tau_ba_s: 600.0,
            tau_bg_s: 600.0,
            bp_dot_rw_std: 0.05,
            tau_bp_dot_s: 120.0,
            s_odo_rw_std: 1e-4,
            mount_rw_std: 1e-5,
            clk_drift_rw_std: 0.5,
            body_roll_rad_per_mps2: 0.007, // ~4° per 1 g
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NhcUpdateResult {
    pub residual: [f64; 2],
    pub nis: f64,
    pub accepted: bool,
}

/// Horizontal speed (m/s) and acceleration (m/s²) with their 1σ along the worst direction.
#[derive(Clone, Copy, Debug)]
pub struct HorizontalMotion {
    pub speed: f64,
    pub speed_std: f64,
    pub accel: f64,
    pub accel_std: f64,
}

/// White acceleration (m²/s³) a road vehicle may undergo unobserved: 3 m/s after 1 s, 9.5 m/s after
/// 10 s (1σ). Vertically it is far smaller.
const COAST_ACCEL_PSD: [f64; 3] = [9.0, 9.0, 0.5];
/// For so long (s) an acceleration keeps its direction. Turns its square into a noise density.
const ACCEL_HOLD_S: f64 = 1.0;
/// Gyro scale-factor error: turning the phone by 90° costs 2°.
const GYRO_SCALE_STD: f64 = 0.02;
/// A linear filter cannot make use of a worse heading (rad, 1σ).
const MAX_HEADING_STD: f64 = 0.35;
/// Braking dips the nose of a car by some 0.005 rad per m/s², but it still moves along the road. Ten
/// updates in a row see the same error, hence three times that.
const DIP_STD_PER_MPS2: f64 = 0.015;
/// Turn rate (rad/s) and tilt change (rad/√s) a road vehicle may undergo unobserved, 1σ.
const COAST_YAW_RATE: f64 = 0.3;
const COAST_TILT_RW: f64 = 0.03;
/// Noise (m) of the barometer itself. What it is wrong by on top lasts, and `std_m` allows for it.
const BARO_NOISE_M: f64 = 0.3;

/// 26-Nominal / 24-Error-DoF FEJ-ESKF (zero heap allocation).
#[derive(Clone, Debug)]
pub struct FejEskf {
    pub cfg: EskfConfig,
    // Nominal state (26 scalars)
    pub p: Vec3,
    pub v: Vec3,
    pub q_np: Quat,
    pub b_a: Vec3,
    pub b_g: Vec3,
    pub b_p: f64,
    pub b_p_dot: f64,
    pub s_odo: f64,
    pub q_vp: Quat,
    pub b_clk_m: f64,
    pub b_clk_dot_mps: f64,
    pub dt_odo_s: f64,
    // Error covariance (24×24 = 4.5 KiB)
    pub cov: [[f64; ERR_DIM]; ERR_DIM],
    // FEJ linearization anchors (prevent spurious yaw observability gain!)
    fej_p: Vec3,
    fej_v: Vec3,
    fej_q_np: Quat,
    prev_gyro: Vec3,
    prev_accel: Vec3,
    prev_dt: f64,
    has_prev_imu: bool,
    pub initialized: bool,
    /// Without a known heading `q_np` is only level, and the accelerometer cannot tell which way
    /// the car gains speed.
    pub heading_known: bool,
    /// Seconds since something other than the noise densities last set the uncertainty of the tilt.
    tilt_age_s: f64,
    /// Without a known mounting `q_vp` is meaningless and nothing may use the car's axes.
    pub mount_known: bool,
    /// Optional out-of-state die-temp compensation added directly to biases.
    pub tco_ba: Vec3,
    pub tco_bg: Vec3,
}

impl FejEskf {
    pub fn new(cfg: EskfConfig) -> Self {
        let mut s = Self {
            cfg,
            p: Vec3::ZERO,
            v: Vec3::ZERO,
            q_np: Quat::IDENTITY,
            b_a: Vec3::ZERO,
            b_g: Vec3::ZERO,
            b_p: 0.0,
            b_p_dot: 0.0,
            s_odo: 1.0,
            q_vp: Quat::IDENTITY,
            b_clk_m: 0.0,
            b_clk_dot_mps: 0.0,
            dt_odo_s: 0.0,
            cov: [[0.0; ERR_DIM]; ERR_DIM],
            fej_p: Vec3::ZERO,
            fej_v: Vec3::ZERO,
            fej_q_np: Quat::IDENTITY,
            prev_gyro: Vec3::ZERO,
            prev_accel: Vec3::ZERO,
            prev_dt: 0.01,
            has_prev_imu: false,
            initialized: false,
            heading_known: false,
            tilt_age_s: 0.0,
            mount_known: false,
            tco_ba: Vec3::ZERO,
            tco_bg: Vec3::ZERO,
        };
        s.reset_default_cov();
        s
    }

    pub fn reset_default_cov(&mut self) {
        self.cov = [[0.0; ERR_DIM]; ERR_DIM];
        for i in 0..3 {
            self.cov[IDX_P + i][IDX_P + i] = 25.0; // 5 m 1σ
            self.cov[IDX_V + i][IDX_V + i] = 4.0; // 2 m/s 1σ
            self.cov[IDX_THETA + i][IDX_THETA + i] = 0.05; // ~13° 1σ
            self.cov[IDX_BA + i][IDX_BA + i] = 0.04; // ~20 mg turn-on 1σ
            self.cov[IDX_BG + i][IDX_BG + i] = 1e-4; // ~0.57°/s turn-on 1σ
            self.cov[IDX_PHI_VP + i][IDX_PHI_VP + i] = 0.02;
        }
        self.cov[IDX_BP][IDX_BP] = 2_500.0; // 50 Pa
        self.cov[IDX_BP_DOT][IDX_BP_DOT] = 1.0;
        self.cov[IDX_S_ODO][IDX_S_ODO] = 0.000_4; // 2%
        self.cov[IDX_CLK_B][IDX_CLK_B] = 1e6;
        self.cov[IDX_CLK_D][IDX_CLK_D] = 1e4;
        self.cov[IDX_DT_ODO][IDX_DT_ODO] = 0.002_5;
    }

    pub fn initialize(&mut self, p: Vec3, v: Vec3, q_np: Quat, q_vp: Quat) {
        self.p = p;
        self.v = v;
        self.q_np = q_np.normalize();
        self.q_vp = q_vp.normalize();
        self.fej_p = self.p;
        self.fej_v = self.v;
        self.fej_q_np = self.q_np;
        self.has_prev_imu = false;
        self.initialized = true;
        self.heading_known = true;
        self.tilt_age_s = 0.0;
        self.mount_known = true;
        self.reset_default_cov();
    }

    /// Replace the default prior of [`FejEskf::initialize`] by what the first fix claims.
    /// `vel_std` is `None` if it came without a velocity: the vehicle may be at motorway speed.
    pub fn set_initial_accuracy(&mut self, h_std: f64, v_std: f64, vel_std: Option<f64>) {
        let (vel_h, vel_v) = vel_std.map_or((20.0, 2.0), |s| (s, 1.5 * s));
        for (i, (pos, vel)) in [(h_std, vel_h), (h_std, vel_h), (v_std, vel_v)]
            .into_iter()
            .enumerate()
        {
            self.cov[IDX_P + i][IDX_P + i] = pos * pos;
            self.cov[IDX_V + i][IDX_V + i] = vel * vel;
        }
    }

    /// Bridge `dt` seconds without inertial data (app suspended, sensor stalled): hold the
    /// velocity, and let the covariance grow by what the vehicle may have done meanwhile.
    pub fn coast(&mut self, dt: f64) {
        if !self.initialized || !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        (self.p, _) = self.predict_position(dt);
        self.fej_p = self.p;
        self.has_prev_imu = false;

        let bp_reach = self.cfg.tau_bp_dot_s * (1.0 - libm::exp(-dt / self.cfg.tau_bp_dot_s));
        self.b_p += self.b_p_dot * bp_reach;
        self.b_p_dot *= libm::exp(-dt / self.cfg.tau_bp_dot_s);
        self.b_clk_m += self.b_clk_dot_mps * dt;

        let mut phi = self.scalar_transition(dt);
        for r in 0..3 {
            phi[IDX_P + r][IDX_V + r] = dt;
        }
        phi[IDX_BP][IDX_BP_DOT] = bp_reach;
        self.propagate_cov(&phi);
        self.add_scalar_noise(dt, 1.0);
        self.cov[IDX_BP][IDX_BP] +=
            self.cfg.bp_dot_rw_std * self.cfg.bp_dot_rw_std * bp_reach * bp_reach * dt / 3.0;

        let up = self.q_np.to_mat3().0[2];
        let yaw_std = (COAST_YAW_RATE * dt).min(core::f64::consts::PI);
        let tilt_var = (COAST_TILT_RW * COAST_TILT_RW * dt).min(0.01);
        for i in 0..3 {
            let q = COAST_ACCEL_PSD[i] * dt;
            self.cov[IDX_V + i][IDX_V + i] += q;
            self.cov[IDX_P + i][IDX_P + i] += q * dt * dt / 3.0;
            self.cov[IDX_P + i][IDX_V + i] += q * dt / 2.0;
            self.cov[IDX_V + i][IDX_P + i] += q * dt / 2.0;
            self.cov[IDX_THETA + i][IDX_THETA + i] += tilt_var;
            for j in 0..3 {
                self.cov[IDX_THETA + i][IDX_THETA + j] += up[i] * up[j] * yaw_std * yaw_std;
            }
        }
        self.symmetrize_cov();
        self.tilt_age_s = 0.0;
        if self.phone_yaw_std() > MAX_HEADING_STD {
            self.forget_heading();
        }
    }

    /// Keep only the levelling of `q_np`.
    pub fn forget_heading(&mut self) {
        self.heading_known = false;
        // What velocity and attitude have in common comes from the heading.
        for i in 0..2 {
            for j in 0..6 {
                self.cov[IDX_V + i][IDX_THETA + j] = 0.0;
                self.cov[IDX_THETA + j][IDX_V + i] = 0.0;
            }
        }
    }

    /// Turn `q_np` by `yaw` about Up, then remove the tilt that explains the horizontal
    /// acceleration `tilt_accel` (ENU). `cov` is the covariance of what remains: that acceleration
    /// (east, north) and the yaw.
    pub fn align_heading(&mut self, yaw: f64, tilt_accel: [f64; 2], cov: Mat3) {
        let tilt = Vec3::new(-tilt_accel[1] / G_STD, tilt_accel[0] / G_STD, 0.0);
        self.q_np = Quat::exp(tilt)
            .mul(Quat::from_yaw(yaw))
            .mul(self.q_np)
            .normalize();
        self.fej_q_np = self.q_np;
        self.fej_v = self.v;
        self.fej_p = self.p;
        self.heading_known = true;
        self.tilt_age_s = 0.0;
        // An acceleration `a` and a yaw `ψ` belong to the rotation `(-a_n/g, a_e/g, ψ)` in ENU.
        let r = self.q_np.to_mat3();
        let per_g = 1.0 / G_STD;
        let to_phone = r.transpose().mul_mat(Mat3([
            [0.0, -per_g, 0.0],
            [per_g, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        ]));
        // The accelerometer bias feigns some of that acceleration, and the tilt the rest.
        let mut horizontal = r;
        horizontal.0[2] = [0.0; 3];
        let by_bias = to_phone.mul_mat(horizontal);
        let own = to_phone.mul_mat(cov).mul_mat(to_phone.transpose());
        self.derive_states(IDX_THETA, IDX_BA, by_bias, own);
    }

    /// Derive the mounting from the attitude of the car: its course and climb angle (rad), and the
    /// 1σ of roll, pitch and yaw relative to that.
    pub fn set_mount_from_course(&mut self, course: f64, climb: f64, std: [f64; 3]) {
        let q_nv = Quat::from_yaw(course).mul(Quat::exp(Vec3::new(0.0, -climb, 0.0)));
        self.q_vp = q_nv.conj().mul(self.q_np).normalize();
        self.mount_known = true;
        // `q_vp` inherits every error of `q_np`.
        let r = self.q_vp.to_mat3();
        let mut car = Mat3::ZERO;
        for (i, s) in std.into_iter().enumerate() {
            car.0[i][i] = s * s;
        }
        let own = r.transpose().mul_mat(car).mul_mat(r);
        self.derive_states(IDX_PHI_VP, IDX_THETA, Mat3::IDENTITY, own);
    }

    /// Make the errors of the three states from `idx` those of the three from `source` times `by`,
    /// plus an independent one with the covariance `own`.
    fn derive_states(&mut self, idx: usize, source: usize, by: Mat3, own: Mat3) {
        for j in (0..ERR_DIM).filter(|j| !(idx..idx + 3).contains(j)) {
            let from = Vec3::new(
                self.cov[source][j],
                self.cov[source + 1][j],
                self.cov[source + 2][j],
            );
            for (i, c) in by.mul_vec(from).to_array().into_iter().enumerate() {
                self.cov[idx + i][j] = c;
                self.cov[j][idx + i] = c;
            }
        }
        let var = by
            .mul_mat(self.cov_block(source))
            .mul_mat(by.transpose())
            .add_mat(own);
        for (i, row) in var.0.iter().enumerate() {
            self.cov[idx + i][idx..idx + 3].copy_from_slice(row);
        }
    }

    /// Take the heading from the course of the car, whose mounting is known. The levelling stays.
    pub fn align_heading_to_course(&mut self, course: f64, course_std: f64) {
        let error = wrap_pi(course - self.vehicle_yaw());
        self.q_np = Quat::from_yaw(error).mul(self.q_np).normalize();
        self.fej_q_np = self.q_np;
        self.fej_v = self.v;
        self.fej_p = self.p;
        self.heading_known = true;
        // The part of `δθ` about Up becomes that of `δφ_VP`, plus the error of the course.
        let up = self.q_np.to_mat3().0[2];
        for j in 0..ERR_DIM {
            let news: f64 = (0..3)
                .map(|k| up[k] * (self.cov[IDX_PHI_VP + k][j] - self.cov[IDX_THETA + k][j]))
                .sum();
            for i in 0..3 {
                self.cov[IDX_THETA + i][j] += up[i] * news;
            }
        }
        for row in self.cov.iter_mut() {
            let news: f64 = (0..3)
                .map(|k| up[k] * (row[IDX_PHI_VP + k] - row[IDX_THETA + k]))
                .sum();
            for i in 0..3 {
                row[IDX_THETA + i] += up[i] * news;
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                self.cov[IDX_THETA + i][IDX_THETA + j] += up[i] * up[j] * course_std * course_std;
            }
        }
        self.symmetrize_cov();
    }

    pub fn vehicle_yaw(&self) -> f64 {
        self.q_np.mul(self.q_vp.conj()).yaw_enu()
    }

    /// Replace the covariance of three states, and forget what they have in common with others.
    fn set_cov_block(&mut self, idx: usize, block: Mat3) {
        for i in idx..idx + 3 {
            for j in 0..ERR_DIM {
                self.cov[i][j] = 0.0;
                self.cov[j][i] = 0.0;
            }
        }
        for (i, row) in block.0.iter().enumerate() {
            self.cov[idx + i][idx..idx + 3].copy_from_slice(row);
        }
    }

    /// Admit that the horizontal velocity may be off by another `std_mps`.
    pub fn widen_horizontal_velocity(&mut self, std_mps: f64) {
        self.cov[IDX_V][IDX_V] += std_mps * std_mps;
        self.cov[IDX_V + 1][IDX_V + 1] += std_mps * std_mps;
    }

    /// Where the vehicle is `age_s` after the filter's epoch, and how certain that is.
    pub fn predict_position(&self, age_s: f64) -> (Vec3, Mat3) {
        let mut cov = self.pos_cov_enu();
        for (i, row) in cov.0.iter_mut().enumerate() {
            for (j, c) in row.iter_mut().enumerate() {
                *c += age_s
                    * (self.cov[IDX_P + i][IDX_V + j]
                        + self.cov[IDX_V + i][IDX_P + j]
                        + age_s * self.cov[IDX_V + i][IDX_V + j]);
            }
            row[i] += COAST_ACCEL_PSD[i] * age_s * age_s * age_s / 3.0;
        }
        (self.p + self.v.scale(age_s), cov)
    }

    /// How the vehicle moves horizontally while the accelerometer reads `accel_m`.
    pub fn horizontal_motion(&self, accel_m: Vec3) -> HorizontalMotion {
        let (a, h) = self.horizontal_accel(accel_m);
        HorizontalMotion {
            speed: libm::hypot(self.v.x, self.v.y),
            speed_std: max_horizontal_std(&self.vel_cov_enu()),
            accel: libm::hypot(a[0], a[1]),
            accel_std: max_horizontal_std(&self.projected_cov(&h)),
        }
    }

    /// East and north acceleration while the accelerometer reads `accel_m`, and its Jacobian.
    fn horizontal_accel(&self, accel_m: Vec3) -> ([f64; 2], [[f64; ERR_DIM]; 2]) {
        let r_np = self.q_np.to_mat3();
        let f = accel_m - self.b_a - self.tco_ba;
        let a = r_np.mul_vec(f);
        // ∂a/∂δθ = -R [f]_×, ∂a/∂δb_a = -R
        let da_dtheta = r_np.mul_mat(f.skew()).scale(-1.0);
        let mut h = [[0.0; ERR_DIM]; 2];
        for (i, row) in h.iter_mut().enumerate() {
            row[IDX_THETA..IDX_THETA + 3].copy_from_slice(&da_dtheta.0[i]);
            for c in 0..3 {
                row[IDX_BA + c] = -r_np.0[i][c];
            }
        }
        ([a.x, a.y], h)
    }

    /// Level the phone, given that the car's real acceleration is zero but for `std_mps2` while
    /// `accel` (m/s², in the horizontal axes of `q_np`) is felt. With a known heading, velocity
    /// updates do this.
    pub fn update_level(&mut self, accel: [f64; 2], std_mps2: f64) {
        let (_, h) = self.horizontal_accel(self.accel_at_rest());
        let v = std_mps2 * std_mps2;
        let nu = [-accel[0], -accel[1]];
        self.update_linear::<2>(&h, &nu, &[[v, 0.0], [0.0, v]], 1e6);
    }

    /// Horizontal acceleration, in the axes of `q_np`, that a reading means.
    pub fn level_accel(&self, accel_m: Vec3) -> [f64; 2] {
        self.horizontal_accel(accel_m).0
    }

    /// What the accelerometer should read in a standing car.
    fn accel_at_rest(&self) -> Vec3 {
        let up = Vec3::from_array(self.q_np.to_mat3().0[2]);
        up.scale(G_STD) + self.b_a + self.tco_ba
    }

    /// 1σ of the horizontal acceleration that tilt and accelerometer bias cause at rest.
    pub fn accel_std_mps2(&self) -> f64 {
        let up = self
            .q_np
            .conj()
            .to_mat3()
            .mul_vec(Vec3::new(0.0, 0.0, G_STD));
        self.horizontal_motion(up + self.b_a + self.tco_ba)
            .accel_std
    }

    /// `H P Hᵀ`
    fn projected_cov(&self, h: &[[f64; ERR_DIM]; 2]) -> Mat3 {
        let mut out = [[0.0; 3]; 3];
        for i in 0..2 {
            for j in 0..=i {
                let mut sum = 0.0;
                for (k, hk) in h[i].iter().enumerate().filter(|(_, hk)| **hk != 0.0) {
                    for (l, hl) in h[j].iter().enumerate() {
                        sum += hk * self.cov[k][l] * hl;
                    }
                }
                out[i][j] = sum;
                out[j][i] = sum;
            }
        }
        Mat3(out)
    }

    /// Re-anchor position cleanly on a verified continuity break (e.g., tunnel exit >200 m drift).
    pub fn reset_position(&mut self, p: Vec3, pos_cov: Mat3) {
        self.p = p;
        self.fej_p = p;
        self.set_cov_block(IDX_P, pos_cov);
    }

    /// Express the state in another local ENU frame, in which the current position is `p`. `rot`
    /// takes vectors from the old frame into the new one.
    pub fn change_frame(&mut self, p: Vec3, rot: Mat3) {
        let q = Quat::from_mat3(rot);
        self.fej_p = p + rot.mul_vec(self.fej_p - self.p);
        self.p = p;
        self.v = rot.mul_vec(self.v);
        self.fej_v = rot.mul_vec(self.fej_v);
        self.q_np = q.mul(self.q_np).normalize();
        self.fej_q_np = q.mul(self.fej_q_np).normalize();
        self.transform_cov_block(IDX_P, rot);
        self.transform_cov_block(IDX_V, rot);
    }

    /// Vehicle body forward velocity `v_V^V` in FLU frame (accounting for lever arm!).
    pub fn vehicle_velocity_v(&self, gyro_m: Vec3) -> Vec3 {
        let r_np = self.q_np.to_mat3();
        let r_vp = self.q_vp.to_mat3();
        let v_p_p = r_np.transpose().mul_vec(self.v);
        let omega_hat = gyro_m - self.b_g - self.tco_bg;
        let omega_v = r_vp.mul_vec(omega_hat);
        r_vp.mul_vec(v_p_p) - omega_v.cross(self.cfg.lever_arm_vp_v)
    }

    /// Strapdown propagation with coning/sculling midpoint, Earth rate & Coriolis,
    /// and FEJ covariance propagation (`P ← Φ P Φᵀ + Q_d`).
    ///
    /// Returns the velocity gained as the accelerometer sees it, in the frame of `q_np`.
    pub fn propagate_imu(
        &mut self,
        accel_m: Vec3,
        gyro_m: Vec3,
        dt: f64,
        mount_rw_scale: f64,
    ) -> Vec3 {
        if !self.initialized || !(dt > 0.0 && dt <= 0.5) {
            self.prev_accel = accel_m;
            self.prev_gyro = gyro_m;
            self.has_prev_imu = false;
            self.prev_dt = 0.01;
            return Vec3::ZERO;
        }
        self.tilt_age_s += dt;
        let f_hat = accel_m - self.b_a - self.tco_ba;
        let omega_hat = gyro_m - self.b_g - self.tco_bg;
        let omega_prev = if self.has_prev_imu {
            self.prev_gyro - self.b_g - self.tco_bg
        } else {
            omega_hat
        };
        let f_prev = if self.has_prev_imu {
            self.prev_accel - self.b_a - self.tco_ba
        } else {
            f_hat
        };

        let g_val = somigliana_gravity(self.cfg.lat_deg, self.p.z);
        let g_n = Vec3::new(0.0, 0.0, -g_val);
        let omega_ie_n = omega_ie_enu(self.cfg.lat_deg);

        // Two-sample coning correction using true previous interval `prev_dt`
        let dt_prev = if self.has_prev_imu {
            self.prev_dt.clamp(0.001, 0.2)
        } else {
            dt
        };
        let dtheta_prev = omega_prev.scale(dt_prev);
        let dtheta_curr = omega_hat.scale(dt);
        let coning = dtheta_prev.cross(dtheta_curr).scale(1.0 / 12.0);
        let r_np_old = self.q_np.to_mat3();
        let omega_ie_p = r_np_old.transpose().mul_vec(omega_ie_n);
        let dtheta_net = dtheta_curr + coning - omega_ie_p.scale(dt);

        // Midpoint strapdown rotation + Savage O(dt³) two-sample sculling correction
        // (avoids double-counting 0.5 * dθ × dv on top of r_mid — Audit C3 fix!).
        let dv_prev = f_prev.scale(dt_prev);
        let dv_curr = f_hat.scale(dt);
        let dv_body = (f_prev + f_hat).scale(0.5 * dt);
        let sculling = (dtheta_prev.cross(dv_curr) + dv_prev.cross(dtheta_curr)).scale(1.0 / 12.0);
        let r_mid = self.q_np.mul(Quat::exp(dtheta_net.scale(0.5))).to_mat3();
        let a_n = r_mid.mul_vec(dv_body + sculling).scale(1.0 / dt) + g_n
            - omega_ie_n.cross(self.v).scale(2.0);

        // Update nominal kinematics
        let gained = a_n.scale(dt);
        let turn = if self.heading_known {
            Mat3::IDENTITY
        } else {
            // All that is known of the velocity is that it turns with the car.
            Quat::from_yaw(r_np_old.mul_vec(dtheta_curr).z).to_mat3()
        };
        let next_velocity = |v: Vec3| {
            let v = turn.mul_vec(v) + gained;
            if self.heading_known {
                v
            } else {
                v - Vec3::new(gained.x, gained.y, 0.0)
            }
        };
        let v_old = self.v;
        let fej_v_old = self.fej_v;
        let (v_new, fej_v_new) = (next_velocity(v_old), next_velocity(fej_v_old));
        self.v = v_new;
        self.p = self.p + (v_old + self.v).scale(0.5 * dt);
        self.q_np = self.q_np.mul(Quat::exp(dtheta_net)).normalize();

        // Update scalar RW nominal states
        self.b_p += self.b_p_dot * dt;
        self.b_p_dot *= libm::exp(-dt / self.cfg.tau_bp_dot_s);
        self.b_clk_m += self.b_clk_dot_mps * dt;

        // First-Estimates Jacobian propagation (trapezoidal FEJ kinematics matching nominal)
        let r_fej = self.fej_q_np.to_mat3();
        let f_fej = f_hat;
        let dv_dtheta = r_fej.mul_mat(f_fej.skew()).scale(-dt);
        let dv_dba = r_fej.scale(-dt);
        // The exact rotation, not `I - [ω dt]×`: at 40° per step the latter shears the covariance.
        let dth_dth = Quat::exp(dtheta_net).to_mat3().transpose();

        self.fej_v = fej_v_new;
        self.fej_p = self.fej_p + (fej_v_old + self.fej_v).scale(0.5 * dt);
        self.fej_q_np = self.fej_q_np.mul(Quat::exp(dtheta_net)).normalize();

        // Sparse transition Φ = I + F*dt
        let mut phi = self.scalar_transition(dt);
        // Where the gyro bias turns a velocity that merely follows the car.
        let across = [fej_v_old.y, -fej_v_old.x, 0.0];
        for r in 0..3 {
            phi[IDX_P + r][IDX_V + r] = dt;
            phi[IDX_THETA + r][IDX_BG + r] = -dt;
            for c in 0..3 {
                if self.heading_known {
                    phi[IDX_V + r][IDX_THETA + c] = dv_dtheta.0[r][c];
                    phi[IDX_V + r][IDX_BA + c] = dv_dba.0[r][c];
                } else if r == 2 {
                    phi[IDX_V + r][IDX_BA + c] = dv_dba.0[r][c];
                } else {
                    phi[IDX_V + r][IDX_BG + c] = across[r] * r_np_old.0[2][c] * dt;
                }
                phi[IDX_V + r][IDX_V + c] = turn.0[r][c];
                phi[IDX_THETA + r][IDX_THETA + c] = dth_dth.0[r][c];
            }
        }
        self.propagate_cov(&phi);

        // Add continuous-time discretized process noise Q_d
        let accel_psd = self.cfg.accel_noise_std * self.cfg.accel_noise_std;
        let [accel_psd_h, accel_psd_v] = if self.heading_known {
            [accel_psd; 2]
        } else {
            // Its size is known as well as the levelling, its direction is not. So nobody can tell
            // which tilt would explain a climb: what a tilt adds to it is noise, too.
            let m = self.horizontal_motion(accel_m);
            let size = m.accel * m.accel + m.accel_std * m.accel_std;
            let tilt = m.accel_std / G_STD;
            [size, size * tilt * tilt].map(|a| accel_psd + a * ACCEL_HOLD_S)
        };
        let scale_noise = GYRO_SCALE_STD * GYRO_SCALE_STD * omega_hat.norm_sq();
        let qg = (self.cfg.gyro_noise_std * self.cfg.gyro_noise_std + scale_noise) * dt;
        for i in 0..3 {
            let qa = if i == 2 { accel_psd_v } else { accel_psd_h } * dt;
            self.cov[IDX_V + i][IDX_V + i] += qa;
            self.cov[IDX_P + i][IDX_P + i] += 0.25 * qa * dt * dt;
            self.cov[IDX_P + i][IDX_V + i] += 0.5 * qa * dt;
            self.cov[IDX_V + i][IDX_P + i] += 0.5 * qa * dt;
            self.cov[IDX_THETA + i][IDX_THETA + i] += qg;
        }
        self.add_scalar_noise(dt, mount_rw_scale);

        self.symmetrize_cov();
        self.prev_accel = accel_m;
        self.prev_gyro = gyro_m;
        self.prev_dt = dt;
        self.has_prev_imu = true;
        gained
    }

    /// Transition of the states that do not depend on the motion: biases, barometer and clock.
    fn scalar_transition(&self, dt: f64) -> [[f64; ERR_DIM]; ERR_DIM] {
        let mut phi = [[0.0; ERR_DIM]; ERR_DIM];
        for (i, row) in phi.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        let decay_ba = libm::exp(-dt / self.cfg.tau_ba_s);
        let decay_bg = libm::exp(-dt / self.cfg.tau_bg_s);
        for r in 0..3 {
            phi[IDX_BA + r][IDX_BA + r] = decay_ba;
            phi[IDX_BG + r][IDX_BG + r] = decay_bg;
        }
        phi[IDX_BP][IDX_BP_DOT] = dt;
        phi[IDX_BP_DOT][IDX_BP_DOT] = libm::exp(-dt / self.cfg.tau_bp_dot_s);
        phi[IDX_CLK_B][IDX_CLK_D] = dt;
        phi
    }

    /// Process noise of the biases, mount, barometer, odometer and clock.
    fn add_scalar_noise(&mut self, dt: f64, mount_rw_scale: f64) {
        let c = self.cfg;
        let mount_rw = c.mount_rw_std * mount_rw_scale;
        for i in 0..3 {
            self.cov[IDX_BA + i][IDX_BA + i] += c.ba_rw_std * c.ba_rw_std * dt;
            self.cov[IDX_BG + i][IDX_BG + i] += c.bg_rw_std * c.bg_rw_std * dt;
            self.cov[IDX_PHI_VP + i][IDX_PHI_VP + i] += mount_rw * mount_rw * dt;
        }
        self.cov[IDX_BP][IDX_BP] += 0.04 * dt; // ambient weather jitter floor
        self.cov[IDX_BP_DOT][IDX_BP_DOT] += c.bp_dot_rw_std * c.bp_dot_rw_std * dt;
        self.cov[IDX_S_ODO][IDX_S_ODO] += c.s_odo_rw_std * c.s_odo_rw_std * dt;
        self.cov[IDX_CLK_D][IDX_CLK_D] += c.clk_drift_rw_std * c.clk_drift_rw_std * dt;
    }

    /// `P ← Φ P Φᵀ`, skipping the zeros of `Φ`.
    fn propagate_cov(&mut self, phi: &[[f64; ERR_DIM]; ERR_DIM]) {
        let mut tmp = [[0.0; ERR_DIM]; ERR_DIM];
        for i in 0..ERR_DIM {
            for j in 0..ERR_DIM {
                let mut sum = 0.0;
                for k in 0..ERR_DIM {
                    if phi[i][k] != 0.0 {
                        sum += phi[i][k] * self.cov[k][j];
                    }
                }
                tmp[i][j] = sum;
            }
        }
        for i in 0..ERR_DIM {
            for j in 0..ERR_DIM {
                let mut sum = 0.0;
                for k in 0..ERR_DIM {
                    if phi[j][k] != 0.0 {
                        sum += tmp[i][k] * phi[j][k];
                    }
                }
                self.cov[i][j] = sum;
            }
        }
    }

    /// Exact finite-difference-verified NHC Jacobian (`2 × ERR_DIM`) and residual.
    pub fn nhc_residual_and_jacobian(&self, gyro_m: Vec3) -> ([f64; 2], [[f64; ERR_DIM]; 2]) {
        let r_np = self.q_np.to_mat3();
        let r_vp = self.q_vp.to_mat3();
        let v_p_p = r_np.transpose().mul_vec(self.v);
        let omega_hat = gyro_m - self.b_g - self.tco_bg;
        let r_arm = self.cfg.lever_arm_vp_v;
        let v_v = r_vp.mul_vec(v_p_p) - r_vp.mul_vec(omega_hat).cross(r_arm);
        let resid = [v_v.y, v_v.z];

        // Verified H_NHC blocks (RFC-0001 §4.4):
        // ∂v_V/∂δv     =  R_VP * R_NPᵀ
        // ∂v_V/∂δθ     =  R_VP * [v_P^P]_×
        // ∂v_V/∂δb_g   = -[r_VP]_× * R_VP
        // ∂v_V/∂δφ_VP  = -R_VP * [v_P^P]_× - [r_VP]_× * R_VP * [ω̂]_×
        let j_v = r_vp.mul_mat(r_np.transpose());
        let j_theta = r_vp.mul_mat(v_p_p.skew());
        let j_bg = r_arm.skew().mul_mat(r_vp).scale(-1.0);
        let j_phi = j_theta
            .scale(-1.0)
            .sub_mat(r_arm.skew().mul_mat(r_vp).mul_mat(omega_hat.skew()));

        let mut h = [[0.0; ERR_DIM]; 2];
        for (row_idx, h_row) in h.iter_mut().enumerate() {
            let rr = row_idx + 1; // S_yz picks y (1) and z (2)
            h_row[IDX_V..(IDX_V + 3)].copy_from_slice(&j_v.0[rr]);
            h_row[IDX_THETA..(IDX_THETA + 3)].copy_from_slice(&j_theta.0[rr]);
            h_row[IDX_BG..(IDX_BG + 3)].copy_from_slice(&j_bg.0[rr]);
            h_row[IDX_PHI_VP..(IDX_PHI_VP + 3)].copy_from_slice(&j_phi.0[rr]);
        }
        (resid, h)
    }

    /// Apply dynamic Non-Holonomic Constraint update (`v_y^V = 0, v_z^V = 0`). `accel_v` is the
    /// specific force along the axes of the car.
    pub fn update_nhc(
        &mut self,
        gyro_m: Vec3,
        accel_v: Vec3,
        roughness_var: f64,
        scale_r: f64,
        nis_gate: f64,
    ) -> NhcUpdateResult {
        let v_v = self.vehicle_velocity_v(gyro_m);
        let usable = self.heading_known && self.mount_known;
        if !usable || v_v.x.abs() < 1.5 || accel_v.y.abs() > 4.0 {
            return NhcUpdateResult {
                residual: [v_v.y, v_v.z],
                nis: 0.0,
                accepted: false,
            };
        }
        let (resid, h) = self.nhc_residual_and_jacobian(gyro_m);
        let omega_z = (self.q_vp.to_mat3().mul_vec(gyro_m - self.b_g - self.tco_bg))
            .z
            .abs();
        let lat_term = 0.04 * v_v.x.abs() * omega_z;
        let bank_term = 0.05 * accel_v.y;
        let dip_term = DIP_STD_PER_MPS2 * accel_v.x * v_v.x;
        let var_y = (0.15 * 0.15 + lat_term * lat_term + bank_term * bank_term) * scale_r;
        let var_z = (0.12 * 0.12 + 0.08 * roughness_var.max(0.0) + dip_term * dip_term) * scale_r;
        let r = [[var_y, 0.0], [0.0, var_z]];
        // Measurement is z = 0, so innovation ν = 0 - h(x) = -resid
        let nu = [-resid[0], -resid[1]];
        let (nis_val, ok) = self.update_linear::<2>(&h, &nu, &r, nis_gate);
        NhcUpdateResult {
            residual: resid,
            nis: nis_val,
            accepted: ok,
        }
    }

    /// Zero-Velocity Update (`v_P^N = 0`).
    pub fn update_zupt(&mut self, std_mps: f64) -> f64 {
        let mut h = [[0.0; ERR_DIM]; 3];
        for i in 0..3 {
            h[i][IDX_V + i] = 1.0;
        }
        let nu = [-self.v.x, -self.v.y, -self.v.z];
        let v = std_mps * std_mps;
        let r = [[v, 0.0, 0.0], [0.0, v, 0.0], [0.0, 0.0, v]];
        self.update_linear::<3>(&h, &nu, &r, 1e6).0
    }

    /// Zero-Angular-Rate Update (`ω_m = b_g + tco_bg`).
    pub fn update_zaru(&mut self, gyro_m: Vec3, std_rad_s: f64) -> f64 {
        let mut h = [[0.0; ERR_DIM]; 3];
        for i in 0..3 {
            h[i][IDX_BG + i] = 1.0;
        }
        let nu_v = gyro_m - self.b_g - self.tco_bg;
        let nu = [nu_v.x, nu_v.y, nu_v.z];
        let v = std_rad_s * std_rad_s;
        let r = [[v, 0.0, 0.0], [0.0, v, 0.0], [0.0, 0.0, v]];
        self.update_linear::<3>(&h, &nu, &r, 1e6).0
    }

    /// GNSS 3D position update with explicit caller-supplied NIS gate.
    pub fn update_gnss_pos(&mut self, meas_enu: Vec3, r_pos: Mat3, nis_gate: f64) -> (f64, bool) {
        let mut h = [[0.0; ERR_DIM]; 3];
        for i in 0..3 {
            h[i][IDX_P + i] = 1.0;
        }
        let nu = [
            meas_enu.x - self.p.x,
            meas_enu.y - self.p.y,
            meas_enu.z - self.p.z,
        ];
        self.update_linear::<3>(&h, &nu, &r_pos.0, nis_gate)
    }

    /// GNSS 3D velocity update (unaffected by accumulated DR position drift — critical at tunnel exit!).
    pub fn update_gnss_vel(&mut self, meas_vel: Vec3, r_vel: Mat3, nis_gate: f64) -> (f64, bool) {
        let mut h = [[0.0; ERR_DIM]; 3];
        for i in 0..3 {
            h[i][IDX_V + i] = 1.0;
        }
        let nu = [
            meas_vel.x - self.v.x,
            meas_vel.y - self.v.y,
            meas_vel.z - self.v.z,
        ];
        self.update_linear::<3>(&h, &nu, &r_vel.0, nis_gate)
    }

    /// Tie the barometer to the present height, for a tracker that was just anchored at `p.z`.
    ///
    /// The anchored reference repeats the current height error, so it holds no news about the
    /// height itself: `δb_p` becomes a copy of `δp_z`, plus 1 Pa of its own.
    pub fn anchor_baro(&mut self, m_per_pa: f64) {
        let pa_per_m = 1.0 / m_per_pa;
        self.b_p = 0.0;
        for j in 0..ERR_DIM {
            self.cov[IDX_BP][j] = pa_per_m * self.cov[IDX_P + 2][j];
        }
        for row in self.cov.iter_mut() {
            row[IDX_BP] = pa_per_m * row[IDX_P + 2];
        }
        self.cov[IDX_BP][IDX_BP] += 1.0;
    }

    /// Differential barometric altitude update relative to anchored reference `(p_ref, z_ref)`:
    /// `z_ref + rel_h = p_z - m_per_pa * b_p`.
    pub fn update_baro_height(
        &mut self,
        rel_h_baro_m: f64,
        z_ref_m: f64,
        m_per_pa: f64,
        std_m: f64,
        nis_gate: f64,
    ) -> (f64, bool) {
        let mut h = [[0.0; ERR_DIM]; 1];
        h[0][IDX_P + 2] = 1.0;
        h[0][IDX_BP] = -m_per_pa;
        let nu = [(z_ref_m + rel_h_baro_m) - (self.p.z - m_per_pa * self.b_p)];
        let (z, b) = (IDX_P + 2, IDX_BP);
        let expected_var = self.cov[z][z]
            + m_per_pa * (m_per_pa * self.cov[b][b] - self.cov[z][b] - self.cov[b][z]);
        if nu[0] * nu[0] > 9.0 * (expected_var + BARO_NOISE_M * BARO_NOISE_M) {
            // The car would have had to jump: it was the pressure in the cabin.
            let step_pa = nu[0] / m_per_pa;
            self.cov[b][b] += step_pa * step_pa;
        }
        let r = [[std_m * std_m]];
        self.update_linear::<1>(&h, &nu, &r, nis_gate)
    }

    /// Optional vehicle speed sensor (OBD-II / Android Auto) in vehicle `+X_V` axis.
    pub fn update_vehicle_speed(
        &mut self,
        speed_mps: f64,
        gyro_m: Vec3,
        std_mps: f64,
    ) -> (f64, bool) {
        let (forward, v_x) = if self.mount_known && self.heading_known {
            let r_np = self.q_np.to_mat3();
            let j_v = self.q_vp.to_mat3().mul_mat(r_np.transpose());
            (
                Vec3::from_array(j_v.0[0]),
                self.vehicle_velocity_v(gyro_m).x,
            )
        } else {
            // Cars move along their axis.
            let speed = libm::hypot(self.v.x, self.v.y);
            if speed < 1.0 {
                return (0.0, false);
            }
            (Vec3::new(self.v.x, self.v.y, 0.0).scale(1.0 / speed), speed)
        };
        let mut h = [[0.0; ERR_DIM]; 1];
        for (c, j) in forward.to_array().into_iter().enumerate() {
            h[0][IDX_V + c] = self.s_odo * j;
        }
        h[0][IDX_S_ODO] = v_x;
        let nu = [speed_mps - self.s_odo * v_x];
        let r = [[std_mps * std_mps]];
        self.update_linear::<1>(&h, &nu, &r, 25.0)
    }

    /// Compute pre-fit NIS for a GNSS position measurement *without* updating state.
    pub fn gnss_pos_nis(&self, meas_enu: Vec3, r_pos: Mat3) -> f64 {
        let nu = [
            meas_enu.x - self.p.x,
            meas_enu.y - self.p.y,
            meas_enu.z - self.p.z,
        ];
        let mut s = r_pos.0;
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += self.cov[IDX_P + i][IDX_P + j];
            }
        }
        nis::<3>(&nu, &s).unwrap_or(f64::INFINITY)
    }

    /// Compute pre-fit NIS for a GNSS velocity measurement *without* updating state.
    pub fn gnss_vel_nis(&self, meas_vel: Vec3, r_vel: Mat3) -> f64 {
        let nu = [
            meas_vel.x - self.v.x,
            meas_vel.y - self.v.y,
            meas_vel.z - self.v.z,
        ];
        let mut s = r_vel.0;
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += self.cov[IDX_V + i][IDX_V + j];
            }
        }
        nis::<3>(&nu, &s).unwrap_or(f64::INFINITY)
    }

    /// Core Joseph-form Kalman update (`zero heap alloc`).
    fn update_linear<const M: usize>(
        &mut self,
        h: &[[f64; ERR_DIM]; M],
        nu: &[f64; M],
        r: &[[f64; M]; M],
        nis_gate: f64,
    ) -> (f64, bool) {
        // S = H P Hᵀ + R
        let mut ph_t = [[0.0; M]; ERR_DIM];
        for i in 0..ERR_DIM {
            for m in 0..M {
                let mut sum = 0.0;
                for k in 0..ERR_DIM {
                    if h[m][k] != 0.0 {
                        sum += self.cov[i][k] * h[m][k];
                    }
                }
                ph_t[i][m] = sum;
            }
        }
        let mut s = *r;
        for i in 0..M {
            for j in 0..M {
                let mut sum = 0.0;
                for k in 0..ERR_DIM {
                    if h[i][k] != 0.0 {
                        sum += h[i][k] * ph_t[k][j];
                    }
                }
                s[i][j] += sum;
            }
        }
        let nis_val = match nis::<M>(nu, &s) {
            Some(v) => v,
            None => return (f64::INFINITY, false),
        };
        if nis_val > nis_gate {
            return (nis_val, false);
        }
        let s_inv = match invert_spd_small::<M>(&s) {
            Some(inv) => inv,
            None => return (f64::INFINITY, false),
        };
        // K = P Hᵀ S⁻¹
        let mut k_gain = [[0.0; M]; ERR_DIM];
        for i in 0..ERR_DIM {
            for j in 0..M {
                let mut sum = 0.0;
                for m in 0..M {
                    sum += ph_t[i][m] * s_inv[m][j];
                }
                k_gain[i][j] = sum;
            }
        }
        // δx = K ν
        let mut dx = [0.0; ERR_DIM];
        for i in 0..ERR_DIM {
            let mut sum = 0.0;
            for m in 0..M {
                sum += k_gain[i][m] * nu[m];
            }
            dx[i] = sum;
        }
        // Joseph form: P ← (I - KH) P (I - KH)ᵀ + K R Kᵀ
        let mut i_kh = [[0.0; ERR_DIM]; ERR_DIM];
        for i in 0..ERR_DIM {
            i_kh[i][i] = 1.0;
            for j in 0..ERR_DIM {
                let mut kh = 0.0;
                for m in 0..M {
                    if h[m][j] != 0.0 {
                        kh += k_gain[i][m] * h[m][j];
                    }
                }
                i_kh[i][j] -= kh;
            }
        }
        let mut tmp = [[0.0; ERR_DIM]; ERR_DIM];
        for i in 0..ERR_DIM {
            for j in 0..ERR_DIM {
                let mut sum = 0.0;
                for k in 0..ERR_DIM {
                    sum += i_kh[i][k] * self.cov[k][j];
                }
                tmp[i][j] = sum;
            }
        }
        let mut new_p = [[0.0; ERR_DIM]; ERR_DIM];
        for i in 0..ERR_DIM {
            for j in 0..ERR_DIM {
                let mut sum = 0.0;
                for k in 0..ERR_DIM {
                    sum += tmp[i][k] * i_kh[j][k];
                }
                // + K R Kᵀ
                let mut krk = 0.0;
                for a in 0..M {
                    let mut kr_a = 0.0;
                    for b in 0..M {
                        kr_a += k_gain[i][b] * r[b][a];
                    }
                    krk += kr_a * k_gain[j][a];
                }
                new_p[i][j] = sum + krk;
            }
        }
        self.cov = new_p;
        self.symmetrize_cov();
        self.inject_error_state(&dx);
        (nis_val, true)
    }

    fn inject_error_state(&mut self, dx: &[f64; ERR_DIM]) {
        self.p = self.p + Vec3::new(dx[IDX_P], dx[IDX_P + 1], dx[IDX_P + 2]);
        self.v = self.v + Vec3::new(dx[IDX_V], dx[IDX_V + 1], dx[IDX_V + 2]);
        let dtheta = Vec3::new(dx[IDX_THETA], dx[IDX_THETA + 1], dx[IDX_THETA + 2]);
        self.q_np = self.q_np.mul(Quat::exp(dtheta)).normalize();
        self.b_a = self.b_a + Vec3::new(dx[IDX_BA], dx[IDX_BA + 1], dx[IDX_BA + 2]);
        self.b_g = self.b_g + Vec3::new(dx[IDX_BG], dx[IDX_BG + 1], dx[IDX_BG + 2]);
        self.b_p += dx[IDX_BP];
        self.b_p_dot += dx[IDX_BP_DOT];
        self.s_odo = clamp(self.s_odo + dx[IDX_S_ODO], 0.85, 1.15);
        let dphi_vp = Vec3::new(dx[IDX_PHI_VP], dx[IDX_PHI_VP + 1], dx[IDX_PHI_VP + 2]);
        self.q_vp = self.q_vp.mul(Quat::exp(dphi_vp)).normalize();
        self.b_clk_m += dx[IDX_CLK_B];
        self.b_clk_dot_mps += dx[IDX_CLK_D];
        self.dt_odo_s = clamp(self.dt_odo_s + dx[IDX_DT_ODO], -0.5, 0.5);
        // Re-align FEJ attitude only if a large correction occurred on initial convergence
        if dtheta.norm() > 0.2 {
            self.fej_q_np = self.q_np;
        }
        // Full-matrix attitude reset Jacobian P ← G P Gᵀ for both `q_np` (δθ) and `q_vp` (δφ_VP).
        self.apply_attitude_reset_jacobian(IDX_THETA, dtheta);
        self.apply_attitude_reset_jacobian(IDX_PHI_VP, dphi_vp);
        self.symmetrize_cov();
    }

    fn apply_attitude_reset_jacobian(&mut self, idx: usize, dtheta: Vec3) {
        self.transform_cov_block(idx, Mat3::IDENTITY.add_mat(dtheta.scale(-0.5).skew()));
    }

    /// `P ← G P Gᵀ` for a `G` that is `g_mat` on the three states from `idx` and identity elsewhere.
    fn transform_cov_block(&mut self, idx: usize, g_mat: Mat3) {
        let g_t = g_mat.transpose();
        for j in 0..ERR_DIM {
            let v = [self.cov[idx][j], self.cov[idx + 1][j], self.cov[idx + 2][j]];
            for r in 0..3 {
                self.cov[idx + r][j] =
                    g_mat.0[r][0] * v[0] + g_mat.0[r][1] * v[1] + g_mat.0[r][2] * v[2];
            }
        }
        for row in self.cov.iter_mut() {
            let v = [row[idx], row[idx + 1], row[idx + 2]];
            for c in 0..3 {
                row[idx + c] = v[0] * g_t.0[0][c] + v[1] * g_t.0[1][c] + v[2] * g_t.0[2][c];
            }
        }
    }

    fn symmetrize_cov(&mut self) {
        for i in 0..ERR_DIM {
            self.cov[i][i] = self.cov[i][i].max(1e-12);
            for j in (i + 1)..ERR_DIM {
                let s = 0.5 * (self.cov[i][j] + self.cov[j][i]);
                self.cov[i][j] = s;
                self.cov[j][i] = s;
            }
        }
    }

    /// Whether position and velocity still belong to this planet, and so does their uncertainty.
    ///
    /// Shocks at the end of the sensor range can wear out the precision of the covariance, and from
    /// then on every update makes it worse.
    pub fn is_sane(&self) -> bool {
        self.p.norm() <= 2e7
            && self.v.norm() <= 1e4
            && (IDX_P..IDX_THETA).all(|i| (0.0..=1e14).contains(&self.cov[i][i]))
            && self.cov.iter().flatten().all(|c| c.is_finite())
    }

    pub fn pos_cov_enu(&self) -> Mat3 {
        self.cov_block(IDX_P)
    }

    pub fn vel_cov_enu(&self) -> Mat3 {
        self.cov_block(IDX_V)
    }

    /// Largest 1σ of a gyro bias component.
    pub fn gyro_bias_std(&self) -> f64 {
        let var = (0..3).fold(0.0_f64, |m, i| m.max(self.cov[IDX_BG + i][IDX_BG + i]));
        libm::sqrt(var)
    }

    /// 1σ of the turn rate about ENU Up that the gyro bias feigns.
    pub fn turn_rate_std(&self) -> f64 {
        self.std_along_up(IDX_BG)
    }

    /// 1σ (rad) of the rotation of `q_np` about ENU Up, whatever the mounting.
    pub fn phone_yaw_std(&self) -> f64 {
        self.std_along_up(IDX_THETA)
    }

    /// 1σ along ENU Up of three states given in the phone frame.
    fn std_along_up(&self, idx: usize) -> f64 {
        let up = Vec3::from_array(self.q_np.to_mat3().0[2]);
        libm::sqrt(up.dot(self.cov_block(idx).mul_vec(up)).max(0.0))
    }

    fn cov_block(&self, idx: usize) -> Mat3 {
        let mut m = [[0.0; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            row.copy_from_slice(&self.cov[idx + i][idx..idx + 3]);
        }
        Mat3(m)
    }

    /// 1σ of the vehicle's yaw about ENU Up, at most π.
    ///
    /// `R_NV = R_NP R_VPᵀ` has the error `δθ - δφ_VP` in the phone frame; its component along Up is
    /// the heading error, whichever phone axis happens to point up.
    pub fn yaw_std_rad(&self) -> f64 {
        let up = self.q_np.to_mat3().0[2];
        let mut var = 0.0;
        for i in 0..3 {
            for j in 0..3 {
                var += up[i]
                    * up[j]
                    * (self.cov[IDX_THETA + i][IDX_THETA + j]
                        + self.cov[IDX_PHI_VP + i][IDX_PHI_VP + j]
                        - self.cov[IDX_THETA + i][IDX_PHI_VP + j]
                        - self.cov[IDX_PHI_VP + i][IDX_THETA + j]);
            }
        }
        libm::sqrt(var.max(0.0)).min(core::f64::consts::PI)
    }

    /// Horizontal protection-level proxy (`k * sqrt(λ_max(P_2D))`).
    pub fn hpl_m(&self, k_sigma: f64) -> f64 {
        k_sigma * max_horizontal_std(&self.pos_cov_enu())
    }

    pub fn vpl_m(&self, k_sigma: f64) -> f64 {
        k_sigma * libm::sqrt(self.cov[IDX_P + 2][IDX_P + 2].max(0.0))
    }
}

/// 1σ along the worst horizontal direction, `sqrt(λ_max(P_2D))`.
pub fn max_horizontal_std(cov_enu: &Mat3) -> f64 {
    let [[a, b, _], [_, d, _], _] = cov_enu.0;
    let mean = 0.5 * (a + d);
    let diff = 0.5 * (a - d);
    libm::sqrt((mean + libm::sqrt(diff * diff + b * b)).max(0.0))
}

/// States a velocity propagated from the IMU alone depends on: velocity, attitude, both biases.
const INS_DIM: usize = IDX_BP - IDX_V;
/// The filter's noise densities are 20-60 times those of a phone's datasheet. In simulated drives
/// that made its tilt and bias uncertainty 4-5 times the real error; keep a margin of two. Only what
/// it starts with is real, and wears off within seconds.
const TILT_STD_SCALE: f64 = 0.4;
const FRESH_TILT_STD_SCALE: f64 = 2.5;
const SETTLING_S: f64 = 3.0;

/// Bounded frozen-bias shadow propagator (`L ≤ 15 s`, RFC-0001 §5.2 M3).
/// Prevents slow carry-off spoof ramps from silently poisoning the live ESKF's biases.
/// Compares **velocity** (`O(L)`) instead of cubic-drifting position (`O(L³)`).
#[derive(Clone, Copy, Debug)]
pub struct ShadowPropagator {
    pub active: bool,
    pub age_s: f64,
    pub max_window_s: f64,
    pub v: Vec3,
    pub q_np: Quat,
    heading_known: bool,
    b_a: Vec3,
    b_g: Vec3,
    lat_deg: f64,
    /// By how much to scale the filter's uncertainty of tilt and biases, and the acceleration error
    /// that they then caused at the last sync.
    tilt_scale: f64,
    accel_std: f64,
    /// Covariance and attitude at the last sync, and what the error has gone through since.
    cov0: [[f64; INS_DIM]; INS_DIM],
    r0: Mat3,
    /// `∫ f dt`, `∫ R dt` and `∫ [f]_× (∫ R dt) dt` with `f` the specific force in ENU.
    int_f: Vec3,
    int_r: Mat3,
    int_f_r: Mat3,
}

impl ShadowPropagator {
    pub const fn new(max_window_s: f64) -> Self {
        Self {
            active: false,
            age_s: 0.0,
            max_window_s,
            v: Vec3::ZERO,
            q_np: Quat::IDENTITY,
            heading_known: false,
            b_a: Vec3::ZERO,
            b_g: Vec3::ZERO,
            lat_deg: 25.2,
            tilt_scale: 1.0,
            accel_std: 0.0,
            cov0: [[0.0; INS_DIM]; INS_DIM],
            r0: Mat3::IDENTITY,
            int_f: Vec3::ZERO,
            int_r: Mat3::ZERO,
            int_f_r: Mat3::ZERO,
        }
    }

    pub fn sync_from(&mut self, eskf: &FejEskf) {
        let tilt_scale = Self::tilt_scale(eskf);
        *self = Self {
            active: true,
            v: eskf.v,
            q_np: eskf.q_np,
            heading_known: eskf.heading_known,
            b_a: eskf.b_a + eskf.tco_ba,
            b_g: eskf.b_g + eskf.tco_bg,
            lat_deg: eskf.cfg.lat_deg,
            tilt_scale,
            accel_std: tilt_scale * eskf.accel_std_mps2(),
            r0: eskf.q_np.to_mat3(),
            ..Self::new(self.max_window_s)
        };
        for (i, row) in self.cov0.iter_mut().enumerate() {
            row.copy_from_slice(&eskf.cov[IDX_V + i][IDX_V..IDX_BP]);
        }
    }

    fn tilt_scale(eskf: &FejEskf) -> f64 {
        if eskf.heading_known {
            let unsettled = libm::exp(-eskf.tilt_age_s / SETTLING_S);
            TILT_STD_SCALE + (FRESH_TILT_STD_SCALE - TILT_STD_SCALE) * unsettled
        } else {
            // A steady gentle acceleration has passed for a tilt.
            1.0
        }
    }

    /// See [`FejEskf::change_frame`]. The frames differ by arc minutes, too little for the
    /// uncertainty to notice.
    pub fn change_frame(&mut self, rot: Mat3) {
        self.v = rot.mul_vec(self.v);
        self.q_np = Quat::from_mat3(rot).mul(self.q_np).normalize();
    }

    pub fn propagate(&mut self, accel_m: Vec3, gyro_m: Vec3, dt: f64) {
        if !self.active || !(dt > 0.0 && dt <= 0.5) {
            return;
        }
        let f_hat = accel_m - self.b_a;
        let omega_hat = gyro_m - self.b_g;
        let g = somigliana_gravity(self.lat_deg, 0.0);
        let r = self.q_np.to_mat3();
        let f_n = r.mul_vec(f_hat);
        if self.heading_known {
            self.v = self.v + (f_n + Vec3::new(0.0, 0.0, -g)).scale(dt);
        }
        self.q_np = self.q_np.mul(Quat::exp(omega_hat.scale(dt))).normalize();
        self.age_s += dt;
        self.int_f_r = self
            .int_f_r
            .add_mat(f_n.skew().mul_mat(self.int_r).scale(dt));
        self.int_f = self.int_f + f_n.scale(dt);
        self.int_r = self.int_r.add_mat(r.scale(dt));
    }

    pub fn needs_refresh(&self) -> bool {
        !self.active || self.age_s >= self.max_window_s
    }

    /// Whether the filter has meanwhile learned so much that a fresh start pays.
    pub fn is_outclassed_by(&self, eskf: &FejEskf) -> bool {
        Self::tilt_scale(eskf) * eskf.accel_std_mps2() < 0.7 * self.accel_std
            || eskf.heading_known != self.heading_known
    }

    /// 1σ of the east and north velocity.
    pub fn velocity_std_mps(&self) -> [f64; 2] {
        // Not in the covariance: vibration, and flex of car body and phone holder.
        let mut unmodelled = 0.25 + 0.04 * self.age_s;
        let scale = self.tilt_scale;
        if !self.heading_known {
            // The car gained this speed, but nobody knows in which direction.
            let gained = libm::hypot(self.int_f.x, self.int_f.y);
            unmodelled += 2.25 * gained * gained;
        }
        // The heading is another matter: it may just have been found.
        let tilt_only = Mat3([[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, 1.0]]);
        let by_tilt = self.int_f.skew().mul_mat(tilt_only).mul_mat(self.r0);
        // δv = δv₀ - [∫f]_× R₀ δθ₀ - ∫R δb_a + ∫[f]_×∫R δb_g
        let by_state = [
            by_tilt.scale(-1.0),
            self.int_r.scale(-scale),
            self.int_f_r.scale(scale),
        ];
        let mut std = [0.0; 2];
        for (axis, std) in std.iter_mut().enumerate() {
            let mut j = [0.0; INS_DIM];
            j[axis] = 1.0;
            for (k, block) in by_state.iter().enumerate() {
                j[3 + 3 * k..6 + 3 * k].copy_from_slice(&block.0[axis]);
            }
            let mut var = unmodelled;
            for (ji, row) in j.iter().zip(&self.cov0) {
                for (jj, p) in j.iter().zip(row) {
                    var += ji * jj * p;
                }
            }
            *std = libm::sqrt(var);
        }
        std
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrity::{Chi2Alpha, ar1_vif, chi2_threshold, solution_separation_nested_3d};

    #[test]
    fn nhc_jacobian_matches_finite_differences() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        eskf.initialize(
            Vec3::new(10.0, -20.0, 5.0),
            Vec3::new(14.5, 6.2, -0.4),
            Quat::from_yaw(0.42).mul(Quat::exp(Vec3::new(0.05, -0.04, 0.0))),
            Quat::exp(Vec3::new(0.12, -0.08, 0.25)),
        );
        eskf.b_g = Vec3::new(0.003, -0.002, 0.004);
        let gyro = Vec3::new(0.04, -0.03, 0.28);
        let (base, h) = eskf.nhc_residual_and_jacobian(gyro);
        let eps = 1e-7;

        let mut max_err = 0.0_f64;
        for col in [
            IDX_V,
            IDX_V + 1,
            IDX_V + 2,
            IDX_THETA,
            IDX_THETA + 1,
            IDX_THETA + 2,
            IDX_BG,
            IDX_BG + 1,
            IDX_BG + 2,
            IDX_PHI_VP,
            IDX_PHI_VP + 1,
            IDX_PHI_VP + 2,
        ] {
            let mut dx = [0.0; ERR_DIM];
            dx[col] = eps;
            let mut e_p = eskf.clone();
            e_p.inject_error_state(&dx);
            let (rp, _) = e_p.nhc_residual_and_jacobian(gyro);
            dx[col] = -eps;
            let mut e_m = eskf.clone();
            e_m.inject_error_state(&dx);
            let (rm, _) = e_m.nhc_residual_and_jacobian(gyro);
            for row in 0..2 {
                let fd = (rp[row] - rm[row]) / (2.0 * eps);
                let err = (fd - h[row][col]).abs();
                if err > max_err {
                    max_err = err;
                }
            }
        }
        assert!(base[0].is_finite() && base[1].is_finite());
        assert!(
            max_err < 1e-6,
            "H_NHC finite-diff max error too large: {max_err}"
        );
    }

    /// The nose dips under the brakes, but the car still moves along the road.
    #[test]
    fn a_dipping_nose_is_not_a_slope() {
        const BRAKING: f64 = 4.0;
        let mut eskf = FejEskf::new(EskfConfig {
            lever_arm_vp_v: Vec3::ZERO,
            ..EskfConfig::default()
        });
        let v = Vec3::new(25.0, 0.0, 0.0);
        eskf.initialize(Vec3::ZERO, v, Quat::IDENTITY, Quat::IDENTITY);
        for (idx, std) in [(IDX_V, 0.3), (IDX_THETA, 0.01), (IDX_PHI_VP, 0.01)] {
            eskf.set_cov_block(idx, Mat3::IDENTITY.scale(std * std));
        }
        let dip = 0.005 * BRAKING;
        for k in 0..400 {
            let rate = if k < 50 { dip / 0.5 } else { 0.0 };
            let pitch = dip * (f64::from(k) / 50.0).min(1.0);
            let to_phone = Quat::exp(Vec3::new(0.0, pitch, 0.0)).conj().to_mat3();
            let force = to_phone.mul_vec(Vec3::new(-BRAKING, 0.0, 9.7897));
            let gyro = Vec3::new(0.0, rate, 0.0);
            eskf.propagate_imu(force, gyro, 0.01, 1.0);
            if k % 10 == 0 {
                eskf.update_nhc(gyro, force, 0.0, 1.0, 13.82);
            }
        }
        let [east, _] = eskf.level_accel(Vec3::new(0.0, 0.0, 9.7897));
        let error = (east / 9.7897 - dip).abs();
        assert!(error < 0.5 * dip, "{error} of {dip}");
    }

    /// What the search for the heading leaves open is real, unlike the filter's later caution.
    #[test]
    fn a_fresh_heading_gives_a_doubtful_reference() {
        let level = Vec3::new(0.0, 0.0, 9.7897);
        let mut eskf = FejEskf::new(EskfConfig::default());
        let v = Vec3::new(15.0, 0.0, 0.0);
        eskf.initialize(Vec3::ZERO, v, Quat::IDENTITY, Quat::IDENTITY);
        eskf.forget_heading();
        let std = 0.3;
        let cov = Mat3([
            [std * std, 0.0, 0.0],
            [0.0, std * std, 0.0],
            [0.0, 0.0, 0.01],
        ]);
        eskf.align_heading(0.0, [0.0; 2], cov);
        let mut stated = [0.0; 2];
        for claimed in &mut stated {
            let mut shadow = ShadowPropagator::new(12.0);
            shadow.sync_from(&eskf);
            for _ in 0..1_000 {
                shadow.propagate(level, Vec3::ZERO, 0.01);
            }
            *claimed = shadow.velocity_std_mps()[0] / (10.0 * eskf.accel_std_mps2());
            for _ in 0..15 {
                for _ in 0..100 {
                    eskf.propagate_imu(level, Vec3::ZERO, 0.01, 1.0);
                }
                eskf.update_gnss_vel(v, Mat3::IDENTITY.scale(0.25), 1e6);
            }
        }
        assert!(stated[0] > 2.0 && stated[1] < 1.0, "{stated:?}");
    }

    #[test]
    fn yaw_std_follows_up_whatever_way_the_phone_is_mounted() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        let sigma = 0.1;
        // Lying flat, upright in a holder, and lying on its side.
        for tilt in [
            Vec3::ZERO,
            Vec3::new(core::f64::consts::FRAC_PI_2, 0.0, 0.0),
            Vec3::new(0.0, -1.2, 0.3),
        ] {
            let q_np = Quat::from_yaw(0.7).mul(Quat::exp(tilt));
            eskf.initialize(Vec3::ZERO, Vec3::ZERO, q_np, Quat::IDENTITY);
            let up = q_np.conj().to_mat3().mul_vec(Vec3::new(0.0, 0.0, 1.0));
            let up = up.to_array();
            for i in 0..3 {
                for j in 0..3 {
                    eskf.cov[IDX_THETA + i][IDX_THETA + j] = sigma * sigma * up[i] * up[j];
                    eskf.cov[IDX_PHI_VP + i][IDX_PHI_VP + j] = 0.0;
                }
            }
            assert!((eskf.yaw_std_rad() - sigma).abs() < 1e-9);
        }
    }

    /// 40° per sample for one second: a phone tumbling to the floor.
    #[test]
    fn fast_rotation_keeps_the_covariance_healthy() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        eskf.initialize(Vec3::ZERO, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        let before = eskf.cov[IDX_THETA][IDX_THETA];
        for _ in 0..50 {
            eskf.propagate_imu(
                Vec3::new(0.0, 0.0, 9.8),
                Vec3::new(20.0, -25.0, 15.0),
                0.02,
                1.0,
            );
        }
        let trace: f64 = (0..3).map(|i| eskf.cov[IDX_THETA + i][IDX_THETA + i]).sum();
        let scale_error = 3.0 * GYRO_SCALE_STD * GYRO_SCALE_STD * 1_250.0;
        let expected = 3.0 * before + scale_error;
        assert!((expected..expected + 0.01).contains(&trace), "{trace}");
    }

    #[test]
    fn without_a_heading_the_velocity_only_turns_with_the_car() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        let v = Vec3::new(10.0, 0.0, 0.0);
        eskf.initialize(Vec3::ZERO, v, Quat::from_yaw(2.0), Quat::IDENTITY);
        eskf.set_initial_accuracy(3.0, 5.0, Some(0.5));
        eskf.forget_heading();
        let accel = Vec3::new(2.0, -1.0, G_STD);
        let quarter_turn = Vec3::new(0.0, 0.0, core::f64::consts::FRAC_PI_2);
        for _ in 0..100 {
            eskf.propagate_imu(accel, quarter_turn, 0.01, 1.0);
        }
        assert!(
            eskf.v.x.abs() < 0.02 && (eskf.v.y - 10.0).abs() < 0.02,
            "{:?}",
            eskf.v
        );
        // It has gained 2.2 m/s in some direction, give or take the levelling error.
        let std = max_horizontal_std(&eskf.vel_cov_enu());
        assert!((2.2..3.5).contains(&std), "{std}");
        let nhc = eskf.update_nhc(Vec3::ZERO, Vec3::ZERO, 0.0, 1.0, 1e6);
        assert!(!nhc.accepted);
    }

    #[test]
    fn a_straight_drive_reveals_the_turn_rate_bias_without_a_heading() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        let v = Vec3::new(20.0, 0.0, 0.0);
        eskf.initialize(Vec3::ZERO, v, Quat::from_yaw(1.0), Quat::IDENTITY);
        eskf.set_initial_accuracy(3.0, 5.0, Some(0.5));
        eskf.forget_heading();
        for k in 1..=3_000 {
            let bias = Vec3::new(0.0, 0.0, 0.01);
            eskf.propagate_imu(Vec3::new(0.0, 0.0, G_STD), bias, 0.01, 1.0);
            if k % 100 == 0 {
                eskf.update_level(eskf.level_accel(Vec3::new(0.0, 0.0, G_STD)), 0.5);
                eskf.update_gnss_vel(v, Mat3::IDENTITY.scale(0.25), 1e6);
            }
        }
        assert!((eskf.b_g.z - 0.01).abs() < 0.001, "{:?}", eskf.b_g);
        assert!(eskf.turn_rate_std() < 0.003, "{}", eskf.turn_rate_std());
    }

    #[test]
    fn a_long_gap_costs_the_heading() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        eskf.initialize(Vec3::ZERO, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        eskf.coast(0.6);
        assert!(eskf.heading_known);
        eskf.coast(3.0);
        assert!(!eskf.heading_known);
    }

    #[test]
    fn aligning_corrects_heading_and_tilt() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        let truth = Quat::from_yaw(-2.1).mul(Quat::exp(Vec3::new(0.9, 0.3, 0.0)));
        let turn = 1.3;
        let wrong = Quat::from_yaw(-turn)
            .mul(Quat::exp(Vec3::new(0.03, -0.05, 0.0)))
            .mul(truth);
        eskf.initialize(Vec3::ZERO, Vec3::ZERO, wrong, Quat::IDENTITY);
        // What a phone at rest feels, and GNSS does not confirm.
        let at_rest = truth.conj().to_mat3().mul_vec(Vec3::new(0.0, 0.0, G_STD));
        let [x, y] = eskf.level_accel(at_rest);
        let feigned = Quat::from_yaw(turn)
            .to_mat3()
            .mul_vec(Vec3::new(-x, -y, 0.0));
        let cov = Mat3([[0.0025, 0.0, 0.004], [0.0, 0.0025, 0.0], [0.004, 0.0, 0.01]]);
        eskf.align_heading(turn, [feigned.x, feigned.y], cov);
        let [x, y] = eskf.level_accel(at_rest);
        assert!(libm::hypot(x, y) < 0.01, "{x} {y}");
        let error = truth.conj().mul(eskf.q_np);
        assert!(error.w.abs() > 0.999_999, "{error:?}");
        assert!((eskf.phone_yaw_std() - 0.1).abs() < 1e-6);
        // The filter now expects the same error of the acceleration, whatever the bias has in it.
        let (_, h) = eskf.horizontal_accel(at_rest);
        let accel = eskf.projected_cov(&h);
        assert!((accel.0[0][0] - 0.0025).abs() < 1e-5, "{accel:?}");
        assert!((accel.0[1][1] - 0.0025).abs() < 1e-5, "{accel:?}");
        assert!(accel.0[0][1].abs() < 1e-5, "{accel:?}");
        // Seeing the car at constant speed corrects the heading, too.
        eskf.update_level([0.0, 0.0], 0.001);
        assert!(eskf.phone_yaw_std() < 0.07, "{}", eskf.phone_yaw_std());
    }

    #[test]
    fn the_mounting_follows_from_attitude_and_course() {
        let mut eskf = FejEskf::new(EskfConfig::default());
        let mount = Quat::exp(Vec3::new(1.4, -0.3, 0.8));
        let (course, climb) = (2.5_f64, 0.08_f64);
        let axis = Vec3::new(libm::cos(course), libm::sin(course), libm::tan(climb));
        let car = Quat::from_yaw(course).mul(Quat::exp(Vec3::new(0.0, -climb, 0.0)));
        eskf.initialize(Vec3::ZERO, axis.scale(20.0), car.mul(mount), Quat::IDENTITY);
        eskf.set_mount_from_course(course, climb, [0.05, 0.05, 0.02]);
        assert!(mount.conj().mul(eskf.q_vp).w.abs() > 0.999_999);
        // Up to the last bit the car now moves the way it points.
        let v = eskf.vehicle_velocity_v(Vec3::ZERO);
        assert!(v.y.abs() < 1e-9 && v.z.abs() < 1e-9 && v.x > 20.0, "{v:?}");
        // The heading of the car is as certain as its course, however bad that of the phone.
        assert!(eskf.phone_yaw_std() > 0.2);
        let std = eskf.yaw_std_rad();
        assert!((0.02..0.03).contains(&std), "{std}");
    }

    #[test]
    fn a_heading_from_the_course_inherits_the_error_of_the_mounting() {
        let mount = Quat::exp(Vec3::new(1.4, -0.3, 0.8));
        let mut eskf = FejEskf::new(EskfConfig::default());
        eskf.initialize(Vec3::ZERO, Vec3::ZERO, mount, mount);
        eskf.forget_heading();
        let mount_yaw_std = eskf.std_along_up(IDX_PHI_VP);
        eskf.align_heading_to_course(2.0, 0.03);
        assert!((eskf.vehicle_yaw() - 2.0).abs() < 1e-9);
        // The car is as certain as its course, the phone as uncertain as its mounting.
        assert!(
            (eskf.yaw_std_rad() - 0.03).abs() < 1e-3,
            "{}",
            eskf.yaw_std_rad()
        );
        assert!(
            eskf.phone_yaw_std() > mount_yaw_std,
            "{}",
            eskf.phone_yaw_std()
        );
    }

    /// A filter whose position and velocity errors are correlated and differ from axis to axis.
    fn uneven_filter() -> FejEskf {
        let mut eskf = FejEskf::new(EskfConfig::default());
        let v = Vec3::new(12.0, -5.0, 0.3);
        eskf.initialize(
            Vec3::new(10.0, 20.0, 3.0),
            v,
            Quat::IDENTITY,
            Quat::IDENTITY,
        );
        for i in 0..3 {
            let (p, v) = (IDX_P + i, IDX_V + i);
            eskf.cov[p][p] = 4.0 * (1.0 + i as f64);
            eskf.cov[v][v] = 0.5 * (3.0 - i as f64);
            eskf.cov[p][v] = 0.6 + 0.2 * i as f64;
            eskf.cov[v][p] = eskf.cov[p][v];
        }
        eskf
    }

    #[test]
    fn position_uncertainty_grows_with_that_of_the_velocity() {
        let before = uneven_filter();
        let dt = 0.4;
        let (p, predicted) = before.predict_position(dt);
        let mut after = before.clone();
        after.coast(dt);
        assert_eq!(p, before.p + before.v.scale(dt));
        for i in 0..3 {
            let var = |idx: usize, jdx: usize| before.cov[idx + i][jdx + i];
            let q = COAST_ACCEL_PSD[i];
            let (pv, vv) = (var(IDX_P, IDX_V), var(IDX_V, IDX_V));
            let pos = var(IDX_P, IDX_P) + 2.0 * dt * pv + dt * dt * vv + q * dt * dt * dt / 3.0;
            let cross = pv + dt * vv + q * dt * dt / 2.0;
            assert!((predicted.0[i][i] - pos).abs() < 1e-9, "{predicted:?}");
            assert!((after.cov[IDX_P + i][IDX_P + i] - pos).abs() < 1e-9);
            assert!((after.cov[IDX_P + i][IDX_V + i] - cross).abs() < 1e-9);
        }
    }

    #[test]
    fn a_new_frame_turns_state_and_covariance_alike() {
        let before = uneven_filter();
        let rot = Quat::exp(Vec3::new(0.2, -0.3, 0.9)).to_mat3();
        let mut after = before.clone();
        after.change_frame(Vec3::new(1.0, 2.0, 3.0), rot);
        assert_eq!(after.p, Vec3::new(1.0, 2.0, 3.0));
        assert!((after.v - rot.mul_vec(before.v)).norm() < 1e-9);
        // The phone still sees the same velocity.
        let seen = |eskf: &FejEskf| eskf.q_np.conj().to_mat3().mul_vec(eskf.v);
        assert!((seen(&after) - seen(&before)).norm() < 1e-9);
        for (row, col) in [(IDX_P, IDX_P), (IDX_V, IDX_V), (IDX_P, IDX_V)] {
            let block = |eskf: &FejEskf| {
                Mat3([0, 1, 2].map(|i| [0, 1, 2].map(|j| eskf.cov[row + i][col + j])))
            };
            let expected = rot.mul_mat(block(&before)).mul_mat(rot.transpose());
            let error = block(&after).sub_mat(expected).0;
            assert!(error.iter().flatten().all(|e| e.abs() < 1e-9), "{error:?}");
        }
    }

    /// The variance by which one state adds to the shadow's velocity must equal the square of what
    /// an error in that state does.
    #[test]
    fn shadow_uncertainty_matches_finite_differences() {
        let step = 1e-3;
        let mut eskf = FejEskf::new(EskfConfig::default());
        // Level, so that each axis of `δθ` is either a tilt or a heading error.
        let v = Vec3::new(12.0, 3.0, 0.0);
        eskf.initialize(Vec3::ZERO, v, Quat::from_yaw(0.7), Quat::IDENTITY);
        let drive = |eskf: &FejEskf| {
            let mut shadow = ShadowPropagator::new(12.0);
            shadow.sync_from(eskf);
            for k in 0..1_000 {
                let accel = Vec3::new(1.5, libm::sin(f64::from(k) * 0.01), G_STD);
                shadow.propagate(accel, Vec3::new(0.0, 0.0, 0.2), 0.01);
            }
            shadow
        };
        eskf.cov = [[0.0; ERR_DIM]; ERR_DIM];
        eskf.tilt_age_s = 1e3;
        let reference = drive(&eskf);
        let unmodelled = reference.velocity_std_mps();
        for i in 0..INS_DIM {
            let mut dx = [0.0; ERR_DIM];
            dx[IDX_V + i] = step;
            let mut moved = eskf.clone();
            moved.inject_error_state(&dx);
            let error = drive(&moved).v - reference.v;
            let mut unsure = eskf.clone();
            unsure.cov[IDX_V + i][IDX_V + i] = step * step;
            let std = drive(&unsure).velocity_std_mps();
            let is_velocity_or_heading = i < 3 || IDX_V + i == IDX_THETA + 2;
            let scale = if is_velocity_or_heading {
                1.0
            } else {
                TILT_STD_SCALE
            };
            for (axis, error) in [error.x, error.y].into_iter().enumerate() {
                let var = std[axis] * std[axis] - unmodelled[axis] * unmodelled[axis];
                let claimed = libm::sqrt(var.max(0.0));
                let expected = scale * error.abs();
                assert!(
                    (claimed - expected).abs() < 0.02 * expected + 2e-5,
                    "state {i}, axis {axis}: {claimed} instead of {expected}"
                );
            }
        }
    }

    #[test]
    fn dubai_physics_constants_verified() {
        let g_dubai = somigliana_gravity(25.2, 10.0);
        assert!((g_dubai - 9.7897).abs() < 0.0005, "g_dubai={g_dubai}");
        let h_isa = crate::math::baro_scale_height_m(15.0, 0.0, crate::math::G_STD);
        let h_dxb = crate::math::baro_scale_height_m(45.0, 60.0, g_dubai);
        assert!((h_isa - 8434.5).abs() < 5.0, "h_isa={h_isa}");
        assert!((h_dxb - 9517.0).abs() < 40.0, "h_dxb={h_dxb}");
        assert!((h_dxb / h_isa - 1.128).abs() < 0.01);
        assert!((ar1_vif(0.8, 10) - 5.43).abs() < 0.05);
        assert!((chi2_threshold(3, Chi2Alpha::P1e5) - 25.902).abs() < 0.01);
        let d2 = solution_separation_nested_3d(
            Vec3::new(0.0, 0.0, 0.0),
            Mat3::IDENTITY.scale(2.0),
            Vec3::new(4.0, 0.0, 0.0),
            Mat3::IDENTITY.scale(4.0),
            0.01,
        )
        .unwrap();
        // P_B - P_A = 2*I -> d2 = 16 / 2 = 8.0 (NOT 16 / 6 = 2.67!)
        assert!((d2 - 8.0).abs() < 1e-9, "d2={d2}");
    }
}
