//! A trace has to give back exactly the events that went in, or fail loudly.

use std::path::{Path, PathBuf};

use gekkzero_core::types::SensorEvent;
use gekkzero_replay::{ScenarioKind, generate_scenario, read_scenario_mcap, write_scenario_mcap};

fn temp_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// `Debug` prints the shortest text that identifies a float, so equal text means equal bits.
fn assert_same(a: &[SensorEvent], b: &[SensorEvent], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (a, b) in a.iter().zip(b) {
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{what}");
    }
}

#[test]
fn every_scenario_survives_the_file() {
    let path = temp_file("round_trip.mcap");
    for kind in ScenarioKind::ALL {
        let sc = generate_scenario(kind, 42);
        assert_eq!(write_scenario_mcap(&path, &sc), Ok(sc.events.len()));
        let back = read_scenario_mcap(&path).unwrap();
        assert_same(&sc.events, &back, kind.name());
    }
}

#[test]
fn a_flipped_bit_is_an_error_or_harmless() {
    let path = temp_file("bit_flip.mcap");
    let mut sc = generate_scenario(ScenarioKind::CleanHighway, 42);
    sc.events.truncate(500);
    write_scenario_mcap(&path, &sc).unwrap();
    let good = std::fs::read(&path).unwrap();
    let mut refused = 0;
    for i in (0..good.len()).step_by(good.len() / 200) {
        let mut bad = good.clone();
        bad[i] ^= 0x10;
        std::fs::write(&path, &bad).unwrap();
        match read_scenario_mcap(&path) {
            Ok(back) => assert_same(&sc.events, &back, &format!("byte {i}")),
            Err(_) => refused += 1,
        }
    }
    assert!(refused > 100, "only {refused} of 200 flips noticed");
}
