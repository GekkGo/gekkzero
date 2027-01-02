//! Exit codes and messages of the `gekkzero` command.

use std::path::Path;
use std::process::{Command, Stdio};

use gekkzero_core::types::{BaroSample, ImuSample, MagSample, SensorEvent, SpeedSample};
use gekkzero_replay::{ScenarioKind, generate_scenario, write_events_mcap};

fn gekkzero(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gekkzero"));
    command.args(args).current_dir(env!("CARGO_TARGET_TMPDIR"));
    command
}

/// Exit code, standard output, standard error.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = gekkzero(args).output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (out.status.code(), text(out.stdout), text(out.stderr))
}

#[test]
fn help_and_version_succeed_on_stdout() {
    for args in [&["--help"][..], &["-h"], &["replay", "--help"]] {
        let (code, out, err) = run(args);
        assert_eq!((code, err.as_str()), (Some(0), ""), "{args:?}");
        assert!(out.starts_with("Usage: gekkzero"));
    }
    let (code, out, _) = run(&["--version"]);
    assert_eq!(code, Some(0));
    assert_eq!(out, concat!("gekkzero ", env!("CARGO_PKG_VERSION"), "\n"));
}

#[test]
fn wrong_usage_exits_with_2_and_says_what_is_wrong() {
    for (args, message) in [
        (&["frobnicate"][..], "unknown command 'frobnicate'"),
        (&["bench", "--bogus"], "unexpected argument '--bogus'"),
        (&["bench", "extra"], "unexpected argument 'extra'"),
        (&["bench", "--seed", "x"], "--seed 'x' is not a whole"),
        (
            &["bench", "--tier", "gold"],
            "unknown tier 'gold', known are pvt-only, raw-gnss and multi-ant",
        ),
        (&["record-mcap", "--out"], "--out needs a value"),
        (&["record-mcap", "--out", "--seed"], "--out needs a value"),
        (&["record-mcap", "--scenario", "x"], "known are\n  clean_"),
        (
            &["record-mcap", "--events", "x", "--seed", "1"],
            "cannot be combined",
        ),
        (&["inspect-mcap"], "missing FILE"),
        (&["inspect-mcap", "--timing"], "missing FILE"),
        (&["replay", "a", "b"], "unexpected argument 'b'"),
    ] {
        let (code, out, err) = run(args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
        assert!(err.contains(message), "{args:?}: {err}");
    }
}

/// A script that passes an option twice cannot tell which value took effect.
#[test]
fn a_repeated_option_is_refused_before_anything_is_written() {
    let name = "repeated.mcap";
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_file(&file);
    for args in [
        &["record-mcap", "--out", name, "--out", name][..],
        &["record-mcap", "--seed", "1", "--seed", "2", "--out", name],
        &[
            "replay",
            "repeated.mcap",
            "--tier",
            "pvt-only",
            "--tier",
            "raw-gnss",
        ],
    ] {
        let (code, out, err) = run(args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
        assert!(err.contains("is given more than once"), "{args:?}: {err}");
        assert!(!file.exists(), "{args:?} wrote a trace");
    }
    // A flag carries no value that could disagree, so it may repeat. Parsing stops at the
    // argument after the two flags, which shows that neither was refused.
    let (code, out, err) = run(&[
        "bench",
        "--verify-determinism",
        "--verify-determinism",
        "--bogus",
    ]);
    assert_eq!((code, out.as_str()), (Some(2), ""));
    assert!(err.contains("unexpected argument '--bogus'"), "{err}");
}

#[test]
fn unusable_files_exit_with_1() {
    let not_a_trace = Path::new(env!("CARGO_TARGET_TMPDIR")).join("not.mcap");
    std::fs::write(not_a_trace, "this is not a trace").unwrap();
    let empty = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty.jsonl");
    std::fs::write(empty, "\n").unwrap();
    for args in [
        &["record-mcap", "--events", "empty.jsonl"][..],
        &["inspect-mcap", "missing.mcap"],
        &["inspect-mcap", "not.mcap"],
        &["replay", "missing.mcap"],
        &["record-mcap", "--events", "missing.jsonl"],
        &["record-mcap", "--out", "no/such/directory/x.mcap"],
    ] {
        let (code, out, err) = run(args);
        assert_eq!((code, out.as_str()), (Some(1), ""), "{args:?}");
        assert!(err.starts_with("error: cannot "), "{args:?}: {err}");
    }
}

#[test]
fn the_log_is_never_overwritten_by_its_own_trace() {
    let line = r#"{"Speed":{"mono_ns":1,"speed_mps":1,"std_mps":1}}"#;
    // Named like a trace, so the default output has the same name.
    let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join("log.mcap");
    std::fs::write(&log, line).unwrap();
    for args in [
        &["record-mcap", "--events", "log.mcap"][..],
        &["record-mcap", "--events", "log.mcap", "--out", "./log.mcap"],
    ] {
        let (code, _, err) = run(args);
        assert_eq!(code, Some(1), "{args:?}");
        assert!(err.contains("choose another --out"), "{err}");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), line);
    }
}

#[test]
#[cfg(target_os = "linux")]
fn a_full_disk_is_named_as_the_reason() {
    let (code, _, err) = run(&["record-mcap", "--out", "/dev/full"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("No space left"), "{err}");
}

#[test]
fn a_closed_pipe_is_not_an_error() {
    let mut child = gekkzero(&["bench"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!((out.status.code(), out.stderr.len()), (Some(0), 0));
}

#[test]
fn replay_shows_when_and_why_the_trust_state_changed() {
    let (code, _, err) = run(&["record-mcap", "--scenario", "broadband_jammer"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));

    let (_, out, _) = run(&["inspect-mcap", "broadband_jammer.mcap"]);
    assert!(out.starts_with("Read 8373 events"), "{out}");

    let (code, out, _) = run(&["replay", "broadband_jammer.mcap"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("CapabilityTier::RawGnss"), "{out}");
    let jammed = out.lines().find(|l| l.contains("JammedDenied")).unwrap();
    assert!(jammed.trim_start().starts_with("20."), "{jammed}");
    assert!(jammed.ends_with("RF_BROADBAND_JAMMING"), "{jammed}");
}

#[test]
fn the_seed_reaches_the_scenario() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let trace = |seed: &str| {
        let file = format!("seed_{seed}.mcap");
        let (code, _, err) = run(&["record-mcap", "--seed", seed, "--out", &file]);
        assert_eq!((code, err.as_str()), (Some(0), ""));
        std::fs::read(dir.join(file)).unwrap()
    };
    assert_ne!(trace("42"), trace("43"));

    let bench = |seed: &str| run(&["bench", "--seed", seed]).1;
    let clean = |out: &str| {
        let line = out.lines().find(|l| l.starts_with("clean_highway"));
        line.unwrap().split_whitespace().nth(8).unwrap().to_string()
    };
    assert_ne!(clean(&bench("42")), clean(&bench("43")));
}

/// The table has to agree with the solutions it summarises.
#[test]
fn replay_and_inspect_tables_are_right() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tunnel_pvt.mcap");
    let mut events = generate_scenario(ScenarioKind::TunnelBlackout60s, 42).events;
    events.retain(|e| !matches!(e, SensorEvent::RawGnss(_)));
    write_events_mcap(&file, &events, "tunnel").unwrap();

    let columns = |l: &str| -> Vec<String> { l.split_whitespace().map(String::from).collect() };
    let (_, out, _) = run(&["inspect-mcap", "tunnel_pvt.mcap"]);
    let kinds: Vec<_> = out.lines().skip(2).map(columns).collect();
    assert_eq!(kinds[0], ["Imu", "11001", "100.0", "0.00", "110.00"]);
    // 49 intervals in 110 s.
    assert_eq!(kinds[2], ["Gnss", "50", "0.4", "0.00", "110.00"]);

    let (_, out, _) = run(&["replay", "tunnel_pvt.mcap"]);
    // Without raw GNSS events the default is the tier of a phone that has none.
    assert!(out.contains("110.0 s, CapabilityTier::PvtOnly"), "{out}");
    let rows: Vec<_> = out.lines().skip(2).map(columns).collect();
    assert!(rows.len() > 3, "{out}");
    let number = |s: &String| s.parse::<f64>().unwrap();
    let mut until = 0.0;
    for row in &rows {
        assert!((number(&row[0]) - until).abs() < 0.02, "{out}");
        until = number(&row[0]) + number(&row[1]);
    }
    assert!((until - 110.0).abs() < 0.02, "{out}");
}

/// Someone comparing one drive at two tiers needs `--tier` to win over the tier the trace implies.
#[test]
fn replay_tier_option_wins_over_the_tier_of_the_trace() {
    let events = generate_scenario(ScenarioKind::TunnelBlackout60s, 42).events;
    let mut without_raw = events.clone();
    without_raw.retain(|e| !matches!(e, SensorEvent::RawGnss(_)));
    assert!(without_raw.len() < events.len(), "no raw GNSS to leave out");

    for (name, events, automatic, option, chosen) in [
        ("tier_raw.mcap", &events, "RawGnss", "pvt-only", "PvtOnly"),
        (
            "tier_pvt.mcap",
            &without_raw,
            "PvtOnly",
            "raw-gnss",
            "RawGnss",
        ),
    ] {
        let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        write_events_mcap(&file, events, "tunnel").unwrap();
        for (args, tier) in [
            (&["replay", name][..], automatic),
            (&["replay", name, "--tier", option], chosen),
        ] {
            let (code, out, err) = run(args);
            assert_eq!((code, err.as_str()), (Some(0), ""), "{args:?}");
            let header = out.lines().next().unwrap();
            let tier = format!("CapabilityTier::{tier}");
            assert!(header.contains(&tier), "{args:?}: {header}");
        }
    }
}

/// A rate is intervals over span, and samples at one instant have no span.
#[test]
fn inspect_prints_no_rate_for_samples_at_one_instant() {
    let speed = |mono_ns: u64| {
        SensorEvent::Speed(SpeedSample {
            mono_ns,
            speed_mps: 1.0,
            std_mps: 1.0,
        })
    };
    let imu = |mono_ns: u64| {
        SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [0.0, 0.0, 9.8],
            gyro_rad_s: [0.0; 3],
            die_temp_c: 38.0,
        })
    };
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("one_instant.mcap");
    write_events_mcap(
        &file,
        &[
            imu(0),
            imu(500_000_000),
            imu(1_000_000_000),
            speed(2_000_000_000),
            speed(2_000_000_000),
            SensorEvent::Baro(BaroSample {
                mono_ns: 3_000_000_000,
                pressure_pa: 101_325.0,
                ambient_temp_c: 35.0,
                relative_humidity_pct: 60.0,
            }),
        ],
        "one_instant",
    )
    .unwrap();

    let (code, out, err) = run(&["inspect-mcap", "one_instant.mcap"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let rows: Vec<Vec<&str>> = out
        .lines()
        .skip(2)
        .map(|line| line.split_whitespace().collect())
        .collect();
    // The count and the times stay; only the rate has nothing to say.
    assert_eq!(
        rows,
        [
            ["Imu", "3", "2.0", "0.00", "1.00"],
            ["Baro", "1", "0.0", "3.00", "3.00"],
            ["Speed", "2", "-", "2.00", "2.00"],
        ]
    );
}

/// Late in a long trace, two times a nanosecond apart are the same number of f64 seconds.
#[test]
fn inspect_keeps_the_rate_of_close_samples_late_in_a_trace() {
    let speed = |mono_ns: u64| {
        SensorEvent::Speed(SpeedSample {
            mono_ns,
            speed_mps: 1.0,
            std_mps: 1.0,
        })
    };
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("late_samples.mcap");
    write_events_mcap(
        &file,
        &[
            SensorEvent::Baro(BaroSample {
                mono_ns: 0,
                pressure_pa: 101_325.0,
                ambient_temp_c: 35.0,
                relative_humidity_pct: 60.0,
            }),
            speed(10_000_000_000_000_000),
            speed(10_000_000_000_000_001),
        ],
        "late_samples",
    )
    .unwrap();

    let (code, out, err) = run(&["inspect-mcap", "late_samples.mcap"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let row = out.lines().find(|line| line.starts_with("Speed")).unwrap();
    let row: Vec<&str> = row.split_whitespace().collect();
    assert_eq!(row[..3], ["Speed", "2", "1000000000.0"], "{out}");
}

#[test]
fn inspect_timing_compares_consecutive_arrivals_of_the_same_kind() {
    let imu = |mono_ns| {
        SensorEvent::Imu(ImuSample {
            mono_ns,
            accel_mps2: [0.0, 0.0, 9.8],
            gyro_rad_s: [0.0; 3],
            die_temp_c: 38.0,
        })
    };
    let mag = |mono_ns| {
        SensorEvent::Mag(MagSample {
            mono_ns,
            field_ut: [1.0; 3],
        })
    };
    let speed = |mono_ns| {
        SensorEvent::Speed(SpeedSample {
            mono_ns,
            speed_mps: 1.0,
            std_mps: 1.0,
        })
    };
    let late = 10_000_000_000_000_000;
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("timing.mcap");
    write_events_mcap(
        &file,
        &[
            imu(100),
            mag(500),
            speed(late),
            imu(100),
            SensorEvent::Baro(BaroSample {
                mono_ns: 0,
                pressure_pa: 101_325.0,
                ambient_temp_c: 35.0,
                relative_humidity_pct: 60.0,
            }),
            imu(90),
            mag(480),
            imu(130),
            speed(late + 1),
            mag(480),
            imu(110),
            imu(115),
        ],
        "timing",
    )
    .unwrap();

    let (code, plain, err) = run(&["inspect-mcap", "timing.mcap"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert_eq!(plain.lines().count(), 6);

    let (code, out, err) = run(&["inspect-mcap", "timing.mcap", "--timing"]);
    assert_eq!((code, err.as_str()), (Some(0), ""), "{err}");
    let timing = out.strip_prefix(&plain).expect("unchanged rate table");
    let rows: Vec<Vec<_>> = timing
        .trim()
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    // The 90 ns arrival resets the previous IMU time, so the largest gap is 130 - 90.
    // Speed advances by 1 ns even though both timestamps would round to the same f64.
    assert_eq!(
        rows,
        [
            ["Kind", "Equal", "Backwards", "Max_gap_ns"],
            ["Imu", "1", "2", "40"],
            ["Baro", "0", "0", "-"],
            ["Mag", "1", "1", "-"],
            ["Speed", "0", "0", "1"],
        ]
    );
}

#[test]
fn logged_events_become_a_trace() {
    let example = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../gekkzero-replay/tests/data/events.jsonl"
    );
    let (code, _, err) = run(&["record-mcap", "--events", example, "--out", "own.mcap"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let (code, out, _) = run(&["inspect-mcap", "own.mcap"]);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("Read 7 events"), "{out}");
}

#[test]
fn replay_says_which_events_the_engine_did_not_use() {
    let speed = |ns: u64| format!(r#"{{"Speed":{{"mono_ns":{ns},"speed_mps":1,"std_mps":1}}}}"#);
    let imu = |ns: u64| {
        format!(r#"{{"Imu":{{"mono_ns":{ns},"accel_mps2":[0,0,9.8],"gyro_rad_s":[0,0,0]}}}}"#)
    };
    let hpa = r#"{"Baro":{"mono_ns":1000,"pressure_pa":1010.5}}"#;
    let lines = [
        imu(1_000),
        hpa.into(),
        speed(1_000),
        speed(1_766_650_000_000_000_000),
        imu(10_001_000),
    ];
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(dir.join("unused.jsonl"), lines.join("\n")).unwrap();
    let (code, _, err) = run(&["record-mcap", "--events", "unused.jsonl"]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let (code, out, _) = run(&["replay", "unused.mcap"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("\nRefused events: 1 ("), "{out}");
    assert!(out.contains("\nDropped events: 1 ("), "{out}");
}
