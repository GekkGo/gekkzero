//! Runs the engine over recorded events, for which there is no ground truth.

use gekkzero_core::types::{CapabilityTier, PositionSolution, SensorEvent};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

/// Without an IMU sample for this long, the other sensors drive the replay.
const IMU_GAP_NS: u64 = 100_000_000;
/// An event further ahead than this has a wrong clock, not a long gap before it.
const MAX_GAP_NS: u64 = 60_000_000_000;

/// What the engine made of a trace.
#[derive(Clone, Debug, Default)]
pub struct Replay {
    /// The solution after every step.
    pub solutions: Vec<PositionSolution>,
    /// Events refused because of impossible values, such as a pressure in hPa.
    pub refused: u64,
    /// Events never processed, because they were stamped more than 1 s ahead of the others or because
    /// too many were waiting.
    pub dropped: u64,
}

/// Feeds `events` to a new engine as a host would: in the order they arrived, with one step per IMU
/// sample, or per event while there is no IMU.
pub fn replay_events(events: &[SensorEvent], tier: CapabilityTier) -> Replay {
    let mut engine = GekkZeroEngine::new(EngineConfig {
        capability_tier: tier,
        ..EngineConfig::default()
    });
    let is_imu = |ev: &SensorEvent| matches!(ev, SensorEvent::Imu(_));
    let mut imu_ns = events.iter().filter(|e| is_imu(e)).map(|e| e.mono_ns());
    let mut next_imu_ns = imu_ns.next();
    let has_imu = next_imu_ns.is_some();
    let mut now_ns = 0_u64;
    let mut solutions = Vec::new();
    for ev in events {
        engine.push_event(*ev);
        let t = ev.mono_ns();
        let step = if is_imu(ev) {
            next_imu_ns = imu_ns.next();
            true
        } else {
            let in_gap = now_ns.saturating_add(IMU_GAP_NS)..now_ns.saturating_add(MAX_GAP_NS);
            !has_imu
                || (!solutions.is_empty()
                    && in_gap.contains(&t)
                    && next_imu_ns.is_none_or(|next| t < next))
        };
        if step {
            now_ns = now_ns.max(t);
            solutions.push(engine.step(now_ns));
        }
    }
    if !events.is_empty() {
        // The last events are still waiting in the reorder window.
        solutions.push(engine.flush(now_ns));
    }
    Replay {
        solutions,
        refused: engine.rejected_count,
        dropped: engine.reorder.dropped_count,
    }
}
