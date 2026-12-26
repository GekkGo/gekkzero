//! Motion of the last seconds as the accelerometer saw it, to bring a delayed GNSS fix to the
//! filter's present and to compare speed changes with those GNSS reports.

use gekkzero_core::math::Vec3;

const CAP: usize = 64;
/// 64 entries this far apart reach back 6.4 s.
const SPACING_NS: u64 = 100_000_000;

/// Velocity gained since an arbitrary start, and its time integral.
#[derive(Clone, Copy, Debug)]
pub struct Gain {
    pub mono_ns: u64,
    pub velocity: Vec3,
    pub integral: Vec3,
}

/// Filter corrections are left out: they move the estimate, not the vehicle.
#[derive(Clone, Debug)]
pub struct MotionHistory {
    /// Ring; the newest entry is at `next - 1`.
    ring: [Gain; CAP],
    len: usize,
    next: usize,
    now: Gain,
}

impl MotionHistory {
    pub const fn new(mono_ns: u64) -> Self {
        let start = Gain {
            mono_ns,
            velocity: Vec3::ZERO,
            integral: Vec3::ZERO,
        };
        Self {
            ring: [start; CAP],
            len: 1,
            next: 1,
            now: start,
        }
    }

    /// Record that the vehicle gained the velocity `dv` until `mono_ns`.
    pub fn advance(&mut self, mono_ns: u64, dv: Vec3) {
        let dt = mono_ns.saturating_sub(self.now.mono_ns) as f64 * 1e-9;
        self.now = Gain {
            mono_ns,
            velocity: self.now.velocity + dv,
            integral: self.now.integral + (self.now.velocity + dv.scale(0.5)).scale(dt),
        };
        let newest = self.ring[(self.next + CAP - 1) % CAP];
        if mono_ns.saturating_sub(newest.mono_ns) >= SPACING_NS {
            self.ring[self.next] = self.now;
            self.next = (self.next + 1) % CAP;
            self.len = (self.len + 1).min(CAP);
        }
    }

    pub fn now(&self) -> Gain {
        self.now
    }

    /// The gain at `mono_ns`, or `None` before the oldest entry. After the newest one the velocity
    /// is taken as constant.
    pub fn at(&self, mono_ns: u64) -> Option<Gain> {
        let mut later = self.now;
        if mono_ns >= later.mono_ns {
            let ahead_s = (mono_ns - later.mono_ns) as f64 * 1e-9;
            later.integral = later.integral + later.velocity.scale(ahead_s);
            later.mono_ns = mono_ns;
            return Some(later);
        }
        for k in 1..=self.len {
            let entry = self.ring[(self.next + CAP - k) % CAP];
            if entry.mono_ns <= mono_ns {
                let span = (later.mono_ns - entry.mono_ns).max(1) as f64;
                let f = (mono_ns - entry.mono_ns) as f64 / span;
                return Some(Gain {
                    mono_ns,
                    velocity: entry.velocity + (later.velocity - entry.velocity).scale(f),
                    integral: entry.integral + (later.integral - entry.integral).scale(f),
                });
            }
            later = entry;
        }
        None
    }

    /// Velocity gained in the second before `mono_ns`, or since the oldest entry.
    pub fn in_last_second(&self, mono_ns: u64) -> Vec3 {
        let start = self.at(mono_ns.saturating_sub(1_000_000_000));
        let start = start.unwrap_or_else(|| self.oldest());
        let end = self.at(mono_ns).unwrap_or(start);
        end.velocity - start.velocity
    }

    fn oldest(&self) -> Gain {
        self.ring[(self.next + CAP - self.len) % CAP]
    }

    /// Displacement and velocity change from `mono_ns` until now, given the velocity `v_now`.
    ///
    /// Before the oldest entry the velocity is taken as constant; the last value is the length of
    /// that extrapolation in seconds.
    pub fn since(&self, mono_ns: u64, v_now: Vec3) -> (Vec3, Vec3, f64) {
        let then = self.at(mono_ns).unwrap_or_else(|| self.oldest());
        let lag_s = if mono_ns > self.now.mono_ns {
            -((mono_ns - self.now.mono_ns) as f64 * 1e-9)
        } else {
            (self.now.mono_ns - then.mono_ns) as f64 * 1e-9
        };
        let dv = self.now.velocity - then.velocity;
        let v0 = v_now - self.now.velocity;
        let missing_s = then.mono_ns.saturating_sub(mono_ns) as f64 * 1e-9;
        let dp =
            v0.scale(lag_s) + self.now.integral - then.integral + (v_now - dv).scale(missing_s);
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
        for k in 1..=1_000 {
            history.advance(k * 10 * MS, Vec3::new(0.02, 0.0, 0.0));
        }
        let v_now = Vec3::new(v(10.0), 0.0, 0.0);
        for lag_ms in [0u32, 7, 50, 133, 900, 3_100, 6_200] {
            let t = 10.0 - f64::from(lag_ms) * 1e-3;
            let (dp, dv, missing) = history.since(10_000 * MS - u64::from(lag_ms) * MS, v_now);
            assert!((dp.x - (p(10.0) - p(t))).abs() < 0.003, "{lag_ms}: {dp:?}");
            assert!((dv.x - (v(10.0) - v(t))).abs() < 1e-9, "{lag_ms}: {dv:?}");
            assert_eq!(missing, 0.0);
        }
        // Older than the ring: constant velocity before its first entry.
        let (dp, _, missing) = history.since(3_000 * MS, v_now);
        assert!((0.5..0.8).contains(&missing), "{missing}");
        assert!((dp.x - (p(10.0) - p(3.0))).abs() < 1.0, "{dp:?}");
        assert!(history.at(3_000 * MS).is_none());
        // The gain within a second, also a while ago; before the ring there is none.
        for (at_ms, dv) in [(10_000, 2.0), (9_300, 2.0), (3_000, 0.0)] {
            let gained = history.in_last_second(at_ms * MS).x;
            assert!((gained - dv).abs() < 1e-9, "{at_ms}: {gained}");
        }
        // A fix ahead of the last IMU sample is taken back.
        let (dp, _, _) = history.since(10_100 * MS, v_now);
        assert!((dp.x + 0.1 * v_now.x).abs() < 1e-9, "{dp:?}");
    }
}
