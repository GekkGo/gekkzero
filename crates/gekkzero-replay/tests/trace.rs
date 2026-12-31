//! A trace has to give back exactly the events that went in, or fail loudly.

use std::path::{Path, PathBuf};

use gekkzero_core::types::{
    BaroSample, CapabilityTier, GnssFix, ImuSample, IntegrityState, PositionSolution,
    RawGnssSummary, SensorEvent, SpeedSample,
};
use gekkzero_replay::{
    ScenarioKind, generate_scenario, read_events_jsonl, read_scenario_mcap, replay_events,
    write_events_mcap, write_scenario_mcap,
};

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

/// A bug report may carry a recording of the whole phone, not only of this engine.
#[test]
fn other_topics_schemas_and_encodings_are_skipped() {
    let path = temp_file("mixed.mcap");
    let events = generate_scenario(ScenarioKind::CleanHighway, 42).events;
    let mut writer = mcap::Writer::new(std::fs::File::create(&path).unwrap()).unwrap();
    let text = r#"{"Speed":{"mono_ns":7,"speed_mps":1,"std_mps":1}}"#;
    for (schema, topic, encoding) in [
        ("gekkzero.v1.raw", "/other", "json"),
        ("other", "/gekkzero/raw_events", "json"),
        ("gekkzero.v1.raw", "/gekkzero/raw_events", "cbor"),
        ("gekkzero.v1.raw", "/gekkzero/raw_events", "json"),
    ] {
        let schema = writer.add_schema(schema, "jsonschema", b"{}").unwrap();
        let channel = writer
            .add_channel(schema, topic, encoding, &Default::default())
            .unwrap();
        let header = mcap::records::MessageHeader {
            channel_id: channel,
            sequence: 0,
            log_time: 7,
            publish_time: 7,
        };
        writer
            .write_to_known_channel(&header, text.as_bytes())
            .unwrap();
    }
    writer.finish().unwrap();
    assert_eq!(read_scenario_mcap(&path).unwrap().len(), 1);

    // The first record after the magic claims to be 2^62 bytes long.
    write_events_mcap(&path, &events[..10], "damaged").unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8 + 1 + 7] = 0x40;
    std::fs::write(&path, bytes).unwrap();
    assert!(read_scenario_mcap(&path).is_err());
}

/// The file is the example that CONTRIBUTING.md points app developers to.
#[test]
fn json_lines_example_has_every_kind_of_event() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/events.jsonl");
    let events = read_events_jsonl(&example).unwrap();
    let kinds: Vec<_> = events.iter().map(std::mem::discriminant).collect();
    let distinct: std::collections::HashSet<_> = kinds.iter().collect();
    assert_eq!((kinds.len(), distinct.len()), (7, 7));

    let path = temp_file("from_json_lines.mcap");
    assert_eq!(write_events_mcap(&path, &events, "example"), Ok(7));
    assert_same(&events, &read_scenario_mcap(&path).unwrap(), "example");
}

#[test]
fn a_bad_line_is_reported_with_its_number() {
    let path = temp_file("bad.jsonl");
    let good = r#"{"Speed":{"mono_ns":1,"speed_mps":1,"std_mps":1}}"#;
    std::fs::write(&path, format!("{good}\n\n{good}\n{{\"Speed\":{{}}}}\n")).unwrap();
    let error = read_events_jsonl(&path).unwrap_err();
    assert!(error.starts_with("line 4: missing field"), "{error}");
    assert!(error.ends_with(" at column 11"), "{error}");
}

/// Bytes that are no text fail in the line reader, before the JSON parser sees them.
#[test]
fn a_line_that_is_not_utf8_is_reported_with_its_number() {
    let path = temp_file("not_utf8.jsonl");
    let good = r#"{"Speed":{"mono_ns":1,"speed_mps":1,"std_mps":1}}"#;
    let mut bytes = format!("{good}\n\n").into_bytes();
    bytes.extend_from_slice(b"{\"Speed\":\xff}\n");
    std::fs::write(&path, bytes).unwrap();
    let error = read_events_jsonl(&path).unwrap_err();
    assert!(error.starts_with("line 3: "), "{error}");
}

fn speed(mono_ns: u64, speed_mps: f64) -> SensorEvent {
    SensorEvent::Speed(SpeedSample {
        mono_ns,
        speed_mps,
        std_mps: 1.0,
    })
}

#[test]
fn a_last_line_without_a_newline_is_read() {
    let path = temp_file("no_final_newline.jsonl");
    let first = r#"{"Speed":{"mono_ns":1,"speed_mps":1,"std_mps":1}}"#;
    let last = r#"{"Speed":{"mono_ns":2,"speed_mps":3,"std_mps":1}}"#;
    std::fs::write(&path, format!("{first}\n\n{last}")).unwrap();
    assert_same(
        &[speed(1, 1.0), speed(2, 3.0)],
        &read_events_jsonl(&path).unwrap(),
        "no final newline",
    );
}

#[test]
fn json_lines_from_windows_are_read() {
    let path = temp_file("windows.jsonl");
    let line = r#"{"Speed":{"mono_ns":1,"speed_mps":1,"std_mps":1}}"#;
    std::fs::write(&path, format!("\u{feff}{line}\r\n\r\n{line}\r\n")).unwrap();
    assert_eq!(read_events_jsonl(&path).unwrap().len(), 2);
}

#[test]
fn replay_follows_the_imu_clock() {
    let tier = CapabilityTier::RawGnss;
    let mut events = generate_scenario(ScenarioKind::CleanHighway, 42).events;
    events.truncate(2_000);
    let is_imu = |e: &&SensorEvent| matches!(e, SensorEvent::Imu(_));
    let imu_ns: Vec<u64> = events
        .iter()
        .filter(is_imu)
        .map(SensorEvent::mono_ns)
        .collect();

    // A fix stamped with UTC instead of the monotonic clock must not end the replay.
    let fix = events
        .iter_mut()
        .filter_map(|e| match e {
            SensorEvent::Gnss(g) => Some(g),
            _ => None,
        })
        .nth(5);
    let fix = fix.unwrap();
    fix.mono_ns = fix.utc_ns;

    let replay = replay_events(&events, tier);
    assert_eq!((replay.refused, replay.dropped), (0, 1));
    let (last, steps) = replay.solutions.split_last().unwrap();
    assert!(steps.iter().map(|s| s.mono_ns).eq(imu_ns.iter().copied()));
    assert_eq!(last.mono_ns, *imu_ns.last().unwrap());
    assert_eq!(last.integrity, IntegrityState::Nominal);
}

#[test]
fn replay_works_without_an_imu() {
    let mut events = generate_scenario(ScenarioKind::CleanHighway, 42).events;
    events.retain(|e| matches!(e, SensorEvent::Gnss(_)));
    let solutions = replay_events(&events, CapabilityTier::PvtOnly).solutions;
    assert_eq!(solutions.len(), events.len() + 1);
    assert_ne!(solutions.last().unwrap().integrity, IntegrityState::Uninit);
    let empty = replay_events(&[], CapabilityTier::PvtOnly);
    assert!(empty.solutions.is_empty());
    // The last events are still in the reorder window when the trace ends.
    let one = replay_events(&events[..1], CapabilityTier::PvtOnly);
    assert_ne!(
        one.solutions.last().unwrap().integrity,
        IntegrityState::Uninit
    );
}

/// A phone may stop its motion sensors in the background while GNSS goes on.
#[test]
fn replay_goes_on_after_the_imu_has_stopped() {
    let mut events = generate_scenario(ScenarioKind::TunnelBlackout60s, 42).events;
    let end_ns = events.last().unwrap().mono_ns();
    events.retain(|e| !matches!(e, SensorEvent::Imu(s) if s.mono_ns > 10_000_000_000));
    // A fix with a wrong clock must not take the replay with it.
    let mut wrong = *events.last().unwrap();
    if let SensorEvent::Gnss(GnssFix { mono_ns, .. })
    | SensorEvent::RawGnss(RawGnssSummary { mono_ns, .. })
    | SensorEvent::Baro(BaroSample { mono_ns, .. }) = &mut wrong
    {
        *mono_ns = 1_766_650_000_000_000_000;
    }
    events.push(wrong);

    let replay = replay_events(&events, CapabilityTier::RawGnss);
    assert_eq!(replay.solutions.last().unwrap().mono_ns, end_ns);
    let jammed = |s: &PositionSolution| s.integrity == IntegrityState::JammedDenied;
    assert!(replay.solutions.iter().any(jammed));
}

fn imu(mono_ns: u64) -> SensorEvent {
    SensorEvent::Imu(ImuSample {
        mono_ns,
        accel_mps2: [0.0, 0.0, 9.81],
        gyro_rad_s: [0.0; 3],
        die_temp_c: 25.0,
    })
}

#[test]
fn replay_steps_at_100_ms_but_not_at_60_s() {
    // Start away from zero to measure the gap from the preceding step. The last
    // timestamp in each row is the flush, which repeats the last step's time.
    let start = 1_000_000_000;
    let gap = start + 100_000_000;
    let limit = start + 60_000_000_000;
    for (t, expected, dropped) in [
        // The speed sample can take over the clock starting at 100 ms.
        (gap - 1, &[start, start][..], 0),
        (gap, &[start, gap, gap], 0),
        (gap + 1, &[start, gap + 1, gap + 1], 0),
        // At 60 s the clock stays put and the far-future sample is discarded.
        (limit - 1, &[start, limit - 1, limit - 1], 0),
        (limit, &[start, start], 1),
        (limit + 1, &[start, start], 1),
    ] {
        let replay = replay_events(&[imu(start), speed(t, 2.0)], CapabilityTier::PvtOnly);
        let times: Vec<_> = replay.solutions.iter().map(|s| s.mono_ns).collect();
        assert_eq!(times, expected, "speed at {t}");
        assert_eq!(
            (replay.refused, replay.dropped),
            (0, dropped),
            "speed at {t}"
        );
    }
}

#[test]
fn replay_gives_the_next_imu_priority_on_a_tie() {
    let start = 1_000_000_000;
    let next = start + 200_000_000;
    // A speed sample in the gap earns its own step only before the next IMU.
    // Even a later timestamp may arrive first.
    for (t, expected) in [
        (next - 1, &[start, next - 1, next, next][..]),
        (next, &[start, next, next]),
        (next + 1, &[start, next, next]),
    ] {
        let events = [imu(start), speed(t, 2.0), imu(next)];
        let replay = replay_events(&events, CapabilityTier::PvtOnly);
        let times: Vec<_> = replay.solutions.iter().map(|s| s.mono_ns).collect();
        assert_eq!(times, expected, "speed at {t}");
        assert_eq!((replay.refused, replay.dropped), (0, 0));
    }
}

#[test]
fn replay_flushes_a_late_fix_without_rewinding() {
    let start = 1_000_000_000;
    let next = start + 200_000_000;
    let late = next - 10_000_000;
    let fix = SensorEvent::Gnss(GnssFix {
        mono_ns: late,
        utc_ns: 0,
        lat_deg: 25.2,
        lon_deg: 55.27,
        alt_ellipsoid_m: -17.2,
        h_acc_m: 3.0,
        v_acc_m: 5.0,
        vel_enu_mps: [0.0; 3],
        speed_acc_mps: 0.0,
        has_velocity: false,
        is_mock_or_simulated: false,
        is_accessory_gnss: false,
        ext_time_delta_s: f32::NAN,
    });
    let events = [
        imu(start),
        imu(next),
        imu(late),             // Still steps, without moving the clock backwards.
        speed(late, f64::NAN), // Refused at input, never dropped by the reorder queue.
        fix,                   // Inside the reorder window. Only the flush can use it.
    ];
    let replay = replay_events(&events, CapabilityTier::PvtOnly);
    let times: Vec<_> = replay.solutions.iter().map(|s| s.mono_ns).collect();
    assert_eq!(times, [start, next, next, next]);
    assert!(times.is_sorted());
    assert_eq!((replay.refused, replay.dropped), (1, 0));
    assert_eq!(replay.solutions[2].integrity, IntegrityState::Uninit);
    assert_ne!(replay.solutions[3].integrity, IntegrityState::Uninit);
}
