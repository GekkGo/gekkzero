//! `gekkzero` CLI — benchmark scorecard, MCAP recording/inspection, and zero-alloc verification.

use std::path::Path;

use gekkzero_core::types::CapabilityTier;
use gekkzero_replay::{
    ScenarioKind, evaluate_scenario, generate_scenario, read_scenario_mcap, write_scenario_mcap,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("bench");

    match cmd {
        "bench" => {
            let verify_det = args.iter().any(|a| a == "--verify-determinism");
            println!(
                "GekkZero v0.1 Benchmark Scorecard (CapabilityTier::RawGnss, deterministic seed=42)"
            );
            println!(
                "{:<24} {:>8} {:>8} {:>8} {:>8} {:>6} {:>6} {:>9} {:>16}",
                "Scenario",
                "ATE2D_m",
                "Max_m",
                "Exit_m",
                "TTD_s",
                "FP_Spf",
                "Jam/MP",
                "p99_us",
                "Digest"
            );
            println!("{}", "-".repeat(104));
            for kind in ScenarioKind::ALL {
                let sc = generate_scenario(kind, 42);
                let (score, _) = evaluate_scenario(&sc, CapabilityTier::RawGnss);
                if verify_det {
                    let sc2 = generate_scenario(kind, 42);
                    let (score2, _) = evaluate_scenario(&sc2, CapabilityTier::RawGnss);
                    assert_eq!(
                        score.digest_hex,
                        score2.digest_hex,
                        "Non-determinism detected in {}!",
                        kind.name()
                    );
                }
                let exit_s = score
                    .tunnel_exit_err_m
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or_else(|| "-".into());
                let ttd_s = score
                    .spoof_ttd_s
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or_else(|| "-".into());
                let jm = format!(
                    "{}/{}",
                    if score.saw_jammed_denied { "J" } else { "-" },
                    if score.saw_multipath_degraded {
                        "M"
                    } else {
                        "-"
                    }
                );
                println!(
                    "{:<24} {:>8.2} {:>8.2} {:>8} {:>8} {:>6} {:>6} {:>9.1} {:>16}",
                    score.name,
                    score.ate_2d_rmse_m,
                    score.ate_2d_max_m,
                    exit_s,
                    ttd_s,
                    score.false_confirmed_spoofs,
                    jm,
                    score.tick_p99_us,
                    score.digest_hex
                );
            }
            if verify_det {
                println!("\nBit-exact replay determinism: PASS");
            }
        }
        "record-mcap" => {
            let out = args
                .windows(2)
                .find(|w| w[0] == "--out")
                .map(|w| w[1].as_str())
                .unwrap_or("gekkzero_tunnel_demo.mcap");
            let sc = generate_scenario(ScenarioKind::TunnelBlackout60s, 42);
            let n = write_scenario_mcap(Path::new(out), &sc).expect("write MCAP failed");
            println!("Wrote {n} MCAP events to {out}");
        }
        "inspect-mcap" => {
            let path = args
                .get(2)
                .map(String::as_str)
                .unwrap_or("gekkzero_tunnel_demo.mcap");
            let evs = read_scenario_mcap(Path::new(path)).expect("read MCAP failed");
            println!("Read {} events from {path}", evs.len());
        }
        _ => {
            eprintln!(
                "Usage: gekkzero <bench [--verify-determinism] | record-mcap --out FILE | inspect-mcap FILE>"
            );
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gekkzero_core::types::{CapabilityTier, ImuSample, SensorEvent};
    use gekkzero_fusion::{EngineConfig, GekkZeroEngine};
    use gekkzero_replay::{ScenarioKind, evaluate_scenario, generate_scenario};

    struct CountingAlloc;
    static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
    std::thread_local! {
        static TRACK_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    unsafe impl GlobalAlloc for CountingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let active = TRACK_THIS_THREAD.try_with(|c| c.get()).unwrap_or(false);
            if active {
                ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            }
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static GLOBAL: CountingAlloc = CountingAlloc;

    #[test]
    fn hot_path_zero_allocations_100k_ticks() {
        let mut engine = GekkZeroEngine::new(EngineConfig::default());
        ALLOC_COUNT.store(0, Ordering::SeqCst);
        TRACK_THIS_THREAD.with(|c| c.set(true));

        let mut mono_ns = 1_000_000_000_u64;
        for i in 0..100_000_u64 {
            mono_ns += 10_000_000; // 100 Hz
            engine.push_event(SensorEvent::Imu(ImuSample {
                mono_ns,
                accel_mps2: [0.02, -0.01, 9.7897],
                gyro_rad_s: [0.0, 0.0, 0.001],
                die_temp_c: 38.0,
            }));
            let sol = engine.step(mono_ns);
            if i == 0 {
                assert!(sol.mono_ns == mono_ns);
            }
        }

        TRACK_THIS_THREAD.with(|c| c.set(false));
        let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
        assert_eq!(
            allocs, 0,
            "Hot path allocated {allocs} times during 100,000 ticks!"
        );
    }

    #[test]
    fn all_scenarios_meet_core_invariants() {
        for kind in ScenarioKind::ALL {
            let sc = generate_scenario(kind, 42);
            let (score, _) = evaluate_scenario(&sc, CapabilityTier::RawGnss);
            if kind.is_clean_for_fpr() {
                assert_eq!(
                    score.false_confirmed_spoofs,
                    0,
                    "False ConfirmedSpoof in clean scenario {}",
                    kind.name()
                );
            }
            if kind.is_spoof_scenario() {
                assert!(
                    score.spoof_ttd_s.is_some(),
                    "Missed spoof detection in {}",
                    kind.name()
                );
            }
            if kind == ScenarioKind::BroadbandJammer {
                assert!(
                    score.saw_jammed_denied,
                    "Missed JammedDenied in BroadbandJammer"
                );
            }
            if kind == ScenarioKind::TunnelBlackout60s {
                assert!(score.saw_jammed_denied, "Missed JammedDenied inside tunnel");
            }
            if kind == ScenarioKind::MarinaMultipathCanyon {
                assert!(
                    score.saw_multipath_degraded,
                    "Missed DegradedMultipath in Dubai Marina canyon"
                );
            }
        }
    }
}
