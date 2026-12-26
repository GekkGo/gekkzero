//! Finds the direction a phone faces from the way it feels the car gain speed.
//!
//! Gravity levels a phone but says nothing about its heading. Integrated in a level frame, the
//! accelerometer yields the velocity change `u`; GNSS measures the same change in ENU:
//!
//! `V(t) = V₀ + Rz(ψ) u(t) + b t`
//!
//! with `ψ` the unknown heading of the level frame and `b` what an imperfect levelling adds. A
//! receiver that smooths its velocity reports `V` as it was `τ` ago, `V - τ Rz(ψ) du/dt`. All this
//! is linear in `(cos ψ, sin ψ, V₀, b, τ cos ψ, τ sin ψ)`, so a small Kalman filter finds the
//! heading without a first guess, whatever way the phone lies. That `cos² ψ + sin² ψ` must come out
//! as 1 is a check for free, and tells `b` from an even acceleration.

use gekkzero_core::math::{Mat3, Vec3};

use crate::history::Gain;

const DIM: usize = 8;
const COS: usize = 0;
const SIN: usize = 1;
const VEL: usize = 2;
const BIAS: usize = 4;
const LAG: usize = 6;

/// Change of the levelling error, m/s² per √s, as an accelerometer bias turns with the car.
const BIAS_RW: f64 = 0.05;
/// Accelerometer noise and timing jitter, m/s per √s.
const VEL_RW: f64 = 0.1;
/// Delay of a smoothed velocity, s (1σ).
const LAG_STD: f64 = 0.5;
/// Scale-factor error of the accelerometer.
const LENGTH_STD: f64 = 0.02;
const MIN_FIXES: u16 = 4;
/// Good enough for the filter to take over (rad, 1σ).
const MAX_YAW_STD: f64 = 0.25;

#[derive(Clone, Copy, Debug)]
pub struct HeadingAligner {
    /// `cos ψ, sin ψ`, velocity (ENU), levelling error (m/s²) and delay times `cos ψ, sin ψ`
    x: [f64; DIM],
    p: [[f64; DIM]; DIM],
    last: Option<Gain>,
    fixes: u16,
    /// Mean normalized innovation squared per axis; 1 if the noise is as claimed.
    misfit: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Alignment {
    pub yaw: f64,
    /// Horizontal acceleration (ENU, m/s²) that the levelling error feigns.
    pub tilt_accel: [f64; 2],
    /// Covariance of the errors of `tilt_accel` and `yaw`, in this order.
    pub cov: Mat3,
}

impl Default for HeadingAligner {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadingAligner {
    pub const fn new() -> Self {
        Self {
            x: [0.0; DIM],
            p: [[0.0; DIM]; DIM],
            last: None,
            fixes: 0,
            misfit: 1.0,
        }
    }

    /// Feed a GNSS velocity with its 1σ, what the accelerometer had gained at that instant, and the
    /// acceleration it felt in the second before.
    /// `accel_std` tells how well the phone is levelled, `turn_std` how fast (rad/s) the frame of
    /// `gain` may be turning.
    pub fn observe(
        &mut self,
        velocity: Vec3,
        std: f64,
        gain: &Gain,
        accel: Vec3,
        accel_std: f64,
        turn_std: f64,
    ) {
        let r = std * std;
        let z = [velocity.x, velocity.y];
        let Some(last) = self.last.replace(*gain) else {
            self.x = [0.0, 0.0, z[0], z[1], 0.0, 0.0, 0.0, 0.0];
            self.p = [[0.0; DIM]; DIM];
            let (bias, lag) = (accel_std * accel_std, LAG_STD * LAG_STD);
            let var = [1.0, 1.0, r, r, bias, bias, lag, lag];
            for (i, v) in var.into_iter().enumerate() {
                self.p[i][i] = v;
            }
            self.fixes = 1;
            return;
        };
        let dt = gain.mono_ns.saturating_sub(last.mono_ns) as f64 * 1e-9;
        if dt <= 0.0 {
            return;
        }
        self.predict(gain.velocity - last.velocity, dt, turn_std);
        let lag = [[-accel.x, accel.y], [-accel.y, -accel.x]];
        for (axis, z) in z.into_iter().enumerate() {
            let mut h = [0.0; DIM];
            h[VEL + axis] = 1.0;
            h[LAG..].copy_from_slice(&lag[axis]);
            let nis = self.update(&h, z, r);
            self.misfit += 0.2 * (nis - self.misfit);
        }
        self.fixes = self.fixes.saturating_add(1);
    }

    fn predict(&mut self, du: Vec3, dt: f64, turn_std: f64) {
        let mut f = [[0.0; DIM]; DIM];
        for (i, row) in f.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        (f[VEL][COS], f[VEL][SIN]) = (du.x, -du.y);
        (f[VEL + 1][COS], f[VEL + 1][SIN]) = (du.y, du.x);
        f[VEL][BIAS] = dt;
        f[VEL + 1][BIAS + 1] = dt;
        let mut x = [0.0; DIM];
        let mut fp = [[0.0; DIM]; DIM];
        for i in 0..DIM {
            for k in 0..DIM {
                x[i] += f[i][k] * self.x[k];
                for j in 0..DIM {
                    fp[i][j] += f[i][k] * self.p[k][j];
                }
            }
        }
        self.x = x;
        for i in 0..DIM {
            for j in 0..DIM {
                self.p[i][j] = (0..DIM).map(|k| fp[i][k] * f[j][k]).sum();
            }
        }
        // The frame turns steadily; as a random walk this covers 10 s of it.
        let turn = turn_std * turn_std * 10.0;
        let vel = VEL_RW * VEL_RW;
        let bias = BIAS_RW * BIAS_RW;
        for (i, q) in [turn, turn, vel, vel, bias, bias].into_iter().enumerate() {
            self.p[i][i] += q * dt;
        }
    }

    /// The frame of `gain` has been levelled anew: it now shows `change` (m/s²) more acceleration.
    pub fn relevel(&mut self, change: [f64; 2]) {
        let [x, y] = change;
        // `Rz(ψ) change` moves from the levelling error to what is felt.
        for (axis, by) in [[-x, y], [-y, -x]].into_iter().enumerate() {
            let i = BIAS + axis;
            self.x[i] += by[0] * self.x[COS] + by[1] * self.x[SIN];
            for j in 0..DIM {
                self.p[i][j] += by[0] * self.p[COS][j] + by[1] * self.p[SIN][j];
            }
            for row in &mut self.p {
                row[i] += by[0] * row[COS] + by[1] * row[SIN];
            }
        }
    }

    /// `aᵀ P b`
    fn covariance(&self, a: &[f64; DIM], b: &[f64; DIM]) -> f64 {
        dot(a, &self.p.map(|row| dot(&row, b)))
    }

    /// Measure `h·x` as `z`; returns the normalized innovation squared.
    fn update(&mut self, h: &[f64; DIM], z: f64, r: f64) -> f64 {
        let ph = self.p.map(|row| dot(&row, h));
        let s = dot(&ph, h) + r;
        let nu = z - dot(&self.x, h);
        for i in 0..DIM {
            self.x[i] += ph[i] / s * nu;
            for j in 0..DIM {
                self.p[i][j] -= ph[i] / s * ph[j];
            }
        }
        nu * nu / s
    }

    /// The heading, as soon as the car has gained enough speed to tell.
    pub fn solution(&self) -> Option<Alignment> {
        let length = libm::hypot(self.x[COS], self.x[SIN]);
        if self.fixes < MIN_FIXES || self.misfit > 4.0 || !(0.7..1.3).contains(&length) {
            return None;
        }
        // The length must be 1. What it lacks is a levelling error along the acceleration.
        let mut fit = *self;
        let mut h = [0.0; DIM];
        (h[COS], h[SIN]) = (self.x[COS] / length, self.x[SIN] / length);
        fit.update(&h, 1.0, LENGTH_STD * LENGTH_STD);
        let [c, s, ..] = fit.x;
        // The yaw error is `-s δc + c δs`.
        let mut rows = [[0.0; DIM]; 3];
        rows[0][BIAS] = 1.0;
        rows[1][BIAS + 1] = 1.0;
        (rows[2][COS], rows[2][SIN]) = (-s, c);
        let cov = Mat3(rows.map(|a| rows.map(|b| fit.covariance(&a, &b))));
        (cov.0[2][2] < MAX_YAW_STD * MAX_YAW_STD).then(|| Alignment {
            yaw: libm::atan2(s, c),
            tilt_accel: [fit.x[BIAS], fit.x[BIAS + 1]],
            cov,
        })
    }
}

fn dot(a: &[f64; DIM], b: &[f64; DIM]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulate fixes at 1 Hz of a car with the given acceleration (ENU) that is felt in a level
    /// frame turned by `-yaw`, with a levelling error.
    fn align(
        yaw: f64,
        accel: impl Fn(u64) -> Vec3,
        tilt: Vec3,
        tilt_std: f64,
        seconds: u64,
    ) -> HeadingAligner {
        let mut aligner = HeadingAligner::new();
        let (sin, cos) = (libm::sin(yaw), libm::cos(yaw));
        let mut v = Vec3::new(3.0, -7.0, 0.0);
        let mut gain = Gain {
            mono_ns: 0,
            velocity: Vec3::new(40.0, -13.0, 0.0), // Arbitrary start
            integral: Vec3::ZERO,
        };
        for k in 0..seconds {
            // ±0.15 m/s of receiver noise
            let noise = Vec3::new(
                0.15 * libm::sin(k as f64 * 2.1),
                0.15 * libm::cos(k as f64 * 1.7),
                0.0,
            );
            aligner.observe(v + noise, 0.5, &gain, Vec3::ZERO, tilt_std, 0.002);
            let a = accel(k);
            v = v + a;
            let felt = a - tilt;
            gain.velocity = gain.velocity
                + Vec3::new(
                    cos * felt.x + sin * felt.y,
                    cos * felt.y - sin * felt.x,
                    0.0,
                );
            gain.mono_ns += 1_000_000_000;
        }
        aligner
    }

    #[test]
    fn a_pull_away_reveals_any_heading() {
        for k in 0..24 {
            let yaw = f64::from(k) * 0.26 - 3.0;
            let tilt = Vec3::new(0.08, -0.05, 0.0);
            let aligner = align(yaw, |_| Vec3::new(1.0, 1.2, 0.0), tilt, 0.1, 8);
            let found = aligner.solution().expect("aligned");
            let error = gekkzero_core::math::wrap_pi(found.yaw - yaw);
            let yaw_std = libm::sqrt(found.cov.0[2][2]);
            assert!(error.abs() < 2.5 * yaw_std, "{yaw}: {error} {found:?}");
        }
    }

    #[test]
    fn levelling_error_is_found_along_the_way() {
        let turn = |k: u64| {
            let phase = k as f64 * 0.5;
            Vec3::new(-libm::sin(phase), libm::cos(phase), 0.0).scale(3.0)
        };
        let tilt = Vec3::new(1.0, -0.6, 0.0);
        let found = align(2.0, turn, tilt, 1.0, 20).solution().expect("aligned");
        assert!((found.yaw - 2.0).abs() < 0.1, "{found:?}");
        let [east, north] = found.tilt_accel;
        assert!(
            (east - 1.0).abs() < 0.3 && (north + 0.6).abs() < 0.3,
            "{found:?}"
        );
    }

    /// Without the length of the heading vector, a levelling error along an even acceleration
    /// would look like a wrong scale.
    #[test]
    fn levelling_error_along_an_even_acceleration_is_found() {
        let direction = Vec3::new(0.6, -0.8, 0.0);
        for error in [-0.3, 0.3] {
            let found = align(
                1.2,
                |_| direction.scale(2.0),
                direction.scale(error),
                0.3,
                12,
            )
            .solution()
            .expect("aligned");
            let [east, north] = found.tilt_accel;
            let along = east * direction.x + north * direction.y;
            assert!((along - error).abs() < 0.1, "{error}: {found:?}");
        }
    }

    #[test]
    fn an_even_drive_reveals_nothing() {
        let aligner = align(1.0, |_| Vec3::ZERO, Vec3::new(0.1, 0.0, 0.0), 0.3, 60);
        assert!(aligner.solution().is_none(), "{aligner:?}");
    }

    /// The accelerometer and GNSS disagree on how much speed the car gained.
    #[test]
    fn velocities_that_do_not_fit_are_refused() {
        let mut aligner = HeadingAligner::new();
        for k in 0..12u64 {
            let t = k as f64;
            let gain = Gain {
                mono_ns: k * 1_000_000_000,
                velocity: Vec3::new(t, 0.0, 0.0),
                integral: Vec3::ZERO,
            };
            aligner.observe(
                Vec3::new(0.3 * t, 0.0, 0.0),
                0.3,
                &gain,
                Vec3::ZERO,
                0.1,
                0.002,
            );
        }
        assert!(aligner.solution().is_none(), "{aligner:?}");
    }
}
