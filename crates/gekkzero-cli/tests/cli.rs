//! Exit codes and messages of the `gekkzero` command.

use std::path::Path;
use std::process::{Command, Stdio};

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
        (&["bench", "--tier", "gold"], "unknown tier 'gold'"),
        (&["record-mcap", "--out"], "--out needs a value"),
        (&["record-mcap", "--out", "--seed"], "--out needs a value"),
        (&["record-mcap", "--scenario", "x"], "known are\n  clean_"),
        (
            &["record-mcap", "--events", "x", "--seed", "1"],
            "cannot be combined",
        ),
        (&["inspect-mcap"], "missing FILE"),
        (&["replay", "a", "b"], "unexpected argument 'b'"),
    ] {
        let (code, out, err) = run(args);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{args:?}");
        assert!(err.contains(message), "{args:?}: {err}");
    }
}

#[test]
fn unusable_files_exit_with_1() {
    let not_a_trace = Path::new(env!("CARGO_TARGET_TMPDIR")).join("not.mcap");
    std::fs::write(not_a_trace, "this is not a trace").unwrap();
    for args in [
        &["inspect-mcap", "missing.mcap"][..],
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
