//! Runs the engine over recorded events, for which there is no ground truth.

use gekkzero_core::types::{CapabilityTier, PositionSolution, SensorEvent};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};

/// Feeds `events` to a new engine as a host would: in the order they arrived, with one step per IMU
/// sample, or per event if the trace has no IMU. Returns the solution after every step.
pub fn replay_events(events: &[SensorEvent], tier: CapabilityTier) -> Vec<PositionSolution> {
    let mut engine = GekkZeroEngine::new(EngineConfig {
        capability_tier: tier,
        ..EngineConfig::default()
    });
    let is_imu = |ev: &SensorEvent| matches!(ev, SensorEvent::Imu(_));
    let has_imu = events.iter().any(is_imu);
    let mut now_ns = 0;
    let mut solutions = Vec::new();
    for ev in events {
        engine.push_event(*ev);
        if is_imu(ev) || !has_imu {
            now_ns = now_ns.max(ev.mono_ns());
            solutions.push(engine.step(now_ns));
        }
    }
    if !events.is_empty() {
        // The last events are still waiting in the reorder window.
        solutions.push(engine.flush(now_ns));
    }
    solutions
}
