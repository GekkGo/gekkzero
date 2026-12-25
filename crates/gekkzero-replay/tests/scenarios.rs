//! What the engine has to get right in the benchmark scenarios.

use gekkzero_core::types::{CapabilityTier, IntegrityState};
use gekkzero_replay::{ScenarioKind, evaluate_scenario, generate_scenario};

#[test]
fn every_scenario_ends_with_the_right_verdict() {
    for kind in ScenarioKind::ALL {
        let name = kind.name();
        let sc = generate_scenario(kind, 42);
        let (score, solutions) = evaluate_scenario(&sc, CapabilityTier::RawGnss);

        assert_eq!(score.false_confirmed_spoofs, 0, "{name}");
        assert_eq!(score.hpl_violations, 0, "{name}");
        assert_eq!(
            score.spoof_ttd_s.is_some(),
            kind.is_spoof_scenario(),
            "{name}"
        );
        match kind {
            ScenarioKind::BroadbandJammer => {
                assert!(score.saw_jammed_denied);
                assert!(
                    !solutions
                        .iter()
                        .any(|s| s.integrity == IntegrityState::SuspectSpoof),
                    "jamming reported as spoofing"
                );
            }
            ScenarioKind::TunnelBlackout60s => assert!(score.saw_jammed_denied),
            ScenarioKind::MarinaMultipathCanyon => assert!(score.saw_multipath_degraded),
            _ => {}
        }
    }
}

/// The attack is over before the engine notices: the genuine signal is what raises the alarm.
#[test]
fn an_alarm_after_the_attack_is_not_a_detection() {
    let mut sc = generate_scenario(ScenarioKind::SpoofTeleport5km, 42);
    let start = sc.fault_start_s.unwrap();
    let until_ns = ((start + 6.0) * 1e9) as u64;
    sc.events.retain(|e| e.mono_ns() < until_ns);
    sc.fault_end_s = Some(start);
    let (score, _) = evaluate_scenario(&sc, CapabilityTier::RawGnss);
    assert_eq!(score.spoof_ttd_s, None);

    // Move the attack out of the run and the same alarms are false ones.
    sc.fault_start_s = Some(sc.duration_s);
    sc.fault_end_s = Some(sc.duration_s);
    let (score, _) = evaluate_scenario(&sc, CapabilityTier::RawGnss);
    assert!(score.false_confirmed_spoofs > 0);
}
