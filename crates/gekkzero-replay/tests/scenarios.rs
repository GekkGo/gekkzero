//! What the engine has to get right in the benchmark scenarios.

use gekkzero_core::types::{CapabilityTier, IntegrityState};
use gekkzero_replay::{ScenarioKind, evaluate_scenario, generate_scenario};

#[test]
fn jamming_is_not_reported_as_spoofing() {
    let sc = generate_scenario(ScenarioKind::BroadbandJammer, 42);
    let (score, solutions) = evaluate_scenario(&sc, CapabilityTier::RawGnss);
    assert!(score.saw_jammed_denied);
    for s in solutions {
        assert!(
            !matches!(
                s.integrity,
                IntegrityState::SuspectSpoof | IntegrityState::ConfirmedSpoof
            ),
            "{:?} at {} ns",
            s.integrity,
            s.mono_ns
        );
    }
}
