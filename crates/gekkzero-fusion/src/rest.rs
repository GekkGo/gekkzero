//! Standstill detection.
//!
//! A phone in a car that rolls evenly feels the same as in one that stands, and a gentle pull-away
//! (1 m/s²) changes the length of the specific force by only 0.05 m/s². So a rest needs a velocity
//! estimate that agrees with it, and ends as soon as the car has gained speed relative to it.

use gekkzero_core::eskf::HorizontalMotion;
use gekkzero_core::math::Vec3;

/// Speed gained since the car stopped (m/s) that holds back zero-velocity updates ...
const PAUSE_GAIN: f64 = 0.05;
/// ... and that ends the rest.
const LEAVE_GAIN: f64 = 0.15;
/// The gain fades and the reference follows slowly, because passengers and settling suspension
/// tilt the car.
const GAIN_FADE_S: f64 = 5.0;
const REFERENCE_FOLLOW_S: f64 = 10.0;
/// For so long (s) after a rest, a specific force further from the resting one (m/s²) is an even
/// pull-away, whatever the filter makes of it. Beyond the larger limit the phone was moved.
const PULL_AWAY_S: f64 = 15.0;
const PULL_AWAY_MPS2: [f64; 2] = [0.15, 2.0];
/// A GNSS speed (m/s) that agrees with a rest, and for how long it must agree to prove it.
const AGREEING_SPEED: f64 = 0.3;
const PROOF_S: f64 = 2.0;
/// Many receivers smooth the velocity, so it takes a while to settle after a stop.
const MIN_DISPUTE_S: f64 = 3.0;

#[derive(Clone, Copy, Debug)]
pub struct RestDetector {
    since_ns: Option<u64>,
    steady_s: f64,
    /// Mean specific force (phone frame) of the steady period.
    reference: Vec3,
    gain: Vec3,
    /// Since when GNSS agrees.
    agreed_ns: Option<u64>,
    proven: bool,
    /// End of the last rest and the mean specific force during it.
    left: Option<(u64, Vec3)>,
}

/// What a GNSS speed means for a rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Agrees,
    /// The car rolls so evenly that it seemed to rest.
    Refuted,
    /// The car certainly stands, so the speed is false.
    Conflict,
}

impl Default for RestDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl RestDetector {
    pub const fn new() -> Self {
        Self {
            since_ns: None,
            steady_s: 0.0,
            reference: Vec3::ZERO,
            gain: Vec3::ZERO,
            agreed_ns: None,
            proven: false,
            left: None,
        }
    }

    /// Start over, but remember a rest.
    fn restart(&mut self, mono_ns: u64) {
        // Shorter ones may be the last jolt of a stop.
        let rested = self
            .since_ns
            .is_some_and(|since| mono_ns.saturating_sub(since) as f64 * 1e-9 >= MIN_DISPUTE_S);
        let left = if rested {
            Some((mono_ns, self.reference))
        } else {
            self.left
        };
        *self = Self {
            left,
            ..Self::new()
        };
    }

    fn pulls_away(&self, mono_ns: u64) -> bool {
        let Some((left_ns, resting)) = self.left else {
            return false;
        };
        let [min, max] = PULL_AWAY_MPS2;
        mono_ns.saturating_sub(left_ns) as f64 * 1e-9 < PULL_AWAY_S
            && (min..max).contains(&(self.reference - resting).norm())
    }

    /// Feed one IMU sample: whether vibration and rotation are low enough for a standing car,
    /// the raw specific force, and the filter's opinion on the motion.
    pub fn update(
        &mut self,
        mono_ns: u64,
        dt_s: f64,
        quiet: bool,
        accel: Vec3,
        motion: &HorizontalMotion,
    ) {
        if !quiet || dt_s <= 0.0 {
            self.restart(mono_ns);
            return;
        }
        self.steady_s += dt_s;
        let deviation = accel - self.reference;
        self.reference =
            self.reference + deviation.scale(dt_s / self.steady_s.min(REFERENCE_FOLLOW_S));
        let deviation = accel - self.reference;
        self.gain = self.gain.scale(1.0 - (dt_s / GAIN_FADE_S).min(1.0)) + deviation.scale(dt_s);
        if self.gain.norm() > LEAVE_GAIN {
            self.restart(mono_ns);
            return;
        }
        if self.since_ns.is_none()
            && self.steady_s >= required_s(motion)
            && !self.pulls_away(mono_ns)
        {
            self.since_ns = Some(mono_ns);
        }
    }

    pub fn is_resting(&self) -> bool {
        self.since_ns.is_some()
    }

    /// For how long (s) the phone has felt no motion, whatever the filter makes of it.
    pub fn steady_s(&self) -> f64 {
        self.steady_s
    }

    /// Resting, and not about to pull away.
    pub fn is_still(&self) -> bool {
        self.is_resting() && self.gain.norm() < PAUSE_GAIN
    }

    /// Compare a rest with a GNSS speed measured at `mono_ns`. A higher speed than `max_error`
    /// refutes it, unless GNSS itself has agreed before.
    pub fn judge_gnss_speed(&mut self, mono_ns: u64, speed: f64, max_error: f64) -> Verdict {
        let Some(since) = self.since_ns else {
            return Verdict::Agrees;
        };
        let rested_s = mono_ns.saturating_sub(since) as f64 * 1e-9;
        if speed <= AGREEING_SPEED {
            let agreed = *self.agreed_ns.get_or_insert(mono_ns);
            self.proven |= mono_ns.saturating_sub(agreed) as f64 * 1e-9 >= PROOF_S;
        } else if speed > max_error && self.proven {
            if rested_s >= MIN_DISPUTE_S && self.is_still() {
                return Verdict::Conflict;
            }
        } else if speed > max_error && rested_s >= 0.5 {
            *self = Self::new();
            return Verdict::Refuted;
        } else {
            self.agreed_ns = None;
        }
        Verdict::Agrees
    }
}

/// How long the car must have been steady to call it a rest, given what the filter believes.
fn required_s(m: &HorizontalMotion) -> f64 {
    // A constant acceleration is as steady as a rest.
    if m.accel > (2.0 * m.accel_std).max(0.1) {
        return f64::INFINITY;
    }
    // No car keeps its speed for long while creeping. The faster it may be, the less that helps.
    let (max_speed, required) = if m.speed_std <= 0.5 {
        (0.4, 0.7)
    } else if m.speed_std <= 1.5 {
        ((2.0 * m.speed_std).min(1.5), 3.0)
    } else if m.speed_std <= 5.0 {
        (3.0, 8.0)
    } else {
        return f64::INFINITY;
    };
    if m.speed <= max_speed {
        required
    } else {
        f64::INFINITY
    }
}
