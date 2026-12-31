//! Standardized `gekkzero-bench` evaluation scorecard (ATE, exit error, TTD, FPR, latency).

use std::time::Instant;

use gekkzero_core::math::EnuOrigin;
use gekkzero_core::types::{CapabilityTier, IntegrityState, PositionSolution, SensorEvent};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};
use serde::{Deserialize, Serialize};

use crate::scenarios::Scenario;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScenarioScore {
    pub name: String,
    pub samples: usize,
    pub ate_2d_rmse_m: f64,
    pub ate_2d_max_m: f64,
    pub tunnel_exit_err_m: Option<f64>,
    /// From the start of the attack to the first alarm, `None` if there was none before it ended.
    pub spoof_ttd_s: Option<f64>,
    /// Samples in `ConfirmedSpoof` while nobody was spoofing (up to the attack, if there is one).
    pub false_confirmed_spoofs: usize,
    pub saw_jammed_denied: bool,
    pub saw_multipath_degraded: bool,
    pub tick_p50_us: f64,
    pub tick_p99_us: f64,
    pub final_lat: f64,
    pub final_lon: f64,
    pub digest_hex: String,
    /// Samples for which the engine claimed `hpl_is_overbound`, and how many of those had a larger
    /// true horizontal or vertical error than the protection level.
    pub overbound_samples: usize,
    pub hpl_violations: usize,
    pub vpl_violations: usize,
}

pub fn evaluate_scenario(
    sc: &Scenario,
    tier: CapabilityTier,
) -> (ScenarioScore, Vec<PositionSolution>) {
    let cfg = EngineConfig {
        capability_tier: tier,
        mount: sc.kind.configured_mount(),
        ..EngineConfig::default()
    };
    let mut engine = GekkZeroEngine::new(cfg);
    let origin = EnuOrigin::new(sc.origin_lat, sc.origin_lon, sc.origin_alt_ell);

    let mut tick_us = Vec::with_capacity(sc.ground_truth.len() * 2);
    let mut solutions = Vec::with_capacity(sc.ground_truth.len());
    let mut gt_idx = 0usize;
    let mut sum_sq_2d = 0.0_f64;
    let mut max_err_2d = 0.0_f64;
    let mut count = 0usize;
    let mut false_spoofs = 0usize;
    let mut saw_jam = false;
    let mut saw_mp = false;
    let mut first_spoof_detect_ns: Option<u64> = None;
    let mut tunnel_exit_err: Option<f64> = None;
    let mut overbound_samples = 0usize;
    let mut hpl_violations = 0usize;
    let mut vpl_violations = 0usize;
    let mut fnv: u64 = 0xcbf2_9ce4_8422_2325;

    for &ev in &sc.events {
        engine.push_event(ev);
        if matches!(ev, SensorEvent::Imu(_)) {
            let t0 = Instant::now();
            let sol = engine.flush(ev.mono_ns());
            let us = t0.elapsed().as_nanos() as f64 / 1000.0;
            tick_us.push(us);
            if ev.mono_ns() % 1_000_000_000 != 0 {
                continue;
            }
            while gt_idx + 1 < sc.ground_truth.len()
                && sc.ground_truth[gt_idx + 1].mono_ns <= sol.mono_ns
            {
                gt_idx += 1;
            }
            let gt = sc.ground_truth[gt_idx];
            if sol.mono_ns.abs_diff(gt.mono_ns) <= 600_000_000
                && sol.integrity != IntegrityState::Uninit
            {
                let est = origin.lla_to_enu(sol.lat_deg, sol.lon_deg, sol.alt_ellipsoid_m);
                let err_2d =
                    libm::sqrt((est.x - gt.enu_m[0]).powi(2) + (est.y - gt.enu_m[1]).powi(2));
                sum_sq_2d += err_2d * err_2d;
                if err_2d > max_err_2d {
                    max_err_2d = err_2d;
                }
                count += 1;

                let t_s = (sol.mono_ns - 1_000_000_000) as f64 * 1e-9;
                let attack = match (sc.fault_start_s, sc.fault_end_s) {
                    (Some(start), Some(end)) if sc.kind.is_spoof_scenario() => Some((start, end)),
                    _ => None,
                };
                if first_spoof_detect_ns.is_none()
                    && attack.is_some_and(|(start, end)| (start..=end).contains(&t_s))
                    && matches!(
                        sol.integrity,
                        IntegrityState::SuspectSpoof | IntegrityState::ConfirmedSpoof
                    )
                {
                    first_spoof_detect_ns = Some(sol.mono_ns);
                }
                if attack.is_none_or(|(start, _)| t_s < start)
                    && sol.integrity == IntegrityState::ConfirmedSpoof
                {
                    false_spoofs += 1;
                }
                if sol.hpl_is_overbound {
                    overbound_samples += 1;
                    hpl_violations += usize::from(err_2d > sol.hpl_m.into());
                    vpl_violations += usize::from((est.z - gt.enu_m[2]).abs() > sol.vpl_m.into());
                }
                if sol.integrity == IntegrityState::JammedDenied {
                    saw_jam = true;
                }
                if sol.integrity == IntegrityState::DegradedMultipath {
                    saw_mp = true;
                }
                if let Some(fe) = sc.fault_end_s {
                    if sc.kind == crate::scenarios::ScenarioKind::TunnelBlackout60s
                        && tunnel_exit_err.is_none()
                        && t_s >= fe + 0.5
                    {
                        tunnel_exit_err = Some(err_2d);
                    }
                }

                // Determinism hash over bit patterns
                for b in sol
                    .lat_deg
                    .to_le_bytes()
                    .iter()
                    .chain(sol.lon_deg.to_le_bytes().iter())
                {
                    fnv ^= *b as u64;
                    fnv = fnv.wrapping_mul(0x0100_0000_01b3);
                }
                fnv ^= sol.integrity as u64;
                fnv = fnv.wrapping_mul(0x0100_0000_01b3);
                solutions.push(sol);
            }
        }
    }

    tick_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p50 = percentile(&tick_us, 0.50);
    let p99 = percentile(&tick_us, 0.99);
    let last = solutions.last().copied().unwrap_or_default();
    let spoof_ttd_s = match (first_spoof_detect_ns, sc.fault_start_s) {
        (Some(ns), Some(fs)) => Some(((ns - 1_000_000_000) as f64 * 1e-9 - fs).max(0.0)),
        _ => None,
    };

    let score = ScenarioScore {
        name: sc.kind.name().to_string(),
        samples: count,
        ate_2d_rmse_m: if count > 0 {
            libm::sqrt(sum_sq_2d / count as f64)
        } else {
            0.0
        },
        ate_2d_max_m: max_err_2d,
        tunnel_exit_err_m: tunnel_exit_err,
        spoof_ttd_s,
        false_confirmed_spoofs: false_spoofs,
        saw_jammed_denied: saw_jam,
        saw_multipath_degraded: saw_mp,
        tick_p50_us: p50,
        tick_p99_us: p99,
        final_lat: last.lat_deg,
        final_lon: last.lon_deg,
        digest_hex: format!("{fnv:016x}"),
        overbound_samples,
        hpl_violations,
        vpl_violations,
    };
    (score, solutions)
}

/// The sample at index `floor((n - 1) * p)` of `sorted`, which must be in ascending order, or 0 if
/// it is empty.
///
/// Nothing is interpolated or rounded up, so p99 of a short run (2 to 101 samples) is the sample
/// just below the maximum.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p) as usize;
    sorted[idx]
}

#[cfg(test)]
mod tests {
    use super::percentile;

    #[test]
    fn percentile_of_no_samples_is_zero() {
        assert_eq!(percentile(&[], 0.50), 0.0);
        assert_eq!(percentile(&[], 0.99), 0.0);
    }

    #[test]
    fn percentile_of_one_sample_is_that_sample() {
        for p in [0.0, 0.50, 0.99, 1.0] {
            assert_eq!(percentile(&[7.0], p), 7.0, "p={p}");
        }
    }

    #[test]
    fn percentile_takes_the_sample_at_the_floor_index() {
        let sorted = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(percentile(&sorted, 0.50), 20.0); // floor(3 * 0.50) = 1
        assert_eq!(percentile(&sorted, 0.99), 30.0); // floor(3 * 0.99) = 2, below the maximum
        assert_eq!(percentile(&sorted, 1.0), 40.0);
    }
}
