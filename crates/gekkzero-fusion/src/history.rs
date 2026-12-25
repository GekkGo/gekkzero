//! Motion of the last seconds, used to bring a delayed GNSS fix to the filter's present.

use gekkzero_core::math::Vec3;

const CAP: usize = 64;
/// 64 entries this far apart reach back 3.2 s.
const SPACING_NS: u64 = 50_000_000;

/// Displacement and velocity change since an arbitrary start.
#[derive(Clone, Copy, Debug)]
struct Entry {
    mono_ns: u64,
    p: Vec3,
    v: Vec3,
}

/// Displacement and velocity change from propagation alone. Filter corrections are left out: they
/// move the estimate, not the vehicle.
#[derive(Clone, Debug)]
pub struct MotionHistory {
    /// Ring; the newest entry is at `next - 1`.
    ring: [Entry; CAP],
    len: usize,
    next: usize,
    now: Entry,
}

impl MotionHistory {
    pub const fn new(mono_ns: u64) -> Self {
        let start = Entry {
            mono_ns,
            p: Vec3::ZERO,
            v: Vec3::ZERO,
        };
        Self {
            ring: [start; CAP],
            len: 1,
            next: 1,
            now: start,
        }
    }

    /// Record that the vehicle moved by `dp` and gained `dv` up to `mono_ns`.
    pub fn advance(&mut self, mono_ns: u64, dp: Vec3, dv: Vec3) {
        self.now = Entry {
            mono_ns,
            p: self.now.p + dp,
            v: self.now.v + dv,
        };
        let newest = self.ring[(self.next + CAP - 1) % CAP];
        if mono_ns.saturating_sub(newest.mono_ns) >= SPACING_NS {
            self.ring[self.next] = self.now;
            self.next = (self.next + 1) % CAP;
            self.len = (self.len + 1).min(CAP);
        }
    }

    /// Displacement and velocity change from `mono_ns` until now, given the velocity `v_now`.
    ///
    /// Before the oldest entry the velocity is taken as constant; the last value is the length of
    /// that extrapolation in seconds.
    pub fn since(&self, mono_ns: u64, v_now: Vec3) -> (Vec3, Vec3, f64) {
        let mut later = self.now;
        if mono_ns >= later.mono_ns {
            let ahead_s = (mono_ns - later.mono_ns) as f64 * 1e-9;
            return (v_now.scale(-ahead_s), Vec3::ZERO, 0.0);
        }
        for k in 1..=self.len {
            let entry = self.ring[(self.next + CAP - k) % CAP];
            if entry.mono_ns <= mono_ns {
                let span = (later.mono_ns - entry.mono_ns).max(1) as f64;
                let f = (mono_ns - entry.mono_ns) as f64 / span;
                let at = |a: Vec3, b: Vec3| a + (b - a).scale(f);
                return (
                    self.now.p - at(entry.p, later.p),
                    self.now.v - at(entry.v, later.v),
                    0.0,
                );
            }
            later = entry;
        }
        let missing_s = (later.mono_ns - mono_ns) as f64 * 1e-9;
        let dv = self.now.v - later.v;
        let dp = self.now.p - later.p + (v_now - dv).scale(missing_s);
        (dp, dv, missing_s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    #[test]
    fn delayed_epochs_are_reconstructed() {
        // Constant acceleration of 2 m/s² from 10 m/s, sampled at 100 Hz for 10 s.
        let (p, v) = (|t: f64| 10.0 * t + t * t, |t: f64| 10.0 + 2.0 * t);
        let mut history = MotionHistory::new(0);
        for k in 1..=1_000u32 {
            let (t0, t1) = (f64::from(k - 1) * 0.01, f64::from(k) * 0.01);
            history.advance(
                u64::from(k) * 10 * MS,
                Vec3::new(p(t1) - p(t0), 0.0, 0.0),
                Vec3::new(2.0 * (t1 - t0), 0.0, 0.0),
            );
        }
        let v_now = Vec3::new(v(10.0), 0.0, 0.0);
        for lag_ms in [0u32, 7, 50, 133, 900, 3_100] {
            let t = 10.0 - f64::from(lag_ms) * 1e-3;
            let (dp, dv, missing) = history.since(10_000 * MS - u64::from(lag_ms) * MS, v_now);
            assert!((dp.x - (p(10.0) - p(t))).abs() < 0.001, "{lag_ms}: {dp:?}");
            assert!((dv.x - (v(10.0) - v(t))).abs() < 1e-9, "{lag_ms}: {dv:?}");
            assert_eq!(missing, 0.0);
        }
        // Older than the ring: constant velocity before its first entry.
        let (dp, _, missing) = history.since(6_000 * MS, v_now);
        assert!((0.7..1.0).contains(&missing), "{missing}");
        assert!((dp.x - (p(10.0) - p(6.0))).abs() < 1.0, "{dp:?}");
        // A fix ahead of the last IMU sample is taken back.
        assert_eq!(history.since(10_100 * MS, v_now).0.x, -0.1 * v_now.x);
    }
}
