//! Statistical integrity primitives: χ² gating, AR(1) inflation, CUSUM,
//! corrected Solution Separation (`P_B - P_A` / disjoint cross-covariance),
//! and bounded log-odds evidence fusion.

use crate::math::{Mat3, Vec3, clamp, invert_spd_small};

/// Verified chi-squared critical values for `dof ∈ {1, 2, 3, 4, 6, 10}`
/// at `α ∈ {1e-2, 1e-3, 1e-4, 1e-5}` (cross-checked via `scipy.stats.chi2.ppf`).
#[derive(Clone, Copy, Debug)]
pub enum Chi2Alpha {
    P1e2 = 0,
    P1e3 = 1,
    P1e4 = 2,
    P1e5 = 3,
}

pub fn chi2_threshold(dof: usize, alpha: Chi2Alpha) -> f64 {
    let c = alpha as usize;
    const TABLE: [(usize, [f64; 4]); 6] = [
        (1, [6.635, 10.828, 15.137, 19.511]),
        (2, [9.210, 13.816, 18.421, 23.026]),
        (3, [11.345, 16.266, 21.108, 25.902]),
        (4, [13.277, 18.467, 23.513, 28.473]),
        (6, [16.812, 22.458, 27.856, 33.111]),
        (10, [23.209, 29.588, 35.563, 41.300]),
    ];
    for (d, vals) in TABLE {
        if d == dof {
            return vals[c];
        }
    }
    // Wilson–Hilferty normal approximation fallback for arbitrary dof >= 1.
    let z = match alpha {
        Chi2Alpha::P1e2 => 2.326_347_87,
        Chi2Alpha::P1e3 => 3.090_232_31,
        Chi2Alpha::P1e4 => 3.719_016_49,
        Chi2Alpha::P1e5 => 4.264_890_79,
    };
    let k = (dof.max(1)) as f64;
    let t = 1.0 - 2.0 / (9.0 * k) + z * libm::sqrt(2.0 / (9.0 * k));
    k * t * t * t
}

/// AR(1) sample-mean variance inflation factor (fixes C5 multipath false alarms).
/// For `ρ = 0.8, N = 10` returns `~5.43`.
pub fn ar1_vif(rho: f64, n: usize) -> f64 {
    if n <= 1 {
        return 1.0;
    }
    let r = clamp(rho, 0.0, 0.98);
    let nf = n as f64;
    let mut sum = 0.0;
    let mut rk = r;
    for k in 1..n {
        sum += (1.0 - (k as f64) / nf) * rk;
        rk *= r;
    }
    1.0 + 2.0 * sum
}

/// Pre-whiten a scalar AR(1) residual sequence sample: `e_w = (r_k - ρ r_{k-1}) / √(1 - ρ²)`.
#[inline]
pub fn ar1_whiten(curr: f64, prev: f64, rho: f64) -> f64 {
    let r = clamp(rho, 0.0, 0.95);
    (curr - r * prev) / libm::sqrt(1.0 - r * r)
}

/// Normalized Innovation Squared `γ = νᵀ S⁻¹ ν` for dimension `M`.
///
/// `None` if `S` is not positive definite or any input is non-finite, so that a caller can never
/// mistake a poisoned innovation for a perfect one.
pub fn nis<const M: usize>(nu: &[f64; M], s: &[[f64; M]; M]) -> Option<f64> {
    let s_inv = invert_spd_small(s)?;
    let mut total = 0.0;
    for i in 0..M {
        let mut row = 0.0;
        for j in 0..M {
            row += s_inv[i][j] * nu[j];
        }
        total += nu[i] * row;
    }
    total.is_finite().then_some(total.max(0.0))
}

/// **Corrected nested BLUE Solution Separation** (fixes C2 — `P_Δ = P_B - P_A`, NEVER `P_A + P_B`!).
///
/// `x_a` = all-in-view BLUE estimate, `x_b` = subset excluding suspected SV(s).
/// Uses a diagonal eigenvalue floor when `B` is ill-conditioned (high DOP urban canyon).
pub fn solution_separation_nested_3d(
    x_a: Vec3,
    p_a: Mat3,
    x_b: Vec3,
    p_b: Mat3,
    min_var_m2: f64,
) -> Option<f64> {
    let mut p_diff = p_b.sub_mat(p_a);
    // Symmetrize & guard tiny negative numerical noise
    for i in 0..3 {
        for j in 0..3 {
            let sym = 0.5 * (p_diff.0[i][j] + p_diff.0[j][i]);
            p_diff.0[i][j] = if i == j { sym.max(min_var_m2) } else { sym };
        }
    }
    let d = x_a - x_b;
    let inv = p_diff.inverse()?;
    let tmp = inv.mul_vec(d);
    Some(d.dot(tmp).max(0.0))
}

/// **Disjoint-subset Solution Separation** accounting for cross-covariance `P_ab`:
/// `P_diff = P_A + P_B - P_AB - P_ABᵀ`.
pub fn solution_separation_disjoint_3d(
    x_a: Vec3,
    p_a: Mat3,
    x_b: Vec3,
    p_b: Mat3,
    p_ab: Mat3,
) -> Option<f64> {
    let p_diff = p_a.add_mat(p_b).sub_mat(p_ab).sub_mat(p_ab.transpose());
    let d = x_a - x_b;
    let inv = p_diff.inverse()?;
    let tmp = inv.mul_vec(d);
    Some(d.dot(tmp).max(0.0))
}

/// Two-sided AR(1)-whitened scalar CUSUM detector.
///
/// NOTE (RFC §5.2 M3): Empirical replay calibration recommends `h >= 8.0–12.0`
/// for anti-spoofing escalation (naive `h = 4.5–6.0` gives 1.4–6.4 false alarms/hr!).
#[derive(Clone, Copy, Debug)]
pub struct TwoSidedCusum {
    pub k_ref: f64,
    pub h_thresh: f64,
    pub ar1_rho: f64,
    s_pos: f64,
    s_neg: f64,
    prev_norm_r: f64,
    has_prev: bool,
}

impl TwoSidedCusum {
    pub const fn new(k_ref: f64, h_thresh: f64, ar1_rho: f64) -> Self {
        Self {
            k_ref,
            h_thresh,
            ar1_rho,
            s_pos: 0.0,
            s_neg: 0.0,
            prev_norm_r: 0.0,
            has_prev: false,
        }
    }

    pub fn reset(&mut self) {
        self.s_pos = 0.0;
        self.s_neg = 0.0;
        self.prev_norm_r = 0.0;
        self.has_prev = false;
    }

    /// Push a residual normalized by `sigma` (`e / σ`). Returns `(stat, tripped)`.
    pub fn update(&mut self, norm_resid: f64) -> (f64, bool) {
        let z = if self.has_prev && self.ar1_rho > 0.0 {
            ar1_whiten(norm_resid, self.prev_norm_r, self.ar1_rho)
        } else {
            norm_resid
        };
        self.prev_norm_r = norm_resid;
        self.has_prev = true;
        // Clamp extreme single-sample spikes so NIS handles steps separately.
        let zc = clamp(z, -6.0, 6.0);
        self.s_pos = (self.s_pos + zc - self.k_ref).max(0.0);
        self.s_neg = (self.s_neg - zc - self.k_ref).max(0.0);
        let stat = self.s_pos.max(self.s_neg);
        (stat, stat > self.h_thresh)
    }

    pub fn stat(&self) -> f64 {
        self.s_pos.max(self.s_neg)
    }
}

/// Bounded log-odds accumulator preventing any single noisy detector from hijacking trust.
#[inline]
pub fn clipped_log_odds_add(acc: f64, vote: f64, weight: f64, clip_abs: f64) -> f64 {
    acc + weight * clamp(vote, -clip_abs, clip_abs)
}

#[inline]
pub fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + libm::exp(-clamp(x, -30.0, 30.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nis_never_reports_a_perfect_score_for_non_finite_input() {
        let s = [[2.0, 0.0], [0.0, 2.0]];
        assert!((nis(&[2.0, 0.0], &s).unwrap() - 2.0).abs() < 1e-12);
        for bad in [f64::NAN, f64::INFINITY] {
            assert_eq!(nis(&[bad, 0.0], &s), None);
            assert_eq!(nis(&[0.0, 0.0], &[[bad, 0.0], [0.0, 2.0]]), None);
        }
    }
}
