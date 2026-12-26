//! Memory of an accused signal.
//!
//! Dead reckoning forgets: within a minute its uncertainty covers a slow drift. Then nothing
//! contradicts a false signal any more, although it is still the same signal. So a confirmed
//! accusation stays open while the accused track goes on. The end of a deception breaks the track,
//! because the genuine signal is somewhere else. A genuine signal that was accused by mistake proves
//! itself at the next stop: a pull goes on while the car stands.

use gekkzero_core::math::Vec3;

/// One fix of a track, with what the vehicle did up to then.
#[derive(Clone, Copy, Debug)]
pub struct TrackPoint {
    pub mono_ns: u64,
    pub pos: Vec3,
    /// 1σ of the position (m) per horizontal axis.
    pub pos_std: f64,
    /// Way since the previous fix (m), from the velocity. `None` when the heading is not yet known
    /// in ENU, so position jumps are not checked across mixed coordinate frames.
    pub way: Option<Vec3>,
    /// GNSS velocity less the velocity gained since an arbitrary start as the accelerometer saw it.
    /// `None` without GNSS velocity or heading.
    pub drift: Option<Vec3>,
    /// 1σ of `drift` (m/s) per horizontal axis.
    pub drift_std: f64,
    /// Speed (m/s) by GNSS, if the receiver reports one.
    pub speed: Option<f64>,
    /// For how long (s) the phone has felt no motion. A car that rolls evenly feels the same.
    pub steady_s: f64,
}

impl TrackPoint {
    /// Whether `next` can belong to the same track. A track only leaves its course by a jump, or by
    /// an acceleration that the phone did not feel.
    fn leads_to(&self, next: &Self) -> bool {
        let dt = next.mono_ns.saturating_sub(self.mono_ns) as f64 * 1e-9;
        let pos_ok = match next.way {
            Some(way) => {
                let step = next.pos - self.pos - way;
                let pos_std = libm::hypot(self.pos_std, next.pos_std);
                let slack = (2.0 * dt).min(60.0);
                libm::hypot(step.x, step.y) < 3.0 * pos_std + slack
            }
            None => true,
        };
        let push = match (self.drift, next.drift) {
            (Some(before), Some(after)) => after - before,
            _ => Vec3::ZERO,
        };
        let drift_std = libm::hypot(self.drift_std, next.drift_std);
        pos_ok && libm::hypot(push.x, push.y) < 4.0 * drift_std + 0.3 * dt
    }
}

/// The track of the signal, and whether the motion of the vehicle has contradicted it.
#[derive(Clone, Copy, Debug, Default)]
pub struct AccusedTrack {
    last: Option<TrackPoint>,
    contradicted_ns: Option<u64>,
    /// The signal has moved since it last jumped. One that never does cannot stop with the car.
    moved: bool,
}

impl AccusedTrack {
    /// How long a contradiction counts against a track without another one. This is a way out for a
    /// genuine signal on a road without stops, not a proof.
    pub const MEMORY_NS: u64 = 1_800_000_000_000;
    /// Speeds (m/s) that mean a stop and a drive.
    const STOP_AND_GO: [f64; 2] = [0.3, 3.0];
    /// For so long (s) the phone must have been steady to call it a stop.
    const MIN_STOP_S: f64 = 3.0;

    pub const fn new() -> Self {
        Self {
            last: None,
            contradicted_ns: None,
            moved: false,
        }
    }

    /// Follow the signal to the next fix.
    ///
    /// `true` means that nothing contradicts this fix, but nothing speaks for it either: it goes on
    /// with a contradicted track, or it has just jumped, and one side of a jump is false.
    pub fn follow(&mut self, fix: TrackPoint, contradicted: bool) -> bool {
        let jumped = self.last.is_some_and(|last| !last.leads_to(&fix));
        self.last = Some(fix);
        let [stop, go] = Self::STOP_AND_GO;
        self.moved = !jumped && self.moved || fix.speed.is_some_and(|speed| speed > go);
        let stops_with_car = self.moved
            && fix.steady_s >= Self::MIN_STOP_S
            && fix.speed.is_some_and(|speed| speed <= stop);
        if contradicted && !jumped {
            self.contradicted_ns = Some(fix.mono_ns);
        } else if jumped || stops_with_car {
            self.contradicted_ns = None;
        }
        let accused = self.is_accused(fix.mono_ns);
        !contradicted && (jumped || accused)
    }

    /// Whether the current track still carries an active accusation at `mono_ns`.
    pub fn is_accused(&self, mono_ns: u64) -> bool {
        self.contradicted_ns
            .is_some_and(|then| mono_ns.saturating_sub(then) < Self::MEMORY_NS)
    }

    /// Clear any active accusation (for example after sustained cryptographic authentication).
    pub fn clear_accusation(&mut self) {
        self.contradicted_ns = None;
    }

    pub fn last_fix_ns(&self) -> Option<u64> {
        self.last.map(|last| last.mono_ns)
    }

    /// The record of the vehicle's velocity starts anew.
    pub fn forget_motion(&mut self) {
        if let Some(last) = &mut self.last {
            last.drift = None;
        }
    }

    /// Convert the last fix when the local ENU frame moves.
    pub fn change_frame(&mut self, to_new_frame: impl Fn(Vec3) -> Vec3) {
        if let Some(last) = &mut self.last {
            last.pos = to_new_frame(last.pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    /// A fix every second at 15 m/s; the receiver claims `extra` m/s on top of that.
    fn point(s: u64, pos: f64, extra: f64) -> TrackPoint {
        TrackPoint {
            mono_ns: s * SECOND,
            pos: Vec3::new(pos, 0.0, 0.0),
            pos_std: 3.0,
            way: Some(Vec3::new(15.0 + extra, 0.0, 0.0)),
            drift: Some(Vec3::new(extra, 0.0, 0.0)),
            drift_std: 0.5,
            speed: Some(15.0 + extra),
            steady_s: 0.0,
        }
    }

    /// Follows a signal that runs ahead by 4 m/s and is contradicted once.
    fn accused() -> (AccusedTrack, f64) {
        let (mut track, mut pos) = (AccusedTrack::new(), 0.0);
        for s in 0..100 {
            assert_eq!(track.follow(point(s, pos, 4.0), s == 10), s > 10, "{s}");
            pos += 19.0;
        }
        (track, pos)
    }

    #[test]
    fn an_accusation_sticks_to_the_track() {
        let (mut track, mut pos) = accused();
        for s in 100..2000 {
            assert_eq!(track.follow(point(s, pos, 4.0), false), s < 1810, "{s}");
            pos += 19.0;
        }
    }

    #[test]
    fn a_jump_or_an_unfelt_push_ends_the_track() {
        let (track, pos) = accused();
        for (jump, extra) in [(-400.0, 0.0), (0.0, 0.0), (-400.0, 4.0)] {
            let mut track = track;
            assert!(track.follow(point(100, pos + jump, extra), false));
            let next = pos + jump + 15.0 + extra;
            assert!(!track.follow(point(101, next, extra), false));
        }
    }

    #[test]
    fn a_stop_with_the_car_ends_the_accusation() {
        // The signal stops with the car, goes on without it, or has never moved at all.
        for (speed, moved, held) in [(0.2, true, false), (4.0, true, true), (0.0, false, true)] {
            let mut track = AccusedTrack::new();
            for s in 0..30 {
                let mut fix = point(s, 0.0, -15.0);
                fix.speed = Some(if moved && s < 20 { 19.0 } else { speed });
                fix.steady_s = s.saturating_sub(20) as f64;
                assert_eq!(track.follow(fix, s == 0), s > 0 && (held || s < 23), "{s}");
            }
        }
    }

    #[test]
    fn a_contradicted_jump_accuses_neither_side() {
        let (mut track, pos) = accused();
        assert!(!track.follow(point(100, pos - 400.0, 0.0), true));
        assert!(!track.follow(point(101, pos - 385.0, 0.0), false));
    }

    #[test]
    fn jump_slack_stays_capped_after_long_outage() {
        let (mut track, pos) = accused();
        let mut after_30s = point(130, pos + 450.0 + 300.0, 4.0);
        after_30s.way = Some(Vec3::new(450.0, 0.0, 0.0));
        // With linear+capped slack (60 m), a 300 m jump after 30 s breaks the track
        // instead of passing a 900 m `dt * dt` bound.
        assert!(!track.last.unwrap().leads_to(&after_30s));
        assert!(track.follow(after_30s, false));
        assert!(!track.is_accused(130 * SECOND));
    }

    #[test]
    fn unknown_way_and_clear_accusation_behave_cleanly() {
        let (mut track, pos) = accused();
        let mut fix = point(101, pos - 400.0, 4.0);
        fix.way = None;
        // Without ENU-aligned `way`, do not mix frames to trigger a spurious jump.
        assert!(track.follow(fix, false));
        assert!(track.is_accused(101 * SECOND));
        track.clear_accusation();
        assert!(!track.is_accused(101 * SECOND));
    }
}
