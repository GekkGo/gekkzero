//! What the engine has to get right in the benchmark scenarios.

use gekkzero_core::types::{CapabilityTier, IntegrityState, SensorEvent};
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
            ScenarioKind::UrbanStopAndGo
            | ScenarioKind::UrbanPortraitMount
            | ScenarioKind::UrbanAppSuspended => {
                assert!(
                    !solutions
                        .iter()
                        .any(|s| s.integrity == IntegrityState::SuspectSpoof),
                    "{name}: city driving reported as spoofing"
                );
                let last = solutions.last().unwrap();
                assert_eq!(last.integrity, IntegrityState::Nominal, "{name}");
                assert!(score.ate_2d_rmse_m < 5.0, "{name}: {}", score.ate_2d_rmse_m);
            }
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

#[test]
fn urban_drives_differ_only_in_mount_and_gap() {
    let flu = generate_scenario(ScenarioKind::UrbanStopAndGo, 42);
    let portrait = generate_scenario(ScenarioKind::UrbanPortraitMount, 42);
    let suspended = generate_scenario(ScenarioKind::UrbanAppSuspended, 42);
    // One ground truth sample per whole second, or the scorecard would skip some.
    assert_eq!(flu.ground_truth.len(), flu.duration_s as usize + 1);
    assert!(
        flu.ground_truth
            .iter()
            .all(|g| g.mono_ns % 1_000_000_000 == 0)
    );

    assert_eq!(flu.events.len(), portrait.events.len());
    for (a, b) in flu.events.iter().zip(&portrait.events) {
        match (a, b) {
            (SensorEvent::Imu(a), SensorEvent::Imu(b)) => {
                let norm = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
                assert!((norm(a.accel_mps2) - norm(b.accel_mps2)).abs() < 1e-9);
                assert_eq!(a.accel_mps2[1], -b.accel_mps2[0]);
            }
            _ => assert_eq!(format!("{a:?}"), format!("{b:?}")),
        }
    }

    let gaps_ms: Vec<u64> = suspended
        .events
        .windows(2)
        .map(|w| (w[1].mono_ns() - w[0].mono_ns()).div_ceil(1_000_000))
        .filter(|&ms| ms > 11)
        .collect();
    assert_eq!(gaps_ms, [10_010]);
}
