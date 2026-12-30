//! What the Rust engine computes, without Python, for `test_equivalence.py`.
//!
//! Prints every number as the hexadecimal form of its bits, so that nothing is rounded.
//!
//! ```text
//! reference replay FILE TIER
//! reference live FILE TIER              one engine step per event, then a flush
//! reference scenario NAME SEED TIER     also writes the events to NAME-SEED.mcap in the current folder
//! reference time FILE TIER REPEAT       seconds to read the file and to replay it
//! ```

use std::path::Path;
use std::time::Instant;

use gekkzero_core::types::{CapabilityTier, PositionSolution, SensorEvent};
use gekkzero_fusion::{EngineConfig, GekkZeroEngine};
use gekkzero_replay::{
    ScenarioKind, evaluate_scenario, generate_scenario, read_events_jsonl, read_scenario_mcap,
    replay_events, write_scenario_mcap,
};

fn print(s: &PositionSolution) {
    let doubles = [s.lat_deg, s.lon_deg, s.alt_ellipsoid_m, s.alt_msl_m];
    let [east, north, up] = s.vel_enu_mps;
    let floats = [
        east,
        north,
        up,
        s.yaw_enu_rad,
        s.bearing_true_deg,
        s.yaw_std_rad,
        s.hpl_m,
        s.vpl_m,
        s.integrity_confidence,
        s.spoof_score,
    ];
    let integers = [
        s.mono_ns,
        s.utc_ns,
        s.integrity as u64,
        s.nav_mode as u64,
        s.capability_tier as u64,
        s.hpl_is_overbound.into(),
        s.continuity_break.into(),
        s.active_fault_reasons,
        s.context_flags.into(),
        s.observability_mask.into(),
    ];
    let doubles = doubles.iter().chain(&s.cov_enu_m2).map(|v| v.to_bits());
    let floats = floats.iter().map(|v| v.to_bits().into());
    let all: Vec<String> = doubles
        .chain(floats)
        .chain(integers)
        .map(|bits: u64| format!("{bits:x}"))
        .collect();
    println!("{}", all.join(" "));
}

fn read(path: &str) -> Vec<SensorEvent> {
    let path = Path::new(path);
    let is_mcap = path.extension().is_some_and(|e| e == "mcap");
    if is_mcap {
        read_scenario_mcap(path)
    } else {
        read_events_jsonl(path)
    }
    .unwrap()
}

fn tier(value: &str) -> CapabilityTier {
    match value {
        "0" => CapabilityTier::PvtOnly,
        "1" => CapabilityTier::RawGnss,
        "2" => CapabilityTier::MultiAntOrOsnma,
        other => panic!("unknown tier {other}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["replay", file, level] => {
            let replay = replay_events(&read(file), tier(level));
            println!("{} {}", replay.refused, replay.dropped);
            replay.solutions.iter().for_each(print);
        }
        ["live", file, level] => {
            let mut engine = GekkZeroEngine::new(EngineConfig {
                capability_tier: tier(level),
                ..EngineConfig::default()
            });
            let mut solutions = Vec::new();
            for event in read(file) {
                engine.push_event(event);
                solutions.push(engine.step(event.mono_ns()));
            }
            solutions.push(engine.flush(solutions.last().unwrap().mono_ns));
            println!("{} {}", engine.rejected_count, engine.reorder.dropped_count);
            solutions.iter().for_each(print);
        }
        ["scenario", name, seed, level] => {
            let mut kinds = ScenarioKind::ALL.into_iter();
            let kind = kinds.find(|k| k.name() == name).unwrap();
            let scenario = generate_scenario(kind, seed.parse().unwrap());
            write_scenario_mcap(Path::new(&format!("{name}-{seed}.mcap")), &scenario).unwrap();
            let (s, solutions) = evaluate_scenario(&scenario, tier(level));
            let bits = |v: Option<f64>| v.map_or("-".into(), |v| format!("{:x}", v.to_bits()));
            println!(
                "{} {} {} {} {} {} {} {} {} {} {} {}",
                s.samples,
                bits(Some(s.ate_2d_rmse_m)),
                bits(Some(s.ate_2d_max_m)),
                bits(s.tunnel_exit_err_m),
                bits(s.spoof_ttd_s),
                s.false_confirmed_spoofs,
                u8::from(s.saw_jammed_denied),
                u8::from(s.saw_multipath_degraded),
                s.overbound_samples,
                s.hpl_violations,
                s.vpl_violations,
                s.digest_hex
            );
            solutions.iter().for_each(print);
        }
        ["time", file, level, repeat] => {
            for _ in 0..repeat.parse().unwrap() {
                let start = Instant::now();
                let events = read(file);
                let read_s = start.elapsed().as_secs_f64();
                let start = Instant::now();
                let replay = replay_events(&events, tier(level));
                let replay_s = start.elapsed().as_secs_f64();
                println!("{read_s} {replay_s} {}", replay.solutions.len());
            }
        }
        _ => panic!("see the comment at the top of the source"),
    }
}
