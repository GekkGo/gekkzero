//! Runs the `gekkzero-graphc` binary the way a user does.

use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_gekkzero-graphc"))
        .args(args)
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .output()
        .unwrap();
    // A panic aborts in release builds and exits with 101 in debug builds.
    assert!(matches!(out.status.code(), Some(0 | 1)), "{out:?}");
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn tmp(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn help_and_version_write_no_file() {
    let names = ["--help", "-h", "--version", "--hlep"];
    for name in names {
        let _ = std::fs::remove_file(tmp(name)); // Left by an earlier failed run
    }
    for flag in ["--help", "-h"] {
        let (ok, out, _) = run(&[flag]);
        assert!(ok && out.starts_with("Usage:"));
    }
    let (ok, out, _) = run(&["--version"]);
    assert!(ok && out.trim_end().ends_with(env!("CARGO_PKG_VERSION")));
    let (ok, _, err) = run(&["--hlep"]);
    assert!(!ok && err.contains("--hlep") && err.contains("Usage:"));
    for name in names {
        assert!(!tmp(name).exists(), "{name}");
    }
}

#[test]
fn a_written_archive_can_be_inspected() {
    let (ok, out, err) = run(&["written.ggtile"]);
    assert!(ok && out.contains("look it up with the origin"), "{err}");
    let (ok, out, err) = run(&["inspect", "written.ggtile"]);
    assert!(ok, "{err}");
    for part in [
        "digest matches",
        "25.2000000, 55.2700000",
        "4 edges",
        "east 0 to 500 m",
    ] {
        assert!(out.contains(part), "no {part:?} in {out}");
    }
}

#[test]
fn inspect_takes_one_file() {
    let names = ["extra_first.ggtile", "extra_second.ggtile"];
    for name in names {
        let _ = std::fs::remove_file(tmp(name)); // Left by an earlier failed run
    }
    let (ok, out, err) = run(&["inspect", names[0], names[1]]);
    assert!(!ok && out.is_empty(), "{out}");
    assert!(
        err.starts_with("error: inspect expects one file, but got 2\n") && err.contains("Usage:"),
        "{err}"
    );
    for name in names {
        assert!(!tmp(name).exists(), "{name}");
    }
}

#[test]
fn problems_are_reported_as_errors() {
    let (ok, _, err) = run(&["no/such/directory/x.ggtile"]);
    assert!(
        !ok && err.starts_with("error: cannot write no/such"),
        "{err}"
    );
    let (ok, _, err) = run(&["inspect", "missing.ggtile"]);
    assert!(
        !ok && err.starts_with("error: cannot read missing"),
        "{err}"
    );
    assert!(!run(&["inspect"]).0);
    assert!(!run(&["a.ggtile", "b.ggtile"]).0);

    let (mut archive, _, _) = gekkzero_graphc::build_dubai_demo_corridor();
    let inspect = |bytes: &[u8]| {
        std::fs::write(tmp("damaged.ggtile"), bytes).unwrap();
        let (ok, _, err) = run(&["inspect", "damaged.ggtile"]);
        assert!(!ok);
        err
    };
    assert!(inspect(b"PMTiles").contains("header"));
    assert!(inspect(&archive[..archive.len() - 1]).contains("truncated"));
    *archive.last_mut().unwrap() ^= 1;
    assert!(inspect(&archive).contains("digest does not match"));
    // Without a digest the tile records are still checked.
    archive[96..128].fill(0);
    archive[192 + 12] = 1;
    assert!(inspect(&archive).contains("is not valid"));
}
